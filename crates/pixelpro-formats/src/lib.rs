use flate2::read::ZlibDecoder;
use gif::{Encoder, Frame as GifFrame, Repeat};
use pixelpro_core::{Cel, Frame, Layer, PixelBuffer, PixelProject, Rgba};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

mod project_binary;

const MAX_IMPORT_DIMENSION: u32 = 4096;
const MAX_SHEET_DIMENSION: usize = 8192;
const MAX_SHEET_PIXELS: usize = 16_777_216;
const MAX_ASE_FILE_BYTES: u64 = 67_108_864;
const MAX_ASE_FRAMES: usize = 512;
const MAX_ASE_LAYERS: usize = 256;
const MAX_ASE_CEL_DIMENSION: usize = 4096;

#[derive(Clone)]
enum PendingCel {
    Pixels {
        x: i16,
        y: i16,
        opacity: u8,
        width: usize,
        height: usize,
        pixels: Vec<Rgba>,
    },
    Linked {
        frame_index: usize,
        x: i16,
        y: i16,
        opacity: u8,
    },
}

fn take<'a>(bytes: &'a [u8], offset: &mut usize, length: usize) -> Result<&'a [u8], String> {
    let end = offset
        .checked_add(length)
        .ok_or_else(|| "El archivo Aseprite contiene un tamaño inválido.".to_owned())?;
    let value = bytes
        .get(*offset..end)
        .ok_or_else(|| "El archivo Aseprite está truncado o corrupto.".to_owned())?;
    *offset = end;
    Ok(value)
}

fn read_u8(bytes: &[u8], offset: &mut usize) -> Result<u8, String> {
    Ok(take(bytes, offset, 1)?[0])
}

fn read_u16(bytes: &[u8], offset: &mut usize) -> Result<u16, String> {
    Ok(u16::from_le_bytes(
        take(bytes, offset, 2)?.try_into().unwrap(),
    ))
}

fn read_i16(bytes: &[u8], offset: &mut usize) -> Result<i16, String> {
    Ok(i16::from_le_bytes(
        take(bytes, offset, 2)?.try_into().unwrap(),
    ))
}

fn read_u32(bytes: &[u8], offset: &mut usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(
        take(bytes, offset, 4)?.try_into().unwrap(),
    ))
}

fn decode_ase_pixels(
    data: &[u8],
    width: usize,
    height: usize,
    color_depth: u16,
    palette: &[Rgba; 256],
) -> Result<Vec<Rgba>, String> {
    let channel_count = match color_depth {
        8 => 1,
        16 => 2,
        32 => 4,
        _ => {
            return Err(format!(
                "Profundidad de color Aseprite no compatible: {color_depth} bits."
            ))
        }
    };
    let expected = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(channel_count))
        .ok_or_else(|| "Los datos de un cel Aseprite superan el tamaño permitido.".to_owned())?;
    if data.len() != expected {
        return Err("Los datos de un cel Aseprite no coinciden con sus dimensiones.".to_owned());
    }
    Ok(match color_depth {
        8 => data.iter().map(|index| palette[*index as usize]).collect(),
        16 => data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pixel| Rgba([pixel[0], pixel[0], pixel[0], pixel[1]]))
            .collect(),
        32 => data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| Rgba([pixel[0], pixel[1], pixel[2], pixel[3]]))
            .collect(),
        _ => unreachable!(),
    })
}

fn decode_palette_chunk(payload: &[u8], palette: &mut [Rgba; 256]) -> Result<(), String> {
    let mut offset = 0;
    let count = read_u32(payload, &mut offset)? as usize;
    let first = read_u32(payload, &mut offset)? as usize;
    let last = read_u32(payload, &mut offset)? as usize;
    take(payload, &mut offset, 8)?;
    if count > palette.len() || first > last || last >= palette.len() || last >= count {
        return Err("La paleta del archivo Aseprite no es válida.".to_owned());
    }
    for color_slot in palette.iter_mut().take(last + 1).skip(first) {
        let flags = read_u16(payload, &mut offset)?;
        if flags & 1 != 0 {
            let name_length = read_u16(payload, &mut offset)? as usize;
            take(payload, &mut offset, name_length)?;
        }
        let color = take(payload, &mut offset, 4)?;
        *color_slot = Rgba([color[0], color[1], color[2], color[3]]);
    }
    Ok(())
}

