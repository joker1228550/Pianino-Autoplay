use super::*;
use crate::legacy::{Parsed, parse};

// Synthetic inputs produced with the original 3.18.7 Build and Prepare
// methods. Both voices in OWNED have the same segment boundaries. Only the
// first is generated. The second voice has three authored MIDI attacks.
const OWNED: &str = include_str!("../../../../../../fixtures/t08-owned.autoplay");
const OLD: &str = include_str!("../../../../../../fixtures/t08-unmarked.autoplay");

fn read_song(data: &str) -> Parsed {
    parse(data.as_bytes()).unwrap()
}

fn change(s: &str, old: &str, new: &str) -> String {
    assert!(s.contains(old), "{old}");
    s.replacen(old, new, 1)
}

#[test]
fn csharp_fingerprints_include_rounded_doubles_and_sorted_mapping_characters() {
    let notes = [0.000005, 1.234565, 1.234575, 2000.12345678].map(|start_ms| Attack {
        start_ms,
        duration_ms: 10.123445,
        pitch: 42,
        velocity: 117,
        character: '¤',
    });
    let expected = hash(&mut Reader::new(
        r#""efebefa987cff88fa0251903f346f32be815572ddee46aad3262a75868de23a7""#,
    ))
    .unwrap();
    assert_eq!(projection_hash(&notes), expected);
    let expected = hash(&mut Reader::new(
        r#""393300ff5d77f4fcb13d7357c5c34e7feaf47145a6f34d188cba4951e8e41a5f""#,
    ))
    .unwrap();
    assert_eq!(mapping_hash(&[('x', 'Y'), ('3', '4')]), expected);
    assert_eq!(mapping_hash(&[('3', '4'), ('x', 'Y')]), expected);
}

#[test]
fn marked_and_authored_simultaneous_attacks_are_distinct() {
    let doc = read_song(OWNED);
    assert_eq!(doc.notes.len(), 6);
    assert_eq!(doc.events.len(), 8);
    assert!(!doc.sustain_invalid);
    assert_eq!(doc.sustain_removed, 0);
    let verified = doc.sustain.unwrap();
    assert!(!verified.unmarked);
    assert_eq!(
        verified.spans,
        [SustainSpan {
            first: 0,
            repeats: vec![2, 4]
        }]
    );
    let early = read_song(&OWNED.replace("3.2", "3.1"));
    assert_eq!(early.sustain.unwrap(), verified);
}

