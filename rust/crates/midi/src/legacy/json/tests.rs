use super::parse;

// The fourteen required fields of SongDocumentCodec.Load in version 3.2.
// One projection attack is deliberately independent of all channel messages.
const SONG: &str = r#"{
    "Format":"3.2", "Notes":"(",
    "NormalDelayMs":273, "FastDelayMs":136, "SingleKeyHoldMs":25,
    "ChordInternalDelayMs":8, "MaxNotesPerBurst":5, "BurstGapMs":15,
    "Delays":[], "Mappings":[],
    "TimedNotes":[{"StartMs":1.25,"DurationMs":21.929999999993015,"MidiNoteNumber":49,"Velocity":38,"Character":"("}],
    "MidiEvents":[{"TimeMs":23.2,"Status":128,"Data1":56,"Data2":16},
                  {"Status":192,"Data2":0,"Data1":7,"TimeMs":0.125,"TrackIndex":42},
                  {"TimeMs":0.125,"Status":144,"Data1":56,"Data2":22}],
    "DurationMs":43636.32, "TimingReferenceNormalMs":273
}"#;

fn extra(fields: &str) -> String {
    format!("{{{fields},{}", &SONG[1..])
}

fn replace(input: &str, old: &str, new: &str) -> String {
    assert!(input.contains(old));
    input.replace(old, new)
}

fn without_events() -> String {
    let a = SONG.find("\"MidiEvents\"").unwrap();
    let b = SONG.find("\"DurationMs\":43636").unwrap();
    format!("{}{}", &SONG[..a], &SONG[b..])
}

#[test]
fn reads_both_event_orders_and_precise_fractional_times() {
    let song = parse(
        &extra(
            r#""MusicWorkspace":null,"ExecutionProfile":null,"MajesticSustain":null,
      "MidiSourceName":"Этюд \ud834\udd1e.mid","MidiImportWarnings":["Текст",""],
      "KeyboardSkippedNoteCount":0,"KeyboardOctaveOffset":-3,"KeyboardAdaptationVersion":1,
      "KeyboardOctaveFoldedNoteCount":8,"KeyboardRegisterChangedNoteCount":6,
      "KeyboardMergedUnisonCount":7,"KeyboardZeroLengthNoteCount":2"#,
        ),
        "3.2",
    )
    .unwrap();
    assert_eq!(song.duration_ms, 43636.32);
    let n = &song.notes[0];
    assert_eq!((n.character, n.pitch, n.velocity), ('(', 49, 38));
    assert_eq!((n.start_ms, n.duration_ms), (1.25, 21.929999999993015));
    let order = song
        .events
        .iter()
        .map(|e| (e.time_ms, e.status, e.track_index))
        .collect::<Vec<_>>();
    assert_eq!(order, [(0.125, 192, 42), (0.125, 144, -1), (23.2, 128, -1)]);
    assert_eq!(
        parse(&replace(SONG, "43636.32", "4.363632e4"), "3.2").unwrap(),
        song
    );
}

#[test]
fn schema_31_allows_absent_events_32_requires_array_even_when_empty() {
    let input = without_events();
    assert!(parse(&input, "3.2").is_err());
    let earlier = replace(&input, "3.2\"", "3.1\"");
    let parsed = parse(&earlier, "3.1").unwrap();
    assert!(parsed.events.is_empty());
    assert_eq!(parsed.version, "3.1");
    assert!(parse(&earlier, "3.2").is_err());
    assert!(parse(&replace(&earlier, "273,", "null,"), "3.1").is_err());
    for v in ["null", "{}", "[null]", "true"] {
        assert!(parse(&format!("{{\"MidiEvents\":{v},{}", &input[1..]), "3.2").is_err());
    }
    assert!(
        parse(&format!("{{\"MidiEvents\":[],{}", &input[1..]), "3.2")
            .unwrap()
            .events
            .is_empty()
    );
}

#[test]
fn all_five_historical_shifted_keys_are_verified_by_pitch() {
    for (pitch, printed) in [
        (39, "\\\""),
        (42, "\\u00a4"),
        (46, "&"),
        (49, "("),
        (51, ")"),
    ] {
        let s = SONG
            .replace("49,", &format!("{pitch},"))
            .replace('(', printed);
        assert_eq!(parse(&s, "3.2").unwrap().notes[0].pitch, pitch);
        assert!(parse(&s.replace(&format!(":{pitch},"), ":60,"), "3.2").is_err());
    }
    assert!(parse(&SONG.replace("49,", "51,"), "3.2").is_err());
}

