use pianino_midi::{Edit, MAX_NOTES, NoteId, Project, parse};

fn smf(tracks: &[&[u8]]) -> Vec<u8> {
    let mut bytes = b"MThd\0\0\0\x06".to_vec();
    bytes.extend(u16::from(tracks.len() > 1).to_be_bytes());
    bytes.extend((tracks.len() as u16).to_be_bytes());
    bytes.extend(480u16.to_be_bytes());
    for track in tracks {
        bytes.extend(b"MTrk");
        bytes.extend((track.len() as u32 + 4).to_be_bytes());
        bytes.extend(*track);
        bytes.extend([0, 0xff, 0x2f, 0]);
    }
    bytes
}

fn fixture() -> Vec<u8> {
    let lead = [
        0, 0xff, 0x58, 4, 4, 2, 24, 8, // 4/4
        0, 0xff, 0x51, 3, 7, 0xa1, 0x20, // 120 BPM
        0x83, 0x60, 0xff, 0x51, 3, 10, 0x2c, 0x2b, // tick 480, 90 BPM
        30, 0x90, 60, 90, 120, 0x80, 60, 40, // tick 510 to 630
        0x82, 0x4a, 0x90, 64, 80, 120, 0x80, 64, 20, // tick 960 to 1080
    ];
    let doubling = [
        0, 0xff, 0x21, 1, 3, // port
        0, 0xb1, 7, 100, // volume controller
        0x83, 0x7e, 0x91, 60, 72, // tick 510
        0x81, 0x34, 0x81, 60, 35, // tick 690
    ];
    smf(&[&lead, &doubling])
}

fn id(track: u16, ordinal: u32) -> NoteId {
    NoteId { track, ordinal }
}

fn excluded() -> Edit {
    Edit {
        excluded: true,
        ..Edit::default()
    }
}

#[test]
fn t25_follow_merged_attack_to_each_source_and_back() {
    let bytes = fixture();
    let mut p = Project::new(&bytes).unwrap();
    let (a, b, c) = (id(0, 3), id(1, 2), id(0, 5));
    assert_eq!(p.ids(), [a, b, c]);
    assert_eq!(p.sources(0), [a, b]);
    assert_eq!(p.sources(1), [a, b]);
    assert_eq!(p.original(), &parse(&bytes).unwrap());
    assert_eq!(
        p.original().tempo_map.changes().collect::<Vec<_>>(),
        [(0, 500_000), (480, 666_667)]
    );
    let up = Edit {
        transpose: 12,
        ..Edit::default()
    };
    p.set(&[(a, up), (b, up), (c, excluded())]).unwrap();
    for (i, source) in p.sources(0).iter().copied().enumerate() {
        let info = p.info(source).unwrap();
        assert_eq!(info.index, Some(i));
        assert_eq!(p.id_at(i), Some(source));
        assert_eq!(p.sources(i), [a, b]);
        assert_eq!(info.release, id(source.track, source.ordinal + 1));
        let original = &p.original().notes[info.original];
        assert_eq!(
            (original.pitch, original.start_tick, original.start_us),
            (60, 510, 541_666)
        );
        assert_eq!(
            (original.track, original.channel, original.port),
            [(0, 0, 0), (1, 1, 3)][i]
        );
        assert_eq!((info.bar, info.beat), (Some(1), Some(2)));
        assert_eq!(info.edited, p.song().notes[i]);
        assert_eq!(info.edited.pitch, 72);
        assert!(!info.overlap && info.reason.is_none());
    }
    assert_eq!(p.sources(0), [a, b]);
    assert_eq!(p.song().notes.len(), 2);
    assert_eq!(p.info(c).unwrap().index, None);
    assert!(p.info(c).unwrap().reason.unwrap().contains("Исключено"));
    assert!(p.sources(2).is_empty());
    let (attack, release) = p.event_bytes(b).unwrap();
    assert_eq!(attack, [0x83, 0x7e, 0x91, 60, 72]);
    assert_eq!(release, [0x81, 0x34, 0x81, 60, 35]);
    assert_eq!(p.bytes(), bytes);
    // Splitting the unison changes both reverse links in the next revision.
    p.set(&[(b, Edit::default())]).unwrap();
    assert_eq!(p.sources(0), [a]);
    assert_eq!(p.sources(1), [b]);
    assert!(p.undo().unwrap());
    assert_eq!(p.sources(1), [a, b]);
    if let Some(path) = std::env::var_os("PIANINO_EDIT_FIXTURE") {
        std::fs::write(path, bytes).unwrap();
    }
    if let Some(path) = std::env::var_os("PIANINO_EDIT_REPORT") {
        use std::fmt::Write;
        let mut csv = String::from(
            "track0,on_ordinal0,off_ordinal0,channel0,port0,pitch,tick,bar,beat,start_us,edited_pitch,source_count,reason\n",
        );
        for &source in p.ids() {
            let x = p.info(source).unwrap();
            let n = &p.original().notes[x.original];
            let count = x.index.map_or(0, |i| p.sources(i).len());
            writeln!(
                csv,
                "{},{},{},{},{},{},{},{},{},{},{},{},{}",
                source.track,
                source.ordinal,
                x.release.ordinal,
                n.channel,
                n.port,
                n.pitch,
                n.start_tick,
                x.bar.unwrap(),
                x.beat.unwrap(),
                n.start_us,
                x.edited.pitch,
                count,
                x.reason.unwrap_or("")
            )
            .unwrap();
        }
        std::fs::write(path, csv).unwrap();
    }
}