#[test]
fn stale_projection_or_inconsistent_boundary_invalidates_every_claim() {
    let dup = change(
        OWNED,
        r#""Spans": ["#,
        r#""Spans": [
        {"StartMs":0,"EndMs":7000,"Pitch":60,"RepeatsMs":[2000,4000]},"#,
    );
    let examples = [
        change(OWNED, "08c6d3", "08c6d4"),
        change(OWNED, r#""Velocity": 84"#, r#""Velocity": 85"#),
        change(OWNED, r#""Velocity": 73"#, r#""Velocity": 72"#),
        change(OWNED, r#""Pitch": 60"#, r#""Pitch": 64"#),
        change(OWNED, "7000.0", "6999.999"),
        change(OWNED, "4000.0", "4000.0001"),
        change(OWNED, "2000.0", "1999.99999"),
        change(
            OWNED,
            r#""DurationMs": 2000.0"#,
            r#""DurationMs": 2000.00001"#,
        ),
        dup,
    ];
    for data in examples {
        let doc = read_song(&faster(&data, 100));
        assert!(doc.sustain_invalid);
        assert!(doc.sustain.is_none());
        assert_eq!(doc.notes.len(), 6);
        assert_eq!(doc.sustain_removed, 0);
    }
}

#[test]
fn malformed_marker_fails_before_replacing_the_document() {
    for (old, new) in [
        ("08c6d3", "08C6d3"),
        ("df3f61", "1234"),
        ("df3f61", "ǝ3f61"),
        (r#""Version": 1"#, r#""Version": 2"#),
        (r#""NormalDelayMs": 200"#, r#""NormalDelayMs": 0"#),
        (r#""Pitch": 60"#, r#""Pitch": 35"#),
        ("2000.0", "4000.0"),
        ("2000.0", "0"),
        ("4000.0", "7000.0"),
        (r#""RepeatsMs""#, r#""Other""#),
        (r#""Spans": ["#, r#""Spans": [null,"#),
    ] {
        assert!(
            parse(change(OWNED, old, new).as_bytes()).is_err(),
            "{old} -> {new}"
        );
    }
}

fn faster(data: &str, delay: u32) -> String {
    change(
        data,
        "\"NormalDelayMs\": 200,\n  \"FastDelayMs\"",
        &format!("\"NormalDelayMs\": {delay},\n  \"FastDelayMs\""),
    )
}

#[test]
fn changed_tempo_only_keeps_previously_reviewed_positions() {
    let initial = read_song(OWNED);
    let fast = read_song(&faster(OWNED, 100));
    assert_eq!(fast.events, initial.events);
    assert_eq!(fast.sustain_removed, 2);
    assert!(fast.sustain.is_none() && !fast.sustain_invalid);
    assert_eq!(
        fast.notes.iter().map(|n| n.pitch).collect::<Vec<_>>(),
        [60, 64, 64, 64]
    );
    assert_eq!(fast.notes[0].duration_ms, 3500.);
    let partial = read_song(&faster(OWNED, 180));
    assert_eq!(partial.sustain_removed, 1);
    assert_eq!(
        partial.sustain.unwrap().spans,
        [SustainSpan {
            first: 0,
            repeats: vec![3]
        }]
    );
    assert_eq!(partial.notes[3].start_ms, 3600.);
    let slow = read_song(&faster(OWNED, 400));
    assert_eq!(slow.sustain, initial.sustain);
    assert_eq!(slow.notes.len(), 6);
}

#[test]
fn changed_mapping_respects_every_authored_attack_on_the_resolved_key() {
    let mapped = change(
        OWNED,
        r#""Mappings": []"#,
        r#""Mappings": [{"From":"t","To":"u"}]"#,
    );
    let doc = read_song(&mapped);
    assert!(doc.sustain.is_none());
    assert_eq!(doc.sustain_removed, 2);
    assert_eq!(
        doc.notes.iter().map(|n| n.pitch).collect::<Vec<_>>(),
        [64; 4]
    );
    assert_eq!(doc.events, read_song(OWNED).events);
}

fn with_messages(messages: &str) -> String {
    let mut data = OLD.to_owned();
    let a = data.find("\"MidiEvents\": [").unwrap();
    let b = data.find("\"MidiSourceName\"").unwrap();
    data.replace_range(a..b, &format!("\"MidiEvents\":[{messages}],"));
    data
}

#[test]
fn unmarked_file_needs_the_complete_independent_midi_projection() {
    let doc = read_song(OLD);
    let verified = doc.sustain.unwrap();
    assert!(verified.unmarked);
    assert_eq!(
        verified.spans,
        [SustainSpan {
            first: 0,
            repeats: vec![1, 2, 3, 4, 5]
        }]
    );
    assert_eq!(doc.notes.len(), 6);
    let authored=(0..6).map(|i|format!(
        r#"{{"TimeMs":{},"Status":144,"Data1":60,"Data2":81}},{{"TimeMs":{},"Status":128,"Data1":60,"Data2":0}}"#,
        i*1000,(i+1)*1000)).collect::<Vec<_>>().join(",");
    let cases = [
        with_messages(&authored),
        with_messages(""),
        change(OLD, r#""Velocity": 81"#, r#""Velocity": 82"#),
        change(OLD, r#""Data2": 81"#, r#""Data2": 80"#),
        change(
            OLD,
            r#""KeyboardAdaptationVersion": 1"#,
            r#""KeyboardAdaptationVersion": 0"#,
        ),
        change(OLD, r#""KeyboardAdaptationVersion": 1,"#, ""),
        change(OLD, r#""Status": 128"#, r#""Status": 129"#),
        change(OLD, r#""DurationMs": 1000.0"#, r#""DurationMs": 999.0"#),
        change(
            OLD,
            r#""MusicWorkspace": null"#,
            r#""MusicWorkspace":{"Version":1,
         "SourceData":"","OriginalMidiSha256":"0000000000000000000000000000000000000000000000000000000000000000",
         "SourceDurationMs":6000,"PositionMs":0,"RangeStartMs":0,"RangeEndMs":0,
         "RepeatRange":false,"Tracks":[],"Bookmarks":[]}"#,
        ),
    ];
    for data in cases {
        let result = read_song(&data);
        assert!(result.sustain.is_none());
        assert_eq!(result.notes.len(), 6);
        assert_eq!(result.sustain_removed, 0);
    }
}

#[test]
fn unmarked_replay_uses_fifo_cross_track_octaves_and_both_grouping_passes() {
    for at in [0, 10, 11, 60, 61] {
        let notes = format!(
            r#"
            {{"TimeMs":0,"Status":144,"Data1":48,"Data2":81,"TrackIndex":1}},
            {{"TimeMs":{at},"Status":144,"Data1":48,"Data2":77,"TrackIndex":2}},
            {{"TimeMs":5900,"Status":128,"Data1":48,"Data2":0,"TrackIndex":2}},
            {{"TimeMs":6000,"Status":144,"Data1":48,"Data2":0,"TrackIndex":1}}"#
        );
        let input = change(
            &with_messages(&notes),
            r#""KeyboardOctaveOffset": 0"#,
            r#""KeyboardOctaveOffset": 1"#,
        );
        let parsed = read_song(&input);
        assert_eq!(parsed.sustain.is_some(), at <= 60, "offset {at}");
    }
}
