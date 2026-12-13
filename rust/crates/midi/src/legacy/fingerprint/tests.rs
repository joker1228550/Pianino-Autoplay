use crate::legacy::{keyboard_fingerprint, parse};

const TEXT: &str =
    "Version: 2.2c\nDELAYS\n1\n;\n43\nCUSTOM NOTES\n0\nSPEEDS\n120\n40\nNOTES\n9\nq{[w$w];r}t;";
const TIMED: &str = r#"Version: 3.2
{
  "Format":"3.2", "Notes":"[¤t]",
  "NormalDelayMs":120, "FastDelayMs":40, "SingleKeyHoldMs":25,
  "ChordInternalDelayMs":8, "MaxNotesPerBurst":5, "BurstGapMs":15,
  "Delays":[], "Mappings":[], "MidiEvents":[],
  "TimedNotes":[
    {"Character":"t","MidiNoteNumber":60,"Velocity":7,"StartMs":0.000001,"DurationMs":8},
    {"Character":"$","MidiNoteNumber":42,"Velocity":38,"StartMs":0.000001,"DurationMs":10.000003},
    {"Character":"t","MidiNoteNumber":60,"Velocity":8,"StartMs":0.000001,"DurationMs":9}
  ], "DurationMs":100.000005, "TimingReferenceNormalMs":240
}"#;

fn key(song: &str) -> String {
    keyboard_fingerprint(song.as_bytes())
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// Golden vectors packed independently with Python struct '<id5iB', the
// profile hex string, '<d' and then UTF-8 + '<ddi' for each attack.
#[test]
fn notation_keeps_chord_order_delays_aliases_and_tail() {
    // q w ¤ r t at 0, 120, 120, 203, 243 ms, with a final delay until 406 ms.
    let expected = "230329732a6151c6ca3176d5d4e1b49a894d724568770058b754fee9368cc282";
    assert_eq!(key(TEXT), expected);
    for version in ["2.1", "2.2a", "2.2b", "2.2c", "3.0"] {
        let song = TEXT.replace("2.2c", version).replace("w$w", "w¤");
        assert_eq!(key(&song.replace('\n', "\r\n")), expected);
    }
    assert_ne!(key(TEXT.trim_end_matches(';')), expected);
    assert_ne!(key(&TEXT.replace("w$w", "$w")), expected);
    let json = r#"Version: 3.1
    {"Format":"3.1","Notes":"q{[w¤w];r}t;",
     "NormalDelayMs":120,"FastDelayMs":40,"SingleKeyHoldMs":25,
     "ChordInternalDelayMs":8,"MaxNotesPerBurst":5,"BurstGapMs":15,
     "Delays":[{"Character":";","Milliseconds":43}],"Mappings":[],
     "TimedNotes":[],"DurationMs":0,"TimingReferenceNormalMs":1}"#;
    assert_eq!(key(json), expected);
    assert_ne!(key(&json.replace("HoldMs\":25", "HoldMs\":26")), expected);
}

#[test]
fn timed_source_is_stable_sorted_scaled_rounded_and_unmapped() {
    // Equal-onset 42, 60, 60. Both 60s survive in input order.
    let expected = "35d538ea364bea072be0f15e0acfbeeee6679159ff957e1be942d5c921b158e2";
    assert_eq!(key(TIMED), expected);
    let mapped = TIMED
        .replace(
            r#""Mappings":[]"#,
            r#""Mappings":[{"From":"t","To":"q"}],"MidiSourceName":"other.mid""#,
        )
        .replace(
            r#""MidiEvents":[]"#,
            r#""MidiEvents":[{"TimeMs":1,"Status":144,"Data1":42,"Data2":12}]"#,
        );
    assert_eq!(parse(mapped.as_bytes()).unwrap().notes[1].character, 'q');
    assert_eq!(key(&mapped), expected);
    let utf16: Vec<_> = std::iter::once(0xfeffu16)
        .chain(TIMED.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(
        keyboard_fingerprint(&utf16),
        keyboard_fingerprint(TIMED.as_bytes())
    );
    for (old, new) in [
        ("HoldMs\":25", "HoldMs\":24"),
        ("DelayMs\":8", "DelayMs\":9"),
        ("PerBurst\":5", "PerBurst\":6"),
        ("GapMs\":15", "GapMs\":16"),
        ("Velocity\":7", "Velocity\":8"),
        ("100.000005", "100.000010"),
        ("240", "120"),
        ("0.000001", "0.000002"),
    ] {
        assert_ne!(key(&TIMED.replace(old, new)), expected, "{old}");
    }
}

#[test]
fn profile_threshold_process_basename_and_unrounded_timer() {
    let with =
        |profile: &str| TIMED.replacen('{', &format!("{{\"ExecutionProfile\":{profile},"), 1);
    assert_eq!(
        key(&with("{}")),
        "392e2513dd38bf944be34e710296e1ad88b8d6743976062e6b1a1e019fc45c97"
    );
    let doc = with(
        r#"{"Layout":"Зал","Instrument":" рояль ","ProcessName":" C:\\Dir/пиано.ExE ","MeasuredTimerP99Ms":1.3289008}"#,
    );
    let expected = "f05260081335372779587b7140c3d2bd091cc87192fe0af466f22622ff7ce645";
    assert_eq!(key(&doc), expected);
    assert_eq!(key(&doc.replace(r" C:\\Dir/пиано.ExE ", "ПИАНО")), expected);
    assert_eq!(key(&doc.replace(" рояль ", "РОЯЛЬ")), expected);
    assert_ne!(key(&doc.replace("1.3289008", "1.3289009")), expected);
    assert_ne!(key(&doc.replace("Зал", "зал")), expected);
    assert_ne!(key(&doc.replace("пиано", "игра")), expected);
    assert_eq!(
        key(&with(r#"{"Instrument":" ","ProcessName":null}"#)),
        key(&with("{}"))
    );
}

#[test]
fn fingerprint_rejects_invalid_documents_like_playback() {
    for input in [
        String::new(),
        TEXT.replace("[w$w]", "[w$w"),
        TEXT.replace("q{[w$w];r}t;", ""),
        TEXT.replace("q{[w$w];r}t;", &"q".repeat(crate::MAX_NOTES + 1)),
        TIMED.replace("240", "0"),
        TIMED.replace("100.000005", "1"),
        TIMED.replace("100.000005", "86400000").replace("240", "1"),
        TIMED.replace("[¤t]", "[t¤]"),
        TIMED.replace("BurstGapMs", "Other"),
        TIMED.replace("Velocity\":7", "Velocity\":0"),
    ] {
        let bytes = input.as_bytes();
        assert_eq!(
            keyboard_fingerprint(bytes).unwrap_err(),
            parse(bytes).unwrap_err()
        );
    }
}
