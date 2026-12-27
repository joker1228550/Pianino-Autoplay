use super::{capture::*, *};
use pianino_assist::{
    Attack, Rhythm,
    majestic::{Key, Layout},
};

fn layout() -> Layout {
    let mut layout = [None; 128];
    for (pitch, code, shift) in [
        (60, 30, false),
        (61, 30, true),
        (62, 48, false),
        (63, 48, true),
    ] {
        layout[pitch] = Some(Key { code, shift });
    }
    layout
}

fn source(initial: u64) -> (Producer, Inbox) {
    let (mut producer, inbox) = open(&layout(), 27).unwrap();
    producer.seed(initial, false, 0).unwrap();
    (producer, inbox)
}

fn event(code: u32, down: bool, at_ns: u64, flags: u32) -> RawEdge {
    RawEdge {
        code,
        down,
        at_ns,
        flags: flags | if down { 0 } else { 0x80 },
        command_modifier: matches!(code, 0x1d | 0x5b | 0x5c),
    }
}

fn drain(inbox: &mut Inbox) -> (Vec<CapturedEdge>, Watermark) {
    let mut edges = Vec::new();
    let fence = inbox
        .drain_into(inbox.token(), || true, &mut edges)
        .unwrap();
    (edges, fence)
}

#[test]
fn logical_chords_polling_is_not_used_as_non_injected_provenance() {
    let mapping = crate::keys::Mapping::Virtual;
    let mut polling = crate::acapella::live_input::Notes::new(mapping);
    assert!(polling.observe([false; 54], false).is_empty());
    let mut logical = [false; 54];
    logical[2] = true;
    assert_eq!(polling.observe(logical, false), [(36, true)]);

    // The same logical Program Down must never be promoted into a scorer
    // input just because GetAsyncKeyState would now report the key down.
    let (mut producer, mut inbox) = open(&mapping.preparation(), 1).unwrap();
    producer.seed(0, false, 0).unwrap();
    producer.observe(event(2, true, 100, 0x10), true);
    producer.fence(200).unwrap();
    let (edges, fence) = drain(&mut inbox);
    assert!(edges.is_empty());
    assert_eq!(fence.through_ns(), 200);
    assert_eq!(inbox.held_mask(inbox.token(), true).unwrap(), 0);
}

#[test]
fn all_injected_flags_leave_score_modifiers_repeat_state_and_highlight_unchanged() {
    let (mut producer, mut inbox) = source(0);
    let mut rhythm = Rhythm::new(
        vec![Attack {
            id: 1,
            pitch: 60,
            time_ms: 100.,
        }],
        0.,
    )
    .unwrap();
    let before = rhythm.snapshot();
    for flags in [0x10, 0x02, 0x12] {
        producer.observe(event(0x2a, true, 90_000_000, flags), true);
        producer.observe(event(30, true, 100_000_000, flags), true);
        producer.observe(event(30, false, 110_000_000, flags), true);
    }
    producer.fence(100_000_000).unwrap();
    let (edges, fence) = drain(&mut inbox);
    for edge in edges {
        if let Some(pitch) = edge.note_attack() {
            rhythm
                .observe(
                    edge.sequence(),
                    pitch,
                    edge.at_ns() as f64 / 1_000_000.,
                    true,
                )
                .unwrap();
        }
    }
    rhythm
        .advance(fence.through_ns() as f64 / 1_000_000.)
        .unwrap();
    assert_eq!(rhythm.snapshot(), before);
    assert_eq!(inbox.held_mask(inbox.token(), true).unwrap(), 0);

    producer.observe(event(30, true, 100_000_000, 0), true);
    producer.observe(event(30, false, 100_000_001, 0x10), true);
    producer.observe(event(30, true, 100_000_002, 0), true); // OS repeat is not fresh.
    let (edges, _) = drain(&mut inbox);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].pitch(), Some(60)); // Program Shift did not change it.
    rhythm.observe(edges[0].sequence(), 60, 100., true).unwrap();
    assert_eq!(
        (rhythm.snapshot().points, rhythm.snapshot().combo),
        (100, 1)
    );
    assert_eq!(inbox.held_mask(inbox.token(), true).unwrap(), 1 << 30);
}

#[test]
fn initial_note_and_shift_holds_need_release_before_any_new_attack() {
    let (mut producer, mut inbox) = source((1 << 30) | (1 << 0x2a));
    assert!(producer.scope().mask & (1 << 0x36) != 0);
    producer.observe(event(30, true, 1, 0), true);
    producer.observe(event(30, false, 2, 0), true);
    producer.observe(event(30, true, 3, 0), true); // Still under initial Shift.
    producer.observe(event(0x2a, false, 4, 0), true);
    producer.observe(event(30, true, 5, 0), true); // Still the quarantined hold.
    producer.observe(event(30, false, 6, 0), true);
    producer.fence(6).unwrap();
    assert!(drain(&mut inbox).0.is_empty());
    assert_eq!(inbox.held_mask(inbox.token(), true).unwrap(), 0);
    producer.observe(event(30, true, 7, 0), true);
    let (edges, _) = drain(&mut inbox);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].note_attack(), Some(60));
}

