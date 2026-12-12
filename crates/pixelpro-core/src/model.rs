use std::ops::{Index, IndexMut, Range};
use std::sync::Arc;

const CEL_PIXEL_CHUNK_SIZE: usize = 4096;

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

#[derive(Clone, Debug)]
pub struct PixelData {
    base: Option<Arc<Vec<Rgba>>>,
    chunks: Vec<Option<Arc<Vec<Rgba>>>>,
    len: usize,
    unmaterialized_chunks: usize,
}

impl PixelData {
    pub fn new(pixels: Vec<Rgba>) -> Self {
        let len = pixels.len();
        let chunk_count = len.div_ceil(CEL_PIXEL_CHUNK_SIZE);
        Self {
            base: Some(Arc::new(pixels)),
            chunks: vec![None; chunk_count],
            len,
            unmaterialized_chunks: chunk_count,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, index: usize) -> Option<&Rgba> {
        if index >= self.len {
            return None;
        }
        Some(&self[index])
    }

    pub fn iter(&self) -> impl Iterator<Item = &Rgba> {
        self.chunks
            .iter()
            .enumerate()
            .flat_map(move |(chunk_index, chunk)| self.chunk_slice(chunk_index, chunk).iter())
    }

    pub fn fill(&mut self, color: Rgba) {
        self.base = Some(Arc::new(vec![color; self.len]));
        self.chunks.fill(None);
        self.unmaterialized_chunks = self.chunks.len();
    }

    pub fn copy_range_to(&self, range: Range<usize>, destination: &mut [Rgba]) {
        assert!(range.start <= range.end && range.end <= self.len);
        assert_eq!(range.len(), destination.len());

        let mut source_index = range.start;
        let mut destination_index = 0;
        while source_index < range.end {
            let chunk_index = source_index / CEL_PIXEL_CHUNK_SIZE;
            let chunk_offset = source_index % CEL_PIXEL_CHUNK_SIZE;
            let chunk = self.chunk_slice(chunk_index, &self.chunks[chunk_index]);
            let count = (range.end - source_index).min(chunk.len() - chunk_offset);
            destination[destination_index..destination_index + count]
                .copy_from_slice(&chunk[chunk_offset..chunk_offset + count]);
            source_index += count;
            destination_index += count;
        }
    }

    pub fn for_each_chunk_in_range(&self, range: Range<usize>, mut visit: impl FnMut(&[Rgba])) {
        assert!(range.start <= range.end && range.end <= self.len);

        let mut source_index = range.start;
        while source_index < range.end {
            let chunk_index = source_index / CEL_PIXEL_CHUNK_SIZE;
            let chunk_offset = source_index % CEL_PIXEL_CHUNK_SIZE;
            let chunk = self.chunk_slice(chunk_index, &self.chunks[chunk_index]);
            let count = (range.end - source_index).min(chunk.len() - chunk_offset);
            visit(&chunk[chunk_offset..chunk_offset + count]);
            source_index += count;
        }
    }

    pub(crate) fn for_each_storage_allocation(&self, mut visit: impl FnMut(*const (), usize)) {
        visit((self as *const Self).cast(), std::mem::size_of::<Self>());
        if self.chunks.capacity() > 0 {
            visit(
                self.chunks.as_ptr().cast(),
                self.chunks.capacity() * std::mem::size_of::<Option<Arc<Vec<Rgba>>>>(),
            );
        }
        if let Some(base) = &self.base {
            visit(
                Arc::as_ptr(base).cast(),
                base.capacity() * std::mem::size_of::<Rgba>(),
            );
        }
        for chunk in self.chunks.iter().flatten() {
            visit(
                Arc::as_ptr(chunk).cast(),
                chunk.capacity() * std::mem::size_of::<Rgba>(),
            );
        }
    }

    fn chunk_slice<'a>(
        &'a self,
        chunk_index: usize,
        chunk: &'a Option<Arc<Vec<Rgba>>>,
    ) -> &'a [Rgba] {
        if let Some(chunk) = chunk {
            return chunk;
        }

