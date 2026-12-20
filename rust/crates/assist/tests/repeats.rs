//! End-to-end Majestic preparation. Check the bytes opened by the next
//! process, including the source links and user-edited copies.
use pianino_assist::majestic::{Key, Layout, Review, Tempo, prepare};
use pianino_midi::{Edit, Project, parse};
use std::fs;

fn keys() -> Layout {
    std::array::from_fn(|i| {
        (36..=96).contains(&i).then_some(Key {
            code: i as u8,
            shift: false,
        })
    })
}

// Independent SMF 0 fixture: 500 PPQ at 120 BPM gives 1 ms per tick.
// Each input tuple is start, end, key and attack velocity.
fn midi(notes: &[(u32, u32, u8, u8)], end: u32) -> Vec<u8> {
    let mut events = Vec::new();
    for &(a, b, p, v) in notes {
        events.push((a, [0x90, p, v]));
        events.push((b, [0x80, p, 0]));
    }
    events.sort_unstable();
    events.push((end, [255, 47, 0]));
    let mut body = Vec::new();
    let mut last = 0;
    for (tick, bytes) in events {
        let span = tick - last;
        last = tick;
        for n in [21, 14, 7] {
            if span >> n > 0 {
                body.push(((span >> n) as u8 & 127) | 128);
            }
        }
        body.push(span as u8 & 127);
        body.extend(bytes);
    }
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xf4MTrk".to_vec();
    bytes.extend((body.len() as u32).to_be_bytes());
    bytes.extend(body);
    bytes
}

fn review(bytes: &[u8]) -> Review {
    let project = Project::new(bytes).unwrap();
    let result = prepare(&project, &keys(), Tempo::Keep).unwrap();
    assert_eq!(project.bytes(), bytes);
    assert!(project.edits().is_empty());
    assert_eq!(result.report.speed, 100);
    assert_eq!(parse(result.midi().unwrap()).unwrap(), result.song);
    result
}

#[test]
fn reasons_follow_exported_attacks_and_restored_groups() {
    let bytes = midi(&[(0, 4250, 60, 90), (2000, 2110, 48, 95)], 4300);
    let first = review(&bytes);
    let again = review(first.midi().unwrap());
    assert_eq!(first.midi().unwrap(), again.midi().unwrap());
    assert_eq!(again.report.restored, 1);
    for r in [&first, &again] {
        assert_eq!(r.generated, [false, false, true]);
        assert!(r.repeat_reason(0).contains("длинной ноты"));
        assert!(r.repeat_reason(1).contains("4,25"));
        assert!(r.repeat_reason(2).contains("Автоповтор"));
        assert_eq!(r.repeat_reason(3), r.repeat_reason(usize::MAX));
        assert!(r.repeat_reason(3).contains("не найдена"));
    }
}

#[test]
fn rejected_repeats_do_not_hide_the_reason_for_manual_notes() {
    // Each original group fits. Adding C at 2000 ms before C-sharp
    // requires Shift and another press of the same physical key. The
    // fifth manual C-sharp would then breach 90 ms, so retry without C.
    let mut notes = vec![(0, 5000, 60, 90)];
    notes.extend((0..5).map(|i| (2000 + i * 12, 2008 + i * 12, 61, 70)));
    let source = midi(&notes, 5000);
    let p = Project::new(&source).unwrap();
    let mut layout = keys();
    layout[61] = Some(Key {
        code: 60,
        shift: true,
    });
    let r = prepare(&p, &layout, Tempo::Keep).unwrap();
    assert!(r.report.playable() && r.report.rejected);
    assert_eq!((r.report.added, r.report.dense), (0, 0));
    assert!(r.repeat_reason(0).contains("времени нажатий"));
    assert!((1..6).all(|i| r.repeat_reason(i).contains("4,25")));
    assert_eq!(review(&source).report.added, 1); // Independent physical keys.
    let actual = parse(r.midi().unwrap()).unwrap();
    assert_eq!(actual.notes.len(), notes.len());
    for (n, (a, b, pitch, velocity)) in actual.notes.iter().zip(notes) {
        assert_eq!((n.start_tick, n.end_tick), (u64::from(a), u64::from(b)));
        assert_eq!((n.pitch, n.velocity), (pitch, velocity));
    }
    assert_eq!(p.bytes(), source);
}

#[test]
fn an_unplayable_layout_cannot_claim_to_have_added_repeats() {
    let p = Project::new(&midi(&[(0, 6000, 60, 90), (0, 6000, 61, 90)], 6000)).unwrap();
    for key in [None, keys()[60]] {
        let mut layout = keys();
        layout[61] = key;
        let r = prepare(&p, &layout, Tempo::Keep).unwrap();
        assert!(!r.report.playable());
        assert_eq!(r.report.added, 0);
        assert!(r.repeat_reason(0).contains("назначений"));
    }
}