fn resolve_ase_cel(
    frames: &[Vec<Option<PendingCel>>],
    frame_index: usize,
    layer_index: usize,
    depth: usize,
) -> Result<Option<PendingCel>, String> {
    if depth > frames.len() {
        return Err("El archivo Aseprite contiene celdas enlazadas de forma circular.".to_owned());
    }
    let Some(cel) = frames
        .get(frame_index)
        .and_then(|frame| frame.get(layer_index))
        .and_then(Option::as_ref)
    else {
        return Ok(None);
    };
    match cel {
        PendingCel::Pixels { .. } => Ok(Some(cel.clone())),
        PendingCel::Linked {
            frame_index: source_frame,
            x,
            y,
            opacity,
        } => {
            if *source_frame >= frames.len() {
                return Err("Una celda enlazada apunta a un fotograma inexistente.".to_owned());
            }
            let Some(PendingCel::Pixels {
                width,
                height,
                pixels,
                ..
            }) = resolve_ase_cel(frames, *source_frame, layer_index, depth + 1)?
            else {
                return Ok(None);
            };
            Ok(Some(PendingCel::Pixels {
                x: *x,
                y: *y,
                opacity: *opacity,
                width,
                height,
                pixels,
            }))
        }
    }
}

/// Imports Aseprite files with RGBA, grayscale-alpha, or indexed cels.
pub fn import_aseprite(path: &Path) -> Result<PixelProject, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let file_size = file.metadata().map_err(|error| error.to_string())?.len();
    if !(128..=MAX_ASE_FILE_BYTES).contains(&file_size) {
        return Err(format!(
            "El archivo Aseprite debe medir entre 128 bytes y {MAX_ASE_FILE_BYTES} bytes."
        ));
    }
    let mut bytes = Vec::with_capacity(file_size as usize);
    BufReader::new(file)
        .take(MAX_ASE_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    let name = path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("Aseprite");
    import_aseprite_from_bytes(&bytes, name)
}

