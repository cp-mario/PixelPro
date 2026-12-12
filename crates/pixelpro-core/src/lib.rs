pub const MAX_DIMENSION: usize = 4096;

mod geometry;
mod history;
mod model;
pub use geometry::for_each_line_point;
pub use history::History;
pub use model::*;

use std::collections::HashMap;
use std::sync::Arc;

fn mask_contains(mask: &[u64], index: usize) -> bool {
    mask.get(index / u64::BITS as usize)
        .is_some_and(|word| word & (1_u64 << (index % u64::BITS as usize)) != 0)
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
            fps: 12.0,
            frame_duration_ms: 1000.0 / 12.0,
            playback_speed_mode: PlaybackSpeedMode::FramesPerSecond,
            layers: vec![Layer {
                name: "Capa 1".to_owned(),
                visible: true,
                opacity: 255,
                opacity_keyframes: Vec::new(),
                effects: Vec::new(),
            }],
            frames: vec![Frame {
                cels: vec![Cel {
                    pixels: Arc::new(PixelData::new(vec![Rgba::TRANSPARENT; pixel_count])),
                }],
                link_group: None,
            }],
            current_frame: 0,
            current_layer: 0,
            tiles: Vec::new(),
            audio_cues: Vec::new(),
        })
    }

    pub fn set_fps(&mut self, fps: f64) {
        self.fps = if fps.is_finite() {
            fps.clamp(0.01, 1_000.0)
        } else {
            12.0
        };
        self.frame_duration_ms = 1000.0 / self.fps;
    }

    pub fn set_frame_duration_ms(&mut self, duration_ms: f64) {
        self.frame_duration_ms = if duration_ms.is_finite() {
            duration_ms.clamp(1.0, 100_000.0)
        } else {
            1000.0 / 12.0
        };
        self.fps = 1000.0 / self.frame_duration_ms;
    }

    pub fn set_playback_speed_mode(&mut self, mode: PlaybackSpeedMode) {
        if self.playback_speed_mode == mode {
            return;
        }
        self.playback_speed_mode = mode;
    }

    pub fn playback_frame_duration_ns(&self) -> u64 {
        (self.frame_duration_ms * 1_000_000.0).round().max(1.0) as u64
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
                    cel.pixels.copy_range_to(
                        old_row..old_row + copied_width,
                        &mut pixels[new_row..new_row + copied_width],
                    );
                }
                cel.pixels = Arc::new(PixelData::new(pixels));
            }
        }
        self.width = width;
        self.height = height;
        self.sync_all_linked_cels();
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
        if !self.fps.is_finite()
            || self.fps <= 0.0
            || !self.frame_duration_ms.is_finite()
            || self.frame_duration_ms <= 0.0
        {
            return Err("La velocidad de reproducción del proyecto no es válida.".to_owned());
        }
        let mut link_group_counts = HashMap::new();
        for group in self.frames.iter().filter_map(|frame| frame.link_group) {
            *link_group_counts.entry(group).or_insert(0usize) += 1;
        }
        if link_group_counts.values().any(|count| *count < 2) {
            return Err("Un enlace de imagen debe incluir al menos dos fotogramas.".to_owned());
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
        self.set_pixel_raw(index, color);
        self.sync_linked_cels(self.current_frame);
        true
    }

    fn set_pixel_raw(&mut self, index: usize, color: Rgba) {
        Arc::make_mut(&mut self.frames[self.current_frame].cels[self.current_layer].pixels)
            [index] = color;
    }

    fn sync_linked_cels(&mut self, frame_index: usize) {
        let Some(group) = self
            .frames
            .get(frame_index)
            .and_then(|frame| frame.link_group)
        else {
            return;
        };
        let source_cels: Vec<_> = self.frames[frame_index]
            .cels
            .iter()
            .map(|cel| Arc::clone(&cel.pixels))
            .collect();
        for frame in &mut self.frames {
            if frame.link_group == Some(group) {
                for (cel, pixels) in frame.cels.iter_mut().zip(&source_cels) {
                    cel.pixels = Arc::clone(pixels);
                }
            }
        }
    }

    fn sync_all_linked_cels(&mut self) {
        let mut synced_groups = Vec::new();
        for frame_index in 0..self.frames.len() {
            let Some(group) = self.frames[frame_index].link_group else {
                continue;
            };
            if synced_groups.contains(&group) {
                continue;
            }
            self.sync_linked_cels(frame_index);
            synced_groups.push(group);
        }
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
            Arc::make_mut(&mut self.frames[self.current_frame].cels[self.current_layer].pixels)
                .fill(color);
            self.sync_linked_cels(self.current_frame);
            return;
        }
        for_each_line_point(
            (from.0 as isize, from.1 as isize),
            (to.0 as isize, to.1 as isize),
            |x, y| {
                self.paint_brush(x, y, color, brush_size, brush_shape, None);
            },
        );
        self.sync_linked_cels(self.current_frame);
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
        self.paint_line_signed_with_shape_mask(from, to, color, brush_size, brush_shape, None)
    }

    pub fn paint_line_signed_with_shape_mask(
        &mut self,
        from: (isize, isize),
        to: (isize, isize),
        color: Rgba,
        brush_size: usize,
        brush_shape: BrushShape,
        selection_mask: Option<&[u64]>,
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
        if selection_mask.is_none()
            && brush_size >= full_canvas_brush_size
            && from.0 >= 0
            && from.1 >= 0
            && from.0 < self.width as isize
            && from.1 < self.height as isize
        {
            Arc::make_mut(&mut self.frames[self.current_frame].cels[self.current_layer].pixels)
                .fill(color);
            self.sync_linked_cels(self.current_frame);
            return true;
        }

        let mut painted = false;
        for_each_line_point(from, to, |x, y| {
            painted |= self.paint_brush(x, y, color, brush_size, brush_shape, selection_mask);
        });
        if painted {
            self.sync_linked_cels(self.current_frame);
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
        selection_mask: Option<&[u64]>,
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
        let pixels =
            Arc::make_mut(&mut self.frames[self.current_frame].cels[self.current_layer].pixels);
        for py in top..bottom {
            for px in left..right {
                let local_x = (px as i128 - brush_left) as usize;
                let local_y = (py as i128 - brush_top) as usize;
                if !brush_shape_contains_pixel(local_x, local_y, brush_size, brush_shape) {
                    continue;
                }
                let index = py * self.width + px;
                if selection_mask.is_some_and(|mask| !mask_contains(mask, index)) {
                    continue;
                }
                pixels[index] = color;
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
                    self.set_pixel_raw(y * self.width + x, color);
                }
            }
        }
        self.sync_linked_cels(self.current_frame);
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
                    self.set_pixel_raw(y * self.width + x, color);
                }
            }
        }
        self.sync_linked_cels(self.current_frame);
    }

    pub fn fill_at(&mut self, x: usize, y: usize, color: Rgba) -> bool {
        self.fill_at_with_mask(x, y, color, None)
    }

    pub fn fill_at_with_mask(
        &mut self,
        x: usize,
        y: usize,
        color: Rgba,
        selection_mask: Option<&[u64]>,
    ) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let start_index = y * self.width + x;
        if selection_mask.is_some_and(|mask| !mask_contains(mask, start_index)) {
            return false;
        }
        let pixels =
            Arc::make_mut(&mut self.frames[self.current_frame].cels[self.current_layer].pixels);
        let target = pixels[start_index];
        if target == color {
            return false;
        }
        let mut pending = vec![start_index];
        while let Some(index) = pending.pop() {
            if pixels[index] != target
                || selection_mask.is_some_and(|mask| !mask_contains(mask, index))
            {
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
        self.sync_linked_cels(self.current_frame);
        true
    }

    pub fn apply_destructive_effect(
        &mut self,
        effect: &LayerEffect,
        region: Option<Region>,
        selection_mask: Option<&[u64]>,
    ) -> bool {
        let region = region.unwrap_or(Region::new(0, 0, self.width, self.height));
        if !region.fits(self.width, self.height) {
            return false;
        }
        let mut changed = false;
        for y in region.y..region.y + region.height {
            for x in region.x..region.x + region.width {
                let index = y * self.width + x;
                if selection_mask.is_some_and(|mask| !mask_contains(mask, index)) {
                    continue;
                }
                let color = self.frames[self.current_frame].cels[self.current_layer].pixels[index];
                let transformed = Self::apply_layer_effects(color, std::slice::from_ref(effect));
                if transformed != color {
                    self.set_pixel_raw(index, transformed);
                    changed = true;
                }
            }
        }
        if changed {
            self.sync_linked_cels(self.current_frame);
        }
        changed
    }

    pub fn copy_region(&self, region: Region) -> Option<PixelBuffer> {
        if !region.fits(self.width, self.height) {
            return None;
        }
        let mut pixels = vec![Rgba::TRANSPARENT; region.width * region.height];
        for y in region.y..region.y + region.height {
            let start = y * self.width + region.x;
            let output_start = (y - region.y) * region.width;
            self.frames[self.current_frame].cels[self.current_layer]
                .pixels
                .copy_range_to(
                    start..start + region.width,
                    &mut pixels[output_start..output_start + region.width],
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
        self.clear_region_with_mask(region, None);
        Some(buffer)
    }

    pub fn clear_region_with_mask(
        &mut self,
        region: Region,
        selection_mask: Option<&[u64]>,
    ) -> bool {
        if !region.fits(self.width, self.height) {
            return false;
        }
        let mut changed = false;
        for y in region.y..region.y + region.height {
            for x in region.x..region.x + region.width {
                let index = y * self.width + x;
                if selection_mask.is_some_and(|mask| !mask_contains(mask, index))
                    || self.frames[self.current_frame].cels[self.current_layer].pixels[index]
                        == Rgba::TRANSPARENT
                {
                    continue;
                }
                self.set_pixel_raw(index, Rgba::TRANSPARENT);
                changed = true;
            }
        }
        if changed {
            self.sync_linked_cels(self.current_frame);
        }
        changed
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
                    self.set_pixel_raw(target_y * self.width + target_x, color);
                    changed = true;
                }
            }
        }
        if changed {
            self.sync_linked_cels(self.current_frame);
        }
        changed
    }

    pub fn transform_region(&mut self, region: Region, transform: Transform) -> bool {
        self.transform_region_with_mask(region, transform, None)
    }

    pub fn transform_region_with_mask(
        &mut self,
        region: Region,
        transform: Transform,
        selection_mask: Option<&[u64]>,
    ) -> bool {
        let Some(source) = self.copy_region(region) else {
            return false;
        };
        let mut source = source;
        if let Some(mask) = selection_mask {
            for source_y in 0..source.height {
                for source_x in 0..source.width {
                    let index = (region.y + source_y) * self.width + region.x + source_x;
                    if !mask_contains(mask, index) {
                        source.pixels[source_y * source.width + source_x] = Rgba::TRANSPARENT;
                    }
                }
            }
        }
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
                let index = y * self.width + x;
                if selection_mask.is_none_or(|mask| mask_contains(mask, index)) {
                    self.set_pixel_raw(index, Rgba::TRANSPARENT);
                }
            }
        }
        let mut changed = false;
        for target_y in 0..new_height {
            for target_x in 0..new_width {
                let x = region.x + target_x;
                let y = region.y + target_y;
                if x >= self.width || y >= self.height {
                    continue;
                }
                let index = y * self.width + x;
                if selection_mask.is_some_and(|mask| !mask_contains(mask, index)) {
                    continue;
                }
                self.set_pixel_raw(index, transformed[target_y * new_width + target_x]);
                changed = true;
            }
        }
        if changed {
            self.sync_linked_cels(self.current_frame);
        }
        changed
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
                self.set_pixel_raw(y * self.width + x, color);
            }
        }
        self.sync_linked_cels(self.current_frame);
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
        let mut name_index = 1;
        while self
            .layers
            .iter()
            .any(|layer| layer.name == format!("Capa {name_index}"))
        {
            name_index += 1;
        }
        let name = format!("Capa {name_index}");
        self.layers.push(Layer {
            name,
            visible: true,
            opacity: 255,
            opacity_keyframes: Vec::new(),
            effects: Vec::new(),
        });
        for frame in &mut self.frames {
            frame.cels.push(Cel {
                pixels: Arc::new(PixelData::new(vec![
                    Rgba::TRANSPARENT;
                    self.width * self.height
                ])),
            });
        }
        self.current_layer = self.layers.len() - 1;
    }

    pub fn duplicate_current_layer(&mut self, history: &mut History) -> bool {
        let layer_index = self.current_layer;
        let Some(mut duplicate) = self.layers.get(layer_index).cloned() else {
            return false;
        };
        if self
            .frames
            .iter()
            .any(|frame| frame.cels.get(layer_index).is_none())
        {
            return false;
        }

        let name_base = format!("{} copia", duplicate.name);
        let mut name = name_base.clone();
        let mut suffix = 2;
        while self.layers.iter().any(|layer| layer.name == name) {
            name = format!("{name_base} {suffix}");
            suffix += 1;
        }
        duplicate.name = name;

        self.begin_edit(history);
        self.layers.insert(layer_index + 1, duplicate);
        for frame in &mut self.frames {
            let cel = frame.cels[layer_index].clone();
            frame.cels.insert(layer_index + 1, cel);
        }
        self.current_layer = layer_index + 1;
        true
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
        let layer = self.layers.remove(from);
        self.layers.insert(to, layer);
        for frame in &mut self.frames {
            let cel = frame.cels.remove(from);
            frame.cels.insert(to, cel);
        }
        self.current_layer = Self::moved_index(self.current_layer, from, to);
        true
    }

    pub fn move_layer_effect(&mut self, layer_index: usize, from: usize, to: usize) -> bool {
        let Some(layer) = self.layers.get_mut(layer_index) else {
            return false;
        };
        if from >= layer.effects.len() || to >= layer.effects.len() || from == to {
            return false;
        }
        layer.effects.swap(from, to);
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
        let frame = Frame {
            cels: self
                .layers
                .iter()
                .map(|_| Cel {
                    pixels: Arc::new(PixelData::new(vec![
                        Rgba::TRANSPARENT;
                        self.width * self.height
                    ])),
                })
                .collect(),
            link_group: None,
        };
        self.insert_frame_after_current(frame, history);
    }

    pub fn clone_current_frame(&mut self, history: &mut History) {
        let mut frame = self.frames[self.current_frame].clone();
        frame.link_group = None;
        self.insert_frame_after_current(frame, history);
    }

    pub fn link_frames(
        &mut self,
        first_frame: usize,
        second_frame: usize,
        history: &mut History,
    ) -> bool {
        if first_frame >= self.frames.len() || second_frame >= self.frames.len() {
            return false;
        }
        let first_group = self.frames[first_frame].link_group;
        let second_group = self.frames[second_frame].link_group;
        if first_frame == second_frame || first_group.is_some() && first_group == second_group {
            return false;
        }

        let group = first_group.or(second_group).or_else(|| {
            let mut candidate = 0;
            while self
                .frames
                .iter()
                .any(|frame| frame.link_group == Some(candidate))
            {
                candidate = candidate.checked_add(1)?;
            }
            Some(candidate)
        });
        let Some(group) = group else {
            return false;
        };

        self.begin_edit(history);
        for frame in &mut self.frames {
            if frame.link_group == first_group && first_group.is_some()
                || frame.link_group == second_group && second_group.is_some()
            {
                frame.link_group = Some(group);
            }
        }
        self.frames[first_frame].link_group = Some(group);
        self.frames[second_frame].link_group = Some(group);
        self.sync_linked_cels(first_frame);
        true
    }

    pub fn unlink_frame(&mut self, frame_index: usize, history: &mut History) -> bool {
        let Some(group) = self
            .frames
            .get(frame_index)
            .and_then(|frame| frame.link_group)
        else {
            return false;
        };
        self.begin_edit(history);
        self.frames[frame_index].link_group = None;
        if self
            .frames
            .iter()
            .filter(|frame| frame.link_group == Some(group))
            .count()
            <= 1
        {
            for frame in &mut self.frames {
                if frame.link_group == Some(group) {
                    frame.link_group = None;
                }
            }
        }
        true
    }

    fn insert_frame_after_current(&mut self, frame: Frame, history: &mut History) {
        self.begin_edit(history);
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
        self.clear_singleton_link_groups();
        self.current_frame = self.current_frame.min(self.frames.len() - 1);
        true
    }

    pub fn move_frame(&mut self, from: usize, to: usize, history: &mut History) -> bool {
        if from >= self.frames.len() || to >= self.frames.len() || from == to {
            return false;
        }
        self.begin_edit(history);
        let frame = self.frames.remove(from);
        self.frames.insert(to, frame);
        for layer in &mut self.layers {
            for keyframe in &mut layer.opacity_keyframes {
                keyframe.frame_index = Self::moved_index(keyframe.frame_index, from, to);
            }
            layer
                .opacity_keyframes
                .sort_by_key(|keyframe| keyframe.frame_index);
        }
        for cue in &mut self.audio_cues {
            cue.start_frame = Self::moved_index(cue.start_frame, from, to);
        }
        self.current_frame = Self::moved_index(self.current_frame, from, to);
        true
    }

    fn moved_index(index: usize, from: usize, to: usize) -> usize {
        if index == from {
            to
        } else if from < to && index > from && index <= to {
            index - 1
        } else if from > to && index >= to && index < from {
            index + 1
        } else {
            index
        }
    }

    fn clear_singleton_link_groups(&mut self) {
        let mut group_counts = HashMap::new();
        for group in self.frames.iter().filter_map(|frame| frame.link_group) {
            *group_counts.entry(group).or_insert(0usize) += 1;
        }
        for frame in &mut self.frames {
            if frame
                .link_group
                .is_some_and(|group| group_counts.get(&group) == Some(&1))
            {
                frame.link_group = None;
            }
        }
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
            for (dst, source) in output.iter_mut().zip(cel.pixels.iter()) {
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
                let mut output_index = output_start;
                cel.pixels.for_each_chunk_in_range(
                    source_start..source_start + region.width,
                    |pixels| {
                        for source in pixels {
                            let source = Self::apply_layer_effects(*source, &layer.effects);
                            let dst = &mut output[output_index];
                            *dst = Self::composite_over(*dst, source, opacity);
                            output_index += 1;
                        }
                    },
                );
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
    fn snapshots_share_cel_pixels_until_the_cel_is_edited() {
        use std::sync::Arc;

        let mut project = PixelProject::new(8, 8).unwrap();
        let mut history = History::default();
        let original_pixels = project.frames[0].cels[0].pixels.clone();

        project.begin_edit(&mut history);
        assert!(Arc::ptr_eq(
            &original_pixels,
            &project.frames[0].cels[0].pixels
        ));

        let color = Rgba::new(240, 40, 30, 255);
        project.set_pixel(1, 1, color);
        assert!(!Arc::ptr_eq(
            &original_pixels,
            &project.frames[0].cels[0].pixels
        ));
        assert_eq!(original_pixels[9], Rgba::TRANSPARENT);
        assert!(project.undo(&mut history));
        assert_eq!(project.pixel(1, 1), Rgba::TRANSPARENT);
        assert!(Arc::ptr_eq(
            &original_pixels,
            &project.frames[0].cels[0].pixels
        ));
        assert!(project.redo(&mut history));
        assert_eq!(project.pixel(1, 1), color);
    }

    #[test]
    fn history_retains_at_most_sixty_four_snapshots() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();

        for _ in 0..65 {
            project.begin_edit(&mut history);
        }

        assert!(history.undo_len() <= 64);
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
    fn drawing_fill_and_destructive_effects_respect_a_bit_mask() {
        let mut project = PixelProject::new(3, 1).unwrap();
        let red = Rgba::new(200, 20, 10, 255);
        let white = Rgba::new(255, 255, 255, 255);
        let mask = [0b0000_0101];

        assert!(project.paint_line_signed_with_shape_mask(
            (0, 0),
            (2, 0),
            red,
            1,
            BrushShape::Square,
            Some(&mask),
        ));
        assert_eq!(project.pixel(1, 0), Rgba::TRANSPARENT);
        assert!(project.fill_at_with_mask(0, 0, white, Some(&mask)));
        assert_eq!(project.pixel(2, 0), red);
        assert_eq!(project.pixel(1, 0), Rgba::TRANSPARENT);
        assert!(project.apply_destructive_effect(&LayerEffect::Invert, None, Some(&mask),));
        assert_eq!(project.pixel(0, 0), Rgba::new(0, 0, 0, 255));
        assert_eq!(project.pixel(1, 0), Rgba::TRANSPARENT);
        assert_eq!(project.pixel(2, 0), Rgba::new(55, 235, 245, 255));
    }

    #[test]
    fn masked_transform_and_clear_leave_unselected_pixels_untouched() {
        let mut project = PixelProject::new(3, 1).unwrap();
        let red = Rgba::new(255, 0, 0, 255);
        let green = Rgba::new(0, 255, 0, 255);
        let blue = Rgba::new(0, 0, 255, 255);
        project.set_pixel(0, 0, red);
        project.set_pixel(1, 0, green);
        project.set_pixel(2, 0, blue);
        let mask = [0b0000_0101];

        assert!(project.transform_region_with_mask(
            Region::new(0, 0, 3, 1),
            Transform::FlipHorizontal,
            Some(&mask),
        ));
        assert_eq!(project.pixel(0, 0), blue);
        assert_eq!(project.pixel(1, 0), green);
        assert_eq!(project.pixel(2, 0), red);
        assert!(project.clear_region_with_mask(Region::new(0, 0, 3, 1), Some(&mask)));
        assert_eq!(project.pixel(0, 0), Rgba::TRANSPARENT);
        assert_eq!(project.pixel(1, 0), green);
        assert_eq!(project.pixel(2, 0), Rgba::TRANSPARENT);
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
        assert_eq!(project.current_layer, 0);
        assert_eq!(project.pixel_in(0, 1, 0, 0), red);
        assert_eq!(project.pixel_in(0, 0, 0, 0), Rgba::new(0, 0, 255, 255));
    }

    #[test]
    fn moving_a_layer_across_multiple_positions_keeps_its_cel_and_selection() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();
        let red = Rgba::new(255, 0, 0, 255);
        let green = Rgba::new(0, 255, 0, 255);
        let blue = Rgba::new(0, 0, 255, 255);

        project.set_pixel(0, 0, red);
        project.add_layer(&mut history);
        project.set_pixel(0, 0, green);
        project.add_layer(&mut history);
        project.set_pixel(0, 0, blue);
        project.current_layer = 1;

        assert!(project.move_layer(0, 2));

        assert_eq!(project.layers[0].name, "Capa 2");
        assert_eq!(project.layers[1].name, "Capa 3");
        assert_eq!(project.layers[2].name, "Capa 1");
        assert_eq!(project.current_layer, 0);
        assert_eq!(project.pixel_in(0, 0, 0, 0), green);
        assert_eq!(project.pixel_in(0, 1, 0, 0), blue);
        assert_eq!(project.pixel_in(0, 2, 0, 0), red);
        project.validate().unwrap();
    }

    #[test]
    fn duplicating_layer_copies_its_cels_and_animation_properties() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();
        let first_color = Rgba::new(255, 0, 0, 255);
        let second_color = Rgba::new(0, 0, 255, 255);
        project.set_pixel(0, 0, first_color);
        project.add_frame(&mut history);
        project.set_pixel(0, 0, second_color);
        project.current_frame = 0;
        project.layers[0].visible = false;
        project.layers[0].opacity = 128;
        project.set_opacity_keyframe(0, 0, 32);
        project.set_opacity_keyframe(0, 1, 224);
        project.add_layer_effect(0, LayerEffect::Brightness(12));

        assert!(project.duplicate_current_layer(&mut history));

        assert_eq!(project.current_layer, 1);
        assert_eq!(project.layers[1].name, "Capa 1 copia");
        assert!(!project.layers[1].visible);
        assert_eq!(project.layers[1].opacity, 128);
        assert_eq!(
            project.layers[1].opacity_keyframes,
            project.layers[0].opacity_keyframes
        );
        assert_eq!(project.layers[1].effects, project.layers[0].effects);
        assert_eq!(project.pixel_in(0, 1, 0, 0), first_color);
        assert_eq!(project.pixel_in(1, 1, 0, 0), second_color);
        project.set_pixel(0, 0, Rgba::new(0, 255, 0, 255));
        assert_eq!(project.pixel_in(0, 0, 0, 0), first_color);
        project.validate().unwrap();
    }

    #[test]
    fn adding_layer_uses_a_name_that_is_not_already_taken() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();
        project.add_layer(&mut history);
        project.layers[0].name = "Capa 2".to_owned();
        project.layers[1].name = "Renombrada".to_owned();

        project.add_layer(&mut history);

        assert_eq!(project.layers[2].name, "Capa 1");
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
    fn adding_frame_creates_empty_cels_for_every_layer() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();
        project.add_layer(&mut history);
        project.set_pixel(0, 0, Rgba::new(255, 0, 0, 255));

        project.add_frame(&mut history);

        assert_eq!(project.current_frame, 1);
        assert_eq!(project.frames[1].cels.len(), 2);
        assert!(project.frames[1]
            .cels
            .iter()
            .all(|cel| cel.pixels.iter().all(|pixel| *pixel == Rgba::TRANSPARENT)));
        assert_eq!(project.pixel_in(0, 1, 0, 0), Rgba::new(255, 0, 0, 255));
        assert_eq!(project.frames[1].link_group, None);
    }

    #[test]
    fn cloning_frame_copies_its_cels_without_linking_them() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();
        let color = Rgba::new(10, 20, 30, 255);
        project.set_pixel(0, 0, color);

        project.clone_current_frame(&mut history);

        assert_eq!(project.current_frame, 1);
        assert_eq!(project.pixel_in(1, 0, 0, 0), color);
        assert_eq!(project.frames[1].link_group, None);
        project.set_pixel(0, 0, Rgba::new(90, 80, 70, 255));
        assert_eq!(project.pixel_in(0, 0, 0, 0), color);
    }

    #[test]
    fn rejects_invalid_dimensions_and_project_shapes() {
        assert!(PixelProject::new(0, 16).is_err());
        let mut project = PixelProject::new(2, 2).unwrap();
        project.frames[0].cels[0].pixels = Arc::new(PixelData::new(vec![Rgba::TRANSPARENT; 3]));
        assert!(project.validate().is_err());
        assert!(PixelBuffer::new(2, 2, vec![Rgba::TRANSPARENT]).is_err());
    }

    #[test]
    fn opacity_keyframes_interpolate_and_follow_inserted_frames() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();
        project.set_pixel(0, 0, Rgba::new(200, 100, 50, 255));
        project.clone_current_frame(&mut history);
        project.clone_current_frame(&mut history);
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
    fn layer_effects_can_be_reordered() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let source = Rgba::new(40, 80, 120, 255);
        project.set_pixel(0, 0, source);
        assert!(project.add_layer_effect(0, LayerEffect::Invert));
        assert!(project.add_layer_effect(0, LayerEffect::Brightness(10)));

        assert!(project.move_layer_effect(0, 0, 1));

        assert_eq!(project.composite(0)[0], Rgba::new(205, 165, 125, 255));
        assert_eq!(project.pixel(0, 0), source);
        assert!(!project.move_layer_effect(0, 0, 5));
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

    #[test]
    fn moving_frames_keeps_selection_opacity_keys_and_audio_attached() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();
        let red = Rgba::new(255, 0, 0, 255);
        let blue = Rgba::new(0, 0, 255, 255);
        let green = Rgba::new(0, 255, 0, 255);
        project.set_pixel(0, 0, red);
        project.clone_current_frame(&mut history);
        project.set_pixel(0, 0, blue);
        project.clone_current_frame(&mut history);
        project.set_pixel(0, 0, green);
        project.set_opacity_keyframe(0, 0, 40);
        project.set_opacity_keyframe(0, 2, 200);
        assert!(project.add_audio_cue(AudioCue {
            name: "fx.wav".to_owned(),
            path: "fx.wav".to_owned(),
            audio_data: Vec::new(),
            start_frame: 2,
            enabled: true,
        }));

        assert!(project.move_frame(0, 2, &mut history));

        assert_eq!(project.current_frame, 1);
        assert_eq!(project.pixel_in(0, 0, 0, 0), blue);
        assert_eq!(project.pixel_in(1, 0, 0, 0), green);
        assert_eq!(project.pixel_in(2, 0, 0, 0), red);
        assert_eq!(project.layers[0].opacity_keyframes[0].frame_index, 1);
        assert_eq!(project.layers[0].opacity_keyframes[0].opacity, 200);
        assert_eq!(project.layers[0].opacity_keyframes[1].frame_index, 2);
        assert_eq!(project.layers[0].opacity_keyframes[1].opacity, 40);
        assert_eq!(project.audio_cues[0].start_frame, 1);
        project.validate().unwrap();

        assert!(project.undo(&mut history));
        assert_eq!(project.current_frame, 2);
        assert_eq!(project.pixel_in(0, 0, 0, 0), red);
        assert_eq!(project.audio_cues[0].start_frame, 2);
        assert!(project.redo(&mut history));
        assert_eq!(project.current_frame, 1);
        assert_eq!(project.pixel_in(1, 0, 0, 0), green);
    }

    #[test]
    fn playback_speed_can_be_changed_between_fps_and_milliseconds() {
        let mut project = PixelProject::new(1, 1).unwrap();
        project.set_fps(120.0);

        assert_eq!(project.fps, 120.0);
        assert!((project.frame_duration_ms - 1000.0 / 120.0).abs() < 0.000_001);
        project.set_playback_speed_mode(PlaybackSpeedMode::Milliseconds);
        assert_eq!(project.playback_frame_duration_ns(), 8_333_333);

        project.set_frame_duration_ms(25.0);
        assert_eq!(project.fps, 40.0);
        assert_eq!(project.playback_frame_duration_ns(), 25_000_000);
        project.set_playback_speed_mode(PlaybackSpeedMode::FramesPerSecond);
        assert_eq!(project.playback_frame_duration_ns(), 25_000_000);
    }

    #[test]
    fn playback_speed_supports_fractional_fps_and_milliseconds() {
        let mut project = PixelProject::new(1, 1).unwrap();

        project.set_fps(2.5);
        assert!((project.frame_duration_ms - 400.0).abs() < 0.000_001);
        assert_eq!(project.playback_frame_duration_ns(), 400_000_000);

        project.set_playback_speed_mode(PlaybackSpeedMode::Milliseconds);
        project.set_frame_duration_ms(120.5);
        assert!((project.fps - (1000.0 / 120.5)).abs() < 0.000_001);
        assert_eq!(project.playback_frame_duration_ns(), 120_500_000);

        project.set_playback_speed_mode(PlaybackSpeedMode::FramesPerSecond);
        assert!((project.fps - (1000.0 / 120.5)).abs() < 0.000_001);
        assert_eq!(project.playback_frame_duration_ns(), 120_500_000);
    }

    #[test]
    fn playback_speed_is_clamped_to_supported_ranges() {
        let mut project = PixelProject::new(1, 1).unwrap();

        project.set_fps(0.0);

        assert_eq!(project.fps, 0.01);
        assert_eq!(project.frame_duration_ms, 100_000.0);
        project.set_frame_duration_ms(0.0);
        assert_eq!(project.frame_duration_ms, 1.0);
        assert_eq!(project.fps, 1_000.0);

        project.set_frame_duration_ms(100_001.0);
        assert_eq!(project.frame_duration_ms, 100_000.0);
        assert_eq!(project.fps, 0.01);
    }

    #[test]
    fn linked_frames_share_edits_until_one_frame_is_unlinked() {
        let mut project = PixelProject::new(1, 1).unwrap();
        let mut history = History::default();
        let red = Rgba::new(255, 0, 0, 255);
        let blue = Rgba::new(0, 0, 255, 255);
        let green = Rgba::new(0, 255, 0, 255);
        project.set_pixel(0, 0, red);
        project.clone_current_frame(&mut history);
        project.set_pixel(0, 0, blue);
        project.clone_current_frame(&mut history);
        project.set_pixel(0, 0, green);

        assert!(project.link_frames(0, 1, &mut history));
        assert_eq!(project.pixel_in(0, 0, 0, 0), red);
        assert_eq!(project.pixel_in(1, 0, 0, 0), red);
        project.current_frame = 1;
        assert!(project.fill_at(0, 0, Rgba::new(200, 150, 100, 255)));
        assert_eq!(project.pixel_in(0, 0, 0, 0), Rgba::new(200, 150, 100, 255));
        assert_eq!(project.pixel_in(2, 0, 0, 0), green);

        assert!(project.unlink_frame(1, &mut history));
        project.set_pixel(0, 0, blue);
        assert_eq!(project.pixel_in(0, 0, 0, 0), Rgba::new(200, 150, 100, 255));
        assert_eq!(project.pixel_in(1, 0, 0, 0), blue);
        assert_eq!(project.frames[0].link_group, None);
        assert_eq!(project.frames[1].link_group, None);
    }
}
