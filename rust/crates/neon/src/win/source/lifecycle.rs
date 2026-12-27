//! Exact source authority is checked on the UI owner; score preparation and
//! output teardown retain their real workers across cancellation/navigation.
use super::audition::owner::{Failure, FailureKind, Owner, Task};
use super::*;
use crate::diagnostics::faults::{Fault, Operation, Reason};

struct Stamp {
    project: pianino_midi::ProjectSnapshot,
    root: pianino_midi::ProjectSnapshot,
    open: bool,
    streams: bool,
    cursor: usize,
    draft: Option<pianino_midi::Edit>,
    text: Option<crate::notes::writing::EditorRevision>,
    bank: Arc<Bank>,
    tone: pianino_preview::Tone,
    keyboard_only: bool,
}
impl Stamp {
    fn capture(app: &App) -> Self {
        Self {
            project: app.book.project.snapshot(),
            root: app.book.root().snapshot(),
            open: app.book.open,
            streams: app.book.streams,
            cursor: app.book.cursor,
            draft: app.book.draft,
            text: app.book.text.as_ref().map(|e| e.semantic_revision()),
            bank: app.bank.clone(),
            tone: app.sound.applied,
            keyboard_only: app.practice.is_some(),
        }
    }
    fn matches(&self, app: &App) -> bool {
        self.project.matches(&app.book.project)
            && self.root.matches(app.book.root())
            && self.open == app.book.open
            && self.streams == app.book.streams
            && self.cursor == app.book.cursor
            && self.draft == app.book.draft
            && self.text == app.book.text.as_ref().map(|e| e.semantic_revision())
            && app.book.text.as_ref().is_none_or(|e| !e.composing)
            && Arc::ptr_eq(&self.bank, &app.bank)
            && self.tone == app.sound.applied
            && self.keyboard_only == app.practice.is_some()
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub(super) owner: Owner,
    stamp: Option<Stamp>,
    active_generation: u64,
    repeat: bool,
    starts: u64,
    cancelled: bool,
}
impl State {
    pub(crate) fn waiting(&self) -> bool {
        self.owner.busy()
    }
    pub(crate) fn which(&self) -> Option<u8> {
        self.owner.which()
    }
    pub(super) fn starts(&self) -> u64 {
        self.starts
    }
    fn current(&self, app: &App) -> bool {
        self.stamp.as_ref().is_some_and(|s| s.matches(app))
    }
}

pub(super) fn request(app: &mut App, which: u8, task: Task) -> Result<(), String> {
    if !super::available(app) || app.player.read().0.busy() {
        return Err("Завершите текущее действие перед прослушиванием источника.".into());
    }
    let repeat = playback_settings::defaults(app.ci)?.loop_enabled;
    let stamp = Stamp::capture(app);
    stop(app);
    let generation = app.source_audition.owner.request(which, task)?;
    app.source_audition.stamp = Some(stamp);
    app.source_audition.active_generation = generation;
    app.source_audition.repeat = repeat;
    app.source_audition.cancelled = false;
    app.book.export_note =
        Some("Подготавливаем прослушивание… Стоп или Esc отменяет запрос.".into());
    app.book.error = false;
    if let Some(editor) = &mut app.book.text {
        editor.playing = true;
        editor.status = "Подготавливаем прослушивание…".into();
    }
    app.source_audition.owner.poll();
    Ok(())
}

pub(super) fn stop(app: &mut App) {
    app.source_audition.cancelled = true;
    app.source_audition.owner.cancel();
    retire(app);
    if let Some(editor) = &mut app.book.text {
        editor.playing = false;
    }
}
pub(super) fn abandon_context(app: &mut App) {
    stop(app);
    app.source_audition.stamp = None;
}
fn retire(app: &mut App) {
    if let Some((_, player)) = app.audition.take() {
        app.source_audition
            .owner
            .retire(app.source_audition.active_generation, player);
    }
}
fn failure(app: &mut App, failed: Failure) {
    let (operation, reason) = match failed.kind {
        FailureKind::Preparation => (Operation::SourcePreparation, Reason::Preparation),
        FailureKind::PreparationPanic => (Operation::SourcePreparation, Reason::WorkerPanic),
        FailureKind::Output => (Operation::SourceAudition, Reason::OutputStream),
        FailureKind::OutputPanic => (Operation::SourceAudition, Reason::WorkerPanic),
    };
    if let Some(logger) = &mut app.diagnostic {
        logger.record_failure(Fault { operation, reason });
    }
    if failed.generation == app.source_audition.owner.generation()
        && app.source_audition.current(app)
    {
        app.book.export_note = Some(failed.message.clone());
        app.book.error = true;
        if let Some(editor) = &mut app.book.text {
            editor.playing = false;
            editor.status = failed.message;
        }
    }
}

pub(super) fn watch(hwnd: Handle, app: &mut App, allow_start: bool) -> bool {
    let was_busy = super::busy(app);
    if was_busy
        && (!app.source_audition.current(app)
            || !super::available(app)
            || app.player.read().0.busy())
    {
        stop(app);
    }
    if let Some((_, player)) = &app.audition {
        let phase = player.read().0;
        if app.book.stream_phase != phase as usize {
            app.book.stream_phase = phase as usize;
            invalidate(hwnd);
        }
        if !phase.busy() {
            retire(app);
        }
    }
    app.source_audition.owner.poll();
    let failures = std::mem::take(&mut app.source_audition.owner.failures);
    for failed in failures {
        failure(app, failed);
    }
    let ready = if allow_start {
        app.source_audition.owner.take_ready()
    } else {
        None
    };
    if let Some((generation, which, prepared)) = ready
        && generation == app.source_audition.owner.generation()
        && app.source_audition.current(app)
        && !app.player.read().0.busy()
        && !app.calibration.busy()
    {
        let created = Player::new(
            prepared.song,
            app.bank.clone(),
            app.ci,
            prepared.duration,
            None,
        );
        match created {
            Ok(mut player) => {
                player.set_sound(app.sound.applied, 1., 0, prepared.duration);
                player.set_volume(app.player.volume());
                let configured = prepared
                    .range
                    .map_or(Ok(()), |range| player.audition(range))
                    .and_then(|()| player.set_repeat(app.source_audition.repeat));
                if let Err(message) = configured {
                    app.source_audition.owner.retire(generation, player);
                    failure(
                        app,
                        Failure {
                            generation,
                            kind: FailureKind::Preparation,
                            message: message.into(),
                        },
                    );
                } else {
                    player.action(0);
                    app.source_audition.starts = app.source_audition.starts.saturating_add(1);
                    app.audition = Some((which, player));
                    app.source_audition.active_generation = generation;
                    app.book.export_note = None;
                    app.book.error = false;
                    if let Some(editor) = &mut app.book.text {
                        editor.playing = true;
                        editor.status = "Звучит текстовый черновик".into();
                    }
                    invalidate(hwnd);
                }
            }
            Err(message) => failure(
                app,
                Failure {
                    generation,
                    kind: FailureKind::Preparation,
                    message,
                },
            ),
        }
    }
    let busy = super::busy(app);
    if was_busy && !busy {
        if app.source_audition.current(app) && !app.book.error {
            let status = if app.source_audition.cancelled {
                "Прослушивание остановлено"
            } else {
                "Прослушивание завершено"
            };
            app.book.export_note = Some(format!("{status}."));
            if let Some(editor) = &mut app.book.text {
                editor.playing = false;
                editor.status = status.into();
            }
        }
        app.source_audition.stamp = None;
        invalidate(hwnd);
    }
    busy
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;

pub(super) fn drain(app: &mut App) {
    stop(app);
    app.source_audition.owner.drain();
    let failures = std::mem::take(&mut app.source_audition.owner.failures);
    for failed in failures {
        failure(app, failed);
    }
}
