use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use pixelpro_core::{
    AudioCue, Cel, Frame, Layer, LayerEffect, OpacityKeyframe, PixelBuffer, PixelData,
    PixelProject, PlaybackSpeedMode, Rgba, Tile,
};
use std::io::{self, Read, Write};

const MAGIC: &[u8; 8] = b"PIXELPP\0";
const VERSION: u16 = 4;
const LINKED_FRAMES_VERSION: u16 = 3;
const LEGACY_VERSIONS: std::ops::RangeInclusive<u16> = 1..=3;
const MAX_PROJECT_DATA_SIZE: u64 = 512 * 1024 * 1024;
const MAX_COLLECTION_ITEMS: usize = 65_535;
const MAX_DIMENSION: usize = 512;
const MAX_PROJECT_PIXEL_STORAGE: usize = 512 * 512 * 512;

pub(super) fn save_project_to_bytes(project: &PixelProject) -> Result<Vec<u8>, String> {
    project.validate()?;
    validate_pixel_storage(project)?;
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    {
        let mut writer = SizeLimitedWriter {
            inner: &mut encoder,
            written: 0,
        };
        write_project(&mut writer, project)?;
    }
    let compressed = encoder.finish().map_err(|error| error.to_string())?;

    let mut bytes = Vec::with_capacity(MAGIC.len() + 2 + compressed.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&compressed);
    Ok(bytes)
}

pub(super) fn load_project_from_bytes(bytes: &[u8]) -> Result<PixelProject, String> {
    if bytes.len() < MAGIC.len() + 2 || &bytes[..MAGIC.len()] != MAGIC {
        return Err("El archivo no es un proyecto binario .ppr válido.".to_owned());
    }
    let version = u16::from_le_bytes([bytes[8], bytes[9]]);
    if !LEGACY_VERSIONS.contains(&version) && version != VERSION {
        return Err(format!(
            "La versión del proyecto .ppr ({version}) no es compatible."
        ));
    }

    let decoder = ZlibDecoder::new(&bytes[10..]);
    let mut decompressed = Vec::new();
    decoder
        .take(MAX_PROJECT_DATA_SIZE + 1)
        .read_to_end(&mut decompressed)
        .map_err(|error| format!("El contenido comprimido del proyecto no es válido: {error}"))?;
    if decompressed.len() as u64 > MAX_PROJECT_DATA_SIZE {
        return Err(
            "El contenido descomprimido del proyecto supera el límite permitido.".to_owned(),
        );
    }

    let mut reader = ProjectReader::new(&decompressed);
    let project = read_project(&mut reader, version)?;
    if reader.remaining() != 0 {
        return Err("El proyecto contiene datos binarios sobrantes o corruptos.".to_owned());
    }
    project.validate()?;
    Ok(project)
}

