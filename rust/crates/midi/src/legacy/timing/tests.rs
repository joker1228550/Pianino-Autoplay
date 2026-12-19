use super::*;
use crate::{
    legacy,
    project_file::writing::{Dialect, Draft},
};

fn rules() -> Rules {
    Rules::from_legacy(
        55,
        15,
        43,
        &[(';', 55), (':', 0), (',', 15), (' ', 67), ('@', 91)],
        &[('q', 'w')],
    )
    .unwrap()
}

#[test]
fn explicit_nudge_keeps_decimal_and_binary64_paths_distinct() {
    let mut r = rules();
    let hold = r.hold_ms;
    let maps = r.mappings.clone();
    assert!(r.nudge(Direction::Slower, true).unwrap());
    assert_eq!((r.normal_ms, r.fast_ms), (60, 16));
    assert_eq!(
        r.delays
            .iter()
            .find(|p| p.character == ';')
            .unwrap()
            .milliseconds,
        61
    );
    assert_eq!(
        r.delays
            .iter()
            .find(|p| p.character == ',')
            .unwrap()
            .milliseconds,
        16
    );
    for p in &r.delays {
        assert_eq!(p.manual, STANDARD_PAUSES.contains(&p.character));
    }
    assert_eq!(r.hold_ms, hold);
    assert_eq!(r.mappings, maps);
    assert_eq!(
        r.delays
            .iter()
            .find(|p| p.character == '@')
            .unwrap()
            .milliseconds,
        91
    );
}

#[test]
fn pause_only_and_disabled_include_are_separate_explicit_commands() {
    let mut r = rules();
    let pauses = r.delays.clone();
    r.nudge(Direction::Faster, false).unwrap();
    assert_eq!((r.normal_ms, r.fast_ms), (50, 14));
    assert_eq!(r.delays, pauses);
    r.nudge_pauses(Direction::Faster).unwrap();
    assert_eq!((r.normal_ms, r.fast_ms), (50, 14));
    assert_eq!(
        r.delays
            .iter()
            .find(|p| p.character == ';')
            .unwrap()
            .milliseconds,
        50
    );
    let mut empty = Rules::from_legacy(1, 1, 1, &[], &[]).unwrap();
    assert!(!empty.nudge_pauses(Direction::Slower).unwrap());
    assert!(empty.delays.is_empty());
}

#[test]
fn zero_and_clamp_still_become_manual_without_changing_pcm_numbers() {
    let mut r =
        Rules::from_legacy(MAX_DELAY, MAX_DELAY, 1, &[(';', MAX_DELAY), (':', 0)], &[]).unwrap();
    assert!(r.nudge(Direction::Slower, true).unwrap());
    assert_eq!((r.normal_ms, r.fast_ms), (MAX_DELAY, MAX_DELAY));
    assert!(r.delays.iter().all(|p| p.manual));
    assert!(!r.nudge(Direction::Slower, true).unwrap());
    let mut minimum = Rules::from_legacy(1, 1, 1, &[], &[]).unwrap();
    assert!(!minimum.nudge(Direction::Faster, false).unwrap());
}

#[test]
fn suggestions_obey_manual_exact_and_append_guards_and_deletion_releases_them() {
    let mut r = rules();
    assert!(r.set_pause(';', 55).unwrap());
    assert!(!r.set_pause(';', 55).unwrap());
    assert!(!r.suggest_pause(';', Some(90), false, false, false).unwrap());
    assert!(!r.suggest_pause(',', Some(90), true, false, false).unwrap());
    assert!(!r.suggest_pause(',', Some(90), false, true, true).unwrap());
    assert!(!r.suggest_pause(',', None, false, false, false).unwrap());
    assert!(r.remove_pause(';'));
    assert!(r.suggest_pause(';', Some(90), false, true, false).unwrap());
    assert_eq!(
        r.delays.iter().find(|p| p.character == ';').unwrap(),
        &Pause {
            character: ';',
            milliseconds: 90,
            manual: false
        }
    );
    assert!(r.clear_pauses());
    assert!(!r.clear_pauses());
    assert!(r.suggest_pause(':', Some(70), false, false, true).unwrap());
}

