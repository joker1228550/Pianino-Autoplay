use super::*;
use crate::{
    bundle::{manifest::disk, zip},
    catalog_destination::mapping,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicUsize,
};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";
const C: &str = "cccccccccccccccccccccccccccccccc";
const D: &str = "dddddddddddddddddddddddddddddddd";
const ACTIVE: &[u8] = include_bytes!("../../../../fixtures/t08-tail.autoplay");
const REMOVED: &[u8] = include_bytes!("../../../../fixtures/t05-streams.autoplay");

fn entry(id: &str, tag: &str, favorite: bool) -> String {
    format!(
        r#"{{"Id":"{id}","FileName":"{id}.autoplay","Title":"Архивная {id}","ContentHash":"{}","Source":"Z:/never-follow/private.mid","IsFavourite":{favorite},"CheckedInStudio":true,"Tags":["{tag}"]}}"#,
        receipt::hex(&sha256(b"original MIDI, not serialized autoplay"))
    )
}

fn removed(id: &str, tag: &str) -> String {
    format!(
        r#"{{"Entry":{},"Position":7,"BatchId":"{D}","RemovedAtUtc":"\/Date(1794896701069)\/","BeforeId":"unresolved hint","AfterId":""}}"#,
        entry(id, tag, true)
    )
}

