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
    submitted: usize,
    reused: usize,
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
            submitted: 0,
            reused: 0,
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
        if !self.wave() {
            return None;
        }
        self.result.as_ref()?.as_ref().ok()
    }

    pub(crate) fn cached_for(&self, app: &App) -> bool {
        matches!(self.result, Some(Ok(_)))
            && self
                .source
                .as_ref()
                .is_some_and(|source| app.player.waveform_matches(source))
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
            1057 => self.submitted as isize,
            1058 => self.reused as isize,
            1059 => isize::from(matches!(self.result, Some(Ok(_)))),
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

    fn reset(&mut self, hwnd: Handle) {
        self.cancel(hwnd);
        self.mode = Mode::Notes;
        self.source = None;
        self.result = None;
    }

    /// Keep only a completed envelope for the same live player. A pending
    /// or failed measurement has no cached authority and is cancelled.
    pub(super) fn show_notes(&mut self, hwnd: Handle) {
        self.cancel(hwnd);
        self.mode = Mode::Notes;
        if !matches!(self.result, Some(Ok(_))) {
            self.source = None;
            self.result = None;
        }
    }

    pub(super) fn toggle_keys(&mut self, hwnd: Handle) {
        let keys = self.keys();
        self.show_notes(hwnd);
        if !keys {
            self.mode = Mode::Keys;
        }
    }
}

pub(super) fn toggle(hwnd: Handle, app: &mut App) -> bool {
    let cached = app.workspace_wave.cached_for(app);
    let state = &mut app.workspace_wave;
    if state.wave() {
        state.show_notes(hwnd);
        return true;
    }
    if cached {
        state.mode = Mode::Wave;
        state.reused = state.reused.saturating_add(1);
        return true;
    }
    // A fresh measurement competes with audio rendering. Even a command
    // already admitted by a caller must not submit work after Play wins.
    if app.state.busy() || app.player.read().0.busy() || notice_bridge::performing(app) {
        return false;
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
        state.submitted = state.submitted.saturating_add(1);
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
    // Even when Notes or Keys is visible, never retain the old source
    // allocation past a document, tone, bank, duration or route change.
    if state
        .source
        .as_ref()
        .is_some_and(|source| !app.player.waveform_matches(source))
        || app.loading.active() && (state.source.is_some() || state.mode != Mode::Notes)
    {
        state.reset(hwnd);
        changed = true;
    } else if state.mode != Mode::Notes && !visible {
        state.show_notes(hwnd);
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