#[test]
fn both_physical_shifts_and_release_pitch_are_independent_of_program_shift() {
    let (mut producer, mut inbox) = source(0);
    for (at, code, down) in [
        (1, 0x2a, true),
        (2, 30, true),
        (3, 0x36, true),
        (4, 0x2a, false),
        (5, 0x36, false),
        (6, 30, false),
    ] {
        producer.observe(event(code, down, at, 0), true);
    }
    let (edges, _) = drain(&mut inbox);
    assert_eq!(
        edges
            .iter()
            .filter_map(|e| e.pitch().map(|p| (p, e.down())))
            .collect::<Vec<_>>(),
        [(61, true), (61, false)]
    );
    assert_eq!(edges.iter().filter(|e| e.pitch().is_none()).count(), 4);
    assert_eq!(inbox.held_mask(inbox.token(), true).unwrap(), 0);
    producer.observe(event(48, true, 7, 0x20), true);
    let alt = drain(&mut inbox).0[0];
    assert!(alt.alt_context());
    assert_eq!(alt.pitch(), Some(62));
    assert_eq!(alt.note_attack(), None);
}

#[test]
fn only_mapped_piano_positions_and_shift_enter_the_bounded_source() {
    let (mut producer, mut inbox) = source(0);
    let snapshot = layout();
    for code in [0, 1, 16, 56, 64, 255, u32::MAX] {
        producer.observe(event(code, true, 10, 0), true);
    }
    producer.observe(event(30, true, 10, 0x01), true); // Extended is a different key.
    producer.fence(20).unwrap();
    assert!(drain(&mut inbox).0.is_empty());
    assert_eq!(layout(), snapshot);
    assert!(matches!(
        open(&[None; 128], 1),
        Err(InputError::InvalidMapping)
    ));
    assert!(matches!(
        open(&snapshot, 0),
        Err(InputError::InvalidSession)
    ));
    let mut alias = snapshot;
    alias[65] = alias[60];
    assert!(matches!(open(&alias, 1), Err(InputError::InvalidMapping)));
    let mut reserved = snapshot;
    reserved[65] = Some(Key {
        code: 0x2a,
        shift: false,
    });
    assert!(matches!(
        open(&reserved, 1),
        Err(InputError::InvalidMapping)
    ));
}

#[test]
fn command_modifier_bursts_and_initial_holds_never_become_music_after_drain() {
    for (code, extended) in [(0x1d, 0), (0x1d, 1), (0x5b, 1), (0x5c, 1)] {
        let (mut producer, mut inbox) = source(0);
        // Program command events cannot modify or cancel the human source.
        for injected in [0x10, 0x02, 0x12] {
            producer.observe(event(code, true, 1, extended | injected), true);
            producer.observe(event(code, false, 2, extended | injected), true);
        }
        producer.observe(event(30, true, 3, 0), true);
        producer.observe(event(30, false, 4, 0), true);
        assert_eq!(drain(&mut inbox).0.len(), 2);

        // Even an earlier unconsumed piano edge is discarded together with
        // the Ctrl/Win shortcut. A late logical poll would see no modifier.
        producer.observe(event(30, true, 5, 0), true);
        producer.observe(event(code, true, 6, extended), true);
        producer.observe(event(48, true, 7, 0), true);
        producer.observe(event(code, false, 8, extended), true);
        let mut edges = Vec::new();
        assert_eq!(
            inbox.drain_into(inbox.token(), || true, &mut edges),
            Err(InputError::CommandModifier)
        );
        assert!(edges.is_empty());
        assert_eq!(producer.fence(9), Err(InputError::CommandModifier));
        assert_eq!(
            inbox.held_mask(inbox.token(), true),
            Err(InputError::CommandModifier)
        );
    }

    let (mut producer, mut inbox) = open(&layout(), 27).unwrap();
    assert_eq!(producer.seed(0, true, 0), Err(InputError::CommandModifier));
    assert_eq!(producer.seed(0, false, 1), Err(InputError::CommandModifier));
    let mut edges = Vec::new();
    assert_eq!(
        inbox.drain_into(inbox.token(), || true, &mut edges),
        Err(InputError::CommandModifier)
    );
    assert!(edges.is_empty());
}

