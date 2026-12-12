use pixelpro_core::Region;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SelectionMode {
    #[default]
    Rectangle,
    Ellipse,
    Circle,
    Freehand,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SelectionOperation {
    #[default]
    Replace,
    Add,
    Subtract,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SelectionMask {
    width: usize,
    height: usize,
    bits: Vec<u64>,
    bounds: Option<Region>,
}

impl SelectionMask {
    fn empty(width: usize, height: usize) -> Self {
        let pixel_count = width.saturating_mul(height);
        Self {
            width,
            height,
            bits: vec![0; pixel_count.div_ceil(u64::BITS as usize)],
            bounds: None,
        }
    }

    pub(super) fn from_drag(
        width: usize,
        height: usize,
        from: (isize, isize),
        to: (isize, isize),
        mode: SelectionMode,
        path: &[(isize, isize)],
    ) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let (left, top, right, bottom) = if mode == SelectionMode::Freehand && !path.is_empty() {
            let left = path.iter().map(|point| point.0).min()?;
            let top = path.iter().map(|point| point.1).min()?;
            let right = path.iter().map(|point| point.0).max()?;
            let bottom = path.iter().map(|point| point.1).max()?;
            drag_bounds((left, top), (right, bottom))
        } else {
            drag_bounds(from, to)
        };
        let region = clipped_region(left, top, right, bottom, width, height)?;
        let mut selection = Self::empty(width, height);
        match mode {
            SelectionMode::Rectangle => {
                for y in region.y..region.y + region.height {
                    selection.set_range(y * width + region.x, y * width + region.x + region.width);
                }
            }
            SelectionMode::Ellipse | SelectionMode::Circle => {
                let drag_width = (right - left) as f64;
                let drag_height = (bottom - top) as f64;
                let center_x = left as f64 + drag_width * 0.5;
                let center_y = top as f64 + drag_height * 0.5;
                let (radius_x, radius_y) = if mode == SelectionMode::Circle {
                    let radius = drag_width.min(drag_height) * 0.5;
                    (radius, radius)
                } else {
                    (drag_width * 0.5, drag_height * 0.5)
                };
                for y in region.y..region.y + region.height {
                    for x in region.x..region.x + region.width {
                        let dx = (x as f64 + 0.5 - center_x) / radius_x;
                        let dy = (y as f64 + 0.5 - center_y) / radius_y;
                        if dx * dx + dy * dy <= 1.0 {
                            selection.set(x, y, true);
                        }
                    }
                }
            }
            SelectionMode::Freehand => {
                if path.len() < 3 {
                    selection.set(region.x, region.y, true);
                } else {
                    for y in region.y..region.y + region.height {
                        for x in region.x..region.x + region.width {
                            if point_in_polygon(x as f64 + 0.5, y as f64 + 0.5, path) {
                                selection.set(x, y, true);
                            }
                        }
                    }
                }
            }
        }
        if mode == SelectionMode::Rectangle {
            selection.bounds = Some(region);
        } else {
            selection.recalculate_bounds();
        }
        selection.bounds.map(|_| selection)
    }

    pub(super) fn full(width: usize, height: usize) -> Self {
        let mut selection = Self::empty(width, height);
        selection.bits.fill(u64::MAX);
        let pixel_count = width.saturating_mul(height);
        if pixel_count % u64::BITS as usize != 0 {
            if let Some(last) = selection.bits.last_mut() {
                *last &= (1_u64 << (pixel_count % u64::BITS as usize)) - 1;
            }
        }
        selection.bounds = (pixel_count > 0).then(|| Region::new(0, 0, width, height));
        selection
    }

    #[cfg(test)]
    pub(super) fn from_region(width: usize, height: usize, region: Region) -> Option<Self> {
        let right = region.x.checked_add(region.width)?;
        let bottom = region.y.checked_add(region.height)?;
        if region.width == 0 || region.height == 0 || right > width || bottom > height {
            return None;
        }
        Self::from_drag(
            width,
            height,
            (region.x as isize, region.y as isize),
            ((right - 1) as isize, (bottom - 1) as isize),
            SelectionMode::Rectangle,
            &[],
        )
    }

    pub(super) fn contains(&self, x: usize, y: usize) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let index = y * self.width + x;
        self.bits[index / u64::BITS as usize] & (1_u64 << (index % u64::BITS as usize)) != 0
    }

    pub(super) fn bits(&self) -> &[u64] {
        &self.bits
    }

    pub(super) fn bounds(&self) -> Option<Region> {
        self.bounds
    }

    pub(super) fn is_rectangular(&self) -> bool {
        let Some(bounds) = self.bounds else {
            return false;
        };
        self.bits
            .iter()
            .map(|word| word.count_ones() as usize)
            .sum::<usize>()
            == bounds.width.saturating_mul(bounds.height)
    }

    pub(super) fn combine(
        base: Option<&Self>,
        mut addition: Self,
        operation: SelectionOperation,
    ) -> Option<Self> {
        match operation {
            SelectionOperation::Replace => {}
            SelectionOperation::Add => {
                if let Some(base) = base {
                    for (target, source) in addition.bits.iter_mut().zip(&base.bits) {
                        *target |= source;
                    }
                }
            }
            SelectionOperation::Subtract => {
                if let Some(base) = base {
                    for (target, source) in addition.bits.iter_mut().zip(&base.bits) {
                        *target = source & !*target;
                    }
                } else {
                    addition.bits.fill(0);
                }
            }
        }
        if operation != SelectionOperation::Replace {
            addition.recalculate_bounds();
        }
        if addition.bounds.is_some() || operation != SelectionOperation::Replace {
            Some(addition)
        } else {
            None
        }
    }

    pub(super) fn invert(&mut self) {
        for bit in &mut self.bits {
            *bit = !*bit;
        }
        let pixel_count = self.width.saturating_mul(self.height);
        let remaining_bits = pixel_count % u64::BITS as usize;
        if remaining_bits > 0 {
            if let Some(last) = self.bits.last_mut() {
                *last &= (1_u64 << remaining_bits) - 1;
            }
        }
        self.recalculate_bounds();
    }

    pub(super) fn grow_or_shrink(&mut self, grow: bool) {
        let source = self.clone();
        let Some(bounds) = source.bounds else {
            return;
        };
        let left = bounds.x.saturating_sub(1);
        let top = bounds.y.saturating_sub(1);
        let right = bounds
            .x
            .saturating_add(bounds.width)
            .saturating_add(usize::from(grow))
            .min(self.width);
        let bottom = bounds
            .y
            .saturating_add(bounds.height)
            .saturating_add(usize::from(grow))
            .min(self.height);
        self.bits.fill(0);
        for y in top..bottom {
            for x in left..right {
                let selected = if grow {
                    (y.saturating_sub(1)..=(y + 1).min(self.height - 1)).any(|ny| {
                        (x.saturating_sub(1)..=(x + 1).min(self.width - 1))
                            .any(|nx| source.contains(nx, ny))
                    })
                } else {
                    x > 0
                        && y > 0
                        && x + 1 < self.width
                        && y + 1 < self.height
                        && (y - 1..=y + 1)
                            .all(|ny| (x - 1..=x + 1).all(|nx| source.contains(nx, ny)))
                };
                self.set(x, y, selected);
            }
        }
        self.recalculate_bounds();
    }

    fn set(&mut self, x: usize, y: usize, selected: bool) {
        let index = y * self.width + x;
        let bit = &mut self.bits[index / u64::BITS as usize];
        let mask = 1_u64 << (index % u64::BITS as usize);
        if selected {
            *bit |= mask;
        } else {
            *bit &= !mask;
        }
    }

    fn set_range(&mut self, mut start: usize, end: usize) {
        while start < end {
            let word_index = start / u64::BITS as usize;
            let bit_offset = start % u64::BITS as usize;
            let bit_count = (end - start).min(u64::BITS as usize - bit_offset);
            let range = if bit_count == u64::BITS as usize {
                u64::MAX
            } else {
                ((1_u64 << bit_count) - 1) << bit_offset
            };
            self.bits[word_index] |= range;
            start += bit_count;
        }
    }

    fn recalculate_bounds(&mut self) {
        let mut left = self.width;
        let mut top = self.height;
        let mut right = 0;
        let mut bottom = 0;
        let mut found = false;
        for (word_index, mut word) in self.bits.iter().copied().enumerate() {
            while word != 0 {
                let bit = word.trailing_zeros() as usize;
                let index = word_index * u64::BITS as usize + bit;
                if index < self.width.saturating_mul(self.height) {
                    let x = index % self.width;
                    let y = index / self.width;
                    found = true;
                    left = left.min(x);
                    top = top.min(y);
                    right = right.max(x + 1);
                    bottom = bottom.max(y + 1);
                }
                word &= word - 1;
            }
        }
        self.bounds = found.then(|| Region::new(left, top, right - left, bottom - top));
    }
}

