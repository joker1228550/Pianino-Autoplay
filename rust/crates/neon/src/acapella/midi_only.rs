//! Explicit reviewed MIDI-only transport. No audio route, vocal reader or
//! automatic interaction. The caller owns the retained target/helper and
//! asks for Start only after the musician has seated manually.
mod bindings;
use super::{
    input::{Edge, InputBackend, Ledger},
    operation::OperationError,
    scheduler::{DeliveryKind, Driver, TimingStats},
};
pub use bindings::{MidiCommands, MidiControls};
use pianino_preview::RATE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Armed,
    Playing,
    Paused,
    Closed,
    Faulted,
}

pub struct Transport<B: InputBackend> {
    ledger: Ledger<B>,
    driver: Driver,
    state: State,
    anchor_ns: u64,
    anchor_frame: u64,
    // Fractional frame numerator at the current anchor, over 1e9.
    // Repeated pauses must not discard a fraction of an active frame.
    anchor_fraction: u32,
    last_ns: u64,
    frame: u64,
    cleanup_confirmed: bool,
    // A positive Down ACK can precede a terminal post-delivery admission
    // result. Driver cannot commit that failed callback's cursor, but the
    // acknowledged input must remain visible in delivery diagnostics.
    terminal_acks: [usize; 2],
}

impl<B: InputBackend> Transport<B> {
    pub fn new(ledger: Ledger<B>, driver: Driver) -> Result<Self, String> {
        if !ledger.is_music_only() || driver.timeline().vocal_frames() != 0 {
            return Err("Нужен отдельный MIDI-сеанс без микрофона.".into());
        }
        Ok(Self {
            ledger,
            driver,
            state: State::Armed,
            anchor_ns: 0,
            anchor_frame: 0,
            anchor_fraction: 0,
            last_ns: 0,
            frame: 0,
            cleanup_confirmed: true,
            terminal_acks: [0; 2],
        })
    }

