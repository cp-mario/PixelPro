use serde::{Deserialize, Serialize};

pub const MAX_DIMENSION: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const TRANSPARENT: Self = Self([0, 0, 0, 0]);

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a])
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrushShape {
    #[default]
    Square,
    Circle,
}

pub fn brush_shape_contains_pixel(x: usize, y: usize, size: usize, shape: BrushShape) -> bool {
    if size == 0 || x >= size || y >= size {
        return false;
    }
    if shape == BrushShape::Square {
        return true;
    }

    let dx = x as f64 * 2.0 - size.saturating_sub(1) as f64;
    let dy = y as f64 * 2.0 - size.saturating_sub(1) as f64;
    let radius = (size / 2 * 2) as f64;
    dx * dx + dy * dy <= radius * radius
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Region {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl Region {
    pub const fn new(x: usize, y: usize, width: usize, height: usize) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn fits(self, width: usize, height: usize) -> bool {
        self.width > 0
            && self.height > 0
            && self
                .x
                .checked_add(self.width)
                .is_some_and(|right| right <= width)
            && self
                .y
                .checked_add(self.height)
                .is_some_and(|bottom| bottom <= height)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelBuffer {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Rgba>,
}

impl PixelBuffer {
    pub fn new(width: usize, height: usize, pixels: Vec<Rgba>) -> Result<Self, String> {
        if width == 0 || height == 0 || width.checked_mul(height) != Some(pixels.len()) {
            return Err("Las dimensiones y los píxeles de la imagen no coinciden.".to_owned());
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFilter {
    Invert,
    Grayscale,
    Sepia,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transform {
    FlipHorizontal,
    FlipVertical,
    RotateClockwise,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpacityKeyframe {
    pub frame_index: usize,
    pub opacity: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayerEffect {
    Invert,
    Grayscale,
    Sepia,
    Brightness(i16),
    Contrast(i16),
    Posterize(u8),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioCue {
    pub name: String,
    pub path: String,
    #[serde(default, with = "base64_audio", skip_serializing_if = "Vec::is_empty")]
    pub audio_data: Vec<u8>,
    pub start_frame: usize,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

mod base64_audio {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(bytes: &Vec<u8>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<u8>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let encoded = String::deserialize(deserializer)?;
        STANDARD.decode(encoded).map_err(serde::de::Error::custom)
    }
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub opacity: u8,
    #[serde(default)]
    pub opacity_keyframes: Vec<OpacityKeyframe>,
    #[serde(default)]
    pub effects: Vec<LayerEffect>,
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
pub struct Tile {
    pub name: String,
    pub image: PixelBuffer,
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
    #[serde(default)]
    pub tiles: Vec<Tile>,
    #[serde(default)]
    pub audio_cues: Vec<AudioCue>,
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
                opacity_keyframes: Vec::new(),
                effects: Vec::new(),
            }],
            frames: vec![Frame {
                cels: vec![Cel {
                    pixels: vec![Rgba::TRANSPARENT; pixel_count],
                }],
                duration_ms: 83,
            }],
            current_frame: 0,
            current_layer: 0,
            tiles: Vec::new(),
            audio_cues: Vec::new(),
        })
    }

    pub fn resize_canvas(&mut self, width: usize, height: usize) -> Result<(), String> {
        if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
            return Err(format!(
                "El lienzo debe medir entre 1 y {MAX_DIMENSION} píxeles por lado."
            ));
        }
        if width == self.width && height == self.height {
            return Ok(());
        }

        let copied_width = self.width.min(width);
        let copied_height = self.height.min(height);
        for frame in &mut self.frames {
            for cel in &mut frame.cels {
                let mut pixels = vec![Rgba::TRANSPARENT; width * height];
                for y in 0..copied_height {
                    let old_row = y * self.width;
                    let new_row = y * width;
                    pixels[new_row..new_row + copied_width]
                        .copy_from_slice(&cel.pixels[old_row..old_row + copied_width]);
                }
                cel.pixels = pixels;
            }
        }
        self.width = width;
        self.height = height;
        Ok(())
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
            return Err("El proyecto debe contener al menos una capa y un fotograma.".to_owned());
        }
        if self.current_layer >= self.layers.len() || self.current_frame >= self.frames.len() {
            return Err("La selección actual del proyecto no es válida.".to_owned());
        }
        if self.layers.iter().any(|layer| {
            layer
                .opacity_keyframes
                .iter()
                .any(|keyframe| keyframe.frame_index >= self.frames.len())
                || layer
                    .opacity_keyframes
                    .windows(2)
                    .any(|pair| pair[0].frame_index >= pair[1].frame_index)
        }) {
            return Err(
                "Las claves de opacidad deben estar ordenadas y apuntar a fotogramas existentes."
                    .to_owned(),
            );
        }
        if self
            .audio_cues
            .iter()
            .any(|cue| cue.path.trim().is_empty() || cue.start_frame >= self.frames.len())
        {
            return Err(
                "Una pista de audio tiene una ruta o un fotograma inicial no válido.".to_owned(),
            );
        }
        if self.tiles.iter().any(|tile| {
            tile.image.width == 0
                || tile.image.height == 0
                || tile.image.width > MAX_DIMENSION
                || tile.image.height > MAX_DIMENSION
                || tile.image.width.checked_mul(tile.image.height) != Some(tile.image.pixels.len())
        }) {
            return Err("Los datos de uno o más tiles no son válidos.".to_owned());
        }
        let pixel_count = self.width * self.height;
        if self.frames.iter().any(|frame| {
            frame.cels.len() != self.layers.len()
                || frame.cels.iter().any(|cel| cel.pixels.len() != pixel_count)
        }) {
            return Err(
                "Los datos de capas y fotogramas no coinciden con el tamaño del lienzo.".to_owned(),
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
        self.pixel_in(self.current_frame, self.current_layer, x, y)
    }

    pub fn pixel_in(&self, frame: usize, layer: usize, x: usize, y: usize) -> Rgba {
        if x >= self.width || y >= self.height {
            return Rgba::TRANSPARENT;
        }
        self.frames
            .get(frame)
            .and_then(|frame| frame.cels.get(layer))
            .and_then(|cel| cel.pixels.get(y * self.width + x))
            .copied()
            .unwrap_or(Rgba::TRANSPARENT)
    }

    pub fn set_pixel(&mut self, x: usize, y: usize, color: Rgba) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let index = y * self.width + x;
        self.frames[self.current_frame].cels[self.current_layer].pixels[index] = color;
        true
    }

    pub fn paint_line(
        &mut self,
        from: (usize, usize),
        to: (usize, usize),
        color: Rgba,
        brush_size: usize,
    ) {
        self.paint_line_with_shape(from, to, color, brush_size, BrushShape::Square);
    }

    pub fn paint_line_with_shape(
        &mut self,
        from: (usize, usize),
        to: (usize, usize),
        color: Rgba,
        brush_size: usize,
        brush_shape: BrushShape,
    ) {
        if brush_size == 0 {
            return;
        }
        let full_canvas_brush_size =
            self.width
                .max(self.height)
                .saturating_mul(match brush_shape {
                    BrushShape::Square => 2,
                    BrushShape::Circle => 3,
                });
        if from.0 < self.width
            && from.1 < self.height
            && to.0 < self.width
            && to.1 < self.height
            && brush_size >= full_canvas_brush_size
        {
            self.frames[self.current_frame].cels[self.current_layer]
                .pixels
                .fill(color);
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
            self.paint_brush(x0 as i128, y0 as i128, color, brush_size, brush_shape);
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

    pub fn paint_line_signed(
        &mut self,
        from: (isize, isize),
        to: (isize, isize),
        color: Rgba,
        brush_size: usize,
    ) -> bool {
        self.paint_line_signed_with_shape(from, to, color, brush_size, BrushShape::Square)
    }

    pub fn paint_line_signed_with_shape(
        &mut self,
        from: (isize, isize),
        to: (isize, isize),
        color: Rgba,
        brush_size: usize,
        brush_shape: BrushShape,
    ) -> bool {
        if brush_size == 0 {
            return false;
        }
        let full_canvas_brush_size =
            self.width
                .max(self.height)
                .saturating_mul(match brush_shape {
                    BrushShape::Square => 2,
                    BrushShape::Circle => 3,
                });
        if brush_size >= full_canvas_brush_size
            && from.0 >= 0
            && from.1 >= 0
            && from.0 < self.width as isize
            && from.1 < self.height as isize
        {
            self.frames[self.current_frame].cels[self.current_layer]
                .pixels
                .fill(color);
            return true;
        }

        let (mut x0, mut y0) = (from.0 as i128, from.1 as i128);
        let (x1, y1) = (to.0 as i128, to.1 as i128);
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut error = dx + dy;
        let mut painted = false;
        loop {
            painted |= self.paint_brush(x0, y0, color, brush_size, brush_shape);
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
        painted
    }

    fn paint_brush(
        &mut self,
        x: i128,
        y: i128,
        color: Rgba,
        brush_size: usize,
        brush_shape: BrushShape,
    ) -> bool {
        if brush_size == 0 {
            return false;
        }
        let size = brush_size as i128;
        let offset = (size - 1) / 2;
        let brush_left = x - offset;
        let brush_top = y - offset;
        let left = brush_left.clamp(0, self.width as i128) as usize;
        let top = brush_top.clamp(0, self.height as i128) as usize;
        let right = (brush_left + size).clamp(0, self.width as i128) as usize;
        let bottom = (brush_top + size).clamp(0, self.height as i128) as usize;
        if left == right || top == bottom {
            return false;
        }
        for py in top..bottom {
            for px in left..right {
                let local_x = (px as i128 - brush_left) as usize;
                let local_y = (py as i128 - brush_top) as usize;
                if !brush_shape_contains_pixel(local_x, local_y, brush_size, brush_shape) {
                    continue;
                }
                let index = py * self.width + px;
                self.frames[self.current_frame].cels[self.current_layer].pixels[index] = color;
            }
        }
        true
    }

    pub fn draw_rectangle(
        &mut self,
        from: (usize, usize),
        to: (usize, usize),
        color: Rgba,
        filled: bool,
    ) {
        let left = from.0.min(to.0).min(self.width - 1);
        let right = from.0.max(to.0).min(self.width - 1);
        let top = from.1.min(to.1).min(self.height - 1);
        let bottom = from.1.max(to.1).min(self.height - 1);
        for y in top..=bottom {
            for x in left..=right {
                if filled || x == left || x == right || y == top || y == bottom {
                    self.set_pixel(x, y, color);
                }
            }
        }
    }

    pub fn draw_ellipse(
        &mut self,
        from: (usize, usize),
        to: (usize, usize),
        color: Rgba,
        filled: bool,
    ) {
        let left = from.0.min(to.0).min(self.width - 1);
        let right = from.0.max(to.0).min(self.width - 1);
        let top = from.1.min(to.1).min(self.height - 1);
        let bottom = from.1.max(to.1).min(self.height - 1);
        let center_x = (left + right) as f32 / 2.0;
        let center_y = (top + bottom) as f32 / 2.0;
        let radius_x = ((right - left + 1) as f32 / 2.0).max(0.5);
        let radius_y = ((bottom - top + 1) as f32 / 2.0).max(0.5);
        for y in top..=bottom {
            for x in left..=right {
                let dx = (x as f32 - center_x) / radius_x;
                let dy = (y as f32 - center_y) / radius_y;
                let distance = dx * dx + dy * dy;
                if distance <= 1.0 && (filled || distance >= 0.65) {
                    self.set_pixel(x, y, color);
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

    pub fn copy_region(&self, region: Region) -> Option<PixelBuffer> {
        if !region.fits(self.width, self.height) {
            return None;
        }
        let mut pixels = Vec::with_capacity(region.width * region.height);
        for y in region.y..region.y + region.height {
            let start = y * self.width + region.x;
            pixels.extend_from_slice(
                &self.frames[self.current_frame].cels[self.current_layer].pixels
                    [start..start + region.width],
            );
        }
        Some(PixelBuffer {
            width: region.width,
            height: region.height,
            pixels,
        })
    }

    pub fn cut_region(&mut self, region: Region) -> Option<PixelBuffer> {
        let buffer = self.copy_region(region)?;
        for y in region.y..region.y + region.height {
            for x in region.x..region.x + region.width {
                self.set_pixel(x, y, Rgba::TRANSPARENT);
            }
        }
        Some(buffer)
    }

    pub fn paste_pixels(&mut self, x: usize, y: usize, buffer: &PixelBuffer) -> bool {
        if buffer.width.checked_mul(buffer.height) != Some(buffer.pixels.len()) {
            return false;
        }
        let mut changed = false;
        for source_y in 0..buffer.height {
            for source_x in 0..buffer.width {
                let target_x = x.saturating_add(source_x);
                let target_y = y.saturating_add(source_y);
                if target_x < self.width && target_y < self.height {
                    let color = buffer.pixels[source_y * buffer.width + source_x];
                    self.set_pixel(target_x, target_y, color);
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn transform_region(&mut self, region: Region, transform: Transform) -> bool {
        let Some(source) = self.copy_region(region) else {
            return false;
        };
        let (new_width, new_height) = match transform {
            Transform::RotateClockwise => (source.height, source.width),
            Transform::FlipHorizontal | Transform::FlipVertical => (source.width, source.height),
        };
        let mut transformed = vec![Rgba::TRANSPARENT; new_width * new_height];
        for source_y in 0..source.height {
            for source_x in 0..source.width {
                let (target_x, target_y) = match transform {
                    Transform::FlipHorizontal => (source.width - 1 - source_x, source_y),
                    Transform::FlipVertical => (source_x, source.height - 1 - source_y),
                    Transform::RotateClockwise => (source.height - 1 - source_y, source_x),
                };
                transformed[target_y * new_width + target_x] =
                    source.pixels[source_y * source.width + source_x];
            }
        }
        for y in region.y..region.y + region.height {
            for x in region.x..region.x + region.width {
                self.set_pixel(x, y, Rgba::TRANSPARENT);
            }
        }
        self.paste_pixels(
            region.x,
            region.y,
            &PixelBuffer {
                width: new_width,
                height: new_height,
                pixels: transformed,
            },
        )
    }

    pub fn apply_filter(&mut self, filter: PixelFilter, region: Option<Region>) -> bool {
        let region = region.unwrap_or(Region::new(0, 0, self.width, self.height));
        if !region.fits(self.width, self.height) {
            return false;
        }
        for y in region.y..region.y + region.height {
            for x in region.x..region.x + region.width {
                let mut color = self.pixel(x, y);
                if color.0[3] == 0 {
                    continue;
                }
                match filter {
                    PixelFilter::Invert => {
                        for channel in &mut color.0[..3] {
                            *channel = 255 - *channel;
                        }
                    }
                    PixelFilter::Grayscale => {
                        let gray = (color.0[0] as u16 * 30
                            + color.0[1] as u16 * 59
                            + color.0[2] as u16 * 11)
                            / 100;
                        color.0[..3].fill(gray as u8);
                    }
                    PixelFilter::Sepia => {
                        let [red, green, blue] =
                            [color.0[0] as u32, color.0[1] as u32, color.0[2] as u32];
                        color.0[0] = ((red * 393 + green * 769 + blue * 189) / 1000).min(255) as u8;
                        color.0[1] = ((red * 349 + green * 686 + blue * 168) / 1000).min(255) as u8;
                        color.0[2] = ((red * 272 + green * 534 + blue * 131) / 1000).min(255) as u8;
                    }
                }
                self.set_pixel(x, y, color);
            }
        }
        true
    }

    pub fn set_opacity_keyframe(
        &mut self,
        layer_index: usize,
        frame_index: usize,
        opacity: u8,
    ) -> bool {
        let Some(layer) = self.layers.get_mut(layer_index) else {
            return false;
        };
        if frame_index >= self.frames.len() {
            return false;
        }
        match layer
            .opacity_keyframes
            .binary_search_by_key(&frame_index, |keyframe| keyframe.frame_index)
        {
            Ok(index) => layer.opacity_keyframes[index].opacity = opacity,
            Err(index) => layer.opacity_keyframes.insert(
                index,
                OpacityKeyframe {
                    frame_index,
                    opacity,
                },
            ),
        }
        true
    }

    pub fn remove_opacity_keyframe(&mut self, layer_index: usize, frame_index: usize) -> bool {
        let Some(layer) = self.layers.get_mut(layer_index) else {
            return false;
        };
        let Ok(index) = layer
            .opacity_keyframes
            .binary_search_by_key(&frame_index, |keyframe| keyframe.frame_index)
        else {
            return false;
        };
        layer.opacity_keyframes.remove(index);
        true
    }

    pub fn add_audio_cue(&mut self, cue: AudioCue) -> bool {
        if cue.path.trim().is_empty() || cue.start_frame >= self.frames.len() {
            return false;
        }
        self.audio_cues.push(cue);
        true
    }

    pub fn add_layer_effect(&mut self, layer_index: usize, effect: LayerEffect) -> bool {
        let Some(layer) = self.layers.get_mut(layer_index) else {
            return false;
        };
        layer.effects.push(effect);
        true
    }

    pub fn remove_layer_effect(&mut self, layer_index: usize, effect_index: usize) -> bool {
        let Some(layer) = self.layers.get_mut(layer_index) else {
            return false;
        };
        if effect_index >= layer.effects.len() {
            return false;
        }
        layer.effects.remove(effect_index);
        true
    }

    pub fn layer_opacity_at(&self, layer_index: usize, frame_index: usize) -> u8 {
        let Some(layer) = self.layers.get(layer_index) else {
            return 0;
        };
        Self::opacity_at(layer, frame_index)
    }

    fn opacity_at(layer: &Layer, frame_index: usize) -> u8 {
        let mut previous = None;
        for keyframe in &layer.opacity_keyframes {
            if keyframe.frame_index == frame_index {
                return keyframe.opacity;
            }
            if keyframe.frame_index > frame_index {
                let (previous_frame, previous_opacity) = previous.unwrap_or((0, layer.opacity));
                let span = keyframe.frame_index - previous_frame;
                let offset = frame_index.saturating_sub(previous_frame);
                let start = previous_opacity as u32;
                let end = keyframe.opacity as u32;
                return if end >= start {
                    (start + (end - start) * offset as u32 / span as u32) as u8
                } else {
                    (start - (start - end) * offset as u32 / span as u32) as u8
                };
            }
            previous = Some((keyframe.frame_index, keyframe.opacity));
        }
        previous
            .map(|(_, opacity)| opacity)
            .unwrap_or(layer.opacity)
    }

    fn apply_layer_effects(mut color: Rgba, effects: &[LayerEffect]) -> Rgba {
        if color.0[3] == 0 {
            return color;
        }
        for effect in effects {
            match effect {
                LayerEffect::Invert => {
                    for channel in &mut color.0[..3] {
                        *channel = 255 - *channel;
                    }
                }
                LayerEffect::Grayscale => {
                    let gray =
                        (color.0[0] as u16 * 30 + color.0[1] as u16 * 59 + color.0[2] as u16 * 11)
                            / 100;
                    color.0[..3].fill(gray as u8);
                }
                LayerEffect::Sepia => {
                    let [red, green, blue] =
                        [color.0[0] as u32, color.0[1] as u32, color.0[2] as u32];
                    color.0[0] = ((red * 393 + green * 769 + blue * 189) / 1000).min(255) as u8;
                    color.0[1] = ((red * 349 + green * 686 + blue * 168) / 1000).min(255) as u8;
                    color.0[2] = ((red * 272 + green * 534 + blue * 131) / 1000).min(255) as u8;
                }
                LayerEffect::Brightness(amount) => {
                    for channel in &mut color.0[..3] {
                        *channel = (*channel as i16 + *amount).clamp(0, 255) as u8;
                    }
                }
                LayerEffect::Contrast(amount) => {
                    for channel in &mut color.0[..3] {
                        let adjusted = (*channel as i32 - 128) * (100 + *amount as i32) / 100 + 128;
                        *channel = adjusted.clamp(0, 255) as u8;
                    }
                }
                LayerEffect::Posterize(levels) => {
                    let levels = (*levels).clamp(2, 255) as u16;
                    for channel in &mut color.0[..3] {
                        let quantized = (*channel as u16 * (levels - 1) + 127) / 255;
                        *channel = (quantized * 255 / (levels - 1)) as u8;
                    }
                }
            }
        }
        color
    }

    pub fn add_layer(&mut self, history: &mut History) {
        self.begin_edit(history);
        let name = format!("Capa {}", self.layers.len() + 1);
        self.layers.push(Layer {
            name,
            visible: true,
            opacity: 255,
            opacity_keyframes: Vec::new(),
            effects: Vec::new(),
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

    pub fn move_layer(&mut self, from: usize, to: usize) -> bool {
        if from >= self.layers.len() || to >= self.layers.len() || from == to {
            return false;
        }
        self.layers.swap(from, to);
        for frame in &mut self.frames {
            frame.cels.swap(from, to);
        }
        self.current_layer = to;
        true
    }

    pub fn add_tile_from_region(&mut self, region: Region, name: String) -> bool {
        let Some(image) = self.copy_region(region) else {
            return false;
        };
        self.tiles.push(Tile { name, image });
        true
    }

    pub fn stamp_tile(&mut self, tile_index: usize, x: usize, y: usize) -> bool {
        let Some(tile) = self.tiles.get(tile_index) else {
            return false;
        };
        self.paste_pixels(x, y, &tile.image.clone())
    }

    pub fn add_frame(&mut self, history: &mut History) {
        self.begin_edit(history);
        let mut frame = self.frames[self.current_frame].clone();
        frame.duration_ms = 1000 / self.fps.max(1);
        let inserted_index = self.current_frame + 1;
        self.frames.insert(inserted_index, frame);
        for layer in &mut self.layers {
            for keyframe in &mut layer.opacity_keyframes {
                if keyframe.frame_index >= inserted_index {
                    keyframe.frame_index += 1;
                }
            }
        }
        for cue in &mut self.audio_cues {
            if cue.start_frame >= inserted_index {
                cue.start_frame += 1;
            }
        }
        self.current_frame += 1;
    }

    pub fn remove_current_frame(&mut self, history: &mut History) -> bool {
        if self.frames.len() <= 1 {
            return false;
        }
        self.begin_edit(history);
        let removed_index = self.current_frame;
        self.frames.remove(removed_index);
        for layer in &mut self.layers {
            layer.opacity_keyframes.retain_mut(|keyframe| {
                if keyframe.frame_index == removed_index {
                    false
                } else {
                    if keyframe.frame_index > removed_index {
                        keyframe.frame_index -= 1;
                    }
                    true
                }
            });
        }
        self.audio_cues.retain_mut(|cue| {
            if cue.start_frame == removed_index {
                false
            } else {
                if cue.start_frame > removed_index {
                    cue.start_frame -= 1;
                }
                true
            }
        });
        self.current_frame = self.current_frame.min(self.frames.len() - 1);
        true
    }

    pub fn composite(&self, frame_index: usize) -> Vec<Rgba> {
        let Some(frame) = self.frames.get(frame_index) else {
            return vec![Rgba::TRANSPARENT; self.width * self.height];
        };
        let mut output = vec![Rgba::TRANSPARENT; self.width * self.height];
        for (layer, cel) in self.layers.iter().zip(&frame.cels) {
            let opacity = Self::opacity_at(layer, frame_index);
            if !layer.visible || opacity == 0 {
                continue;
            }
            for (dst, source) in output.iter_mut().zip(&cel.pixels) {
                let src = Self::apply_layer_effects(*source, &layer.effects);
                *dst = Self::composite_over(*dst, src, opacity);
            }
        }
        output
    }

    pub fn composite_region(&self, frame_index: usize, region: Region) -> Vec<Rgba> {
        if !region.fits(self.width, self.height) {
            return Vec::new();
        }
        let Some(pixel_count) = region.width.checked_mul(region.height) else {
            return Vec::new();
        };
        let Some(frame) = self.frames.get(frame_index) else {
            return vec![Rgba::TRANSPARENT; pixel_count];
        };
        let mut output = vec![Rgba::TRANSPARENT; pixel_count];
        for (layer, cel) in self.layers.iter().zip(&frame.cels) {
            let opacity = Self::opacity_at(layer, frame_index);
            if !layer.visible || opacity == 0 {
                continue;
            }
            for row in 0..region.height {
                let source_start = (region.y + row) * self.width + region.x;
                let output_start = row * region.width;
                for (dst, source) in output[output_start..output_start + region.width]
                    .iter_mut()
                    .zip(&cel.pixels[source_start..source_start + region.width])
                {
                    let source = Self::apply_layer_effects(*source, &layer.effects);
                    *dst = Self::composite_over(*dst, source, opacity);
                }
            }
        }
        output
    }

    pub fn composite_pixel(&self, frame_index: usize, x: usize, y: usize) -> Rgba {
        if x >= self.width || y >= self.height {
            return Rgba::TRANSPARENT;
        }
        let Some(frame) = self.frames.get(frame_index) else {
            return Rgba::TRANSPARENT;
        };
        let index = y * self.width + x;
        self.layers
            .iter()
            .zip(&frame.cels)
            .filter(|(layer, _)| layer.visible)
            .fold(Rgba::TRANSPARENT, |dst, (layer, cel)| {
                let opacity = Self::opacity_at(layer, frame_index);
                if opacity == 0 {
                    return dst;
                }
                let source = Self::apply_layer_effects(cel.pixels[index], &layer.effects);
                Self::composite_over(dst, source, opacity)
            })
    }

    fn composite_over(dst: Rgba, source: Rgba, opacity: u8) -> Rgba {
        let src_alpha = source.0[3] as u32 * opacity as u32 / 255;
        if src_alpha == 0 {
            return dst;
        }
        let dst_alpha = dst.0[3] as u32;
        let remaining_dst_alpha = dst_alpha * (255 - src_alpha) / 255;
        let out_alpha = src_alpha + remaining_dst_alpha;
        let mut output = dst;
        for channel in 0..3 {
            let premultiplied =
                source.0[channel] as u32 * src_alpha + dst.0[channel] as u32 * remaining_dst_alpha;
            output.0[channel] = (premultiplied / out_alpha).min(255) as u8;
        }
        output.0[3] = out_alpha.min(255) as u8;
        output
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
    fn resizing_canvas_preserves_the_top_left_and_clears_cropped_pixels() {
        let mut project = PixelProject::new(3, 2).unwrap();
        let first = Rgba::new(240, 40, 30, 255);
        let cropped = Rgba::new(20, 120, 220, 255);
        project.set_pixel(0, 0, first);
        project.set_pixel(2, 1, cropped);

        project.resize_canvas(4, 3).unwrap();
        assert_eq!((project.width, project.height), (4, 3));
        assert_eq!(project.pixel(0, 0), first);
        assert_eq!(project.pixel(2, 1), cropped);
        assert_eq!(project.pixel(3, 2), Rgba::TRANSPARENT);

        project.resize_canvas(2, 1).unwrap();
        assert_eq!((project.width, project.height), (2, 1));
        assert_eq!(project.pixel(0, 0), first);
        assert_eq!(project.pixel(1, 0), Rgba::TRANSPARENT);
        assert!(project.validate().is_ok());
    }

    #[test]
    fn resizing_canvas_rejects_invalid_dimensions_without_changing_it() {
        let mut project = PixelProject::new(3, 2).unwrap();
        assert!(project.resize_canvas(0, 2).is_err());
        assert!(project.resize_canvas(3, MAX_DIMENSION + 1).is_err());
        assert_eq!((project.width, project.height), (3, 2));
        assert!(project.validate().is_ok());
    }

    #[test]
    fn canvas_dimensions_accept_4096_and_reject_larger_values() {
        let project = PixelProject::new(4096, 1).unwrap();
        assert!(project.validate().is_ok());
        assert!(PixelProject::new(1, 4096).is_ok());
        assert!(PixelProject::new(4097, 1).is_err());
        assert!(PixelProject::new(1, 4097).is_err());
    }

    #[test]
    fn composite_region_matches_the_same_area_of_the_full_composite() {
        let mut project = PixelProject::new(4, 3).unwrap();
        let color = Rgba::new(240, 40, 30, 180);
        project.set_pixel(2, 1, color);
        let region = Region::new(1, 1, 2, 2);

        let expected = [
            project.composite(0)[5],
            project.composite(0)[6],
            project.composite(0)[9],
            project.composite(0)[10],
        ];
        assert_eq!(project.composite_region(0, region), expected);
        assert!(project
            .composite_region(0, Region::new(3, 2, 2, 2))
            .is_empty());
    }

    #[test]
    fn circular_brush_paints_a_round_footprint_and_square_is_default() {
        assert_eq!(BrushShape::default(), BrushShape::Square);

        let mut project = PixelProject::new(5, 5).unwrap();
        let color = Rgba::new(240, 40, 30, 255);
        project.paint_line_with_shape((2, 2), (2, 2), color, 5, BrushShape::Circle);

        assert_eq!(project.pixel(2, 2), color);
        assert_eq!(project.pixel(2, 0), color);
        assert_eq!(project.pixel(0, 0), Rgba::TRANSPARENT);
    }

    #[test]
    fn circular_brush_uses_a_pixelated_five_by_five_mask() {
        let mut project = PixelProject::new(5, 5).unwrap();
        let color = Rgba::new(240, 40, 30, 255);
        project.paint_line_with_shape((2, 2), (2, 2), color, 5, BrushShape::Circle);

        let expected = [
            [false, false, true, false, false],
            [false, true, true, true, false],
            [true, true, true, true, true],
            [false, true, true, true, false],
            [false, false, true, false, false],
        ];
        for (y, row) in expected.iter().enumerate() {
            for (x, painted) in row.iter().enumerate() {
                assert_eq!(project.pixel(x, y) == color, *painted, "pixel ({x}, {y})");
            }
        }
    }

    #[test]
    fn very_large_brush_is_clipped_to_canvas_without_overflow() {
        let mut project = PixelProject::new(4, 3).unwrap();
        let color = Rgba::new(240, 40, 30, 255);
        project.paint_line((1, 1), (1, 1), color, usize::MAX);

        assert!(project.composite(0).iter().all(|pixel| *pixel == color));
    }

    #[test]
    fn composite_pixel_matches_full_composite_and_handles_out_of_bounds() {
        let mut project = PixelProject::new(2, 1).unwrap();
        let color = Rgba::new(240, 40, 30, 192);
        project.set_pixel(1, 0, color);

        let composite = project.composite(0);
        assert_eq!(project.composite_pixel(0, 0, 0), composite[0]);
        assert_eq!(project.composite_pixel(0, 1, 0), composite[1]);
        assert_eq!(project.composite_pixel(0, 2, 0), Rgba::TRANSPARENT);
        assert_eq!(project.composite_pixel(1, 0, 0), Rgba::TRANSPARENT);
    }

    #[test]
    fn brush_started_outside_canvas_still_paints_the_overlapping_pixels() {
        let mut project = PixelProject::new(4, 3).unwrap();
        let color = Rgba::new(240, 40, 30, 255);

        assert!(project.paint_line_signed((-1, 1), (-1, 1), color, 3));

        assert_eq!(project.pixel(0, 0), color);
        assert_eq!(project.pixel(0, 1), color);
        assert_eq!(project.pixel(0, 2), color);
        assert_eq!(project.pixel(1, 1), Rgba::TRANSPARENT);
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
    fn selected_region_can_be_copied_and_rotated() {
        let mut project = PixelProject::new(4, 3).unwrap();
        let red = Rgba::new(255, 0, 0, 255);
        let blue = Rgba::new(0, 0, 255, 255);
        project.set_pixel(0, 0, red);
        project.set_pixel(1, 0, blue);
        let selection = Region::new(0, 0, 2, 1);
        let copied = project.copy_region(selection).unwrap();
        assert_eq!(copied.pixels, [red, blue]);
        assert!(project.transform_region(selection, Transform::RotateClockwise));
        assert_eq!(project.pixel(0, 0), red);
        assert_eq!(project.pixel(0, 1), blue);
        assert_eq!(project.pixel(1, 0), Rgba::TRANSPARENT);
    }

    #[test]
    fn filters_keep_transparency_and_only_change_selected_region() {
        let mut project = PixelProject::new(2, 1).unwrap();
        let opaque = Rgba::new(40, 80, 120, 255);
        project.set_pixel(0, 0, opaque);
        assert!(project.apply_filter(PixelFilter::Invert, Some(Region::new(0, 0, 1, 1))));
        assert_eq!(project.pixel(0, 0), Rgba::new(215, 175, 135, 255));
        assert_eq!(project.pixel(1, 0), Rgba::TRANSPARENT);
    }

    #[test]
    fn shapes_are_clipped_to_canvas() {
        let mut project = PixelProject::new(3, 3).unwrap();
        let white = Rgba::new(255, 255, 255, 255);
        project.draw_rectangle((0, 0), (2, 2), white, false);
        assert_eq!(project.pixel(1, 1), Rgba::TRANSPARENT);
        assert_eq!(project.pixel(2, 2), white);
    }

    #[test]
    fn layer_reordering_keeps_cels_attached_to_their_layer() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();
        let red = Rgba::new(255, 0, 0, 255);
        project.set_pixel(0, 0, red);
        project.add_layer(&mut history);
        project.set_pixel(0, 0, Rgba::new(0, 0, 255, 255));
        assert!(project.move_layer(0, 1));
        assert_eq!(project.layers[1].name, "Capa 1");
        assert_eq!(project.pixel_in(0, 1, 0, 0), red);
        assert_eq!(project.pixel_in(0, 0, 0, 0), Rgba::new(0, 0, 255, 255));
    }

    #[test]
    fn tiles_can_be_created_from_selection_and_stamped() {
        let mut project = PixelProject::new(3, 1).unwrap();
        let red = Rgba::new(255, 0, 0, 255);
        project.set_pixel(0, 0, red);
        assert!(project.add_tile_from_region(Region::new(0, 0, 1, 1), "Rojo".to_owned()));
        assert!(project.stamp_tile(0, 2, 0));
        assert_eq!(project.pixel(2, 0), red);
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
    fn rejects_invalid_dimensions_and_project_shapes() {
        assert!(PixelProject::new(0, 16).is_err());
        let mut project = PixelProject::new(2, 2).unwrap();
        project.frames[0].cels[0].pixels.pop();
        assert!(project.validate().is_err());
        assert!(PixelBuffer::new(2, 2, vec![Rgba::TRANSPARENT]).is_err());
    }

    #[test]
    fn opacity_keyframes_interpolate_and_follow_inserted_frames() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();
        project.set_pixel(0, 0, Rgba::new(200, 100, 50, 255));
        project.add_frame(&mut history);
        project.add_frame(&mut history);
        project.set_opacity_keyframe(0, 0, 0);
        project.set_opacity_keyframe(0, 2, 255);
        assert_eq!(project.layer_opacity_at(0, 1), 127);
        assert_eq!(project.composite(1)[0].0[3], 127);
        project.current_frame = 0;
        project.add_frame(&mut history);
        assert_eq!(project.layers[0].opacity_keyframes[1].frame_index, 3);
        project.validate().unwrap();
    }

    #[test]
    fn layer_effects_are_non_destructive_and_compose_in_order() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let source = Rgba::new(40, 80, 120, 255);
        project.set_pixel(0, 0, source);
        assert!(project.add_layer_effect(0, LayerEffect::Invert));
        assert_eq!(project.composite(0)[0], Rgba::new(215, 175, 135, 255));
        assert_eq!(project.pixel(0, 0), source);
        assert!(project.remove_layer_effect(0, 0));
        assert_eq!(project.composite(0)[0], source);
    }

    #[test]
    fn audio_cues_track_frame_insertions_and_removals() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();
        project.add_frame(&mut history);
        assert!(project.add_audio_cue(AudioCue {
            name: "fx.wav".to_owned(),
            path: "fx.wav".to_owned(),
            audio_data: Vec::new(),
            start_frame: 1,
            enabled: true,
        }));
        project.current_frame = 0;
        project.add_frame(&mut history);
        assert_eq!(project.audio_cues[0].start_frame, 2);
        project.current_frame = 2;
        assert!(project.remove_current_frame(&mut history));
        assert!(project.audio_cues.is_empty());
        project.validate().unwrap();
    }
}
