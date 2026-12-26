fn measured_fixture() -> Skill {
    Skill::decode(br#"{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-26T01:00:00.0000000Z","NotesPerSecond":3,"RepeatGapMs":200,"MaxTravel":8,"ChordKeys":1,"TimingOffsetMs":0,"TimingSpreadMs":1,"Correct":12,"Total":12,"Wrong":0,"VerifiedChords":[]}"#).unwrap()
}

use super::*;
use pianino_assist::{
    fixed::Skill,
    game::{PianoKey, Projection},
};
use pianino_midi::{Note, Song};
use pianino_preview::practice::Session;
use std::{cell::RefCell, sync::Arc};

const SESSION: u64 = 71;
fn target() -> TargetIdentity {
    TargetIdentity::new(17, 23, 31).unwrap()
}

struct Data {
    now: u64,
    target: TargetIdentity,
    focused: bool,
    physical: PhysicalKeys,
    synthetic: PhysicalKeys,
    sequence: u64,
    pending: Vec<PhysicalEvent>,
    sent: Vec<(u64, PhysicalKey, Edge)>,
    delay_next_down: u64,
    fail_up: bool,
    lose_next_ack: bool,
    helper_clean: bool,
    observer_failed: bool,
    snapshot_lag: u64,
    current_lag: u64,
    stop: Arc<AtomicBool>,
    stop_after_observation: bool,
    stop_on_observer_failure: bool,
    stop_after_send: Option<Edge>,
    lose_focus_after_send: bool,
}
#[derive(Clone)]
struct Rig(Rc<RefCell<Data>>);
impl Rig {
    fn new() -> Self {
        Self(Rc::new(RefCell::new(Data {
            now: 0,
            target: target(),
            focused: true,
            physical: PhysicalKeys::default(),
            synthetic: PhysicalKeys::default(),
            sequence: 0,
            pending: Vec::new(),
            sent: Vec::new(),
            delay_next_down: 0,
            fail_up: false,
            lose_next_ack: false,
            helper_clean: false,
            observer_failed: false,
            snapshot_lag: 0,
            current_lag: 0,
            stop: Arc::new(AtomicBool::new(false)),
            stop_after_observation: false,
            stop_on_observer_failure: false,
            stop_after_send: None,
            lose_focus_after_send: false,
        })))
    }
    fn now(&self) -> u64 {
        self.0.borrow().now
    }
    fn time(&self, ns: u64) {
        self.0.borrow_mut().now = ns;
    }
    fn emit(
        &self,
        key: u16,
        edge: Edge,
        origin: Origin,
        repeat: bool,
        binding: TargetIdentity,
        session: u64,
    ) {
        let mut state = self.0.borrow_mut();
        if origin == Origin::Physical && binding == state.target && session == SESSION {
            state
                .physical
                .set(PhysicalKey(key), edge == Edge::Down)
                .unwrap();
        }
        state.sequence += 1;
        let event = PhysicalEvent {
            session,
            target: binding,
            sequence: state.sequence,
            at_ns: state.now,
            key: PhysicalKey(key),
            edge,
            origin,
            repeat,
        };
        state.pending.push(event);
    }
    fn physical(&self, key: u16, down: bool) {
        self.emit(
            key,
            if down { Edge::Down } else { Edge::Up },
            Origin::Physical,
            false,
            target(),
            SESSION,
        );
    }
    fn snapshot(&self) -> Result<PhysicalSnapshot, String> {
        let mut state = self.0.borrow_mut();
        if state.observer_failed {
            if state.stop_on_observer_failure {
                state.stop.store(true, Ordering::Release);
            }
            return Err("physical stream lost".into());
        }
        if state.stop_after_observation {
            state.stop_after_observation = false;
            state.stop.store(true, Ordering::Release);
        }
        Ok(PhysicalSnapshot {
            session: SESSION,
            target: state.target,
            through_sequence: state.sequence,
            at_ns: state.now.saturating_sub(state.snapshot_lag),
            held: state.physical,
        })
    }
    fn helper_cleanup(&self) {
        let keys: Vec<_> = (1..=127)
            .filter(|&key| self.0.borrow().synthetic.contains(PhysicalKey(key)))
            .collect();
        for key in keys {
            self.0
                .borrow_mut()
                .synthetic
                .set(PhysicalKey(key), false)
                .unwrap();
            self.emit(key, Edge::Up, Origin::Injected, false, target(), SESSION);
        }
        self.0.borrow_mut().helper_clean = true;
    }
}
impl InputBackend for Rig {
    fn check_target(&self) -> Result<(), OperationError> {
        let state = self.0.borrow();
        if !state.focused {
            return Err("target lost".into());
        }
        OperationError::check_stop(&state.stop)
    }
    fn already_down_cancellable(&self, key: PhysicalKey) -> Result<bool, OperationError> {
        self.check_target()?;
        self.already_down(key).map_err(OperationError::from)
    }
    fn send_cancellable(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), OperationError> {
        if edge == Edge::Down {
            self.check_target()?;
        }
        let result = self.send(key, edge);
        let mut state = self.0.borrow_mut();
        if edge == Edge::Down && state.lose_focus_after_send {
            state.focused = false;
        }
        if state.stop_after_send == Some(edge) {
            state.stop.store(true, Ordering::Release);
        }
        result.map_err(OperationError::from)
    }
    fn confirmed_keys_clean(&self) -> bool {
        self.0.borrow().helper_clean
    }
    fn target_identity(&self) -> Option<TargetIdentity> {
        Some(self.0.borrow().target)
    }
    fn target_current(&self) -> bool {
        self.0.borrow().focused
    }
    fn already_down(&self, key: PhysicalKey) -> Result<bool, String> {
        let state = self.0.borrow();
        Ok(state.physical.contains(key) || state.synthetic.contains(key))
    }
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
        {
            let mut state = self.0.borrow_mut();
            if edge == Edge::Up && state.helper_clean {
                return Ok(());
            }
            if edge == Edge::Down && !state.focused {
                return Err("target lost".into());
            }
            if edge == Edge::Up && state.fail_up {
                return Err("up refused".into());
            }
            if edge == Edge::Up && !state.synthetic.contains(key) {
                return if state.helper_clean {
                    Ok(())
                } else {
                    Err("unowned backend up".into())
                };
            }
            if edge == Edge::Down {
                state.now += state.delay_next_down;
                state.delay_next_down = 0;
            }
            state.synthetic.set(key, edge == Edge::Down)?;
            let now = state.now;
            state.sent.push((now, key, edge));
        }
        self.emit(key.0, edge, Origin::Injected, false, target(), SESSION);
        let mut state = self.0.borrow_mut();
        if state.lose_next_ack {
            state.lose_next_ack = false;
            Err("down ACK lost".into())
        } else {
            Ok(())
        }
    }
}
impl PhysicalObserver for Rig {
    fn capture(&self, events: &mut Vec<PhysicalEvent>) -> Result<PhysicalSnapshot, String> {
        let snapshot = self.snapshot()?;
        events.append(&mut self.0.borrow_mut().pending);
        Ok(snapshot)
    }
    fn current(&self) -> Result<PhysicalSnapshot, String> {
        let mut snapshot = self.snapshot()?;
        snapshot.at_ns = snapshot.at_ns.saturating_sub(self.0.borrow().current_lag);
        Ok(snapshot)
    }
}

