//! The only production entry to personal game-Assist preparation. The
//! existing owner publishes `active` only after an explicit review action;
//! a caller cannot label an arbitrary Review as accepted with a boolean.
use super::super::{App, assist_settings, workspace};
use crate::{keys, training::Training};
use pianino_assist::majestic::Review;
use pianino_midi::Project;
use std::sync::Arc;

/// A short-lived, read-only owner token. Its fields and constructor are
/// private. Capturing a worker input retains the Review before releasing
/// this borrow; public Review fields then remain immutable through its Arc.
pub(crate) struct Source<'a> {
    project: &'a Project,
    review: &'a Arc<Review>,
    keyboard: keys::Mapping,
    training: Option<&'a Training>,
    calibration: (i64, u64),
}

impl<'a> Source<'a> {
    pub(crate) fn project(&self) -> &'a Project {
        self.project
    }

    pub(crate) fn review(&self) -> &'a Arc<Review> {
        self.review
    }

    pub(crate) fn keyboard(&self) -> keys::Mapping {
        self.keyboard
    }

    pub(crate) fn training(&self) -> Option<&'a Training> {
        self.training
    }

    pub(crate) fn calibration(&self) -> (i64, u64) {
        self.calibration
    }
}

/// The same stopped-owner guard is checked when capturing and immediately
/// before native Start. A cached Review is published only by explicit Apply;
/// physical input and the shared output owner are acquired separately.
pub(crate) fn source(app: &App) -> Result<Source<'_>, &'static str> {
    if !assist_settings::source_available(app) || app.audition.is_some() {
        return Err(
            "Остановите исполнение и сохраните источник перед подготовкой игрового Assist.",
        );
    }
    let review = app
        .game
        .active
        .as_ref()
        .or_else(|| workspace::accepted_game_assist(app))
        .ok_or("Сначала явно примите проверенную игровую партию.")?;
    if !review.matches_prepared_project(&app.book.project, &app.keyboard.preparation()) {
        return Err("Принятая игровая партия не соответствует текущему источнику или раскладке.");
    }
    Ok(Source {
        project: &app.book.project,
        review,
        keyboard: app.keyboard,
        training: app.practice.as_ref(),
        calibration: app
            .calibration
            .saved
            .as_ref()
            .map_or((0, 0), |saved| (saved.offset_us(), saved.identity())),
    })
}
