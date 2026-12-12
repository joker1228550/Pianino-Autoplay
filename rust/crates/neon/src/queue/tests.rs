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