fn song(notes: &[(u64, u8, u64)]) -> Song {
    let mut source =
        pianino_midi::parse(b"MThd\0\0\0\x06\0\0\0\x01\x01\xf4MTrk\0\0\0\x04\0\xff\x2f\0").unwrap();
    for &(ms, pitch, duration) in notes {
        source.notes.push(Note {
            pitch,
            velocity: 80,
            release_velocity: 0,
            attack_order: source.notes.len() as u32,
            attack_event_order: 2 * source.notes.len() as u32,
            release_order: 0,
            release_event_order: 2 * source.notes.len() as u32 + 1,
            channel: 0,
            track: 0,
            port: 0,
            start_tick: ms,
            end_tick: ms + duration,
            start_us: ms * 1000,
            end_us: (ms + duration) * 1000,
        });
        source.duration_ticks = source.duration_ticks.max(ms + duration);
        source.duration_us = source.duration_ticks * 1000;
    }
    source
}
fn game(notes: &[(u64, u8, u64)], ahead: u32) -> GameAttempt {
    let source = song(notes);
    let session = Session::with_skill(
        &source,
        "expert",
        100,
        &measured_fixture(),
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    let mut keys = [None; 128];
    for (position, &key) in b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM".iter().enumerate() {
        keys[position] = PianoKey::from_legacy_vk(key);
    }
    GameAttempt::prepare(
        session,
        &Projection::new(keys).unwrap(),
        ahead,
        3000,
        &AtomicBool::new(false),
    )
    .unwrap()
}
fn owner(rig: &Rig, notes: &[(u64, u8, u64)]) -> Owner<Rig, Rig> {
    Owner::prepare(
        rig.clone(),
        rig.clone(),
        SESSION,
        game(notes, 8000),
        &crate::keys::Mapping::Virtual.preparation(),
        &[],
        &AtomicBool::new(false),
    )
    .unwrap()
}
fn simple(rig: &Rig) -> Owner<Rig, Rig> {
    owner(rig, &[(0, 60, 100), (2000, 62, 500)])
}
fn advance(owner: &mut Owner<Rig, Rig>, rig: &Rig, to_ms: u64) {
    let end = to_ms * 1_000_000;
    while rig.now() < end {
        rig.time((rig.now() + 5_000_000).min(end));
        owner.tick(|| rig.now()).unwrap();
    }
}
fn human_start(owner: &mut Owner<Rig, Rig>, rig: &Rig) {
    advance(owner, rig, 2980);
    rig.physical(0x14, true);
    owner.tick(|| rig.now()).unwrap();
    rig.time(rig.now() + 10_000_000);
    rig.physical(0x14, false);
    owner.tick(|| rig.now()).unwrap();
}

#[test]
fn same_session_scores_only_the_physical_early_attack_and_waits_for_final_helper_ack() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    assert!(owner.start(|| rig.now(), false).is_err());
    assert!(rig.0.borrow().sent.is_empty());
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    assert_eq!(owner.score().points, 100);
    assert_eq!(owner.score().results.hits(), 1);
    advance(&mut owner, &rig, 6100);
    assert_eq!(owner.state(), State::Cleaning);
    assert_eq!(owner.outcome(), None);
    assert_eq!(owner.cleanup(), Cleanup::AwaitingSupervisor);
    assert_eq!(owner.owned_count(), 0);
    assert_eq!(owner.score().results.wrong, 0);
    assert_eq!(owner.score().results.miss, 0);
    assert_eq!(owner.accepted_scheduled_edges(), 2);
    assert_eq!(
        rig.0
            .borrow()
            .sent
            .iter()
            .map(|&(_, key, edge)| (key, edge))
            .collect::<Vec<_>>(),
        [
            (PhysicalKey(0x15), Edge::Down),
            (PhysicalKey(0x15), Edge::Up)
        ]
    );
    assert!(owner.confirm_finalization(SESSION + 1, Ok(())).is_err());
    assert!(owner.confirm_finalization(SESSION, Ok(())).is_err());
    rig.helper_cleanup();
    owner.confirm_finalization(SESSION, Ok(())).unwrap();
    assert_eq!(owner.state(), State::Closed);
    assert_eq!(owner.cleanup(), Cleanup::Confirmed);
    assert_eq!(owner.outcome(), Some(Outcome::Completed));
}

