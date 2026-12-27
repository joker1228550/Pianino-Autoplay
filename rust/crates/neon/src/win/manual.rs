//! A reversible visit from the Majestic draft. Keep the studio player,
//! edits, prepared version and A/B anchor intact until the user returns.
use super::*;
use crate::manual::Guide;
use pianino_assist::majestic::Review;
use pianino_neon::manual::VisitIdentity;
use std::sync::Arc;
pub(crate) const ENTRY: usize = 0x808;

pub struct Visit {
    pub guide: Guide,
    identity: VisitIdentity,
    start_frame: u64,
    source_review: Option<Arc<Review>>,
    source_original: bool,
    player: Player,
    chart: Chart,
    duration: u64,
    return_to_game: bool,
    training: Option<Training>,
}

impl Visit {
    pub(super) fn restart(&mut self) {
        self.start_frame = self.guide.start_at(self.start_frame);
    }

    pub(super) fn frame(&self, state: Phase, duration: u64) -> u64 {
        if matches!(
            state,
            Phase::CountIn | Phase::CountPaused | Phase::Ready | Phase::Opening
        ) {
            self.start_frame.min(duration)
        } else {
            self.guide.frame(duration)
        }
    }

    pub(super) fn parked_training(&self) -> bool {
        self.training.is_some()
    }

    pub(super) fn source_review(&self) -> Option<&Arc<Review>> {
        self.source_review.as_ref()
    }
    pub(super) fn source_original(&self) -> bool {
        self.source_original
    }
}

/// Fully built before a game-profile write. Publishing this value cannot
/// fail halfway through replacing the old stopped Studio take.
pub(super) struct Prepared {
    guide: Guide,
    player: Player,
    chart: Chart,
    duration: u64,
    start_frame: u64,
    source_review: Option<Arc<Review>>,
    source_original: bool,
}

impl Prepared {
    pub(super) fn source(
        app: &App,
        source_review: Option<Arc<Review>>,
        source_original: bool,
        frame: u64,
    ) -> Result<Self, &'static str> {
        let song = source_review.as_ref().map_or_else(
            || {
                if source_original {
                    app.book.project.original()
                } else {
                    app.book.project.song()
                }
            },
            |review| &review.song,
        );
        let mut guide = Guide::new(song, app.keyboard)?;
        let (mut player, duration) = game::make(app, song, 0)?;
        if frame > duration {
            return Err("Выберите позицию внутри композиции перед сменой режима.");
        }
        player.rehearse = app.player.rehearse;
        player.manual()?;
        guide.restart_at(frame);
        Ok(Self {
            guide,
            player,
            chart: Chart::new(song),
            duration,
            start_frame: frame,
            source_review,
            source_original,
        })
    }

    pub(super) fn activate(self, hwnd: Handle, app: &mut App) {
        debug_assert!(app.manual.is_none());
        app.manual = Some(Visit {
            guide: self.guide,
            identity: VisitIdentity::default(),
            start_frame: self.start_frame,
            source_review: self.source_review,
            source_original: self.source_original,
            return_to_game: false,
            training: app.practice.take(),
            player: std::mem::replace(&mut app.player, self.player),
            chart: std::mem::replace(&mut app.chart, self.chart),
            duration: std::mem::replace(&mut app.duration, self.duration),
        });
        reset_view(hwnd, app);
    }
}

pub(super) fn returns_to_semi(app: &App) -> bool {
    app.manual.as_ref().is_some_and(|v| v.training.is_some())
}

pub(super) fn preparation_owner(app: &App) -> (Option<&Training>, Option<&VisitIdentity>) {
    match &app.manual {
        Some(visit) => (visit.training.as_ref(), Some(&visit.identity)),
        None => (app.practice.as_ref(), None),
    }
}

pub(super) fn enter(hwnd: Handle, app: &mut App) -> Result<(), &'static str> {
    let draft = app
        .game
        .draft
        .as_ref()
        .ok_or("Сначала подготовьте партию")?;
    let guide = Guide::new(&draft.song, app.keyboard)?;
    let (mut player, duration) = game::make(app, &draft.song, 0)?;
    player.rehearse = app.player.rehearse;
    player.manual()?;
    app.manual = Some(Visit {
        guide,
        identity: VisitIdentity::default(),
        start_frame: 0,
        source_review: Some(draft.clone()),
        source_original: false,
        return_to_game: true,
        training: app.practice.take(),
        player: std::mem::replace(&mut app.player, player),
        chart: std::mem::replace(&mut app.chart, Chart::new(&draft.song)),
        duration: std::mem::replace(&mut app.duration, duration),
    });
    app.game.open = false;
    reset_view(hwnd, app);
    Ok(())
}

