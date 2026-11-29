#[cfg(any())]
mod legacy {
    use serde::{Deserialize, Serialize};
    use std::fs::File;
    use std::io::{BufReader, BufWriter};
    use std::path::Path;

    const MAX_DIMENSION: usize = 512;

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Rgba(pub [u8; 4]);

    impl Rgba {
        pub const TRANSPARENT: Self = Self([0, 0, 0, 0]);

        pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
            Self([r, g, b, a])
        }
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct Layer {
        pub name: String,
        pub visible: bool,
        pub opacity: u8,
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct Cel {
        pub pixels: Vec<Rgba>,
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct Frame {
        pub cels: Vec<Cel>,
        pub duration_ms: u32,
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct PixelProject {
        pub name: String,
        pub width: usize,
        pub height: usize,
        pub fps: u32,
        pub layers: Vec<Layer>,
        pub frames: Vec<Frame>,
        pub current_frame: usize,
        pub current_layer: usize,
    }

    #[derive(Clone, Debug)]
    struct Snapshot {
        project: PixelProject,
    }

    #[derive(Default)]
    pub struct History {
        undo: Vec<Snapshot>,
        redo: Vec<Snapshot>,
    }

    impl PixelProject {
        pub fn new(width: usize, height: usize) -> Result<Self, String> {
            if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
                return Err(format!(
                    "El lienzo debe medir entre 1 y {MAX_DIMENSION} píxeles por lado."
                ));
            }
            let pixel_count = width * height;
            Ok(Self {
                name: "Sin título".to_owned(),
                width,
                height,
                fps: 12,
                layers: vec![Layer {
                    name: "Capa 1".to_owned(),
                    visible: true,
                    opacity: 255,
                }],
                frames: vec![Frame {
                    cels: vec![Cel {
                        pixels: vec![Rgba::TRANSPARENT; pixel_count],
                    }],
                    duration_ms: 83,
                }],
                current_frame: 0,
                current_layer: 0,
            })
        }

        pub fn validate(&self) -> Result<(), String> {
            if self.width == 0
                || self.height == 0
                || self.width > MAX_DIMENSION
                || self.height > MAX_DIMENSION
            {
                return Err("Las dimensiones del proyecto no son válidas.".to_owned());
            }
            if self.layers.is_empty() || self.frames.is_empty() {
                return Err(
                    "El proyecto debe contener al menos una capa y un fotograma.".to_owned(),
                );
            }
            if self.current_layer >= self.layers.len() || self.current_frame >= self.frames.len() {
                return Err("La selección actual del proyecto no es válida.".to_owned());
            }
            let pixel_count = self.width * self.height;
            if self.frames.iter().any(|frame| {
                frame.cels.len() != self.layers.len()
                    || frame.cels.iter().any(|cel| cel.pixels.len() != pixel_count)
            }) {
                return Err(
                    "Los datos de capas y fotogramas no coinciden con el tamaño del lienzo."
                        .to_owned(),
                );
            }
            Ok(())
        }

        pub fn begin_edit(&mut self, history: &mut History) {
            history.undo.push(Snapshot {
                project: self.clone(),
            });
            history.redo.clear();
        }

        pub fn undo(&mut self, history: &mut History) -> bool {
            let Some(previous) = history.undo.pop() else {
                return false;
            };
            history.redo.push(Snapshot {
                project: self.clone(),
            });
            *self = previous.project;
            true
        }

        pub fn redo(&mut self, history: &mut History) -> bool {
            let Some(next) = history.redo.pop() else {
                return false;
            };
            history.undo.push(Snapshot {
                project: self.clone(),
            });
            *self = next.project;
            true
        }

        pub fn pixel(&self, x: usize, y: usize) -> Rgba {
            if x >= self.width || y >= self.height {
                return Rgba::TRANSPARENT;
            }
            self.frames[self.current_frame].cels[self.current_layer].pixels[y * self.width + x]
        }

        pub fn paint_line(
            &mut self,
            from: (usize, usize),
            to: (usize, usize),
            color: Rgba,
            brush_size: usize,
        ) {
            if brush_size == 0 {
                return;
            }
            let (mut x0, mut y0) = (from.0 as isize, from.1 as isize);
            let (x1, y1) = (to.0 as isize, to.1 as isize);
            let dx = (x1 - x0).abs();
            let sx = if x0 < x1 { 1 } else { -1 };
            let dy = -(y1 - y0).abs();
            let sy = if y0 < y1 { 1 } else { -1 };
            let mut error = dx + dy;
            loop {
                self.paint_brush(x0, y0, color, brush_size);
                if x0 == x1 && y0 == y1 {
                    break;
                }
                let twice_error = 2 * error;
                if twice_error >= dy {
                    error += dy;
                    x0 += sx;
                }
                if twice_error <= dx {
                    error += dx;
                    y0 += sy;
                }
            }
        }

        fn paint_brush(&mut self, x: isize, y: isize, color: Rgba, brush_size: usize) {
            let start = -((brush_size as isize - 1) / 2);
            for oy in start..start + brush_size as isize {
                for ox in start..start + brush_size as isize {
                    let px = x + ox;
                    let py = y + oy;
                    if px >= 0 && py >= 0 && px < self.width as isize && py < self.height as isize {
                        let index = py as usize * self.width + px as usize;
                        self.frames[self.current_frame].cels[self.current_layer].pixels[index] =
                            color;
                    }
                }
            }
        }

        pub fn fill_at(&mut self, x: usize, y: usize, color: Rgba) -> bool {
            if x >= self.width || y >= self.height {
                return false;
            }
            let start_index = y * self.width + x;
            let pixels = &mut self.frames[self.current_frame].cels[self.current_layer].pixels;
            let target = pixels[start_index];
            if target == color {
                return false;
            }
            let mut pending = vec![start_index];
            while let Some(index) = pending.pop() {
                if pixels[index] != target {
                    continue;
                }
                pixels[index] = color;
                let px = index % self.width;
                let py = index / self.width;
                if px > 0 {
                    pending.push(index - 1);
                }
                if px + 1 < self.width {
                    pending.push(index + 1);
                }
                if py > 0 {
                    pending.push(index - self.width);
                }
                if py + 1 < self.height {
                    pending.push(index + self.width);
                }
            }
            true
        }

        pub fn add_layer(&mut self, history: &mut History) {
            self.begin_edit(history);
            let name = format!("Capa {}", self.layers.len() + 1);
            self.layers.push(Layer {
                name,
                visible: true,
                opacity: 255,
            });
            for frame in &mut self.frames {
                frame.cels.push(Cel {
                    pixels: vec![Rgba::TRANSPARENT; self.width * self.height],
                });
            }
            self.current_layer = self.layers.len() - 1;
        }

        pub fn remove_current_layer(&mut self, history: &mut History) -> bool {
            if self.layers.len() <= 1 {
                return false;
            }
            self.begin_edit(history);
            self.layers.remove(self.current_layer);
            for frame in &mut self.frames {
                frame.cels.remove(self.current_layer);
            }
            self.current_layer = self.current_layer.min(self.layers.len() - 1);
            true
        }

        pub fn add_frame(&mut self, history: &mut History) {
            self.begin_edit(history);
            let mut frame = self.frames[self.current_frame].clone();
            frame.duration_ms = 1000 / self.fps.max(1);
            self.frames.insert(self.current_frame + 1, frame);
            self.current_frame += 1;
        }

        pub fn remove_current_frame(&mut self, history: &mut History) -> bool {
            if self.frames.len() <= 1 {
                return false;
            }
            self.begin_edit(history);
            self.frames.remove(self.current_frame);
            self.current_frame = self.current_frame.min(self.frames.len() - 1);
            true
        }

        pub fn composite(&self, frame_index: usize) -> Vec<Rgba> {
            let Some(frame) = self.frames.get(frame_index) else {
                return vec![Rgba::TRANSPARENT; self.width * self.height];
            };
            let mut output = vec![Rgba::TRANSPARENT; self.width * self.height];
            for (layer, cel) in self.layers.iter().zip(&frame.cels) {
                if !layer.visible || layer.opacity == 0 {
                    continue;
                }
                for (dst, src) in output.iter_mut().zip(&cel.pixels) {
                    let src_alpha = src.0[3] as u32 * layer.opacity as u32 / 255;
                    if src_alpha == 0 {
                        continue;
                    }
                    let dst_alpha = dst.0[3] as u32;
                    let remaining_dst_alpha = dst_alpha * (255 - src_alpha) / 255;
                    let out_alpha = src_alpha + remaining_dst_alpha;
                    for channel in 0..3 {
                        let premultiplied = src.0[channel] as u32 * src_alpha
                            + dst.0[channel] as u32 * remaining_dst_alpha;
                        dst.0[channel] = (premultiplied / out_alpha).min(255) as u8;
                    }
                    dst.0[3] = out_alpha.min(255) as u8;
                }
            }
            output
        }

        pub fn to_json(&self) -> Result<Vec<u8>, String> {
            self.validate()?;
            serde_json::to_vec_pretty(self).map_err(|error| error.to_string())
        }

        pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
            let project: Self = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
            project.validate()?;
            Ok(project)
        }

        pub fn save(&self, path: &Path) -> Result<(), String> {
            let bytes = self.to_json()?;
            let file = File::create(path).map_err(|error| error.to_string())?;
            let mut writer = BufWriter::new(file);
            std::io::Write::write_all(&mut writer, &bytes).map_err(|error| error.to_string())
        }

        pub fn load(path: &Path) -> Result<Self, String> {
            let file = File::open(path).map_err(|error| error.to_string())?;
            let mut reader = BufReader::new(file);
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut reader, &mut bytes)
                .map_err(|error| error.to_string())?;
            Self::from_json(&bytes)
        }

        pub fn export_png(&self, path: &Path) -> Result<(), String> {
            self.validate()?;
            let pixels = self.composite(self.current_frame);
            let rgba: Vec<u8> = pixels.into_iter().flat_map(|pixel| pixel.0).collect();
            let file = File::create(path).map_err(|error| error.to_string())?;
            let writer = BufWriter::new(file);
            let mut encoder = png::Encoder::new(writer, self.width as u32, self.height as u32);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut png_writer = encoder.write_header().map_err(|error| error.to_string())?;
            png_writer
                .write_image_data(&rgba)
                .map_err(|error| error.to_string())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn stroke_can_be_undone_and_redone() {
            let mut project = PixelProject::new(8, 8).unwrap();
            let mut history = History::default();
            project.begin_edit(&mut history);
            project.paint_line((1, 2), (5, 2), Rgba::new(240, 40, 30, 255), 1);
            assert_eq!(project.pixel(3, 2), Rgba::new(240, 40, 30, 255));
            assert!(project.undo(&mut history));
            assert_eq!(project.pixel(3, 2), Rgba::TRANSPARENT);
            assert!(project.redo(&mut history));
            assert_eq!(project.pixel(3, 2), Rgba::new(240, 40, 30, 255));
        }

        #[test]
        fn fill_respects_color_boundaries() {
            let mut project = PixelProject::new(3, 3).unwrap();
            let black = Rgba::new(0, 0, 0, 255);
            let white = Rgba::new(255, 255, 255, 255);
            project.paint_line((1, 0), (1, 2), black, 1);
            assert!(project.fill_at(0, 0, white));
            assert_eq!(project.pixel(0, 2), white);
            assert_eq!(project.pixel(2, 1), Rgba::TRANSPARENT);
        }

        #[test]
        fn frames_and_layers_keep_cels_aligned() {
            let mut project = PixelProject::new(4, 4).unwrap();
            let mut history = History::default();
            project.add_layer(&mut history);
            project.add_frame(&mut history);
            project.validate().unwrap();
            assert_eq!(project.layers.len(), 2);
            assert_eq!(project.frames.len(), 2);
            assert_eq!(project.frames[0].cels.len(), 2);
            assert_eq!(project.frames[1].cels.len(), 2);
        }

        #[test]
        fn project_round_trips_as_json() {
            let mut project = PixelProject::new(4, 2).unwrap();
            project.paint_line((2, 1), (2, 1), Rgba::new(4, 5, 6, 255), 1);
            let restored = PixelProject::from_json(&project.to_json().unwrap()).unwrap();
            assert_eq!(restored.width, 4);
            assert_eq!(restored.pixel(2, 1), Rgba::new(4, 5, 6, 255));
        }

        #[test]
        fn png_export_writes_the_active_composite() {
            use std::time::{SystemTime, UNIX_EPOCH};

            let mut project = PixelProject::new(2, 1).unwrap();
            project.paint_line((0, 0), (0, 0), Rgba::new(255, 0, 0, 255), 1);
            let unique_id = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::current_dir()
                .unwrap()
                .join("target")
                .join(format!("pixelpro-export-{unique_id}.png"));

            project.export_png(&path).unwrap();
            let decoder = png::Decoder::new(File::open(&path).unwrap());
            let mut reader = decoder.read_info().unwrap();
            let mut buffer = vec![0; reader.output_buffer_size()];
            let info = reader.next_frame(&mut buffer).unwrap();
            let exported = buffer[..info.buffer_size()].to_vec();
            std::fs::remove_file(path).unwrap();

            assert_eq!(info.width, 2);
            assert_eq!(info.height, 1);
            assert_eq!(info.color_type, png::ColorType::Rgba);
            assert_eq!(exported, [255, 0, 0, 255, 0, 0, 0, 0]);
        }

        #[test]
        fn rejects_invalid_dimensions_and_project_shapes() {
            assert!(PixelProject::new(0, 16).is_err());
            let mut project = PixelProject::new(2, 2).unwrap();
            project.frames[0].cels[0].pixels.pop();
            assert!(project.validate().is_err());
        }
    }
}

pub use pixelpro_core::*;
pub use pixelpro_formats as formats;
