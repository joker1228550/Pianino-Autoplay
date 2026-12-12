//! Synthetic sheets prepared by the old 3.17.9 and 3.17.8 routines.
//! The keyboard draft, original archive and exported MIDI have separate clocks.
use pianino_assist::majestic::{Key, Layout, Review, Tempo, prepare};
use pianino_midi::{Edit, Project, Song, legacy_export, parse, project_file};
use std::{fs, sync::Arc};

const OWNED: &str = include_str!("../../../fixtures/t08-owned.autoplay");
const UNMARKED: &str = include_str!("../../../fixtures/t08-unmarked.autoplay");

fn layout() -> Layout {
    std::array::from_fn(|pitch| {
        (36..=96).contains(&pitch).then_some(Key {
            code: pitch as u8,
            shift: false,
        })
    })
}

fn review(project: &Project) -> Review {
    let r = prepare(project, &layout(), Tempo::Keep).unwrap();
    assert_eq!(r.report.original, project.song().notes.len());
    assert_eq!(parse(r.midi().unwrap()).unwrap(), r.song);
    r
}

fn attacks(song: &Song) -> Vec<(u64, u64, u8, u8)> {
    song.notes
        .iter()
        .map(|n| (n.start_us, n.end_us, n.pitch, n.velocity))
        .collect()
}

fn no_restoration(project: &Project) {
    let r = review(project);
    assert_eq!((r.report.restored, r.report.added), (0, 0));
    assert_eq!(attacks(&r.song), attacks(project.song()));
    for (i, ids) in r.sources.iter().enumerate() {
        assert_eq!(ids.as_ref(), [i]);
        assert!(!r.generated[i]);
    }
}

#[test]
fn verified_splits_and_touching_manual_notes_share_times_but_never_ownership() {
    let p = Project::open(OWNED.as_bytes()).unwrap();
    let original = p.original().clone();
    let first = review(&p);
    assert_eq!(attacks(&first.song), attacks(&original));
    assert_eq!(first.song.notes.len(), 6);
    let bytes = first.midi().unwrap().to_vec();
    let mut r = first;
    for _ in 0..5 {
        assert_eq!((r.report.restored, r.report.added), (2, 2));
        assert_eq!(r.generated, [false, false, true, false, true, false]);
        for i in [0, 2, 4] {
            assert_eq!(r.sources[i].as_ref(), [0, 2, 4]);
            assert!(Arc::ptr_eq(&r.sources[0], &r.sources[i]));
            assert_eq!(r.sources[i + 1].as_ref(), [i + 1]);
        }
        assert_eq!(r.midi().unwrap(), bytes);
        r = review(&Project::new(r.midi().unwrap()).unwrap());
    }
    assert_eq!(p.bytes(), OWNED.as_bytes());
    assert_eq!(p.song(), &original);
    assert_eq!(p.original(), &original);
    assert!(p.edits().is_empty());
}

#[test]
fn conflicting_layout_shows_original_holds_without_silently_authorizing_export() {
    let p = Project::open(OWNED.as_bytes()).unwrap();
    let mut keys = layout();
    keys[64] = keys[60];
    let r = prepare(&p, &keys, Tempo::AllowSlower).unwrap();
    assert_eq!((r.report.restored, r.report.added), (2, 0));
    assert!(r.report.after.collisions > 0);
    assert!(r.midi().is_err());
    assert_eq!(r.sources[0].as_ref(), [0, 2, 4]);
    assert_eq!(
        attacks(&r.song),
        [
            (0, 7_000_000, 60, 84),
            (0, 2_000_000, 64, 72),
            (2_000_000, 4_000_000, 64, 72),
            (4_000_000, 7_000_000, 64, 73)
        ]
    );
    assert_eq!(p.song().notes[0].end_us, 2_000_000);
}

