//! Real Panel/Input ownership with a blocked worker and the bounded callback
//! queue. No physical MIDI device, audio output or message completion injection.
use super::*;

fn project() -> pianino_midi::Project {
    pianino_midi::Project::new(include_bytes!("../../../../../fixtures/neon-etude.mid")).unwrap()
}

fn recording() -> (Panel, midi_in::Fixture, pianino_midi::Project) {
    let project = project();
    let mut panel = Panel::new(PathBuf::from("source.mid"), true);
    panel.open_page(&project);
    // Run the real driver timestamp conversion, including the count-in.
    let driver = Instant::now() - Duration::from_secs(4);
    let (input, source) = Input::fixture(Some(driver));
    panel.test = false;
    panel.channel = 3;
    panel.input = Some(input);
    panel.origin = Some(driver + COUNT);
    panel.arm().unwrap();
    (panel, source, project)
}

fn complete(panel: &mut Panel, source: &mut midi_in::Fixture) {
    source.finish();
    await_closed(panel);
}

fn await_closed(panel: &mut Panel) {
    let until = Instant::now() + Duration::from_secs(2);
    while !panel.poll_input_closed() {
        assert!(
            Instant::now() < until,
            "finished input never became joinable"
        );
        std::thread::yield_now();
    }
    assert!(!panel.input_active());
    assert!(
        !panel.poll_input_closed(),
        "completion must be consumed once"
    );
}

#[test]
fn focus_loss_preserves_queued_chord_release_velocity_and_pedal_before_sealing() {
    let (mut panel, mut source, project) = recording();
    let original = project.bytes().to_vec();
    source.data(2999, [0x92, 55, 90]); // Before the recording origin.
    for (ms, bytes) in [
        (3100, [0x92, 60, 90]),
        (3100, [0x92, 64, 75]),
        (3120, [0xb2, 64, 127]),
        (3450, [0x82, 60, 37]),
        (3500, [0x82, 64, 46]),
    ] {
        source.data(ms, bytes);
    }

    panel.finish(project.original(), Some("Окно потеряло фокус".into()));
    assert_eq!(panel.step, 4);
    assert!(panel.input_closing());
    assert!(!panel.poll_input_closed());
    source.data(3700, [0x92, 67, 100]); // Cannot enter the sealed take.
    let take = panel.take.as_ref().unwrap();
    let events = take
        .events()
        .iter()
        .filter(|event| !event.synthetic)
        .map(|event| (event.frame, event.data))
        .collect::<Vec<_>>();
    assert_eq!(
        events,
        [
            (4410, [0x92, 60, 90]),
            (4410, [0x92, 64, 75]),
            (5292, [0xb2, 64, 127]),
            (19845, [0x82, 60, 37]),
            (22050, [0x82, 64, 46]),
        ]
    );
    assert_eq!(take.attacks(), 2);
    assert!(take.interrupted());
    assert!(!take.held(60) && !take.held(64) && !take.pedal());
    assert!(panel.unsaved());

    let folder = super::tests::TakeFolder::new();
    panel.path = folder.0.join("source.mid");
    std::fs::write(&panel.path, &original).unwrap();
    panel.save().unwrap();
    let (_, restored) = files::load_latest(&panel.path, panel.sha).unwrap();
    assert_eq!(
        restored.smf().unwrap(),
        panel.take.as_ref().unwrap().smf().unwrap()
    );
    assert_eq!(std::fs::read(&panel.path).unwrap(), original);
    complete(&mut panel, &mut source);
    assert!(
        panel.saved,
        "port completion must not revoke a committed take"
    );
}

#[test]
fn cancelled_monitor_blocks_reopen_and_back_until_the_old_owner_joins() {
    let project = project();
    let mut panel = Panel::new(PathBuf::from("source.mid"), true);
    panel.open_page(&project);
    let visit = panel.accessibility_owner();
    let (input, mut source) = Input::fixture(None);
    panel.input = Some(input);
    panel.step = 2;
    panel.setup();
    assert_eq!(panel.step, 1);
    assert!(panel.input_closing());
    assert!(!panel.back_available(visit));
    assert_eq!(panel.monitor(), Err(INPUT_CLOSING.into()));
    assert_eq!(
        command_inner(
            &mut panel,
            27,
            project.original(),
            &super::tests::bank(),
            65
        ),
        Err(INPUT_CLOSING.into())
    );
    assert_eq!(panel.step, 1);
    assert!(panel.input.is_some());
    complete(&mut panel, &mut source);
    assert!(panel.back_available(visit));
    assert_eq!(panel.step, 1, "completion never starts another input");
    panel.monitor().unwrap();
    assert_eq!(
        panel.step, 2,
        "a separate explicit command may now continue"
    );
}