        let start = chunk_index * CEL_PIXEL_CHUNK_SIZE;
        let end = (start + CEL_PIXEL_CHUNK_SIZE).min(self.len);
        &self
            .base
            .as_ref()
            .expect("la cel conserva los bloques base")[start..end]
    }

    fn chunk_mut(&mut self, chunk_index: usize) -> &mut Vec<Rgba> {
        if self.chunks[chunk_index].is_none() {
            let start = chunk_index * CEL_PIXEL_CHUNK_SIZE;
            let end = (start + CEL_PIXEL_CHUNK_SIZE).min(self.len);
            let copied = self
                .base
                .as_ref()
                .expect("la cel conserva los bloques base")[start..end]
                .to_vec();
            self.chunks[chunk_index] = Some(Arc::new(copied));
            self.unmaterialized_chunks -= 1;
            if self.unmaterialized_chunks == 0 {
                self.base = None;
            }
        }
        Arc::make_mut(
            self.chunks[chunk_index]
                .as_mut()
                .expect("el bloque se acaba de crear"),
        )
    }
}

impl Index<usize> for PixelData {
    type Output = Rgba;

    fn index(&self, index: usize) -> &Self::Output {
        assert!(index < self.len, "índice de píxel fuera de rango");
        let chunk_index = index / CEL_PIXEL_CHUNK_SIZE;
        let chunk_offset = index % CEL_PIXEL_CHUNK_SIZE;
        &self.chunk_slice(chunk_index, &self.chunks[chunk_index])[chunk_offset]
    }
}

impl IndexMut<usize> for PixelData {
    fn index_mut(&mut self, index: usize) -> &mut Self::Output {
        assert!(index < self.len, "índice de píxel fuera de rango");
        let chunk_index = index / CEL_PIXEL_CHUNK_SIZE;
        let chunk_offset = index % CEL_PIXEL_CHUNK_SIZE;
        &mut self.chunk_mut(chunk_index)[chunk_offset]
    }
}

impl PartialEq for PixelData {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.iter().eq(other.iter())
    }
}

impl Eq for PixelData {}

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
    pub pixels: Arc<PixelData>,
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

#[cfg(test)]
mod pixel_data_tests {
    use super::*;

    #[test]
    fn edits_at_chunk_boundaries_preserve_shared_pixel_data() {
        let pixels = (0..CEL_PIXEL_CHUNK_SIZE * 2)
            .map(|index| Rgba::new(index as u8, (index >> 8) as u8, 0, 255))
            .collect();
        let original = PixelData::new(pixels);
        let mut edited = original.clone();
        let replacement_left = Rgba::new(1, 2, 3, 255);
        let replacement_right = Rgba::new(4, 5, 6, 255);

        edited[CEL_PIXEL_CHUNK_SIZE - 1] = replacement_left;
        edited[CEL_PIXEL_CHUNK_SIZE] = replacement_right;

        assert_ne!(original[CEL_PIXEL_CHUNK_SIZE - 1], replacement_left);
        assert_ne!(original[CEL_PIXEL_CHUNK_SIZE], replacement_right);
        assert_eq!(edited[CEL_PIXEL_CHUNK_SIZE - 1], replacement_left);
        assert_eq!(edited[CEL_PIXEL_CHUNK_SIZE], replacement_right);

        let mut copied = [Rgba::TRANSPARENT; 2];
        edited.copy_range_to(
            CEL_PIXEL_CHUNK_SIZE - 1..CEL_PIXEL_CHUNK_SIZE + 1,
            &mut copied,
        );
        assert_eq!(copied, [replacement_left, replacement_right]);

        let mut visited = Vec::new();
        edited.for_each_chunk_in_range(
            CEL_PIXEL_CHUNK_SIZE - 1..CEL_PIXEL_CHUNK_SIZE + 1,
            |chunk| visited.extend_from_slice(chunk),
        );
        assert_eq!(visited, copied);
    }

    #[test]
    fn equality_ignores_internal_chunk_layout() {
        let pixels = vec![Rgba::new(10, 20, 30, 255); CEL_PIXEL_CHUNK_SIZE];
        let original = PixelData::new(pixels);
        let mut edited = original.clone();

        edited[0] = original[0];

        assert_eq!(original, edited);
    }
}