#[test]
fn t32_non_accumulating_snap_batch_undo_and_restore() {
    let bytes = fixture();
    let mut p = Project::new(&bytes).unwrap();
    let playing = p.clone();
    let (a, b, c) = (p.ids()[0], p.ids()[1], p.ids()[2]);
    for (strength, tick) in [(0, 510), (50, 495), (100, 480)] {
        let snap = Edit {
            grid: 120,
            strength,
            ..Edit::default()
        };
        assert!(p.set(&[(a, snap)]).unwrap());
        assert!(!p.set(&[(a, snap)]).unwrap());
        assert_eq!(p.info(a).unwrap().edited.start_tick, tick);
    }
    assert_eq!(p.revision(), 3);
    let change = Edit {
        offset: 50,
        length: Some(600),
        velocity: Some(111),
        ..p.edit(a)
    };
    let before = p.clone();
    assert!(p.set(&[(a, change), (c, excluded())]).unwrap());
    assert_eq!((p.id_at(0), p.id_at(1)), (Some(b), Some(a)));
    let n = &p.song().notes[1];
    assert_eq!((n.start_tick, n.end_tick), (530, 1130));
    assert_eq!((n.start_us, n.end_us), (569_444, 1_402_778));
    assert_eq!(p.song().duration_ticks, 1130);
    assert_eq!((n.velocity, n.release_velocity), (111, 40));
    assert_eq!(p.info(c).unwrap().index, None);
    assert!(p.info(a).unwrap().overlap && p.info(b).unwrap().overlap);
    assert!(p.export_warning().is_some());
    let saved = p.clone();
    assert!(p.undo().unwrap());
    assert_eq!(p.song(), before.song());
    assert_eq!(p.edits(), before.edits());
    assert!(p.redo().unwrap());
    assert_eq!(p.song(), saved.song());
    assert_eq!(playing.song(), p.original());
    assert!(playing.edits().is_empty());
    let mut reopened = Project::restore(&bytes, p.edits().clone()).unwrap();
    assert_eq!(reopened.song(), p.song());
    assert_eq!(reopened.ids(), p.ids());
    for &id in p.ids() {
        assert_eq!(reopened.info(id), p.info(id));
    }
    assert!(!reopened.can_undo());
    assert!(reopened.reset().unwrap());
    assert!(!reopened.reset().unwrap());
    assert_eq!(reopened.bytes(), bytes);
    assert_eq!(reopened.song(), playing.song());
    assert!(reopened.edits().is_empty());
    assert!(reopened.undo().unwrap());
    assert_eq!(reopened.song(), saved.song());
}

#[test]
fn snap_earlier_on_grid_and_fraction_ties_or_leave_free() {
    let snap = Edit {
        grid: 120,
        strength: 100,
        ..Edit::default()
    };
    assert_eq!(snap.position(540), Ok(480));
    assert_eq!(snap.position(541), Ok(600));
    let half = Edit {
        strength: 50,
        ..snap
    };
    assert_eq!(half.position(509), Ok(494));
    assert_eq!(half.position(551), Ok(575));
    let free = Edit {
        free: true,
        offset: 7,
        ..snap
    };
    assert_eq!(free.position(510), Ok(517));
    assert_eq!(snap.position(0), Ok(0));
}