    pub fn state(&self) -> State {
        self.state
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub fn duration(&self) -> u64 {
        self.driver.duration()
    }
    pub fn stats(&self) -> TimingStats {
        let mut stats = self.driver.stats();
        stats.delivered += self.terminal_acks[0];
        stats.restored += self.terminal_acks[1];
        stats
    }
    /// Local ledger only; the supervising child must confirm independently.
    pub fn cleanup_confirmed(&self) -> bool {
        self.cleanup_confirmed
    }

    pub fn start(&mut self, now_ns: u64, explicit_ready: bool) -> Result<(), String> {
        self.start_cancellable(now_ns, explicit_ready)
            .map_err(Into::into)
    }

    pub fn start_cancellable(
        &mut self,
        now_ns: u64,
        explicit_ready: bool,
    ) -> Result<(), OperationError> {
        if self.state != State::Armed || !explicit_ready {
            return Err("Подтвердите ручную посадку и запуск MIDI.".into());
        }
        if let Err(error) = self.ledger.enter_playing_cancellable(self.ledger.session()) {
            return self.fail_cancellable(error);
        }
        self.anchor_ns = now_ns;
        self.last_ns = now_ns;
        self.state = State::Playing;
        self.cleanup_confirmed = false;
        Ok(())
    }

    fn current_cancellable(&mut self, now_ns: u64) -> Result<(), OperationError> {
        if now_ns < self.last_ns {
            return self.fail_cancellable("Обратное движение часов MIDI.".into());
        }
        if let Err(error) = self.ledger.check_target() {
            return self.fail_cancellable(error);
        }
        self.last_ns = now_ns;
        Ok(())
    }

    pub fn tick(&mut self, now_ns: impl Fn() -> u64) -> Result<(), String> {
        self.tick_cancellable(now_ns).map_err(Into::into)
    }

    pub fn tick_cancellable(&mut self, now_ns: impl Fn() -> u64) -> Result<(), OperationError> {
        if !matches!(self.state, State::Playing | State::Paused) {
            return Ok(());
        }
        self.current_cancellable(now_ns())?;
        if self.state == State::Paused {
            return Ok(());
        }
        let anchor = (self.anchor_ns, self.anchor_frame, self.anchor_fraction);
        let duration = self.duration();
        let session = self.ledger.session();
        let ledger = &mut self.ledger;
        let last_ns = &mut self.last_ns;
        let frame = &mut self.frame;
        let terminal_acks = &mut self.terminal_acks;
        if let Err(error) = self.driver.advance_midi_clocked_delivery_cancellable(
            || {
                let now = now_ns();
                if now < *last_ns {
                    return Err("Обратное движение часов MIDI.".into());
                }
                *last_ns = now;
                // Display stops at the reviewed duration. The deadline
                // clock must not: a last release can still owe its physical
                // hold after a slightly late accepted Down, and a genuinely
                // overdue Up must retain its full observed lateness.
                let source = Self::position_from(anchor, u64::MAX, now).0;
                *frame = source.min(duration);
                Ok(source)
            },
            || now_ns() / 1_000_000,
            |key, edge, kind| Self::scheduled_edge(ledger, session, key, edge, kind, terminal_acks),
        ) {
            return self.fail_cancellable(error);
        }
        if self.frame == self.duration() && self.driver.finished() {
            self.stop_cancellable()?;
        }
        Ok(())
    }

    fn scheduled_edge(
        ledger: &mut Ledger<B>,
        session: u64,
        key: super::voice_key::PhysicalKey,
        edge: Edge,
        kind: DeliveryKind,
        terminal_acks: &mut [usize; 2],
    ) -> Result<(), OperationError> {
        let owned_before = ledger.owned_music(key);
        let result = match edge {
            Edge::Down => ledger.music_down_cancellable(session, key),
            Edge::Up => ledger.music_up_cancellable(session, key),
        };
        // Only the accepted transition creates ownership. Never count a
        // missing/rejected ACK, an already-owned conflict or cleanup Up.
        if result.is_err() && edge == Edge::Down && !owned_before && ledger.owned_music(key) {
            terminal_acks[usize::from(kind == DeliveryKind::Restore)] += 1;
        }
        result
    }

    fn position_at(&self, now_ns: u64) -> (u64, u32) {
        Self::position_from(
            (self.anchor_ns, self.anchor_frame, self.anchor_fraction),
            u64::MAX,
            now_ns,
        )
    }

    fn position_from(anchor: (u64, u64, u32), duration: u64, now_ns: u64) -> (u64, u32) {
        // current() has already validated monotonicity. Keep the same
        // rational clock across ticks and every pause/resume boundary.
        let scaled = u128::from(now_ns - anchor.0) * u128::from(RATE) + u128::from(anchor.2);
        let frame = u128::from(anchor.1) + scaled / 1_000_000_000;
        if frame >= u128::from(duration) {
            (duration, 0)
        } else {
            (frame as u64, (scaled % 1_000_000_000) as u32)
        }
    }

    /// Freeze at the accepted request time without dispatching pending
    /// attacks. Actual key-release acknowledgement has a separate clock:
    /// a slow helper must never shorten the next physical key gap.
    pub fn pause(&mut self, now_ns: u64, acknowledged_ms: impl Fn() -> u64) -> Result<(), String> {
        self.pause_cancellable(now_ns, acknowledged_ms)
            .map_err(Into::into)
    }

    pub fn pause_cancellable(
        &mut self,
        now_ns: u64,
        acknowledged_ms: impl Fn() -> u64,
    ) -> Result<(), OperationError> {
        if self.state != State::Playing {
            return Err("MIDI не воспроизводится.".into());
        }
        self.current_cancellable(now_ns)?;
        let (frame, fraction) = self.position_at(now_ns);
        if let Err(error) = self.ledger.pause_cancellable(self.ledger.session()) {
            return self.fail_cancellable(error);
        }
        self.driver.pause(acknowledged_ms());
        self.frame = frame.min(self.duration());
        self.anchor_frame = frame;
        self.anchor_fraction = fraction;
        self.anchor_ns = now_ns;
        self.state = State::Paused;
        Ok(())
    }

    /// Seek only after the ledger has confirmed the musical keys are up.
    /// The driver retains the exact physical timing constraints. No key
    /// is injected until a fresh explicit Resume.
    pub fn seek(&mut self, now_ns: u64, frame: u64) -> Result<(), String> {
        self.seek_cancellable(now_ns, frame).map_err(Into::into)
    }

    pub fn seek_cancellable(&mut self, now_ns: u64, frame: u64) -> Result<(), OperationError> {
        if self.state != State::Paused || frame > self.duration() {
            return Err("Перемотка MIDI доступна только на паузе.".into());
        }
        self.current_cancellable(now_ns)?;
        self.driver.seek(frame)?;
        self.frame = frame;
        self.anchor_frame = frame;
        self.anchor_fraction = 0;
        self.anchor_ns = now_ns;
        Ok(())
    }

    pub fn resume(&mut self, now_ns: u64) -> Result<(), String> {
        self.resume_cancellable(now_ns).map_err(Into::into)
    }

    pub fn resume_cancellable(&mut self, now_ns: u64) -> Result<(), OperationError> {
        if self.state != State::Paused {
            return Err("MIDI не на паузе.".into());
        }
        self.current_cancellable(now_ns)?;
        if let Err(error) = self.ledger.resume_cancellable(self.ledger.session()) {
            return self.fail_cancellable(error);
        }
        // Pause/Seek already retained the exact source anchor. The public
        // frame may be clamped during the final release and cannot replace
        // that anchor without rewinding the deadline clock on Resume.
        self.anchor_ns = now_ns;
        self.driver.resume();
        self.state = State::Playing;
        Ok(())
    }

    pub fn stop(&mut self) -> Result<(), String> {
        self.stop_cancellable().map_err(Into::into)
    }

    pub fn stop_cancellable(&mut self) -> Result<(), OperationError> {
        let result = self.ledger.stop_cancellable(self.ledger.session());
        self.cleanup_confirmed = result.is_ok();
        if matches!(result, Err(OperationError::Fault(_))) {
            self.state = State::Faulted;
        } else if result.is_ok() && self.state != State::Faulted {
            self.state = State::Closed;
        }
        result
    }

    fn fail_cancellable<T>(&mut self, error: OperationError) -> Result<T, OperationError> {
        if matches!(error, OperationError::Fault(_)) {
            self.state = State::Faulted;
        }
        match (error, self.stop_cancellable()) {
            (OperationError::Cancelled, Err(error @ OperationError::Fault(_))) => Err(error),
            (error, _) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::{audio::Timeline, scheduler::KeyPlan, voice_key::PhysicalKey};
    use pianino_assist::majestic::{Key, KeyDeadline, Layout, Timing};
    use std::{cell::RefCell, rc::Rc};

    mod release_tail;

    #[derive(Default)]
    struct Mock {
        focus: bool,
        stopped: bool,
        edges: Vec<(PhysicalKey, Edge)>,
        now_ms: u64,
        release_delay_ms: u64,
        attack_delay_ms: u64,
        stop_after_read: bool,
        read_fault: bool,
        fail_edge: Option<Edge>,
        stop_after_edge: Option<Edge>,
        lose_after_down: bool,
    }
    #[derive(Clone)]
    struct Backend(Rc<RefCell<Mock>>);
    impl InputBackend for Backend {
        fn target_current(&self) -> bool {
            let state = self.0.borrow();
            state.focus && !state.stopped
        }
        fn check_target(&self) -> Result<(), OperationError> {
            let state = self.0.borrow();
            if !state.focus {
                Err("focus fault".into())
            } else if state.stopped {
                Err(OperationError::Cancelled)
            } else {
                Ok(())
            }
        }
        fn already_down(&self, _: PhysicalKey) -> Result<bool, String> {
            let mut state = self.0.borrow_mut();
            if state.stop_after_read {
                state.stopped = true;
            }
            if state.read_fault {
                return Err("physical read fault".into());
            }
            Ok(false)
        }
        fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
            let mut state = self.0.borrow_mut();
            if state.stop_after_edge == Some(edge) {
                state.stopped = true;
            }
            if state.fail_edge == Some(edge) {
                return Err("edge ACK fault".into());
            }
            state.edges.push((key, edge));
            if edge == Edge::Up {
                state.now_ms += state.release_delay_ms;
            } else {
                state.now_ms += state.attack_delay_ms;
                if state.lose_after_down {
                    state.focus = false;
                }
            }
            Ok(())
        }
        fn send_cancellable(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), OperationError> {
            if edge == Edge::Down {
                self.check_target()?;
            }
            self.send(key, edge).map_err(Into::into)
        }
    }

    fn fixture() -> (Transport<Backend>, Rc<RefCell<Mock>>) {
        fixture_with_deadlines(&[
            KeyDeadline {
                at_us: 100_000,
                code: 30,
                down: true,
            },
            KeyDeadline {
                at_us: 150_000,
                code: 30,
                down: false,
            },
        ])
    }

    fn fixture_with_deadlines(
        deadlines: &[KeyDeadline],
    ) -> (Transport<Backend>, Rc<RefCell<Mock>>) {
        let state = Rc::new(RefCell::new(Mock {
            focus: true,
            ..Mock::default()
        }));
        let mut layout: Layout = [None; 128];
        layout[60] = Some(Key {
            code: 30,
            shift: false,
        });
        layout[62] = Some(Key {
            code: 31,
            shift: false,
        });
        let timing = Timing {
            hold_ms: 20,
            key_gap_ms: 8,
            modifier_lead_ms: 2,
            max_notes_per_burst: 128,
            burst_gap_ms: 2,
            ..Timing::default()
        };
        let plan =
            KeyPlan::from_deadlines_with_timeline(deadlines, 44100, timing, Timeline::midi_only)
                .unwrap();
        let ledger = Ledger::new_music_only(Backend(Rc::clone(&state)), 1, &layout, &[]).unwrap();
        (
            Transport::new(ledger, plan.driver(50).unwrap()).unwrap(),
            state,
        )
    }

    #[test]
    fn paused_seek_is_silent_and_restores_only_a_sustain_on_explicit_resume() {
        let (mut t, state) = fixture();
        t.start(0, true).unwrap();
        assert!(t.seek(1, 4410).is_err());
        t.tick(|| 100_000_000).unwrap();
        t.pause(110_000_000, || 110).unwrap();
        let released = state.borrow().edges.clone();
        assert_eq!(
            released,
            vec![(PhysicalKey(30), Edge::Down), (PhysicalKey(30), Edge::Up)]
        );
        let sustain = 5292;
        t.seek(200_000_000, sustain).unwrap();
        t.tick(|| 500_000_000).unwrap();
        assert_eq!(t.frame(), sustain);
        assert_eq!(state.borrow().edges, released);
        assert!(t.seek(500_000_001, t.duration() + 1).is_err());
        t.resume(600_000_000).unwrap();
        t.tick(|| 600_000_000).unwrap();
        assert_eq!(
            state.borrow().edges.last(),
            Some(&(PhysicalKey(30), Edge::Down))
        );
        t.tick(|| 630_000_000).unwrap();
        assert_eq!(
            state.borrow().edges.last(),
            Some(&(PhysicalKey(30), Edge::Up))
        );
        assert_eq!(state.borrow().edges.len(), 4);
        t.stop().unwrap();
    }

    #[test]
    fn delayed_ack_cannot_send_the_rest_of_a_late_midi_chord() {
        let (mut t, state) = fixture_with_deadlines(&[
            KeyDeadline {
                at_us: 100_000,
                code: 30,
                down: true,
            },
            KeyDeadline {
                at_us: 100_000,
                code: 31,
                down: true,
            },
            KeyDeadline {
                at_us: 200_000,
                code: 30,
                down: false,
            },
            KeyDeadline {
                at_us: 200_000,
                code: 31,
                down: false,
            },
        ]);
        state.borrow_mut().now_ms = 100;
        state.borrow_mut().attack_delay_ms = 60;
        t.start(0, true).unwrap();
        assert!(t.tick(|| state.borrow().now_ms * 1_000_000).is_err());
        assert_eq!(t.state(), State::Faulted);
        assert!(t.cleanup_confirmed());
        assert_eq!(
            state.borrow().edges,
            [(PhysicalKey(30), Edge::Down), (PhysicalKey(30), Edge::Up)]
        );
        assert_eq!(t.stats().delivered, 1);
        assert!(t.stats().deadline_failed);
    }

    #[test]
    fn paused_seek_never_reopens_a_lost_target_or_a_closed_session() {
        let (mut t, state) = fixture();
        t.start(0, true).unwrap();
        t.pause(10_000_000, || 10).unwrap();
        state.borrow_mut().focus = false;
        assert!(t.seek(20_000_000, 0).is_err());
        assert_eq!(t.state(), State::Faulted);
        assert!(t.cleanup_confirmed());
        state.borrow_mut().focus = true;
        assert!(t.resume(30_000_000).is_err());
        assert!(t.seek(40_000_000, 0).is_err());
        assert!(state.borrow().edges.is_empty());
    }

    #[test]
    fn notes_only_explicit_start_pause_and_focus_loss_never_hold_voice() {
        let (mut t, state) = fixture();
        assert!(t.start(0, false).is_err());
        assert!(state.borrow().edges.is_empty());
        t.start(0, true).unwrap();
        t.tick(|| 100_000_000).unwrap();
        assert_eq!(state.borrow().edges, vec![(PhysicalKey(30), Edge::Down)]);
        t.pause(110_000_000, || 110).unwrap();
        assert_eq!(t.frame(), 4851);
        t.tick(|| 500_000_000).unwrap();
        assert_eq!(t.frame(), 4851);
        t.resume(510_000_000).unwrap();
        t.tick(|| 560_000_000).unwrap();
        assert_eq!(
            state.borrow().edges,
            vec![(PhysicalKey(30), Edge::Down), (PhysicalKey(30), Edge::Up)]
        );
        state.borrow_mut().focus = false;
        assert!(t.tick(|| 570_000_000).is_err());
        assert!(t.cleanup_confirmed());
        assert_eq!(t.state(), State::Faulted);
    }
    #[test]
    fn pause_freezes_current_frame_without_sending_due_attacks() {
        let (mut t, state) = fixture();
        t.start(0, true).unwrap();
        t.tick(|| 90_000_000).unwrap();
        t.pause(110_000_000, || 110).unwrap();
        assert_eq!(t.frame(), 4851);
        assert!(state.borrow().edges.is_empty());
        assert_eq!(t.stats().processed, 0);
        t.tick(|| 400_000_000).unwrap();
        assert_eq!(t.frame(), 4851);
        t.resume(500_000_000).unwrap();
        t.tick(|| 500_000_000).unwrap();
        assert_eq!(state.borrow().edges, [(PhysicalKey(30), Edge::Down)]);
        t.tick(|| 540_000_000).unwrap();
        assert_eq!(
            state.borrow().edges,
            [(PhysicalKey(30), Edge::Down), (PhysicalKey(30), Edge::Up)]
        );
        assert_eq!(t.stats().delivered, 2);
        assert!(!t.stats().deadline_failed);
    }

    #[test]
    fn repeated_short_pauses_preserve_fractional_active_time() {
        let (mut t, state) = fixture();
        t.start(0, true).unwrap();
        let mut now = 0;
        for _ in 0..1000 {
            now += 10_001;
            t.pause(now, || now / 1_000_000).unwrap();
            now += 1_000_000;
            t.resume(now).unwrap();
        }
        t.tick(|| now).unwrap();
        assert_eq!(t.frame(), 441);
        assert!(state.borrow().edges.is_empty());
        assert_eq!(t.stats().processed, 0);
    }

    #[test]
    fn pause_release_ack_preserves_real_gap_after_immediate_seek_resume() {
        let (mut t, state) = fixture_with_deadlines(&[
            KeyDeadline {
                at_us: 100_000,
                code: 30,
                down: true,
            },
            KeyDeadline {
                at_us: 120_000,
                code: 30,
                down: false,
            },
            KeyDeadline {
                at_us: 130_000,
                code: 30,
                down: true,
            },
            KeyDeadline {
                at_us: 160_000,
                code: 30,
                down: false,
            },
        ]);
        t.start(0, true).unwrap();
        state.borrow_mut().now_ms = 100;
        t.tick(|| state.borrow().now_ms * 1_000_000).unwrap();
        {
            let mut mock = state.borrow_mut();
            mock.now_ms = 101;
            mock.release_delay_ms = 20;
        }
        t.pause(101_000_000, || state.borrow().now_ms).unwrap();
        assert_eq!(state.borrow().now_ms, 121);
        assert_eq!(state.borrow().edges.len(), 2);
        t.seek(121_000_000, 5733).unwrap();
        state.borrow_mut().now_ms = 122;
        t.resume(122_000_000).unwrap();
        t.tick(|| state.borrow().now_ms * 1_000_000).unwrap();
        assert_eq!(
            state.borrow().edges.len(),
            2,
            "one millisecond since actual Up must not satisfy the eight millisecond gap"
        );
        state.borrow_mut().now_ms = 129;
        t.tick(|| state.borrow().now_ms * 1_000_000).unwrap();
        assert_eq!(state.borrow().edges.len(), 3);
        assert_eq!(
            state.borrow().edges.last(),
            Some(&(PhysicalKey(30), Edge::Down))
        );
        assert!(!t.stats().deadline_failed);
    }

    #[test]
    fn explicit_stop_inside_clock_callback_is_cancellation_without_a_focus_fault() {
        use std::cell::Cell;
        let (mut transport, state) = fixture();
        transport.start_cancellable(0, true).unwrap();
        let calls = Cell::new(0);
        let result = transport.tick_cancellable(|| {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                state.borrow_mut().stopped = true;
            }
            100_000_000
        });
        assert_eq!(result, Err(OperationError::Cancelled));
        assert_eq!(transport.state(), State::Closed);
        assert!(transport.cleanup_confirmed());
        assert!(state.borrow().edges.is_empty());
        assert_eq!(transport.stats().delivered, 0);
    }

    #[test]
    fn acknowledged_down_then_stop_is_counted_once_and_still_released() {
        let (mut transport, state) = fixture();
        transport.start_cancellable(0, true).unwrap();
        state.borrow_mut().stop_after_edge = Some(Edge::Down);
        assert_eq!(
            transport.tick_cancellable(|| 100_000_000),
            Err(OperationError::Cancelled)
        );
        assert_eq!(transport.state(), State::Closed);
        assert!(transport.cleanup_confirmed());
        assert_eq!(transport.stats().delivered, 1);
        assert_eq!(transport.stats().restored, 0);
        assert_eq!(transport.stats().processed, 0);
        assert_eq!(transport.ledger.held_count(), 0);
        transport.stop_cancellable().unwrap();
        assert_eq!(transport.stats().delivered, 1);
        assert_eq!(
            state.borrow().edges,
            [(PhysicalKey(30), Edge::Down), (PhysicalKey(30), Edge::Up)]
        );
    }

    #[test]
    fn acknowledged_down_real_focus_fault_is_not_changed_by_concurrent_stop() {
        let (mut transport, state) = fixture();
        transport.start_cancellable(0, true).unwrap();
        state.borrow_mut().stop_after_edge = Some(Edge::Down);
        state.borrow_mut().lose_after_down = true;
        assert_eq!(
            transport.tick_cancellable(|| 100_000_000),
            Err(OperationError::Fault("focus fault".into()))
        );
        assert_eq!(transport.state(), State::Faulted);
        assert!(transport.cleanup_confirmed());
        assert_eq!(transport.stats().delivered, 1);
        transport.stop_cancellable().unwrap();
        assert_eq!(transport.stats().delivered, 1);
        assert_eq!(state.borrow().edges.len(), 2);
    }

    #[test]
    fn failed_read_or_missing_down_ack_is_not_counted_or_erased_by_stop() {
        for read_fault in [false, true] {
            let (mut transport, state) = fixture();
            transport.start_cancellable(0, true).unwrap();
            {
                let mut mock = state.borrow_mut();
                mock.read_fault = read_fault;
                mock.stop_after_read = read_fault;
                mock.fail_edge = (!read_fault).then_some(Edge::Down);
                mock.stop_after_edge = (!read_fault).then_some(Edge::Down);
            }
            let expected = if read_fault {
                "physical read fault"
            } else {
                "edge ACK fault"
            };
            assert_eq!(
                transport.tick_cancellable(|| 100_000_000),
                Err(OperationError::Fault(expected.into()))
            );
            assert_eq!(transport.state(), State::Faulted);
            assert_eq!(transport.stats().delivered, 0);
            assert_eq!(transport.stats().restored, 0);
            assert!(state.borrow().edges.is_empty());
        }
    }

    #[test]
    fn missing_release_ack_after_cancel_remains_a_fault_and_keeps_ownership() {
        let (mut transport, state) = fixture();
        transport.start_cancellable(0, true).unwrap();
        state.borrow_mut().stop_after_edge = Some(Edge::Down);
        state.borrow_mut().fail_edge = Some(Edge::Up);
        assert_eq!(
            transport.tick_cancellable(|| 100_000_000),
            Err(OperationError::Fault("edge ACK fault".into()))
        );
        assert_eq!(transport.state(), State::Faulted);
        assert!(!transport.cleanup_confirmed());
        assert_eq!(transport.ledger.held_count(), 1);
        assert_eq!(transport.stats().delivered, 1);
        state.borrow_mut().fail_edge = None;
        transport.stop_cancellable().unwrap();
        assert_eq!(transport.state(), State::Faulted);
        assert!(transport.cleanup_confirmed());
        assert_eq!(transport.ledger.held_count(), 0);
        assert_eq!(transport.stats().delivered, 1);
        assert_eq!(state.borrow().edges.len(), 2);
    }

    #[test]
    fn duplicate_owned_down_never_increments_terminal_ack_count() {
        let (mut transport, state) = fixture();
        transport.start_cancellable(0, true).unwrap();
        transport.tick_cancellable(|| 100_000_000).unwrap();
        let before = transport.stats();
        let result = Transport::<Backend>::scheduled_edge(
            &mut transport.ledger,
            1,
            PhysicalKey(30),
            Edge::Down,
            DeliveryKind::Planned,
            &mut transport.terminal_acks,
        );
        assert!(matches!(result, Err(OperationError::Fault(_))));
        assert_eq!(transport.stats(), before);
        assert_eq!(state.borrow().edges.len(), 1);
        transport.stop_cancellable().unwrap();
        assert_eq!(transport.stats(), before);
    }

    #[test]
    fn restored_down_ack_then_stop_stays_in_restore_counter_and_cleanup_is_not_delivery() {
        let (mut transport, state) = fixture();
        transport.start_cancellable(0, true).unwrap();
        transport.tick_cancellable(|| 100_000_000).unwrap();
        transport.pause_cancellable(110_000_000, || 110).unwrap();
        transport.seek_cancellable(200_000_000, 5292).unwrap();
        transport.resume_cancellable(600_000_000).unwrap();
        state.borrow_mut().stop_after_edge = Some(Edge::Down);
        assert_eq!(
            transport.tick_cancellable(|| 600_000_000),
            Err(OperationError::Cancelled)
        );
        assert_eq!(transport.state(), State::Closed);
        assert!(transport.cleanup_confirmed());
        assert_eq!(transport.stats().delivered, 1);
        assert_eq!(transport.stats().restored, 1);
        assert_eq!(state.borrow().edges.len(), 4);
        transport.stop_cancellable().unwrap();
        assert_eq!(transport.stats().delivered + transport.stats().restored, 2);
        assert_eq!(state.borrow().edges.len(), 4);
    }

    #[test]
    fn typed_stop_during_start_pause_seek_and_resume_is_clean_and_silent() {
        for operation in 0..4 {
            let (mut transport, state) = fixture();
            if operation > 0 {
                transport.start_cancellable(0, true).unwrap();
            }
            if operation > 1 {
                transport.pause_cancellable(1, || 0).unwrap();
            }
            state.borrow_mut().stopped = true;
            let result = match operation {
                0 => transport.start_cancellable(2, true),
                1 => transport.pause_cancellable(2, || 0),
                2 => transport.seek_cancellable(2, 0),
                _ => transport.resume_cancellable(2),
            };
            assert_eq!(
                result,
                Err(OperationError::Cancelled),
                "operation={operation}"
            );
            assert_eq!(transport.state(), State::Closed);
            assert!(transport.cleanup_confirmed());
            assert!(state.borrow().edges.is_empty());
        }
    }

    #[test]
    fn stop_after_pause_up_does_not_create_a_failed_or_resumable_transport() {
        let (mut transport, state) = fixture();
        transport.start_cancellable(0, true).unwrap();
        transport.tick_cancellable(|| 100_000_000).unwrap();
        state.borrow_mut().stop_after_edge = Some(Edge::Up);
        assert_eq!(
            transport.pause_cancellable(110_000_000, || 110),
            Err(OperationError::Cancelled)
        );
        assert_eq!(transport.state(), State::Closed);
        assert!(transport.cleanup_confirmed());
        assert_eq!(transport.stats().delivered, 1);
        assert_eq!(transport.stats().restored, 0);
        assert_eq!(transport.ledger.held_count(), 0);
        assert_eq!(state.borrow().edges.len(), 2);
        assert!(matches!(
            transport.resume_cancellable(120_000_000),
            Err(OperationError::Fault(_))
        ));
        assert_eq!(state.borrow().edges.len(), 2);
    }

    #[test]
    fn observed_clock_regression_remains_a_fault_with_a_concurrent_stop() {
        let (mut transport, state) = fixture();
        transport.start_cancellable(100, true).unwrap();
        state.borrow_mut().stopped = true;
        assert_eq!(
            transport.tick_cancellable(|| 99),
            Err(OperationError::Fault(
                "Обратное движение часов MIDI.".into()
            ))
        );
        assert_eq!(transport.state(), State::Faulted);
        assert!(transport.cleanup_confirmed());
        assert!(state.borrow().edges.is_empty());
    }
}
