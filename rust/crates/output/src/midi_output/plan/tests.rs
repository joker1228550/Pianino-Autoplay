use super::*;

fn song(events: &[u8]) -> Song {
    let mut source = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
    source.extend_from_slice(&((events.len() + 4) as u32).to_be_bytes());
    source.extend_from_slice(events);
    source.extend_from_slice(&[0, 0xff, 0x2f, 0]);
    pianino_midi::parse(&source).unwrap()
}

fn plan(song: &Song) -> Plan {
    Plan::prepare(song, 0, Channels::new(1).unwrap(), 100).unwrap()
}

#[test]
fn same_tick_repeated_notes_zero_note_and_all_channel_messages_keep_actual_file_order() {
    let source = song(&[
        0, 0xb0, 0, 2, 0, 0xb0, 32, 3, 0, 0xc0, 68, 0, 0x90, 60, 90, 0, 60, 70, 0, 0xa0, 60, 20, 0,
        0xd0, 31, 0, 0xb0, 1, 27, 0, 0x80, 60, 10, 0, 0xe0, 4, 65, 0, 0x80, 60, 11,
    ]);
    let plan = plan(&source);
    assert_eq!(plan.note_count(), 2);
    assert_eq!(
        plan.events
            .iter()
            .map(|e| e.message.bytes())
            .collect::<Vec<_>>(),
        vec![
            [0xb0, 0, 2],
            [0xb0, 32, 3],
            [0xc0, 68, 0],
            [0x90, 60, 90],
            [0x90, 60, 70],
            [0xa0, 60, 20],
            [0xd0, 31, 0],
            [0xb0, 1, 27],
            [0x80, 60, 10],
            [0xe0, 4, 65],
            [0x80, 60, 11],
        ]
    );
    assert!(plan.events.iter().all(|event| event.at_us == 0));
    assert!(plan.seed(0).unwrap().is_empty());
    let prefix: Vec<_> = plan
        .seed_before(4)
        .unwrap()
        .iter()
        .map(|m| m.bytes())
        .collect();
    assert_eq!(
        prefix,
        vec![[0xb0, 0, 2], [0xb0, 32, 3], [0xc0, 68, 0], [0x90, 60, 90]]
    );
    assert!(plan.seed_before(plan.events().len() + 1).is_err());
}

#[test]
fn channel_and_port_reservation_is_an_explicit_filter_without_remapping() {
    let source = song(&[
        0, 0xff, 0x21, 1, 0, 0, 0x90, 60, 90, 1, 0x80, 60, 0, 0, 0xff, 0x21, 1, 1, 0, 0x92, 64, 70,
        1, 0x82, 64, 0, 0, 0x93, 67, 80, 1, 0x83, 67, 0,
    ]);
    let output = Plan::prepare(&source, 1, Channels::new(1 << 2).unwrap(), 100).unwrap();
    assert_eq!(output.note_count(), 1);
    assert_eq!(
        output
            .events
            .iter()
            .map(|e| e.message.bytes())
            .collect::<Vec<_>>(),
        vec![[0x92, 64, 70], [0x82, 64, 0]]
    );
    assert!(Plan::prepare(&source, 2, Channels::new(1).unwrap(), 100).is_err());
}