#[test]
fn failed_final_ack_cannot_be_reported_as_completed_after_cleanup() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    advance(&mut owner, &rig, 6100);
    assert!(
        owner
            .confirm_finalization(SESSION, Err("missing final ACK".into()))
            .is_err()
    );
    assert_eq!(owner.cleanup(), Cleanup::AwaitingSupervisor);
    assert_eq!(owner.outcome(), Some(Outcome::Failed));
    rig.helper_cleanup();
    owner.confirm_finalization(SESSION, Ok(())).unwrap();
    assert_eq!(owner.cleanup(), Cleanup::Confirmed);
    assert_eq!(owner.outcome(), Some(Outcome::Failed));
    assert!(owner.into_completed_attempt().is_none());
}

#[test]
fn detailed_game_result_requires_natural_end_and_independent_finalization() {
    for stage in 0..5 {
        let rig = Rig::new();
        let mut owner = simple(&rig);
        if stage > 0 {
            owner.start(|| rig.now(), true).unwrap();
            human_start(&mut owner, &rig);
        }
        if stage > 1 {
            advance(&mut owner, &rig, 6100);
            // Match run_owned: cleanup first calls Stop even after the
            // natural musical terminal, before the final helper ACK.
            owner.stop().unwrap();
        }
        if stage == 3 {
            owner
                .confirm_finalization(SESSION, Err("missing helper receipt".into()))
                .unwrap_err();
        }
        if stage >= 3 {
            rig.helper_cleanup();
            owner.confirm_finalization(SESSION, Ok(())).unwrap();
        }
        let attempt = owner.into_completed_attempt();
        assert_eq!(attempt.is_some(), stage == 4);
        if let Some(attempt) = attempt {
            assert!(attempt.is_finished());
            assert_eq!(attempt.score().results.hits(), 1);
            assert!(
                attempt
                    .review_snapshot(&song(&[(0, 60, 100), (2000, 62, 500)]))
                    .is_ok()
            );
        }
    }
}

#[test]
fn explicit_stop_before_final_ack_cancels_even_the_last_natural_tick() {
    for completed in [false, true] {
        let rig = Rig::new();
        let mut owner = simple(&rig);
        owner.start(|| rig.now(), true).unwrap();
        human_start(&mut owner, &rig);
        if completed {
            advance(&mut owner, &rig, 6100);
            assert_eq!(owner.outcome, Some(Outcome::Completed));
            assert!(owner.game.is_finished());
        }
        // Coordinator's final command barrier runs before independent ACK.
        owner.stop_requested().unwrap();
        owner.stop_requested().unwrap();
        owner.stop().unwrap();
        assert_eq!(owner.outcome(), Some(Outcome::Stopped));
        rig.helper_cleanup();
        owner.confirm_finalization(SESSION, Ok(())).unwrap();
        assert_eq!(owner.state(), State::Closed);
        assert_eq!(owner.cleanup(), Cleanup::Confirmed);
        assert!(owner.into_completed_attempt().is_none());
    }
}

#[test]
fn explicit_stop_preserves_failure_and_does_not_revoke_a_closed_result() {
    for failed in [false, true] {
        let rig = Rig::new();
        let mut owner = simple(&rig);
        owner.start(|| rig.now(), true).unwrap();
        human_start(&mut owner, &rig);
        advance(&mut owner, &rig, 6100);
        if failed {
            owner
                .confirm_finalization(SESSION, Err("lost final ACK".into()))
                .unwrap_err();
            owner.stop_requested().unwrap();
            assert_eq!(owner.outcome(), Some(Outcome::Failed));
        } else {
            // Cleanup Stop must retain natural completion exactly as before.
            owner.stop().unwrap();
        }
        rig.helper_cleanup();
        owner.confirm_finalization(SESSION, Ok(())).unwrap();
        let outcome = owner.outcome();
        owner.stop_requested().unwrap();
        assert_eq!(owner.outcome(), outcome);
        assert_eq!(owner.into_completed_attempt().is_some(), !failed);
    }
}

#[test]
fn explicit_stop_during_release_admission_cannot_send_the_first_note() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.stop_requested().unwrap();
    assert_eq!(owner.outcome(), Some(Outcome::Stopped));
    assert!(owner.start(|| rig.now(), true).is_err());
    assert!(rig.0.borrow().sent.is_empty());
    rig.helper_cleanup();
    owner.confirm_finalization(SESSION, Ok(())).unwrap();
    assert!(owner.into_completed_attempt().is_none());
}

#[test]
fn injected_repeat_and_stale_target_events_cannot_score_or_add_wrong() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    advance(&mut owner, &rig, 2980);
    rig.emit(0x14, Edge::Down, Origin::Injected, false, target(), SESSION);
    rig.emit(
        0x14,
        Edge::Down,
        Origin::Physical,
        false,
        TargetIdentity::new(99, 23, 31).unwrap(),
        SESSION,
    );
    rig.emit(
        0x14,
        Edge::Down,
        Origin::Physical,
        false,
        target(),
        SESSION - 1,
    );
    owner.tick(|| rig.now()).unwrap();
    assert_eq!(owner.score(), Score::default());
    rig.physical(0x14, true);
    owner.tick(|| rig.now()).unwrap();
    rig.emit(0x14, Edge::Down, Origin::Physical, true, target(), SESSION);
    owner.tick(|| rig.now()).unwrap();
    rig.emit(0x14, Edge::Down, Origin::Physical, false, target(), SESSION);
    owner.tick(|| rig.now()).unwrap();
    assert_eq!(owner.score().results.hits(), 1);
    assert_eq!(owner.score().results.wrong, 0);
    rig.physical(0x14, false);
    owner.tick(|| rig.now()).unwrap();
    owner.stop().unwrap();
}

