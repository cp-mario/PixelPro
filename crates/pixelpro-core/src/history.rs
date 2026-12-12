use crate::{PixelProject, Rgba};
use std::collections::HashMap;

const MAX_HISTORY_STEPS: usize = 64;
const MAX_HISTORY_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone, Debug)]
struct Snapshot {
    project: PixelProject,
    allocations: Vec<(usize, usize)>,
}

impl Snapshot {
    fn capture(project: &PixelProject) -> Self {
        let project = project.clone();
        let allocations = Self::storage_allocations(&project);
        Self {
            project,
            allocations,
        }
    }

    fn storage_allocations(project: &PixelProject) -> Vec<(usize, usize)> {
        let mut allocations = HashMap::new();
        let mut record = |pointer: *const (), bytes: usize| {
            if bytes > 0 {
                allocations.entry(pointer as usize).or_insert(bytes);
            }
        };

        for cel in project.frames.iter().flat_map(|frame| &frame.cels) {
            cel.pixels
                .for_each_storage_allocation(|pointer, bytes| record(pointer, bytes));
        }
        for tile in &project.tiles {
            let pixels = &tile.image.pixels;
            record(
                pixels.as_ptr().cast(),
                pixels.capacity() * std::mem::size_of::<Rgba>(),
            );
        }
        for cue in &project.audio_cues {
            record(cue.audio_data.as_ptr().cast(), cue.audio_data.capacity());
        }

        allocations.into_iter().collect()
    }
}

#[derive(Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    allocations: HashMap<usize, (usize, usize)>,
    storage_bytes: usize,
}

impl History {
    fn register(&mut self, snapshot: &Snapshot) {
        for (pointer, bytes) in &snapshot.allocations {
            let entry = self.allocations.entry(*pointer).or_insert((0, *bytes));
            if entry.0 == 0 {
                self.storage_bytes = self.storage_bytes.saturating_add(*bytes);
            }
            entry.0 += 1;
        }
    }

    fn unregister(&mut self, snapshot: &Snapshot) {
        for (pointer, _) in &snapshot.allocations {
            if let Some((references, bytes)) = self.allocations.get_mut(pointer) {
                *references -= 1;
                if *references == 0 {
                    self.storage_bytes = self.storage_bytes.saturating_sub(*bytes);
                    self.allocations.remove(pointer);
                }
            }
        }
    }

    fn trim(&mut self) {
        loop {
            let snapshot_count = self.undo.len() + self.redo.len();
            if (snapshot_count <= MAX_HISTORY_STEPS && self.storage_bytes <= MAX_HISTORY_BYTES)
                || snapshot_count <= 1
            {
                break;
            }

            if !self.undo.is_empty() {
                let removed = self.undo.remove(0);
                self.unregister(&removed);
            } else if !self.redo.is_empty() {
                let removed = self.redo.remove(0);
                self.unregister(&removed);
            } else {
                break;
            }
        }
    }

    pub fn estimated_storage_bytes(&self) -> usize {
        self.storage_bytes
    }

    #[cfg(test)]
    pub(super) fn undo_len(&self) -> usize {
        self.undo.len()
    }
}

impl PixelProject {
    pub fn begin_edit(&mut self, history: &mut History) {
        let snapshot = Snapshot::capture(self);
        history.register(&snapshot);
        history.undo.push(snapshot);
        for snapshot in std::mem::take(&mut history.redo) {
            history.unregister(&snapshot);
        }
        history.trim();
    }

    pub fn undo(&mut self, history: &mut History) -> bool {
        let Some(previous) = history.undo.pop() else {
            return false;
        };
        history.unregister(&previous);
        let current = Snapshot::capture(self);
        history.register(&current);
        history.redo.push(current);
        *self = previous.project;
        history.trim();
        true
    }

    pub fn redo(&mut self, history: &mut History) -> bool {
        let Some(next) = history.redo.pop() else {
            return false;
        };
        history.unregister(&next);
        let current = Snapshot::capture(self);
        history.register(&current);
        history.undo.push(current);
        *self = next.project;
        history.trim();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_counts_shared_pixels_once_and_trims_unique_allocations_to_budget() {
        let mut project = PixelProject::new(2048, 4096).unwrap();
        let mut history = History::default();
        let colors = [
            Rgba::new(10, 20, 30, 255),
            Rgba::new(40, 50, 60, 255),
            Rgba::new(70, 80, 90, 255),
            Rgba::new(100, 110, 120, 255),
        ];

        for color in colors {
            project.begin_edit(&mut history);
            std::sync::Arc::make_mut(&mut project.frames[0].cels[0].pixels).fill(color);
        }

        assert!(history.estimated_storage_bytes() <= MAX_HISTORY_BYTES);
        assert!(history.undo.len() < colors.len());
    }

    #[test]
    fn repeated_snapshots_do_not_count_shared_pixel_allocations_again() {
        let mut project = PixelProject::new(128, 128).unwrap();
        let mut history = History::default();

        project.begin_edit(&mut history);
        let first_snapshot_bytes = history.estimated_storage_bytes();
        project.begin_edit(&mut history);

        assert_eq!(history.estimated_storage_bytes(), first_snapshot_bytes);
    }
}
