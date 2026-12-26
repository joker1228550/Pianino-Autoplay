//! Workers have no access to the UI, the player, or the writable stores.
//! A stale scan cannot commit a transport request after stop, switch or close.
#[cfg(windows)]
use super::music;
use super::{Bank, HashMap, Lane, PathBuf, Task};
use crate::notes::{loading, writing::Input};
use pianino_preview::{Tone, queue_timing};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
pub(super) struct Track {
    pub id: u64,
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
        Self { bank, tone, files }
    }
    fn read(&self, id: u64, cancel: &AtomicBool) -> Option<Track> {
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let (path, hash, speed) = self.files.get(&id)?;
        // Stop must reach the chunked file reader before this persistent
        // lane can admit the user's next requested composition.
        let loaded = loading::read(path, true, cancel).ok()?;
        let (input, digest) = (loaded.input, loaded.digest);
        if cancel.load(Ordering::Acquire) || digest != *hash {
            return None;
        }
        let song = match input {
            Input::Score(book) => book.project.song().clone(),
            Input::Draft(mut editor) => editor.check()?.song().clone(),
        };
        let timing = queue_timing(&song, &self.bank, *speed, self.tone, cancel).ok()?;
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        Some(Track {
            id,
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
