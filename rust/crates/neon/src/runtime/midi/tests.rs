use super::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

fn song(events: &[u8]) -> pianino_midi::Song {
    let mut source = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
    source.extend_from_slice(&((events.len() + 4) as u32).to_be_bytes());
    source.extend_from_slice(events);
    source.extend_from_slice(&[0, 0xff, 0x2f, 0]);
    pianino_midi::parse(&source).unwrap()
}

fn plan(events: &[u8]) -> Plan {
    Plan::prepare(&song(events), 0, Channels::new(1).unwrap(), 100).unwrap()
}

#[derive(Default)]
struct Record {
    messages: Vec<[u8; 3]>,
    healthy: bool,
    closed: bool,
    phase_at_close: Option<Phase>,
}
fn record() -> Rc<RefCell<Record>> {
    Rc::new(RefCell::new(Record {
        healthy: true,
        ..Record::default()
    }))
}

struct Endpoint<'a> {
    record: Rc<RefCell<Record>>,
    run: &'a Run,
    on_send: Box<dyn FnMut([u8; 3]) -> Result<(), String> + 'a>,
}
impl Sink for Endpoint<'_> {
    fn short(&mut self, message: Message) -> Result<(), String> {
        self.record.borrow_mut().messages.push(message.bytes());
        (self.on_send)(message.bytes())
    }
    fn healthy(&self) -> bool {
        self.record.borrow().healthy
    }
}
impl Drop for Endpoint<'_> {
    fn drop(&mut self) {
        let mut log = self.record.borrow_mut();
        log.closed = true;
        log.phase_at_close = Some(self.run.read().0);
    }
}

struct Step<F> {
    now: u64,
    waits: usize,
    action: F,
}
impl<F: FnMut(u64, bool)> Clock for Step<F> {
    fn now(&self) -> u64 {
        self.now
    }
    fn wait(&mut self, micros: u64, paused: bool) {
        self.waits += 1;
        assert!(
            self.waits < 10_000,
            "MIDI driver did not reach a bounded outcome"
        );
        self.now += micros.max(1);
        (self.action)(self.now, paused);
    }
}
fn clock(action: impl FnMut(u64, bool)) -> impl Clock {
    Step {
        now: 0,
        waits: 0,
        action,
    }
}

struct Fixture {
    gate: StartGate,
    run: Run,
    volume: AtomicU8,
}
impl Fixture {
    fn new() -> Self {
        let gate = StartGate::new();
        let run = Run::new(gate.request(), 0);
        Self {
            gate,
            run,
            volume: AtomicU8::new(65),
        }
    }
    fn endpoint<'a>(
        &'a self,
        record: &Rc<RefCell<Record>>,
        on_send: impl FnMut([u8; 3]) -> Result<(), String> + 'a,
    ) -> Endpoint<'a> {
        Endpoint {
            record: record.clone(),
            run: &self.run,
            on_send: Box::new(on_send),
        }
    }
    fn play(
        &self,
        plan: &Plan,
        anchor: u64,
        record: &Rc<RefCell<Record>>,
        on_send: impl FnMut([u8; 3]) -> Result<(), String>,
        wait: impl FnMut(u64, bool),
    ) -> Result<(), String> {
        drive(
            plan,
            anchor,
            &self.run,
            &self.gate,
            &self.volume,
            || {
                Ok(Session::new(
                    self.endpoint(record, on_send),
                    plan.channels(),
                ))
            },
            clock(wait),
            None,
        )
    }
}

fn notes(record: &Rc<RefCell<Record>>, pitch: u8) -> Vec<[u8; 3]> {
    record
        .borrow()
        .messages
        .iter()
        .copied()
        .filter(|m| matches!(m[0] & 0xf0, 0x80 | 0x90) && m[1] == pitch)
        .collect()
}

#[test]
fn cancellation_before_and_during_open_never_sends_a_late_message() {
    let plan = plan(&[0, 0x90, 60, 90, 40, 0x80, 60, 0]);
    let f = Fixture::new();
    let log = record();
    let opened = Cell::new(false);
    f.gate.cancel();
    drive(
        &plan,
        0,
        &f.run,
        &f.gate,
        &f.volume,
        || {
            opened.set(true);
            Ok(Session::new(f.endpoint(&log, |_| Ok(())), plan.channels()))
        },
        clock(|_, _| {}),
        None,
    )
    .unwrap();
    assert!(!opened.get() && log.borrow().messages.is_empty());
    assert_eq!(f.run.read(), (Phase::Stopped, 0));

    let f = Fixture::new();
    let log = record();
    drive(
        &plan,
        0,
        &f.run,
        &f.gate,
        &f.volume,
        || {
            let session = Session::new(f.endpoint(&log, |_| Ok(())), plan.channels());
            f.gate.cancel();
            Ok(session)
        },
        clock(|_, _| {}),
        None,
    )
    .unwrap();
    assert!(log.borrow().closed && log.borrow().messages.is_empty());
    assert_eq!(log.borrow().phase_at_close, Some(Phase::Opening));
    assert_eq!(f.run.read(), (Phase::Stopped, 0));
}

