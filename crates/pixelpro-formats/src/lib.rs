use gif::{Encoder, Frame as GifFrame, Repeat};
use pixelpro_core::{PixelBuffer, PixelProject, Rgba};
use std::path::Path;

mod project_binary;

const MAX_IMPORT_DIMENSION: u32 = 4096;
const MAX_SHEET_DIMENSION: usize = 8192;
const MAX_SHEET_PIXELS: usize = 16_777_216;

pub fn save_project(project: &PixelProject, path: &Path) -> Result<(), String> {
    let bytes = save_project_to_bytes(project)?;
    std::fs::write(path, bytes).map_err(|error| error.to_string())
}

pub fn save_project_to_bytes(project: &PixelProject) -> Result<Vec<u8>, String> {
    project_binary::save_project_to_bytes(project)
}

pub fn load_project(path: &Path) -> Result<PixelProject, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    load_project_from_bytes(&bytes)
}

pub fn load_project_from_bytes(bytes: &[u8]) -> Result<PixelProject, String> {
    project_binary::load_project_from_bytes(bytes)
}

pub fn import_png(path: &Path) -> Result<PixelBuffer, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    import_png_from_bytes(&bytes)
}

pub fn import_png_from_bytes(bytes: &[u8]) -> Result<PixelBuffer, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|error| error.to_string())?;
    let header = reader.info();
    if header.width == 0
        || header.height == 0
        || header.width > MAX_IMPORT_DIMENSION
        || header.height > MAX_IMPORT_DIMENSION
    {
        return Err(format!(
            "The image must be at most {MAX_IMPORT_DIMENSION} × {MAX_IMPORT_DIMENSION} pixels."
        ));
    }
    let width = header.width as usize;
    let height = header.height as usize;
    let mut decoded = vec![0; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut decoded)
        .map_err(|error| error.to_string())?;
    let source = &decoded[..info.buffer_size()];
    let pixels = match info.color_type {
        png::ColorType::Rgba => source
            .as_chunks::<4>()
            .0
            .iter()
            .map(|rgba| Rgba(*rgba))
            .collect(),
        png::ColorType::Rgb => source
            .as_chunks::<3>()
            .0
            .iter()
            .map(|rgb| Rgba([rgb[0], rgb[1], rgb[2], 255]))
            .collect(),
        png::ColorType::GrayscaleAlpha => source
            .as_chunks::<2>()
            .0
            .iter()
            .map(|gray| Rgba([gray[0], gray[0], gray[0], gray[1]]))
            .collect(),
        png::ColorType::Grayscale => source
            .iter()
            .map(|gray| Rgba([*gray, *gray, *gray, 255]))
            .collect(),
        png::ColorType::Indexed => {
            return Err("Could not expand the PNG color palette.".to_owned());
        }
    };
    PixelBuffer::new(width, height, pixels)
}

pub fn export_png(project: &PixelProject, frame_index: usize, path: &Path) -> Result<(), String> {
    std::fs::write(path, export_png_to_bytes(project, frame_index)?)
        .map_err(|error| error.to_string())
}

pub fn export_png_to_bytes(project: &PixelProject, frame_index: usize) -> Result<Vec<u8>, String> {
    project.validate()?;
    if frame_index >= project.frames.len() {
        return Err("The requested frame does not exist.".to_owned());
    }
    let pixels = project.composite(frame_index);
    write_png_to_bytes(project.width, project.height, &pixels)
}

pub fn write_png(path: &Path, width: usize, height: usize, pixels: &[Rgba]) -> Result<(), String> {
    std::fs::write(path, write_png_to_bytes(width, height, pixels)?)
        .map_err(|error| error.to_string())
}

pub fn write_png_to_bytes(width: usize, height: usize, pixels: &[Rgba]) -> Result<Vec<u8>, String> {
    let buffer = PixelBuffer::new(width, height, pixels.to_vec())?;
    let width = u32::try_from(buffer.width).map_err(|error| error.to_string())?;
    let height = u32::try_from(buffer.height).map_err(|error| error.to_string())?;
    let rgba: Vec<u8> = buffer
        .pixels
        .into_iter()
        .flat_map(|pixel| pixel.0)
        .collect();
    let mut output = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut output, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut png_writer = encoder.write_header().map_err(|error| error.to_string())?;
        png_writer
            .write_image_data(&rgba)
            .map_err(|error| error.to_string())?;
    }
    Ok(output)
}

pub fn export_spritesheet(
    project: &PixelProject,
    path: &Path,
    columns: usize,
) -> Result<(), String> {
    std::fs::write(path, export_spritesheet_to_bytes(project, columns)?)
        .map_err(|error| error.to_string())
}

