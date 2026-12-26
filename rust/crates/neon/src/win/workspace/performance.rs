//! Reversible Studio owner while G01/P09 prepares an explicit game mode.
//! The temporary local player stays idle. Only a successful profile Save may
//! publish a prepared replacement when the user returns from this view.
use super::*;
use pianino_neon::acapella::profile;

pub(in crate::win) struct Visit {
    source: source::Take,
    manual: Option<manual::Visit>,
    review: Option<Box<game::Panel>>,
    project: pianino_midi::ProjectSnapshot,
    keyboard: keys::Mapping,
    tone: pianino_preview::Tone,
    bank: std::sync::Arc<Bank>,
    origin: Mode,
    cursor: u64,
    next: Prepared,
}

pub(in crate::win) enum Prepared {
    Original,
    Manual(Box<manual::Prepared>),
    Automatic(
        Box<source::Take>,
        Option<std::sync::Arc<pianino_assist::majestic::Review>>,
        bool,
    ),
}

impl Visit {
    fn matches(&self, app: &App) -> bool {
        self.project.matches(&app.book.project)
            && self.keyboard == app.keyboard
            && self.tone == app.sound.applied
            && std::sync::Arc::ptr_eq(&self.bank, &app.bank)
    }

    fn mode(&self) -> Mode {
        match &self.next {
            Prepared::Original => self.origin,
            Prepared::Manual(_) => Mode::Manual,
            Prepared::Automatic(..) => Mode::Automatic,
        }
    }
}

pub(in crate::win) fn selected(app: &App) -> Option<Mode> {
    app.game.performance.as_deref().map(Visit::mode)
}

pub(in crate::win) fn begin(app: &mut App) -> Result<(), &'static str> {
    if let Some(visit) = &app.game.performance {
        return visit
            .matches(app)
            .then_some(())
            .ok_or("Источник подготовки изменился.");
    }
    let origin = mode(app);
    if origin == Mode::Semi || app.workspace.game_assist_preparing {
        return Err("Полуавтомат открывается через подготовку игрового Assist.");
    }
    if app.state.busy() || app.player.read().0.busy() || app.book.dirty() || app.book.is_home() {
        return Err("Остановите исполнение и сохраните композицию перед настройкой игры.");
    }
    // Build first: a missing bank or invalid composition leaves the live
    // Manual visit and its parked automatic/Assist take exactly as they were.
    let preview = source::Take::for_document(app, &app.book.project)?;
    let cursor = app.frame;
    let source = preview.exchange(app);
    // Manual may itself be a visit from an adaptation review. Keep that
    // complete owner, including its selected change and pending worker, out
    // of the temporary G01 panel's close/rebuild lifecycle.
    let review = app.manual.as_ref().map(|manual| {
        let mut setup = app.game.fresh_setup();
        setup.active = manual.source_review().cloned();
        Box::new(std::mem::replace(&mut app.game, setup))
    });
    app.game.performance = Some(Box::new(Visit {
        source,
        manual: app.manual.take(),
        review,
        project: app.book.project.snapshot(),
        keyboard: app.keyboard,
        tone: app.sound.applied,
        bank: app.bank.clone(),
        origin,
        cursor,
        next: Prepared::Original,
    }));
    Ok(())
}

/// Prepare every fallible local change before P09 writes a new profile.
pub(in crate::win) fn prepare(
    app: &App,
    requested: profile::Mode,
) -> Result<Prepared, &'static str> {
    let visit = app
        .game
        .performance
        .as_ref()
        .ok_or("Откройте подготовку из Студии заново.")?;
    if !visit.matches(app) || app.state.busy() || app.player.read().0.busy() {
        return Err("Источник подготовки изменился. Вернитесь в Студию.");
    }
    let next = Mode::from_p09(requested);
    if next == visit.origin {
        return Ok(Prepared::Original);
    }
    match next {
        Mode::Manual => manual::Prepared::source(
            app,
            app.game.active.clone(),
            !app.sound.play_version,
            visit.cursor,
        )
        .map(|prepared| Prepared::Manual(Box::new(prepared))),
        Mode::Automatic => {
            let manual = visit
                .manual
                .as_ref()
                .ok_or("Нет сохранённого ручного визита.")?;
            // Applying a different mode starts at the current Manual source
            // cursor, not the older automatic cursor parked on Manual entry.
            // Build/cue before Save so any failure leaves that owner intact.
            let review = manual.source_review().cloned();
            let mut take = match &review {
                Some(review) => source::Take::for_game(app, &review.song)?,
                None if manual.source_original() => source::Take::for_original(app)?,
                None => source::Take::for_document(app, &app.book.project)?,
            };
            take.restore_cursor(visit.cursor)?;
            Ok(Prepared::Automatic(
                Box::new(take),
                review,
                !manual.source_original(),
            ))
        }
        Mode::Semi => unreachable!("P09 manual modes never mean personal Assist"),
    }
}

pub(in crate::win) fn commit(app: &mut App, prepared: Prepared) {
    if let Some(visit) = &mut app.game.performance {
        visit.next = prepared;
    }
}

/// Return true when the restored mode needs the main Studio surface instead
/// of the adaptation review. A cancelled draft restores the exact old owner.
pub(in crate::win) fn finish(hwnd: Handle, app: &mut App) -> bool {
    let Some(visit) = app.game.performance.take() else {
        return false;
    };
    let studio = visit.origin == Mode::Manual || visit.mode() == Mode::Manual;
    if !visit.matches(app) {
        if studio {
            game::discard_setup(hwnd, app);
        }
        app.hud_error = Some("Источник изменился; прежняя подготовка режима отменена.".into());
        return studio;
    }
    if studio {
        game::discard_setup(hwnd, app);
    }
    if let Some(review) = visit.review {
        app.game.restore_setup(review);
    }
    visit.source.activate(app);
    app.manual = visit.manual;
    match visit.next {
        Prepared::Original => {}
        Prepared::Manual(prepared) => (*prepared).activate(hwnd, app),
        Prepared::Automatic(take, review, play_version) => {
            let retained_training = app
                .manual
                .as_ref()
                .is_some_and(manual::Visit::parked_training);
            manual::leave(hwnd, app);
            let previous = (*take).exchange(app);
            app.game.active = review;
            app.sound.play_version = play_version;
            if retained_training {
                app.workspace.retained = Some(Retained {
                    take: previous,
                    project: app.book.project.snapshot(),
                    keyboard: app.keyboard,
                    tone: app.sound.applied,
                    bank: app.bank.clone(),
                });
            }
        }
    }
    if studio {
        app.game.open = false;
    }
    app.workspace.focus = None;
    app.workspace.hover = None;
    refresh_view(hwnd, app, true);
    studio
}
