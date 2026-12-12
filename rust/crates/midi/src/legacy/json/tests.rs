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
        r#""ExecutionProfile":{}"#,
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
