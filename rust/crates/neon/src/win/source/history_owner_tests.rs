//! Exercise the real edited-source preparation, deferred activation and App
//! replacement on Windows. No HWND, endpoint or external music is needed.
use super::*;
use crate::training::history_owner_tests::{pending_completion, source_project};
use std::time::{Duration, Instant};

pub(in crate::win) fn app(training: Training, chart: Chart, player: Player, path: PathBuf) -> App {
    let project = source_project();
    let duration = pianino_preview::scaled_frame(training.length, training.session.speed());
    App {
        studio: studio_mode::State::default(),
        notifications: notifications::Service::new(true),
        notice_observer: notice_bridge::Observer::default(),
        updates_warning: None,
        player,
        calibration: calibrate::Panel::default(),
        midi: rehearsal::Panel::new(path.clone(), true),
        sound: sound::Panel::new(path.clone()),
        game: game::Panel::new(path.clone()),
        book: crate::notes::Book::read(&path, project.bytes()).unwrap(),
        loading: document::Loading::default(),
        bank: preparation_tests::bank(),
        pending: None,
        audition: None,
        practice: Some(training),
        selected_skill: None,
        saved_review_visit: None,
        selection_learning_visit: None,
        manual: None,
        focused: true,
        layer: layer::Layer::default(),
        placement: Placement::from_stored(crate::desktop_settings::Hud::default()),
        overlay: canvas::overlay::Storage::default(),
        hud_error: None,
        hud_layer_error: crate::hud::LayerError::default(),
        import: None,
        catalog: None,
        catalog_download: None,
        catalog_library_revision: 0,
        data: None,
        countdown: 0,
        cache: canvas::Cache::default(),
        chart,
        title: "Synthetic history owner".into(),
        keys: sc::Bindings::default(),
        preferences: None,
        desktop: desktop_settings::State::new(true),
        appearance: crate::appearance_settings::State::new(),
        piano_edit: None,
        binding_error: None,
        trial: None,
        history: versions::History::new(true),
        music: None,
        retired_music_scan: None,
        cover_lane: music::covers::CoverLane::default(),
        quick_music: music::quick::State::new(true),
        music_link: None,
        last_import: None,
        keyboard: keys::Mapping::Studio,
        shifts: 0,
        duration,
        ci: true,
        measure_full_scan: false,
        painted_text_bytes: 0,
        text_input_start: None,
        text_paint_ns: 0,
        polling: false,
        hover: None,
        focus: None,
        state: Phase::Finished,
        frame: duration,
        scrub_frame: None,
        diagnostic: None,
        pressed: None,
    }
}

fn edited_source_activation(fixed: bool) {
    let (training, chart, player, pending) = pending_completion(fixed);
    let mut app = app(training, chart, player, pending.root.join("synthetic.mid"));
    assert!(
        available(&app),
        "ordinary source edits remain reachable after completion"
    );
    let events = app.practice.as_ref().unwrap().session.events().to_vec();
    let original_pitch = app.chart.notes[0].pitch;
    let mut edited = source_project();
    let id = edited.ids()[0];
    edited
        .set(&[(
            id,
            pianino_midi::Edit {
                transpose: 1,
                ..Default::default()
            },
        )])
        .unwrap();
    let take = Take::prepare(&app, &edited).unwrap();
    crate::win::writing::activate(&mut app, take);
    assert!(
        app.staged(),
        "completed review must remain until the next full start"
    );
    assert_eq!(app.practice.as_ref().unwrap().session.events(), events);
    assert_eq!(app.chart.notes[0].pitch, original_pitch);

    // This is the exact pending-source commit used by the next ordinary
    // Start. The preceding CSV and scored completion are still blocked.
    let before = Instant::now();
    app.pending.take().unwrap().activate(&mut app);
    assert!(
        before.elapsed() < Duration::from_secs(1),
        "source activation joined history I/O"
    );
    assert!(!app.staged());
    assert_eq!(app.chart.notes[0].pitch, original_pitch + 1);
    let current = app.practice.as_ref().unwrap();
    assert_eq!(current.session.fixed_song(), fixed);
    assert!(!current.completed_review_available());
    assert!(current.session.events().is_empty());
    assert!(crate::session::attempts::work::writes_busy());
    drop(app);
    pending.assert_saved();
}

#[test]
fn source_activation_preserves_the_retired_adaptive_completion_and_csv() {
    edited_source_activation(false);
}

#[test]
fn source_activation_preserves_the_retired_fixed_result_and_csv() {
    edited_source_activation(true);
}