#[test]
fn physical_shift_changes_and_release_never_become_another_attack() {
    let rig = Rig::new();
    let mut owner = owner(&rig, &[(0, 61, 100), (2000, 65, 100)]);
    owner.start(|| rig.now(), true).unwrap();
    advance(&mut owner, &rig, 2975);
    rig.physical(0x2a, true);
    owner.tick(|| rig.now()).unwrap();
    advance(&mut owner, &rig, 2980);
    rig.physical(0x14, true);
    owner.tick(|| rig.now()).unwrap();
    assert_eq!(owner.score().results.hits(), 1);
    rig.physical(0x2a, false);
    owner.tick(|| rig.now()).unwrap();
    rig.physical(0x14, false);
    owner.tick(|| rig.now()).unwrap();
    assert_eq!(owner.score().results.hits(), 1);
    assert_eq!(owner.score().results.wrong, 0);
}

#[test]
fn fresh_baseline_is_required_and_pause_does_not_advance_score() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    rig.physical(0x14, true);
    assert!(owner.start(|| rig.now(), true).is_err());
    rig.physical(0x14, false);
    owner.start(|| rig.now(), true).unwrap();
    advance(&mut owner, &rig, 2900);
    owner.pause(|| rig.now()).unwrap();
    let frozen = (owner.frame(), owner.score(), owner.committed_count());
    rig.time(60_000_000_000);
    owner.tick(|| rig.now()).unwrap();
    assert_eq!(
        (owner.frame(), owner.score(), owner.committed_count()),
        frozen
    );
    rig.physical(0x14, true);
    assert!(owner.resume(|| rig.now()).is_err());
    assert_eq!(owner.state(), State::Paused);
    assert_eq!(owner.score(), frozen.1);
    rig.physical(0x14, false);
    owner.resume(|| rig.now()).unwrap();
    rig.time(rig.now() + 20_000_000);
    rig.physical(0x14, true);
    owner.tick(|| rig.now()).unwrap();
    assert_eq!(owner.score().results.hits(), 1);
    assert_eq!(owner.score().results.miss, 0);
    assert_eq!(owner.score().points, 75);
}

#[test]
fn refused_held_key_resume_preserves_observation_watermark_during_paused_ticks() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    advance(&mut owner, &rig, 2900);
    owner.pause(|| rig.now()).unwrap();
    let frozen = (owner.frame(), owner.score(), owner.committed_count());
    rig.physical(0x14, true);
    assert!(owner.resume(|| rig.now()).is_err());
    assert_eq!(owner.state(), State::Paused);
    for _ in 0..5 {
        rig.time(rig.now() + 20_000_000);
        owner.tick(|| rig.now()).unwrap();
        assert_eq!(owner.state(), State::Paused);
        assert_eq!(
            (owner.frame(), owner.score(), owner.committed_count()),
            frozen
        );
    }
    rig.physical(0x14, false);
    owner.tick(|| rig.now()).unwrap();
    assert_eq!(owner.state(), State::Paused);
    assert_eq!(owner.score(), frozen.1);
    owner.resume(|| rig.now()).unwrap();
    assert_eq!(owner.state(), State::Playing);
    rig.time(rig.now() + 20_000_000);
    rig.physical(0x14, true);
    owner.tick(|| rig.now()).unwrap();
    assert_eq!(owner.score().results.hits(), 1);
    assert_eq!(owner.score().results.wrong, 0);
}

#[test]
fn resume_at_an_acknowledged_attack_never_replays_that_scheduled_edge() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    advance(&mut owner, &rig, 5000);
    assert_eq!(owner.accepted_scheduled_edges(), 1);
    assert_eq!(owner.owned_count(), 1);
    owner.pause(|| rig.now()).unwrap();
    assert_eq!(owner.owned_count(), 0);
    let before = rig.0.borrow().sent.clone();
    rig.time(60_000_000_000);
    owner.resume(|| rig.now()).unwrap();
    owner.tick(|| rig.now()).unwrap();
    assert_eq!(rig.0.borrow().sent, before);
    assert_eq!(owner.accepted_scheduled_edges(), 1);
    advance(&mut owner, &rig, 61_100);
    assert_eq!(rig.0.borrow().sent, before);
    assert_eq!(owner.accepted_scheduled_edges(), 1);
}

#[test]
fn resume_rejects_a_reset_observer_sequence_even_with_fresh_empty_keys() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    owner.pause(|| rig.now()).unwrap();
    assert!(owner.sequence > 0);
    rig.0.borrow_mut().sequence = 0;
    assert!(owner.resume(|| rig.now()).is_err());
    assert_eq!(owner.state(), State::Cleaning);
    assert!(rig.0.borrow().sent.is_empty());
}

#[test]
fn current_snapshot_must_be_fresh_for_the_actual_edge_after_capture() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    advance(&mut owner, &rig, 4995);
    rig.time(5_000_000_000);
    rig.0.borrow_mut().current_lag = 1;
    assert!(owner.tick(|| rig.now()).is_err());
    assert_eq!(owner.state(), State::Cleaning);
    assert!(rig.0.borrow().sent.is_empty());
}