#[test]
fn resume_replays_parameter_sequence_and_only_keys_or_pedal_held_voices() {
    let source = song(&[
        0, 0xb0, 101, 0, 0, 0xb0, 100, 0, 0, 0xb0, 6, 12, 0, 0xb0, 96, 0, 0, 0x90, 60, 90, 1, 0xb0,
        66, 127, 1, 0x80, 60, 0, 0, 0x90, 64, 80, 1, 0x80, 64, 0, 2, 0xb0, 66, 0,
    ]);
    let plan = plan(&source);
    let before_release = source.tempo_map.tick_to_us(4).unwrap();
    let seed: Vec<_> = plan
        .seed(before_release)
        .unwrap()
        .iter()
        .map(|m| m.bytes())
        .collect();
    assert_eq!(
        &seed[..4],
        &[[0xb0, 101, 0], [0xb0, 100, 0], [0xb0, 6, 12], [0xb0, 96, 0]]
    );
    assert!(seed.contains(&[0x90, 60, 90]) && seed.contains(&[0x80, 60, 0]));
    assert!(
        !seed
            .iter()
            .any(|m| matches!(m[0] & 0xf0, 0x80 | 0x90) && m[1] == 64)
    );
    let after = Plan::prepare(&source, 0, Channels::new(1).unwrap(), 50).unwrap();
    assert_eq!(after.duration_us(), plan.duration_us() * 2);
    assert!(plan.seed(plan.duration_us() + 1).is_err());
}

#[test]
fn all_notes_off_preserves_sustain_until_pedal_release_and_modes_are_refused_before_output() {
    let source = song(&[
        0, 0x90, 60, 90, 0, 0xb0, 64, 127, 1, 0xb0, 123, 0, 1, 0x80, 60, 0, 2, 0xb0, 64, 0,
    ]);
    let plan = plan(&source);
    let seed = plan.seed(source.tempo_map.tick_to_us(3).unwrap()).unwrap();
    assert!(seed.iter().any(|m| m.bytes() == [0x90, 60, 90]));
    let reset = song(&[0, 0xb0, 127, 0, 0, 0x90, 60, 90, 1, 0x80, 60, 0]);
    let unchanged = reset.clone();
    assert!(Plan::prepare(&reset, 0, Channels::new(1).unwrap(), 100).is_err());
    assert_eq!(reset, unchanged);
}

#[test]
fn cancellable_seed_keeps_exact_prefix_and_never_returns_partial_messages() {
    use std::cell::Cell;

    let mut bytes = vec![0, 0x90, 60, 90];
    for i in 0..2048 {
        bytes.extend([0, 0xb0, 7, (i % 128) as u8]);
    }
    bytes.extend([1, 0x80, 60, 0]);
    let p = plan(&song(&bytes));
    let next = p.events().len() - 1;
    let exact = p.seed_before(next).unwrap();
    assert_eq!(exact.len(), 2049);
    let checks = Cell::new(0);
    for limit in [1, 4, 12, 18] {
        checks.set(0);
        assert!(
            p.seed_before_if(next, || {
                checks.set(checks.get() + 1);
                checks.get() < limit
            })
            .unwrap()
            .is_none()
        );
        assert_eq!(checks.get(), limit);
    }
    assert_eq!(p.seed_before_if(next, || true).unwrap().unwrap(), exact);
    assert!(p.seed_before_if(next + 2, || true).is_err());
}

fn old_release(state: &mut Voices, event: Event) -> Result<(), String> {
    if let Kind::Release(id) = event.kind {
        if let Some(voice) = state.voices.get_mut(&id) {
            voice.held = false;
        }
        state.release_dead(usize::from(event.message.channel()));
        Ok(())
    } else {
        state.apply(event)
    }
}

fn equal_voices(a: &Voices, b: &Voices) {
    assert_eq!(a.sustain, b.sustain);
    assert_eq!(a.sostenuto, b.sostenuto);
    assert_eq!(a.voices.len(), b.voices.len());
    for (id, v) in &a.voices {
        let other = &b.voices[id];
        assert_eq!(
            (v.channel, v.held, v.captured),
            (other.channel, other.held, other.captured)
        );
    }
}

fn event(kind: Kind, channel: u8, first: u8, second: u8) -> Event {
    let status = match kind {
        Kind::Attack(_) => 0x90,
        Kind::Release(_) => 0x80,
        Kind::Control => 0xb0,
    };
    Event {
        at_us: 0,
        message: Message::new([status | channel, first, second]).unwrap(),
        order: 0,
        kind,
    }
}

