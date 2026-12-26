//! Explicit reviewed MIDI-only transport. No audio route, vocal reader or
//! automatic interaction. The caller owns the retained target/helper and
//! asks for Start only after the musician has seated manually.
mod bindings;
use super::{
    input::{Edge, InputBackend, Ledger},
    scheduler::{Driver, TimingStats},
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
        self.driver.stats()
    }
    /// Local ledger only; the supervising child must confirm independently.
    pub fn cleanup_confirmed(&self) -> bool {
        self.cleanup_confirmed
    }

    pub fn start(&mut self, now_ns: u64, explicit_ready: bool) -> Result<(), String> {
        if self.state != State::Armed || !explicit_ready {
            return Err("Подтвердите ручную посадку и запуск MIDI.".into());
        }
        if let Err(error) = self.ledger.enter_playing(self.ledger.session()) {
            return self.fail(error);
        }
        self.anchor_ns = now_ns;
        self.last_ns = now_ns;
        self.state = State::Playing;
        self.cleanup_confirmed = false;
        Ok(())
    }

    fn current(&mut self, now_ns: u64) -> Result<(), String> {
        if now_ns < self.last_ns || !self.ledger.target_current() {
            return self.fail("Игровое окно потеряло фокус или изменились часы.".into());
        }
        self.last_ns = now_ns;
        Ok(())
    }

    pub fn tick(&mut self, now_ns: impl Fn() -> u64) -> Result<(), String> {
        if !matches!(self.state, State::Playing | State::Paused) {
            return Ok(());
        }
        self.current(now_ns())?;
        if self.state == State::Paused {
            return Ok(());
        }
        let anchor = (self.anchor_ns, self.anchor_frame, self.anchor_fraction);
        let duration = self.duration();
        let session = self.ledger.session();
        let ledger = &mut self.ledger;
        let last_ns = &mut self.last_ns;
        let frame = &mut self.frame;
        if let Err(error) = self.driver.advance_clocked(
            || {
                let now = now_ns();
                if now < *last_ns {
                    return Err("Обратное движение часов MIDI.".into());
                }
                *last_ns = now;
                *frame = Self::position_from(anchor, duration, now).0;
                Ok(*frame)
            },
            || now_ns() / 1_000_000,
            |key, edge| match edge {
                Edge::Down => ledger.music_down(session, key),
                Edge::Up => ledger.music_up(session, key),
            },
        ) {
            return self.fail(error);
        }
        if self.frame == self.duration() && self.driver.finished() {
            self.stop()?;
        }
        Ok(())
    }

    fn position_at(&self, now_ns: u64) -> (u64, u32) {
        Self::position_from(
            (self.anchor_ns, self.anchor_frame, self.anchor_fraction),
            self.duration(),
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
        if self.state != State::Playing {
            return Err("MIDI не воспроизводится.".into());
        }
        self.current(now_ns)?;
        let (frame, fraction) = self.position_at(now_ns);
        if let Err(error) = self.ledger.pause(self.ledger.session()) {
            return self.fail(error);
        }
        self.driver.pause(acknowledged_ms());
        self.frame = frame;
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
        if self.state != State::Paused || frame > self.duration() {
            return Err("Перемотка MIDI доступна только на паузе.".into());
        }
        self.current(now_ns)?;
        self.driver.seek(frame).map_err(str::to_owned)?;
        self.frame = frame;
        self.anchor_frame = frame;
        self.anchor_fraction = 0;
        self.anchor_ns = now_ns;
        Ok(())
    }

    pub fn resume(&mut self, now_ns: u64) -> Result<(), String> {
        if self.state != State::Paused {
            return Err("MIDI не на паузе.".into());
        }
        self.current(now_ns)?;
        if let Err(error) = self.ledger.resume(self.ledger.session()) {
            return self.fail(error);
        }
        self.anchor_frame = self.frame;
        self.anchor_ns = now_ns;
        self.driver.resume();
        self.state = State::Playing;
        Ok(())
    }

    pub fn stop(&mut self) -> Result<(), String> {
        let result = self.ledger.stop(self.ledger.session());
        self.cleanup_confirmed = result.is_ok();
        if result.is_err() {
            self.state = State::Faulted;
        } else if self.state != State::Faulted {
            self.state = State::Closed;
        }
        result
    }

    fn fail<T>(&mut self, error: String) -> Result<T, String> {
        self.state = State::Faulted;
        let _ = self.stop();
        Err(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::{audio::Timeline, scheduler::KeyPlan, voice_key::PhysicalKey};
    use pianino_assist::majestic::{Key, KeyDeadline, Layout, Timing};
    use std::{cell::RefCell, rc::Rc};

    #[derive(Default)]
    struct Mock {
        focus: bool,
        edges: Vec<(PhysicalKey, Edge)>,
        now_ms: u64,
        release_delay_ms: u64,
        attack_delay_ms: u64,
    }
    #[derive(Clone)]
    struct Backend(Rc<RefCell<Mock>>);
    impl InputBackend for Backend {
        fn target_current(&self) -> bool {
            self.0.borrow().focus
        }
        fn already_down(&self, _: PhysicalKey) -> Result<bool, String> {
            Ok(false)
        }
        fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
            let mut state = self.0.borrow_mut();
            state.edges.push((key, edge));
            if edge == Edge::Up {
                state.now_ms += state.release_delay_ms;
            } else {
                state.now_ms += state.attack_delay_ms;
            }
            Ok(())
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
}