#[test]
fn target_loss_during_start_faults_the_owner_without_any_output() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    rig.0.borrow_mut().focused = false;
    assert!(owner.start(|| rig.now(), true).is_err());
    assert_eq!(owner.state(), State::Cleaning);
    assert_eq!(owner.outcome(), Some(Outcome::Failed));
    rig.0.borrow_mut().focused = true;
    assert!(owner.start(|| rig.now(), true).is_err());
    owner.tick(|| rig.now()).unwrap();
    assert!(rig.0.borrow().sent.is_empty());
}

#[test]
fn stop_and_focus_loss_release_only_accepted_owned_keys_and_never_restart() {
    for focus_loss in [false, true] {
        let rig = Rig::new();
        let mut owner = simple(&rig);
        owner.start(|| rig.now(), true).unwrap();
        human_start(&mut owner, &rig);
        advance(&mut owner, &rig, 5020);
        assert_eq!(owner.owned_count(), 1);
        rig.physical(0x16, true);
        if focus_loss {
            rig.0.borrow_mut().focused = false;
            assert!(owner.tick(|| rig.now()).is_err());
        } else {
            owner.stop().unwrap();
        }
        assert_eq!(owner.owned_count(), 0);
        assert_eq!(owner.cleanup(), Cleanup::AwaitingSupervisor);
        assert!(rig.0.borrow().physical.contains(PhysicalKey(0x16)));
        assert!(
            !rig.0
                .borrow()
                .sent
                .iter()
                .any(|&(_, key, _)| key == PhysicalKey(0x16))
        );
        let sent = rig.0.borrow().sent.len();
        rig.0.borrow_mut().focused = true;
        assert!(owner.start(|| rig.now(), true).is_err());
        owner.tick(|| rig.now()).unwrap();
        assert_eq!(rig.0.borrow().sent.len(), sent);
    }
}

#[test]
fn refused_up_keeps_cleanup_pending_and_blocks_a_new_start() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    advance(&mut owner, &rig, 5020);
    rig.0.borrow_mut().fail_up = true;
    assert!(owner.stop().is_err());
    assert_eq!(owner.owned_count(), 1);
    assert_eq!(owner.cleanup(), Cleanup::PendingOwnedKeys);
    assert!(owner.start(|| rig.now(), true).is_err());
    assert!(owner.confirm_finalization(SESSION, Ok(())).is_err());
    rig.0.borrow_mut().fail_up = false;
    owner.retry_cleanup().unwrap();
    assert_eq!(owner.owned_count(), 0);
    assert_eq!(owner.cleanup(), Cleanup::AwaitingSupervisor);
    rig.helper_cleanup();
    owner.confirm_finalization(SESSION, Ok(())).unwrap();
    assert_eq!(owner.cleanup(), Cleanup::Confirmed);
    assert!(owner.start(|| rig.now(), true).is_err());
}

#[test]
fn physical_collision_does_not_release_the_humans_hold_or_score_a_wrong() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    advance(&mut owner, &rig, 5020);
    rig.physical(0x15, true);
    assert!(owner.tick(|| rig.now()).is_err());
    assert_eq!(owner.cleanup(), Cleanup::PendingOwnedKeys);
    assert_eq!(owner.owned_count(), 1);
    assert_eq!(owner.score().results.wrong, 0);
    rig.physical(0x15, false);
    owner.retry_cleanup().unwrap();
    assert_eq!(owner.owned_count(), 0);
    assert_eq!(owner.cleanup(), Cleanup::AwaitingSupervisor);
}

#[test]
fn final_helper_receipt_reconciles_owned_keys_even_after_observer_and_helper_close() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    advance(&mut owner, &rig, 5020);
    rig.0.borrow_mut().fail_up = true;
    assert!(owner.stop().is_err());
    assert_eq!(owner.owned_count(), 1);
    rig.helper_cleanup();
    rig.0.borrow_mut().observer_failed = true;
    rig.0.borrow_mut().focused = false;
    let sends = rig.0.borrow().sent.len();
    owner.confirm_finalization(SESSION, Ok(())).unwrap();
    assert_eq!(owner.owned_count(), 0);
    assert_eq!(owner.cleanup(), Cleanup::Confirmed);
    assert_eq!(rig.0.borrow().sent.len(), sends);
}

#[test]
fn pause_drains_an_already_captured_human_attack_without_dispatching_new_music() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    advance(&mut owner, &rig, 2975);
    rig.time(2_980_000_000);
    rig.physical(0x14, true);
    owner.pause(|| rig.now()).unwrap();
    assert_eq!(owner.score().results.hits(), 1);
    assert_eq!(owner.score().points, 100);
    assert_eq!(owner.game.frame(), owner.frame());
    assert!(rig.0.borrow().sent.is_empty());
    let frame = owner.frame();
    rig.time(60_000_000_000);
    owner.tick(|| rig.now()).unwrap();
    assert_eq!(owner.frame(), frame);
    assert_eq!(owner.score().results.miss, 0);
}

#[test]
fn control_alt_and_windows_combinations_never_grade_as_human_notes() {
    for modifier in [0x1d, 0x38, 0xe01d, 0xe038, 0xe05b, 0xe05c] {
        let rig = Rig::new();
        let mut owner = simple(&rig);
        owner.start(|| rig.now(), true).unwrap();
        advance(&mut owner, &rig, 2980);
        rig.physical(modifier, true);
        rig.physical(0x14, true);
        owner.tick(|| rig.now()).unwrap();
        assert_eq!(owner.score(), Score::default());
        rig.physical(modifier, false);
        owner.tick(|| rig.now()).unwrap();
        assert_eq!(owner.score(), Score::default());
        rig.physical(0x14, false);
        owner.tick(|| rig.now()).unwrap();
        rig.physical(0x14, true);
        owner.tick(|| rig.now()).unwrap();
        assert_eq!(owner.score().results.hits(), 1);
        assert_eq!(owner.score().results.wrong, 0);
    }
}