#[test]
fn focus_loss_at_capture_or_before_batch_publication_is_terminal() {
    for lose_during_read in [false, true] {
        let (mut producer, mut inbox) = source(0);
        producer.observe(event(30, true, 1, 0), true);
        if !lose_during_read {
            producer.observe(event(48, true, 2, 0), false);
        }
        let mut edges = Vec::new();
        let mut checks = 0;
        assert_eq!(
            inbox.drain_into(
                inbox.token(),
                || {
                    checks += 1;
                    checks == 1
                },
                &mut edges
            ),
            Err(InputError::FocusLost)
        );
        assert!(edges.is_empty());
        assert_eq!(
            inbox.drain_into(inbox.token(), || true, &mut edges),
            Err(InputError::FocusLost)
        );
        producer.observe(event(48, true, 3, 0), true);
        assert!(edges.is_empty());
    }
}

#[test]
fn stop_and_old_epoch_cannot_score_or_operate_the_next_observer() {
    let (mut old_producer, mut old_inbox) = source(0);
    let old = old_inbox.stop_handle();
    assert_eq!(old.token(), old_inbox.token());
    old_producer.observe(event(30, true, 1, 0), true);
    old.stop(old.token()).unwrap();
    let mut edges = Vec::new();
    assert_eq!(
        old_inbox.drain_into(old.token(), || true, &mut edges),
        Err(InputError::Stopped)
    );
    assert!(edges.is_empty());

    // Resume/seek opens a new epoch with a new baseline even in one session.
    let (mut producer, mut inbox) = source(1 << 30);
    assert_eq!(inbox.token().session(), old.token().session());
    assert_ne!(inbox.token().epoch(), old.token().epoch());
    assert_eq!(old.stop(inbox.token()), Err(InputError::StaleToken));
    assert_eq!(
        inbox.drain_into(old.token(), || true, &mut edges),
        Err(InputError::StaleToken)
    );
    producer.observe(event(30, true, 2, 0), true);
    producer.observe(event(30, false, 3, 0), true);
    producer.observe(event(30, true, 4, 0), true);
    let (edges, fence) = drain(&mut inbox);
    assert_eq!(fence.token(), inbox.token());
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].token(), inbox.token());
    assert_eq!(edges[0].note_attack(), Some(60));
}

#[test]
fn watermark_prevents_a_delayed_callback_from_following_advance_now() {
    let (mut producer, mut inbox) = source(0);
    producer.fence(80_000_000).unwrap();
    let captured_but_not_published = event(30, true, 100_000_000, 0);
    let (edges, fence) = drain(&mut inbox);
    assert!(edges.is_empty());
    assert_eq!(fence.through_ns(), 80_000_000);
    let mut rhythm = Rhythm::new(
        vec![Attack {
            id: 1,
            pitch: 60,
            time_ms: 100.,
        }],
        0.,
    )
    .unwrap();
    rhythm
        .advance(fence.through_ns() as f64 / 1_000_000.)
        .unwrap();

    publish_without_fence(&mut producer, captured_but_not_published);
    let (edges, fence) = drain(&mut inbox);
    assert!(edges.is_empty()); // The future record waits inside Inbox.
    assert_eq!(fence.through_ns(), 80_000_000);
    producer.fence(120_000_000).unwrap();
    let (edges, fence) = drain(&mut inbox);
    assert_eq!(edges.len(), 1);
    rhythm
        .observe(
            edges[0].sequence(),
            60,
            edges[0].at_ns() as f64 / 1_000_000.,
            true,
        )
        .unwrap();
    rhythm
        .advance(fence.through_ns() as f64 / 1_000_000.)
        .unwrap();
    assert_eq!(rhythm.snapshot().points, 100);
    assert!(drain(&mut inbox).0.is_empty());
}

#[test]
fn overflow_reversed_time_and_invalid_metadata_never_publish_partial_batches() {
    let (mut producer, mut inbox) = source(0);
    for i in 0..=QUEUE_CAPACITY {
        producer.observe(event(30, i % 2 == 0, i as u64, 0), true);
    }
    let mut edges = Vec::new();
    assert_eq!(
        inbox.drain_into(inbox.token(), || true, &mut edges),
        Err(InputError::Overflow)
    );
    assert!(edges.is_empty());
    assert_eq!(producer.fence(1000), Err(InputError::Overflow));

    let (mut producer, mut inbox) = source(0);
    producer.fence(100).unwrap();
    producer.observe(event(30, true, 99, 0), true);
    assert_eq!(
        inbox.drain_into(inbox.token(), || true, &mut edges),
        Err(InputError::ClockReversed)
    );
    assert!(edges.is_empty());

    let (mut producer, mut inbox) = source(0);
    producer.observe(
        RawEdge {
            code: 30,
            down: true,
            at_ns: 1,
            flags: 0x80,
            command_modifier: false,
        },
        true,
    );
    assert_eq!(
        inbox.drain_into(inbox.token(), || true, &mut edges),
        Err(InputError::InvalidEvent)
    );
    assert!(edges.is_empty());
}
