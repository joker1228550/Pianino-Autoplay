use super::*;
use crate::library::Library;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp(tag: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("pn-queue-{tag}-{}-{stamp}", std::process::id()))
}
fn song(id: u64) -> Song {
    Song {
        id,
        title: "Романс 🎹".into(),
        path: PathBuf::from(format!("{id}.mid")),
        favorite: false,
        digest: sha256(&id.to_le_bytes()),
    }
}
fn queue(n: u64) -> Queue {
    let mut q = Queue::default();
    let songs: Vec<_> = (1..=n).map(song).collect();
    assert_eq!(
        q.add(&songs.iter().collect::<Vec<_>>(), false).unwrap(),
        n as usize
    );
    q
}
fn ids(q: &Queue) -> Vec<u64> {
    q.items.iter().map(|i| i.id).collect()
}

#[test]
fn next_moves_unique_items_in_selected_order_and_retains_speed_and_cursor() {
    let mut q = queue(5);
    q.set_speed(1, 65).unwrap();
    q.current = Some(3);
    q.position = 987654;
    assert_eq!(
        q.add(&[&song(5), &song(3), &song(1), &song(5), &song(6)], true)
            .unwrap(),
        3
    );
    assert_eq!(ids(&q), [2, 3, 5, 1, 6, 4]);
    assert_eq!(q.items[3].speed, 65);
    assert_eq!(q.items[4].speed, 100);
    assert_eq!((q.current, q.position), (Some(3), 987654));
    let old = q.clone();
    let alias = Song { id: 33, ..song(1) };
    assert_eq!(q.add(&[&song(1), &alias], false).unwrap(), 0);
    assert_eq!(q.add(&[&song(3)], true).unwrap(), 0);
    let changed = Song { id: 3, ..song(88) };
    assert!(q.add(&[&song(7), &changed], true).is_err());
    assert!(q.add(&[&song(7), &song(0)], false).is_err());
    assert_eq!(q, old);
    q.remove(3);
    assert_eq!((q.current, q.position), (None, 0));
    q.add(&[&song(1), &song(5)], true).unwrap();
    assert_eq!(ids(&q), [1, 5, 2, 6, 4]);
}

#[test]
fn finite_attempt_lists_follow_direction_and_never_repeat_failed_items() {
    use Step::*;
    let mut q = queue(4);
    assert_eq!(q.candidates(Play, None), [1, 2, 3, 4]);
    assert_eq!(q.candidates(Previous, None), [4, 3, 2, 1]);
    assert!(q.candidates(Ended, None).is_empty());
    q.current = Some(3);
    assert_eq!(q.candidates(Play, Some(2)), [2, 3, 4, 1]);
    assert!(q.candidates(Play, Some(99)).is_empty());
    assert_eq!(q.candidates(Ended, None), [4]);
    q.repeat = Repeat::One;
    assert_eq!(q.candidates(Ended, None), [3]);
    assert_eq!(q.candidates(Next, None), [4, 1, 2, 3]);
    assert_eq!(q.candidates(Previous, None), [2, 1, 4, 3]);
    q.repeat = Repeat::All;
    assert_eq!(q.candidates(Ended, None), [4, 1, 2, 3]);
    q.current = Some(4);
    assert_eq!(q.candidates(Ended, None), [1, 2, 3, 4]);
    q.repeat = Repeat::Off;
    assert!(q.candidates(Ended, None).is_empty());
    for n in 0..=12 {
        let mut q = queue(n);
        for repeat in [Repeat::Off, Repeat::One, Repeat::All] {
            q.repeat = repeat;
            for i in 0..=n {
                q.current = (i != 0).then_some(i);
                for step in [Play, Next, Previous, Ended] {
                    let seq = q.candidates(step, None);
                    assert!(seq.len() <= n as usize);
                    assert_eq!(seq.len(), seq.iter().collect::<HashSet<_>>().len());
                    assert!(seq.iter().all(|&id| id > 0 && id <= n));
                }
            }
        }
    }
}

