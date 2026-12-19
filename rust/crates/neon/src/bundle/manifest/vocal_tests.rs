use super::*;
use pianino_neon::acapella::binding::Settings;

fn descriptor() -> Portable {
    Portable {
        filename: "Вокал 🎤.MP3".into(),
        bytes: 123456,
        digest: [0xa7; 32],
        settings: Settings {
            enabled: true,
            volume: 37,
            offset_ms: -1234,
            normalize: true,
        },
    }
}

fn manifest() -> Manifest {
    Manifest {
        tracks: vec![Track {
            id: "1234567890abcdef1234567890abcdef".into(),
            ext: "autoplay".into(),
            title: "Музыка".into(),
            digest: [6; 32],
            vocal: Some(descriptor()),
            ..Track::default()
        }],
        groups: vec![],
    }
}

#[test]
fn descriptor_requires_v3_and_preserves_exact_signed_and_unsigned_integers() {
    for offset in [
        i64::MIN,
        -9_007_199_254_740_993,
        -1234,
        0,
        9_007_199_254_740_993,
        i64::MAX,
    ] {
        for bytes in [1, 9_007_199_254_740_993, u64::MAX] {
            let mut m = manifest();
            let vocal = m.tracks[0].vocal.as_mut().unwrap();
            vocal.settings.offset_ms = offset;
            vocal.bytes = bytes;
            let encoded = encode(&m).unwrap();
            assert!(encoded.starts_with(br#"{"Version":3,"#));
            assert!(is_native(&m));
            let json = std::str::from_utf8(&encoded).unwrap();
            assert!(json.contains(&format!(r#""OffsetMs":{offset}"#)));
            assert!(json.contains(&format!(r#""Bytes":{bytes}"#)));
            let again = parse(&encoded).unwrap();
            assert_eq!(again.tracks[0].vocal, m.tracks[0].vocal);
            assert_eq!(encode(&again).unwrap(), encoded);
            for version in ["1", "2"] {
                assert!(
                    parse(
                        json.replacen(r#""Version":3"#, &format!(r#""Version":{version}"#), 1)
                            .as_bytes()
                    )
                    .is_err()
                );
            }
        }
    }
}

#[test]
fn missing_unknown_duplicate_fields_and_noninteger_numeric_forms_fail() {
    let good = String::from_utf8(encode(&manifest()).unwrap()).unwrap();
    for (from, to) in [
        (r#""Bytes":123456"#, r#""Bytes":0"#),
        (r#""Bytes":123456"#, r#""Bytes":-1"#),
        (r#""Bytes":123456"#, r#""Bytes":18446744073709551616"#),
        (r#""Bytes":123456"#, r#""Bytes":123456.0"#),
        (r#""Bytes":123456"#, r#""Bytes":1e3"#),
        (r#""Volume":37"#, r#""Volume":101"#),
        (r#""Volume":37"#, r#""Volume":-1"#),
        (r#""Volume":37"#, r#""Volume":37.0"#),
        (r#""OffsetMs":-1234"#, r#""OffsetMs":9223372036854775808"#),
        (r#""OffsetMs":-1234"#, r#""OffsetMs":-9223372036854775809"#),
        (r#""OffsetMs":-1234"#, r#""OffsetMs":-1234.0"#),
        (r#""OffsetMs":-1234"#, r#""OffsetMs":1e2"#),
        (r#""OffsetMs":-1234"#, r#""OffsetMs":"-1234""#),
        (r#""Enabled":true"#, r#""Enabled":1"#),
        (r#""Normalize":true"#, r#""Normalize":null"#),
        (r#""Enabled":true,"#, ""),
        (r#""Bytes":123456"#, r#""Bytes":123456,"Bytes":123456"#),
        (
            r#""OffsetMs":-1234"#,
            r#""OffsetMs":-1234,"\u004fffsetMs":0"#,
        ),
        (
            r#""Normalize":true"#,
            r#""Normalize":true,"Path":"C:\\private\\voice.mp3""#,
        ),
        (r#""Normalize":true"#, r#""Normalize":true,"VoiceKey":56"#),
        (
            r#""Normalize":true"#,
            r#""Normalize":true,"Device":"private endpoint""#,
        ),
        (r#""Version":3"#, r#""Version":4"#),
    ] {
        let bad = good.replacen(from, to, 1);
        assert_ne!(bad, good, "{from}");
        assert!(parse(bad.as_bytes()).is_err(), "{to}");
    }
    let hash = "a7".repeat(32);
    for bad_hash in [
        "a7".repeat(31),
        "a7".repeat(33),
        "A7".repeat(32),
        "?7".repeat(32),
    ] {
        assert!(parse(good.replacen(&hash, &bad_hash, 1).as_bytes()).is_err());
    }
}

#[test]
fn unsafe_names_rejected_before_the_descriptor_can_reach_any_path_operation() {
    let good = String::from_utf8(encode(&manifest()).unwrap()).unwrap();
    for name in [
        "../voice.mp3",
        r"C:\private\voice.mp3",
        r"folder\voice.mp3",
        "voice:stream.mp3",
        "NUL.mp3",
        "COM¹.wav",
        "LPT1.ogg",
        "voice.mp3 ",
        "voice\n.mp3",
        "voice.exe",
    ] {
        let mut quoted = String::new();
        quote(&mut quoted, name);
        let bad = good.replacen(r#""Вокал 🎤.MP3""#, &quoted, 1);
        assert!(parse(bad.as_bytes()).is_err(), "{name}");
        let mut m = manifest();
        m.tracks[0].vocal.as_mut().unwrap().filename = name.into();
        assert!(encode(&m).is_err());
    }
}

#[test]
fn removing_vocal_restores_original_v1_or_v2_encoding_without_empty_fields() {
    let mut m = manifest();
    for extension in ["autoplay", "mid"] {
        m.tracks[0].ext = extension.into();
        m.tracks[0].vocal = None;
        let old = encode(&m).unwrap();
        let text = std::str::from_utf8(&old).unwrap();
        assert!(!text.contains("Vocal"));
        assert!(text.starts_with(if extension == "autoplay" {
            r#"{"Version":1,"#
        } else {
            r#"{"Version":2,"#
        }));
        m.tracks[0].vocal = Some(descriptor());
        assert!(encode(&m).unwrap().starts_with(br#"{"Version":3,"#));
        m.tracks[0].vocal = None;
        assert_eq!(encode(&m).unwrap(), old);
        assert_eq!(encode(&parse(&old).unwrap()).unwrap(), old);
    }
}
