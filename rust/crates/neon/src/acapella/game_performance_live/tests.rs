use super::*;
use pianino_assist::Level;

fn summary() -> Summary {
    Summary {
        digest: [7; 32],
        source_digest: [8; 32],
        project_digest: [5; 32],
        input_digest: [6; 32],
        review_plan_digest: [7; 32],
        document: 17,
        level: Level::Medium,
        speed: 100,
        original_notes: 9,
        human_notes: 1,
        accompaniment_notes: 8,
        expected_attacks: 1,
        program_edges: 16,
        source_duration_frames: 252_252,
        adaptive: false,
        phrase_count: 1,
        maximum_expected_attacks: 1,
        maximum_program_edges: 16,
    }
}

#[test]
fn only_a_current_visible_start_ticket_can_leave_the_prepared_phase() {
    let control = Control::new(summary()).unwrap();
    assert_eq!(control.read().phase, Phase::Preparing);
    assert!(!control.commands.state().enabled(UiCommand::Start));
    control.phase(Phase::AwaitingStart);
    let ready = control.commands.state();
    assert!(ready.enabled(UiCommand::Start));
    assert!(
        control
            .commands
            .request(ready.ticket, UiCommand::Pause)
            .is_err()
    );
    control
        .commands
        .request(ready.ticket, UiCommand::Start)
        .unwrap();
    assert_eq!(
        control.commands.take(ControlPhase::AwaitingStart),
        Some(UiCommand::Start)
    );
    control.phase(Phase::Arming);
    assert!(
        control
            .commands
            .request(ready.ticket, UiCommand::Start)
            .is_err()
    );
    control.phase(Phase::Playing);
    for command in [
        UiCommand::Start,
        UiCommand::Pause,
        UiCommand::Resume,
        UiCommand::SeekForward,
    ] {
        assert!(!control.commands.state().enabled(command));
    }
}

#[test]
fn coalesced_ui_heartbeats_cannot_be_replayed_queued_or_forwarded_after_stall() {
    let now = Instant::now();
    let mut heartbeat = Heartbeat::default();
    assert_eq!(heartbeat.take(now), Ok(None));
    for ms in 0..20 {
        heartbeat.publish(now + Duration::from_millis(ms)).unwrap();
    }
    assert_eq!(
        heartbeat.take(now + Duration::from_millis(20)),
        Ok(Some(now + Duration::from_millis(19)))
    );
    assert_eq!(heartbeat.take(now + Duration::from_millis(21)), Ok(None));
    assert_eq!(
        heartbeat.publish(now + Duration::from_millis(19)),
        Err(UI_STALE)
    );
    heartbeat.publish(now + Duration::from_millis(30)).unwrap();
    assert_eq!(
        heartbeat.take(now + Duration::from_millis(531)),
        Err(UI_STALE)
    );
    assert_eq!(heartbeat.take(now + Duration::from_millis(532)), Ok(None));
    heartbeat.publish(now + Duration::from_secs(1)).unwrap();
    assert_eq!(
        heartbeat.take(now + Duration::from_millis(999)),
        Err(UI_STALE)
    );
}

#[test]
fn source_or_measured_setting_changes_stop_the_old_owner_without_new_authority() {
    let control = Control::new(summary()).unwrap();
    let now = Instant::now();
    control.phase(Phase::AwaitingStart);
    let old = control.commands.state();
    control.pulse(summary().digest, now).unwrap();
    let mut changed = summary().digest;
    changed[4] ^= 1;
    assert_eq!(
        control.pulse(changed, now + Duration::from_millis(1)),
        Err(SOURCE_CHANGED)
    );
    assert!(control.stopped());
    assert!(
        control
            .commands
            .request(old.ticket, UiCommand::Start)
            .is_err()
    );
    control.phase(Phase::AwaitingStart);
    assert!(!control.commands.state().enabled(UiCommand::Start));
    control.close(Terminal::NotStarted, None);
    let closed = control.read();
    assert!(closed.cleanup_confirmed());
    assert!(!closed.completed());
    assert_eq!(closed.error.as_deref(), Some(SOURCE_CHANGED));
    assert_eq!(closed.summary, summary());
}

#[test]
fn unknown_exit_never_becomes_completed_or_clean_and_stop_preserves_the_first_failure() {
    let control = Control::new(summary()).unwrap();
    control.phase(Phase::Playing);
    assert!(!control.read().cleanup_confirmed());
    control.fail("first failure");
    control.fail("later failure");
    control.close(Terminal::Unconfirmed, Some("child exit".into()));
    let snapshot = control.read();
    assert_eq!(snapshot.phase, Phase::Closed);
    assert!(!snapshot.cleanup_confirmed() && !snapshot.completed());
    assert_eq!(snapshot.error.as_deref(), Some("first failure"));
    assert!(snapshot.progress.is_none());
    assert!(control.pulse(summary().digest, Instant::now()).is_err());
}

#[test]
fn preparation_and_cancellation_do_not_accept_preferences_but_arm_survives_a_fast_close() {
    let cancelled = Control::new(summary()).unwrap();
    cancelled.phase(Phase::AwaitingStart);
    assert!(!cancelled.read().started);
    cancelled.close(Terminal::NotStarted, None);
    assert!(!cancelled.read().started);
    let armed = Control::new(summary()).unwrap();
    armed.phase(Phase::Arming);
    assert!(!armed.read().started);
    armed.playing();
    armed.close(Terminal::Unconfirmed, Some("Lost final receipt".into()));
    let observed = armed.read();
    assert_eq!(observed.phase, Phase::Closed);
    assert!(observed.started);
    assert!(!observed.completed() && !observed.cleanup_confirmed());
}