pub fn import_aseprite_from_bytes(bytes: &[u8], name: &str) -> Result<PixelProject, String> {
    if !(128..=MAX_ASE_FILE_BYTES as usize).contains(&bytes.len()) {
        return Err(format!(
            "El archivo Aseprite debe medir entre 128 bytes y {MAX_ASE_FILE_BYTES} bytes."
        ));
    }
    let mut header_offset = 0;
    let declared_size = read_u32(bytes, &mut header_offset)? as usize;
    if declared_size > bytes.len() || read_u16(bytes, &mut header_offset)? != 0xA5E0 {
        return Err("La cabecera del archivo Aseprite no es válida.".to_owned());
    }
    let frame_count = read_u16(bytes, &mut header_offset)? as usize;
    let width = read_u16(bytes, &mut header_offset)? as usize;
    let height = read_u16(bytes, &mut header_offset)? as usize;
    let color_depth = read_u16(bytes, &mut header_offset)?;
    if frame_count == 0 || frame_count > MAX_ASE_FRAMES {
        return Err(format!(
            "El proyecto debe contener entre 1 y {MAX_ASE_FRAMES} fotogramas."
        ));
    }
    if width == 0 || height == 0 || width > 512 || height > 512 {
        return Err("El lienzo Aseprite debe medir como máximo 512 × 512 píxeles.".to_owned());
    }
    if !matches!(color_depth, 8 | 16 | 32) {
        return Err(format!(
            "Profundidad de color Aseprite no compatible: {color_depth} bits."
        ));
    }

    let mut layers = Vec::new();
    let mut palette = [Rgba::TRANSPARENT; 256];
    let mut pending_frames = Vec::with_capacity(frame_count);
    let mut durations = Vec::with_capacity(frame_count);
    let mut frame_offset = 128usize;
    for frame_index in 0..frame_count {
        let frame_header = bytes
            .get(frame_offset..frame_offset.saturating_add(16))
            .ok_or_else(|| "La cabecera de un fotograma Aseprite está truncada.".to_owned())?;
        let mut frame_header_offset = 0;
        let frame_size = read_u32(frame_header, &mut frame_header_offset)? as usize;
        if read_u16(frame_header, &mut frame_header_offset)? != 0xF1FA || frame_size < 16 {
            return Err("La estructura de un fotograma Aseprite no es válida.".to_owned());
        }
        let old_chunk_count = read_u16(frame_header, &mut frame_header_offset)? as u32;
        let duration_ms = read_u16(frame_header, &mut frame_header_offset)? as u32;
        take(frame_header, &mut frame_header_offset, 2)?;
        let new_chunk_count = read_u32(frame_header, &mut frame_header_offset)?;
        let chunk_count = if old_chunk_count == 0xFFFF {
            new_chunk_count
        } else {
            old_chunk_count
        } as usize;
        let frame_end = frame_offset
            .checked_add(frame_size)
            .filter(|end| *end <= declared_size && *end <= bytes.len())
            .ok_or_else(|| "El tamaño de un fotograma Aseprite no es válido.".to_owned())?;
        if chunk_count > (frame_size - 16) / 6 {
            return Err(
                "Un fotograma declara más bloques de los que caben en el archivo.".to_owned(),
            );
        }
        durations.push(if duration_ms == 0 { 100 } else { duration_ms });
        let mut cels = Vec::new();
        let mut chunk_offset = frame_offset + 16;
        for _ in 0..chunk_count {
            let chunk_header = bytes
                .get(chunk_offset..chunk_offset.saturating_add(6))
                .filter(|_| chunk_offset + 6 <= frame_end)
                .ok_or_else(|| "La cabecera de un bloque Aseprite está truncada.".to_owned())?;
            let mut chunk_header_offset = 0;
            let chunk_size = read_u32(chunk_header, &mut chunk_header_offset)? as usize;
            let chunk_type = read_u16(chunk_header, &mut chunk_header_offset)?;
            let chunk_end = chunk_offset
                .checked_add(chunk_size)
                .filter(|end| chunk_size >= 6 && *end <= frame_end)
                .ok_or_else(|| "El tamaño de un bloque Aseprite no es válido.".to_owned())?;
            let payload = &bytes[chunk_offset + 6..chunk_end];
            let mut payload_offset = 0;
            match chunk_type {
                0x2004 if frame_index == 0 => {
                    if layers.len() >= MAX_ASE_LAYERS {
                        return Err(format!(
                            "El proyecto supera el límite de {MAX_ASE_LAYERS} capas."
                        ));
                    }
                    let flags = read_u16(payload, &mut payload_offset)?;
                    let _layer_type = read_u16(payload, &mut payload_offset)?;
                    let _child_level = read_u16(payload, &mut payload_offset)?;
                    take(payload, &mut payload_offset, 4)?;
                    let _blend_mode = read_u16(payload, &mut payload_offset)?;
                    let opacity = read_u8(payload, &mut payload_offset)?;
                    take(payload, &mut payload_offset, 3)?;
                    let name_length = read_u16(payload, &mut payload_offset)? as usize;
                    let name =
                        String::from_utf8_lossy(take(payload, &mut payload_offset, name_length)?)
                            .into_owned();
                    layers.push(Layer {
                        name,
                        visible: flags & 1 != 0,
                        opacity,
                        opacity_keyframes: Vec::new(),
                        effects: Vec::new(),
                    });
                }
                0x2019 => decode_palette_chunk(payload, &mut palette)?,
                0x2005 => {
                    let layer_index = read_u16(payload, &mut payload_offset)? as usize;
                    let x = read_i16(payload, &mut payload_offset)?;
                    let y = read_i16(payload, &mut payload_offset)?;
                    let opacity = read_u8(payload, &mut payload_offset)?;
                    let cel_type = read_u16(payload, &mut payload_offset)?;
                    let _z_index = read_i16(payload, &mut payload_offset)?;
                    take(payload, &mut payload_offset, 5)?;
                    if layer_index >= MAX_ASE_LAYERS {
                        return Err("Una celda Aseprite referencia una capa no válida.".to_owned());
                    }
                    if cels.len() <= layer_index {
                        cels.resize_with(layer_index + 1, || None);
                    }
                    if cels[layer_index].is_some() {
                        return Err(
                            "Un fotograma contiene más de una celda para la misma capa.".to_owned()
                        );
                    }
                    let cel = match cel_type {
                        1 => PendingCel::Linked {
                            frame_index: read_u16(payload, &mut payload_offset)? as usize,
                            x,
                            y,
                            opacity,
                        },
                        0 | 2 => {
                            let cel_width = read_u16(payload, &mut payload_offset)? as usize;
                            let cel_height = read_u16(payload, &mut payload_offset)? as usize;
                            if cel_width == 0
                                || cel_height == 0
                                || cel_width > MAX_ASE_CEL_DIMENSION
                                || cel_height > MAX_ASE_CEL_DIMENSION
                            {
                                return Err(
                                    "Las dimensiones de una celda Aseprite no son válidas."
                                        .to_owned(),
                                );
                            }
                            let bytes_per_pixel = usize::from(color_depth / 8);
                            let expected = cel_width
                                .checked_mul(cel_height)
                                .and_then(|pixels| pixels.checked_mul(bytes_per_pixel))
                                .filter(|size| *size <= MAX_ASE_FILE_BYTES as usize)
                                .ok_or_else(|| {
                                    "Una celda Aseprite excede el tamaño permitido.".to_owned()
                                })?;
                            let cel_bytes = if cel_type == 0 {
                                let raw = take(payload, &mut payload_offset, expected)?;
                                raw.to_vec()
                            } else {
                                let compressed = &payload[payload_offset..];
                                let mut decoder = ZlibDecoder::new(compressed);
                                let mut decoded = Vec::with_capacity(expected);
                                decoder
                                    .by_ref()
                                    .take(expected as u64 + 1)
                                    .read_to_end(&mut decoded)
                                    .map_err(|error| {
                                        format!(
                                            "No se pudo descomprimir una celda Aseprite: {error}"
                                        )
                                    })?;
                                decoded
                            };
                            PendingCel::Pixels {
                                x,
                                y,
                                opacity,
                                width: cel_width,
                                height: cel_height,
                                pixels: decode_ase_pixels(
                                    &cel_bytes,
                                    cel_width,
                                    cel_height,
                                    color_depth,
                                    &palette,
                                )?,
                            }
                        }
                        _ => {
                            return Err(format!(
                                "Tipo de celda Aseprite no compatible: {cel_type}."
                            ))
                        }
                    };
                    cels[layer_index] = Some(cel);
                }
                _ => {}
            }
            chunk_offset = chunk_end;
        }
        if chunk_offset > frame_end {
            return Err(
                "Los bloques de un fotograma Aseprite exceden su tamaño declarado.".to_owned(),
            );
        }
        pending_frames.push(cels);
        frame_offset = frame_end;
    }
    if layers.is_empty() {
        let layer_count = pending_frames
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .max(1);
        if layer_count > MAX_ASE_LAYERS {
            return Err(format!(
                "El proyecto supera el límite de {MAX_ASE_LAYERS} capas."
            ));
        }
        layers.extend((0..layer_count).map(|index| Layer {
            name: format!("Capa {}", index + 1),
            visible: true,
            opacity: 255,
            opacity_keyframes: Vec::new(),
            effects: Vec::new(),
        }));
    }
    if pending_frames
        .iter()
        .any(|frame| frame.len() > layers.len())
    {
        return Err("Una celda Aseprite referencia una capa que no está declarada.".to_owned());
    }
    for frame in &mut pending_frames {
        frame.resize_with(layers.len(), || None);
    }

    let mut project = PixelProject::new(width, height)?;
    project.layers = layers;
    project.frames.clear();
    for (frame_index, duration_ms) in durations.iter().enumerate() {
        let mut frame = Frame {
            cels: (0..project.layers.len())
                .map(|_| Cel {
                    pixels: vec![Rgba::TRANSPARENT; width * height],
                })
                .collect(),
            duration_ms: *duration_ms,
        };
        for (layer_index, cel) in frame.cels.iter_mut().enumerate() {
            if let Some(PendingCel::Pixels {
                x,
                y,
                opacity,
                width: cel_width,
                height: cel_height,
                pixels,
            }) = resolve_ase_cel(&pending_frames, frame_index, layer_index, 0)?
            {
                for cy in 0..cel_height {
                    for cx in 0..cel_width {
                        let target_x = x as isize + cx as isize;
                        let target_y = y as isize + cy as isize;
                        if target_x >= 0
                            && target_y >= 0
                            && target_x < width as isize
                            && target_y < height as isize
                        {
                            let mut pixel = pixels[cy * cel_width + cx];
                            pixel.0[3] = (pixel.0[3] as u16 * opacity as u16 / 255) as u8;
                            cel.pixels[target_y as usize * width + target_x as usize] = pixel;
                        }
                    }
                }
            }
        }
        project.frames.push(frame);
    }
    let total_duration: u32 = durations.iter().sum();
    project.fps = ((frame_count as u32 * 1000) / total_duration.max(1)).clamp(1, 60);
    project.frames[0].duration_ms = durations[0];
    project.current_frame = 0;
    project.current_layer = 0;
    project.name = name.to_owned();
    project.validate()?;
    Ok(project)
}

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
    match project_binary::load_project_from_bytes(bytes) {
        Ok(project) => Ok(project),
        Err(binary_error) if !bytes.starts_with(b"PIXELPP\0") => {
            let project: PixelProject = serde_json::from_slice(bytes).map_err(|_| binary_error)?;
            project.validate()?;
            Ok(project)
        }
        Err(error) => Err(error),
    }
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
            "La imagen debe medir como máximo {MAX_IMPORT_DIMENSION} × {MAX_IMPORT_DIMENSION} píxeles."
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
            return Err("No se pudo expandir la paleta de colores del PNG.".to_owned());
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
        return Err("El fotograma solicitado no existe.".to_owned());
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
        .ok_or_else(|| "El spritesheet excede el tamaño permitido.".to_owned())?;
    let height = project
        .height
        .checked_mul(rows)
        .ok_or_else(|| "El spritesheet excede el tamaño permitido.".to_owned())?;
    if width > MAX_SHEET_DIMENSION
        || height > MAX_SHEET_DIMENSION
        || width
            .checked_mul(height)
            .is_none_or(|pixels| pixels > MAX_SHEET_PIXELS)
    {
        return Err(format!(
            "El spritesheet no puede superar {MAX_SHEET_DIMENSION} píxeles por lado."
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
            frame.delay =
                (project.frames[frame_index].duration_ms / 10).clamp(1, u16::MAX as u32) as u16;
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

    fn ase_chunk(kind: u16, payload: &[u8]) -> Vec<u8> {
        let mut chunk = Vec::new();
        chunk.extend_from_slice(&((payload.len() + 6) as u32).to_le_bytes());
        chunk.extend_from_slice(&kind.to_le_bytes());
        chunk.extend_from_slice(payload);
        chunk
    }

    fn ase_frame(duration_ms: u16, chunks: Vec<Vec<u8>>) -> Vec<u8> {
        let chunk_count = chunks.len() as u16;
        let body: Vec<u8> = chunks.into_iter().flatten().collect();
        let mut frame = Vec::new();
        frame.extend_from_slice(&((body.len() + 16) as u32).to_le_bytes());
        frame.extend_from_slice(&0xF1FAu16.to_le_bytes());
        frame.extend_from_slice(&chunk_count.to_le_bytes());
        frame.extend_from_slice(&duration_ms.to_le_bytes());
        frame.extend_from_slice(&[0; 2]);
        frame.extend_from_slice(&0u32.to_le_bytes());
        frame.extend_from_slice(&body);
        frame
    }

    fn ase_layer_chunk() -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(&1u16.to_le_bytes());
        payload.extend_from_slice(&0u16.to_le_bytes());
        payload.extend_from_slice(&0u16.to_le_bytes());
        payload.extend_from_slice(&[0; 4]);
        payload.extend_from_slice(&0u16.to_le_bytes());
        payload.push(255);
        payload.extend_from_slice(&[0; 3]);
        payload.extend_from_slice(&5u16.to_le_bytes());
        payload.extend_from_slice(b"Capa1");
        ase_chunk(0x2004, &payload)
    }

    fn ase_cel_chunk(cel_type: u16, data: &[u8]) -> Vec<u8> {
        ase_cel_chunk_with_properties(cel_type, data, 0, 0, 255)
    }

    fn ase_cel_chunk_with_properties(
        cel_type: u16,
        data: &[u8],
        x: i16,
        y: i16,
        opacity: u8,
    ) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(&0u16.to_le_bytes());
        payload.extend_from_slice(&x.to_le_bytes());
        payload.extend_from_slice(&y.to_le_bytes());
        payload.push(opacity);
        payload.extend_from_slice(&cel_type.to_le_bytes());
        payload.extend_from_slice(&0i16.to_le_bytes());
        payload.extend_from_slice(&[0; 5]);
        payload.extend_from_slice(data);
        ase_chunk(0x2005, &payload)
    }

    fn ase_test_file(frames: Vec<Vec<u8>>) -> Vec<u8> {
        ase_test_file_with_dimensions(frames, 1, 1)
    }

    fn ase_test_file_with_dimensions(frames: Vec<Vec<u8>>, width: u16, height: u16) -> Vec<u8> {
        let frame_count = frames.len() as u16;
        let mut bytes = vec![0; 128];
        bytes.extend(frames.into_iter().flatten());
        let file_size = bytes.len() as u32;
        bytes[0..4].copy_from_slice(&file_size.to_le_bytes());
        bytes[4..6].copy_from_slice(&0xA5E0u16.to_le_bytes());
        bytes[6..8].copy_from_slice(&frame_count.to_le_bytes());
        bytes[8..10].copy_from_slice(&width.to_le_bytes());
        bytes[10..12].copy_from_slice(&height.to_le_bytes());
        bytes[12..14].copy_from_slice(&32u16.to_le_bytes());
        bytes
    }

    #[test]
    fn complete_project_round_trips_as_pp() {
        let mut project = PixelProject::new(4, 2).unwrap();
        project.name = "Animación de prueba".to_owned();
        project.fps = 24;
        project.layers[0].visible = false;
        project.layers[0].opacity = 128;
        project.layers[0].opacity_keyframes = vec![OpacityKeyframe {
            frame_index: 0,
            opacity: 96,
        }];
        project.layers[0].effects = vec![LayerEffect::Brightness(12), LayerEffect::Posterize(8)];
        project.set_pixel(2, 1, Rgba::new(4, 5, 6, 255));
        assert!(project.add_tile_from_region(Region::new(2, 1, 1, 1), "Tile guardado".to_owned()));
        let mut history = History::default();
        project.add_frame(&mut history);
        project.frames[1].duration_ms = 125;
        let embedded_audio: Vec<u8> = (0..70_000).map(|value| (value * 37) as u8).collect();
        project.audio_cues.push(AudioCue {
            name: "Música".to_owned(),
            path: "audio/musica.wav".to_owned(),
            audio_data: embedded_audio.clone(),
            start_frame: 1,
            enabled: false,
        });

        let path = temp_path("pp");
        save_project(&project, &path).unwrap();
        let restored = load_project(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(restored.name, "Animación de prueba");
        assert_eq!(restored.width, 4);
        assert_eq!(restored.fps, 24);
        assert_eq!(restored.layers.len(), 1);
        assert!(!restored.layers[0].visible);
        assert_eq!(restored.layers[0].opacity, 128);
        assert_eq!(restored.layers[0].opacity_keyframes[0].opacity, 96);
        assert_eq!(restored.layers[0].effects, project.layers[0].effects);
        assert_eq!(restored.frames.len(), 2);
        assert_eq!(restored.frames[1].duration_ms, 125);
        assert_eq!(restored.current_frame, 1);
        assert_eq!(restored.pixel_in(0, 0, 2, 1), Rgba::new(4, 5, 6, 255));
        assert_eq!(restored.tiles.len(), 1);
        assert_eq!(restored.tiles[0].name, "Tile guardado");
        assert_eq!(restored.tiles[0].image.pixels[0], Rgba::new(4, 5, 6, 255));
        assert_eq!(restored.audio_cues.len(), 1);
        assert_eq!(restored.audio_cues[0].name, "Música");
        assert_eq!(restored.audio_cues[0].path, "audio/musica.wav");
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
        project.frames[0].cels[0].pixels[7] = Rgba::new(12, 34, 56, 0);

        let bytes = save_project_to_bytes(&project).unwrap();
        let restored = load_project_from_bytes(&bytes).unwrap();

        assert!(bytes.len() < 256);
        assert_eq!(restored.pixel(0, 0), Rgba::new(255, 0, 0, 255));
        assert_eq!(restored.pixel(20, 0), Rgba::new(8, 16, 32, 1));
        assert_eq!(restored.pixel(511, 511), Rgba::new(0, 0, 255, 128));
        assert_eq!(restored.pixel(7, 0), Rgba::TRANSPARENT);
    }

    #[test]
    fn legacy_json_projects_remain_importable() {
        let mut project = PixelProject::new(2, 1).unwrap();
        project.name = "Proyecto anterior".to_owned();
        project.set_pixel(1, 0, Rgba::new(20, 40, 60, 128));
        project.audio_cues.push(AudioCue {
            name: "Audio".to_owned(),
            path: "audio.wav".to_owned(),
            audio_data: vec![1, 2, 3, 4],
            start_frame: 0,
            enabled: true,
        });
        let bytes = serde_json::to_vec(&project).unwrap();

        let restored = load_project_from_bytes(&bytes).unwrap();

        assert_eq!(restored.name, "Proyecto anterior");
        assert_eq!(restored.pixel(1, 0), Rgba::new(20, 40, 60, 128));
        assert_eq!(restored.audio_cues[0].audio_data, [1, 2, 3, 4]);
    }

    #[test]
    fn incomplete_json_projects_are_rejected() {
        assert!(load_project_from_bytes(br#"{"width":1}"#).is_err());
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

    #[test]
    fn imports_raw_compressed_and_linked_aseprite_cels() {
        use flate2::write::ZlibEncoder;
        use flate2::Compression;
        use std::io::Write;

        let raw_cel_data = [255, 0, 0, 255];
        let mut raw_cel = Vec::new();
        raw_cel.extend_from_slice(&1u16.to_le_bytes());
        raw_cel.extend_from_slice(&1u16.to_le_bytes());
        raw_cel.extend_from_slice(&raw_cel_data);
        let mut compressed_encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        compressed_encoder.write_all(&[0, 255, 0, 255]).unwrap();
        let compressed = compressed_encoder.finish().unwrap();
        let mut compressed_cel = Vec::new();
        compressed_cel.extend_from_slice(&1u16.to_le_bytes());
        compressed_cel.extend_from_slice(&1u16.to_le_bytes());
        compressed_cel.extend_from_slice(&compressed);
        let linked_cel = 0u16.to_le_bytes();
        let frames = vec![
            ase_frame(80, vec![ase_layer_chunk(), ase_cel_chunk(0, &raw_cel)]),
            ase_frame(100, vec![ase_cel_chunk(2, &compressed_cel)]),
            ase_frame(120, vec![ase_cel_chunk(1, &linked_cel)]),
        ];
        let bytes = ase_test_file(frames);
        let path = temp_path("ase");
        std::fs::write(&path, bytes).unwrap();
        let project = import_aseprite(&path).unwrap();
        std::fs::remove_file(path).unwrap();

        assert!(project.name.starts_with("pixelpro-format-"));
        assert_eq!(project.layers[0].name, "Capa1");
        assert_eq!(project.frames.len(), 3);
        assert_eq!(project.frames[0].duration_ms, 80);
        assert_eq!(project.pixel_in(0, 0, 0, 0), Rgba::new(255, 0, 0, 255));
        assert_eq!(project.pixel_in(1, 0, 0, 0), Rgba::new(0, 255, 0, 255));
        assert_eq!(project.pixel_in(2, 0, 0, 0), Rgba::new(255, 0, 0, 255));
    }

    #[test]
    fn linked_aseprite_cels_keep_their_own_position_and_opacity() {
        let mut raw_cel = Vec::new();
        raw_cel.extend_from_slice(&1u16.to_le_bytes());
        raw_cel.extend_from_slice(&1u16.to_le_bytes());
        raw_cel.extend_from_slice(&[255, 0, 0, 255]);
        let frames = vec![
            ase_frame(80, vec![ase_layer_chunk(), ase_cel_chunk(0, &raw_cel)]),
            ase_frame(
                100,
                vec![ase_cel_chunk_with_properties(
                    1,
                    &0u16.to_le_bytes(),
                    1,
                    0,
                    128,
                )],
            ),
        ];
        let path = temp_path("ase");
        std::fs::write(&path, ase_test_file_with_dimensions(frames, 2, 1)).unwrap();
        let project = import_aseprite(&path).unwrap();
        std::fs::remove_file(path).unwrap();

        assert_eq!(project.pixel_in(1, 0, 0, 0), Rgba::TRANSPARENT);
        assert_eq!(project.pixel_in(1, 0, 1, 0), Rgba::new(255, 0, 0, 128));
    }

    #[test]
    fn decodes_indexed_and_grayscale_aseprite_pixels() {
        let mut payload = Vec::new();
        payload.extend_from_slice(&1u32.to_le_bytes());
        payload.extend_from_slice(&0u32.to_le_bytes());
        payload.extend_from_slice(&0u32.to_le_bytes());
        payload.extend_from_slice(&[0; 8]);
        payload.extend_from_slice(&0u16.to_le_bytes());
        payload.extend_from_slice(&[30, 60, 90, 255]);
        let mut palette = [Rgba::TRANSPARENT; 256];
        decode_palette_chunk(&payload, &mut palette).unwrap();
        assert_eq!(
            decode_ase_pixels(&[0], 1, 1, 8, &palette).unwrap(),
            [Rgba::new(30, 60, 90, 255)]
        );
        assert_eq!(
            decode_ase_pixels(&[100, 128], 1, 1, 16, &palette).unwrap(),
            [Rgba::new(100, 100, 100, 128)]
        );
    }
}
