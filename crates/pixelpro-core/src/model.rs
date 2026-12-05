use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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

    pub(super) fn fits(self, width: usize, height: usize) -> bool {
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

#[derive(Clone, Debug, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaybackSpeedMode {
    #[default]
    FramesPerSecond,
    Milliseconds,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpacityKeyframe {
    pub frame_index: usize,
    pub opacity: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayerEffect {
    Invert,
    Grayscale,
    Sepia,
    Brightness(i16),
    Contrast(i16),
    Posterize(u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioCue {
    pub name: String,
    pub path: String,
    pub audio_data: Vec<u8>,
    pub start_frame: usize,
    pub enabled: bool,
}

#[derive(Clone, Debug)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub opacity: u8,
    pub opacity_keyframes: Vec<OpacityKeyframe>,
    pub effects: Vec<LayerEffect>,
}

#[derive(Clone, Debug)]
pub struct Cel {
    pub pixels: Arc<Vec<Rgba>>,
}

#[derive(Clone, Debug)]
pub struct Frame {
    pub cels: Vec<Cel>,
    pub link_group: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Tile {
    pub name: String,
    pub image: PixelBuffer,
}

#[derive(Clone, Debug)]
pub struct PixelProject {
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub fps: f64,
    pub frame_duration_ms: f64,
    pub playback_speed_mode: PlaybackSpeedMode,
    pub layers: Vec<Layer>,
    pub frames: Vec<Frame>,
    pub current_frame: usize,
    pub current_layer: usize,
    pub tiles: Vec<Tile>,
    pub audio_cues: Vec<AudioCue>,
}
