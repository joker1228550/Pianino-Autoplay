//! Explicit reviewed MIDI-only transport. No audio route, vocal reader or
//! automatic interaction. The caller owns the retained target/helper and
//! asks for Start only after the musician has seated manually.
use super::launch::{TRANSPORT_CHOICES, TransportKeys};
use super::{
    input::{Edge, InputBackend, Ledger},
    scheduler::{Driver, TimingStats},
};
use pianino_assist::majestic::Layout;
use pianino_preview::RATE;

/// Music-only shortcuts must not become notes or other system actions.
/// A fresh Start and an independent Stop are mandatory; Pause is optional.
pub fn validate_commands(keys: TransportKeys, layout: &Layout) -> Result<(), &'static str> {
    let commands = keys.keys();
    if keys.start.is_none() || keys.stop.is_none() {
        return Err("Назначьте отдельные клавиши запуска и остановки MIDI.");
    }
    for (index, key) in commands.into_iter().enumerate() {
        let Some(key) = key else { continue };
        if !TRANSPORT_CHOICES.contains(&key.0)
            || commands[..index].contains(&Some(key))
            || layout
                .iter()
                .flatten()
                .any(|note| u16::from(note.code) == key.0)
        {
            return Err("Команда MIDI конфликтует с нотой или другой клавишей.");
        }
    }
    Ok(())
}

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

    pub fn tick(&mut self, now_ns: u64, acknowledged_ms: impl Fn() -> u64) -> Result<(), String> {
        if !matches!(self.state, State::Playing | State::Paused) {
            return Ok(());
        }
        self.current(now_ns)?;
        if self.state == State::Paused {
            return Ok(());
        }
        let elapsed = u128::from(now_ns - self.anchor_ns) * u128::from(RATE) / 1_000_000_000;
        self.frame =
            (u128::from(self.anchor_frame) + elapsed).min(u128::from(self.duration())) as u64;
        let session = self.ledger.session();
        let ledger = &mut self.ledger;
        if let Err(error) = self
            .driver
            .advance(self.frame, acknowledged_ms, |key, edge| match edge {
                Edge::Down => ledger.music_down(session, key),
                Edge::Up => ledger.music_up(session, key),
            })
        {
            return self.fail(error);
        }
        if self.frame == self.duration() && self.driver.finished() {
            self.stop()?;
        }
        Ok(())
    }

    pub fn pause(&mut self, now_ns: u64, acknowledged_ms: u64) -> Result<(), String> {
        if self.state != State::Playing {
            return Err("MIDI не воспроизводится.".into());
        }
        self.current(now_ns)?;
        if let Err(error) = self.ledger.pause(self.ledger.session()) {
            return self.fail(error);
        }
        self.driver.pause(acknowledged_ms);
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
            self.0.borrow_mut().edges.push((key, edge));
            Ok(())
        }
    }

    fn fixture() -> (Transport<Backend>, Rc<RefCell<Mock>>) {
        let state = Rc::new(RefCell::new(Mock {
            focus: true,
            ..Mock::default()
        }));
        let mut layout: Layout = [None; 128];
        layout[60] = Some(Key {
            code: 30,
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
        let deadlines = [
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
        ];
        let plan =
            KeyPlan::from_deadlines_with_timeline(&deadlines, 44100, timing, Timeline::midi_only)
                .unwrap();
        let ledger = Ledger::new_music_only(Backend(Rc::clone(&state)), 1, &layout, &[]).unwrap();
        (
            Transport::new(ledger, plan.driver(50).unwrap()).unwrap(),
            state,
        )
    }

    #[test]
    fn command_policy_requires_start_stop_and_disjoint_safe_shortcuts() {
        let mut layout: Layout = [None; 128];
        let start = Some(PhysicalKey(0x3c));
        let stop = Some(PhysicalKey(0x3e));
        let valid = TransportKeys {
            start,
            pause: None,
            stop,
        };
        assert!(validate_commands(valid, &layout).is_ok());
        for bad in [
            TransportKeys {
                start: None,
                ..valid
            },
            TransportKeys {
                stop: None,
                ..valid
            },
            TransportKeys {
                pause: start,
                ..valid
            },
            TransportKeys {
                stop: Some(PhysicalKey(0x1e)),
                ..valid
            },
        ] {
            assert!(validate_commands(bad, &layout).is_err());
        }
        layout[60] = Some(Key {
            code: 0x3c,
            shift: false,
        });
        assert!(validate_commands(valid, &layout).is_err());
    }

    #[test]
    fn paused_seek_is_silent_and_restores_only_a_sustain_on_explicit_resume() {
        let (mut t, state) = fixture();
        t.start(0, true).unwrap();
        assert!(t.seek(1, 4410).is_err());
        t.tick(100_000_000, || 100).unwrap();
        t.pause(110_000_000, 110).unwrap();
        let released = state.borrow().edges.clone();
        assert_eq!(
            released,
            vec![(PhysicalKey(30), Edge::Down), (PhysicalKey(30), Edge::Up)]
        );
        let sustain = 5292;
        t.seek(200_000_000, sustain).unwrap();
        t.tick(500_000_000, || 500).unwrap();
        assert_eq!(t.frame(), sustain);
        assert_eq!(state.borrow().edges, released);
        assert!(t.seek(500_000_001, t.duration() + 1).is_err());
        t.resume(600_000_000).unwrap();
        t.tick(600_000_000, || 600).unwrap();
        assert_eq!(
            state.borrow().edges.last(),
            Some(&(PhysicalKey(30), Edge::Down))
        );
        t.tick(630_000_000, || 630).unwrap();
        assert_eq!(
            state.borrow().edges.last(),
            Some(&(PhysicalKey(30), Edge::Up))
        );
        assert_eq!(state.borrow().edges.len(), 4);
        t.stop().unwrap();
    }

    #[test]
    fn paused_seek_never_reopens_a_lost_target_or_a_closed_session() {
        let (mut t, state) = fixture();
        t.start(0, true).unwrap();
        t.pause(10_000_000, 10).unwrap();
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
        t.tick(100_000_000, || 100).unwrap();
        assert_eq!(state.borrow().edges, vec![(PhysicalKey(30), Edge::Down)]);
        t.pause(110_000_000, 110).unwrap();
        assert_eq!(t.frame(), 4410);
        t.tick(500_000_000, || 500).unwrap();
        assert_eq!(t.frame(), 4410);
        t.resume(510_000_000).unwrap();
        t.tick(560_000_000, || 560).unwrap();
        assert_eq!(
            state.borrow().edges,
            vec![(PhysicalKey(30), Edge::Down), (PhysicalKey(30), Edge::Up)]
        );
        state.borrow_mut().focus = false;
        assert!(t.tick(570_000_000, || 570).is_err());
        assert!(t.cleanup_confirmed());
        assert_eq!(t.state(), State::Faulted);
    }
}