#[test]
fn full_accepted_queue_is_saved_and_its_gap_is_not_masked_by_stop() {
    let (mut panel, mut source, project) = recording();
    source.data(3000, [0x92, 60, 110]);
    for offset in 1..2048 {
        source.data(3000 + offset, [0xb2, 64, (offset % 128) as u8]);
    }
    source.data(5048, [0x92, 67, 100]); // First dropped event.
    panel.finish(project.original(), None);
    let take = panel.take.as_ref().unwrap();
    assert_eq!(take.attacks(), 1);
    assert_eq!(
        take.events()
            .iter()
            .filter(|event| !event.synthetic)
            .count(),
        2048
    );
    assert!(take.interrupted());
    assert!(!take.held(60));
    assert_eq!(panel.notice, "Переполнение очереди MIDI");
    assert_eq!(
        panel.input_failure,
        Some(Fault {
            operation: Operation::MidiInput,
            reason: Reason::InputStream,
        })
    );
    complete(&mut panel, &mut source);
    assert_eq!(panel.notice, "Переполнение очереди MIDI");
}

#[test]
fn late_open_failure_survives_timer_failure_and_cancellation() {
    let project = project();
    let (input, mut source) = Input::fixture(None);
    let mut panel = Panel {
        step: 2,
        input: Some(input),
        ..Panel::default()
    };
    panel.timer_failed(project.original());
    assert!(panel.input_closing());
    assert!(panel.notice.contains("Не удалось включить таймер MIDI"));
    source.fail("MIDI-вход занят другим приложением");
    await_closed(&mut panel);
    assert!(panel.notice.contains("Не удалось включить таймер MIDI"));
    assert!(panel.notice.contains("MIDI-вход занят другим приложением"));
    assert_eq!(panel.input_failure.unwrap().reason, Reason::InputStream);
    assert!(
        panel.take.is_none(),
        "an opening failure never fabricates a take"
    );
}

#[test]
fn ordinary_window_close_survives_updater_refusal_and_waits_for_join() {
    let project = project();
    let (input, mut source) = Input::fixture(None);
    let mut panel = Panel {
        step: 2,
        input: Some(input),
        ..Panel::default()
    };
    panel.finish(project.original(), None);
    assert!(panel.request_window_close(true));
    assert!(panel.request_window_close(false));
    assert!(panel.close_window_after_input);
    assert!(!panel.window_close_ready());
    complete(&mut panel, &mut source);
    assert!(panel.window_close_ready());
    assert!(!panel.window_close_ready());
    assert!(!panel.request_window_close(true));
    assert!(!panel.close_window_after_input);
}

#[test]
fn post_pump_drain_seals_the_prefix_and_preserves_a_late_worker_panic() {
    let (mut panel, mut source, project) = recording();
    source.data(3100, [0x92, 60, 90]);
    source.panic();
    panel.drain_on_shutdown(project.original());
    assert!(!panel.input_active());
    assert_eq!(panel.take.as_ref().unwrap().attacks(), 1);
    assert!(panel.take.as_ref().unwrap().interrupted());
    assert!(!panel.take.as_ref().unwrap().held(60));
    assert!(
        panel
            .notice
            .contains("Рабочий поток MIDI-входа завершился с ошибкой")
    );
    assert_eq!(panel.input_failure.unwrap().reason, Reason::WorkerPanic);
    let finished = panel.take.as_ref().unwrap().smf().unwrap();
    let notice = panel.notice.clone();
    panel.drain_on_shutdown(project.original());
    assert_eq!(panel.take.as_ref().unwrap().smf().unwrap(), finished);
    assert_eq!(panel.notice, notice);
}
