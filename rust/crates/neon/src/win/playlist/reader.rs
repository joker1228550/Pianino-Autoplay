//! Workers have no access to the UI, the player, or the writable stores.
//! A stale scan cannot commit a transport request after stop, switch or close.
#[cfg(windows)]
use super::music;
use super::ownership::{FailureKind, Failures};
use super::{Bank, HashMap, Lane, PathBuf, Task};
use crate::notes::{loading, writing::Input};
use pianino_preview::{QueueTimingError, Tone, queue_timing_typed};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
pub(super) struct Track {
    pub id: u64,
    pub digest: [u8; 32],
    pub bank: Arc<Bank>,
    pub tone: Tone,
    pub speed: u8,
    pub frames: u64,
    pub length: u64,
    pub song: pianino_midi::Song,
    pub skipped: usize,
}
pub(super) struct Sources {
    bank: Arc<Bank>,
    tone: Tone,
    files: HashMap<u64, (PathBuf, [u8; 32], u8)>,
    failures: Option<(u64, Failures)>,
}
impl Sources {
    #[cfg(windows)]
    pub fn new(p: &music::Panel, bank: Arc<Bank>, tone: Tone) -> Self {
        let files = p
            .deck
            .queue
            .items
            .iter()
            .filter_map(|item| {
                let s = p.deck.song(&p.lib, item)?;
                Some((item.id, (s.path.clone(), item.digest, item.speed)))
            })
            .collect();
        Self {
            bank,
            tone,
            files,
            failures: None,
        }
    }
    pub(super) fn tracked(mut self, generation: u64, failures: Failures) -> Self {
        self.failures = Some((generation, failures));
        self
    }
    fn failure(&self, kind: FailureKind, message: String) {
        if let Some((generation, failures)) = &self.failures {
            failures.record(*generation, kind, message);
        }
    }
    fn read(&self, id: u64, cancel: &AtomicBool) -> Option<Track> {
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let (path, hash, speed) = self.files.get(&id)?;
        // Stop must reach the chunked file reader before this persistent
        // lane can admit the user's next requested composition.
        let loaded = match loading::read_typed(path, true, cancel) {
            Ok(loaded) => loaded,
            Err(loading::OperationError::Cancelled) => return None,
            Err(loading::OperationError::Fault(error)) => {
                self.failure(FailureKind::Read, error);
                return None;
            }
        };
        let (input, digest) = (loaded.input, loaded.digest);
        if digest != *hash {
            self.failure(
                FailureKind::Verification,
                "Запись очереди изменилась после выбора источника.".into(),
            );
            return None;
        }
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let song = match input {
            Input::Score(book) => book.project.song().clone(),
            Input::Draft(mut editor) => match editor.check() {
                Some(project) => project.song().clone(),
                None => {
                    self.failure(
                        FailureKind::Read,
                        "Текст выбранной записи очереди не удалось прочитать.".into(),
                    );
                    return None;
                }
            },
        };
        let timing = match queue_timing_typed(&song, &self.bank, *speed, self.tone, cancel) {
            Ok(timing) => timing,
            Err(QueueTimingError::Cancelled) => return None,
            Err(QueueTimingError::Fault(error)) => {
                self.failure(FailureKind::Preparation, error.into());
                return None;
            }
        };
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        Some(Track {
            id,
            digest,
            bank: self.bank.clone(),
            tone: self.tone,
            speed: *speed,
            frames: timing.source_frames,
            length: timing.playback_frames,
            song,
            skipped: 0,
        })
    }
    pub fn pick(
        self,
        ids: Vec<u64>,
        lane: &mut Lane<Option<Track>>,
    ) -> Result<Task<Option<Track>>, String> {
        lane.submit(move |cancel| {
            for (i, id) in ids.into_iter().enumerate() {
                if cancel.load(Ordering::Acquire) {
                    break;
                }
                if let Some(track) = self.read(id, cancel) {
                    return Some(Track {
                        skipped: i,
                        ..track
                    });
                }
            }
            None
        })
    }
    pub fn lengths(
        self,
        lane: &mut Lane<HashMap<u64, u64>>,
    ) -> Result<Task<HashMap<u64, u64>>, String> {
        lane.submit(move |cancel| {
            let mut times = HashMap::new();
            for id in self.files.keys() {
                if cancel.load(Ordering::Acquire) {
                    break;
                }
                if let Some(t) = self.read(*id, cancel) {
                    times.insert(*id, t.length);
                }
            }
            times
        })
    }
}

#[cfg(test)]
#[cfg_attr(not(windows), path = "reader/tests.rs")]
mod tests;