/// Explicit R2 manual mode for the unchanged current local composition.
/// Preparation creates a stopped player; it never sends notes or game input.
pub(super) fn enter_local(hwnd: Handle, app: &mut App) -> Result<(), &'static str> {
    if !source::external_available(app)
        || app.book.is_home()
        || app.book.dirty()
        || app.player.read().0.busy()
        || app.practice.is_some() && !game::assist_available(app)
        || app.manual.is_some()
        || app.pending.is_some()
        || app.game.open
    {
        return Err("Сначала остановите исполнение и сохраните текущую партию.");
    }
    let song = app.book.project.song();
    let guide = Guide::new(song, app.keyboard)?;
    let (mut player, duration) = game::make(app, song, 0)?;
    player.rehearse = app.player.rehearse;
    player.manual()?;
    app.manual = Some(Visit {
        guide,
        identity: VisitIdentity::default(),
        start_frame: 0,
        source_review: None,
        source_original: false,
        return_to_game: false,
        training: app.practice.take(),
        player: std::mem::replace(&mut app.player, player),
        chart: std::mem::replace(&mut app.chart, Chart::new(song)),
        duration: std::mem::replace(&mut app.duration, duration),
    });
    reset_view(hwnd, app);
    Ok(())
}
fn reset_view(hwnd: Handle, app: &mut App) {
    app.shifts = 0;
    app.focus = None;
    app.hover = None;
    app.pressed = None;
    refresh_view(hwnd, app, true);
}
pub(super) fn leave(hwnd: Handle, app: &mut App) {
    if let Some(v) = app.manual.take() {
        app.player.silence();
        app.player.action(2);
        v.player.set_volume(app.player.volume());
        app.player = v.player;
        app.chart = v.chart;
        app.duration = v.duration;
        app.practice = v.training;
        if v.return_to_game {
            game::resume_review(hwnd, app);
        } else {
            app.game.open = false;
        }
        // A mode button's focus belongs to the visit that just ended. Do not
        // leave Enter targeting Manual after its original take is restored.
        app.workspace.focus = None;
        app.workspace.hover = None;
        reset_view(hwnd, app);
    }
}
pub(super) fn metric(app: &App, i: usize, pitch: u8) -> isize {
    let Some(m) = &app.manual else { return -1 };
    let g = &m.guide;
    match i {
        140 => g.progress().0 as isize,
        141 => g.progress().1 as isize,
        142 => g.counts().0 as isize,
        143 => g.counts().1 as isize,
        144 => g.counts().2 as isize,
        145 => g.held().contains(pitch) as isize,
        146 => app.frame as isize,
        147 => g.chord().count() as isize,
        148 => app.focused as isize,
        _ => -1,
    }
}
pub(super) fn down(hwnd: Handle, app: &mut App, lp: isize, shift: bool, repeat: bool) {
    if !app.focused || !app.player.accepts_input() {
        return;
    }
    let Some(m) = &mut app.manual else { return };
    if app.keyboard.held(lp, m.guide.held()).is_none()
        && let Some(pitch) = app.keyboard.pitch(lp, shift)
        && m.guide.down(pitch, repeat)
    {
        app.player.note(pitch, true);
        if m.guide.done() {
            app.player.finish_manual();
        }
        refresh_view(hwnd, app, true);
    }
}
pub(super) fn button(hwnd: Handle, app: &mut App, id: usize) {
    match id {
        0..=2 => action(hwnd, app, id),
        4 => shortcuts::tool(hwnd, app, 0x48),
        5 => leave(hwnd, app),
        _ => {}
    }
}
pub(super) fn key(hwnd: Handle, app: &mut App, k: usize, shift: bool) {
    match k {
        sc::START..=sc::STOP => action(hwnd, app, k - sc::START),
        0x48 => button(hwnd, app, 4),
        27 => leave(hwnd, app),
        9 => {
            app.focus = Some(app.focus.map_or(if shift { 5 } else { 0 }, |i| {
                (i + if shift { 5 } else { 1 }) % 6
            }));
            invalidate(hwnd);
        }
        13 | 32 => {
            if let Some(i) = app.focus {
                button(hwnd, app, i)
            }
        }
        0x25..=0x28 if app.focus == Some(3) => {
            let v = app.player.volume();
            app.player.set_volume(if matches!(k, 0x25 | 0x28) {
                v.saturating_sub(5)
            } else {
                v.saturating_add(5)
            });
            invalidate(hwnd);
        }
        _ => {}
    }
}