#[test]
fn every_speed_boundary_is_checked_without_rescaling_source_position() {
    let mut q = queue(1);
    q.current = Some(1);
    q.position = 123456;
    for speed in 0..=255 {
        let prev = q.clone();
        if q.set_speed(1, speed).is_ok() {
            assert!((50..=150).step_by(5).any(|v| v == speed));
            assert_eq!(q.items[0].speed, speed);
            assert_eq!(q.position, 123456);
        } else {
            assert!(!(50..=150).step_by(5).any(|v| v == speed));
            assert_eq!(q, prev);
        }
    }
    assert!(q.set_speed(99, 100).is_err());
}

#[test]
fn persisted_shuffle_restores_order_including_edits_made_while_shuffled() {
    let dir = temp("shuffle");
    let (mut store, blank) = Store::open(dir.clone()).unwrap();
    assert_eq!(blank, Queue::default());
    assert!(!dir.exists());
    store.save(&blank).unwrap();
    let mut q = queue(9);
    q.current = Some(4);
    q.repeat = Repeat::All;
    q.position = 567_890;
    let mut expected = q.clone();
    q.toggle_shuffle(0);
    assert_eq!(q.items[0].id, 4);
    assert_ne!(ids(&q), ids(&expected));
    for list in [&mut q, &mut expected] {
        list.remove(3);
        list.add(&[&song(7), &song(11), &song(8)], true).unwrap();
        list.add(&[&song(12)], false).unwrap();
        list.set_speed(4, 145).unwrap();
    }
    assert_eq!(&ids(&q)[..4], &[4, 7, 11, 8]);
    store.save(&q).unwrap();
    let (mut store, mut reopened) = Store::open(dir.clone()).unwrap();
    assert_eq!(q, reopened);
    reopened.toggle_shuffle(555);
    assert_eq!(reopened, expected);
    store.save(&reopened).unwrap();
    assert_eq!(Store::open(dir.clone()).unwrap().1, expected);
    store.save(&blank).unwrap();
    assert_eq!(Store::open(dir.clone()).unwrap().1, blank);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn queue_survives_library_removal_and_library_undo_restores_original_links() {
    let dir = temp("связи");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add(
        (1..=5)
            .map(|i| (dir.join(song(i).path), song(i).digest))
            .collect(),
    )
    .unwrap();
    let (mut store, mut q) = Store::open(dir.clone()).unwrap();
    q.add(&lib.songs().iter().collect::<Vec<_>>(), false)
        .unwrap();
    q.current = Some(1);
    q.position = 999;
    store.save(&q).unwrap();
    let before = fs::read(&store.path).unwrap();
    lib.remove(&[1, 2, 3]).unwrap();
    let restored = Store::open(dir.clone()).unwrap().1;
    assert_eq!(restored, q);
    let first = restored
        .candidates(Step::Next, None)
        .into_iter()
        .find(|id| lib.songs().iter().any(|s| s.id == *id));
    assert_eq!(first, Some(4));
    lib.undo().unwrap();
    for (item, s) in restored.items.iter().zip(lib.songs()) {
        assert_eq!((item.id, item.digest), (s.id, s.digest));
    }
    assert_eq!(fs::read(&store.path).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stale_or_interrupted_writes_never_destroy_a_valid_queue() {
    let dir = temp("persist");
    let (mut store, empty) = Store::open(dir.clone()).unwrap();
    let (mut concurrent, _) = Store::open(dir.clone()).unwrap();
    let mut q = queue(2);
    store.save(&q).unwrap();
    assert!(concurrent.save(&empty).is_err());
    let (mut stale, old) = Store::open(dir.clone()).unwrap();
    let stage = dir.join("queue.pnq.writing");
    fs::write(&stage, b"partial").unwrap();
    store.save(&q).unwrap();
    q.current = Some(1);
    assert!(store.save(&q).is_err());
    assert_eq!(fs::read(&stage).unwrap(), b"partial");
    assert_eq!(Store::open(dir.clone()).unwrap().1, old);
    fs::remove_file(&stage).unwrap();
    store.save(&q).unwrap();
    assert!(stale.save(&old).is_err());
    assert!(stale.save(&empty).is_err());
    assert_eq!(Store::open(dir.clone()).unwrap().1, q);
    q.current = Some(999);
    assert!(store.save(&q).is_err());
    fs::write(&store.path, b"damaged").unwrap();
    assert!(Store::open(dir.clone()).is_err());
    assert!(store.save(&empty).is_err());
    assert_eq!(fs::read(&store.path).unwrap(), b"damaged");
    assert!(!stage.exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn invalid_fields_and_permutations_fail_even_with_a_fresh_checksum() {
    let mut q = queue(3);
    q.toggle_shuffle(123);
    let bytes = q.encode().unwrap();
    for n in 0..bytes.len() {
        assert!(Queue::decode(&bytes[..n]).is_none());
        let mut corrupt = bytes.clone();
        corrupt[n] ^= 1;
        assert!(Queue::decode(&corrupt).is_none());
    }
    for i in [0, 8, 12, 20, 28, 29, HEADER + 40, HEADER + 3 * ITEM] {
        let mut malformed = bytes[..bytes.len() - 32].to_vec();
        malformed[i] = 255;
        malformed.extend(sha256(&malformed));
        assert!(Queue::decode(&malformed).is_none());
    }
    q.original[0] = q.original[1];
    assert!(q.encode().is_err());
    let mut q = queue(2);
    q.items[0].id = q.items[1].id;
    assert!(q.encode().is_err());
}

#[test]
fn maximum_shuffled_queue_round_trips_without_partial_overflow() {
    let mut q = queue(10_000);
    let original = q.clone();
    q.toggle_shuffle(u64::MAX);
    let bytes = q.encode().unwrap();
    assert_eq!(bytes.len(), MAX_BYTES);
    assert!(q.add(&[&song(999), &song(10_001)], true).is_err());
    assert_eq!(q, Queue::decode(&bytes).unwrap());
    q.toggle_shuffle(0);
    assert_eq!(q, original);
}

#[cfg(windows)]
#[test]
fn a_locked_destination_can_be_retried_without_losing_the_saved_position() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = temp("locked");
    let (mut store, _) = Store::open(dir.clone()).unwrap();
    let mut q = queue(2);
    q.current = Some(1);
    q.position = 12345;
    store.save(&q).unwrap();
    let handle = File::options()
        .read(true)
        .share_mode(3)
        .open(&store.path)
        .unwrap();
    q.position = 45678;
    assert!(store.save(&q).is_err());
    assert_eq!(Store::open(dir.clone()).unwrap().1.position, 12345);
    assert!(!dir.join("queue.pnq.writing").exists());
    drop(handle);
    store.save(&q).unwrap();
    assert_eq!(Store::open(dir.clone()).unwrap().1, q);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shuffle_changes_order_when_possible_and_returns_to_the_exact_session() {
    for len in 0..=4 {
        let mut initial = queue(len);
        for current in 0..=len {
            initial.current = (current != 0).then_some(current);
            initial.position = if current == 0 { 0 } else { 23456 };
            for seed in 0..128 {
                let mut q = initial.clone();
                q.toggle_shuffle(seed);
                if current != 0 {
                    assert_eq!(q.items[0].id, current);
                }
                if len >= 2 + u64::from(current != 0) {
                    assert_ne!(ids(&q), ids(&initial));
                }
                assert_eq!((q.current, q.position), (initial.current, initial.position));
                q.toggle_shuffle(seed);
                assert_eq!(q, initial);
            }
        }
    }
}

#[test]
fn interrupted_directory_is_preserved_only_on_new_explicit_save() {
    let dir = temp("recover-directory");
    let (mut store, _) = Store::open(dir.clone()).unwrap();
    let mut original = queue(3);
    original.current = Some(2);
    original.position = 987;
    store.save(&original).unwrap();
    let primary = fs::read(&store.path).unwrap();
    let stage = dir.join("queue.pnq.writing");
    let pending = transaction::Pending::create(&stage).unwrap();
    let mut abandoned = original.clone();
    abandoned.position = 40000;
    let bytes = abandoned.encode().unwrap();
    pending.write(&bytes).unwrap();
    let (mut reopened, saved) = Store::open(dir.clone()).unwrap();
    assert_eq!(saved, original);
    assert!(reopened.interrupted_notice().is_some());
    assert_eq!(fs::read(&store.path).unwrap(), primary);
    reopened.save(&saved).unwrap();
    assert!(stage.exists());
    let lease = transaction::Lease::acquire(&dir).unwrap();
    let mut changed = original.clone();
    changed.position = 765;
    assert!(reopened.save(&changed).is_err());
    assert_eq!(fs::read(stage.join("candidate.pnq")).unwrap(), bytes);
    drop(lease);
    reopened.save(&changed).unwrap();
    assert_eq!(Store::open(dir.clone()).unwrap().1, changed);
    assert!(!stage.exists());
    assert!(reopened.interrupted_notice().is_none());
    assert_eq!(
        fs::read(dir.join("queue.pnq.recovery-00/interrupted/candidate.pnq")).unwrap(),
        bytes
    );
    assert!(store.save(&abandoned).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unknown_legacy_and_exhausted_recovery_stages_are_not_removed() {
    let dir = temp("recover-refuse");
    let (mut store, _) = Store::open(dir.clone()).unwrap();
    let q = queue(2);
    store.save(&q).unwrap();
    let before = fs::read(&store.path).unwrap();
    let mut changed = q.clone();
    changed.current = Some(2);
    let stage = dir.join("queue.pnq.writing");
    fs::write(&stage, b"legacy partial").unwrap();
    assert!(store.save(&changed).is_err());
    assert_eq!(fs::read(&stage).unwrap(), b"legacy partial");
    fs::remove_file(&stage).unwrap();
    fs::create_dir(&stage).unwrap();
    fs::write(stage.join("unknown"), b"keep").unwrap();
    assert!(store.save(&changed).is_err());
    assert_eq!(fs::read(stage.join("unknown")).unwrap(), b"keep");
    fs::remove_file(stage.join("unknown")).unwrap();
    fs::write(stage.join("candidate.pnq"), b"partial").unwrap();
    for i in 0..64 {
        fs::create_dir(dir.join(format!("queue.pnq.recovery-{i:02}"))).unwrap();
    }
    assert!(store.save(&changed).is_err());
    assert_eq!(fs::read(stage.join("candidate.pnq")).unwrap(), b"partial");
    assert_eq!(fs::read(&store.path).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn redirected_queue_stage_and_lease_are_refused_without_following_targets() {
    use std::os::unix::fs::symlink;
    let dir = temp("recover-links");
    let (mut store, _) = Store::open(dir.clone()).unwrap();
    let original = queue(2);
    store.save(&original).unwrap();
    let mut changed = original.clone();
    changed.current = Some(1);
    let outside = dir.join("protected");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("candidate.pnq"), b"keep").unwrap();
    let stage = dir.join("queue.pnq.writing");
    symlink(&outside, &stage).unwrap();
    assert!(store.save(&changed).is_err());
    assert_eq!(fs::read(outside.join("candidate.pnq")).unwrap(), b"keep");
    fs::remove_file(stage).unwrap();
    let lease = dir.join("queue.pnq.lease");
    fs::remove_file(&lease).unwrap();
    symlink(outside.join("candidate.pnq"), lease).unwrap();
    assert!(store.save(&changed).is_err());
    assert_eq!(fs::read(outside.join("candidate.pnq")).unwrap(), b"keep");
    assert_eq!(Store::open(dir.clone()).unwrap().1, original);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "owned subprocess fixture for forced queue interruption"]
fn owned_queue_crash_child() {
    let dir = PathBuf::from(std::env::var_os("PN_QUEUE_CRASH_TEST_ROOT").unwrap());
    assert!(
        dir.is_absolute()
            && dir
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("pn-queue-kill-")
    );
    let mode = std::env::var("PN_QUEUE_CRASH_TEST_PHASE").unwrap();
    let (store, mut q) = Store::open(dir.clone()).unwrap();
    let _lease = transaction::Lease::acquire(&dir).unwrap();
    let pending = transaction::Pending::create(&dir.join("queue.pnq.writing")).unwrap();
    q.position = 123_456;
    pending.write(&q.encode().unwrap()).unwrap();
    if mode == "published" {
        pending.publish(&store.path, false).unwrap();
    } else {
        assert_eq!(mode, "pending");
    }
    fs::write(dir.join("child-ready"), b"ready").unwrap();
    // Parent owns and forcibly terminates this exact test process.
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

#[test]
fn forced_process_exit_releases_lease_preserves_committed_queue_and_pending_bytes() {
    use std::{
        process::{Child, Command, Stdio},
        thread,
        time::{Duration, Instant},
    };
    struct Owned(Child);
    impl Drop for Owned {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    for mode in ["pending", "published"] {
        let dir = temp("kill");
        let (mut store, _) = Store::open(dir.clone()).unwrap();
        let mut original = queue(3);
        original.current = Some(2);
        original.position = 999;
        store.save(&original).unwrap();
        let mut abandoned = original.clone();
        abandoned.position = 123_456;
        let mut child = Owned(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "queue::tests::owned_queue_crash_child",
                    "--ignored",
                    "--nocapture",
                ])
                .env("PN_QUEUE_CRASH_TEST_ROOT", &dir)
                .env("PN_QUEUE_CRASH_TEST_PHASE", mode)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(20);
        while !dir.join("child-ready").exists() {
            assert!(
                child.0.try_wait().unwrap().is_none(),
                "fixture exited before its barrier"
            );
            assert!(
                Instant::now() < deadline,
                "fixture did not reach its barrier"
            );
            thread::sleep(Duration::from_millis(10));
        }
        let (mut reopened, saved) = Store::open(dir.clone()).unwrap();
        assert_eq!(
            saved,
            if mode == "pending" {
                original.clone()
            } else {
                abandoned.clone()
            }
        );
        let mut changed = saved.clone();
        changed.position = 456;
        assert!(reopened.save(&changed).is_err());
        child.0.kill().unwrap();
        assert!(!child.0.wait().unwrap().success());
        reopened.save(&changed).unwrap();
        assert_eq!(Store::open(dir.clone()).unwrap().1, changed);
        let recovery = dir.join("queue.pnq.recovery-00/interrupted");
        assert!(recovery.is_dir());
        if mode == "pending" {
            assert_eq!(
                fs::read(recovery.join("candidate.pnq")).unwrap(),
                abandoned.encode().unwrap()
            );
        } else {
            assert!(fs::read_dir(&recovery).unwrap().next().is_none());
        }
        assert!(!dir.join("queue.pnq.writing").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn stale_save_does_not_create_a_writer_lease() {
    let dir = temp("stale-no-lease");
    fs::create_dir(&dir).unwrap();
    let mut original = queue(3);
    let path = dir.join("queue.pnq");
    fs::write(&path, original.encode().unwrap()).unwrap();
    let (mut store, saved) = Store::open(dir.clone()).unwrap();
    original.current = Some(2);
    let changed = original.encode().unwrap();
    fs::write(&path, &changed).unwrap();
    let mut candidate = saved;
    candidate.repeat = Repeat::All;
    assert!(store.save(&candidate).is_err());
    assert_eq!(fs::read(&path).unwrap(), changed);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    fs::remove_dir_all(dir).unwrap();
}
