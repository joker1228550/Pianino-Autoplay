use super::*;
use pianino_midi::Project;

fn raw(text: &str) -> Converted {
    convert(text, None, None, None, &AtomicBool::new(false)).unwrap()
}

fn project(converted: &Converted) -> Project {
    let notation = converted
        .notation
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n");
    let document = format!(
        concat!(
            "Version: 3.2\n{{\"Format\":\"3.2\",\"Notes\":\"{}\",",
            "\"NormalDelayMs\":{},\"FastDelayMs\":{},\"SingleKeyHoldMs\":25,",
            "\"ChordInternalDelayMs\":8,\"MaxNotesPerBurst\":5,\"BurstGapMs\":15,",
            "\"Delays\":[{{\"Character\":\";\",\"Milliseconds\":{}}},",
            "{{\"Character\":\":\",\"Milliseconds\":{}}},",
            "{{\"Character\":\",\",\"Milliseconds\":{}}}],",
            "\"Mappings\":[],\"TimedNotes\":[],\"MidiEvents\":[],",
            "\"DurationMs\":0,\"TimingReferenceNormalMs\":{}}}"
        ),
        notation,
        converted.normal_ms,
        converted.fast_ms,
        converted.short_ms,
        converted.long_ms,
        converted.extended_ms,
        converted.normal_ms
    );
    Project::open(document.as_bytes()).unwrap()
}

