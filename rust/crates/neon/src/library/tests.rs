use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn temp(case: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("pnlib-{case}-{}-{stamp}", std::process::id()))
}
pub(super) fn track(dir: &Path, n: u32) -> (PathBuf, Digest) {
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
        assert!(Index::decode(&data[..n], &dir).is_none());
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
    let bytes = dup.encode(&dir).unwrap();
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
    assert_eq!(
        lib.plan_merge(&[incoming(&dir, 10001)], &[]).unwrap_err(),
        FULL
    );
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

#[test]
fn tags_keep_first_spelling_and_reverting_all_details_restores_v1_bytes() {
    let dir = temp("tags");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=3).map(|n| track(&dir, n)).collect()).unwrap();
    let prior = fs::read(&lib.path).unwrap();
    assert!(prior.starts_with(b"PNMUSIC1"));
    assert!(!lib.checked(1) && lib.tags(1).is_empty());
    let group = [3, 1];
    lib.edit_tags(&group, "  Тема,тЕМА, , Été , 🎹   ", TagEdit::Add)
        .unwrap();
    lib.edit_tags(&group, "ÉTÉ, 🎹, Финал", TagEdit::Add)
        .unwrap();
    lib.verify(&group, true).unwrap();
    let marked = fs::read(&lib.path).unwrap();
    assert!(marked.starts_with(b"PNMUSIC2"));
    assert_eq!(sha256(&marked[..marked.len() - 32]), digest(&marked));
    let mut reopened = Library::open(dir.clone()).unwrap();
    for id in group {
        assert!(reopened.checked(id));
        assert_eq!(reopened.tags(id), ["Тема", "Été", "🎹", "Финал"]);
    }
    assert!(reopened.tags(2).is_empty() && !reopened.checked(2));
    reopened
        .edit_tags(&[1, 3], "тема,ÉTÉ", TagEdit::Add)
        .unwrap();
    assert_eq!(fs::read(&lib.path).unwrap(), marked);
    reopened
        .edit_tags(&group, "ТЕМА,эТюд, été", TagEdit::Remove)
        .unwrap();
    assert_eq!(reopened.tags(3), ["🎹", "Финал"]);
    reopened.edit_tags(&group, "", TagEdit::Replace).unwrap();
    assert!(reopened.tags(1).is_empty() && reopened.checked(1));
    reopened.verify(&group, false).unwrap();
    assert_eq!(fs::read(&lib.path).unwrap(), prior);
    assert!(Library::open(dir.clone()).unwrap().index.details.is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn annotations_follow_ids_through_moves_undo_and_confirmed_refresh() {
    let dir = temp("moves");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=4).map(|n| track(&dir, n)).collect()).unwrap();
    lib.verify(&[1, 2, 3], true).unwrap();
    lib.edit_tags(&[1, 2], "Куплет", TagEdit::Replace).unwrap();
    lib.favorite(&[1, 2], true).unwrap();
    lib.rename_group(&[2, 1], "  Этюд  ").unwrap();
    let moved = dir.join("Новое имя 🎵.mid");
    let first = track(&dir, 1).1;
    lib.add(vec![(moved.clone(), first)]).unwrap();
    lib.remove(&[1, 2]).unwrap();
    let mut after = Library::open(dir.clone()).unwrap();
    after.add(vec![track(&dir, 2)]).unwrap();
    assert!(after.checked(2));
    after.undo().unwrap();
    assert_eq!(after.songs()[0].path, moved);
    assert_eq!(after.songs()[0].title, "Этюд 02");
    assert_eq!(after.songs()[1].title, "Этюд 01");
    after.refresh(1, first).unwrap();
    assert!(after.checked(1));
    after.refresh(1, sha256(b"replacement")).unwrap();
    assert!(!after.checked(1) && after.checked(2) && after.checked(3));
    assert_eq!(after.tags(1), ["Куплет"]);
    assert!(after.songs()[0].favorite);
    assert_eq!(after.songs()[0].title, "Этюд 02");
    after.remove(&[1, 2]).unwrap();
    after.remove(&[4]).unwrap();
    let check = Library::open(dir.clone()).unwrap();
    assert!(check.tags(1).is_empty() && !check.checked(2));
    assert_eq!(check.index.details.keys().copied().collect::<Vec<_>>(), [3]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn invalid_group_changes_failed_writes_and_conflicts_leave_all_rows_untouched() {
    let dir = temp("atomic-tags");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=3).map(|n| track(&dir, n)).collect()).unwrap();
    let max = (0..16)
        .map(|i| format!("Тег{i}"))
        .collect::<Vec<_>>()
        .join(",");
    lib.edit_tags(&[2], &max, TagEdit::Add).unwrap();
    lib.edit_tags(&[1], &"🎹".repeat(32), TagEdit::Replace)
        .unwrap();
    let before = lib.index.clone();
    let original = fs::read(&lib.path).unwrap();
    for invalid in [&"🎹".repeat(33), &format!("{max},x"), "a\nb"] {
        assert!(lib.edit_tags(&[1, 2], invalid, TagEdit::Replace).is_err());
    }
    assert!(lib.edit_tags(&[1, 2], ", ,", TagEdit::Replace).is_err());
    assert!(lib.edit_tags(&[1, 2], "Новый", TagEdit::Add).is_err());
    assert!(lib.edit_tags(&[1, 4], "Тег", TagEdit::Replace).is_err());
    assert!(lib.verify(&[1, 4], true).is_err());
    assert!(lib.rename_group(&[1, 2, 4], "Пример").is_err());
    assert!(lib.rename_group(&[1, 2, 1], "Пример").is_err());
    assert!(
        lib.rename_group(&[1, 2], &"a".repeat(MAX_TITLE - 2))
            .is_err()
    );
    assert!(lib.rename_group(&[1, 2], " ").is_err());
    let stage = dir.join("music.pnlib.writing");
    fs::write(&stage, b"locked").unwrap();
    assert!(lib.rename_group(&[1, 2], "Замена").is_err());
    assert!(lib.verify(&[1, 2], true).is_err());
    assert!(lib.edit_tags(&[1, 2], "", TagEdit::Replace).is_err());
    assert_eq!(lib.index, before);
    assert_eq!(fs::read(&lib.path).unwrap(), original);
    fs::remove_file(stage).unwrap();
    let mut other = Library::open(dir.clone()).unwrap();
    other.verify(&[1, 2], true).unwrap();
    assert!(lib.edit_tags(&[1, 2], "Второй", TagEdit::Replace).is_err());
    assert_eq!(lib.index, before);
    assert_eq!(Library::open(dir.clone()).unwrap().index, other.index);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn metadata_block_rejects_missing_ids_duplicates_bad_tags_and_truncation() {
    let dir = temp("corrupt-tags");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=2).map(|n| track(&dir, n)).collect()).unwrap();
    let start = fs::read(&lib.path).unwrap().len() - 32;
    lib.edit_tags(&[1, 2], "a,b", TagEdit::Add).unwrap();
    let mut data = fs::read(&lib.path).unwrap();
    data[start + 15] ^= 1;
    fs::write(&lib.path, &data).unwrap();
    assert!(Library::open(dir.clone()).is_err());
    data[start + 15] ^= 1;
    data.truncate(data.len() - 32);
    assert_eq!(Index::decode(&data, &dir), Some(lib.index));
    for n in start..data.len() {
        assert!(Index::decode(&data[..n], &dir).is_none());
    }
    // Recalculate a valid SHA-256 after each corruption. Structural checks
    // must still reject duplicate tag names, duplicate IDs and unknown IDs.
    for (at, value) in [
        (0, 0),
        (4, 3),
        (12, 2),
        (13, 17),
        (14, 0),
        (15, b','),
        (15, b' '),
        (15, 255),
        (17, b'A'),
        (18, 1),
    ] {
        let mut broken = data.clone();
        broken[start + at] = value;
        broken.extend(sha256(&broken));
        fs::write(&lib.path, broken).unwrap();
        assert!(Library::open(dir.clone()).is_err(), "offset {at}");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ten_thousand_titles_follow_the_callers_order_without_touching_paths() {
    let dir = temp("10k-tags");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=10000).map(|n| track(&dir, n)).collect())
        .unwrap();
    let ids: Vec<_> = lib.songs().iter().rev().map(|s| s.id).collect();
    lib.rename_group(&ids, "Этюд 🎵").unwrap();
    lib.edit_tags(&ids, "Вечер, Finale", TagEdit::Replace)
        .unwrap();
    lib.verify(&ids, true).unwrap();
    let reopened = Library::open(dir.clone()).unwrap();
    for (i, s) in reopened.songs().iter().enumerate() {
        assert_eq!(s.title, format!("Этюд 🎵 {:05}", 10000 - i));
        assert_eq!(s.path, track(&dir, i as u32 + 1).0);
        assert!(reopened.checked(s.id));
        assert_eq!(reopened.tags(s.id), ["Вечер", "Finale"]);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn empty_sets_and_named_membership_preserve_metadata_and_retired_ids() {
    let dir = temp("sets-v3");
    let mut lib = Library::open(dir.clone()).unwrap();
    let empty = lib.create_set(&"🎹".repeat(64), &[]).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    assert!(lib.sets()[0].members.is_empty());
    lib.delete_set(empty).unwrap();
    lib.add((1..=3).map(|n| track(&dir, n)).collect()).unwrap();
    let v1 = fs::read(&lib.path).unwrap();
    lib.verify(&[2], true).unwrap();
    let v2 = fs::read(&lib.path).unwrap();
    let a = lib.create_set("   Этюды   ", &[1, 3, 1]).unwrap();
    let b = lib.create_set("Осень", &[]).unwrap();
    lib.add_to_set(b, &[1, 3, 2]).unwrap();
    lib.rename_set(b, "ОСЕНЬ").unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    assert_eq!(lib.sets()[0].title, "Этюды");
    assert_eq!(lib.sets()[1].title, "ОСЕНЬ");
    assert_eq!(lib.sets()[0].members, BTreeSet::from([1, 3]));
    assert_eq!(lib.sets()[1].members, BTreeSet::from([1, 2, 3]));
    assert!(lib.checked(2));
    let v3 = fs::read(&lib.path).unwrap();
    assert!(v3.starts_with(b"PNMUSIC3"));
    assert_eq!(sha256(&v3[..v3.len() - 32]), digest(&v3));
    for bad in ["  ", "эТЮДы", "Ночь\nДень", &"🎵".repeat(65)] {
        assert!(lib.create_set(bad, &[]).is_err());
        assert!(lib.rename_set(b, bad).is_err());
    }
    assert!(lib.create_set("Новая", &[1, 4]).is_err());
    assert!(lib.add_to_set(a, &[2, 4]).is_err());
    assert!(lib.exclude(a, &[1, 2]).is_err());
    assert!(lib.move_between(a, a, &[1]).is_err());
    assert!(lib.move_between(a, b, &[1, 2]).is_err());
    assert!(lib.move_between(a, 0, &[1]).is_err());
    assert!(lib.delete_set(33).is_err());
    assert!(!lib.can_undo_exclude() && lib.undo_exclude().is_err());
    assert_eq!(fs::read(&lib.path).unwrap(), v3);
    lib.delete_set(a).unwrap();
    lib.delete_set(b).unwrap();
    let mut expected = Index::decode(&v2[..v2.len() - 32], &dir).unwrap();
    expected.next_set = b + 1;
    assert_eq!(Library::open(dir.clone()).unwrap().index, expected);
    lib.verify(&[2], false).unwrap();
    let mut expected = Index::decode(&v1[..v1.len() - 32], &dir).unwrap();
    expected.next_set = b + 1;
    assert_eq!(Library::open(dir.clone()).unwrap().index, expected);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn independent_undos_preserve_existing_links_and_restore_every_byte() {
    let dir = temp("sets-undo");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=3).map(|n| track(&dir, n)).collect()).unwrap();
    let a = lib.create_set("A", &[1, 3]).unwrap();
    let b = lib.create_set("B", &[1, 2]).unwrap();
    let before = fs::read(&lib.path).unwrap();
    lib.move_between(a, b, &[3, 1, 1]).unwrap();
    assert!(lib.sets()[0].members.is_empty());
    assert_eq!(lib.sets()[1].members, BTreeSet::from([1, 2, 3]));
    lib.remove(&[1, 2]).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    assert!(lib.can_undo() && lib.can_undo_exclude());
    lib.undo_exclude().unwrap();
    assert!(lib.can_undo() && !lib.can_undo_exclude());
    assert_eq!(lib.songs().len(), 1);
    lib.undo().unwrap();
    assert_eq!(fs::read(&lib.path).unwrap(), before);
    lib.exclude(a, &[1, 3]).unwrap();
    lib.remove(&[1, 2]).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.undo().unwrap();
    assert!(!lib.can_undo() && lib.can_undo_exclude());
    lib.undo_exclude().unwrap();
    assert_eq!(fs::read(&lib.path).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn explicit_destination_add_survives_move_undo_and_restart() {
    let dir = temp("sets-explicit-destination");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=5).map(|n| track(&dir, n)).collect()).unwrap();
    let a = lib.create_set("A", &[1, 2, 3, 4]).unwrap();
    let b = lib.create_set("B", &[1, 5]).unwrap();
    let c = lib.create_set("C", &[]).unwrap();
    lib.move_between(a, b, &[1, 2, 3, 4]).unwrap();
    let before = fs::read(&lib.path).unwrap();
    let stage = dir.join("music.pnlib.writing");
    fs::write(&stage, b"other writer").unwrap();
    assert!(lib.add_to_set(b, &[2]).is_err());
    assert_eq!(fs::read(&lib.path).unwrap(), before);
    assert_eq!(fs::read(&stage).unwrap(), b"other writer");
    fs::remove_file(stage).unwrap();

    // Existing destination link 1, explicitly retained link 2, and
    // unrelated C must all survive; only the unconfirmed link 3 is undone.
    lib.add_to_set(b, &[1, 2, 2]).unwrap();
    lib.add_to_set(c, &[3]).unwrap();
    lib.add_to_set(a, &[4]).unwrap();
    lib.remove(&[5]).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    assert!(lib.can_undo() && lib.can_undo_exclude());
    lib.undo_exclude().unwrap();
    lib.undo().unwrap();
    let lib = Library::open(dir.clone()).unwrap();
    assert_eq!(lib.sets()[0].members, BTreeSet::from([1, 2, 3, 4]));
    assert_eq!(lib.sets()[1].members, BTreeSet::from([1, 2, 4, 5]));
    assert_eq!(lib.sets()[2].members, BTreeSet::from([3]));
    assert!(!lib.can_undo() && !lib.can_undo_exclude());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn expiring_deleted_songs_and_partial_restores_keep_only_valid_undo_links() {
    let dir = temp("sets-expire");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=5).map(|n| track(&dir, n)).collect()).unwrap();
    let a = lib.create_set("A", &[1, 2, 3, 4]).unwrap();
    let b = lib.create_set("B", &[2]).unwrap();
    lib.move_between(a, b, &[1, 2, 3, 4]).unwrap();
    lib.remove(&[1, 2]).unwrap();
    lib.add(vec![track(&dir, 2)]).unwrap();
    lib.remove(&[5]).unwrap();
    lib.add_to_set(a, &[4]).unwrap();
    lib.rename_set(a, "Новое").unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.undo_exclude().unwrap();
    assert_eq!(lib.sets()[0].members, BTreeSet::from([2, 3, 4]));
    assert_eq!(lib.sets()[1].members, BTreeSet::from([2, 4]));
    lib.move_between(a, b, &[3]).unwrap();
    lib.delete_set(b).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.undo_exclude().unwrap();
    assert_eq!(lib.sets()[0].members, BTreeSet::from([2, 3, 4]));
    lib.exclude(a, &[3]).unwrap();
    lib.delete_set(a).unwrap();
    assert!(!lib.can_undo_exclude() && lib.can_undo());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn failed_set_writes_do_not_mutate_membership_or_the_previous_undo() {
    let dir = temp("sets-atomic");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=3).map(|n| track(&dir, n)).collect()).unwrap();
    let a = lib.create_set("A", &[1, 2]).unwrap();
    let b = lib.create_set("B", &[2, 3]).unwrap();
    lib.exclude(a, &[1]).unwrap();
    let before = lib.index.clone();
    let file = fs::read(&lib.path).unwrap();
    let stage = dir.join("music.pnlib.writing");
    fs::write(&stage, b"partial").unwrap();
    lib.add_to_set(b, &[2]).unwrap();
    assert!(lib.move_between(a, b, &[2]).is_err());
    assert!(lib.undo_exclude().is_err());
    assert!(lib.delete_set(a).is_err());
    assert_eq!(lib.index, before);
    assert_eq!(fs::read(&lib.path).unwrap(), file);
    fs::remove_file(stage).unwrap();
    let mut other = Library::open(dir.clone()).unwrap();
    other.move_between(b, a, &[3]).unwrap();
    assert!(lib.undo_exclude().is_err());
    assert!(lib.rename_set(b, "Замена").is_err());
    assert_eq!(lib.index, before);
    assert_eq!(Library::open(dir.clone()).unwrap().index, other.index);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn deleting_the_last_set_keeps_its_id_retired_after_restart() {
    let dir = temp("set-id-highwater");
    let mut lib = Library::open(dir.clone()).unwrap();
    // The old empty representation remains readable and allocates its first ID.
    let old = lib.index.encode(&dir).unwrap();
    assert_eq!(&old[..8], MAGIC);
    assert_eq!(
        Index::decode(&old[..old.len() - 32], &dir)
            .unwrap()
            .next_set,
        1
    );
    let first = lib.create_set("Повторяемое название", &[]).unwrap();
    lib.delete_set(first).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    assert!(lib.sets().is_empty());
    assert_eq!(lib.index.next_set, first + 1);
    let second = lib.create_set("Повторяемое название", &[]).unwrap();
    assert_eq!(second, first + 1);
    lib.delete_set(second).unwrap();
    let reopened = Library::open(dir.clone()).unwrap();
    assert_eq!(reopened.index.next_set, second + 1);
    let mut exhausted = reopened.index.clone();
    exhausted.next_set = u64::MAX;
    let encoded = exhausted.encode(&dir).unwrap();
    fs::write(&lib.path, encoded).unwrap();
    let mut exhausted = Library::open(dir.clone()).unwrap();
    let before = fs::read(&exhausted.path).unwrap();
    assert!(exhausted.create_set("Не переиспользовать", &[]).is_err());
    assert_eq!(fs::read(&exhausted.path).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rehashed_invalid_set_ids_titles_members_and_undo_are_rejected() {
    let dir = temp("sets-corrupt");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=3).map(|n| track(&dir, n)).collect()).unwrap();
    let start = fs::read(&lib.path).unwrap().len() - 32;
    let a = lib.create_set("A", &[1, 2]).unwrap();
    let b = lib.create_set("B", &[3]).unwrap();
    lib.move_between(a, b, &[2]).unwrap();
    let mut data = fs::read(&lib.path).unwrap();
    data.truncate(data.len() - 32);
    for n in start..data.len() {
        assert!(Index::decode(&data[..n], &dir).is_none());
    }
    // Four bytes of empty metadata, next set ID, count, A={1}, B={2,3},
    // then the inverse move from B to A for song 2.
    for (at, value) in [
        (4, 2),
        (12, 0),
        (13, 2),
        (16, 0),
        (28, 0xff),
        (29, 4),
        (33, 4),
        (41, 1),
        (53, b'a'),
        (58, 1),
        (66, 2),
        (74, 0),
        (74, 3),
        (82, 1),
        (82, 0),
        (90, 0),
        (94, 1),
        (102, 2),
        (106, 3),
    ] {
        let mut bad = data.clone();
        bad[start + at] = value;
        bad.extend(sha256(&bad));
        fs::write(&lib.path, bad).unwrap();
        assert!(Library::open(dir.clone()).is_err(), "offset {at}");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn set_and_total_link_limits_are_atomic_including_hidden_members() {
    let dir = temp("sets-limits");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=1000).map(|n| track(&dir, n)).collect())
        .unwrap();
    // Build the near-limit fixture in memory to avoid hundreds of fsyncs.
    let mut index = lib.index.clone();
    for i in 1..=SET_LIMIT {
        index.sets.push(Set {
            id: i as Id,
            title: i.to_string(),
            members: if i <= 100 {
                (1..=1000).collect()
            } else {
                BTreeSet::new()
            },
        });
    }
    index.next_set = SET_LIMIT as Id + 1;
    lib.commit(index).unwrap();
    lib.remove(&[1000]).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    assert_eq!(lib.sets().len(), SET_LIMIT);
    let before = fs::read(&lib.path).unwrap();
    assert!(lib.create_set("Ещё", &[]).is_err());
    assert_eq!(lib.add_to_set(101, &[1]).unwrap_err(), LINK_FULL);
    assert_eq!(
        lib.plan_merge(&[], &[group("Ещё", &[])]).unwrap_err(),
        SET_FULL
    );
    assert_eq!(
        lib.plan_merge(&[incoming(&dir, 1)], &[group("101", &[0])])
            .unwrap_err(),
        LINK_FULL
    );
    assert_eq!(fs::read(&lib.path).unwrap(), before);
    lib.move_between(1, 101, &[1]).unwrap();
    lib.undo_exclude().unwrap();
    assert_eq!(fs::read(&lib.path).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

fn incoming(dir: &Path, n: u32) -> Incoming {
    Incoming {
        path: dir.join(format!("Импорт {n}.mid")),
        digest: sha256(&n.to_le_bytes()),
        title: format!("Вариант {n}"),
        favorite: true,
        checked: true,
        tags: vec!["Ночной этюд".into()],
    }
}

fn group(name: &str, rows: &[usize]) -> Membership {
    Membership {
        name: name.into(),
        rows: rows.to_vec(),
    }
}

#[test]
fn merge_planning_is_read_only_and_duplicate_rows_share_one_id() {
    let dir = temp("merge");
    let mut lib = Library::open(dir.clone()).unwrap();
    assert_eq!(lib.directory(), dir);
    let a = incoming(&dir, 1);
    let mut duplicate = a.clone();
    duplicate.path = dir.join("Вторая копия.mid");
    duplicate.title = "Не использовать".into();
    duplicate.tags.clear();
    let rows = [a.clone(), incoming(&dir, 2), duplicate];
    let sets = [
        group("Сцена", &[2]),
        group("сцена", &[0, 1]),
        group("Пустая", &[]),
    ];
    let plan = lib.clone().plan_merge(&rows, &sets).unwrap();
    assert_eq!(
        (plan.added, plan.existing, plan.created_sets, plan.conflicts),
        (2, 1, 2, 0)
    );
    assert_eq!(plan.install, [true, true, false]);
    assert!(!dir.exists() && lib.songs().is_empty());
    fs::create_dir(&dir).unwrap();
    for n in 1u32..=2 {
        fs::write(&rows[n as usize - 1].path, n.to_le_bytes()).unwrap();
    }
    lib.apply_merge(plan).unwrap();
    let mut again = Library::open(dir.clone()).unwrap();
    assert_eq!(again.songs().len(), 2);
    assert_eq!(again.songs()[0].title, a.title);
    assert_eq!(again.songs()[0].path, a.path);
    assert!(again.checked(1) && again.songs()[0].favorite);
    assert_eq!(again.tags(1), a.tags);
    assert_eq!(again.sets()[0].title, "Сцена");
    assert_eq!(again.sets()[0].members, BTreeSet::from([1, 2]));
    assert!(again.sets()[1].members.is_empty());
    let before = fs::read(&again.path).unwrap();
    let plan = again.plan_merge(&rows, &sets).unwrap();
    assert_eq!(
        (plan.added, plan.existing, plan.created_sets, plan.conflicts),
        (0, 3, 0, 0)
    );
    assert_eq!(plan.install, [false; 3]);
    again.apply_merge(plan).unwrap();
    assert_eq!(fs::read(&again.path).unwrap(), before);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn merge_reconnects_only_bad_or_missing_sources_and_restores_local_edits() {
    let dir = temp("merge-local");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=5).map(|i| track(&dir, i)).collect()).unwrap();
    for n in [1u32, 2, 3] {
        let path = track(&dir, n).0;
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, n.to_le_bytes()).unwrap();
    }
    fs::write(track(&dir, 2).0, b"changed").unwrap();
    lib.rename(4, "Моя пьеса").unwrap();
    lib.edit_tags(&[1, 4], "Свой тег", TagEdit::Replace)
        .unwrap();
    lib.create_set("Старая", &[1, 3, 4, 5]).unwrap();
    lib.remove(&[3, 4, 5]).unwrap();
    let rows: Vec<_> = (1..=4).map(|i| incoming(&dir, i)).collect();
    let plan = lib.plan_merge(&rows, &[group("СТАРАЯ", &[1])]).unwrap();
    assert_eq!(plan.install, [false, true, false, true]);
    assert_eq!(
        (plan.added, plan.existing, plan.conflicts, plan.created_sets),
        (2, 2, 4, 0)
    );
    for n in [2u32, 4] {
        fs::write(incoming(&dir, n).path, n.to_le_bytes()).unwrap();
    }
    lib.apply_merge(plan).unwrap();
    let mut again = Library::open(dir.clone()).unwrap();
    assert_eq!(fs::read(track(&dir, 2).0).unwrap(), b"changed");
    assert_eq!(again.songs()[0].path, track(&dir, 1).0);
    assert_eq!(again.songs()[1].path, rows[1].path);
    assert_eq!(again.songs()[2].path, track(&dir, 3).0);
    assert_eq!(again.songs()[3].path, rows[3].path);
    assert_eq!(again.songs()[3].title, "Моя пьеса");
    assert_eq!(again.tags(4), ["Свой тег"]);
    assert!(!again.checked(4) && !again.songs()[3].favorite);
    again.undo().unwrap();
    assert_eq!(again.songs()[4].id, 5);
    assert_eq!(again.sets()[0].members, BTreeSet::from([1, 2, 3, 4, 5]));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn merge_preserves_independent_undo_and_explicitly_imported_links() {
    let dir = temp("merge-undo");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=4).map(|i| track(&dir, i)).collect()).unwrap();
    let a = lib.create_set("A", &[1, 2, 3]).unwrap();
    let b = lib.create_set("B", &[]).unwrap();
    lib.move_between(a, b, &[1, 2, 3]).unwrap();
    lib.remove(&[4]).unwrap();
    let rows = [incoming(&dir, 1), incoming(&dir, 2)];
    let plan = lib
        .plan_merge(&rows, &[group("a", &[0]), group("b", &[1])])
        .unwrap();
    lib.apply_merge(plan).unwrap();
    let mut again = Library::open(dir.clone()).unwrap();
    assert!(again.can_undo() && again.can_undo_exclude());
    again.undo_exclude().unwrap();
    again.undo().unwrap();
    assert_eq!(again.sets()[0].members, BTreeSet::from([1, 2, 3]));
    assert_eq!(again.sets()[1].members, BTreeSet::from([1, 2]));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stale_merge_cannot_replace_another_library_or_later_changes() {
    let dir = temp("merge-conflict");
    let mut lib = Library::open(dir.clone()).unwrap();
    let rows = [incoming(&dir, 1)];
    let mut elsewhere = Library::open(dir.join("elsewhere")).unwrap();
    let plan = lib.clone().plan_merge(&rows, &[]).unwrap();
    assert_eq!(elsewhere.apply_merge(plan).unwrap_err(), CONFLICT);
    assert!(!dir.exists());
    let stale = lib.clone().plan_merge(&rows, &[]).unwrap();
    lib.add(vec![track(&dir, 2)]).unwrap();
    assert_eq!(lib.apply_merge(stale).unwrap_err(), CONFLICT);
    let plan = lib.plan_merge(&rows, &[]).unwrap();
    let noop = lib.plan_merge(&[], &[]).unwrap();
    let mut writer = Library::open(dir.clone()).unwrap();
    writer.rename(1, "Сохраняем новое название").unwrap();
    let current = fs::read(&lib.path).unwrap();
    assert_eq!(lib.apply_merge(plan).unwrap_err(), CONFLICT);
    assert_eq!(lib.apply_merge(noop).unwrap_err(), CONFLICT);
    assert_eq!(fs::read(&lib.path).unwrap(), current);
    assert_eq!(lib.songs().len(), 1);
    assert!(!dir.join("music.pnlib.writing").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn invalid_merge_never_truncates_or_partially_applies_groups() {
    let dir = temp("merge-invalid");
    let lib = Library::open(dir.clone()).unwrap();
    let first = incoming(&dir, 1);
    let mut second = incoming(&dir, 2);
    second.path = first.path.clone();
    assert!(lib.plan_merge(&[first.clone(), second], &[]).is_err());
    let rows = [first];
    for invalid in [
        group("Сбой", &[1]),
        group(&"я".repeat(65), &[]),
        group(" ", &[]),
    ] {
        assert!(
            lib.plan_merge(&rows, &[group("До", &[0]), invalid])
                .is_err()
        );
    }
    for tags in [
        vec!["Я".repeat(33)],
        vec!["a,b".into()],
        vec!["а".into(), "А".into()],
        (0..=TAG_LIMIT).map(|n| n.to_string()).collect(),
    ] {
        let mut bad = rows[0].clone();
        bad.tags = tags;
        assert_eq!(
            lib.plan_merge(&[rows[0].clone(), bad], &[]).unwrap_err(),
            BAD_TAG
        );
    }
    let too_many = (0..=SET_LIMIT)
        .map(|n| group(&n.to_string(), &[]))
        .collect::<Vec<_>>();
    assert_eq!(lib.plan_merge(&rows, &too_many).unwrap_err(), SET_FULL);
    assert_eq!(
        lib.plan_merge(&rows, &[group("Для сцены", &vec![0; LINK_LIMIT + 1])])
            .unwrap_err(),
        LINK_FULL
    );
    assert!(lib.songs().is_empty() && !dir.exists());
}

#[test]
fn saving_visible_order_is_atomic_and_preserves_legacy_unordered_constructor() {
    let dir = temp("save-visible-order");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=5).map(|n| track(&dir, n)).collect()).unwrap();
    let unordered = lib.create_set("A", &[5, 2, 3]).unwrap();
    assert_eq!(lib.ordered_ids(Some(unordered)), [2, 3, 5]);
    let canonical = lib.create_set_from_visible("B", &[1, 2, 2, 3]).unwrap();
    assert_eq!(lib.ordered_ids(Some(canonical)), [1, 2, 3]);
    assert!(lib.index.orders.is_empty());
    let old = fs::read(&lib.path).unwrap();
    let stage = dir.join("music.pnlib.writing");
    fs::write(&stage, b"other writer").unwrap();
    assert!(lib.create_set_from_visible("C", &[5, 3, 2, 5]).is_err());
    assert_eq!(fs::read(&lib.path).unwrap(), old);
    assert_eq!(fs::read(&stage).unwrap(), b"other writer");
    fs::remove_file(stage).unwrap();
    assert!(lib.create_set_from_visible("C", &[5, 99]).is_err());
    assert_eq!(fs::read(&lib.path).unwrap(), old);

    let c = lib.create_set_from_visible("C", &[5, 3, 2, 5]).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    assert_eq!(lib.ordered_ids(Some(c)), [5, 3, 2]);
    assert_eq!(lib.ordered_ids(None), [1, 2, 3, 4, 5]);
    assert_eq!(&fs::read(&lib.path).unwrap()[..8], ORDERED);
    let saved = fs::read(&lib.path).unwrap();
    lib.remove(&[3]).unwrap();
    lib = Library::open(dir.clone()).unwrap();
    assert_eq!(lib.ordered_ids(Some(c)), [5, 2]);
    lib.undo().unwrap();
    assert_eq!(fs::read(&lib.path).unwrap(), saved);
    lib.delete_set(c).unwrap();
    assert!(lib.index.orders.is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn manual_order_is_local_to_each_list_and_reverts_to_the_exact_legacy_schema() {
    let dir = temp("manual-order");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=4).map(|n| track(&dir, n)).collect()).unwrap();
    for schema in [MAGIC, ANNOTATED, WITH_SETS] {
        if schema == ANNOTATED {
            lib.verify(&[1], true).unwrap();
        }
        if schema == WITH_SETS {
            lib.create_set("Утро", &[4, 1, 2]).unwrap();
            lib.create_set("Вечер", &[2, 1, 4]).unwrap();
        }
        let before = fs::read(&lib.path).unwrap();
        assert_eq!(&before[..8], schema);
        lib.shift_song(None, 2, false).unwrap();
        assert_eq!(&fs::read(&lib.path).unwrap()[..8], ORDERED);
        assert_eq!(lib.ordered_ids(None), [2, 1, 3, 4]);
        assert_eq!(
            lib.songs().iter().map(|s| s.id).collect::<Vec<_>>(),
            [1, 2, 3, 4]
        );
        let mut reload = Library::open(dir.clone()).unwrap();
        assert_eq!(reload.index, lib.index);
        if schema == WITH_SETS {
            assert_eq!(reload.ordered_ids(Some(1)), [1, 2, 4]);
            reload.shift_song(Some(1), 2, true).unwrap();
            reload.shift_song(Some(2), 1, true).unwrap();
            reload = Library::open(dir.clone()).unwrap();
            assert_eq!(reload.ordered_ids(Some(1)), [1, 4, 2]);
            assert_eq!(reload.ordered_ids(Some(2)), [2, 1, 4]);
            assert_eq!(reload.ordered_ids(None), [2, 1, 3, 4]);
            reload.shift_song(Some(1), 2, false).unwrap();
            reload.shift_song(Some(2), 1, false).unwrap();
        }
        reload.shift_song(None, 2, true).unwrap();
        assert_eq!(fs::read(&lib.path).unwrap(), before);
        lib = reload;
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn manual_order_skip_hidden_slots_and_undo_in_either_sequence() {
    let dir = temp("hidden-slots");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=5).map(|n| track(&dir, n)).collect()).unwrap();
    let a = lib.create_set("Источник", &[1, 2, 3, 4]).unwrap();
    let b = lib.create_set("Цель", &[2, 5]).unwrap();
    lib.shift_song(None, 1, true).unwrap();
    lib.shift_song(Some(a), 4, false).unwrap();
    lib.shift_song(Some(b), 2, true).unwrap();
    let before = fs::read(&lib.path).unwrap();
    for deletion_first in [true, false] {
        lib.move_between(a, b, &[2, 4]).unwrap();
        lib.remove(&[1, 2]).unwrap();
        lib = Library::open(dir.clone()).unwrap();
        assert_eq!(lib.ordered_ids(Some(a)), [3]);
        assert_eq!(lib.ordered_ids(Some(b)), [5, 4]);
        assert_eq!(lib.ordered_ids(None), [3, 4, 5]);
        if deletion_first {
            lib.undo().unwrap();
            lib = Library::open(dir.clone()).unwrap();
            lib.undo_exclude().unwrap();
        } else {
            lib.undo_exclude().unwrap();
            lib = Library::open(dir.clone()).unwrap();
            lib.undo().unwrap();
        }
        assert_eq!(fs::read(&lib.path).unwrap(), before);
    }
    lib.remove(&[1]).unwrap();
    lib.exclude(a, &[4]).unwrap();
    lib.shift_song(None, 2, true).unwrap();
    lib.shift_song(Some(a), 3, false).unwrap();
    lib = Library::open(dir.clone()).unwrap();
    lib.undo().unwrap();
    lib.undo_exclude().unwrap();
    assert_eq!(lib.ordered_ids(None), [3, 1, 2, 4, 5]);
    assert_eq!(lib.ordered_ids(Some(a)), [1, 3, 4, 2]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn manual_order_forgets_expired_links_and_appends_only_new_members() {
    let dir = temp("order-expiry");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=5).map(|n| track(&dir, n)).collect()).unwrap();
    let a = lib.create_set("Выбор", &[1, 2, 4]).unwrap();
    lib.shift_song(Some(a), 4, false).unwrap();
    lib.shift_song(None, 2, true).unwrap();
    lib.add_to_set(a, &[1, 3]).unwrap();
    lib.add(vec![track(&dir, 6)]).unwrap();
    assert_eq!(lib.ordered_ids(Some(a)), [1, 4, 2, 3]);
    assert_eq!(lib.ordered_ids(None), [1, 3, 2, 4, 5, 6]);
    lib.exclude(a, &[4]).unwrap();
    lib.exclude(a, &[2]).unwrap();
    lib.remove(&[3]).unwrap();
    lib.remove(&[5]).unwrap();
    lib = Library::open(dir.clone()).unwrap();
    lib.undo().unwrap();
    lib.undo_exclude().unwrap();
    assert_eq!(lib.ordered_ids(Some(a)), [1, 2]);
    assert_eq!(lib.ordered_ids(None), [1, 2, 4, 5, 6]);
    assert!(lib.index.orders.is_empty());
    lib.shift_song(Some(a), 1, true).unwrap();
    lib.delete_set(a).unwrap();
    let new = lib.create_set("Без прежнего порядка", &[2, 1]).unwrap();
    assert_eq!(lib.ordered_ids(Some(new)), [1, 2]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn manual_order_rejects_boundaries_unknown_rows_and_stale_writes() {
    let dir = temp("order-stale");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=3).map(|n| track(&dir, n)).collect()).unwrap();
    let set = lib.create_set("Первая", &[2, 3]).unwrap();
    let before = lib.index.clone();
    let bytes = fs::read(&lib.path).unwrap();
    for (owner, id, down) in [
        (None, 1, false),
        (None, 3, true),
        (Some(set), 2, false),
        (Some(set), 3, true),
        (Some(set), 1, true),
        (Some(0), 1, true),
        (Some(2), 1, false),
        (None, 9, true),
    ] {
        assert!(lib.shift_song(owner, id, down).is_err());
    }
    assert!(lib.ordered_ids(Some(0)).is_empty());
    assert_eq!(lib.index, before);
    assert_eq!(fs::read(&lib.path).unwrap(), bytes);
    let mut other = Library::open(dir.clone()).unwrap();
    other.shift_song(None, 1, true).unwrap();
    assert_eq!(lib.shift_song(Some(set), 2, true).unwrap_err(), CONFLICT);
    assert_eq!(lib.index, before);
    assert_eq!(Library::open(dir.clone()).unwrap().index, other.index);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn merge_imports_row_order_for_new_sets_and_keeps_local_order_on_reimport() {
    let dir = temp("order-import");
    let mut lib = Library::open(dir.clone()).unwrap();
    let rows: Vec<_> = (1..=4).map(|n| incoming(&dir, n)).collect();
    fs::create_dir_all(&dir).unwrap();
    let plan = lib
        .plan_merge(&rows, &[group("Программа", &[3, 0, 1, 3])])
        .unwrap();
    for n in 1u32..=4 {
        fs::write(&rows[n as usize - 1].path, n.to_le_bytes()).unwrap();
    }
    lib.apply_merge(plan).unwrap();
    lib = Library::open(dir.clone()).unwrap();
    assert_eq!(lib.ordered_ids(Some(1)), [4, 1, 2]);
    lib.shift_song(None, 2, true).unwrap();
    lib.shift_song(Some(1), 1, true).unwrap();
    let reordered = [
        rows[1].clone(),
        rows[3].clone(),
        rows[2].clone(),
        rows[0].clone(),
    ];
    let groups = [
        group("программа", &[3, 1, 2, 0]),
        group("Новая", &[2, 3, 0]),
    ];
    let plan = lib.plan_merge(&reordered, &groups).unwrap();
    lib.apply_merge(plan).unwrap();
    lib = Library::open(dir.clone()).unwrap();
    assert_eq!(lib.ordered_ids(None), [1, 3, 2, 4]);
    assert_eq!(lib.ordered_ids(Some(1)), [4, 2, 1, 3]);
    assert_eq!(lib.ordered_ids(Some(2)), [3, 1, 2]);
    let saved = fs::read(&lib.path).unwrap();
    let plan = lib.plan_merge(&reordered, &groups).unwrap();
    lib.apply_merge(plan).unwrap();
    assert_eq!(fs::read(&lib.path).unwrap(), saved);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn manual_order_rejects_rehashed_wrong_owners_and_non_permutations() {
    let dir = temp("order-corrupt");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=3).map(|n| track(&dir, n)).collect()).unwrap();
    let set = lib.create_set("Первая", &[1, 3]).unwrap();
    let start = fs::read(&lib.path).unwrap().len() - 32;
    lib.shift_song(None, 1, true).unwrap();
    lib.shift_song(Some(set), 1, true).unwrap();
    let mut data = fs::read(&lib.path).unwrap();
    data.truncate(data.len() - 32);
    // u32 count, global [2,1,3], set 1 [3,1].
    assert_eq!(data.len() - start, 68);
    for n in start..data.len() {
        assert!(Index::decode(&data[..n], &dir).is_none());
    }
    for (at, value) in [
        (0, 0),
        (0, 3),
        (4, 2),
        (12, 255),
        (16, 1),
        (24, 7),
        (40, 0),
        (40, 2),
        (48, 3),
        (52, 2),
        (60, 3),
    ] {
        let mut corrupt = data.clone();
        corrupt[start + at] = value;
        corrupt.extend(sha256(&corrupt));
        fs::write(&lib.path, corrupt).unwrap();
        assert!(Library::open(dir.clone()).is_err(), "offset {at}");
    }
    data[start + 16] = 1;
    data[start + 24] = 2;
    assert!(Index::decode(&data, &dir).is_none());
    fs::remove_dir_all(dir).unwrap();
}