pub fn export_spritesheet_to_bytes(
    project: &PixelProject,
    columns: usize,
) -> Result<Vec<u8>, String> {
    project.validate()?;
    let columns = columns.max(1).min(project.frames.len());
    let rows = project.frames.len().div_ceil(columns);
    let width = project
        .width
        .checked_mul(columns)
        .ok_or_else(|| "The spritesheet exceeds the allowed size.".to_owned())?;
    let height = project
        .height
        .checked_mul(rows)
        .ok_or_else(|| "The spritesheet exceeds the allowed size.".to_owned())?;
    if width > MAX_SHEET_DIMENSION
        || height > MAX_SHEET_DIMENSION
        || width
            .checked_mul(height)
            .is_none_or(|pixels| pixels > MAX_SHEET_PIXELS)
    {
        return Err(format!(
            "The spritesheet cannot exceed {MAX_SHEET_DIMENSION} pixels on each side."
        ));
    }
    let mut sheet = vec![Rgba::TRANSPARENT; width * height];
    for frame_index in 0..project.frames.len() {
        let frame = project.composite(frame_index);
        let origin_x = (frame_index % columns) * project.width;
        let origin_y = (frame_index / columns) * project.height;
        for y in 0..project.height {
            let source = y * project.width;
            let target = (origin_y + y) * width + origin_x;
            sheet[target..target + project.width]
                .copy_from_slice(&frame[source..source + project.width]);
        }
    }
    write_png_to_bytes(width, height, &sheet)
}

pub fn export_gif(project: &PixelProject, path: &Path) -> Result<(), String> {
    std::fs::write(path, export_gif_to_bytes(project)?).map_err(|error| error.to_string())
}