#[test]
fn lost_down_ack_never_turns_an_empty_parent_ledger_into_final_cleanup() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    advance(&mut owner, &rig, 4995);
    rig.0.borrow_mut().lose_next_ack = true;
    rig.time(5_000_000_000);
    assert!(owner.tick(|| rig.now()).is_err());
    assert_eq!(owner.owned_count(), 0);
    assert!(rig.0.borrow().synthetic.contains(PhysicalKey(0x15)));
    assert_eq!(owner.cleanup(), Cleanup::AwaitingSupervisor);
    assert_eq!(owner.accepted_scheduled_edges(), 0);
    assert!(
        owner
            .confirm_finalization(SESSION, Err("helper unconfirmed".into()))
            .is_err()
    );
    rig.helper_cleanup();
    owner.confirm_finalization(SESSION, Ok(())).unwrap();
    assert_eq!(owner.cleanup(), Cleanup::Confirmed);
}

#[test]
fn delayed_ack_rechecks_the_source_before_a_second_due_attack() {
    let rig = Rig::new();
    let mut owner = owner(
        &rig,
        &[
            (0, 60, 100),
            (2000, 60, 100),
            (2000, 62, 100),
            (2000, 64, 100),
        ],
    );
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    advance(&mut owner, &rig, 4995);
    rig.0.borrow_mut().delay_next_down = 40_000_000;
    rig.time(5_000_000_000);
    assert!(owner.tick(|| rig.now()).is_err());
    assert_eq!(owner.outcome(), Some(Outcome::Failed));
    let trace = &rig.0.borrow().sent;
    assert_eq!(
        trace
            .iter()
            .filter(|&&(_, _, edge)| edge == Edge::Down)
            .count(),
        1
    );
    assert_eq!(
        trace
            .iter()
            .filter(|&&(_, _, edge)| edge == Edge::Up)
            .count(),
        1
    );
    assert_eq!(owner.owned_count(), 0);
}

#[test]
fn stalled_or_reversed_clock_never_dumps_overdue_events() {
    for backwards in [false, true] {
        let rig = Rig::new();
        rig.time(1_000_000_000);
        let mut owner = simple(&rig);
        owner.start(|| rig.now(), true).unwrap();
        rig.time(if backwards {
            999_999_999
        } else {
            1_100_000_001
        });
        assert!(owner.tick(|| rig.now()).is_err());
        assert!(rig.0.borrow().sent.is_empty());
        assert_eq!(owner.state(), State::Cleaning);
    }
}

#[test]
fn missing_physical_stream_and_stale_baseline_cannot_enable_output() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    rig.time(1_000_000_000);
    rig.0.borrow_mut().snapshot_lag = 1;
    assert!(owner.start(|| rig.now(), true).is_err());
    assert!(rig.0.borrow().sent.is_empty());
    rig.0.borrow_mut().snapshot_lag = 0;
    owner.start(|| rig.now(), true).unwrap();
    rig.0.borrow_mut().observer_failed = true;
    assert!(owner.tick(|| rig.now()).is_err());
    assert!(rig.0.borrow().sent.is_empty());
}

#[test]
fn lost_unknown_stale_or_overflowed_events_stop_before_the_due_automatic_edge() {
    for fault in 0..4 {
        let rig = Rig::new();
        let mut owner = simple(&rig);
        owner.start(|| rig.now(), true).unwrap();
        human_start(&mut owner, &rig);
        advance(&mut owner, &rig, 4995);
        rig.time(5_000_000_000);
        match fault {
            0 => rig.0.borrow_mut().sequence += 1,
            1 => rig.emit(0x16, Edge::Down, Origin::Unknown, false, target(), SESSION),
            2 => {
                rig.emit(0x16, Edge::Down, Origin::Physical, false, target(), SESSION);
                rig.0.borrow_mut().pending[0].at_ns = 4_994_000_000;
            }
            _ => {
                for _ in 0..=MAX_INPUT_EVENTS {
                    rig.emit(0x16, Edge::Down, Origin::Injected, false, target(), SESSION);
                }
            }
        }
        assert!(owner.tick(|| rig.now()).is_err());
        assert_eq!(owner.outcome(), Some(Outcome::Failed));
        assert!(rig.0.borrow().sent.is_empty());
        assert_eq!(owner.score().results.wrong, 0);
    }
}

#[test]
fn short_play_pause_cycles_retain_fractional_active_time_only() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    for _ in 0..100 {
        rig.time(rig.now() + 11_337);
        owner.pause(|| rig.now()).unwrap();
        rig.time(rig.now() + 1_000_000_000);
        owner.resume(|| rig.now()).unwrap();
    }
    assert_eq!(
        owner.frame(),
        11_337 * 100 * u64::from(RATE) / 1_000_000_000
    );
    assert_eq!(owner.frame(), owner.game.frame());
    assert_eq!(owner.score(), Score::default());
    assert!(rig.0.borrow().sent.is_empty());
}

#[test]
fn source_layout_mismatch_is_rejected_before_any_edge() {
    let rig = Rig::new();
    let mut layout = crate::keys::Mapping::Virtual.preparation();
    layout[60] = layout[62];
    assert!(
        Owner::prepare(
            rig.clone(),
            rig.clone(),
            SESSION,
            game(&[(0, 60, 100), (2000, 62, 100)], 0),
            &layout,
            &[],
            &AtomicBool::new(false)
        )
        .is_err()
    );
    assert!(rig.0.borrow().sent.is_empty());
}