#[test]
fn invalid_mutations_leave_rules_unchanged() {
    let mut r = rules();
    let old = r.clone();
    for c in ['[', ']', '{', '}', '\0', '\r', '\n', '\t', '🦀'] {
        assert!(r.set_pause(c, 1).is_err());
        assert_eq!(r, old);
    }
    assert!(r.set_pause(';', MAX_DELAY + 1).is_err());
    assert!(
        r.suggest_pause(',', Some(MAX_DELAY + 1), false, false, false)
            .is_err()
    );
    assert_eq!(r, old);
}

const LINE: &str = "Version: 3.0\nDELAYS\n3\n;\n37\n \n19\n@\n5\nCUSTOM NOTES\n1\nw\nq\nSPEEDS\n120\n43\nNOTES\n0\nq {e};@r";

#[test]
fn same_legacy_reader_exports_raw_notation_rules_and_pntr_performance() {
    let old = legacy::parse(LINE.as_bytes()).unwrap();
    assert!(old.notation_only);
    let draft = legacy::editable_text(LINE.as_bytes()).unwrap().unwrap();
    assert_eq!(draft.text, "q {e};@r");
    assert_eq!(draft.rules.normal_ms, 120);
    assert_eq!(draft.rules.fast_ms, 43);
    assert_eq!(draft.rules.hold_ms, 25);
    assert_eq!(draft.rules.mappings, [('q', 'w')]);
    let next = draft.rules.compile(&draft.text).unwrap();
    assert!(notation::is_performance(&next));
    let notes = &next.original().notes;
    assert_eq!(notes.len(), old.notes.len());
    for (a, b) in notes.iter().zip(old.notes) {
        assert_eq!(
            (a.pitch, a.start_us, a.end_us),
            (
                b.pitch,
                (b.start_ms * 1000.) as u64,
                ((b.start_ms + b.duration_ms) * 1000.) as u64
            )
        );
    }
    assert_eq!(
        next.original().duration_us,
        (old.duration_ms * 1000.) as u64
    );
}

#[test]
fn explicit_dialect_changes_semicolon_meaning_without_guessing() {
    let r = Rules::from_legacy(120, 43, 25, &[(';', 37)], &[]).unwrap();
    let mut draft = Draft {
        text: "q;w".into(),
        dialect: Dialect::StudioV1,
        anchor: 0,
        caret: 0,
        top: 0,
        resume: false,
    };
    assert_eq!(draft.compile().unwrap().original().notes.len(), 1);
    draft.dialect = Dialect::LegacyTextV1(r);
    let project = draft.compile().unwrap();
    assert_eq!(project.original().notes.len(), 2);
    assert_eq!(project.original().notes[1].start_us, 157_000);
    draft.text = "q[".into();
    assert!(draft.compile().is_err());
}

#[test]
fn legacy_errors_select_utf8_span_after_multibyte_keys_and_whitespace() {
    let r = Rules::from_legacy(120, 43, 25, &[(';', 37)], &[]).unwrap();
    for (text, selected) in [
        ("¤\u{2000}[q", "["),
        ("¤\u{2000}q?", "?"),
        ("¤\u{2000}[q;]", ";"),
    ] {
        let issue = r.compile(text).unwrap_err();
        assert_eq!(&text[issue.start..issue.end], selected);
        assert!(issue.message.contains("позиции"));
    }
}

#[test]
fn invalid_or_timed_sources_are_never_reinterpreted_as_plain_legacy_text() {
    assert!(legacy::editable_text(b"MThd\0\0").unwrap().is_none());
    assert!(legacy::editable_text(b"q;w").unwrap().is_none());
    assert!(legacy::editable_text(&LINE.replace("120\n43", "0\n43").into_bytes()).is_err());
    let timed = include_bytes!("../../../../../fixtures/t05-streams.autoplay");
    assert!(!legacy::parse(timed).unwrap().notation_only);
    assert!(legacy::editable_text(timed).unwrap().is_none());
}