fn write_project(writer: &mut impl Write, project: &PixelProject) -> Result<(), String> {
    write_string(writer, &project.name)?;
    write_u32(writer, to_u32(project.width, "ancho")?)?;
    write_u32(writer, to_u32(project.height, "alto")?)?;
    write_f64(writer, project.fps)?;
    write_f64(writer, project.frame_duration_ms)?;
    write_u8(
        writer,
        match project.playback_speed_mode {
            PlaybackSpeedMode::FramesPerSecond => 0,
            PlaybackSpeedMode::Milliseconds => 1,
        },
    )?;
    write_u32(writer, to_u32(project.current_frame, "fotograma actual")?)?;
    write_u32(writer, to_u32(project.current_layer, "capa actual")?)?;

    write_count(writer, project.layers.len())?;
    for layer in &project.layers {
        write_string(writer, &layer.name)?;
        write_u8(writer, u8::from(layer.visible))?;
        write_u8(writer, layer.opacity)?;
        write_count(writer, layer.opacity_keyframes.len())?;
        for keyframe in &layer.opacity_keyframes {
            write_u32(writer, to_u32(keyframe.frame_index, "fotograma clave")?)?;
            write_u8(writer, keyframe.opacity)?;
        }
        write_count(writer, layer.effects.len())?;
        for effect in &layer.effects {
            match effect {
                LayerEffect::Invert => write_u8(writer, 0)?,
                LayerEffect::Grayscale => write_u8(writer, 1)?,
                LayerEffect::Sepia => write_u8(writer, 2)?,
                LayerEffect::Brightness(value) => {
                    write_u8(writer, 3)?;
                    writer
                        .write_all(&value.to_le_bytes())
                        .map_err(|error| error.to_string())?;
                }
                LayerEffect::Contrast(value) => {
                    write_u8(writer, 4)?;
                    writer
                        .write_all(&value.to_le_bytes())
                        .map_err(|error| error.to_string())?;
                }
                LayerEffect::Posterize(value) => {
                    write_u8(writer, 5)?;
                    write_u8(writer, *value)?;
                }
            }
        }
    }

    write_count(writer, project.frames.len())?;
    for frame in &project.frames {
        match frame.link_group {
            Some(group) => {
                write_u8(writer, 1)?;
                write_u32(writer, group)?;
            }
            None => write_u8(writer, 0)?,
        }
        for cel in &frame.cels {
            write_sparse_pixel_data(writer, &cel.pixels)?;
        }
    }

    write_count(writer, project.tiles.len())?;
    for tile in &project.tiles {
        write_string(writer, &tile.name)?;
        write_u32(writer, to_u32(tile.image.width, "ancho de tile")?)?;
        write_u32(writer, to_u32(tile.image.height, "alto de tile")?)?;
        write_sparse_pixels(writer, &tile.image.pixels)?;
    }

    write_count(writer, project.audio_cues.len())?;
    for cue in &project.audio_cues {
        write_string(writer, &cue.name)?;
        write_string(writer, &cue.path)?;
        write_u32(writer, to_u32(cue.start_frame, "fotograma de audio")?)?;
        write_u8(writer, u8::from(cue.enabled))?;
        write_length(writer, cue.audio_data.len())?;
        writer
            .write_all(&cue.audio_data)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn validate_pixel_storage(project: &PixelProject) -> Result<(), String> {
    let pixel_count = project
        .width
        .checked_mul(project.height)
        .ok_or_else(invalid_count)?;
    let cel_pixel_storage = project
        .frames
        .len()
        .checked_mul(project.layers.len())
        .and_then(|count| count.checked_mul(pixel_count))
        .ok_or_else(invalid_count)?;
    let total_pixel_storage = project
        .tiles
        .iter()
        .try_fold(cel_pixel_storage, |total, tile| {
            total.checked_add(tile.image.pixels.len())
        });
    ensure_pixel_storage_limit(total_pixel_storage.ok_or_else(invalid_count)?)
}

fn ensure_pixel_storage_limit(pixel_count: usize) -> Result<(), String> {
    if pixel_count > MAX_PROJECT_PIXEL_STORAGE {
        return Err("El proyecto supera el límite de almacenamiento de píxeles.".to_owned());
    }
    Ok(())
}

fn read_project(reader: &mut ProjectReader<'_>, version: u16) -> Result<PixelProject, String> {
    let name = reader.read_string()?;
    let width = reader.read_dimension()?;
    let height = reader.read_dimension()?;
    let (fps, frame_duration_ms, playback_speed_mode) = if version >= VERSION {
        let fps = reader.read_f64()?;
        let frame_duration_ms = reader.read_f64()?;
        let playback_speed_mode = match reader.read_u8()? {
            0 => PlaybackSpeedMode::FramesPerSecond,
            1 => PlaybackSpeedMode::Milliseconds,
            _ => return Err("El proyecto contiene una unidad de velocidad no válida.".to_owned()),
        };
        (fps, frame_duration_ms, playback_speed_mode)
    } else {
        let fps = f64::from(reader.read_u32()?);
        let (frame_duration_ms, playback_speed_mode) = if version >= LINKED_FRAMES_VERSION {
            let frame_duration_ms = f64::from(reader.read_u32()?);
            let playback_speed_mode = match reader.read_u8()? {
                0 => PlaybackSpeedMode::FramesPerSecond,
                1 => PlaybackSpeedMode::Milliseconds,
                _ => {
                    return Err("El proyecto contiene una unidad de velocidad no válida.".to_owned())
                }
            };
            (frame_duration_ms, playback_speed_mode)
        } else {
            (
                f64::from(((1000 + fps as u32 / 2) / (fps as u32).max(1)).max(1)),
                PlaybackSpeedMode::FramesPerSecond,
            )
        };
        (fps, frame_duration_ms, playback_speed_mode)
    };
    let current_frame = reader.read_u32()? as usize;
    let current_layer = reader.read_u32()? as usize;

    let layer_count = reader.read_count(14)?;
    if layer_count == 0 {
        return Err("El proyecto debe contener al menos una capa.".to_owned());
    }
    let mut layers = Vec::with_capacity(layer_count);
    for _ in 0..layer_count {
        let name = reader.read_string()?;
        let visible = reader.read_bool()?;
        let opacity = reader.read_u8()?;
        let keyframe_count = reader.read_count(5)?;
        let mut opacity_keyframes = Vec::with_capacity(keyframe_count);
        for _ in 0..keyframe_count {
            opacity_keyframes.push(OpacityKeyframe {
                frame_index: reader.read_u32()? as usize,
                opacity: reader.read_u8()?,
            });
        }
        let effect_count = reader.read_count(1)?;
        let mut effects = Vec::with_capacity(effect_count);
        for _ in 0..effect_count {
            effects.push(match reader.read_u8()? {
                0 => LayerEffect::Invert,
                1 => LayerEffect::Grayscale,
                2 => LayerEffect::Sepia,
                3 => LayerEffect::Brightness(reader.read_i16()?),
                4 => LayerEffect::Contrast(reader.read_i16()?),
                5 => LayerEffect::Posterize(reader.read_u8()?),
                _ => return Err("El proyecto contiene un efecto desconocido.".to_owned()),
            });
        }
        layers.push(Layer {
            name,
            visible,
            opacity,
            opacity_keyframes,
            effects,
        });
    }

    let frame_minimum = if version >= LINKED_FRAMES_VERSION {
        1usize
    } else if version == 2 {
        5usize
    } else {
        4usize
    }
    .checked_add(layer_count.checked_mul(4).ok_or_else(invalid_count)?)
    .ok_or_else(invalid_count)?;
    let frame_count = reader.read_count(frame_minimum)?;
    if frame_count == 0 {
        return Err("El proyecto debe contener al menos un fotograma.".to_owned());
    }
    let pixel_count = width
        .checked_mul(height)
        .ok_or_else(|| "Las dimensiones del lienzo no son válidas.".to_owned())?;
    let cel_pixel_storage = frame_count
        .checked_mul(layer_count)
        .and_then(|count| count.checked_mul(pixel_count))
        .ok_or_else(invalid_count)?;
    ensure_pixel_storage_limit(cel_pixel_storage)?;
    let mut frames = Vec::with_capacity(frame_count);
    for _ in 0..frame_count {
        let link_group = if version >= LINKED_FRAMES_VERSION {
            match reader.read_u8()? {
                0 => None,
                1 => Some(reader.read_u32()?),
                _ => {
                    return Err("El proyecto contiene un enlace de fotograma no válido.".to_owned())
                }
            }
        } else {
            if version == 2 {
                reader.read_u32()?;
                reader.read_bool()?;
            } else {
                reader.read_u32()?;
            }
            None
        };
        let mut cels = Vec::with_capacity(layer_count);
        for _ in 0..layer_count {
            cels.push(Cel {
                pixels: std::sync::Arc::new(PixelData::new(
                    reader.read_sparse_pixels(pixel_count)?,
                )),
            });
        }
        if let Some(group) = link_group {
            if let Some(source) = frames
                .iter()
                .find(|frame: &&Frame| frame.link_group == Some(group))
            {
                for (cel, source_cel) in cels.iter_mut().zip(&source.cels) {
                    cel.pixels = std::sync::Arc::clone(&source_cel.pixels);
                }
            }
        }
        frames.push(Frame { cels, link_group });
    }

    let tile_count = reader.read_count(16)?;
    let mut tiles = Vec::with_capacity(tile_count);
    let mut total_pixel_storage = cel_pixel_storage;
    for _ in 0..tile_count {
        let name = reader.read_string()?;
        let tile_width = reader.read_dimension()?;
        let tile_height = reader.read_dimension()?;
        let tile_pixel_count = tile_width
            .checked_mul(tile_height)
            .ok_or_else(|| "Las dimensiones del tile no son válidas.".to_owned())?;
        total_pixel_storage = total_pixel_storage
            .checked_add(tile_pixel_count)
            .ok_or_else(invalid_count)?;
        ensure_pixel_storage_limit(total_pixel_storage)?;
        tiles.push(Tile {
            name,
            image: PixelBuffer::new(
                tile_width,
                tile_height,
                reader.read_sparse_pixels(tile_pixel_count)?,
            )?,
        });
    }

    let audio_count = reader.read_count(17)?;
    let mut audio_cues = Vec::with_capacity(audio_count);
    for _ in 0..audio_count {
        let name = reader.read_string()?;
        let path = reader.read_string()?;
        let start_frame = reader.read_u32()? as usize;
        let enabled = reader.read_bool()?;
        let audio_length = reader.read_length()?;
        let audio_data = reader.read_bytes(audio_length)?.to_vec();
        audio_cues.push(AudioCue {
            name,
            path,
            audio_data,
            start_frame,
            enabled,
        });
    }

    Ok(PixelProject {
        name,
        width,
        height,
        fps,
        frame_duration_ms,
        playback_speed_mode,
        layers,
        frames,
        current_frame,
        current_layer,
        tiles,
        audio_cues,
    })
}

fn write_sparse_pixels(writer: &mut impl Write, pixels: &[Rgba]) -> Result<(), String> {
    let run_count = pixels
        .iter()
        .enumerate()
        .filter(|(index, pixel)| pixel.0[3] != 0 && (*index == 0 || pixels[*index - 1].0[3] == 0))
        .count();
    write_u32(writer, to_u32(run_count, "cantidad de secuencias")?)?;

    let mut index = 0;
    while index < pixels.len() {
        if pixels[index].0[3] == 0 {
            index += 1;
            continue;
        }
        let start = index;
        while index < pixels.len() && pixels[index].0[3] != 0 {
            index += 1;
        }
        write_u32(writer, to_u32(start, "posición de pixel")?)?;
        write_u32(writer, to_u32(index - start, "longitud de secuencia")?)?;
        for pixel in &pixels[start..index] {
            writer
                .write_all(&pixel.0)
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn write_sparse_pixel_data(writer: &mut impl Write, pixels: &PixelData) -> Result<(), String> {
    let run_count = pixels
        .iter()
        .enumerate()
        .filter(|(index, pixel)| pixel.0[3] != 0 && (*index == 0 || pixels[*index - 1].0[3] == 0))
        .count();
    write_u32(writer, to_u32(run_count, "cantidad de secuencias")?)?;

    let mut index = 0;
    while index < pixels.len() {
        if pixels[index].0[3] == 0 {
            index += 1;
            continue;
        }
        let start = index;
        while index < pixels.len() && pixels[index].0[3] != 0 {
            index += 1;
        }
        write_u32(writer, to_u32(start, "posición de pixel")?)?;
        write_u32(writer, to_u32(index - start, "longitud de secuencia")?)?;
        let mut write_result = Ok(());
        pixels.for_each_chunk_in_range(start..index, |chunk| {
            if write_result.is_ok() {
                for pixel in chunk {
                    write_result = writer.write_all(&pixel.0);
                    if write_result.is_err() {
                        break;
                    }
                }
            }
        });
        write_result.map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn write_string(writer: &mut impl Write, value: &str) -> Result<(), String> {
    write_length(writer, value.len())?;
    writer
        .write_all(value.as_bytes())
        .map_err(|error| error.to_string())
}

fn write_count(writer: &mut impl Write, count: usize) -> Result<(), String> {
    if count > MAX_COLLECTION_ITEMS {
        return Err(invalid_count());
    }
    write_u32(writer, to_u32(count, "cantidad de elementos")?)
}

fn write_length(writer: &mut impl Write, length: usize) -> Result<(), String> {
    write_u32(writer, to_u32(length, "longitud de datos")?)
}

fn write_u8(writer: &mut impl Write, value: u8) -> Result<(), String> {
    writer
        .write_all(&[value])
        .map_err(|error| error.to_string())
}

fn write_u32(writer: &mut impl Write, value: u32) -> Result<(), String> {
    writer
        .write_all(&value.to_le_bytes())
        .map_err(|error| error.to_string())
}

fn write_f64(writer: &mut impl Write, value: f64) -> Result<(), String> {
    writer
        .write_all(&value.to_le_bytes())
        .map_err(|error| error.to_string())
}

fn to_u32(value: usize, description: &str) -> Result<u32, String> {
    u32::try_from(value).map_err(|_| format!("El {description} supera el tamaño permitido."))
}

fn invalid_count() -> String {
    "El proyecto contiene una cantidad de elementos no válida.".to_owned()
}

struct SizeLimitedWriter<W> {
    inner: W,
    written: u64,
}

impl<W: Write> Write for SizeLimitedWriter<W> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let next_size = self
            .written
            .checked_add(buffer.len() as u64)
            .ok_or_else(|| io::Error::other("El proyecto supera el límite de tamaño."))?;
        if next_size > MAX_PROJECT_DATA_SIZE {
            return Err(io::Error::other(
                "El proyecto supera el límite de tamaño descomprimido.",
            ));
        }
        let written = self.inner.write(buffer)?;
        self.written += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

struct ProjectReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> ProjectReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.offset
    }

    fn read_bytes(&mut self, length: usize) -> Result<&'a [u8], String> {
        let end = self.offset.checked_add(length).ok_or_else(invalid_count)?;
        let bytes = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(|| "El proyecto está truncado o corrupto.".to_owned())?;
        self.offset = end;
        Ok(bytes)
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.read_bytes(4)?.try_into().unwrap()))
    }

    fn read_f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.read_bytes(8)?.try_into().unwrap()))
    }

    fn read_i16(&mut self) -> Result<i16, String> {
        Ok(i16::from_le_bytes(self.read_bytes(2)?.try_into().unwrap()))
    }

    fn read_count(&mut self, minimum_bytes_per_item: usize) -> Result<usize, String> {
        let count = self.read_u32()? as usize;
        if count > MAX_COLLECTION_ITEMS
            || minimum_bytes_per_item == 0
            || count > self.remaining() / minimum_bytes_per_item
        {
            return Err(invalid_count());
        }
        Ok(count)
    }

    fn read_dimension(&mut self) -> Result<usize, String> {
        let dimension = self.read_u32()? as usize;
        if dimension == 0 || dimension > MAX_DIMENSION {
            return Err("Las dimensiones del proyecto no son válidas.".to_owned());
        }
        Ok(dimension)
    }

    fn read_bool(&mut self) -> Result<bool, String> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err("El proyecto contiene un valor booleano no válido.".to_owned()),
        }
    }

    fn read_string(&mut self) -> Result<String, String> {
        let length = self.read_length()?;
        String::from_utf8(self.read_bytes(length)?.to_vec())
            .map_err(|error| format!("El proyecto contiene texto no válido: {error}"))
    }

    fn read_length(&mut self) -> Result<usize, String> {
        let length = self.read_u32()? as usize;
        if length > self.remaining() {
            return Err("El proyecto está truncado o corrupto.".to_owned());
        }
        Ok(length)
    }

    fn read_sparse_pixels(&mut self, pixel_count: usize) -> Result<Vec<Rgba>, String> {
        let run_count = self.read_u32()? as usize;
        if run_count > pixel_count || run_count > self.remaining() / 12 {
            return Err(invalid_count());
        }
        let mut pixels = vec![Rgba::TRANSPARENT; pixel_count];
        let mut previous_end = 0usize;
        for _ in 0..run_count {
            let start = self.read_u32()? as usize;
            let length = self.read_u32()? as usize;
            let end = start.checked_add(length).ok_or_else(invalid_count)?;
            if length == 0 || start < previous_end || end > pixel_count {
                return Err("El proyecto contiene una secuencia de píxeles no válida.".to_owned());
            }
            let encoded_pixels =
                self.read_bytes(length.checked_mul(4).ok_or_else(invalid_count)?)?;
            for (pixel, rgba) in pixels[start..end]
                .iter_mut()
                .zip(encoded_pixels.as_chunks::<4>().0)
            {
                if rgba[3] == 0 {
                    return Err(
                        "El archivo almacena píxeles transparentes innecesarios.".to_owned()
                    );
                }
                *pixel = Rgba(*rgba);
            }
            previous_end = end;
        }
        Ok(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::{load_project_from_bytes, save_project_to_bytes};
    use pixelpro_core::{History, PixelProject, PlaybackSpeedMode, Rgba};

    #[test]
    fn project_roundtrip_preserves_global_speed_and_linked_frames() {
        let mut project = PixelProject::new(1, 1).unwrap();
        project.set_frame_duration_ms(27.5);
        project.set_playback_speed_mode(PlaybackSpeedMode::Milliseconds);
        project.set_pixel(0, 0, Rgba::new(20, 40, 60, 255));
        let mut history = History::default();
        project.add_frame(&mut history);
        assert!(project.link_frames(0, 1, &mut history));

        let bytes = save_project_to_bytes(&project).unwrap();
        assert_eq!(u16::from_le_bytes([bytes[8], bytes[9]]), 4);
        let loaded = load_project_from_bytes(&bytes).unwrap();

        assert_eq!(loaded.frame_duration_ms, 27.5);
        assert!((loaded.fps - (1000.0 / 27.5)).abs() < 0.000_001);
        assert_eq!(loaded.playback_speed_mode, PlaybackSpeedMode::Milliseconds);
        assert_eq!(loaded.frames[0].link_group, loaded.frames[1].link_group);
        assert!(std::sync::Arc::ptr_eq(
            &loaded.frames[0].cels[0].pixels,
            &loaded.frames[1].cels[0].pixels
        ));
        assert_eq!(loaded.pixel_in(1, 0, 0, 0), Rgba::new(20, 40, 60, 255));
    }
}
