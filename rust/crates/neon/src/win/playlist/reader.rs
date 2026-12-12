//! Workers have no access to the UI, the player, or the writable stores.
//! A stale scan cannot commit a transport request after stop, switch or close.
use super::*;
use crate::notes::writing::Input;
use pianino_preview::{Tone, scaled_frame};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{Builder, JoinHandle};
pub(super) struct Task<T> {
    cancel: Arc<AtomicBool>,
    worker: Option<JoinHandle<T>>,
}
impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl<T: Send + 'static> Task<T> {
    pub fn spawn(f: impl FnOnce(&AtomicBool) -> T + Send + 'static) -> Result<Self, String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let worker = Builder::new()
            .name("queue-reader".into())
            .spawn(move || f(&flag))
            .map_err(|_| "Не удалось начать чтение очереди")?;
        Ok(Self {
            cancel,
            worker: Some(worker),
        })
    }
    pub fn take(slot: &mut Option<Self>) -> Option<Result<T, String>> {
        if !slot.as_ref()?.worker.as_ref()?.is_finished() {
            return None;
        }
        Some(
            slot.take()?
                .worker
                .take()?
                .join()
                .map_err(|_| "Чтение очереди прервано".into()),
        )
    }
}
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
    fn read(&self, id: u64) -> Option<Track> {
        let (path, hash, speed) = self.files.get(&id)?;
        let (input, digest) = music::read(path).ok()?;
        if digest != *hash {
            return None;
        }
        let song = match input {
            Input::Score(book) => game::piano(book.project.song()).into_owned(),
            Input::Draft(mut editor) => game::piano(editor.check()?.song()).into_owned(),
        };
        let duration = |rate| {
            Preview::prepare_queue(&song, &self.bank, rate, self.tone)
                .ok()
                .map(|p| p.status().duration)
        };
        let frames = duration(100)?;
        let length = if *speed == 100 {
            frames
        } else {
            let mut preview = Preview::prepare_queue(&song, &self.bank, *speed, self.tone).ok()?;
            preview.pad_to(scaled_frame(frames, *speed)).ok()?;
            preview.status().duration
        };
        Some(Track {
            id,
            speed: *speed,
            frames,
            length,
            song,
            skipped: 0,
        })
    }
    pub fn pick(self, ids: Vec<u64>) -> Result<Task<Option<Track>>, String> {
        Task::spawn(move |cancel| {
            for (i, id) in ids.into_iter().enumerate() {
                if cancel.load(Ordering::Acquire) {
                    break;
                }
                if let Some(track) = self.read(id) {
                    return Some(Track {
                        skipped: i,
                        ..track
                    });
                }
            }
            None
        })
    }
    pub fn lengths(self) -> Result<Task<HashMap<u64, u64>>, String> {
        Task::spawn(move |cancel| {
            let mut times = HashMap::new();
            for id in self.files.keys() {
                if cancel.load(Ordering::Acquire) {
                    break;
                }
                if let Some(t) = self.read(*id) {
                    times.insert(*id, t.length);
                }
            }
            times
        })
    }
}
