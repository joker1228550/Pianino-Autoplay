use super::*;
use pianino_midi::legacy::Attack;
use pianino_neon::catalog_sequence;

const URL: &str = "https://onlinesequencer.net/318701";
const BASIC_HEX: &str =
    "0a0208781213083015000000001d0000803f20002d0000803f1213083c15000080401d0000004020012d0000803f";
const BASIC_SHA: &str = "6c975efab5714e6d49da2ef5c8f6b2eff2d6dc5fc9f573631fc4cd471cbb95f9";

fn basic() -> Sequence {
    let bytes: Vec<u8> = BASIC_HEX
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect();
    catalog_sequence::decode(bytes.into(), &AtomicBool::new(false)).unwrap()
}
fn prepared(source: &Sequence) -> Prepared {
    prepare(source, URL, &AtomicBool::new(false)).unwrap()
}

// The same fixed note fields as the pinned .NET regression's protobuf helper.
fn sequence(notes: &[(u8, f32, f32, u8, f32)]) -> Sequence {
    let mut bytes = vec![0x0a, 2, 8, 120];
    for &(pitch, time, length, instrument, volume) in notes {
        bytes.extend([0x12, 19, 8, pitch, 0x15]);
        bytes.extend(time.to_le_bytes());
        bytes.push(0x1d);
        bytes.extend(length.to_le_bytes());
        bytes.extend([0x20, instrument, 0x2d]);
        bytes.extend(volume.to_le_bytes());
    }
    catalog_sequence::decode(bytes.into(), &AtomicBool::new(false)).unwrap()
}

#[test]
fn basic_project_reopens_with_exact_events_notes_and_embedded_source() {
    let source = basic();
    let ready = prepared(&source);
    assert_eq!(
        (
            ready.native_notes,
            ready.keyboard_notes,
            ready.octave_offset
        ),
        (2, 2, 0)
    );
    assert_eq!(
        ready.project.sheet().unwrap().notes,
        [
            Attack {
                start_ms: 0.,
                duration_ms: 125.,
                pitch: 48,
                velocity: 100,
                character: '8'
            },
            Attack {
                start_ms: 500.,
                duration_ms: 250.,
                pitch: 60,
                velocity: 100,
                character: 't'
            },
        ]
    );
    let (loaded, layers, active) = project_file::decode_layers(&ready.snapshot).unwrap();
    assert_eq!(loaded.name, "online-sequencer-318701.autoplay");
    assert!(layers.iter().all(Option::is_none));
    assert_eq!(active, 0);
    assert_eq!(loaded.project.bytes(), ready.project.bytes());
    let raw = original(&loaded.project).unwrap().unwrap();
    assert_eq!(raw.url, URL);
    assert_eq!(raw.bytes.as_ref(), source.original.as_ref());
    assert_eq!(
        raw.sha256
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        BASIC_SHA
    );
    assert_eq!(ready.snapshot, prepared(&source).snapshot); // Deterministic identity.
    // Non-binary fractional times exercise decimal JSON and the exact sheet
    // clock separately from the existing project's 20-microsecond view.
    let mut fractional = source.original.to_vec();
    fractional[3] = 110;
    let fractional = catalog_sequence::decode(fractional.into(), &AtomicBool::new(false)).unwrap();
    let reopened = prepared(&fractional);
    for (native, archived) in fractional
        .events
        .iter()
        .zip(&reopened.project.sheet().unwrap().events)
    {
        assert_eq!(native.time_ms.to_bits(), archived.time_ms.to_bits());
    }
}

#[test]
fn unisons_fold_and_auto_octave_match_the_reference_projection() {
    let unison = prepared(&sequence(&[(48, 0., 4., 0, 0.5), (48, 0., 1., 1, 1.)]));
    assert_eq!((unison.native_notes, unison.keyboard_notes), (2, 1));
    assert_eq!(
        unison.project.sheet().unwrap().notes[0],
        Attack {
            start_ms: 0.,
            duration_ms: 500.,
            pitch: 48,
            velocity: 100,
            character: '8'
        }
    );
    assert!(
        unison
            .warnings
            .iter()
            .any(|w| w.contains("объединено одновременных унисонов — 1"))
    );
    let wide = prepared(&sequence(&[(0, 0., 1., 0, 1.), (107, 0., 1., 0, 1.)]));
    assert_eq!(wide.octave_offset, 0);
    assert_eq!(
        wide.project
            .sheet()
            .unwrap()
            .notes
            .iter()
            .map(|n| (n.pitch, n.character))
            .collect::<Vec<_>>(),
        [(36, '1'), (95, 'n')]
    );
    let high = prepared(&sequence(&[(107, 0., 1., 0, 1.)]));
    assert_eq!(high.octave_offset, -1);
    assert_eq!(high.project.sheet().unwrap().notes[0].pitch, 95);
}

