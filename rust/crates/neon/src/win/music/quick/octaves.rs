//! Read-only metadata for exact saved library editions. A single persistent
//! lane reads a bounded visible batch; paint and UIA never open song files.
use super::*;
use crate::notes::{
    loading,
    tracks::{ArrangementOctave, actual_octave},
    writing::Input,
};
use pianino_neon::queue_work::{Lane, Task};

const TIMER: usize = 0x4f4354;
const BATCH: usize = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Reading {
    Pending,
    Value(ArrangementOctave),
    NotApplicable,
    Changed,
    Unavailable,
}

impl Reading {
    pub(crate) fn compact(self) -> &'static str {
        match self {
            Self::Pending => "…",
            Self::Value(value) => value.compact(),
            Self::NotApplicable => "—",
            Self::Changed => "Изменён",
            Self::Unavailable => "Ошибка",
        }
    }

    pub(crate) fn saved_help(self) -> String {
        match self {
            Self::Pending => "Октава сохранённой редакции ещё не прочитана".into(),
            Self::Value(value) => format!("Октава сохранённой редакции: {}", value.label()),
            Self::NotApplicable => "Перенос октавы не применим к этой партии".into(),
            Self::Changed => "Файл изменён; подтвердите новую редакцию при открытии".into(),
            Self::Unavailable => "Не удалось прочитать октаву сохранённой редакции".into(),
        }
    }

    fn retryable(self) -> bool {
        matches!(self, Self::Changed | Self::Unavailable)
    }
}

#[derive(Clone)]
struct Key {
    id: Id,
    digest: [u8; 32],
    path: PathBuf,
}

impl Key {
    fn new(song: &Song) -> Self {
        Self {
            id: song.id,
            digest: song.digest,
            path: song.path.clone(),
        }
    }

    fn matches(&self, song: &Song) -> bool {
        self.id == song.id && self.digest == song.digest && self.path == song.path
    }

    fn read(&self, cancel: &AtomicBool) -> Reading {
        let Ok(loaded) = loading::read(&self.path, true, cancel) else {
            return Reading::Unavailable;
        };
        if loaded.digest != self.digest {
            return Reading::Changed;
        }
        match loaded.input {
            Input::Score(book) => {
                actual_octave(&book.project).map_or(Reading::NotApplicable, Reading::Value)
            }
            Input::Draft(_) => Reading::NotApplicable,
        }
    }
}

pub(super) struct State {
    cache: HashMap<Id, (Key, Reading)>,
    lane: Lane<Vec<Reading>>,
    active: Option<Task<Vec<Reading>>>,
    batch: Vec<Key>,
    armed: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            cache: HashMap::new(),
            lane: Lane::new("playlist-octaves"),
            active: None,
            batch: Vec::new(),
            armed: false,
        }
    }
}

impl State {
    fn cached(&self, song: &Song) -> Option<Reading> {
        self.cache
            .get(&song.id)
            .filter(|(key, _)| key.matches(song))
            .map(|(_, reading)| *reading)
    }

    pub(super) fn retain(&mut self, library: Option<&Library>, retry: bool) {
        self.cache.retain(|id, (key, value)| {
            !(retry && value.retryable())
                && library
                    .and_then(|lib| lib.live_song(*id))
                    .is_some_and(|song| key.matches(song))
        });
        if retry {
            self.cancel();
        }
    }

    fn cancel(&self) {
        if let Some(task) = &self.active {
            task.cancel();
        }
    }

    fn publish(
        &mut self,
        batch: Vec<Key>,
        values: Vec<Reading>,
        library: Option<&Library>,
    ) -> bool {
        let mut changed = false;
        for (key, value) in batch.into_iter().zip(values) {
            if library
                .and_then(|lib| lib.live_song(key.id))
                .is_some_and(|song| key.matches(song))
            {
                // Only active library IDs are retained (library limit 10,000).
                self.cache.insert(key.id, (key, value));
                changed = true;
            }
        }
        changed
    }

    fn poll(&mut self, library: Option<&Library>) -> bool {
        let cancelled = self.active.as_ref().is_some_and(Task::cancelled);
        let Some(result) = Task::take(&mut self.active) else {
            return false;
        };
        let batch = std::mem::take(&mut self.batch);
        if cancelled {
            return false;
        }
        let values = result.unwrap_or_else(|_| vec![Reading::Unavailable; batch.len()]);
        if values.len() != batch.len() {
            return false;
        }
        self.publish(batch, values, library)
    }