#[test]
fn simultaneous_user_attacks_and_generated_notes_survive_bitmap_boundaries() {
    let bytes = midi(
        &[
            (0, 8300, 36, 80),
            (0, 8300, 84, 93),
            (2000, 2100, 48, 71),
            (4000, 4200, 88, 81),
            (6000, 6110, 42, 82),
        ],
        9000,
    );
    let first = review(&bytes);
    assert_eq!(first.report.restored, 0);
    assert_eq!(first.report.added, 6);
    assert_eq!(first.song.duration_us, 9_000_000);
    assert_eq!(
        first.generated,
        [
            false, false, true, false, true, true, true, false, true, false, true
        ]
    );
    let owners = [0, 1, 0, 2, 1, 0, 1, 3, 0, 4, 1];
    for (members, owner) in first.sources.iter().zip(owners) {
        assert_eq!(members.as_ref(), [owner]);
    }
    let mut copy = first.midi().unwrap().to_vec();
    for _ in 0..5 {
        let next = review(&copy);
        assert_eq!((next.report.restored, next.report.added), (6, 6));
        assert_eq!(next.generated, first.generated);
        assert_eq!(next.song, first.song);
        for (ids, owner) in next.sources.iter().zip(owners) {
            let known = owners
                .iter()
                .enumerate()
                .filter_map(|(i, &v)| (v == owner).then_some(i))
                .collect::<Vec<_>>();
            assert_eq!(ids.as_ref(), known);
        }
        copy = next.midi().unwrap().to_vec();
        assert_eq!(copy, first.midi().unwrap());
    }
}

#[test]
fn changing_a_velocity_or_even_a_non_note_byte_invalidates_the_saved_repeat_map() {
    let first = review(&midi(&[(0, 7000, 60, 90)], 7000));
    let bytes = first.midi().unwrap();
    assert_eq!(first.report.added, 2);
    let second = bytes
        .windows(3)
        .enumerate()
        .filter_map(|(i, s)| (s == [0x90, 60, 90]).then_some(i))
        .nth(1)
        .unwrap();
    let release = bytes.windows(3).position(|s| s == [0x80, 60, 0]).unwrap();
    let seal = bytes.windows(7).position(|s| s == b"\x7dPNMS01").unwrap() + 7;
    for at in [second + 2, release + 2, seal, seal + 32] {
        let mut edited = bytes.to_vec();
        edited[at] ^= 1;
        let result = review(&edited);
        assert_eq!((result.report.restored, result.report.added), (0, 0));
        assert_eq!(result.generated, [false; 3]);
        assert_eq!(
            result.song.notes[1].velocity,
            if at == second + 2 { 91 } else { 90 }
        );
        assert_eq!(
            result
                .song
                .notes
                .iter()
                .map(|n| n.start_tick)
                .collect::<Vec<_>>(),
            [0, 2000, 4000]
        );
    }
    // Local draft edits leave the archived bytes, including the digest,
    // intact. These also invalidate restoration until the edit is undone.
    let mut p = Project::new(bytes).unwrap();
    let id = p.ids()[1];
    p.set(&[(
        id,
        Edit {
            velocity: Some(103),
            ..Edit::default()
        },
    )])
    .unwrap();
    let changed = prepare(&p, &keys(), Tempo::Keep).unwrap();
    assert_eq!(changed.report.restored, 0);
    assert_eq!(changed.song.notes[1].velocity, 103);
    assert_eq!(p.bytes(), bytes);
    p.undo().unwrap();
    let undone = prepare(&p, &keys(), Tempo::Keep).unwrap();
    assert_eq!(undone.report.restored, 2);
    assert_eq!(undone.midi().unwrap(), bytes);
}

#[test]
fn touching_authored_segments_are_not_removable_even_at_exact_repeat_times() {
    let source = midi(
        &[
            (0, 2000, 60, 90),
            (2000, 4000, 60, 90),
            (4000, 7000, 60, 90),
        ],
        7000,
    );
    let first = review(&source);
    let second = review(first.midi().unwrap());
    // The game export writes the implicit default tempo before the attacks.
    // Stream ordinals include that retained Tempo event; musical endpoints,
    // their relative order and all other note fields must remain exact.
    let mut expected = parse(&source).unwrap().notes;
    for note in &mut expected {
        note.attack_event_order += 1;
        note.release_event_order += 1;
    }
    for result in [&first, &second] {
        assert_eq!(result.generated, [false; 3]);
        assert_eq!((result.report.added, result.report.restored), (0, 0));
        assert_eq!(result.song.notes, expected);
        assert!(result.song.controls().is_empty());
        assert!(
            result
                .midi()
                .unwrap()
                .windows(7)
                .any(|b| b == b"\0\xff\x51\x03\x07\xa1\x20")
        );
    }
    assert_eq!(first.midi().unwrap(), second.midi().unwrap());
}