#[test]
fn pause_during_open_waits_without_initializing_and_stop_during_seed_prevents_note_on() {
    let plan = plan(&[0, 0xb0, 0, 2, 0, 0x90, 60, 90, 40, 0x80, 60, 0]);
    let f = Fixture::new();
    let log = record();
    let pauses = Cell::new(0);
    drive(
        &plan,
        0,
        &f.run,
        &f.gate,
        &f.volume,
        || {
            f.run.toggles.store(1, Release);
            Ok(Session::new(f.endpoint(&log, |_| Ok(())), plan.channels()))
        },
        clock(|_, paused| {
            if paused {
                assert!(log.borrow().messages.is_empty());
                assert_eq!(f.run.applied.load(Acquire), 1);
                pauses.set(pauses.get() + 1);
                f.run.toggles.store(2, Release);
            }
        }),
        None,
    )
    .unwrap();
    assert_eq!(pauses.get(), 1);
    assert_eq!(notes(&log, 60), vec![[0x90, 60, 90], [0x80, 60, 0]]);

    let f = Fixture::new();
    let log = record();
    f.play(
        &plan,
        441,
        &log,
        |message| {
            if message == [0xb0, 0, 2] {
                f.gate.cancel();
            }
            Ok(())
        },
        |_, _| {},
    )
    .unwrap();
    assert!(notes(&log, 60).is_empty());
    assert!(log.borrow().closed);
    assert_eq!(f.run.read(), (Phase::Stopped, 0));
}

#[test]
fn partial_same_tick_pause_does_not_repeat_a_finished_zero_note() {
    let plan = plan(&[
        0, 0x90, 60, 80, 0, 0x80, 60, 20, 0, 0x90, 64, 90, 50, 0x80, 64, 9,
    ]);
    let f = Fixture::new();
    let log = record();
    let on64 = Cell::new(0);
    let pauses = Cell::new(0);
    f.play(
        &plan,
        0,
        &log,
        |message| {
            if message == [0x90, 64, 90] {
                on64.set(on64.get() + 1);
                if on64.get() == 1 {
                    f.run.toggles.store(1, Release);
                }
            }
            Ok(())
        },
        |_, paused| {
            if paused {
                pauses.set(pauses.get() + 1);
                assert_eq!(f.run.read(), (Phase::Paused, 0));
                assert_eq!(f.run.applied.load(Acquire), 1);
                f.run.toggles.store(2, Release);
            }
        },
    )
    .unwrap();
    assert_eq!(pauses.get(), 1);
    assert_eq!(notes(&log, 60), vec![[0x90, 60, 80], [0x80, 60, 20]]);
    assert_eq!(
        notes(&log, 64),
        vec![[0x90, 64, 90], [0x80, 64, 0], [0x90, 64, 90], [0x80, 64, 9],]
    );
    assert!(log.borrow().closed);
    assert_eq!(f.run.progress.load(Acquire) >> 1, 1);
}

#[test]
fn finite_eof_closes_before_terminal_and_zero_time_repeat_refuses_before_open() {
    for (events, anchor) in [
        (&[0, 0x90, 60, 90, 0, 0x80, 60, 0][..], 0),
        (&[0, 0x90, 60, 90, 50, 0x80, 60, 0][..], 441),
    ] {
        let plan = plan(events);
        let mut f = Fixture::new();
        f.run.studio_origin = anchor;
        let log = record();
        f.play(&plan, anchor, &log, |_| Ok(()), |_, _| {}).unwrap();
        assert!(log.borrow().closed);
        assert!(log.borrow().phase_at_close.unwrap().busy());
        assert_eq!(
            f.run.read(),
            (Phase::Finished, frames(plan.duration_us()).unwrap().max(1))
        );
        assert_eq!(f.run.progress.load(Acquire) >> 1, 1);
        assert_eq!(notes(&log, 60), vec![[0x90, 60, 90], [0x80, 60, 0]]);
    }
    let plan = plan(&[0, 0x90, 60, 90, 0, 0x80, 60, 0]);
    let mut f = Fixture::new();
    f.run.repeat = true;
    let log = record();
    let opened = Cell::new(false);
    assert!(
        drive(
            &plan,
            0,
            &f.run,
            &f.gate,
            &f.volume,
            || {
                opened.set(true);
                Ok(Session::new(f.endpoint(&log, |_| Ok(())), plan.channels()))
            },
            clock(|_, _| {}),
            None
        )
        .is_err()
    );
    assert!(!opened.get() && log.borrow().messages.is_empty());
}

#[test]
fn repeated_passes_reconstruct_in_place_and_cancellation_blocks_a_third_attack() {
    let plan = plan(&[0, 0x90, 60, 90, 12, 0x80, 60, 0]);
    let mut f = Fixture::new();
    f.run.repeat = true;
    let log = record();
    f.play(
        &plan,
        0,
        &log,
        |_| {
            if f.run.progress.load(Acquire) >> 1 == 2 {
                f.gate.cancel();
                f.run.disarm();
            }
            Ok(())
        },
        |_, _| {},
    )
    .unwrap();
    assert_eq!(
        notes(&log, 60),
        vec![[0x90, 60, 90], [0x80, 60, 0], [0x90, 60, 90], [0x80, 60, 0],]
    );
    assert_eq!(f.run.progress.load(Acquire) >> 1, 2);
    assert!(log.borrow().closed);
    assert_eq!(f.run.read(), (Phase::Stopped, 0));
}

mod state;
