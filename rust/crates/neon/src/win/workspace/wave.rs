//! Explicit view, one cancellable read-only lane. No playback authority.
use super::*;
use crate::runtime::WaveSource;
use pianino_neon::queue_work::{Lane, Task};
use pianino_preview::waveform::Envelope;

const TIMER: usize = 0x57574156;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Notes,
    Keys,
    Wave,
}

pub(crate) struct State {
    mode: Mode,
    source: Option<WaveSource>,
    result: Option<Result<Envelope, String>>,
    lane: Lane<Result<Envelope, String>>,
    active: Option<Task<Result<Envelope, String>>>,
    armed: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            mode: Mode::Notes,
            source: None,
            result: None,
            lane: Lane::new("studio-wave"),
            active: None,
            armed: false,
        }
    }
}

impl State {
    pub(crate) fn keys(&self) -> bool {
        self.mode == Mode::Keys
    }
    pub(crate) fn wave(&self) -> bool {
        self.mode == Mode::Wave
    }

    pub(crate) fn envelope(&self) -> Option<&Envelope> {
        self.result.as_ref()?.as_ref().ok()
    }

    pub(crate) fn status(&self) -> &str {
        match &self.result {
            Some(Ok(_)) => "PCM измерена: полная партия, оба канала, до громкости.",
            Some(Err(error)) => error,
            None => "Измеряем PCM…",
        }
    }

    pub(in crate::win) fn metric(&self, key: usize) -> isize {
        match key {
            1053 => self.mode as isize,
            1054 => self.envelope().map_or(0, |e| e.bins.len() as isize),
            1055 => self.envelope().map_or(0, |e| e.frames as isize),
            1056 => self.envelope().map_or(0, |e| {
                e.bins
                    .iter()
                    .map(|p| p.min.unsigned_abs().max(p.max.unsigned_abs()) as isize)
                    .max()
                    .unwrap_or(0)
            }),
            _ => -1,
        }
    }

    fn cancel(&mut self, hwnd: Handle) {
        self.active = None;
        if self.armed {
            // SAFETY: only this owner uses TIMER.
            unsafe { KillTimer(hwnd, TIMER) };
            self.armed = false;
        }
    }

    pub(super) fn reset(&mut self, hwnd: Handle) {
        self.cancel(hwnd);
        self.mode = Mode::Notes;
        self.source = None;
        self.result = None;
    }

    pub(super) fn toggle_keys(&mut self, hwnd: Handle) {
        let keys = self.keys();
        self.reset(hwnd);
        if !keys {
            self.mode = Mode::Keys;
        }
    }
}

pub(super) fn toggle(hwnd: Handle, app: &mut App) -> bool {
    let state = &mut app.workspace_wave;
    if state.wave() {
        state.reset(hwnd);
        return true;
    }
    let Some(source) = app.player.waveform_source() else {
        return false;
    };
    state.reset(hwnd);
    state.mode = Mode::Wave;
    state.source = Some(source.clone());
    // SAFETY: unique owned timer; never opens a playback endpoint.
    state.armed = unsafe { SetTimer(hwnd, TIMER, 55, 0) } != 0;
    if state.armed
        && let Ok(task) = state.lane.submit(move |cancel| source.measure(cancel))
    {
        state.active = Some(task);
    } else {
        state.cancel(hwnd);
        state.result = Some(Err("Не удалось начать анализ PCM.".into()));
    }
    true
}

pub(in crate::win) fn sync(hwnd: Handle, app: &mut App) -> bool {
    if !enabled(hwnd) {
        return false;
    }
    let visible = music::quick::visible(app) && !app.loading.active();
    let state = &mut app.workspace_wave;
    let mut changed = false;
    if state.mode != Mode::Notes
        && (!visible
            || state
                .source
                .as_ref()
                .is_some_and(|source| !app.player.waveform_matches(source)))
    {
        state.reset(hwnd);
        changed = true;
    }
    if state.active.is_some()
        && (app.state.busy()
            || app.player.read().0.busy()
            || app.audition.is_some()
            || app.workspace_assist.modal())
    {
        state.cancel(hwnd);
        state.result = Some(Err(
            "Анализ отменён перед исполнением. Нажмите «Волна» для возврата.".into(),
        ));
        changed = true;
    }
    if let Some(result) = Task::take(&mut state.active) {
        state.cancel(hwnd);
        state.result = Some(result.and_then(|value| value));
        changed = true;
    }
    if changed {
        invalidate(hwnd);
    }
    changed
}