#[test]
fn indexed_note_release_matches_full_sweep_with_pedals_and_channel_modes() {
    let mut a = Voices::default();
    let mut b = Voices::default();
    let mut random = 0x09f7_8243u64;
    let mut id = 0u32;
    for i in 0..32768 {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        let channel = (random % 4) as u8;
        let e = match random % 11 {
            0..=4 => {
                id += 1;
                event(Kind::Attack(id), channel, (id % 128) as u8, 90)
            }
            5..=6 => {
                let old = (random >> 12) as u32 % id.max(1) + 1;
                let c = a.voices.get(&old).map_or(channel, |v| v.channel as u8);
                event(Kind::Release(old), c, (old % 128) as u8, 0)
            }
            _ => {
                let cc = [64, 66, 120, 121, 123][i % 5];
                event(Kind::Control, channel, cc, ((random >> 8) % 128) as u8)
            }
        };
        a.apply(e).unwrap();
        old_release(&mut b, e).unwrap();
        equal_voices(&a, &b);
    }
}

#[test]
#[ignore = "paired component measurement; not a physical MIDI latency test"]
fn measure_dense_release_pairs() {
    use std::{hint::black_box, time::Instant};

    let mut events = Vec::new();
    for round in 0..4u32 {
        for i in 0..4096u32 {
            events.push(event(
                Kind::Attack(round * 4096 + i),
                (i % 16) as u8,
                (i % 128) as u8,
                90,
            ));
        }
        for i in 0..4096u32 {
            events.push(event(
                Kind::Release(round * 4096 + i),
                (i % 16) as u8,
                (i % 128) as u8,
                0,
            ));
        }
    }
    let run = |old| {
        let mut state = Voices::default();
        let start = Instant::now();
        for &e in black_box(&events) {
            if old {
                old_release(&mut state, e).unwrap();
            } else {
                state.apply(e).unwrap();
            }
            black_box(&state);
        }
        (start.elapsed().as_nanos(), state)
    };
    for pair in 0..5 {
        let (old, new) = if pair % 2 == 0 {
            (run(true), run(false))
        } else {
            let new = run(false);
            (run(true), new)
        };
        equal_voices(&old.1, &new.1);
        assert!(new.1.voices.is_empty());
        println!(
            "PN_MIDI_RELEASE_PAIR pair={pair} events={} old_ns={} new_ns={} exact=true",
            events.len(),
            old.0,
            new.0
        );
    }
}

#[test]
fn cancellable_preflight_never_publishes_partial_schedule_or_loses_controller_routes() {
    use std::cell::Cell;

    let mut bytes = Vec::new();
    for i in 0..1024 {
        bytes.extend([0, 0x90, 60, 90, 1, 0x80, 60, 0]);
        bytes.extend([0, 0xb2, 7, (i % 128) as u8]);
    }
    let source = song(&bytes);
    let channels = Channels::new(0b1111).unwrap();
    let expected = Plan::prepare(&source, 0, channels, 100).unwrap();
    assert_eq!(expected.used_channels(), 0b0101);
    let checks = Cell::new(0);
    let actual = Plan::prepare_if(&source, 0, channels, 100, || {
        checks.set(checks.get() + 1);
        true
    })
    .unwrap()
    .unwrap();
    assert_eq!(expected.events(), actual.events());
    assert_eq!(expected.duration_us(), actual.duration_us());
    assert_eq!(expected.used_channels(), actual.used_channels());
    let full_checks = checks.get();
    assert!(full_checks >= 20);
    for limit in 1..=full_checks {
        checks.set(0);
        let result = Plan::prepare_if(&source, 0, channels, 100, || {
            checks.set(checks.get() + 1);
            checks.get() < limit
        })
        .unwrap();
        assert!(result.is_none());
        assert_eq!(checks.get(), limit);
    }
    let filtered = Plan::prepare(&source, 0, Channels::new(1).unwrap(), 100).unwrap();
    assert_eq!(filtered.used_channels(), 1);
}
