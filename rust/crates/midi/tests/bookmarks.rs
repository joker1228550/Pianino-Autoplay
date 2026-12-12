use pianino_midi::{
    Bookmarks, Edit, Project,
    legacy_stream::{Stream, encode_tracks},
    mix::Mixer,
    project_file::{decode, decode_layers, save, save_layers, sha256},
};
use std::{collections::BTreeSet, fs, path::PathBuf};

const OLD: &[u8] = include_bytes!("../../../fixtures/p06-dusk.pianino");
const SHEET: &[u8] = include_bytes!("../../../fixtures/t05-streams.autoplay");

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("pianino-marks-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> PathBuf {
        self.0.join("part.pianino")
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn score(count: u32) -> Project {
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
    bytes.extend((count * 8 + 4).to_be_bytes());
    for i in 0..count {
        let key = 48 + (i % 32) as u8;
        bytes.extend([0, 0x90, key, 77, 12, 0x80, key, 0]);
    }
    bytes.extend([0, 255, 47, 0]);
    Project::new(&bytes).unwrap()
}

#[test]
fn bookmarks_share_the_undo_queue_but_never_rebuild_playback() {
    let mut p = score(17);
    let original = p.clone();
    let rows = BTreeSet::from([16, 0, 7, 8, 15]);
    assert_eq!(p.bookmarks(), &Bookmarks::default());
    assert!(p.set_bookmark(15, Some(&rows)).unwrap());
    assert!(std::ptr::eq(p.song(), original.song()));
    assert!(original.bookmarks().is_empty());
    assert_eq!(p.bookmarks().count(15), 5);
    assert!(p.bookmarks().rows(15).eq([0, 7, 8, 15, 16]));
    assert!(p.export_warning().is_some());
    let first = p.ids()[0];
    let hidden = p.ids()[7];
    p.set(&[
        (
            first,
            Edit {
                offset: 300,
                ..Edit::default()
            },
        ),
        (
            hidden,
            Edit {
                excluded: true,
                ..Edit::default()
            },
        ),
    ])
    .unwrap();
    assert_eq!(p.info(first).unwrap().index, Some(15));
    assert_eq!(p.info(hidden).unwrap().index, None);
    let edited = p.clone();
    assert!(p.set_bookmark(15, Some(&BTreeSet::from([7]))).unwrap());
    assert!(p.set_bookmark(15, None).unwrap());
    assert!(p.bookmarks().is_empty());
    p.undo().unwrap();
    assert!(p.bookmarks().rows(15).eq([7]));
    p.undo().unwrap();
    assert_eq!(p.bookmarks(), edited.bookmarks());
    assert!(std::ptr::eq(p.song(), edited.song()));
    p.undo().unwrap();
    assert_eq!(p.song(), original.song());
    assert_eq!(p.bookmarks().count(15), 5);
    p.undo().unwrap();
    assert!(p.bookmarks().is_empty() && !p.can_undo());
    for _ in 0..4 {
        assert!(p.redo().unwrap());
    }
    assert_eq!(p.song(), edited.song());
    assert!(p.bookmarks().is_empty());
    p.undo().unwrap();
    assert!(p.reset().unwrap());
    assert_eq!(p.song(), original.song());
    assert!(p.bookmarks().rows(15).eq([7]));
    assert!(!p.can_redo());
    assert!(!p.reset().unwrap());
}

#[test]
fn invalid_or_identical_changes_preserve_the_revision_and_redo() {
    let mut p = score(3);
    let rows = BTreeSet::from([1]);
    p.set_bookmark(0, Some(&rows)).unwrap();
    p.set_bookmark(0, None).unwrap();
    p.undo().unwrap();
    let before = p.clone();
    assert!(!p.set_bookmark(0, Some(&rows)).unwrap());
    assert!(!p.set_bookmark(1, None).unwrap());
    assert!(p.set_bookmark(16, None).is_err());
    assert!(p.set_bookmark(usize::MAX, Some(&rows)).is_err());
    assert!(p.set_bookmark(0, Some(&BTreeSet::new())).is_err());
    assert!(p.set_bookmark(0, Some(&BTreeSet::from([1, 3]))).is_err());
    assert_eq!(p.bookmarks().count(16), 0);
    assert_eq!(p.bookmarks().rows(usize::MAX).next(), None);
    assert_eq!(p.bookmarks(), before.bookmarks());
    assert_eq!(p.revision(), before.revision());
    assert!(p.redo().unwrap() && p.bookmarks().is_empty());
}

#[test]
fn all_sixteen_slots_round_trip_and_removing_them_restores_legacy_bytes() {
    let dir = Temp::new("old");
    let path = dir.path();
    let old = decode(OLD).unwrap();
    let mut p = old.project;
    let mut token = save(&path, &p, &old.name, None).unwrap();
    assert_eq!(fs::read(&path).unwrap(), OLD);
    for mixed in [false, true] {
        if mixed {
            let mut m = Mixer::default();
            m.current.light = true;
            p.set_mix(m).unwrap();
            token = save(&path, &p, &old.name, Some(token)).unwrap();
        }
        let baseline = fs::read(&path).unwrap();
        assert_eq!(
            &baseline[..8],
            if mixed { b"PNPROJ02" } else { b"PNPROJ01" }
        );
        let mut other = p.clone();
        let rows = |slot: usize| BTreeSet::from([slot % p.ids().len(), p.ids().len() - 1]);
        for slot in (0..16).rev() {
            other.set_bookmark(slot, Some(&rows(slot))).unwrap();
        }
        for slot in 0..16 {
            p.set_bookmark(slot, Some(&other.bookmarks().rows(slot).collect()))
                .unwrap();
        }
        token = save(&path, &p, &old.name, Some(token)).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(&bytes[..8], b"PNPROJ04");
        assert_eq!(
            bytes.len() - baseline.len(),
            10 + 16 * p.ids().len().div_ceil(8)
        );
        assert_eq!(save(&path, &other, &old.name, Some(token)).unwrap(), token);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let mut q = decode(&bytes).unwrap().project;
        assert_eq!(q.bookmarks(), p.bookmarks());
        assert_eq!(q.bookmarks().len(), 16);
        assert_eq!(q.mix(), p.mix());
        assert_eq!(q.song(), p.song());
        assert!(!q.can_undo() && !q.can_redo());
        for slot in 0..16 {
            q.set_bookmark(slot, None).unwrap();
        }
        token = save(&path, &q, &old.name, Some(token)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), baseline);
        p = q;
    }
}

