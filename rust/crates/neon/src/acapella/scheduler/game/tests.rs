use super::*;
use crate::acapella::input::{InputBackend, Ledger};
use pianino_assist::{
    Fingering, LocalPlan, PartNote, PartProfile,
    game::{PianoKey, Projection},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

fn prepared() -> Prepared {
    let notes = [
        PartNote {
            id: 0,
            pitch: 37,
            start_us: 0,
            end_us: 15_000,
            input: Some(Fingering {
                key: 0,
                shift: true,
            }),
            melody: false,
            piano_supported: true,
        },
        PartNote {
            id: 1,
            pitch: 60,
            start_us: 2_000_000,
            end_us: 2_100_000,
            input: Some(Fingering {
                key: 1,
                shift: false,
            }),
            melody: true,
            piano_supported: true,
        },
    ];
    let profile = PartProfile {
        notes_per_second: 3.0,
        held_keys: 1,
        repeat_ms: 200.0,
        lowest: 60,
        highest: 72,
        travel_us: 0,
        shift_us: 0,
        chords: Vec::new(),
    };
    let local = LocalPlan::prepare(&notes, &profile, 100, Some(Level::Expert)).unwrap();
    let mut keys = [None; 128];
    keys[0] = PianoKey::from_legacy_vk(b'1');
    keys[1] = PianoKey::from_legacy_vk(b'T');
    Prepared::prepare(&local, &Projection::new(keys).unwrap(), 0.0, 0).unwrap()
}

#[derive(Clone, Default)]
struct Backend(Rc<RefCell<Vec<(PhysicalKey, Edge)>>>);
impl InputBackend for Backend {
    fn target_current(&self) -> bool {
        true
    }
    fn already_down(&self, _: PhysicalKey) -> Result<bool, String> {
        Ok(false)
    }
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
        self.0.borrow_mut().push((key, edge));
        Ok(())
    }
}

fn at(ms: u64) -> u64 {
    ms * u64::from(RATE) / 1000
}

#[test]
fn admitted_negative_shift_reaches_the_real_ledger_before_source_zero() {
    let source = prepared();
    assert_eq!(
        source.variant(0, Level::Expert).unwrap().edges()[0].at_us(),
        -8000
    );
    let plan = KeyPlan::prepare_game_phrase(
        &source,
        0,
        Level::Expert,
        at(3000),
        at(5700),
        &AtomicBool::new(false),
    )
    .unwrap()
    .unwrap();
    assert_eq!(plan.events()[0].frame, at(3000) - 352);
    let mut driver = plan.driver(25).unwrap();
    let backend = Backend::default();
    let mut ledger = Ledger::new_music_only(
        backend.clone(),
        7,
        &crate::keys::Mapping::Virtual.preparation(),
        &[],
    )
    .unwrap();
    ledger.enter_playing(7).unwrap();
    for (frame, clock) in [
        (at(3000) - 352, 1000),
        (at(3000), 1008),
        (at(3000) + 662, 1023),
        (at(3000) + 1015, 1031),
    ] {
        driver
            .advance(
                frame,
                || clock,
                |key, edge| match edge {
                    Edge::Down => ledger.music_down(7, key),
                    Edge::Up => ledger.music_up(7, key),
                },
            )
            .unwrap();
    }
    assert!(driver.finished());
    assert_eq!(ledger.held_count(), 0);
    assert_eq!(
        *backend.0.borrow(),
        [
            (PhysicalKey(0x2a), Edge::Down),
            (PhysicalKey(2), Edge::Down),
            (PhysicalKey(2), Edge::Up),
            (PhysicalKey(0x2a), Edge::Up)
        ]
    );
    assert_eq!(source.notes()[0].start_us, 0);
    assert_eq!(source.notes()[0].end_us, 15_000);
}

#[test]
fn game_shift_hold_and_tail_wait_for_actual_ack_times() {
    let source = prepared();
    let mut driver = KeyPlan::prepare_game_phrase(
        &source,
        0,
        Level::Expert,
        at(3000),
        at(5700),
        &AtomicBool::new(false),
    )
    .unwrap()
    .unwrap()
    .driver(25)
    .unwrap();
    let clock = Cell::new(2992u64);
    let sent = RefCell::new(Vec::new());
    let send = |key, edge| {
        if key == PhysicalKey(0x2a) && edge == Edge::Down {
            clock.set(clock.get() + 20);
        }
        sent.borrow_mut().push((clock.get(), key, edge));
        Ok(())
    };
    driver
        .advance(at(3000) - 352, || clock.get(), &send)
        .unwrap();
    clock.set(3019);
    driver.advance(at(3019), || clock.get(), &send).unwrap();
    assert_eq!(sent.borrow().len(), 1);
    clock.set(3020);
    driver.advance(at(3020), || clock.get(), &send).unwrap();
    assert_eq!(sent.borrow().len(), 2);
    clock.set(3034);
    driver.advance(at(3034), || clock.get(), &send).unwrap();
    assert_eq!(sent.borrow().len(), 2);
    clock.set(3035);
    driver.advance(at(3035), || clock.get(), &send).unwrap();
    assert_eq!(sent.borrow().len(), 3);
    clock.set(3042);
    driver.advance(at(3042), || clock.get(), &send).unwrap();
    assert_eq!(sent.borrow().len(), 3);
    clock.set(3043);
    driver.advance(at(3043), || clock.get(), &send).unwrap();
    assert!(driver.finished());
    assert_eq!(
        sent.borrow()
            .iter()
            .map(|&(ms, _, _)| ms)
            .collect::<Vec<_>>(),
        [3012, 3020, 3035, 3043]
    );
}

#[test]
fn a_new_phrase_cannot_forget_a_delayed_previous_release_ack() {
    let timing = Timing {
        hold_ms: 15,
        key_gap_ms: 24,
        modifier_lead_ms: 8,
        ..Timing::default()
    };
    let plan = |start| {
        KeyPlan::from_deadlines_with_timeline(
            &[
                pianino_assist::majestic::KeyDeadline {
                    at_us: start,
                    code: 2,
                    down: true,
                },
                pianino_assist::majestic::KeyDeadline {
                    at_us: start + 15_000,
                    code: 2,
                    down: false,
                },
            ],
            at(5000),
            timing,
            Timeline::midi_only,
        )
        .unwrap()
    };
    let mut first = plan(0).driver(25).unwrap();
    let clock = Cell::new(0);
    first.advance(0, || clock.get(), |_, _| Ok(())).unwrap();
    clock.set(15);
    first
        .advance(
            at(15) + 1,
            || clock.get(),
            |_, _| {
                clock.set(1210);
                Ok(())
            },
        )
        .unwrap();
    assert!(first.finished());
    let mut next = plan(1_215_000).driver(25).unwrap();
    next.inherit_dispatch_history(first.dispatch_history().unwrap())
        .unwrap();
    let sent = Cell::new(0);
    clock.set(1233);
    next.advance(
        at(1233),
        || clock.get(),
        |_, _| {
            sent.set(sent.get() + 1);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(sent.get(), 0);
    clock.set(1234);
    next.advance(
        at(1234),
        || clock.get(),
        |_, _| {
            sent.set(sent.get() + 1);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(sent.get(), 1);
}
