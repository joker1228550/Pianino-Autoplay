//! A Studio cover is the saved choice for the exact opened library edition.
//! It shares the library's persistent decoder/writer lane. No network lookup,
//! source modification, second decoder or synchronous file IO in paint.
use super::*;
use crate::win::{music::quick, workspace};

const TIMER: usize = 0x53544356;

#[derive(Clone, PartialEq, Eq)]
struct Pin {
    directory: PathBuf,
    song: Song,
}

#[derive(Default)]
pub(crate) struct State {
    pin: Option<Pin>,
    result: Option<Result<Candidate, String>>,
    active: Option<Task<Result<Answer, String>>>,
    armed: bool,
}

fn current(app: &App) -> Option<(&Path, &Song)> {
    if !quick::visible(app) {
        return None;
    }
    let (id, digest) = app.music_link?;
    let library = app.quick_music.library()?;
    let song = library.live_song(id)?;
    (song.digest == digest).then_some((library.directory(), song))
}

impl State {
    fn matches(&self, directory: &Path, song: &Song) -> bool {
        self.pin.as_ref().is_some_and(|pin| {
            pin.directory == directory
                && pin.song.id == song.id
                && pin.song.digest == song.digest
                && pin.song.path == song.path
        })
    }

    fn disarm(&mut self, hwnd: Handle) {
        if self.armed {
            // SAFETY: only this Studio owns this completion timer.
            unsafe { KillTimer(hwnd, TIMER) };
            self.armed = false;
        }
    }

    fn reset(&mut self, hwnd: Handle) {
        // Dropping this receiver cancels only its own work. The persistent
        // cover lane still owns any running decoder until it has returned.
        self.active = None;
        self.pin = None;
        self.result = None;
        self.disarm(hwnd);
    }

    fn poll(&mut self, hwnd: Handle) -> bool {
        let cancelled = self.active.as_ref().is_some_and(Task::cancelled);
        let Some(result) = Task::take(&mut self.active) else {
            return false;
        };
        self.disarm(hwnd);
        if cancelled {
            return false;
        }
        let Some(pin) = self.pin.as_ref() else {
            return false;
        };
        self.result = Some(result.and_then(|answer| answer).and_then(|answer| {
            let Answer::Page(mut rows) = answer else {
                return Err(BAD.into());
            };
            if rows.len() != 1 || rows[0].0 != pin.song.id {
                return Err(BAD.into());
            }
            rows.pop().expect("one checked cover result").1
        }));
        true
    }

    fn start(&mut self, hwnd: Handle, lane: &mut CoverLane) -> bool {
        let Some(pin) = self.pin.clone() else {
            return false;
        };
        if self.active.is_some() || self.result.is_some() {
            return false;
        }
        // SAFETY: the Studio owns this timer; no callback/pointer is retained.
        self.armed = unsafe { SetTimer(hwnd, TIMER, 35, 0) } != 0;
        if self.armed {
            let job = Work::Page(vec![pin.song], Vec::new());
            if let Ok(task) = lane.0.submit(move |stop| work(&pin.directory, job, stop)) {
                self.active = Some(task);
                return false;
            }
        }
        self.disarm(hwnd);
        self.result = Some(Err(UNAVAILABLE.into()));
        true
    }
}

pub(crate) fn image(app: &App) -> Option<&Image> {
    let (directory, song) = current(app)?;
    let state = &app.studio_cover;
    if !state.matches(directory, song) {
        return None;
    }
    state.result.as_ref()?.as_ref().ok()?.image.as_ref()
}

pub(crate) fn description(app: &App) -> &'static str {
    let Some((directory, song)) = current(app) else {
        return "Нет связанной сохранённой обложки";
    };
    let state = &app.studio_cover;
    if !state.matches(directory, song) {
        return "Обложка ещё не прочитана";
    }
    match state.result.as_ref() {
        None => "Обложка ещё не прочитана",
        Some(Err(_)) => "Сохранённая обложка недоступна",
        Some(Ok(candidate)) if candidate.mode == Mode::Hidden => "Обложка скрыта",
        Some(Ok(candidate)) if candidate.image.is_none() => "Обложка не добавлена",
        Some(Ok(candidate)) if candidate.mode == Mode::Manual => "Сохранённая обложка",
        Some(Ok(_)) => "Обложка из архива",
    }
}

/// After an owner transition, not during paint. Opening the library gives
/// its editor/decoder exclusive use of CoverLane; returning to Studio reads
/// the saved choice again even if the opened composition did not change.
pub(in crate::win) fn sync(hwnd: Handle, app: &mut App) -> bool {
    if !workspace::enabled(hwnd) {
        return false;
    }
    let next = current(app);
    let same = next.is_some_and(|(directory, song)| app.studio_cover.matches(directory, song));
    let mut changed = false;
    if !same {
        let next = next.map(|(directory, song)| Pin {
            directory: directory.to_owned(),
            song: song.clone(),
        });
        changed = app.studio_cover.pin.is_some() || next.is_some();
        if changed {
            app.studio_cover.reset(hwnd);
            app.studio_cover.pin = next;
        }
    }
    let state = &mut app.studio_cover;
    if state.pin.is_some() {
        let idle = !app.loading.active()
            && !app.state.busy()
            && !app.player.read().0.busy()
            && app.audition.is_none();
        if !idle && let Some(task) = &state.active {
            task.cancel();
        }
        changed |= state.poll(hwnd);
        if idle {
            changed |= state.start(hwnd, &mut app.cover_lane);
        }
    }
    if changed {
        invalidate(hwnd);
    }
    changed
}