fn snapshot(text: &str) -> Vec<u8> {
    use pianino_midi::project_file::writing::{Draft, encode_loose};
    encode_loose(&Draft {
        dialect: pianino_midi::project_file::writing::Dialect::StudioV1,
        text: text.into(),
        anchor: 0,
        caret: text.len(),
        top: 0,
        resume: true,
    })
    .unwrap()
}

fn files(dir: &Path) -> BTreeSet<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect()
}

#[test]
fn snapshots_keep_local_identity_order_and_each_previous_file() {
    let dir = temp("snapshot");
    let mut lib = Library::open(dir.clone()).unwrap();
    let a = snapshot("[qw");
    let b = snapshot("[qwe]");
    let id = lib.save_snapshot(&a, " Первая ", None, None).unwrap();
    let first = lib.songs()[0].path.clone();
    assert_eq!(first.parent(), Some(dir.as_path()));
    assert_eq!(first.extension().unwrap(), "pianino");
    assert_eq!(fs::read(&first).unwrap(), a);
    lib.add(vec![track(&dir, 3)]).unwrap();
    let set = lib.create_set("Вечер", &[2]).unwrap();
    lib.rename(id, "Моё имя").unwrap();
    lib.favorite(&[id], true).unwrap();
    lib.edit_tags(&[id], "Оперы", TagEdit::Add).unwrap();
    lib.verify(&[id], true).unwrap();
    let before = files(&dir);
    assert_eq!(lib.save_snapshot(&a, "Дубль", None, Some(set)).unwrap(), id);
    assert_eq!(files(&dir), before);
    assert!(lib.checked(id));
    assert_eq!(lib.ordered_ids(Some(set)), [id, 2]);
    lib.shift_song(None, id, true).unwrap();
    lib.shift_song(Some(set), id, true).unwrap();
    let other = lib.create_set("Соло", &[]).unwrap();
    assert_eq!(
        lib.save_snapshot(&b, "Другой заголовок", Some((id, sha256(&a))), Some(other))
            .unwrap(),
        id
    );
    let again = Library::open(dir.clone()).unwrap();
    assert_eq!(again.index, lib.index);
    let saved = &again.songs()[0];
    assert_eq!(saved.id, id);
    assert_eq!(saved.title, "Моё имя");
    assert!(saved.favorite && !again.checked(id));
    assert_eq!(again.tags(id), ["Оперы"]);
    assert_eq!(saved.digest, sha256(&b));
    assert_ne!(saved.path, first);
    assert_eq!(fs::read(first).unwrap(), a);
    assert_eq!(fs::read(&saved.path).unwrap(), b);
    assert_eq!(again.ordered_ids(None), [2, id]);
    assert_eq!(again.ordered_ids(Some(set)), [2, id]);
    assert_eq!(again.ordered_ids(Some(other)), [id]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn saving_from_external_file_never_writes_to_it_or_steals_another_digest() {
    let dir = temp("bound");
    let mut lib = Library::open(dir.join("music")).unwrap();
    let input = dir.join("Мой проект.pianino");
    let a = snapshot("q");
    let b = snapshot("w");
    let c = snapshot("e");
    fs::create_dir(&dir).unwrap();
    fs::write(&input, &a).unwrap();
    lib.add(vec![(input.clone(), sha256(&a))]).unwrap();
    let id = lib.save_snapshot(&b, "Другая", None, None).unwrap();
    let bound = Some((1, sha256(&a)));
    assert!(lib.save_snapshot(&b, "Дубль", bound, None).is_err());
    lib.remove(&[id]).unwrap();
    let before = files(lib.directory());
    let index = lib.index.clone();
    assert!(lib.save_snapshot(&b, "Дубль", bound, None).is_err());
    assert!(
        lib.save_snapshot(&c, "Другая", Some((1, sha256(&b))), None)
            .is_err()
    );
    assert!(
        lib.save_snapshot(&c, "Другая", Some((id, sha256(&b))), None)
            .is_err()
    );
    assert!(lib.save_snapshot(&c, "Другая", bound, Some(999)).is_err());
    assert!(lib.save_snapshot(&c, "  ", None, None).is_err());
    fs::write(&input, b"outside edit").unwrap();
    assert_eq!(
        lib.save_snapshot(&c, "Другая", bound, None).unwrap_err(),
        OLD_SOURCE
    );
    assert_eq!(fs::read(&input).unwrap(), b"outside edit");
    fs::remove_file(&input).unwrap();
    assert_eq!(
        lib.save_snapshot(&c, "Другая", bound, None).unwrap_err(),
        OLD_SOURCE
    );
    assert_eq!(files(lib.directory()), before);
    assert_eq!(lib.index, index);
    fs::write(&input, &a).unwrap();
    assert_eq!(lib.save_snapshot(&c, "Другая", bound, None).unwrap(), 1);
    assert_eq!(fs::read(&input).unwrap(), a);
    assert_eq!(lib.songs()[0].path.parent(), Some(lib.directory()));
    assert_eq!(lib.save_snapshot(&b, "Копия", None, None).unwrap(), id);
    assert!(!lib.can_undo());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snapshot_rolls_back_on_failed_publish_and_foreign_revision() {
    let dir = temp("rollback");
    let mut lib = Library::open(dir.clone()).unwrap();
    let a = snapshot("q");
    let b = snapshot("w");
    let id = lib.save_snapshot(&a, "Тема", None, None).unwrap();
    let set = lib.create_set("Соло", &[]).unwrap();
    let mut stale = lib.clone();
    let before = lib.index.clone();
    let stage = dir.join("music.pnlib.writing");
    fs::write(&stage, b"foreign").unwrap();
    let listing = files(&dir);
    let bound = Some((id, sha256(&a)));
    for assoc in [None, bound] {
        assert!(lib.save_snapshot(&b, "Тема", assoc, Some(set)).is_err());
        assert_eq!(lib.index, before);
        assert_eq!(files(&dir), listing);
        assert_eq!(Library::open(dir.clone()).unwrap().index, before);
        assert_eq!(fs::read(&stage).unwrap(), b"foreign");
    }
    fs::remove_file(stage).unwrap();
    lib.rename(id, "Изменено другим окном").unwrap();
    let listing = files(&dir);
    assert_eq!(
        stale
            .save_snapshot(&b, "Тема", bound, Some(set))
            .unwrap_err(),
        CONFLICT
    );
    assert_eq!(stale.index, before);
    assert_eq!(files(&dir), listing);
    assert_eq!(Library::open(dir.clone()).unwrap().index, lib.index);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snapshot_repairs_missing_unbound_copy_and_resolves_only_its_exclusion() {
    let dir = temp("repair");
    let mut lib = Library::open(dir.clone()).unwrap();
    let a = snapshot("q");
    let id = lib.save_snapshot(&a, "Тема", None, None).unwrap();
    let old = lib.songs()[0].path.clone();
    lib.add(vec![track(&dir, 3)]).unwrap();
    let set = lib.create_set("Соло", &[id, 2]).unwrap();
    lib.exclude(set, &[id, 2]).unwrap();
    lib.remove(&[id]).unwrap();
    fs::remove_file(&old).unwrap();
    assert_eq!(lib.save_snapshot(&a, "Дубль", None, Some(set)).unwrap(), id);
    assert!(!old.exists());
    assert_eq!(fs::read(&lib.songs()[0].path).unwrap(), a);
    assert_eq!(lib.ordered_ids(Some(set)), [id]);
    let mut again = Library::open(dir.clone()).unwrap();
    again.undo_exclude().unwrap();
    assert_eq!(again.ordered_ids(Some(set)), [id, 2]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn relink_requires_matching_bytes_format_and_an_unoccupied_path() {
    let dir = temp("relink");
    let mut lib = Library::open(dir.clone()).unwrap();
    let old = dir.join("one.mid");
    let other = dir.join("other.mid");
    let renamed = dir.join("Новая.MIDI");
    lib.add(vec![
        (old.clone(), sha256(b"same")),
        (other.clone(), sha256(b"other")),
    ])
    .unwrap();
    lib.favorite(&[1], true).unwrap();
    lib.verify(&[1], true).unwrap();
    lib.edit_tags(&[1], "Этюд", TagEdit::Add).unwrap();
    lib.create_set("Соло", &[1]).unwrap();
    let wrong = renamed.with_extension("txt");
    fs::write(&other, b"same").unwrap();
    fs::write(&wrong, b"same").unwrap();
    assert!(lib.relink(1, other.clone()).is_err());
    lib.remove(&[2]).unwrap();
    let mut expected = lib.index.clone();
    for path in [&other, &wrong, &renamed, &dir] {
        assert!(lib.relink(1, path.clone()).is_err());
    }
    fs::write(&renamed, b"wrong").unwrap();
    assert!(lib.relink(1, renamed.clone()).is_err());
    fs::write(&renamed, b"same").unwrap();
    assert!(lib.relink(999, renamed.clone()).is_err());
    assert_eq!(lib.index, expected);
    assert_eq!(Library::open(dir.clone()).unwrap().index, expected);
    lib.relink(1, renamed.clone()).unwrap();
    expected.songs[0].path = renamed;
    assert_eq!(Library::open(dir.clone()).unwrap().index, expected);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn imported_sidecars_cannot_be_detached_by_update_or_relink() {
    let dir = temp("sidecar");
    let mut lib = Library::open(dir.clone()).unwrap();
    let a = snapshot("q");
    let hash = sha256(&a);
    let base: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    let imports = dir.join("pn-import-test");
    let path = imports.join(format!("{base}.pianino"));
    fs::create_dir_all(&imports).unwrap();
    fs::write(&path, &a).unwrap();
    fs::write(path.with_extension("info"), b"details").unwrap();
    lib.add(vec![(path.clone(), hash)]).unwrap();
    let copy = dir.join("copy.pianino");
    fs::write(&copy, &a).unwrap();
    let before = lib.index.clone();
    let bound = Some((1, hash));
    assert_eq!(lib.save_snapshot(&a, "Тема", bound, None).unwrap(), 1);
    assert_eq!(
        lib.save_snapshot(&snapshot("w"), "Тема", bound, None)
            .unwrap_err(),
        BUNDLED
    );
    assert_eq!(lib.relink(1, copy).unwrap_err(), BUNDLED);
    assert_eq!(lib.index, before);
    assert_eq!(fs::read(path.with_extension("info")).unwrap(), b"details");
    fs::remove_dir_all(dir).unwrap();
}

fn pending_catalog(dir: &Path) -> (Library, Vec<(Id, Digest)>) {
    let mut lib = Library::open(dir.to_owned()).unwrap();
    fs::create_dir(dir).unwrap();
    let rows = (1u32..=4)
        .map(|n| {
            let item = incoming(dir, n);
            fs::write(&item.path, n.to_le_bytes()).unwrap();
            (item.path, item.digest)
        })
        .collect();
    lib.add(rows).unwrap();
    let expected = lib.songs().iter().map(|s| (s.id, s.digest)).collect();
    (lib, expected)
}

#[test]
fn pending_sets_use_archived_rows_and_keep_local_edits_order_and_undo() {
    let dir = temp("pending-edits");
    let (mut lib, mut expected) = pending_catalog(&dir);
    let local = lib.create_set("Своя", &[1, 2]).unwrap();
    lib.shift_song(Some(local), 2, false).unwrap();
    lib.shift_song(None, 3, false).unwrap();
    lib.rename(1, "После переноса").unwrap();
    lib.favorite(&[1], true).unwrap();
    lib.edit_tags(&[1], "Сцена", TagEdit::Add).unwrap();
    lib.verify(&[1], true).unwrap();
    // The missing fourth member belongs to no pending set.
    let missing = lib.songs()[3].path.clone();
    lib.remove(&[4]).unwrap();
    fs::remove_file(&missing).unwrap();
    let before = lib.index.clone();
    expected.push(expected[2]);
    let groups = [
        group("Новая", &[4, 0, 2, 0]),
        group("НОВАЯ", &[1]),
        group("своя", &[0, 1, 2]),
        group("Пустая", &[]),
    ];
    assert_eq!(lib.merge_pending_sets(&expected, &groups).unwrap(), 2);
    let mut again = Library::open(dir.clone()).unwrap();
    assert_eq!(again.index, lib.index);
    assert_eq!(again.songs(), before.songs);
    assert_eq!(again.index.details, before.details);
    assert_eq!(again.index.removed, before.removed);
    assert_eq!(again.ordered_ids(None), [1, 3, 2]);
    assert_eq!(again.ordered_ids(Some(local)), [2, 1, 3]);
    assert_eq!(again.ordered_ids(Some(2)), [3, 1, 2]);
    assert!(again.sets()[2].members.is_empty());
    assert!(!missing.exists());
    let bytes = fs::read(&again.path).unwrap();
    let stage = dir.join("music.pnlib.writing");
    fs::write(&stage, b"foreign").unwrap();
    again.verify_current().unwrap();
    assert_eq!(again.merge_pending_sets(&expected, &groups).unwrap(), 0);
    assert_eq!(fs::read(&again.path).unwrap(), bytes);
    assert_eq!(fs::read(stage).unwrap(), b"foreign");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pending_sets_reject_deleted_replaced_and_conflicting_members_as_a_batch() {
    let dir = temp("pending-members");
    let (mut lib, mut expected) = pending_catalog(&dir);
    let groups = [group("Первая", &[0, 1]), group("Вторая", &[4, 3])];
    let path = lib.songs()[3].path.clone();
    expected.push(expected[0]);
    let reject = |lib: &mut Library, rows: &[(Id, Digest)]| {
        let before = lib.index.clone();
        let bytes = fs::read(&lib.path).unwrap();
        assert!(lib.merge_pending_sets(rows, &groups).is_err());
        assert_eq!(lib.index, before);
        assert_eq!(fs::read(&lib.path).unwrap(), bytes);
        assert!(lib.sets().is_empty());
        assert!(!dir.join("music.pnlib.writing").exists());
    };
    let mut aliases = expected.clone();
    aliases[4].1 = expected[1].1;
    reject(&mut lib, &aliases);
    aliases[4] = (999, expected[0].1);
    reject(&mut lib, &aliases);
    fs::remove_file(&path).unwrap();
    reject(&mut lib, &expected);
    assert!(!path.exists());
    fs::write(&path, b"new version").unwrap();
    reject(&mut lib, &expected);
    lib.refresh(4, sha256(b"new version")).unwrap();
    reject(&mut lib, &expected);
    expected[3].1 = sha256(b"new version");
    lib.remove(&[4]).unwrap();
    reject(&mut lib, &expected);
    assert!(lib.can_undo());
    assert_eq!(fs::read(&path).unwrap(), b"new version");
    lib.undo().unwrap();
    assert_eq!(lib.merge_pending_sets(&expected, &groups).unwrap(), 2);
    assert_eq!(lib.ordered_ids(Some(2)), [1, 4]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pending_sets_reject_bad_ranges_limits_and_busy_publication_without_any_writes() {
    let dir = temp("pending-limits");
    let (mut lib, expected) = pending_catalog(&dir);
    let before = fs::read(&lib.path).unwrap();
    let state = lib.index.clone();
    for bad in [group("За пределами", &[usize::MAX]), group(" ", &[])] {
        assert!(
            lib.merge_pending_sets(&expected, &[group("Первая", &[0]), bad])
                .is_err()
        );
    }
    assert_eq!(
        lib.merge_pending_sets(&vec![expected[0]; LIMIT + 1], &[])
            .unwrap_err(),
        FULL
    );
    assert_eq!(
        lib.merge_pending_sets(&expected, &vec![group("Группа", &[0]); SET_LIMIT + 1])
            .unwrap_err(),
        SET_FULL
    );
    assert_eq!(
        lib.merge_pending_sets(&expected, &[group("Группа", &vec![0; LINK_LIMIT + 1])])
            .unwrap_err(),
        LINK_FULL
    );
    let stage = dir.join("music.pnlib.writing");
    fs::write(&stage, b"pending").unwrap();
    let groups = [group("Утро", &[0, 1]), group("Вечер", &[3, 2])];
    assert!(lib.merge_pending_sets(&expected, &groups).is_err());
    assert_eq!(fs::read(&stage).unwrap(), b"pending");
    assert_eq!(lib.index, state);
    assert_eq!(fs::read(&lib.path).unwrap(), before);
    fs::remove_file(stage).unwrap();
    assert_eq!(lib.merge_pending_sets(&expected, &groups).unwrap(), 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pending_sets_and_info_only_verification_detect_disk_revision_and_corruption() {
    let dir = temp("pending-revision");
    let mut stale_empty = Library::open(dir.clone()).unwrap();
    stale_empty.verify_current().unwrap();
    assert_eq!(stale_empty.merge_pending_sets(&[], &[]).unwrap(), 0);
    assert!(!dir.exists());
    let (mut lib, expected) = pending_catalog(&dir);
    let mut stale = lib.clone();
    lib.rename(2, "Моё название").unwrap();
    let groups = [group("Личная", &[0, 1])];
    let original = fs::read(&lib.path).unwrap();
    for old in [&mut stale_empty, &mut stale] {
        assert_eq!(old.verify_current().unwrap_err(), CONFLICT);
        assert_eq!(
            old.merge_pending_sets(&expected, &[]).unwrap_err(),
            CONFLICT
        );
        assert_eq!(
            old.merge_pending_sets(&expected, &groups).unwrap_err(),
            CONFLICT
        );
    }
    assert_eq!(fs::read(&lib.path).unwrap(), original);
    fs::remove_file(&lib.path).unwrap();
    assert_eq!(lib.verify_current().unwrap_err(), CONFLICT);
    let f = File::create(&lib.path).unwrap();
    f.set_len(MAX_BYTES as u64 + 1).unwrap();
    drop(f);
    assert_eq!(lib.verify_current().unwrap_err(), BAD);
    assert_eq!(lib.merge_pending_sets(&expected, &groups).unwrap_err(), BAD);
    assert_eq!(fs::metadata(&lib.path).unwrap().len(), MAX_BYTES as u64 + 1);
    let mut damaged = original;
    damaged[0] ^= 1;
    fs::write(&lib.path, &damaged).unwrap();
    assert_eq!(lib.verify_current().unwrap_err(), BAD);
    assert_eq!(fs::read(&lib.path).unwrap(), damaged);
    assert!(lib.sets().is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pending_sets_can_be_deferred_without_replanning_songs_or_exposing_any_group_edits() {
    let dir = temp("pending-defer");
    let (mut lib, _) = pending_catalog(&dir);
    lib.rename(2, "Моё название").unwrap();
    lib.shift_song(None, 2, false).unwrap();
    let local = lib.create_set("Своя", &[1, 2, 3]).unwrap();
    let other = lib.create_set("Отложено", &[4]).unwrap();
    lib.shift_song(Some(local), 3, false).unwrap();
    lib.move_between(local, other, &[2]).unwrap();
    lib.remove(&[3, 4]).unwrap();
    let rows = [
        incoming(&dir, 2),
        incoming(&dir, 3),
        incoming(&dir, 5),
        incoming(&dir, 5),
    ];
    let groups = [group("Своя", &[0, 1, 2]), group("Новая", &[2, 0, 3])];
    let expected = lib.plan_merge(&rows, &[]).unwrap();
    let plan = lib.plan_merge(&rows, &groups).unwrap();
    assert_eq!(plan.created_sets, 1);
    assert!(plan.next.exclusion.is_none());
    let install = plan.install.clone();
    assert_eq!(install, [false, false, true, false]);
    let original = fs::read(&lib.path).unwrap();
    // The already validated row must not be reassigned or newly scheduled
    // for installation even if it is temporarily unavailable.
    let held = dir.join("Перемещено.mid");
    fs::rename(&rows[0].path, &held).unwrap();
    let deferred = lib.without_pending_sets(plan).unwrap();
    fs::rename(held, &rows[0].path).unwrap();
    assert_eq!(deferred.created_sets, 0);
    assert_eq!(deferred.install, install);
    assert_eq!(deferred.next, expected.next);
    assert_eq!(deferred.encoded, expected.encoded);
    assert_eq!(fs::read(&lib.path).unwrap(), original);
    fs::write(&rows[2].path, 5u32.to_le_bytes()).unwrap();
    lib.apply_merge(deferred).unwrap();
    let mut again = Library::open(dir.clone()).unwrap();
    assert_eq!(again.index, expected.next);
    assert_eq!(again.ordered_ids(None), [2, 1, 3, 5]);
    assert_eq!(again.ordered_ids(Some(local)), [1, 3]);
    assert_eq!(again.songs()[1].title, "Моё название");
    assert!(again.can_undo() && again.can_undo_exclude());
    again.undo_exclude().unwrap();
    again.undo().unwrap();
    assert_eq!(again.ordered_ids(Some(local)), [1, 3, 2]);
    assert_eq!(again.ordered_ids(Some(other)), [4]);
    let stale = again.plan_merge(&rows, &groups).unwrap();
    let mut elsewhere = again.clone();
    elsewhere.path = dir.join("elsewhere.pnlib");
    assert_eq!(
        elsewhere
            .without_pending_sets(again.plan_merge(&rows, &groups).unwrap())
            .unwrap_err(),
        CONFLICT
    );
    again.rename(1, "Иная версия").unwrap();
    assert_eq!(again.without_pending_sets(stale).unwrap_err(), CONFLICT);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn moving_profile_preserves_hidden_snapshot_and_independent_external_song() {
    let root = temp("move");
    let dir = root.join("Музыка");
    let mut lib = Library::open(dir.clone()).unwrap();
    let bytes = snapshot("qwe");
    let id = lib.save_snapshot(&bytes, "Проект", None, None).unwrap();
    let name = lib.songs()[0].path.file_name().unwrap().to_owned();
    // A generated-looking basename outside the index directory stays absolute.
    let external = root.join("pn-song-2-abc-0.pianino");
    fs::write(&external, snapshot("q")).unwrap();
    lib.add(vec![(external.clone(), sha256(&snapshot("q")))])
        .unwrap();
    lib.favorite(&[id], true).unwrap();
    let set = lib.create_set("Сцена", &[id, 2]).unwrap();
    lib.shift_song(Some(set), id, true).unwrap();
    lib.remove(&[id]).unwrap();
    let raw = fs::read(&lib.path).unwrap();
    assert!(raw.starts_with(PORTABLE));
    drop(lib);
    let moved = root.join("Смена папки 🎹");
    fs::rename(&dir, &moved).unwrap();
    let mut lib = Library::open(moved.clone()).unwrap();
    assert_eq!(fs::read(&lib.path).unwrap(), raw);
    assert_eq!(lib.songs()[0].path, external);
    lib.undo().unwrap();
    assert_eq!(lib.ordered_ids(Some(set)), [2, id]);
    assert_eq!(lib.songs()[0].path, moved.join(name));
    assert!(lib.songs()[0].favorite);
    assert_eq!(fs::read(&lib.songs()[0].path).unwrap(), bytes);
    assert_eq!(lib.songs()[1].path, external);
    assert_eq!(Library::open(moved).unwrap().index, lib.index);
    assert!(!dir.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn legacy_snapshot_upgrades_on_real_edit_only_in_original_profile() {
    let dir = temp("legacy-path");
    let mut lib = Library::open(dir.clone()).unwrap();
    let a = snapshot("q");
    let id = lib.save_snapshot(&a, "Песня", None, None).unwrap();
    // Serialize with no local matches to reproduce the former absolute layout.
    let original = lib.index.encode(&dir.join("other")).unwrap();
    assert!(original.starts_with(MAGIC));
    fs::write(&lib.path, &original).unwrap();
    let mut lib = Library::open(dir.clone()).unwrap();
    assert_eq!(lib.save_snapshot(&a, "Песня", None, None).unwrap(), id);
    assert_eq!(fs::read(&lib.path).unwrap(), original);
    lib.favorite(&[id], true).unwrap();
    let upgraded = fs::read(&lib.path).unwrap();
    assert!(upgraded.starts_with(PORTABLE));
    assert_eq!(Library::open(dir.clone()).unwrap().index, lib.index);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn portable_paths_are_canonical_and_reject_traversal_even_with_a_new_checksum() {
    let dir = temp("validate");
    let mut lib = Library::open(dir.clone()).unwrap();
    let id = lib
        .save_snapshot(&snapshot("q"), "Имя", None, None)
        .unwrap();
    let song = &lib.songs()[0];
    let name = managed_path(song, &dir).unwrap();
    let raw = fs::read(&lib.path).unwrap();
    let start = raw.len() - 32 - name.len() - 4;
    assert_eq!(&raw[start + 4..raw.len() - 32], name.as_bytes());
    for n in 0..raw.len() - 32 {
        assert!(Index::decode(&raw[..n], &dir).is_none());
    }
    let hash: String = song.digest.iter().map(|b| format!("{b:02x}")).collect();
    let local = format!("pn-import-123-4-0/{hash}.mid");
    assert!(managed_name(&local, id, &song.digest));
    assert!(!managed_name(&local, id, &[0; 32]));
    for bad in [
        "../part.mid",
        r"..\piece.mid",
        "./song",
        "pn-song-1-1-64.pianino",
        "pn-song-2-ab-0.pianino",
        "pn-song-1-ff-+2.pianino",
        "pn-song-01-2-1.pianino",
        "pn-song-1-11-01.pianino",
        "pn-song-1-11-2.pianino:stream",
        &format!("pn-import-123-4-0/../{hash}.mid"),
        &format!("pn-import-123-4-0/{hash}.exe"),
        &format!("pn-import-123-4-0/{hash}.mid/extra"),
        &format!("pn-import-123-4-0/{}.mid", "0".repeat(64)),
        &format!("pn-import-123-4-0//{hash}.mid"),
    ] {
        let mut damaged = raw[..start].to_vec();
        damaged.extend((bad.len() as u32).to_le_bytes());
        damaged.extend(bad.as_bytes());
        damaged.extend(sha256(&damaged));
        fs::write(&lib.path, &damaged).unwrap();
        assert!(Library::open(dir.clone()).is_err(), "{bad}");
    }
    // The absolute-only schemas must not start accepting relative names.
    let mut old = raw[PORTABLE.len()..raw.len() - 32].to_vec();
    old.extend(sha256(&old));
    fs::write(&lib.path, old).unwrap();
    assert!(Library::open(dir.clone()).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn batch_digest_lookup_keeps_live_and_undo_identity_without_stale_cache() {
    let dir = temp("batch-digest");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=128).map(|n| track(&dir, n)).collect())
        .unwrap();
    let digest = |n: u32| track(&dir, n).1;
    let compare = |lib: &Library| {
        for requests in [0, 1, 15, 16, 5000] {
            let lookup = lib.known_songs(requests);
            for n in 1..=140 {
                assert_eq!(lookup.get(digest(n)), lib.known_song_id(digest(n)));
            }
            assert_eq!(lookup.get([0; 32]), None);
        }
    };
    compare(&lib);
    lib.remove(&[3, 65, 127]).unwrap();
    assert!(lib.live_song(65).is_none());
    assert_eq!(lib.known_songs(128).get(digest(65)), Some(65));
    compare(&lib);
    lib = Library::open(dir.clone()).unwrap();
    compare(&lib);
    lib.undo().unwrap();
    assert_eq!(lib.live_song(65).unwrap().digest, digest(65));
    lib.remove(&[3, 65]).unwrap();
    lib.remove(&[127]).unwrap();
    assert_eq!(lib.known_songs(128).get(digest(65)), None);
    compare(&lib);
    lib.add(vec![track(&dir, 65)]).unwrap();
    assert_eq!(lib.known_songs(128).get(digest(65)), Some(129));
    compare(&lib);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dense_sparse_selection_and_sorted_membership_match_original_lookup() {
    let dir = temp("indexed-selection");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=512).map(|n| track(&dir, n)).collect())
        .unwrap();
    let dense = lib
        .create_set("Большая", &(1..=512).step_by(2).collect::<Vec<_>>())
        .unwrap();
    let sparse = lib.create_set("Редкая", &[3, 101, 501]).unwrap();
    let check = |lib: &Library| {
        for scope in [None, Some(dense), Some(sparse), Some(u64::MAX)] {
            let mut rows = Vec::new();
            lib.for_each_ordered_row(scope, |row| rows.push(lib.songs()[row].id));
            assert_eq!(rows, lib.ordered_ids(scope));
        }
        let cases = [
            vec![],
            vec![512, 512],
            vec![3, 512],
            vec![u64::MAX],
            (1..=256).collect(),
            (1..=512).collect(),
            (1..=64).chain([u64::MAX]).collect(),
        ];
        for ids in cases {
            let distinct: HashSet<_> = ids.iter().copied().collect();
            let previous = !ids.is_empty()
                && lib
                    .songs()
                    .iter()
                    .filter(|s| distinct.contains(&s.id))
                    .count()
                    == distinct.len();
            let actual = lib.selected(&ids);
            assert_eq!(actual.is_ok(), previous);
            if let Ok(set) = actual {
                assert_eq!(set, distinct);
            }
        }
    };
    check(&lib);
    lib.remove(&[3, 101, 501]).unwrap();
    check(&lib);
    lib.exclude(dense, &[5, 7, 9]).unwrap();
    check(&lib);
    lib = Library::open(dir.clone()).unwrap();
    check(&lib);
    lib.undo_exclude().unwrap();
    lib.undo().unwrap();
    check(&lib);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "explicit real 10,000-entry lookup A/B"]
fn measured_batch_library_identity_10000() {
    use std::{hint::black_box, time::Instant};

    let dir = temp("identity-ab");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add((1..=10_000).map(|n| track(&dir, n)).collect())
        .unwrap();
    lib.remove(&(9001..=9200).collect::<Vec<_>>()).unwrap();
    lib = Library::open(dir.clone()).unwrap();
    // Every group includes active IDs, removed IDs, missing digests and
    // duplicates. The map is recreated for each measured complete batch.
    let queries: Vec<_> = (0..2048u32)
        .map(|i| match i % 8 {
            0 => track(&dir, 9001 + i % 200).1,
            1 => track(&dir, 10_001 + i % 200).1,
            2 => track(&dir, 9_999).1,
            _ => track(&dir, 1 + i * 19 % 10_000).1,
        })
        .collect();
    let expected: Vec<_> = queries.iter().map(|&d| lib.known_song_id(d)).collect();
    assert!(expected.iter().any(Option::is_none));
    assert!(
        expected
            .iter()
            .flatten()
            .any(|&id| (9001..=9200).contains(&id))
    );
    let before = fs::read(dir.join("music.pnlib")).unwrap();
    let mut ns = [Vec::new(), Vec::new()];
    for trial in 0..5 {
        for old in if trial % 2 == 0 {
            [true, false]
        } else {
            [false, true]
        } {
            let start = Instant::now();
            let actual: Vec<_> = if old {
                queries
                    .iter()
                    .map(|&d| lib.known_song_id(black_box(d)))
                    .collect()
            } else {
                let lookup = lib.known_songs(queries.len());
                queries.iter().map(|&d| lookup.get(black_box(d))).collect()
            };
            assert_eq!(actual, expected);
            black_box(actual);
            let elapsed = start.elapsed().as_nanos();
            ns[usize::from(!old)].push(elapsed);
            println!(
                "LIBRARY_IDENTITY_TRIAL trial={trial} old={old} elapsed_ns={elapsed} queries=2048 live=9800 removed=200"
            );
        }
    }
    for arm in &mut ns {
        arm.sort_unstable();
    }
    assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), before);
    println!(
        "LIBRARY_IDENTITY_RESULT old_ns={} indexed_ns={} queries=2048 exact=true",
        ns[0][2], ns[1][2]
    );
    fs::remove_dir_all(dir).unwrap();
}

#[path = "tests/restore_batch.rs"]
mod restore_batch;

#[path = "tests/cancellation.rs"]
mod cancellation;

#[path = "tests/rollback.rs"]
mod rollback;

#[test]
fn streaming_source_verification_refuses_prefixes_growth_and_mid_read_cancellation() {
    let bytes: Vec<_> = (0..SOURCE_BLOCK * 3 + 17)
        .map(|i| (i % 251) as u8)
        .collect();
    for size in [
        0,
        1,
        55,
        56,
        63,
        64,
        SOURCE_BLOCK - 1,
        SOURCE_BLOCK,
        bytes.len(),
    ] {
        let data = &bytes[..size];
        assert_eq!(hash_source(data, size as u64, None).unwrap(), sha256(data));
        assert!(hash_source(data, size as u64 + 1, None).is_err());
        if size != 0 {
            assert!(hash_source(data, size as u64 - 1, None).is_err());
        }
    }
    struct Cancel<'a> {
        bytes: &'a [u8],
        stop: &'a AtomicBool,
    }
    impl Read for Cancel<'_> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            assert!(out.len() <= SOURCE_BLOCK);
            let n = self.bytes.read(out)?;
            self.stop.store(true, Ordering::Release);
            Ok(n)
        }
    }
    let stop = AtomicBool::new(false);
    let reader = Cancel {
        bytes: &bytes,
        stop: &stop,
    };
    assert_eq!(
        hash_source(reader, bytes.len() as u64, Some(&stop))
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
    let dir = temp("source-stream");
    fs::create_dir(&dir).unwrap();
    let path = dir.join("Тема.pianino");
    fs::write(&path, &bytes).unwrap();
    let song = Song {
        id: 1,
        title: "Тема".into(),
        path: path.clone(),
        favorite: false,
        digest: sha256(&bytes),
    };
    assert!(source_matches(&song));
    assert!(source_matches_cancellable(&song, &stop).is_err());
    fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
    assert!(!source_matches(&song));
    fs::write(&path, &bytes).unwrap();
    #[cfg(unix)]
    {
        let alias = dir.join("linked.pianino");
        std::os::unix::fs::symlink(&path, &alias).unwrap();
        let mut linked = song.clone();
        linked.path = alias;
        assert!(!source_matches(&linked));
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ordinary_group_import_cannot_detach_archive_assets_or_partially_publish() {
    let dir = temp("bundle-folder-import");
    let mut lib = Library::open(dir.clone()).unwrap();
    let bytes = snapshot("q");
    let digest = sha256(&bytes);
    let name: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let folder = dir.join("pn-import-owned");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("{name}.pianino"));
    let copy = dir.join("Отдельная копия.pianino");
    fs::write(&path, &bytes).unwrap();
    fs::write(path.with_extension("info"), b"original metadata").unwrap();
    fs::write(&copy, &bytes).unwrap();
    lib.add(vec![(path.clone(), digest)]).unwrap();
    lib.rename(1, "Моя композиция").unwrap();
    lib.favorite(&[1], true).unwrap();
    lib.edit_tags(&[1], "Сцена", TagEdit::Add).unwrap();
    let set = lib.create_set("Подборка", &[1]).unwrap();
    lib.remove(&[1]).unwrap();
    // Re-adding the same digest from elsewhere restores the actual owned
    // row and retains its sidecars, title, membership and manual identity.
    assert_eq!(lib.add(vec![(copy.clone(), digest)]).unwrap(), 1);
    assert_eq!(lib.songs()[0].path, path);
    assert_eq!(lib.songs()[0].title, "Моя композиция");
    assert!(lib.songs()[0].favorite);
    assert_eq!(lib.tags(1), ["Сцена"]);
    assert_eq!(lib.ordered_ids(Some(set)), [1]);
    // A missing owned source cannot be silently repaired by moving only
    // the matching song. Even a prior valid group row must not commit.
    fs::remove_file(&path).unwrap();
    for removed in [false, true] {
        if removed {
            lib.remove(&[1]).unwrap();
        }
        let before = fs::read(dir.join("music.pnlib")).unwrap();
        let state = lib.index.clone();
        assert_eq!(
            lib.add(vec![track(&dir, 7), (copy.clone(), digest)])
                .unwrap_err(),
            BUNDLED
        );
        assert_eq!(lib.index, state);
        assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), before);
        assert_eq!(Library::open(dir.clone()).unwrap().index, state);
        assert_eq!(
            fs::read(path.with_extension("info")).unwrap(),
            b"original metadata"
        );
        assert_eq!(fs::read(&copy).unwrap(), bytes);
        assert!(!path.exists());
    }
    // The old bundle path might meanwhile be occupied by another row.
    // Even if its bytes return to the original digest, neither identity
    // can silently displace the other in the active index.
    let other = snapshot("w");
    fs::write(&path, &other).unwrap();
    lib.add(vec![(path.clone(), sha256(&other))]).unwrap();
    fs::write(&path, &bytes).unwrap();
    let before = lib.index.clone();
    assert_eq!(lib.add(vec![(copy.clone(), digest)]).unwrap_err(), CHANGED);
    assert_eq!(lib.index, before);
    assert_eq!(Library::open(dir.clone()).unwrap().index, before);
    // Removing the other row would replace the current undo group.
    // Use a separate fixture for the successful restoration below.
    fs::remove_dir_all(&dir).unwrap();

    let dir = temp("bundle-folder-restore");
    let mut lib = Library::open(dir.clone()).unwrap();
    let folder = dir.join("pn-import-owned");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("{name}.pianino"));
    let copy = dir.join("copy.pianino");
    fs::write(&path, &bytes).unwrap();
    fs::write(&copy, &bytes).unwrap();
    lib.add(vec![(path.clone(), digest)]).unwrap();
    let set = lib.create_set("Подборка", &[1]).unwrap();
    lib.remove(&[1]).unwrap();
    // Reinstalling the original file enables ordinary restoration, with
    // the same ID and its original set. No replacement path is written.
    fs::remove_file(&path).unwrap();
    fs::write(&path, &bytes).unwrap();
    assert_eq!(lib.add(vec![(copy, digest)]).unwrap(), 1);
    assert_eq!(lib.songs()[0].path, path);
    assert_eq!(lib.songs()[0].id, 1);
    assert_eq!(lib.ordered_ids(Some(set)), [1]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "owned subprocess for actual interrupted library index publication"]
fn owned_library_crash_child() {
    let dir = PathBuf::from(std::env::var_os("PN_LIBRARY_CRASH_TEST_ROOT").unwrap());
    assert!(
        dir.is_absolute()
            && dir
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("pnlib-kill-")
    );
    let mode = std::env::var("PN_LIBRARY_CRASH_TEST_PHASE").unwrap();
    let lib = Library::open(dir.clone()).unwrap();
    let scope = Scope::Library(MAX_BYTES);
    let _lease = scope.acquire(&dir).unwrap();
    let pending = scope.pending(&dir.join("music.pnlib.writing")).unwrap();
    let mut next = lib.index.clone();
    next.songs[0].title = "Аварийная редакция".into();
    let bytes = next.encode(&dir).unwrap();
    pending.write(&bytes).unwrap();
    if mode == "published" {
        pending.publish(&lib.path, false).unwrap();
    } else {
        assert_eq!(mode, "pending");
    }
    fs::write(dir.join("child-ready"), b"ready").unwrap();
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

#[test]
fn actual_library_crash_keeps_index_and_restores_write_authority_without_promoting_pending() {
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
        let mut lib = Library::open(dir.clone()).unwrap();
        lib.add((1..=3).map(|n| track(&dir, n)).collect()).unwrap();
        let set = lib.create_set("Сцена", &[1, 2, 3]).unwrap();
        lib.shift_song(Some(set), 3, false).unwrap();
        lib.favorite(&[1], true).unwrap();
        lib.edit_tags(&[1], "Мой тег", TagEdit::Add).unwrap();
        lib.remove(&[2]).unwrap();
        let original = lib.index.clone();
        let original_bytes = fs::read(&lib.path).unwrap();
        let mut next = original.clone();
        next.songs[0].title = "Аварийная редакция".into();
        let next_bytes = next.encode(&dir).unwrap();
        let mut child = Owned(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "library::tests::owned_library_crash_child",
                    "--ignored",
                    "--nocapture",
                ])
                .env("PN_LIBRARY_CRASH_TEST_ROOT", &dir)
                .env("PN_LIBRARY_CRASH_TEST_PHASE", mode)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(20);
        while !dir.join("child-ready").exists() {
            assert!(child.0.try_wait().unwrap().is_none());
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        let (expected, bytes) = if mode == "pending" {
            (original, original_bytes)
        } else {
            (next, next_bytes.clone())
        };
        let mut reopened = Library::open(dir.clone()).unwrap();
        assert_eq!(reopened.index, expected);
        assert_eq!(fs::read(&reopened.path).unwrap(), bytes);
        assert!(reopened.interrupted_notice().is_some());
        assert!(reopened.rename(1, "Новая редакция").is_err());
        let stage = dir.join("music.pnlib.writing");
        assert!(stage.is_dir());
        child.0.kill().unwrap();
        assert!(!child.0.wait().unwrap().success());
        reopened.rename(1, &expected.songs[0].title).unwrap();
        assert!(stage.exists());
        assert!(!dir.join("music.pnlib.recovery-00").exists());
        reopened.rename(1, "Новая редакция").unwrap();
        let mut committed = expected.clone();
        committed.songs[0].title = "Новая редакция".into();
        assert_eq!(Library::open(dir.clone()).unwrap().index, committed);
        assert_eq!(reopened.ordered_ids(Some(set)), [1, 3]);
        assert!(reopened.can_undo());
        let recovery = dir.join("music.pnlib.recovery-00/interrupted");
        assert!(recovery.is_dir());
        if mode == "pending" {
            assert_eq!(
                fs::read(recovery.join("candidate.pnlib")).unwrap(),
                next_bytes
            );
        } else {
            assert!(fs::read_dir(&recovery).unwrap().next().is_none());
        }
        assert!(!stage.exists());
        assert_eq!(fs::read(dir.join("music.pnlib.lease")).unwrap(), b"");
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn library_recovery_preserves_unknown_legacy_and_recovery_limit_and_independent_leases() {
    let dir = temp("three-stores");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.add(vec![track(&dir, 1)]).unwrap();
    let old = fs::read(&lib.path).unwrap();
    let stage = dir.join("music.pnlib.writing");
    fs::write(&stage, b"legacy partial").unwrap();
    assert_eq!(lib.rename(1, "Новая").unwrap_err(), WRITE_BUSY);
    assert_eq!(fs::read(&stage).unwrap(), b"legacy partial");
    fs::remove_file(&stage).unwrap();
    fs::create_dir(&stage).unwrap();
    fs::write(stage.join("foreign"), b"keep").unwrap();
    assert!(lib.rename(1, "Новая").is_err());
    assert_eq!(fs::read(stage.join("foreign")).unwrap(), b"keep");
    fs::remove_file(stage.join("foreign")).unwrap();
    fs::write(stage.join("candidate.pnlib"), b"partial").unwrap();
    let studio = Scope::Studio(1024).acquire(&dir).unwrap();
    let queue = Scope::Queue.acquire(&dir).unwrap();
    let library = Scope::Library(MAX_BYTES).acquire(&dir).unwrap();
    assert_eq!(lib.rename(1, "Новая").unwrap_err(), WRITE_BUSY);
    drop(library);
    for index in 0..64 {
        fs::create_dir(dir.join(format!("music.pnlib.recovery-{index:02}"))).unwrap();
    }
    assert!(lib.rename(1, "Новая").is_err());
    assert_eq!(fs::read(&lib.path).unwrap(), old);
    assert_eq!(fs::read(stage.join("candidate.pnlib")).unwrap(), b"partial");
    assert_eq!(Library::open(dir.clone()).unwrap().index, lib.index);
    fs::remove_dir(dir.join("music.pnlib.recovery-63")).unwrap();
    lib.rename(1, "Новая").unwrap();
    assert_eq!(
        fs::read(dir.join("music.pnlib.recovery-63/interrupted/candidate.pnlib")).unwrap(),
        b"partial"
    );
    assert!(Scope::Studio(1024).acquire(&dir).is_err());
    assert!(Scope::Queue.acquire(&dir).is_err());
    drop(studio);
    drop(queue);
    fs::remove_dir_all(dir).unwrap();
}