#[test]
fn stable_sort_and_canonical_chords_before_single_substitution_and_scaling() {
    let s = replace(
        SONG,
        r#""TimedNotes":["#,
        r#""TimedNotes":[
       {"StartMs":1.25,"DurationMs":30,"MidiNoteNumber":60,"Velocity":67,"Character":"t"},
       {"StartMs":1.25,"DurationMs":20,"MidiNoteNumber":60,"Velocity":68,"Character":"t"},"#,
    );
    let s = replace(&s, r#""Notes":"(""#, r#""Notes":"[(t]""#);
    let s = replace(&s, r#""NormalDelayMs":273"#, r#""NormalDelayMs":546"#);
    let s = replace(
        &s,
        r#""Mappings":[]"#,
        r#""Mappings":[{"To":"t","From":"("},{"From":"t","To":"y"}]"#,
    );
    let parsed = parse(&s, "3.2").unwrap();
    let voices = parsed
        .notes
        .iter()
        .map(|n| (n.pitch, n.velocity, n.start_ms))
        .collect::<Vec<_>>();
    assert_eq!(voices, [(60, 38, 2.5), (62, 67, 2.5), (62, 68, 2.5)]);
    assert_eq!(parsed.duration_ms, 43636.32 * 2.);
    assert_eq!(parsed.notes[1].duration_ms, 60.);
    assert_eq!(parsed.events, parse(SONG, "3.2").unwrap().events);
    assert!(parse(&s.replace("[(t]", "[ty]"), "3.2").is_err());
}

#[test]
fn empty_lists_delegate_to_keyboard_text_and_never_rebuild_from_messages() {
    let a = SONG.find("\"TimedNotes\"").unwrap();
    let b = SONG.find("\"MidiEvents\"").unwrap();
    let mut s = format!("{}\"TimedNotes\":[],{}", &SONG[..a], &SONG[b..]);
    assert!(parse(&s, "3.2").is_err());
    let a = s.find("\"MidiEvents\"").unwrap();
    let b = s.find("\"DurationMs\":43636").unwrap();
    s.replace_range(a..b, "\"MidiEvents\":[],");
    s = replace(&s, r#""Notes":"(""#, r#""Notes":"t;y""#);
    s = replace(
        &s,
        r#""Delays":[]"#,
        r#""Delays":[{"Character":";","Milliseconds":23}]"#,
    );
    let parsed = parse(&s, "3.2").unwrap();
    assert_eq!(parsed.notes[1].start_ms, 273. + 23.);
    assert!(parsed.events.is_empty());
}

#[test]
fn invalid_records_and_explicit_nulls_reject_the_entire_document() {
    for (old, new) in [
        ("273,", "null,"),
        ("136,", "0,"),
        ("25,", "10001,"),
        ("8, ", "-1, "),
        ("5, ", "129, "),
        ("15,", "-1,"),
        ("49,", "36.5,"),
        ("38,", "0,"),
        ("1.25,", "-1,"),
        ("21.929999999993015", "0"),
        ("43636.32", "23.1989"),
        ("43636.32", "86400001"),
        ("23.2,", "-2,"),
        ("128,", "240,"),
        ("56,", "128,"),
        ("16}", "128}"),
        ("42}", "10000}"),
        ("22}", "false}"),
        ("0,\"Data1\":7", "1,\"Data1\":7"),
        ("22}", "null}"),
        (",\"Data2\":22}", "}"),
        ("38,", "\"38\","),
        (r#""Character":"(""#, r#""Character":"\ud834\udd1e""#),
        ("[]", "null"),
        ("[]", "[{}]"),
        ("[]", "[null]"),
    ] {
        let input = replace(SONG, old, new);
        assert!(parse(&input, "3.2").is_err(), "{old} -> {new}");
    }
    for field in [
        r#""MidiImportWarnings":[null]"#,
        r#""MidiSourceName":null"#,
        r#""KeyboardSkippedNoteCount":-1"#,
        r#""ExecutionProfile":{"Id":""}"#,
        r#""MajesticSustain":{}"#,
        r#""MusicWorkspace":false"#,
    ] {
        assert!(parse(&extra(field), "3.2").is_err());
    }
    let err = parse(&replace(SONG, "22}", "128}"), "3.2").unwrap_err();
    assert!(err.contains("MidiEvents[2].Data2"), "{err}");
}

#[test]
fn fully_validate_extensions_unicode_and_every_truncation() {
    let extension = r#""Extra":[true,false,null,{"escaped":"\b\f\n\r\t\/\\\"\uD83C\uDFB9","numbers":[0,-0.01,1E+2]}]"#;
    let full = extra(extension);
    assert_eq!(parse(&full, "3.2").unwrap(), parse(SONG, "3.2").unwrap());
    for (end, _) in full.char_indices() {
        assert!(parse(&full[..end], "3.2").is_err(), "prefix {end}");
    }
    for value in [
        "",
        "[1,]",
        "{\"x\":true,}",
        "[,]",
        "1e500",
        "1e-500",
        "+1",
        "01",
        ".1",
        "-.2",
        "2.",
        "2e",
        "2e+",
        "null2",
        "NaN",
        "false true",
        "\"\u{7}\"",
        r#""\ud834""#,
        r#""\udead""#,
        r#""\ud800\u0000""#,
        r#""\u+abc""#,
        r#""\x""#,
        r#""\u0🎹""#,
        r#"{"a":1,"\u0061":2}"#,
    ] {
        assert!(
            parse(&extra(&format!("\"X\":{value}")), "3.2").is_err(),
            "{value:?}"
        );
    }
    let deep = format!("\"X\":{}null{}", "[".repeat(100000), "]".repeat(100000));
    assert!(parse(&extra(&deep), "3.2").is_err());
    assert!(parse(&extra(r#""\u004eotes":"(""#), "3.2").is_err());
    assert!(parse(&(full + "{}"), "3.2").is_err());
}

#[test]
fn equal_pitch_different_character_stays_a_chord() {
    let s = replace(
        SONG,
        r#""TimedNotes":["#,
        r#""TimedNotes":[
       {"StartMs":1.25,"DurationMs":30,"MidiNoteNumber":96,"Velocity":67,"Character":"N"},
       {"StartMs":1.25,"DurationMs":20,"MidiNoteNumber":96,"Velocity":68,"Character":"m"},"#,
    );
    let s = replace(&s, r#""Notes":"(""#, r#""Notes":"[(Nm]""#);
    let doc = parse(&s, "3.2").unwrap();
    assert_eq!(
        doc.notes.iter().map(|n| n.pitch).collect::<Vec<_>>(),
        [49, 96, 96]
    );
    assert!(parse(&s.replace("[(Nm]", "[(m]"), "3.2").is_err());
}

#[test]
fn bounds_apply_to_every_record_and_optional_field() {
    let array = |value: &str, count| vec![value; count].join(",");
    let warnings = |n| extra(&format!(r#""MidiImportWarnings":[{}]"#, array(r#""""#, n)));
    assert!(parse(&warnings(256), "3.2").is_ok());
    assert!(parse(&warnings(257), "3.2").is_err());
    let name = |n| extra(&format!(r#""MidiSourceName":"{}""#, "🎹".repeat(n)));
    assert!(parse(&name(1024), "3.2").is_ok());
    assert!(parse(&name(1025), "3.2").is_err());
    let bad_mapping = replace(
        SONG,
        r#""Mappings":[]"#,
        r#""Mappings":[{"From":"*","To":"t"},{"From":"(","To":"y"}]"#,
    );
    assert!(parse(&bad_mapping, "3.2").is_err());
    let bad_delay = replace(
        SONG,
        r#""Delays":[]"#,
        r#""Delays":[{"Character":";","Milliseconds":10},{"Character":";","Milliseconds":12}]"#,
    );
    assert!(parse(&bad_delay, "3.2").is_err());
    let malformed_tail = replace(SONG, r#""Data2":22}"#, r#""Data2":22,"Unknown":{"a":1,}}"#);
    assert!(parse(&malformed_tail, "3.2").is_err());
    let hidden = replace(
        SONG,
        r#""Data2":22}"#,
        r#""Data2":22,"Other":[{"Data2":false}]}"#,
    );
    assert_eq!(parse(&hidden, "3.2").unwrap(), parse(SONG, "3.2").unwrap());
    let fast = replace(
        SONG,
        r#""TimingReferenceNormalMs":273"#,
        r#""TimingReferenceNormalMs":1"#,
    );
    let long = replace(&fast, "43636.32", "86400000");
    assert!(parse(&long, "3.2").is_err());
}

const PROFILE: &str = include_str!("../../../../../fixtures/t05-profile.autoplay");

#[test]
fn embedded_workspace_and_profile_survive_project_reload() {
    use crate::{Project, project_file};
    let project = Project::open(PROFILE.as_bytes()).unwrap();
    let doc = project.sheet().unwrap();
    let p = doc.profile.as_ref().unwrap();
    assert_eq!(p.name, "Сумерки");
    assert_eq!(
        (
            p.minimum_hold_ms,
            p.minimum_key_gap_ms,
            p.minimum_modifier_lead_ms,
            p.maximum_chord_keys,
            p.minimum_burst_gap_ms
        ),
        (26, 21, 3, 8, 7)
    );
    assert_eq!((p.measured_timer_p99_ms, p.measured_timer_max_ms), (3., 4.));
    let state = doc.workspace.as_ref().unwrap();
    assert_eq!(state.source_events.len(), 48);
    assert_eq!(state.source_events, doc.events);
    assert_eq!(state.bookmarks[0].position_ms, 500.125);
    assert_eq!(state.track_presets[0].tracks[0].octave_offset, -1);
    assert_eq!(state.tracks[0].octave_offset, 0);
    let path = std::env::temp_dir().join(format!("pianino-profile-{}.pianino", std::process::id()));
    project_file::save(&path, &project, "Сумерки.autoplay", None).unwrap();
    let loaded = project_file::load(&path).unwrap().project;
    std::fs::remove_file(&path).unwrap();
    assert_eq!(loaded.sheet(), Some(doc));
    assert_eq!(loaded.bytes(), PROFILE.as_bytes());
}

#[test]
fn earlier_format_preserves_separate_source_without_active_midi() {
    let (_, body) = PROFILE.split_once('\n').unwrap();
    let a = body.find("\"MidiEvents\"").unwrap();
    let b = body.find("\"DurationMs\": 10000").unwrap();
    let input = format!("{}{}", &body[..a], &body[b..]).replace("3.2\"", "3.1\"");
    let doc = parse(&input, "3.1").unwrap();
    assert!(doc.events.is_empty());
    assert_eq!(doc.workspace.unwrap().source_events.len(), 48);
    assert_eq!(doc.profile.unwrap().minimum_hold_ms, 26);
    let input = replace(&input, r#""MinimumHoldMs": 26"#, r#""MinimumHoldMs": 0"#);
    assert!(parse(&input, "3.1").is_err());
}

#[test]
fn imported_profile_validates_defaults_thresholds_and_evidence() {
    let read = |fields: &str| {
        parse(
            &extra(&format!(r#""ExecutionProfile":{{{fields}}}"#)),
            "3.2",
        )
    };
    let basic = read("").unwrap().profile.unwrap();
    assert_eq!(basic, crate::legacy::ExecutionProfile::default());
    let doc = read(
        r#""layout":null,"Instrument":"Piano","AudioEvidence":{"DetectedOnsets":12,
        "ExpectedGroups":10,"MatchedGroups":9,"Confidence":0.8,"EstimatedOffsetMs":-3.5,
        "NoiseFloor":0.2,"ClippedFraction":0.05,"TrialCompleted":true}"#,
    )
    .unwrap();
    let p = doc.profile.unwrap();
    assert!(p.layout.is_empty());
    let audio = p.audio_evidence.unwrap();
    assert_eq!(
        (
            audio.expected_groups,
            audio.matched_groups,
            audio.estimated_offset_ms
        ),
        (10, 9, -3.5)
    );
    assert!(audio.trial_completed);
    for bad in [
        r#""id":null"#,
        r#""Name":"  ""#,
        r#""MinimumHoldMs":201"#,
        r#""MinimumHoldMs":24.25"#,
        r#""MinimumKeyGapMs":0"#,
        r#""MinimumModifierLeadMs":-1"#,
        r#""MaximumChordKeys":129"#,
        r#""MinimumBurstGapMs":101"#,
        r#""MeasuredTimerP99Ms":3.5,"MeasuredTimerMaxMs":3.49"#,
        r#""MeasuredTimerMaxMs":60001"#,
        r#""MeasuredTimerP99Ms":-1"#,
        r#""MinimumHoldMs":5,"minimumholdms":30"#,
        r#""AudioEvidence":{"MatchedGroups":1}"#,
        r#""AudioEvidence":{"NoiseFloor":2.1}"#,
        r#""AudioEvidence":{"TrialCompleted":1}"#,
        r#""AudioEvidence":{"Confidence":1.1}"#,
        r#""AudioEvidence":{"Discontinuities":100001}"#,
    ] {
        assert!(read(bad).is_err(), "{bad}");
    }
    assert!(read(&format!(r#""Name":"{}""#, "🎹".repeat(61))).is_err());
}

#[test]
fn workspace_checks_identifiers_positions_and_references_in_any_field_order() {
    let fields = r#""MusicWorkspace":{"Version":1,"TrackPresets":[{"Name":"Дуэт",
        "Tracks":[{"Id":10015,"Enabled":false,"OctaveOffset":3}]}],
        "OriginalMidiFileName":"../../not-opened.mid","SourceDurationMs":24.5,"PositionMs":0,
        "SourceData":"","RangeStartMs":0.25,"RangeEndMs":23,"RepeatRange":true,
        "Tracks":[{"Id":10015,"Enabled":true,"OctaveOffset":0,"Name":"Piano","Program":-1}],
        "Bookmarks":[{"Name":"A","PositionMs":24.501}]}"#;
    let input = extra(fields);
    let w = parse(&input, "3.2").unwrap().workspace.unwrap();
    assert!(w.source_events.is_empty());
    assert_eq!(w.original_midi_file_name, "../../not-opened.mid");
    for (old, new) in [
        ("\"Version\":1", "\"Version\":2"),
        ("\"RangeStartMs\":0.25", "\"RangeStartMs\":23.5"),
        ("24.501", "24.502"),
        ("\"RepeatRange\":true", "\"RepeatRange\":0"),
        ("\"Program\":-1", "\"Program\":128"),
        ("\"OctaveOffset\":3", "\"OctaveOffset\":4"),
        ("\"Enabled\":false", "\"Enabled\":null"),
        ("10015,\"Enabled\":false", "10014,\"Enabled\":false"),
        ("\"Name\":\"Дуэт\"", "\"Name\":\" \""),
        ("\"SourceData\":\"\"", "\"SourceData\":null"),
        ("\"SourceData\":\"\"", "\"SourceData\":\"not-base64\""),
        ("\"OriginalMidiFileName\"", "\"OriginalMidiSha256\""),
        (
            "\"TrackPresets\":[",
            "\"TrackPresets\":[{\"Name\":\"ДУЭТ\",\"Tracks\":[]},",
        ),
        (
            "\"Tracks\":[{\"Id\":10015,\"Enabled\":false",
            "\"Tracks\":[{\"Id\":10015,\"Enabled\":false,\"OctaveOffset\":0},{\"Id\":10015,\"Enabled\":false",
        ),
    ] {
        assert!(parse(&replace(&input, old, new), "3.2").is_err(), "{new}");
    }
}

#[test]
fn packed_messages_reject_corruption_invalid_order_and_message_fields() {
    // Independent gzip streams containing the same MSW1 message, with fixed
    // Huffman and uncompressed DEFLATE blocks respectively.
    let fixed = "H4sIAAAAAAAAA/MNDjdkZICBH/YTLGz+AwEAbc4o5BcAAAA=";
    let stored = "H4sIAAAAAAAEAwEXAOj/TVNXMQEAAAAAAAAAAAD4P5A4PP////9tzijkFwAAAA==";
    let events = super::source::events(fixed, 1.5).unwrap();
    assert_eq!(events, super::source::events(stored, 1.5).unwrap());
    assert_eq!(
        (events[0].status, events[0].data1, events[0].track_index),
        (144, 56, -1)
    );
    assert!(super::source::events(fixed, 1.498).is_err());
    for end in 0..fixed.len() - 1 {
        assert!(super::source::events(&fixed[..=end], 1.5).is_err());
    }
    for bad in [
        "H4sIAAAAAAAAA/MNDjdkZICBH/YTLGz+AwEAbc4o5BcAAAB=",
        "H4sIAAAAAAAAA/MNDjdkZICBH/YTLGz+AwEAbc4o4BcAAAA=",
        "H4sIAAAAAAAAA/MNDjdkZICBH/UTLGz+AwEAgAy1zRcAAAA=",
        "H4sIAAAAAAAAA/MNDjdkYoCBH/YTLGz+AwGE+8F+gg0DiAsAjDkKJyYAAAA=",
        "H4sIAAAAAAAAA/MNDjdgZICBH/YTLGz+AwEAK/VPgRcAAAA=",
        "H4sIAAAAAAAAA/MNDjdkZICBD/YHbBj/AwEA47sFvhcAAAA=",
        "H4sIAAAAAAAAA/MNDjdkZICBD/YTbGwF1BkYAMogoUoXAAAA",
        "H4sIAAAAAAAAA/MNDjdkZICBH/YTLGz+A0EiKgAAAuYYdiYAAAA=",
    ] {
        assert!(super::source::events(bad, 1.5).is_err(), "{bad}");
    }
}