#[test]
fn faster_playback_reindexes_surviving_segments_before_review_and_export() {
    // The first repeat falls at 1.8 s. The second, at 3.6 s, still leaves
    // a 2.7 s tail. The saved plan retains its original 200 ms reference.
    let mut changed = OWNED.to_owned();
    let key = r#""NormalDelayMs": 200"#;
    let at = changed.rfind(key).unwrap();
    changed.replace_range(at..at + key.len(), r#""NormalDelayMs": 180"#);
    let p = Project::open(changed.as_bytes()).unwrap();
    assert_eq!(p.sheet().unwrap().sustain_removed, 1);
    assert_eq!(p.song().notes.len(), 5);
    let r = review(&p);
    assert_eq!((r.report.restored, r.report.added), (1, 1));
    assert_eq!(r.generated, [false, false, false, true, false]);
    assert_eq!(r.sources[0].as_ref(), [0, 3]);
    assert_eq!(r.sources[3].as_ref(), [0, 3]);
    for i in [1, 2, 4] {
        assert_eq!(r.sources[i].as_ref(), [i]);
    }
    assert_eq!(attacks(&r.song), attacks(p.song()));
    assert_eq!(r.song.notes[3].start_us, 3_600_000);
    assert_eq!(r.song.notes[3].end_us, 6_300_000);
    assert_eq!(
        review(&Project::new(r.midi().unwrap()).unwrap()).midi(),
        r.midi()
    );
    assert_eq!(p.bytes(), changed.as_bytes());
}

#[test]
fn replacing_a_key_cannot_reintroduce_removed_repeats_or_hide_manual_attacks() {
    let changed = OWNED.replace(
        r#""Mappings": []"#,
        r#""Mappings": [{"From":"u","To":"t"}]"#,
    );
    let p = Project::open(changed.as_bytes()).unwrap();
    assert_eq!(p.sheet().unwrap().sustain_removed, 2);
    assert_eq!(p.song().notes.len(), 4);
    let r = review(&p);
    assert_eq!((r.report.restored, r.report.added), (0, 0));
    assert_eq!(r.report.merged, 1);
    assert_eq!(r.sources[0].as_ref(), [0, 1]);
    assert_eq!(r.sources[1].as_ref(), [2]);
    assert_eq!(r.sources[2].as_ref(), [3]);
    assert_eq!(r.generated, [false; 3]);
    assert_eq!(r.song.notes[1].velocity, 72);
    assert_eq!(r.song.notes[2].velocity, 73);
    assert_eq!(p.bytes(), changed.as_bytes());
}

#[test]
fn any_pending_edit_disables_recovery_through_project_save_and_undo_restores_it() {
    let dir = std::env::temp_dir().join(format!("pianino-owned-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    for (i, (text, restored)) in [(OWNED, 2), (UNMARKED, 5)].into_iter().enumerate() {
        let mut p = Project::open(text.as_bytes()).unwrap();
        // Edit an unrelated manual attack in the first file and a subdivision
        // in the second. Both invalidate restoration for the entire draft.
        let id = p.ids()[1];
        p.set(&[(
            id,
            Edit {
                velocity: Some(119),
                ..Edit::default()
            },
        )])
        .unwrap();
        no_restoration(&p);
        let path = dir.join(format!("draft-{i}.pianino"));
        project_file::save(&path, &p, "source.autoplay", None).unwrap();
        let reopened = project_file::load(&path).unwrap().project;
        assert_eq!(reopened.song().notes[1].velocity, 119);
        assert_eq!(reopened.bytes(), text.as_bytes());
        no_restoration(&reopened);
        p.undo().unwrap();
        let pristine = review(&p);
        assert_eq!(pristine.report.restored, restored);
        let path = dir.join(format!("copy-{i}.mid"));
        pristine.save(&path).unwrap();
        assert_eq!(fs::read(path).unwrap(), pristine.midi().unwrap());
        p.redo().unwrap();
        no_restoration(&p);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stale_projection_wrong_span_or_user_change_never_authorize_partial_recovery() {
    for changed in [
        OWNED.replacen(r#""Velocity": 72"#, r#""Velocity": 79"#, 1),
        OWNED.replacen(r#""EndMs": 7000.0"#, r#""EndMs": 6999.0"#, 1),
        UNMARKED.replacen(r#""Velocity": 81"#, r#""Velocity": 82"#, 1),
        UNMARKED.replace(
            r#""KeyboardAdaptationVersion": 1"#,
            r#""KeyboardAdaptationVersion": 0"#,
        ),
    ] {
        let p = Project::open(changed.as_bytes()).unwrap();
        assert!(p.sheet().unwrap().sustain.is_none());
        assert_eq!(p.song().notes.len(), 6);
        no_restoration(&p);
    }
}

#[test]
fn exact_unmarked_3178_result_migrates_once_to_sparse_3179_repeats() {
    let p = Project::open(UNMARKED.as_bytes()).unwrap();
    assert_eq!(legacy_export::encode(&p).unwrap(), UNMARKED.as_bytes());
    assert!(p.sheet().unwrap().sustain.as_ref().unwrap().unmarked);
    let r = review(&p);
    assert_eq!((r.report.restored, r.report.added), (5, 1));
    assert_eq!(r.generated, [false, true]);
    assert_eq!(
        attacks(&r.song),
        [(0, 2_000_000, 60, 81), (2_000_000, 6_000_000, 60, 81)]
    );
    for ids in &r.sources {
        assert_eq!(ids.as_ref(), [0, 1, 2, 3, 4, 5]);
    }
    let again = review(&Project::new(r.midi().unwrap()).unwrap());
    assert_eq!((again.report.restored, again.report.added), (1, 1));
    assert_eq!(again.midi(), r.midi());
    assert_eq!(again.sources[1].as_ref(), [0, 1]);
    assert_eq!(p.song().notes.len(), 6);
    assert_eq!(p.bytes(), UNMARKED.as_bytes());
}

#[test]
fn exporting_a_manual_accent_cannot_create_3178_ownership() {
    let dir = std::env::temp_dir().join(format!("pianino-manual-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let manual = UNMARKED.replacen(r#""Velocity": 81"#, r#""Velocity": 82"#, 1);
    for (i, data) in [
        manual.clone(),
        manual.replace(r#""MajesticSustain": null,"#, ""),
    ]
    .into_iter()
    .enumerate()
    {
        let mut p = Project::open(data.as_bytes()).unwrap();
        assert!(p.sheet().unwrap().sustain.is_none());
        // Equalizing the velocities now reproduces every old segment.
        p.set(&[(
            p.ids()[0],
            Edit {
                velocity: Some(81),
                ..Edit::default()
            },
        )])
        .unwrap();
        no_restoration(&p);
        let path = dir.join(format!("manual-{i}.autoplay"));
        legacy_export::save(&path, &p).unwrap();
        let bytes = fs::read(&path).unwrap();
        let copy = Project::open(&bytes).unwrap();
        assert_eq!(copy.song(), p.song());
        assert_eq!(p.bytes(), data.as_bytes());
        assert_eq!(legacy_export::encode(&copy).unwrap(), bytes);
        no_restoration(&copy);
        let midi = review(&copy);
        no_restoration(&Project::new(midi.midi().unwrap()).unwrap());
        assert_eq!(attacks(&midi.song), attacks(p.song()));
    }
    // 3.1 with independent events can trigger the replay too, but cannot
    // express a verified opt-out. Reject before creating a staging file.
    let older = manual.replace("3.2", "3.1");
    let mut p = Project::open(older.as_bytes()).unwrap();
    p.set(&[(
        p.ids()[0],
        Edit {
            velocity: Some(81),
            ..Edit::default()
        },
    )])
    .unwrap();
    let err = legacy_export::save(&dir.join("unsafe.autoplay"), &p).unwrap_err();
    assert!(err.contains(".pianino"));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    fs::remove_dir_all(dir).unwrap();
}