#[test]
fn json_reader_exposes_only_valid_notation_rules_with_saved_hold_and_aliases() {
    let source = r#"Version: 3.2
{"Format":"3.2","Notes":"q{e};@r","NormalDelayMs":55,"FastDelayMs":15,
"SingleKeyHoldMs":81,"ChordInternalDelayMs":3,"MaxNotesPerBurst":5,"BurstGapMs":7,
"Delays":[{"Character":";","Milliseconds":37},{"Character":"@","Milliseconds":11}],
"Mappings":[{"From":"q","To":"w"},{"From":"$","To":"^"}],"TimedNotes":[],
"DurationMs":0,"TimingReferenceNormalMs":55,"MidiEvents":[]}"#;
    let original = legacy::parse(source.as_bytes()).unwrap();
    let editable = legacy::editable_text(source.as_bytes()).unwrap().unwrap();
    assert_eq!(
        (
            editable.rules.normal_ms,
            editable.rules.fast_ms,
            editable.rules.hold_ms
        ),
        (55, 15, 81)
    );
    assert_eq!(editable.rules.mappings, [('q', 'w'), ('¤', '&')]);
    let project = editable.rules.compile(&editable.text).unwrap();
    assert!(notation::is_performance(&project));
    assert_eq!(
        project.original().duration_us,
        (original.duration_ms * 1000.) as u64
    );
    for (note, old) in project.original().notes.iter().zip(original.notes) {
        assert_eq!(
            (note.pitch, note.start_us, note.end_us - note.start_us),
            (old.pitch, (old.start_ms * 1000.) as u64, 81_000)
        );
    }
    let orphan = source.replace(
        "\"MidiEvents\":[]",
        "\"MidiEvents\":[{\"TimeMs\":0,\"Status\":144,\"Data1\":60,\"Data2\":100}]",
    );
    assert!(legacy::editable_text(orphan.as_bytes()).is_err());
    let malformed = source.replace("\"NormalDelayMs\":55", "\"NormalDelayMs\":0");
    assert!(legacy::editable_text(malformed.as_bytes()).is_err());
}

#[test]
fn editor_byte_bound_is_distinct_from_valid_legacy_utf16_bound() {
    // A small number of notes plus multibyte whitespace remains a valid legacy
    // score; editing refuses its UTF-8 size rather than truncating the source.
    let source = LINE.replace(
        "q {e};@r",
        &(String::from("q") + &"\u{2000}".repeat(666_667)),
    );
    assert!(legacy::parse(source.as_bytes()).is_ok());
    assert!(
        legacy::editable_text(source.as_bytes())
            .unwrap_err()
            .contains("UTF-8")
    );
}

#[test]
fn rule_codec_preserves_manual_only_change_and_rejects_noncanonical_images() {
    let r = rules();
    let first = encode(&r).unwrap();
    assert_eq!(decode(&first).unwrap(), r);
    let mut changed = r.clone();
    changed.set_pause(':', 0).unwrap();
    let second = encode(&changed).unwrap();
    assert_ne!(first, second);
    assert_eq!(decode(&second).unwrap(), changed);
    for end in 0..first.len() {
        assert!(decode(&first[..end]).is_err());
    }
    for offset in [0, 7, 11, 15, 19, 23, 30] {
        let mut corrupt = first.clone();
        corrupt[offset] = 255;
        assert!(decode(&corrupt).is_err(), "offset {offset}");
    }
    let mut surrogate = first.clone();
    surrogate[24..26].copy_from_slice(&0xd800_u16.to_le_bytes());
    assert!(decode(&surrogate).is_err());
    let mut duplicate = first.clone();
    duplicate[31..33].copy_from_slice(&first[24..26]);
    assert!(decode(&duplicate).is_err());
    let mut extra = first.clone();
    extra.push(0);
    assert!(decode(&extra).is_err());
}

#[test]
fn hold_and_fast_are_preserved_even_with_overlapping_equal_pitches() {
    let r = Rules::from_legacy(55, 15, 90, &[], &[]).unwrap();
    let project = r.compile("q{qq}q").unwrap();
    assert!(notation::is_performance(&project));
    let notes = &project.original().notes;
    assert_eq!(
        notes.iter().map(|n| n.start_us).collect::<Vec<_>>(),
        [0, 55_000, 70_000, 85_000]
    );
    assert!(notes.iter().all(|n| n.end_us - n.start_us == 90_000));
    assert_ne!(notes[0].channel, notes[1].channel);
}