#[test]
fn independent_keyboard_and_stream_bookmarks_survive_active_layer_changes() {
    let dir = Temp::new("layers");
    let path = dir.path();
    let mut root = Project::open(SHEET).unwrap();
    let stream = |s| Project::new(&encode_tracks(&root, s).unwrap()).unwrap();
    let mut a = stream(Stream::MidiEvents);
    let mut b = stream(Stream::SourceData);
    let mut mix = Mixer::default();
    mix.current.light = true;
    b.set_mix(mix).unwrap();
    let mut token = save_layers(&path, &root, [Some(&a), Some(&b)], 0, "song", None).unwrap();
    let baseline = fs::read(&path).unwrap();
    for (i, p) in [&mut root, &mut a, &mut b].into_iter().enumerate() {
        p.set_bookmark(4, Some(&BTreeSet::from([i]))).unwrap();
    }
    for active in [1, 2, 0] {
        token = save_layers(
            &path,
            &root,
            [Some(&a), Some(&b)],
            active,
            "song",
            Some(token),
        )
        .unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"PNPROJ03"));
        let (loaded, [x, y], index) = decode_layers(&bytes).unwrap();
        assert_eq!(index, active);
        assert_eq!(loaded.revision, token);
        let actual = [loaded.project, x.unwrap(), y.unwrap()];
        for (after, before) in actual.iter().zip([&root, &a, &b]) {
            assert_eq!(after.bookmarks(), before.bookmarks());
            assert_eq!(after.mix(), before.mix());
            assert_eq!(after.song(), before.song());
            assert_eq!(after.bytes(), before.bytes());
        }
    }
    for p in [&mut root, &mut a, &mut b] {
        p.set_bookmark(4, None).unwrap();
    }
    save_layers(&path, &root, [Some(&a), Some(&b)], 0, "song", Some(token)).unwrap();
    assert_eq!(fs::read(path).unwrap(), baseline);
}

#[test]
fn reject_invalid_masks_and_noncanonical_lengths_even_after_rehashing() {
    let dir = Temp::new("corruption");
    let path = dir.path();
    let mut p = score(17);
    p.set_bookmark(15, Some(&BTreeSet::from([0, 7, 8, 16])))
        .unwrap();
    save(&path, &p, "test", None).unwrap();
    let bytes = fs::read(path).unwrap();
    let suffix = bytes.len() - 32 - 13;
    let tail = &bytes[suffix..bytes.len() - 32];
    assert_eq!(tail, [0, 0, 0, 0, 17, 0, 0, 0, 0, 128, 129, 1, 1]);
    let check = |bad: &[u8]| {
        let mut data = bytes[..suffix].to_vec();
        data.extend(bad);
        data.extend(sha256(&data));
        assert!(decode(&data).is_err());
    };
    for end in 0..tail.len() {
        check(&tail[..end]);
    }
    for (i, b) in [(0, 1), (3, 255), (4, 18), (7, 255), (8, 1), (9, 0), (12, 2)] {
        let mut bad = tail.to_vec();
        bad[i] = b;
        check(&bad);
    }
    let mut bad = tail.to_vec();
    bad[10..].fill(0);
    check(&bad);
    let mut bad = tail.to_vec();
    bad.push(0);
    check(&bad);
    let mut bad = bytes.clone();
    bad[suffix + 10] ^= 1;
    assert!(decode(&bad).is_err());
}
