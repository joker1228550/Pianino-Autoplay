use super::*;

#[test]
fn stale_rollback_keeps_new_active_and_removed_owners_and_their_whole_group() {
    let dir = temp("rollback-adopted");
    let stale = Library::open(dir.clone()).unwrap();
    fs::create_dir_all(&dir).unwrap();
    let first = dir.join("first.mid");
    let second = dir.join("second.mid");
    fs::write(&first, b"first").unwrap();
    fs::write(&second, b"second").unwrap();
    let mut current = Library::open(dir.clone()).unwrap();
    current
        .add(vec![(first.clone(), sha256(b"first"))])
        .unwrap();
    for removed in [false, true] {
        if removed {
            current.remove(&[1]).unwrap();
        }
        let before = fs::read(dir.join("music.pnlib")).unwrap();
        assert!(
            !stale.rollback_unclaimed([first.as_path(), second.as_path()], || {
                panic!("the current committed owner must prevent all group cleanup")
            })
        );
        assert_eq!(fs::read(&first).unwrap(), b"first");
        assert_eq!(fs::read(&second).unwrap(), b"second");
        assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), before);
    }
    current.undo().unwrap();
    assert_eq!(current.songs()[0].path, first);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rollback_holds_the_writer_lease_through_actual_file_cleanup() {
    let dir = temp("rollback-lease");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.create_set("Сохранено", &[]).unwrap();
    let path = dir.join("uncommitted.mid");
    fs::write(&path, b"uncommitted").unwrap();
    let before = fs::read(dir.join("music.pnlib")).unwrap();
    assert!(lib.rollback_unclaimed(std::iter::once(path.as_path()), || {
        let mut other = Library::open(dir.clone()).unwrap();
        assert_eq!(
            other
                .add(vec![(path.clone(), sha256(b"uncommitted"))])
                .unwrap_err(),
            WRITE_BUSY
        );
        fs::remove_file(&path).is_ok()
    }));
    assert!(!path.exists());
    assert_eq!(fs::read(dir.join("music.pnlib")).unwrap(), before);
    // Releasing the cleanup guard re-enables normal publication.
    let mut other = Library::open(dir.clone()).unwrap();
    other.create_set("После очистки", &[]).unwrap();
    assert_eq!(Library::open(dir.clone()).unwrap().sets().len(), 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn busy_or_unreadable_library_preserves_unpublished_files_without_guessing() {
    let dir = temp("rollback-refusal");
    let mut lib = Library::open(dir.clone()).unwrap();
    lib.create_set("Сохранено", &[]).unwrap();
    let path = dir.join("uncommitted.mid");
    fs::write(&path, b"uncommitted").unwrap();
    let lease = Scope::Library(MAX_BYTES).acquire(&dir).unwrap();
    assert!(
        !lib.rollback_unclaimed(std::iter::once(path.as_path()), || {
            panic!("cleanup cannot run while another writer holds the lease")
        })
    );
    drop(lease);
    fs::write(dir.join("music.pnlib"), b"unreadable committed index").unwrap();
    assert!(
        !lib.rollback_unclaimed(std::iter::once(path.as_path()), || {
            panic!("cleanup cannot guess ownership from a damaged current index")
        })
    );
    assert_eq!(fs::read(&path).unwrap(), b"uncommitted");
    assert_eq!(
        fs::read(dir.join("music.pnlib")).unwrap(),
        b"unreadable committed index"
    );
    fs::remove_dir_all(dir).unwrap();
}