pub fn export_gif_to_bytes(project: &PixelProject) -> Result<Vec<u8>, String> {
    project.validate()?;
    let width = u16::try_from(project.width).map_err(|error| error.to_string())?;
    let height = u16::try_from(project.height).map_err(|error| error.to_string())?;
    let mut output = Vec::new();
    {
        let mut encoder =
            Encoder::new(&mut output, width, height, &[]).map_err(|error| error.to_string())?;
        encoder
            .set_repeat(Repeat::Infinite)
            .map_err(|error| error.to_string())?;
        for frame_index in 0..project.frames.len() {
            let pixels = project.composite(frame_index);
            let mut rgba: Vec<u8> = pixels.into_iter().flat_map(|pixel| pixel.0).collect();
            let mut frame = GifFrame::from_rgba_speed(width, height, &mut rgba, 10);
            frame.delay = ((project.playback_frame_duration_ns() / 10_000_000) as u32)
                .clamp(1, u16::MAX as u32) as u16;
            encoder
                .write_frame(&frame)
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pixelpro_core::{AudioCue, History, LayerEffect, OpacityKeyframe, Region, Rgba};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(extension: &str) -> std::path::PathBuf {
        let unique_id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::current_dir()
            .unwrap()
            .join(format!("pixelpro-format-{unique_id}.{extension}"))
    }
    #[test]
    fn complete_project_round_trips_as_pp() {
        let mut project = PixelProject::new(4, 2).unwrap();
        project.name = "Test animation".to_owned();
        project.set_fps(24.0);
        project.layers[0].visible = false;
        project.layers[0].opacity = 128;
        project.layers[0].opacity_keyframes = vec![OpacityKeyframe {
            frame_index: 0,
            opacity: 96,
        }];
        project.layers[0].effects = vec![LayerEffect::Brightness(12), LayerEffect::Posterize(8)];
        project.set_pixel(2, 1, Rgba::new(4, 5, 6, 255));
        assert!(project.add_tile_from_region(Region::new(2, 1, 1, 1), "Saved tile".to_owned()));
        let mut history = History::default();
        project.add_frame(&mut history);
        project.set_frame_duration_ms(125.0);
        project.set_playback_speed_mode(pixelpro_core::PlaybackSpeedMode::Milliseconds);
        assert!(project.link_frames(0, 1, &mut history));
        let embedded_audio: Vec<u8> = (0..70_000).map(|value| (value * 37) as u8).collect();
        project.audio_cues.push(AudioCue {
            name: "Music".to_owned(),
            path: "audio/music.wav".to_owned(),
            audio_data: embedded_audio.clone(),
            start_frame: 1,
            enabled: false,
        });

        let path = temp_path("pp");
        save_project(&project, &path).unwrap();
        let restored = load_project(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(restored.name, "Test animation");
        assert_eq!(restored.width, 4);
        assert_eq!(restored.fps, 8.0);
        assert_eq!(restored.frame_duration_ms, 125.0);
        assert_eq!(
            restored.playback_speed_mode,
            pixelpro_core::PlaybackSpeedMode::Milliseconds
        );
        assert_eq!(restored.layers.len(), 1);
        assert!(!restored.layers[0].visible);
        assert_eq!(restored.layers[0].opacity, 128);
        assert_eq!(restored.layers[0].opacity_keyframes[0].opacity, 96);
        assert_eq!(restored.layers[0].effects, project.layers[0].effects);
        assert_eq!(restored.frames.len(), 2);
        assert_eq!(restored.frames[1].link_group, restored.frames[0].link_group);
        assert_eq!(restored.current_frame, 1);
        assert_eq!(restored.pixel_in(1, 0, 2, 1), Rgba::new(4, 5, 6, 255));
        assert_eq!(restored.tiles.len(), 1);
        assert_eq!(restored.tiles[0].name, "Saved tile");
        assert_eq!(restored.tiles[0].image.pixels[0], Rgba::new(4, 5, 6, 255));
        assert_eq!(restored.audio_cues.len(), 1);
        assert_eq!(restored.audio_cues[0].name, "Music");
        assert_eq!(restored.audio_cues[0].path, "audio/music.wav");
        assert_eq!(restored.audio_cues[0].audio_data, embedded_audio);
        assert_eq!(restored.audio_cues[0].start_frame, 1);
        assert!(!restored.audio_cues[0].enabled);
    }

    #[test]
    fn empty_project_is_saved_as_compact_binary() {
        let project = PixelProject::new(512, 512).unwrap();
        let bytes = save_project_to_bytes(&project).unwrap();

        assert!(bytes.len() < 256);
        assert!(bytes.starts_with(b"PIXELPP\0"));
        assert_eq!(
            load_project_from_bytes(&bytes).unwrap().frames[0].cels[0].pixels,
            project.frames[0].cels[0].pixels
        );
    }

    #[test]
    fn sparse_pixel_runs_preserve_visible_pixels_and_skip_transparent_rgb() {
        let mut project = PixelProject::new(512, 512).unwrap();
        project.set_pixel(0, 0, Rgba::new(255, 0, 0, 255));
        project.set_pixel(20, 0, Rgba::new(8, 16, 32, 1));
        project.set_pixel(511, 511, Rgba::new(0, 0, 255, 128));
        std::sync::Arc::make_mut(&mut project.frames[0].cels[0].pixels)[7] =
            Rgba::new(12, 34, 56, 0);

        let bytes = save_project_to_bytes(&project).unwrap();
        let restored = load_project_from_bytes(&bytes).unwrap();

        assert!(bytes.len() < 256);
        assert_eq!(restored.pixel(0, 0), Rgba::new(255, 0, 0, 255));
        assert_eq!(restored.pixel(20, 0), Rgba::new(8, 16, 32, 1));
        assert_eq!(restored.pixel(511, 511), Rgba::new(0, 0, 255, 128));
        assert_eq!(restored.pixel(7, 0), Rgba::TRANSPARENT);
    }

    #[test]
    fn truncated_binary_projects_are_rejected() {
        let project = PixelProject::new(4, 4).unwrap();
        let mut bytes = save_project_to_bytes(&project).unwrap();
        bytes.pop();

        assert!(load_project_from_bytes(&bytes).is_err());
    }

    #[test]
    fn png_export_and_import_preserve_rgba_pixels() {
        let mut project = PixelProject::new(2, 1).unwrap();
        project.set_pixel(0, 0, Rgba::new(255, 0, 0, 255));
        let path = temp_path("png");
        export_png(&project, 0, &path).unwrap();
        let imported = import_png(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(imported.width, 2);
        assert_eq!(imported.height, 1);
        assert_eq!(
            imported.pixels,
            [Rgba::new(255, 0, 0, 255), Rgba::TRANSPARENT]
        );
    }

    #[test]
    fn spritesheet_places_frames_in_grid_order() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();
        project.set_pixel(0, 0, Rgba::new(255, 0, 0, 255));
        project.add_frame(&mut history);
        project.set_pixel(0, 0, Rgba::new(0, 255, 0, 255));
        let path = temp_path("png");
        export_spritesheet(&project, &path, 2).unwrap();
        let imported = import_png(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(imported.width, 2);
        assert_eq!(
            imported.pixels,
            [Rgba::new(255, 0, 0, 255), Rgba::new(0, 255, 0, 255)]
        );
    }

    #[test]
    fn gif_export_writes_each_animation_frame() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();
        project.add_frame(&mut history);
        let path = temp_path("gif");
        export_gif(&project, &path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(bytes.starts_with(b"GIF89a"));
        assert!(bytes.windows(2).any(|window| window == [0x2c, 0x00]));
    }
}