#[test]
fn reject_invalid_batch_and_snapshot_without_changing_history() {
    let bytes = fixture();
    let mut p = Project::new(&bytes).unwrap();
    let (a, b) = (p.ids()[0], p.ids()[1]);
    assert!(p.set(&[(a, excluded())]).unwrap());
    assert!(p.undo().unwrap());
    let revision = p.revision();
    let d = Edit::default();
    for bad in [
        Edit {
            velocity: Some(0),
            ..d
        },
        Edit {
            velocity: Some(128),
            ..d
        },
        Edit {
            length: Some(0),
            ..d
        },
        Edit {
            length: Some(u64::MAX),
            ..d
        },
        Edit {
            grid: 10,
            strength: 101,
            ..d
        },
        Edit { strength: 1, ..d },
        Edit { transpose: 37, ..d },
        Edit { offset: -511, ..d },
        Edit {
            offset: i64::MAX,
            ..d
        },
    ] {
        assert!(p.set(&[(a, excluded()), (b, bad)]).is_err());
        assert!(Project::restore(&bytes, [(b, bad)].into()).is_err());
    }
    assert!(p.set(&[(a, d), (a, excluded())]).is_err());
    let unknown = id(0, 2); // tempo event
    assert!(p.set(&[(unknown, excluded())]).is_err());
    assert!(Project::restore(&bytes, [(unknown, excluded())].into()).is_err());
    assert!(Project::restore(&bytes, [(a, d)].into()).is_err());
    assert_eq!(p.revision(), revision);
    assert_eq!(p.song(), p.original());
    assert!(p.edits().is_empty() && p.can_redo() && !p.can_undo());
    assert!(p.set(&[(b, excluded())]).unwrap());
    assert!(!p.can_redo());
    let mut low = Project::new(&smf(&[&[0, 0x90, 5, 60, 20, 5, 0]])).unwrap();
    assert!(
        low.set(&[(
            id(0, 0),
            Edit {
                transpose: -12,
                ..d
            }
        )])
        .is_err()
    );
}

#[test]
fn running_status_cross_track_release_percussion_and_absent_meter() {
    let bytes = smf(&[
        &[0, 0x90, 60, 60, 0, 62, 70, 10, 62, 0],
        &[0, 0x99, 60, 80, 10, 60, 0, 20, 0x80, 60, 10],
    ]);
    let p = Project::new(&bytes).unwrap();
    assert_eq!(p.original(), p.song());
    assert_eq!(p.info(id(0, 0)).unwrap().release, id(1, 2));
    let second = p.info(id(0, 1)).unwrap();
    assert_eq!((second.bar, second.beat), (None, None));
    let (on, off) = p.event_bytes(id(0, 1)).unwrap();
    assert_eq!(on, [0, 62, 70]);
    assert_eq!(off, [10, 62, 0]);
    assert_eq!(p.sources(0), [id(0, 0)]);
    assert!(p.sources(2).is_empty());
    assert!(
        p.info(id(1, 0))
            .unwrap()
            .reason
            .unwrap()
            .contains("Ударные")
    );
}

#[test]
fn overlapping_unisons_conflict_only_with_distinct_attacks_before_release() {
    let bytes = smf(&[&[
        0, 0x90, 60, 70, 0, 60, 80, 10, 60, 0, 10, 60, 90, 10, 60, 0, 10, 60, 0, 0, 60, 75, 1, 60,
        0,
    ]]);
    let p = Project::new(&bytes).unwrap();
    let flags: Vec<_> = p
        .ids()
        .iter()
        .map(|&i| p.info(i).unwrap().overlap)
        .collect();
    assert_eq!(flags, [true, true, true, false]);
    assert_eq!(p.sources(1), &p.ids()[..2]);
}

#[test]
fn recalculate_and_undo_large_selections() {
    use std::time::Instant;
    let counts: &[usize] = if std::env::var_os("PIANINO_EDIT_BENCH").is_some() {
        &[1000, 10_000, 100_000, MAX_NOTES]
    } else {
        &[1000]
    };
    for &count in counts {
        let bytes = smf(&[&[31, 0x90, 60, 90, 29, 0x80, 60, 20].repeat(count)]);
        let start = Instant::now();
        let mut p = Project::new(&bytes).unwrap();
        let import = start.elapsed();
        let edit = Edit {
            grid: 60,
            strength: 50,
            length: Some(30),
            ..Edit::default()
        };
        let updates: Vec<_> = p.ids().iter().map(|&i| (i, edit)).collect();
        let start = Instant::now();
        p.set(&updates).unwrap();
        let update = start.elapsed();
        assert_eq!(p.song().notes[count - 1].start_tick, count as u64 * 60 - 15);
        let start = Instant::now();
        p.undo().unwrap();
        let undo = start.elapsed();
        assert_eq!(p.song(), p.original());
        eprintln!(
            "notes={count} import_us={} set_us={} undo_us={}",
            import.as_micros(),
            update.as_micros(),
            undo.as_micros()
        );
    }
}

