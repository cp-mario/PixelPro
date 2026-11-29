use crate::{PixelProject, Rgba};

const MAX_HISTORY_STEPS: usize = 64;
const MAX_HISTORY_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone, Debug)]
struct Snapshot {
    project: PixelProject,
    storage_bytes: usize,
}

impl Snapshot {
    fn capture(project: &PixelProject) -> Self {
        Self {
            project: project.clone(),
            storage_bytes: project.history_storage_bytes(),
        }
    }
}

#[derive(Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl History {
    fn trim(&mut self) {
        loop {
            let snapshot_count = self.undo.len() + self.redo.len();
            let snapshot_bytes = self
                .undo
                .iter()
                .chain(&self.redo)
                .fold(0usize, |total, snapshot| {
                    total.saturating_add(snapshot.storage_bytes)
                });
            if (snapshot_count <= MAX_HISTORY_STEPS && snapshot_bytes <= MAX_HISTORY_BYTES)
                || snapshot_count <= 1
            {
                break;
            }

            if !self.undo.is_empty() {
                self.undo.remove(0);
            } else if !self.redo.is_empty() {
                self.redo.remove(0);
            } else {
                break;
            }
        }
    }

    #[cfg(test)]
    pub(super) fn undo_len(&self) -> usize {
        self.undo.len()
    }
}

impl PixelProject {
    fn history_storage_bytes(&self) -> usize {
        let cel_bytes =
            self.frames
                .iter()
                .flat_map(|frame| &frame.cels)
                .fold(0usize, |total, cel| {
                    total.saturating_add(
                        cel.pixels.len().saturating_mul(std::mem::size_of::<Rgba>()),
                    )
                });
        let tile_bytes = self.tiles.iter().fold(0usize, |total, tile| {
            total.saturating_add(
                tile.image
                    .pixels
                    .len()
                    .saturating_mul(std::mem::size_of::<Rgba>()),
            )
        });
        let audio_bytes = self.audio_cues.iter().fold(0usize, |total, cue| {
            total.saturating_add(cue.audio_data.len())
        });

        cel_bytes
            .saturating_add(tile_bytes)
            .saturating_add(audio_bytes)
    }

    pub fn begin_edit(&mut self, history: &mut History) {
        history.undo.push(Snapshot::capture(self));
        history.redo.clear();
        history.trim();
    }

    pub fn undo(&mut self, history: &mut History) -> bool {
        let Some(previous) = history.undo.pop() else {
            return false;
        };
        history.redo.push(Snapshot::capture(self));
        *self = previous.project;
        history.trim();
        true
    }

    pub fn redo(&mut self, history: &mut History) -> bool {
        let Some(next) = history.redo.pop() else {
            return false;
        };
        history.undo.push(Snapshot::capture(self));
        *self = next.project;
        history.trim();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_trims_snapshots_to_the_estimated_memory_budget() {
        let mut project = PixelProject::new(4096, 1024).unwrap();
        let mut history = History::default();

        for _ in 0..9 {
            project.begin_edit(&mut history);
        }

        assert_eq!(history.undo.len(), MAX_HISTORY_BYTES / (4096 * 1024 * 4));
    }
}