    fn start(&mut self, hwnd: Handle, batch: Vec<Key>, library: Option<&Library>) -> bool {
        if !self.armed {
            // SAFETY: the Studio owns this unique timer, with no callback.
            self.armed = unsafe { SetTimer(hwnd, TIMER, 55, 0) } != 0;
        }
        if self.armed {
            let work = batch.clone();
            if let Ok(task) = self.lane.submit(move |cancel| {
                work.iter()
                    .map(|key| {
                        if cancel.load(Ordering::Acquire) {
                            Reading::Unavailable
                        } else {
                            key.read(cancel)
                        }
                    })
                    .collect()
            }) {
                self.batch = batch;
                self.active = Some(task);
                return false;
            }
        }
        let values = vec![Reading::Unavailable; batch.len()];
        self.publish(batch, values, library)
    }

    fn disarm_if_idle(&mut self, hwnd: Handle) {
        if self.active.is_none() && self.armed {
            // SAFETY: only this owner created TIMER.
            unsafe { KillTimer(hwnd, TIMER) };
            self.armed = false;
        }
    }
}

pub(crate) fn saved(app: &App, song: &Song) -> Reading {
    app.quick_music
        .octaves
        .cached(song)
        .unwrap_or(Reading::Pending)
}

pub(crate) fn badge(app: &App, song: &Song) -> Reading {
    if app.music_link == Some((song.id, song.digest)) {
        actual_octave(&app.book.project).map_or(Reading::NotApplicable, Reading::Value)
    } else {
        saved(app, song)
    }
}

/// Called after real owner mutations, including the dedicated completion
/// timer. Cancelled jobs retain their lane until drained. No scan during
/// playback, document preparation, modal editing, or hidden playlist.
pub(in crate::win) fn sync(hwnd: Handle, app: &mut App) -> bool {
    if !workspace::enabled(hwnd) {
        return false;
    }
    let eligible = super::visible(app)
        && !app.loading.active()
        && !app.state.busy()
        && !app.player.read().0.busy()
        && app.audition.is_none()
        && app.quick_music.can_open()
        && !app.quick_music.more
        && app.quick_music.edit_kind().is_none();
    let page = if eligible {
        app_layout(hwnd, app).quick_count(app)
    } else {
        0
    };
    let p = &mut app.quick_music;
    if page == 0 {
        p.octaves.cancel();
    }
    let mut changed = p.octaves.poll(p.library.as_ref());
    if page != 0 && p.octaves.active.is_none() {
        let first = p.page_start(page);
        let batch: Vec<_> = (first..first + page)
            .filter_map(|i| p.item(i))
            .filter(|song| p.octaves.cached(song).is_none())
            .take(BATCH)
            .map(Key::new)
            .collect();
        if !batch.is_empty() {
            changed |= p.octaves.start(hwnd, batch, p.library.as_ref());
        }
    }
    p.octaves.disarm_if_idle(hwnd);
    if changed {
        invalidate(hwnd);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_midi::project_file::sha256;

    #[test]
    fn verified_metadata_reads_saved_octave_not_future_import_settings() {
        use std::sync::atomic::AtomicU64;
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pn-octave-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let midi =
            b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x50\x60\x80\x3c\0\0\xff\x2f\0";
        let path = dir.join("test.mid");
        std::fs::write(&path, midi).unwrap();
        let cancel = AtomicBool::new(false);
        let song = Song {
            id: 1,
            title: "Fixture".into(),
            path: path.clone(),
            favorite: false,
            digest: sha256(midi),
        };
        assert_eq!(
            Key::new(&song).read(&cancel),
            Reading::Value(ArrangementOctave::Uniform(0))
        );
        let (snapshot, applied) = loading::selection::Request::File {
            path: path.clone(),
            library: false,
        }
        .read_with_import(
            Ok(crate::midi_import_settings::Settings {
                automatic: false,
                octave: -1,
            }),
            &cancel,
        )
        .unwrap();
        assert_eq!(applied.unwrap().octave, -1);
        let Input::Score(mut book) = snapshot.loaded.input else {
            panic!("lost imported score");
        };
        book.save().unwrap();
        let saved_path = path.with_extension("pianino");
        let bytes = std::fs::read(&saved_path).unwrap();
        let saved = Song {
            path: saved_path,
            digest: sha256(&bytes),
            ..song.clone()
        };
        let key = Key::new(&saved);
        assert_eq!(
            key.read(&cancel),
            Reading::Value(ArrangementOctave::Uniform(-1))
        );
        assert!(!key.matches(&song));
        assert_eq!(std::fs::read(&path).unwrap(), midi);
        assert_eq!(std::fs::read(&saved.path).unwrap(), bytes);
        let mut wrong = key.clone();
        wrong.digest[0] ^= 1;
        assert_eq!(wrong.read(&cancel), Reading::Changed);
        std::fs::remove_file(&saved.path).unwrap();
        assert_eq!(key.read(&cancel), Reading::Unavailable);
    }
}