#[test]
fn actual_owner_dispatch_and_adaptation_keep_every_committed_phrase() {
    let rig = Rig::new();
    let notes: Vec<_> = (0..6)
        .flat_map(|phrase| {
            (0..16).map(move |i| {
                (
                    phrase * 10_000 + i * 300,
                    [60, 62, 64, 65, 67, 69, 71, 72][i as usize % 8],
                    100,
                )
            })
        })
        .collect();
    let mut owner = Owner::prepare(
        rig.clone(),
        rig.clone(),
        SESSION,
        game(&notes, 8250),
        &crate::keys::Mapping::Virtual.preparation(),
        &[],
        &AtomicBool::new(false),
    )
    .unwrap();
    owner.start(|| rig.now(), true).unwrap();
    advance(&mut owner, &rig, 29_000);
    assert_eq!(owner.committed_level(0), Some(Level::Expert));
    assert_eq!(owner.committed_level(1), Some(Level::Expert));
    assert_eq!(owner.committed_level(2), Some(Level::Expert));
    assert_eq!(owner.committed_level(3), Some(Level::Hard));
    assert!(owner.accepted_scheduled_edges() > 0);
    assert_eq!(owner.score().results.wrong, 0);
    owner.stop().unwrap();
    assert_eq!(owner.owned_count(), 0);
}

#[test]
fn fixed_owner_dispatches_only_the_admitted_tier_and_requires_final_ack() {
    let rig = Rig::new();
    let source = song(&[(0, 60, 100), (200, 60, 100), (2000, 60, 100)]);
    let session = Session::with_skill(
        &source,
        "expert",
        100,
        &measured_fixture(),
        &pianino_assist::fixed::Skill::record_layout(),
    )
    .unwrap();
    let mut keys = [None; 128];
    for (position, &key) in b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM".iter().enumerate() {
        keys[position] = PianoKey::from_legacy_vk(key);
    }
    let game = GameAttempt::prepare_fixed(
        session,
        &Projection::new(keys).unwrap(),
        0,
        3000,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(game.prepared().fixed_level(), Some(Level::Expert));
    for other in Level::ALL
        .into_iter()
        .filter(|&level| level != Level::Expert)
    {
        assert!(
            KeyPlan::prepare_game_phrase(
                game.prepared(),
                0,
                other,
                game.origin_frame(),
                game.duration_frame(),
                &AtomicBool::new(false),
            )
            .is_err()
        );
    }
    let mut owner = Owner::prepare(
        rig.clone(),
        rig.clone(),
        SESSION,
        game,
        &crate::keys::Mapping::Virtual.preparation(),
        &[],
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(rig.0.borrow().sent.is_empty());
    owner.start(|| rig.now(), true).unwrap();
    advance(&mut owner, &rig, 5800);
    assert_eq!(owner.committed_level(0), Some(Level::Expert));
    assert_eq!(owner.score().results.hits(), 0);
    assert_eq!(owner.score().results.miss, 2);
    assert_eq!(owner.accepted_scheduled_edges(), 2);
    assert_eq!(owner.owned_count(), 0);
    assert_eq!(owner.outcome(), None);
    assert_eq!(
        rig.0
            .borrow()
            .sent
            .iter()
            .map(|&(_, key, edge)| (key, edge))
            .collect::<Vec<_>>(),
        [
            (PhysicalKey(0x14), Edge::Down),
            (PhysicalKey(0x14), Edge::Up),
        ]
    );
    rig.helper_cleanup();
    owner.confirm_finalization(SESSION, Ok(())).unwrap();
    assert_eq!(owner.outcome(), Some(Outcome::Completed));
}

#[test]
fn explicit_cancel_during_start_observation_stops_without_claiming_focus_loss() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    rig.0.borrow_mut().stop_after_observation = true;
    assert_eq!(
        owner.start_cancellable(|| rig.now(), true),
        Err(OperationError::Cancelled)
    );
    assert_eq!(owner.outcome(), Some(Outcome::Stopped));
    assert!(owner.error().is_none());
    assert!(rig.0.borrow().sent.is_empty());
    assert_eq!(owner.cleanup(), Cleanup::AwaitingSupervisor);
    assert!(owner.confirm_finalization(SESSION, Ok(())).is_err());
    rig.helper_cleanup();
    owner.confirm_finalization(SESSION, Ok(())).unwrap();
    assert_eq!(owner.state(), State::Closed);
}

#[test]
fn explicit_cancel_after_accepted_down_keeps_ownership_until_actual_up() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    advance(&mut owner, &rig, 4995);
    rig.0.borrow_mut().stop_after_send = Some(Edge::Down);
    rig.time(5_000_000_000);
    assert_eq!(
        owner.tick_cancellable(|| rig.now()),
        Err(OperationError::Cancelled)
    );
    assert_eq!(owner.outcome(), Some(Outcome::Stopped));
    assert!(owner.error().is_none());
    let edges: Vec<_> = rig
        .0
        .borrow()
        .sent
        .iter()
        .map(|&(_, key, edge)| (key, edge))
        .collect();
    assert_eq!(
        edges,
        [
            (PhysicalKey(0x15), Edge::Down),
            (PhysicalKey(0x15), Edge::Up)
        ]
    );
    assert_eq!(owner.accepted_scheduled_edges(), 1);
    assert_eq!(owner.owned_count(), 0);
    assert_eq!(owner.cleanup(), Cleanup::AwaitingSupervisor);
    assert!(owner.confirm_finalization(SESSION, Ok(())).is_err());
    rig.helper_cleanup();
    owner.confirm_finalization(SESSION, Ok(())).unwrap();
    assert_eq!(owner.accepted_scheduled_edges(), 1);
    assert!(owner.into_completed_attempt().is_none());
}