#[test]
fn sixteen_native_voices_keep_channel_nine_and_separate_keyboard_count() {
    let source = sequence(&[(48, 0., 1., 0, 1.); 16]);
    let ready = prepared(&source);
    assert_eq!((ready.native_notes, ready.keyboard_notes), (16, 1));
    let events = &ready.project.sheet().unwrap().events;
    assert_eq!(events.len(), 32);
    assert!(events.iter().any(|e| e.status == 0x99));
    assert!(events.iter().any(|e| e.status == 0x89));
    assert_eq!(
        original(&ready.project).unwrap().unwrap().bytes,
        source.original
    );
}

#[test]
fn changed_attachment_metadata_is_rejected_without_reinterpreting_the_score() {
    let ready = prepared(&basic());
    let text = std::str::from_utf8(ready.project.bytes()).unwrap();
    for (from, to) in [
        ("\"Version\":1,\"Provider\"", "\"Version\":2,\"Provider\""),
        (
            "\"Provider\":\"online-sequencer\"",
            "\"Provider\":\"bitmidi\"",
        ),
        (
            "\"Url\":\"https://onlinesequencer.net/318701\"",
            "\"Url\":\"https://other.example/318701\"",
        ),
        (
            "\"Url\":\"https://onlinesequencer.net/318701\"",
            "\"Url\":\"https://onlinesequencer.net/318701/\"",
        ),
        (
            BASIC_SHA,
            "0000000000000000000000000000000000000000000000000000000000000000",
        ),
        ("\"Data\":\"", "\"Data\":\"!"),
    ] {
        assert!(text.contains(from));
        let changed = Project::open(text.replace(from, to).as_bytes()).unwrap();
        assert!(original(&changed).is_err(), "{from}");
        assert_eq!(
            changed.sheet().unwrap().notes,
            ready.project.sheet().unwrap().notes
        );
    }
    let without = Project::open(
        text.replace("PianinoCatalogSource", "UnrelatedExtension")
            .as_bytes(),
    )
    .unwrap();
    assert!(original(&without).unwrap().is_none());
}

#[test]
fn imported_unicode_archive_can_recover_the_same_original_and_cancel_is_atomic() {
    let source = basic();
    let ready = prepared(&source);
    let text = std::str::from_utf8(ready.project.bytes()).unwrap();
    let mut utf16 = vec![255, 254];
    for unit in text.encode_utf16() {
        utf16.extend(unit.to_le_bytes());
    }
    let project = Project::open(&utf16).unwrap();
    assert_eq!(
        original(&project).unwrap(),
        original(&ready.project).unwrap()
    );
    assert!(prepare(&source, URL, &AtomicBool::new(true)).is_err());
    assert!(
        prepare(
            &source,
            "https://onlinesequencer.net/318701/",
            &AtomicBool::new(false)
        )
        .is_err()
    );
    assert_eq!(
        source.original.as_ref(),
        original(&ready.project).unwrap().unwrap().bytes.as_ref()
    );
}

#[test]
fn source_base64_requires_canonical_padding_and_bits() {
    for (encoded, expected) in [
        ("AA==", vec![0]),
        ("AQI=", vec![1, 2]),
        ("AQID", vec![1, 2, 3]),
    ] {
        assert_eq!(codec::unbase64(encoded).unwrap().as_ref(), expected);
    }
    for invalid in [
        "AB==", "AQJ=", "AA=A", "AA==AA==", "A===", "=AAA", "AAA", "AAAA=", "AA==\n",
    ] {
        assert!(codec::unbase64(invalid).is_err(), "{invalid}");
    }
}