#[test]
fn authoritative_fixture_duration_drives_the_existing_legacy_reader() {
    let c = convert(
        "[asdf] abc |  d\nyou for",
        Some("Intermediate"),
        Some(12_000),
        Some(120),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(c.notation, "[asdf]{abc},d\n{you}{for}\n");
    assert_eq!(
        c.stats,
        Stats {
            chords: 1,
            fast_groups: 3,
            pauses: 1,
            skipped: 0,
            normal_events: 2,
            fast_events: 9,
            pause_weight: 3.0,
        }
    );
    assert_eq!((c.normal_ms, c.fast_ms, c.bpm), (1263, 631, 48));
    assert_eq!((c.short_ms, c.long_ms, c.extended_ms), (947, 2210, 3789));
    let p = project(&c);
    let sheet = p.sheet().unwrap();
    assert_eq!(sheet.notes.len(), 14);
    assert_eq!(sheet.duration_ms, 11_994.0);
    assert!(sheet.events.is_empty());
    assert_eq!(
        sheet.notes.iter().map(|n| n.start_ms).collect::<Vec<_>>(),
        vec![
            0.0, 0.0, 0.0, 0.0, 1263.0, 1894.0, 2525.0, 6945.0, 8208.0, 8839.0, 9470.0, 10101.0,
            10732.0, 11363.0
        ]
    );
    assert!(sheet.notes.iter().all(|n| n.duration_ms == 25.0));
}

#[test]
fn tempo_fixture_preserves_shifted_digits_and_fast_tail() {
    let c = convert(
        "[a s d] !@# | e",
        Some("Easy"),
        None,
        Some(120),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(c.notation, "{asd}{!\"#},e\n");
    assert_eq!((c.normal_ms, c.fast_ms, c.bpm), (500, 250, 120));
    assert_eq!((c.short_ms, c.long_ms, c.extended_ms), (375, 875, 1500));
    let p = project(&c);
    let sheet = p.sheet().unwrap();
    assert_eq!(sheet.notes.len(), 7);
    assert_eq!(sheet.duration_ms, 3500.0);
    assert_eq!(
        sheet.notes.iter().map(|n| n.start_ms).collect::<Vec<_>>(),
        vec![0.0, 250.0, 500.0, 750.0, 1000.0, 1250.0, 3000.0]
    );
}

#[test]
fn pauses_take_adjacent_horizontal_space_as_one_token() {
    for (source, expected, weight) in [
        ("a|b", "a;b\n", 0.75),
        ("a |b", "a:b\n", 1.75),
        ("a| b", "a:b\n", 1.75),
        ("a | b", "a,b\n", 3.0),
        ("a||b", "a,b\n", 3.0),
        ("a\t|\tb", "a,b\n", 3.0),
        ("a\u{a0}|b", "a;b\n", 0.75),
        (" | a | ", ":a:\n", 3.5),
    ] {
        let c = raw(source);
        assert_eq!(c.notation, expected, "{source:?}");
        assert_eq!(c.stats.pause_weight, weight, "{source:?}");
    }
}

#[test]
fn blank_lines_collapse_but_non_horizontal_unicode_space_is_not_a_paragraph() {
    let c = raw("a\r\n\r\n\r\nb\n \t\nc");
    assert_eq!(c.notation, "a\n,\nb\n,\nc\n");
    assert_eq!((c.stats.pauses, c.stats.pause_weight), (2, 6.0));
    let c = raw("a\n\u{a0}\nb");
    assert_eq!(c.notation, "a\n\nb\n");
    assert_eq!(c.stats.pauses, 0);
}

#[test]
fn all_shift_symbols_keep_the_physical_digit_identity() {
    let c = raw("! @ # $ % ^ & * ( )");
    assert_eq!(c.notation, "!\"#¤%&/()=\n");
    assert_eq!(c.stats.normal_events, 10);
    let p = project(&c);
    assert_eq!(
        p.sheet()
            .unwrap()
            .notes
            .iter()
            .map(|n| n.pitch)
            .collect::<Vec<_>>(),
        vec![37, 39, 41, 42, 44, 46, 48, 49, 51, 53]
    );
}

#[test]
fn unicode_space_and_utf16_skipped_counts_match_reference() {
    let c = raw("[a\u{a0}s] a🎹b [c?d] [🎹] [e\u{c}]");
    assert_eq!(c.notation, "{as}{ab}[cd]e\n");
    assert_eq!(c.stats.skipped, 5);
    assert_eq!((c.stats.normal_events, c.stats.fast_events), (2, 4));
    assert_eq!((c.stats.chords, c.stats.fast_groups), (1, 2));
}

#[test]
fn chord_duplicate_characters_remain_for_the_existing_reader_to_project() {
    let c = raw("[aaA] [a a A] [z]");
    assert_eq!(c.notation, "[aaA]{aaA}[z]\n");
    assert_eq!((c.stats.normal_events, c.stats.fast_events), (2, 3));
    let p = project(&c);
    let sheet = p.sheet().unwrap();
    assert_eq!(sheet.notes.len(), 6);
    assert_eq!(sheet.notes[0].start_ms, sheet.notes[1].start_ms);
    assert_eq!(sheet.notes[2].start_ms, 200.0);
    assert_eq!(sheet.notes[4].start_ms, 400.0);
    assert_eq!(sheet.notes[5].start_ms, 500.0);
    assert_eq!(sheet.duration_ms, 700.0);
}

#[test]
fn malformed_brackets_and_no_note_inputs_are_rejected_without_partial_results() {
    for (source, expected) in [
        ("a [[b]]", Error::NestedBracket),
        ("a ]", Error::UnopenedBracket),
        ("a [b", Error::UnclosedBracket),
        ("[a\nb]", Error::MultilineBracket),
        ("[a\rb]", Error::MultilineBracket),
        ("", Error::NoNotes),
        (" \t\r\n", Error::NoNotes),
        ("| ||", Error::NoNotes),
        ("[🎹]", Error::NoNotes),
    ] {
        assert_eq!(
            convert(source, None, None, None, &AtomicBool::new(false)),
            Err(expected),
            "{source:?}"
        );
    }
}

#[test]
fn dotnet_midpoint_to_even_applies_to_estimation_pauses_and_bpm() {
    for (duration, normal, short, long) in [(401, 200, 150, 350), (403, 202, 152, 354)] {
        let c = convert("a b", None, Some(duration), None, &AtomicBool::new(false)).unwrap();
        assert_eq!((c.normal_ms, c.short_ms, c.long_ms), (normal, short, long));
    }
    for (duration, bpm) in [(320, 188), (960, 62)] {
        let c = convert("a", None, Some(duration), None, &AtomicBool::new(false)).unwrap();
        assert_eq!(c.bpm, bpm);
    }
}

#[test]
fn difficulty_estimates_keep_the_original_integer_division() {
    for (difficulty, normal, fast, bpm) in [
        ("Super Easy", 833, 416, 72),
        (" eAsY ", 681, 340, 88),
        ("Intermediate", 576, 288, 104),
        ("Expert", 441, 220, 136),
    ] {
        let c = convert("a", Some(difficulty), None, None, &AtomicBool::new(false)).unwrap();
        assert_eq!((c.normal_ms, c.fast_ms, c.bpm), (normal, fast, bpm));
        assert!(c.speed_suggestion_applied);
    }
}

#[test]
fn tempo_priority_metadata_absence_zero_and_clamping_are_explicit() {
    for (duration, tempo, difficulty, expected) in [
        (Some(100), Some(120), Some("Expert"), (100, 50, 600, true)),
        (None, Some(120), Some("Expert"), (500, 250, 120, true)),
        (Some(0), Some(120), Some("Easy"), (681, 340, 88, true)),
        (None, Some(2000), None, (200, 100, 0, false)),
        (None, Some(0), None, (200, 100, 0, false)),
        (None, Some(1), None, (1500, 750, 1, true)),
        (None, Some(1999), None, (30, 15, 1999, true)),
        (Some(1), None, None, (30, 15, 999, true)),
        (Some(60_000), None, None, (1500, 750, 40, true)),
        (None, None, Some("unknown"), (200, 100, 0, false)),
    ] {
        let c = convert("a", difficulty, duration, tempo, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            (c.normal_ms, c.fast_ms, c.bpm, c.speed_suggestion_applied),
            expected
        );
    }
}

#[test]
fn cancellation_size_and_signed_reference_duration_bounds_are_enforced() {
    assert_eq!(
        convert("a", None, None, None, &AtomicBool::new(true)),
        Err(Error::Cancelled)
    );
    assert_eq!(
        convert(
            &"a".repeat(MAX_BYTES + 1),
            None,
            None,
            None,
            &AtomicBool::new(false)
        ),
        Err(Error::TooLarge)
    );
    assert_eq!(
        convert("a", None, Some(u32::MAX), None, &AtomicBool::new(false)),
        Err(Error::InvalidDuration)
    );
}