#[test]
fn explicit_cancel_during_pause_or_resume_keeps_normal_stopped_outcome() {
    for resume in [false, true] {
        let rig = Rig::new();
        let mut owner = simple(&rig);
        owner.start(|| rig.now(), true).unwrap();
        human_start(&mut owner, &rig);
        advance(&mut owner, &rig, 5020);
        if resume {
            owner.pause(|| rig.now()).unwrap();
        }
        rig.0.borrow_mut().stop_after_observation = true;
        let result = if resume {
            owner.resume_cancellable(|| rig.now())
        } else {
            owner.pause_cancellable(|| rig.now())
        };
        assert_eq!(result, Err(OperationError::Cancelled));
        assert_eq!(owner.outcome(), Some(Outcome::Stopped));
        assert!(owner.error().is_none());
        assert_eq!(owner.owned_count(), 0);
        rig.helper_cleanup();
        owner.confirm_finalization(SESSION, Ok(())).unwrap();
    }
}

#[test]
fn observer_failure_returned_with_later_stop_remains_the_original_fault() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    rig.0.borrow_mut().observer_failed = true;
    rig.0.borrow_mut().stop_on_observer_failure = true;
    assert_eq!(
        owner.tick_cancellable(|| rig.now()),
        Err(OperationError::Fault("physical stream lost".into()))
    );
    assert!(rig.0.borrow().stop.load(Ordering::Acquire));
    assert_eq!(owner.outcome(), Some(Outcome::Failed));
    assert_eq!(owner.error(), Some("physical stream lost"));
}

#[test]
fn lost_down_ack_with_later_stop_is_never_reclassified_as_cancelled() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    advance(&mut owner, &rig, 4995);
    rig.0.borrow_mut().stop_after_send = Some(Edge::Down);
    rig.0.borrow_mut().lose_next_ack = true;
    rig.time(5_000_000_000);
    assert_eq!(
        owner.tick_cancellable(|| rig.now()),
        Err(OperationError::Fault("down ACK lost".into()))
    );
    assert_eq!(owner.accepted_scheduled_edges(), 0);
    assert_eq!(owner.outcome(), Some(Outcome::Failed));
    assert_eq!(owner.error(), Some("down ACK lost"));
    rig.helper_cleanup();
    owner.confirm_finalization(SESSION, Ok(())).unwrap();
    assert_eq!(owner.outcome(), Some(Outcome::Failed));
    assert!(owner.into_completed_attempt().is_none());
}

#[test]
fn cancelled_game_preparation_is_distinct_from_invalid_preparation() {
    let rig = Rig::new();
    let stop = AtomicBool::new(true);
    let result = Owner::prepare_cancellable(
        rig.clone(),
        rig.clone(),
        SESSION,
        game(&[(0, 60, 100), (2000, 62, 500)], 8000),
        &crate::keys::Mapping::Virtual.preparation(),
        &[],
        &stop,
    );
    assert!(matches!(result, Err(OperationError::Cancelled)));
    let result = Owner::prepare_cancellable(
        rig.clone(),
        rig.clone(),
        0,
        game(&[(0, 60, 100), (2000, 62, 500)], 8000),
        &crate::keys::Mapping::Virtual.preparation(),
        &[],
        &stop,
    );
    assert!(matches!(result, Err(OperationError::Fault(_))));
    assert!(rig.0.borrow().sent.is_empty());
}

#[test]
fn post_ack_focus_fault_retains_the_actual_scheduled_down_count() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    advance(&mut owner, &rig, 4995);
    rig.0.borrow_mut().lose_focus_after_send = true;
    rig.time(5_000_000_000);
    assert!(matches!(
        owner.tick_cancellable(|| rig.now()),
        Err(OperationError::Fault(_))
    ));
    assert_eq!(owner.accepted_scheduled_edges(), 1);
    assert_eq!(owner.outcome(), Some(Outcome::Failed));
    assert_eq!(owner.owned_count(), 0);
    let edges: Vec<_> = rig
        .0
        .borrow()
        .sent
        .iter()
        .map(|&(_, key, edge)| (key, edge))
        .collect();
    assert_eq!(
        edges,
        [
            (PhysicalKey(0x15), Edge::Down),
            (PhysicalKey(0x15), Edge::Up)
        ]
    );
    rig.helper_cleanup();
    owner.confirm_finalization(SESSION, Ok(())).unwrap();
    assert_eq!(owner.accepted_scheduled_edges(), 1);
    assert_eq!(owner.outcome(), Some(Outcome::Failed));
}

#[test]
fn preexisting_owned_conflict_does_not_credit_a_second_scheduled_down() {
    let rig = Rig::new();
    let mut owner = simple(&rig);
    owner.start(|| rig.now(), true).unwrap();
    human_start(&mut owner, &rig);
    advance(&mut owner, &rig, 5020);
    let before = owner.accepted_scheduled_edges();
    assert_eq!(before, 1);
    assert!(matches!(
        Owner::<Rig, Rig>::scheduled_edge(
            &mut owner.ledger,
            SESSION,
            PhysicalKey(0x15),
            Edge::Down,
            &mut owner.completed_acks
        ),
        Err(OperationError::Fault(_))
    ));
    assert_eq!(owner.completed_acks, 0);
    assert_eq!(owner.accepted_scheduled_edges(), before);
    assert_eq!(rig.0.borrow().sent.len(), 1);
    owner.stop().unwrap();
    assert_eq!(owner.accepted_scheduled_edges(), before);
}