#[test]
fn long_generated_map_has_a_multibyte_length_and_round_trips() {
    let first = review(&midi(&[(0, 1_500_500, 60, 90)], 1_501_000));
    assert_eq!(first.report.added, 749);
    let bytes = first.midi().unwrap();
    assert_eq!(&bytes[22..25], &[0, 255, 127]);
    assert_ne!(bytes[25] & 128, 0);
    let second = review(bytes);
    assert_eq!(second.report.restored, 749);
    assert_eq!(second.midi().unwrap(), bytes);
}

#[test]
fn save_publishes_an_independent_copy_and_never_overwrites_a_source_or_existing_file() {
    let root = std::env::temp_dir().join(format!("pianino-repeats-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let input = root.join("Этюд.mid");
    let copy = root.join("Этюд для игры.mid");
    let stage = root.join("Этюд для игры.mid.writing");
    let bytes = midi(&[(0, 7000, 60, 90)], 7000);
    fs::write(&input, &bytes).unwrap();
    let result = review(&bytes);
    assert!(result.save(&input).is_err());
    assert_eq!(fs::read(&input).unwrap(), bytes);
    fs::write(&stage, b"other writer").unwrap();
    assert!(result.save(&copy).is_err());
    assert_eq!(fs::read(&stage).unwrap(), b"other writer");
    assert!(!copy.exists());
    fs::remove_file(&stage).unwrap();
    result.save(&copy).unwrap();
    assert!(result.save(&copy).is_err());
    assert!(!stage.exists());
    let stored = fs::read(&copy).unwrap();
    assert_eq!(stored, result.midi().unwrap());
    assert_eq!(review(&stored).report.restored, 2);
    assert_eq!(fs::read(&input).unwrap(), bytes);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn tempo_consent_rechecks_the_export_and_the_next_review_does_not_slow_it_again() {
    let mut notes = vec![(0, 7000, 48, 91)];
    notes.extend((0..18).map(|i| (i * 12, i * 12 + 8, 66, 70)));
    let source = midi(&notes, 7200);
    let p = Project::new(&source).unwrap();
    let exact = prepare(&p, &keys(), Tempo::Keep).unwrap();
    assert_eq!(exact.report.speed, 100);
    assert!(exact.repeat_reason(0).contains("перегружена"));
    assert!(exact.midi().is_err());
    assert!(!exact.report.playable());
    let allowed = prepare(&p, &keys(), Tempo::AllowSlower).unwrap();
    assert!(allowed.report.playable());
    assert!(allowed.report.speed < 100);
    assert!(!allowed.report.before.fits());
    assert!(allowed.report.after.fits());
    assert!(allowed.report.added > 0);
    assert_eq!(p.bytes(), source);
    let reopened = review(allowed.midi().unwrap());
    assert_eq!(reopened.report.restored, allowed.report.added);
    assert_eq!(reopened.midi().unwrap(), allowed.midi().unwrap());
}

#[test]
fn recovery_shares_links_across_long_repeated_holds() {
    // 1,001 attacks on reimport would expand into 1,002,001 source links.
    let first = review(&midi(&[(0, 2_002_500, 60, 90)], 2_003_000));
    assert_eq!(first.report.added, 1000);
    let archived = first.midi().unwrap();
    let p = Project::new(archived).unwrap();
    let again = prepare(&p, &keys(), Tempo::Keep).unwrap();
    assert_eq!(again.midi().unwrap(), archived);
    assert_eq!(again.sources[0].len(), 1001);
    assert!(
        again
            .sources
            .iter()
            .all(|g| std::sync::Arc::ptr_eq(g, &again.sources[0]))
    );
    assert_eq!(p.bytes(), archived);
    assert!(p.edits().is_empty());
}

#[test]
fn reimport_does_not_accumulate_generated_attacks_across_2660_short_repeat_patterns() {
    let layout = keys();
    let mut tested = 0;
    for count in [6, 12, 18, 24, 40] {
        for gap in 3..=40 {
            // Before, on and after beat and 10 ms snap boundaries.
            for offset in [
                0, 5, 10, 23, 1234, 2000, 2005, 2008, 2011, 2020, 2162, 2993, 3000, 4004,
            ] {
                let mut notes = vec![(0, 8300, 48, 90)];
                notes.extend((0..count).map(|i| {
                    let at = offset + i * gap;
                    (at, at + gap - 1, 66, 70)
                }));
                let p = Project::new(&midi(&notes, 8400)).unwrap();
                let first = prepare(&p, &layout, Tempo::AllowSlower).unwrap();
                let bytes = first.midi().unwrap();
                let reopened = Project::new(bytes).unwrap();
                let again = prepare(&reopened, &layout, Tempo::Keep).unwrap();
                assert_eq!(again.report.restored, first.report.added);
                assert_eq!(
                    again.midi().unwrap(),
                    bytes,
                    "notes={count}, gap={gap}, offset={offset}"
                );
                tested += 1;
            }
        }
    }
    assert_eq!(tested, 2660);
}
