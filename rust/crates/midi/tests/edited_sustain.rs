use pianino_midi::{
    Edit, Project,
    legacy::SustainSpan,
    legacy_export::{encode, save},
};

const OWNED: &str = include_str!("../../../fixtures/t08-owned.autoplay");
const UNMARKED: &str = include_str!("../../../fixtures/t08-unmarked.autoplay");
const HASH: &str = "08c6d356e7424888f2c883a7991d29704628ca13596db8923736bfcf652769cb";

fn edit(data: &str, i: usize, edit: Edit) -> Project {
    let mut p = Project::open(data.as_bytes()).unwrap();
    assert_eq!(encode(&p).unwrap(), data.as_bytes());
    p.set(&[(p.ids()[i], edit)]).unwrap();
    p
}

fn velocity(v: u8) -> Edit {
    Edit {
        velocity: Some(v),
        ..Edit::default()
    }
}

fn reopen(p: &Project) -> Project {
    let bytes = encode(p).unwrap();
    let next = Project::open(&bytes).unwrap();
    // Release ordinals are regenerated when a segment is excluded.
    // Check every stored voice in its actual playback order instead.
    let voices = |p: &Project| {
        p.song()
            .notes
            .iter()
            .map(|n| (n.start_us, n.end_us, n.pitch, n.velocity))
            .collect::<Vec<_>>()
    };
    assert_eq!(voices(p), voices(&next));
    assert_eq!(p.song().duration_us, next.song().duration_us);
    assert_eq!(p.sheet().unwrap().events, next.sheet().unwrap().events);
    assert_eq!(encode(p).unwrap(), bytes);
    assert_eq!(encode(&next).unwrap(), bytes);
    assert!(!next.sheet().unwrap().sustain_invalid);
    next
}

fn groups(p: &Project) -> &[SustainSpan] {
    let plan = p.sheet().unwrap().sustain.as_ref().unwrap();
    assert!(!plan.unmarked);
    &plan.spans
}

#[test]
fn edited_manual_voice_retains_the_original_owned_group() {
    let mut p = edit(OWNED, 1, velocity(33));
    let next = reopen(&p);
    assert_eq!(
        groups(&next),
        [SustainSpan {
            first: 0,
            repeats: vec![2, 4]
        }]
    );
    assert_eq!(next.song().notes[1].velocity, 33);
    assert!(!std::str::from_utf8(next.bytes()).unwrap().contains(HASH));
    assert_eq!(p.bytes(), OWNED.as_bytes());
    p.undo().unwrap();
    assert_eq!(encode(&p).unwrap(), OWNED.as_bytes());
    p.redo().unwrap();
    assert_eq!(encode(&p).unwrap(), next.bytes());
}

#[test]
fn deletion_and_reordering_update_the_verified_segment_indices() {
    let p = edit(
        OWNED,
        1,
        Edit {
            excluded: true,
            ..Edit::default()
        },
    );
    assert_eq!(
        groups(&reopen(&p)),
        [SustainSpan {
            first: 0,
            repeats: vec![1, 3]
        }]
    );
    let moved = edit(
        OWNED,
        1,
        Edit {
            offset: 125_000,
            ..Edit::default()
        },
    );
    assert_eq!(
        groups(&reopen(&moved)),
        [SustainSpan {
            first: 0,
            repeats: vec![1, 4]
        }]
    );
}

#[test]
fn editing_a_segment_makes_its_entire_span_manual_even_for_an_explicit_equal_value() {
    for i in [0, 2, 4] {
        for change in [
            velocity(84),
            velocity(99),
            Edit {
                excluded: true,
                ..Edit::default()
            },
        ] {
            let p = edit(OWNED, i, change);
            let copy = reopen(&p);
            assert!(groups(&copy).is_empty());
            let mut second = edit(std::str::from_utf8(copy.bytes()).unwrap(), 0, velocity(22));
            assert!(groups(&reopen(&second)).is_empty());
            second.undo().unwrap();
            assert_eq!(encode(&second).unwrap(), copy.bytes());
        }
    }
}

#[test]
fn moved_attack_on_same_key_prevents_joining_over_the_authored_attack() {
    let p = edit(
        OWNED,
        1,
        Edit {
            transpose: -4,
            offset: 62_500,
            ..Edit::default()
        },
    );
    let result = reopen(&p);
    assert!(groups(&result).is_empty());
    assert_eq!(result.song().notes[1].pitch, 60);
    assert_eq!(result.song().notes[1].start_us, 1_250_000);
}

#[test]
fn only_the_edited_group_is_dropped() {
    // The digest for two sustained voices is from 3.18.7 Build with
    // simultaneous 7 s C4/E4 and attacks at 2 s and 4 s.
    let two = OWNED
        .replace(
            HASH,
            "bb8da0ccb751abebba6d429dc5097207d878e7ade3aa840ef5247ee00fdb2133",
        )
        .replace("\"Velocity\": 73", "\"Velocity\": 72")
        .replace(
            "\"Spans\": [",
            r#""Spans": [{"Pitch":64,"StartMs":0,"EndMs":7000,"RepeatsMs":[2000,4000]},"#,
        );
    let p = edit(&two, 2, velocity(35));
    assert_eq!(groups(&p).len(), 2);
    let output = reopen(&p);
    assert_eq!(
        groups(&output),
        [SustainSpan {
            first: 1,
            repeats: vec![3, 5]
        }]
    );
    assert_eq!(output.song().notes[2].velocity, 35);
}

