use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp(case: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("pnlib-{case}-{}-{stamp}", std::process::id()))
}
fn track(dir: &Path, n: u32) -> (PathBuf, Digest) {
    (
        dir.join(format!("Группа {n}")).join("Тема 🎹.mid"),
        sha256(&n.to_le_bytes()),
    )
}

#[test]
fn same_name_different_notes_and_renamed_original_survive_restart() {
    let dir = temp("переезд");
    let mut lib = Library::open(dir.clone()).unwrap();
    assert!(lib.songs().is_empty() && !dir.exists());
    let a = track(&dir, 1);
    let b = track(&dir, 2);
    let other = dir.join("Копия 🎹.mid");
    fs::create_dir_all(a.0.parent().unwrap()).unwrap();
    fs::write(&a.0, 1u32.to_le_bytes()).unwrap();
    fs::write(&other, 1u32.to_le_bytes()).unwrap();
    assert_eq!(
        lib.add(vec![a.clone(), b.clone(), a.clone(), (other.clone(), a.1)])
            .unwrap(),
        2
    );
    assert_eq!(lib.songs()[0].title, lib.songs()[1].title);
    assert_eq!(lib.songs()[0].path, a.0);
    let id = lib.songs()[0].id;
    lib.rename(id, "  Вариант е\u{301}  ").unwrap();
    lib.favorite(&[id, id], true).unwrap();
    assert_eq!(lib.add(vec![(other.clone(), a.1)]).unwrap(), 0);
    assert_eq!(lib.songs()[0].path, a.0);
    let relocated = dir.join("Новый путь 🎹.mid");
    fs::rename(&a.0, &relocated).unwrap();
    assert_eq!(lib.add(vec![(relocated.clone(), a.1)]).unwrap(), 1);
    let mut again = Library::open(dir.clone()).unwrap();
    assert_eq!(again.songs(), lib.songs());
    let restored = &again.songs()[0];
    assert_eq!(restored.id, id);
    assert!(restored.favorite);
    assert_eq!(restored.title, "Вариант е\u{301}");
    assert_eq!(restored.path, relocated);
    again.remove(&[id]).unwrap();
    assert_eq!(sha256(&fs::read(relocated).unwrap()), a.1);
    assert_eq!(sha256(&fs::read(other).unwrap()), a.1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn one_group_undo_keeps_ids_order_and_favorites_across_restarts() {
    let dir = temp("undo");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=6).map(|n| track(&dir, n)).collect()).unwrap();
    lib.rename(4, "Четвёртая").unwrap();
    lib.favorite(&[2, 5], true).unwrap();
    let before = lib.songs().to_vec();
    lib.remove(&[5, 2, 4]).unwrap();
    assert!(lib.can_undo());
    let mut lib = Library::open(dir.clone()).unwrap();
    assert!(lib.can_undo());
    assert_eq!(lib.add(vec![track(&dir, 7), track(&dir, 4)]).unwrap(), 2);
    assert_eq!(lib.songs()[2], before[3]);
    lib.undo().unwrap();
    assert!(!lib.can_undo() && lib.undo().is_err());
    assert_eq!(&lib.songs()[..6], before);
    assert_eq!(lib.songs()[6].id, 7);
    lib.remove(&[7]).unwrap();
    lib.remove(&[6]).unwrap();
    lib.undo().unwrap();
    lib.add(vec![track(&dir, 7)]).unwrap();
    assert_eq!(lib.songs()[6].id, 8);
    assert!(!Library::open(dir.clone()).unwrap().can_undo());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn changed_file_requires_explicit_refresh_and_cannot_steal_another_id() {
    let dir = temp("refresh");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add(vec![track(&dir, 1), track(&dir, 2), track(&dir, 3)])
        .unwrap();
    lib.rename(1, "Моя партия").unwrap();
    lib.favorite(&[1], true).unwrap();
    lib.remove(&[2]).unwrap();
    let before = lib.songs().to_vec();
    let data = fs::read(&lib.path).unwrap();
    let changed = (before[0].path.clone(), sha256(b"different"));
    assert!(lib.add(vec![track(&dir, 4), changed.clone()]).is_err());
    assert!(
        lib.add(vec![track(&dir, 4), ("song.mid".into(), changed.1)])
            .is_err()
    );
    assert!(
        lib.add(vec![(dir.join("hidden/../foo"), changed.1)])
            .is_err()
    );
    assert!(lib.refresh(1, track(&dir, 2).1).is_err());
    assert!(lib.refresh(1, track(&dir, 3).1).is_err());
    assert!(lib.refresh(222, changed.1).is_err());
    assert!(lib.rename(1, "\n\t").is_err());
    assert!(lib.rename(1, "one\ntwo").is_err());
    assert!(lib.favorite(&[1, 2], false).is_err());
    assert!(lib.remove(&[3, 333]).is_err());
    assert_eq!(lib.songs(), before);
    assert_eq!(fs::read(&lib.path).unwrap(), data);
    lib.refresh(1, changed.1).unwrap();
    let mut expected = before;
    expected[0].digest = changed.1;
    assert_eq!(Library::open(dir.clone()).unwrap().songs(), expected);
    lib.undo().unwrap();
    assert_eq!(lib.songs()[1].id, 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn interruption_no_op_and_stale_writers_cannot_replace_the_index() {
    let dir = temp("write");
    let mut a = Library::open(dir.clone()).unwrap();
    let mut empty = Library::open(dir.clone()).unwrap();
    a.add(vec![track(&dir, 1), track(&dir, 2)]).unwrap();
    assert!(empty.add(vec![track(&dir, 3)]).is_err());
    assert!(empty.songs().is_empty());
    let mut b = Library::open(dir.clone()).unwrap();
    let original = fs::read(&a.path).unwrap();
    let stage = dir.join("music.pnlib.writing");
    fs::write(&stage, b"partial").unwrap();
    a.favorite(&[1], false).unwrap();
    a.rename(1, "Тема 🎹").unwrap();
    assert_eq!(a.add(vec![track(&dir, 1)]).unwrap(), 0);
    a.refresh(1, track(&dir, 1).1).unwrap();
    assert!(a.remove(&[1, 2]).is_err());
    assert_eq!(a.songs(), b.songs());
    assert!(!a.can_undo());
    assert_eq!(fs::read(&stage).unwrap(), b"partial");
    fs::remove_file(&stage).unwrap();
    assert_eq!(fs::read(&a.path).unwrap(), original);
    a.favorite(&[2], true).unwrap();
    assert!(b.rename(1, "Новое название").is_err());
    assert!(!b.songs()[1].favorite);
    assert!(!stage.exists());
    assert_eq!(Library::open(dir.clone()).unwrap().songs(), a.songs());
    fs::write(&a.path, b"broken").unwrap();
    assert!(a.remove(&[1]).is_err());
    assert_eq!(fs::read(&a.path).unwrap(), b"broken");
    assert!(Library::open(dir.clone()).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reject_corruption_and_invalid_records_even_after_rehashing() {
    let dir = temp("bad");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add(vec![track(&dir, 1), track(&dir, 2)]).unwrap();
    let mut data = fs::read(&lib.path).unwrap();
    for i in [0, 10, 22, 34, 90, data.len() - 1] {
        data[i] ^= 1;
        fs::write(&lib.path, &data).unwrap();
        assert!(Library::open(dir.clone()).is_err());
        data[i] ^= 1;
    }
    data.truncate(data.len() - 32);
    for n in 0..data.len() {
        assert!(Index::decode(&data[..n]).is_none());
    }
    for offset in [0, 16, 20, 31, 32, 68, 69] {
        let mut bad = data.clone();
        bad[offset] = 0xff;
        bad.extend(sha256(&bad));
        fs::write(&lib.path, bad).unwrap();
        assert!(Library::open(dir.clone()).is_err());
    }
    let mut dup = lib.index.clone();
    dup.songs[1].id = 1;
    let bytes = dup.encode().unwrap();
    fs::write(&lib.path, bytes).unwrap();
    assert!(Library::open(dir.clone()).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ten_thousand_rows_limit_and_full_group_recovery() {
    let dir = temp("10k");
    let mut lib = Library::open(dir.clone()).unwrap();
    assert_eq!(
        lib.add((1..=10000).map(|n| track(&dir, n)).collect())
            .unwrap(),
        10000
    );
    let all: Vec<_> = lib.songs().iter().map(|s| s.id).collect();
    let before = lib.songs().to_vec();
    assert!(lib.add(vec![track(&dir, 10001)]).is_err());
    lib.remove(&all).unwrap();
    assert!(lib.songs().is_empty());
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.undo().unwrap();
    assert_eq!(lib.songs(), before);
    assert_eq!(Library::open(dir.clone()).unwrap().songs(), before);
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn windows_paths_ignore_case_and_reject_network_or_device_paths() {
    assert_eq!(
        path_key(Path::new(r"C:\Ноты\Песня.mid")).unwrap(),
        path_key(Path::new(r"\\?\C:\ноты\песня.mid")).unwrap()
    );
    for path in [
        r"\\server\share\song.mid",
        r"\\?\UNC\server\share\song.mid",
        r"\\.\NUL",
        r"C:\folder\title.txt:other",
    ] {
        assert!(path_key(Path::new(path)).is_err());
    }
}

#[test]
fn concurrent_imports_publish_one_complete_group() {
    let dir = temp("writers");
    let first = Library::open(dir.clone()).unwrap();
    let second = Library::open(dir.clone()).unwrap();
    let gate = std::sync::Barrier::new(2);
    let import = |mut library: Library, first: u32| {
        let group = (first..first + 10).map(|n| track(&dir, n)).collect();
        gate.wait();
        let result = library.add(group);
        if result.is_err() {
            assert!(library.songs().is_empty());
        }
        result
    };
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| import(first, 1));
        let b = s.spawn(|| import(second, 11));
        (a.join().unwrap(), b.join().unwrap())
    });
    assert_ne!(a.is_ok(), b.is_ok());
    let base = if a.is_ok() { 1 } else { 11 };
    let lib = Library::open(dir.clone()).unwrap();
    assert_eq!(lib.songs().len(), 10);
    for (i, song) in lib.songs().iter().enumerate() {
        assert_eq!(song.digest, track(&dir, base + i as u32).1);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn windows_reader_denying_delete_blocks_publish_without_truncation() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = temp("locked");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add(vec![track(&dir, 1), track(&dir, 2)]).unwrap();
    let before = fs::read(&lib.path).unwrap();
    // FILE_SHARE_READ | FILE_SHARE_WRITE allows revision checks, but denies
    // the final file replacement until this handle has been released.
    let handle = File::options()
        .read(true)
        .share_mode(3)
        .open(&lib.path)
        .unwrap();
    assert!(lib.remove(&[1, 2]).is_err());
    assert_eq!(lib.songs().len(), 2);
    assert!(!lib.can_undo());
    assert_eq!(fs::read(&lib.path).unwrap(), before);
    assert!(!dir.join("music.pnlib.writing").exists());
    drop(handle);
    lib.remove(&[1, 2]).unwrap();
    assert!(lib.songs().is_empty());
    fs::remove_dir_all(dir).unwrap();
}