#[test]
fn meter_change_cuts_the_bar_and_source_coordinates_survive_moving_to_another_bar() {
    let bytes = smf(&[&[
        0, 0xff, 0x58, 4, 4, 2, 24, 8, // 4/4
        0x83, 0x60, 0xff, 0x58, 4, 3, 3, 12, 8, // 3/8 begins on tick 480
        0x81, 0x70, 0x90, 60, 80, 120, 60, 0, // tick 720
    ]]);
    let mut p = Project::new(&bytes).unwrap();
    let a = p.ids()[0];
    let clock = &p.original().tempo_map;
    assert_eq!(clock.bar_beat(479), Some((1, 1)));
    assert_eq!(clock.bar_beat(480), Some((2, 1)));
    assert_eq!(clock.bar_beat(1199), Some((2, 3)));
    assert_eq!(clock.bar_beat(1200), Some((3, 1)));
    assert_eq!(clock.bar_beat(u64::MAX), None);
    let moved = Edit {
        offset: 480,
        ..Edit::default()
    };
    p.set(&[(a, moved)]).unwrap();
    let info = p.info(a).unwrap();
    assert_eq!((info.bar, info.beat), (Some(2), Some(2)));
    assert_eq!(
        p.song().tempo_map.bar_beat(info.edited.start_tick),
        Some((3, 1))
    );
}

#[test]
fn zero_length_original_is_traceable_and_repairable() {
    let bytes = smf(&[&[0, 0x90, 60, 80, 0, 60, 0]]);
    let mut p = Project::new(&bytes).unwrap();
    let a = p.ids()[0];
    assert!(p.song().notes.is_empty());
    assert_eq!(p.original().notes.len(), 1);
    assert!(p.info(a).unwrap().reason.unwrap().contains("Нулевая"));
    let mut e = Edit {
        velocity: Some(70),
        ..Edit::default()
    };
    assert!(p.set(&[(a, e)]).is_err());
    e.length = Some(120);
    p.set(&[(a, e)]).unwrap();
    assert_eq!(p.song().notes[0].end_tick, 120);
    assert_eq!(p.sources(0), [a]);
    assert!(p.reset().unwrap());
    assert!(p.song().notes.is_empty());
    assert_eq!(p.bytes(), bytes);
}

#[test]
fn bounded_history_never_splits_a_batch() {
    let mut p = Project::new(&fixture()).unwrap();
    let (a, b) = (p.ids()[0], p.ids()[1]);
    for offset in 1..=258 {
        let edit = Edit {
            offset,
            ..Edit::default()
        };
        p.set(&[(a, edit), (b, edit)]).unwrap();
    }
    for _ in 0..256 {
        assert!(p.undo().unwrap());
    }
    assert!(!p.undo().unwrap());
    assert_eq!(p.edit(a).offset, 2);
    assert_eq!(p.edit(b), p.edit(a));
    for _ in 0..256 {
        assert!(p.redo().unwrap());
    }
    assert!(!p.redo().unwrap());
    assert_eq!(p.edit(a).offset, 258);
    assert_eq!(p.edit(b), p.edit(a));
}

#[test]
fn editor_admission_retains_excluded_notes_and_requires_usable_boundaries() {
    let empty = Project::new(&smf(&[&[]])).unwrap();
    assert!(!empty.has_editable_notes());

    let bytes = smf(&[&[0, 0x90, 60, 80, 0, 0x80, 60, 0]]);
    let mut project = Project::new(&bytes).unwrap();
    let id = project.ids()[0];
    assert!(!project.has_editable_notes());
    project.set(&[(id, excluded())]).unwrap();
    assert!(!project.has_editable_notes());

    // An explicit repair belongs to the edit layer, not to the archive.
    project
        .set(&[(
            id,
            Edit {
                length: Some(120),
                excluded: true,
                ..Edit::default()
            },
        )])
        .unwrap();
    assert!(project.has_editable_notes());
    assert!(project.song().notes.is_empty());
    assert_eq!(project.original().notes[0].end_tick, 0);
    assert_eq!(project.bytes(), bytes);
    assert!(project.undo().unwrap());
    assert!(!project.has_editable_notes());
    assert!(project.redo().unwrap());
    assert!(project.has_editable_notes());
}