#[test]
fn preserve_unknown_plan_and_span_extensions_or_refuse_the_loss() {
    let extra = r#""Extension":{"ProjectionSha256":7,"Spans":[true,null,1.000]}"#;
    let raw = OWNED
        .replace("\"Version\": 1,", &format!("\"Version\": 1,{extra},"))
        .replace("\"Pitch\": 60,", &format!("\"Pitch\": 60,{extra},"));
    let output = reopen(&edit(&raw, 1, velocity(48)));
    assert_eq!(
        std::str::from_utf8(output.bytes())
            .unwrap()
            .matches(extra)
            .count(),
        2
    );
    assert!(
        encode(&edit(&raw, 2, velocity(48)))
            .unwrap_err()
            .contains(".pianino")
    );
}

#[test]
fn refuse_to_reseal_stale_mappings_boundaries_or_a_corrupted_projection() {
    let dir = std::env::temp_dir().join(format!("pianino-sustain-export-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("copy.edited.autoplay");
    for data in [
        OWNED.replace("df3f6198", "1f3f6198"),
        OWNED.replace("08c6d356", "18c6d356"),
        OWNED.replace("\"EndMs\": 7000.0", "\"EndMs\": 6999.0"),
        OWNED.replacen("\"NormalDelayMs\": 200", "\"NormalDelayMs\": 250", 1),
        OWNED.replace("\"Velocity\": 73", "\"Velocity\": 39"),
        OWNED.replace("3.2", "3.1"),
    ] {
        let p = edit(&data, 1, velocity(99));
        assert!(save(&path, &p).unwrap_err().contains(".pianino"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        assert_eq!(p.bytes(), data.as_bytes());
    }
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn restoring_the_old_velocity_cannot_reactivate_a_stale_map() {
    let altered = OWNED.replacen("\"Velocity\": 84", "\"Velocity\": 91", 1);
    let p = edit(&altered, 0, velocity(84));
    assert!(p.sheet().unwrap().sustain_invalid);
    assert_eq!(p.song().notes[0].velocity, 84);
    assert!(encode(&p).unwrap_err().contains(".pianino"));
}

#[test]
fn ambiguous_duplicate_attack_cannot_claim_another_voice() {
    let p = edit(
        OWNED,
        1,
        Edit {
            transpose: -4,
            ..Edit::default()
        },
    );
    // The new note lands at an identical source pitch and onset, making
    // the old codec's lookup ambiguous even with an empty ownership map.
    assert!(encode(&p).unwrap_err().contains(".pianino"));
    let changed_clock = OWNED.replace(
        "\"NormalDelayMs\": 200,\n  \"FastDelayMs\"",
        "\"NormalDelayMs\": 100,\n  \"FastDelayMs\"",
    );
    let p = edit(&changed_clock, 1, velocity(44));
    assert_eq!(p.sheet().unwrap().sustain_removed, 2);
    assert!(encode(&p).unwrap_err().contains(".pianino"));
}

#[test]
fn escaped_marker_names_and_utf16_remain_readable() {
    let s = OWNED
        .replace("MajesticSustain", "MajesticSusta\\u0069n")
        .replace("ProjectionSha256", "Project\\u0069onSha256")
        .replace("Spans", "Sp\\u0061ns")
        .replace('\n', "\r\n");
    let mut bytes = vec![0xff, 0xfe];
    bytes.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
    let mut p = Project::open(&bytes).unwrap();
    p.set(&[(p.ids()[3], velocity(90))]).unwrap();
    let copy = reopen(&p);
    assert_eq!(groups(&copy), groups(&p));
    assert_eq!(copy.bytes()[..2], [0xff, 0xfe]);
    assert_eq!(copy.song().notes[3].velocity, 90);
}

#[test]
fn manual_3178_segments_keep_their_identity_with_escaped_keys_and_mappings() {
    let text = UNMARKED
        .replace("MajesticSustain", r#"MajesticSusta\u0069n"#)
        .replace(
            r#""Mappings": []"#,
            r#""Mappings": [{"From":"t","To":"u"}]"#,
        )
        .replace(
            r#""Format": "3.2""#,
            r#""Format": "3.2","Extra":{"MajesticSustain":null}"#,
        );
    let mut bytes = vec![0xff, 0xfe];
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    let mut p = Project::open(&bytes).unwrap();
    assert!(p.sheet().unwrap().sustain.as_ref().unwrap().unmarked);
    let id = p.ids()[3];
    p.set(&[(id, velocity(81))]).unwrap();
    let mut copy = reopen(&p);
    assert_eq!(copy.bytes()[..2], [0xff, 0xfe]);
    assert!(groups(&copy).is_empty());
    assert_eq!(copy.song().notes[3].pitch, 64);
    // The next export validates both digests against the stored raw keys.
    copy.set(&[(id, velocity(85))]).unwrap();
    assert!(groups(&reopen(&copy)).is_empty());
    p.undo().unwrap();
    assert_eq!(encode(&p).unwrap(), bytes);
    let ordinary = edit(UNMARKED, 3, velocity(82));
    assert!(reopen(&ordinary).sheet().unwrap().sustain.is_none());
}