fn preserved(skip: bool, bad_tag: bool) -> Vec<u8> {
    let index = format!(r#"{{"Version":1,"LegacyImported":true,"Repeat":"All","Shuffle":true,"Entries":[{}],"Trash":[{}],"ExtendedTrash3130":[{}]}}"#,
        entry(A, "Активная", false), removed(B, "Легаси"), removed(C, if bad_tag { "tag,comma" } else { "Легаси" })).into_bytes();
    let workspace = format!(r#"{{"Version":1,"Collections":[],"Queue":["{B}","{D}"],"QueueAtEnd":["{A}"],"SkipUnavailable":{skip}}}"#).into_bytes();
    let index_view = disk::index(&index).unwrap();
    let (_, report) = archive::report(&index_view, Some(&workspace)).unwrap();
    let hashes = format!(
        "PIANINO-LEGACY-FILES-1\nactive={A};sha256={}\ntrash={B};sha256={}\ntrash={C};sha256={}\n",
        receipt::hex(&sha256(ACTIVE)),
        receipt::hex(&sha256(REMOVED)),
        receipt::hex(&sha256(REMOVED))
    );
    let files = BTreeMap::from([
        ("library.json".into(), index),
        ("workspace.json".into(), workspace),
        ("report.txt".into(), report),
        ("files.sha256".into(), hashes.into_bytes()),
        (format!("trash/{B}.autoplay"), REMOVED.to_vec()),
        (format!("trash/{C}.autoplay"), REMOVED.to_vec()),
    ]);
    zip::write_preservation(&files).unwrap()
}

struct Fixture {
    root: PathBuf,
    profile: PathBuf,
    music: PathBuf,
    local: PathBuf,
    active: Id,
    bytes: Vec<u8>,
}

impl Fixture {
    fn new(working: bool, ui: bool, skip: bool, bad_tag: bool) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "pn-legacy-restore-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let local = root.join("Working");
        let profile = if working {
            local.join("PianinoStudio/NeonPreview")
        } else {
            root.join("Native")
        };
        let music = profile.join("Music");
        let assets = music.join("pn-import-1-2-3");
        fs::create_dir_all(&assets).unwrap();
        let mut lib = Library::open(music.clone()).unwrap();
        // A native ID deliberately differs from the archive row number.
        for (i, bytes) in [b"Version: 3.0\nq".as_slice(), b"Version: 3.0\nw".as_slice()]
            .into_iter()
            .enumerate()
        {
            let path = assets.join(format!("{}.autoplay", receipt::hex(&sha256(bytes))));
            fs::write(&path, bytes).unwrap();
            lib.add(vec![(path.clone(), sha256(bytes))]).unwrap();
            if i == 0 {
                lib.remove(&[1]).unwrap();
            } else {
                lib.remove(&[2]).unwrap();
            }
            fs::remove_file(path).unwrap();
        }
        let path = assets.join(format!("{}.autoplay", receipt::hex(&sha256(ACTIVE))));
        fs::write(&path, ACTIVE).unwrap();
        lib.add(vec![(path, sha256(ACTIVE))]).unwrap();
        let active = lib.songs()[0].id;
        assert_ne!(active, 1);
        lib.remove(&[active]).unwrap();
        lib.undo().unwrap();
        let map = mapping::Mapping {
            source: [1; 32],
            archive: [2; 32],
            songs: vec![mapping::Song {
                legacy: A.into(),
                native: active,
                digest: sha256(ACTIVE),
            }],
            groups: Vec::new(),
            deferred: BTreeSet::new(),
        }
        .encode()
        .unwrap();
        fs::write(profile.join(mapping::NAME), &map).unwrap();
        let bytes = preserved(skip, bad_tag);
        fs::write(profile.join(archive::NAME), &bytes).unwrap();
        let mut marker = format!(
            "PIANINO-NATIVE-LIBRARY-5\nsource={}\ntracks=1\ncollections=0\ndeferred=0\nfolder=pn-import-1-2-3\nroot.sha256={}\nindex.sha256={}\nassets.sha256={}\nmap.sha256={}\nsettings.sha256={}\n",
            receipt::hex(&[1; 32]),
            receipt::hex(&[3; 32]),
            receipt::hex(&[4; 32]),
            receipt::hex(&[5; 32]),
            receipt::hex(&sha256(&map)),
            receipt::hex(&[6; 32])
        );
        if ui {
            marker.push_str(&format!("ui.sha256={}; bytes=42\n", receipt::hex(&[7; 32])));
        }
        marker.push_str(&format!(
            "preservation.sha256={}; bytes={}; trash=2; pending_queue=3; unavailable_queue=2\n",
            receipt::hex(&sha256(&bytes)),
            bytes.len()
        ));
        let f = Self {
            root,
            profile,
            music,
            local,
            active,
            bytes,
        };
        if working {
            f.seal(marker.as_bytes());
        } else {
            fs::write(f.profile.join("native.manifest"), marker).unwrap();
        }
        f
    }

    fn seal(&self, marker: &[u8]) {
        fs::write(self.local.join("initial-native.manifest"), marker).unwrap();
        fs::write(self.local.join("first-start.manifest"), format!("PIANINO-FIRST-START-1\nnative.sha256={}\nselection=direct\nprofile=PianinoStudio/NeonPreview\nstartup=empty-studio\nactive-jobs=excluded\nscope=initial-copy-only\n", receipt::hex(&sha256(marker)))).unwrap();
    }

    fn snapshot(&self) -> Arc<Snapshot> {
        Arc::new(
            Snapshot::read(
                Library::open(self.music.clone()).unwrap(),
                &AtomicBool::new(false),
            )
            .unwrap(),
        )
    }

    fn restore(&self, ids: &[&str]) -> RestoreOutcome {
        self.snapshot()
            .restore(
                &ids.iter().map(|id| (*id).into()).collect::<Vec<_>>(),
                &AtomicBool::new(false),
            )
            .unwrap()
            .apply(&AtomicBool::new(false))
            .unwrap()
    }

    fn binding(&self, id: &str) -> receipt::Binding {
        self.snapshot().ledger.ledger.rows[&id.to_ascii_lowercase()].clone()
    }

    fn queue(&self) -> Queue {
        let lib = Library::open(self.music.clone()).unwrap();
        let (mut store, _) = Store::open(self.music.clone()).unwrap();
        let mut queue = Queue::default();
        queue
            .add(
                &[lib.songs().iter().find(|s| s.id == self.active).unwrap()],
                false,
            )
            .unwrap();
        queue.current = Some(self.active);
        queue.position = 17;
        queue.set_speed(self.active, 125).unwrap();
        store.save(&queue).unwrap();
        queue
    }

    fn tree(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn visit(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for item in fs::read_dir(dir).unwrap() {
                let path = item.unwrap().path();
                if path.is_dir() {
                    visit(root, &path, out);
                } else {
                    out.insert(
                        path.strip_prefix(root).unwrap().to_owned(),
                        fs::read(path).unwrap(),
                    );
                }
            }
        }
        let mut out = BTreeMap::new();
        visit(&self.root, &self.root, &mut out);
        out
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn identical_originals_keep_separate_guid_projects_and_complete_metadata() {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<Snapshot>();
    for ui in [false, true] {
        let f = Fixture::new(true, ui, false, false);
        let snapshot = f.snapshot();
        assert_eq!(snapshot.rows[0].position, 7);
        let removal = snapshot.contents.index.removed[0].removal.as_ref().unwrap();
        assert_eq!(removal.batch_id, D);
        assert_eq!(removal.removed_at_utc_ms, 1_794_896_701_069);
        assert_eq!(removal.before_id, "unresolved hint");
        let out = f.restore(&[&B.to_ascii_lowercase(), C]);
        assert_eq!((out.added, out.existing), (2, 0));
        assert!(out.warning.is_none());
        let (b, c) = (f.binding(B), f.binding(C));
        assert_ne!(b.native, c.native);
        assert_ne!(b.project, c.project);
        assert_eq!(b.source, c.source);
        assert_eq!(b.source, sha256(REMOVED));
        for (id, binding) in [(B, b), (C, c)] {
            let song = out.library.retained_song(binding.native).unwrap();
            let encoded = fs::read(&song.path).unwrap();
            let (project, extra, active) = project_file::decode_layers(&encoded).unwrap();
            assert_eq!(project.name, format!("{id}.autoplay"));
            assert_eq!(project.project.bytes(), REMOVED);
            assert_eq!(active, 0);
            assert!(extra.iter().all(Option::is_none));
            assert_eq!(sha256(&encoded), binding.project);
            assert!(song.favorite);
            assert!(out.library.checked(song.id));
            assert_eq!(out.library.tags(song.id), ["Легаси"]);
        }
        assert_eq!(fs::read(f.profile.join(archive::NAME)).unwrap(), f.bytes);
        assert!(!f.music.join("queue.pnq").exists());
        let mut lib = out.library;
        let song = lib.retained_song(f.binding(B).native).unwrap().clone();
        assert_eq!(lib.add(vec![(song.path, song.digest)]).unwrap(), 0);
        assert_eq!(lib.songs().len(), 3);
    }
}

#[test]
fn unsupported_metadata_refuses_the_whole_group_without_stripping_or_files() {
    let f = Fixture::new(true, false, false, true);
    let plan = f
        .snapshot()
        .restore(&[B.into(), C.into()], &AtomicBool::new(false))
        .unwrap();
    let before = f.tree();
    assert!(plan.apply(&AtomicBool::new(false)).is_err());
    assert_eq!(f.tree(), before);
}

#[test]
fn stale_index_archive_or_ledger_refuses_before_project_publication() {
    for target in 0..3 {
        let f = Fixture::new(true, false, false, false);
        let plan = f
            .snapshot()
            .restore(&[B.into(), C.into()], &AtomicBool::new(false))
            .unwrap();
        match target {
            0 => Library::open(f.music.clone())
                .unwrap()
                .favorite(&[f.active], true)
                .unwrap(),
            1 => fs::write(f.profile.join(archive::NAME), b"changed archive").unwrap(),
            _ => fs::write(f.music.join(receipt::NAME), b"changed receipt").unwrap(),
        }
        let before = f.tree();
        assert!(plan.apply(&AtomicBool::new(false)).is_err());
        assert_eq!(f.tree(), before);
    }
}

#[test]
fn cancellation_and_sealed_native_inspection_never_grant_write_access() {
    let f = Fixture::new(true, false, false, false);
    let plan = f
        .snapshot()
        .restore(&[B.into()], &AtomicBool::new(false))
        .unwrap();
    let before = f.tree();
    assert!(plan.apply(&AtomicBool::new(true)).is_err());
    assert_eq!(f.tree(), before);
    assert!(
        Snapshot::read(
            Library::open(f.music.clone()).unwrap(),
            &AtomicBool::new(true)
        )
        .is_err()
    );
    let native = Fixture::new(false, false, false, false);
    let snapshot = native.snapshot();
    assert!(!snapshot.writable);
    let before = native.tree();
    assert!(
        snapshot
            .restore(&[B.into()], &AtomicBool::new(false))
            .is_err()
    );
    assert!(
        snapshot
            .queue_plan(
                &Queue::default(),
                QueueMode::AvailableOnly,
                &AtomicBool::new(false)
            )
            .is_err()
    );
    assert_eq!(native.tree(), before);
}

#[test]
fn committed_index_repairs_missing_receipt_and_ignores_abandoned_stages() {
    let f = Fixture::new(true, false, false, false);
    let out = f
        .snapshot()
        .restore(&[B.into()], &AtomicBool::new(false))
        .unwrap()
        .apply_with(&AtomicBool::new(false), || {
            Err("simulated post-index interruption".into())
        })
        .unwrap();
    assert_eq!(out.added, 1);
    assert!(out.warning.is_some());
    assert!(!f.music.join(receipt::NAME).exists());
    let song = out
        .library
        .songs()
        .iter()
        .find(|s| s.id != f.active)
        .unwrap()
        .clone();
    let index = fs::read(f.music.join("music.pnlib")).unwrap();
    for name in [
        "legacy-restored.v1.writing",
        "legacy-restored.v1-1-1-1.writing",
    ] {
        fs::write(f.music.join(name), b"foreign or incomplete stage").unwrap();
    }
    let retry = f.restore(&[B]);
    assert_eq!((retry.added, retry.existing), (0, 1));
    assert!(retry.warning.is_none());
    assert_eq!(f.binding(B).native, song.id);
    assert_eq!(retry.library.retained_song(song.id).unwrap(), &song);
    assert_eq!(fs::read(f.music.join("music.pnlib")).unwrap(), index);
    for name in [
        "legacy-restored.v1.writing",
        "legacy-restored.v1-1-1-1.writing",
    ] {
        assert_eq!(
            fs::read(f.music.join(name)).unwrap(),
            b"foreign or incomplete stage"
        );
    }
}

#[test]
fn concurrent_receipt_owner_cannot_turn_a_committed_restore_into_false_failure() {
    let f = Fixture::new(true, false, false, false);
    let owner = owner::Owner::acquire(&f.music).unwrap();
    assert!(owner::Owner::acquire(&f.music).is_err());
    let out = f.restore(&[B]);
    assert!(out.warning.is_some());
    assert_eq!(out.added, 1);
    let id = out
        .library
        .songs()
        .iter()
        .find(|s| s.id != f.active)
        .unwrap()
        .id;
    drop(owner);
    let retry = f.restore(&[B]);
    assert!(retry.warning.is_none());
    assert_eq!(retry.existing, 1);
    assert_eq!(f.binding(B).native, id);
}

#[test]
fn edited_project_or_changed_disk_bytes_are_not_duplicated_or_overwritten() {
    let f = Fixture::new(true, false, false, false);
    let mut out = f.restore(&[B]);
    let id = f.binding(B).native;
    out.library.rename(id, "Моя правка названия").unwrap();
    out.library.favorite(&[id], false).unwrap();
    let retry = f.restore(&[B]);
    assert_eq!(
        retry.library.retained_song(id).unwrap().title,
        "Моя правка названия"
    );
    assert!(!retry.library.retained_song(id).unwrap().favorite);
    let path = retry.library.retained_song(id).unwrap().path.clone();
    let original = fs::read(&path).unwrap();
    fs::write(&path, b"changed bytes").unwrap();
    let plan = f
        .snapshot()
        .restore(&[B.into()], &AtomicBool::new(false))
        .unwrap();
    let before = f.tree();
    assert!(plan.apply(&AtomicBool::new(false)).is_err());
    assert_eq!(f.tree(), before);
    fs::write(&path, original).unwrap();
    let mut lib = Library::open(f.music.clone()).unwrap();
    let expected = lib.retained_song(id).unwrap().digest;
    let changed = project_file::encode_layers(
        &Project::open(REMOVED).unwrap(),
        [None, None],
        0,
        "edited.autoplay",
    )
    .unwrap();
    lib.save_snapshot(&changed, "unused", Some((id, expected)), None)
        .unwrap();
    let snapshot = f.snapshot();
    assert_eq!(snapshot.rows[0].status, Status::Changed(id));
    let before = f.tree();
    assert!(
        snapshot
            .restore(&[B.into()], &AtomicBool::new(false))
            .is_err()
    );
    assert_eq!(f.tree(), before);
}

#[test]
fn restored_identity_survives_expired_undo_and_moved_working_copy() {
    let mut f = Fixture::new(true, false, false, false);
    let mut out = f.restore(&[B, C]);
    let b = f.binding(B).native;
    let c = f.binding(C).native;
    out.library.remove(&[b]).unwrap();
    out.library.remove(&[c]).unwrap();
    assert!(out.library.retained_song(b).is_none());
    let again = f.restore(&[B]);
    assert_eq!(f.binding(B).native, b);
    assert!(again.library.retained_song(c).is_some());
    assert!(!again.library.songs().iter().any(|s| s.id == c));
    let moved = f.root.with_extension("перенесено");
    fs::rename(&f.root, &moved).unwrap();
    f.root = moved;
    f.local = f.root.join("Working");
    f.profile = f.local.join("PianinoStudio/NeonPreview");
    f.music = f.profile.join("Music");
    let retry = f.restore(&[B]);
    assert_eq!(f.binding(B).native, b);
    assert_eq!(retry.existing, 1);
    assert!(
        retry
            .library
            .retained_song(b)
            .unwrap()
            .path
            .starts_with(&f.music)
    );
}

#[test]
fn queue_replace_requires_explicit_omissions_preserves_order_and_never_resumes() {
    let f = Fixture::new(true, false, true, false);
    f.restore(&[B, C]);
    let shown = f.queue();
    let snapshot = f.snapshot();
    let before = fs::read(f.music.join("queue.pnq")).unwrap();
    assert!(snapshot.skip_unavailable);
    assert!(
        snapshot
            .queue_plan(&shown, QueueMode::All, &AtomicBool::new(false))
            .is_err()
    );
    assert_eq!(fs::read(f.music.join("queue.pnq")).unwrap(), before);
    let plan = snapshot
        .queue_plan(&shown, QueueMode::AvailableOnly, &AtomicBool::new(false))
        .unwrap();
    assert_eq!((plan.replacing, plan.count), (1, 2));
    assert_eq!(plan.omitted[0].id, D);
    let out = plan.apply(&AtomicBool::new(false)).unwrap();
    assert_eq!(
        out.queue.items.iter().map(|i| i.id).collect::<Vec<_>>(),
        [f.binding(B).native, f.active]
    );
    assert!(out.queue.items.iter().all(|i| i.speed == 100));
    assert_eq!(out.queue.current, None);
    assert_eq!(out.queue.position, 0);
    assert_eq!(out.queue.repeat, Repeat::All);
    assert!(out.queue.shuffle);
    assert_eq!(Store::open(f.music.clone()).unwrap().1, out.queue);
}

#[test]
fn queue_plan_rejects_stale_queue_target_bytes_and_cancellation() {
    for change in 0..3 {
        let f = Fixture::new(true, false, false, false);
        f.restore(&[B]);
        let shown = f.queue();
        let plan = f
            .snapshot()
            .queue_plan(&shown, QueueMode::AvailableOnly, &AtomicBool::new(false))
            .unwrap();
        match change {
            0 => {
                let (mut store, mut queue) = Store::open(f.music.clone()).unwrap();
                queue.repeat = Repeat::One;
                store.save(&queue).unwrap();
            }
            1 => {
                let lib = Library::open(f.music.clone()).unwrap();
                fs::write(
                    &lib.retained_song(f.binding(B).native).unwrap().path,
                    b"changed",
                )
                .unwrap();
            }
            _ => (),
        }
        let before = f.tree();
        assert!(plan.apply(&AtomicBool::new(change == 2)).is_err());
        assert_eq!(f.tree(), before);
    }
}

#[test]
fn zero_available_targets_cannot_clear_the_existing_queue() {
    let f = Fixture::new(true, false, true, false);
    let shown = f.queue();
    Library::open(f.music.clone())
        .unwrap()
        .remove(&[f.active])
        .unwrap();
    let before = f.tree();
    assert!(
        f.snapshot()
            .queue_plan(&shown, QueueMode::AvailableOnly, &AtomicBool::new(false))
            .is_err()
    );
    assert_eq!(f.tree(), before);
}

#[test]
fn mutable_ledger_cannot_rebind_a_trash_guid_to_a_different_playable_song() {
    let f = Fixture::new(true, false, false, false);
    f.restore(&[B]);
    let shown = f.queue();
    let other = project_file::encode_layers(
        &Project::open(ACTIVE).unwrap(),
        [None, None],
        0,
        "different.autoplay",
    )
    .unwrap();
    let mut lib = Library::open(f.music.clone()).unwrap();
    let other_id = lib.save_snapshot(&other, "Other", None, None).unwrap();
    let snapshot = f.snapshot();
    let mut forged = snapshot.ledger.ledger.clone();
    let row = forged.rows.get_mut(&B.to_ascii_lowercase()).unwrap();
    row.native = other_id;
    row.project = sha256(&other);
    drop(snapshot);
    fs::write(f.music.join(receipt::NAME), forged.encode().unwrap()).unwrap();
    let snapshot = f.snapshot();
    assert!(
        snapshot
            .queue_plan(&shown, QueueMode::All, &AtomicBool::new(false))
            .is_err()
    );
    let plan = snapshot
        .queue_plan(&shown, QueueMode::AvailableOnly, &AtomicBool::new(false))
        .unwrap();
    assert!(plan.omitted.iter().any(|o| o.id == B));
    assert_eq!(plan.count, 1);
    let out = plan.apply(&AtomicBool::new(false)).unwrap();
    assert_eq!(
        out.queue.items.iter().map(|i| i.id).collect::<Vec<_>>(),
        [f.active]
    );
    assert!(!out.queue.items.iter().any(|i| i.id == other_id));
}

#[test]
fn native_v5_seal_hash_size_and_counts_are_required_with_or_without_ui() {
    for ui in [false, true] {
        for mutation in 0..3 {
            let f = Fixture::new(true, ui, false, false);
            let marker = fs::read_to_string(f.local.join("initial-native.manifest")).unwrap();
            let marker = match mutation {
                0 => marker.replace(
                    &format!("preservation.sha256={}", receipt::hex(&sha256(&f.bytes))),
                    &format!("preservation.sha256={}", receipt::hex(&[0; 32])),
                ),
                1 => marker.replace("; trash=2;", "; trash=1;"),
                _ => marker.replace(
                    &format!("; bytes={}; trash=", f.bytes.len()),
                    &format!("; bytes={}; trash=", f.bytes.len() + 1),
                ),
            };
            f.seal(marker.as_bytes());
            let before = f.tree();
            assert!(
                Snapshot::read(
                    Library::open(f.music.clone()).unwrap(),
                    &AtomicBool::new(false)
                )
                .is_err()
            );
            assert_eq!(f.tree(), before);
        }
    }
}