fn drag_bounds(from: (isize, isize), to: (isize, isize)) -> (i128, i128, i128, i128) {
    (
        from.0.min(to.0) as i128,
        from.1.min(to.1) as i128,
        from.0.max(to.0) as i128 + 1,
        from.1.max(to.1) as i128 + 1,
    )
}

fn clipped_region(
    left: i128,
    top: i128,
    right: i128,
    bottom: i128,
    width: usize,
    height: usize,
) -> Option<Region> {
    let clipped_left = left.clamp(0, width as i128);
    let clipped_top = top.clamp(0, height as i128);
    let clipped_right = right.clamp(0, width as i128);
    let clipped_bottom = bottom.clamp(0, height as i128);
    (clipped_right > clipped_left && clipped_bottom > clipped_top).then(|| {
        Region::new(
            clipped_left as usize,
            clipped_top as usize,
            (clipped_right - clipped_left) as usize,
            (clipped_bottom - clipped_top) as usize,
        )
    })
}

fn point_in_polygon(x: f64, y: f64, points: &[(isize, isize)]) -> bool {
    let mut inside = false;
    let mut previous = points.len() - 1;
    for current in 0..points.len() {
        let (x1, y1) = (
            points[current].0 as f64 + 0.5,
            points[current].1 as f64 + 0.5,
        );
        let (x2, y2) = (
            points[previous].0 as f64 + 0.5,
            points[previous].1 as f64 + 0.5,
        );
        if (y1 > y) != (y2 > y) && x < (x2 - x1) * (y - y1) / (y2 - y1) + x1 {
            inside = !inside;
        }
        previous = current;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangle_and_ellipse_selection_cover_expected_pixels() {
        let rect =
            SelectionMask::from_drag(7, 7, (1, 1), (5, 5), SelectionMode::Rectangle, &[]).unwrap();
        let ellipse =
            SelectionMask::from_drag(7, 7, (1, 1), (5, 5), SelectionMode::Ellipse, &[]).unwrap();
        let circle =
            SelectionMask::from_drag(7, 7, (1, 2), (5, 4), SelectionMode::Circle, &[]).unwrap();
        assert!(rect.contains(1, 1));
        assert!(rect.contains(5, 5));
        assert!(!ellipse.contains(1, 1));
        assert!(ellipse.contains(3, 3));
        assert!(circle.contains(3, 2));
        assert!(!circle.contains(1, 2));
    }

    #[test]
    fn selection_add_subtract_invert_and_resize_work_on_the_mask() {
        let first = SelectionMask::from_region(6, 6, Region::new(1, 1, 2, 2)).unwrap();
        let second = SelectionMask::from_region(6, 6, Region::new(2, 2, 2, 2)).unwrap();
        let mut added =
            SelectionMask::combine(Some(&first), second.clone(), SelectionOperation::Add).unwrap();
        assert!(added.contains(3, 3));
        let subtracted =
            SelectionMask::combine(Some(&added), second, SelectionOperation::Subtract).unwrap();
        assert!(subtracted.contains(1, 1));
        assert!(!subtracted.contains(2, 2));
        added.grow_or_shrink(true);
        assert!(added.contains(0, 0));
        added.grow_or_shrink(false);
        added.invert();
        assert!(!added.contains(2, 2));
        assert!(added.contains(5, 5));
    }

    #[test]
    fn subtracting_the_whole_selection_keeps_an_active_empty_mask() {
        let full = SelectionMask::full(3, 2);
        let empty = SelectionMask::combine(Some(&full), full.clone(), SelectionOperation::Subtract)
            .unwrap();
        assert!(empty.bounds().is_none());
        assert!(!empty.contains(1, 1));

        let mut inverted = empty;
        inverted.invert();
        assert!(inverted.contains(1, 1));
    }

    #[test]
    fn freehand_selects_inside_a_lasso_polygon() {
        let path = [(1, 1), (4, 1), (2, 4)];
        let selection =
            SelectionMask::from_drag(6, 6, (1, 1), (4, 4), SelectionMode::Freehand, &path).unwrap();
        assert!(selection.contains(2, 2));
        assert!(!selection.contains(4, 4));
    }
}
