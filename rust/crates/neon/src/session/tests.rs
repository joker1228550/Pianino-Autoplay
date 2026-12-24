use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        loop {
            let path = std::env::temp_dir().join(format!(
                "pn-session-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("Cannot create {path:?}: {e}"),
            }
        }
    }
    fn open(&self) -> Store {
        Store::open(self.0.join("Студия 🎹")).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const A: Choice = Choice {
    id: 1,
    digest: [1; 32],
    frame: 0,
};
const B: Choice = Choice {
    id: 2,
    digest: [2; 32],
    frame: 141561,
};
const PIN: Pin = Pin {
    digest: [3; 32],
    link: Some((A.id, A.digest)),
};

#[test]
fn independent_fields_survive_moves_updates_and_repeated_saves() {
    let tmp = Temp::new();
    let mut store = tmp.open();
    store.save(None, None).unwrap();
    assert!(!store.path.parent().unwrap().exists());
    store.save(Some(A), None).unwrap();
    assert_eq!(tmp.open().opened(), Some(A));
    assert_eq!(tmp.open().draft(), None);
    store.save(None, Some(PIN)).unwrap();
    let mut next = tmp.open();
    assert_eq!(next.draft(), Some(PIN));
    assert_eq!(next.opened(), Some(A));
    next.save(Some(B), None).unwrap();
    assert_eq!(next.draft(), Some(PIN));
    assert_eq!(next.opened(), Some(B));
    // A foreign stage must never be touched, or block a true no-op.
    let stage = next.path.with_extension("pns.writing");
    fs::write(&stage, b"pending").unwrap();
    let full = fs::read(&next.path).unwrap();
    assert_eq!(full.len(), MAX_BYTES);
    next.save(Some(B), Some(PIN)).unwrap();
    let detached = Pin { link: None, ..PIN };
    assert!(next.save(None, Some(detached)).is_err());
    assert_eq!(next.draft(), Some(PIN));
    assert_eq!(fs::read(&next.path).unwrap(), full);
    assert_eq!(fs::read(&stage).unwrap(), b"pending");
    fs::remove_file(stage).unwrap();
    next.save(None, Some(detached)).unwrap();
    let moved = tmp.0.join("Перенесено");
    fs::rename(next.path.parent().unwrap(), &moved).unwrap();
    let reopened = Store::open(moved).unwrap();
    assert_eq!(
        (reopened.opened(), reopened.draft()),
        (Some(B), Some(detached))
    );
}

#[test]
fn stale_writer_cannot_recreate_a_deleted_or_replaced_profile() {
    let tmp = Temp::new();
    let mut one = tmp.open();
    let mut stale = tmp.open();
    one.save(None, Some(PIN)).unwrap();
    assert_eq!(stale.save(Some(A), None).unwrap_err(), CONFLICT);
    assert_eq!(stale.draft(), None);
    let mut stale = tmp.open();
    one.save(Some(B), None).unwrap();
    assert_eq!(stale.save(None, Some(PIN)).unwrap_err(), CONFLICT);
    assert_eq!(stale.save(Some(A), None).unwrap_err(), CONFLICT);
    assert_eq!(tmp.open().state, one.state);
    fs::remove_file(&one.path).unwrap();
    assert_eq!(one.save(Some(A), None).unwrap_err(), CONFLICT);
    assert!(!one.path.exists());
    let parent = one.path.parent().unwrap();
    assert_eq!(fs::read_dir(parent).unwrap().count(), 1);
    assert_eq!(fs::read(parent.join("studio.pns.lease")).unwrap(), b"");
    fs::write(&one.path, b"outside").unwrap();
    assert!(one.save(Some(A), None).is_err());
    assert_eq!(one.opened(), Some(B));
    assert_eq!(fs::read(&one.path).unwrap(), b"outside");
    assert!(Store::open(one.path.parent().unwrap().to_owned()).is_err());
}

#[test]
fn idle_checkpoint_keeps_the_playback_cue_and_requires_its_original_session_revision() {
    let tmp = Temp::new();
    let mut store = tmp.open();
    store.save(Some(B), Some(PIN)).unwrap();
    let captured = store.clone();
    let idle = Pin {
        digest: [4; 32],
        // An independent text draft never inherits the old song association.
        link: None,
    };
    store.save_checkpoint(&captured, idle).unwrap();
    assert_eq!(tmp.open().opened(), Some(B));
    assert_eq!(tmp.open().draft(), Some(idle));
    let current = fs::read(&store.path).unwrap();
    assert_eq!(store.save_checkpoint(&captured, PIN).unwrap_err(), CONFLICT);
    assert_eq!(fs::read(&store.path).unwrap(), current);

    // A refreshed owner cannot publish a late result from an older worker,
    // even though its current in-memory state now agrees with the disk.
    let pending = store.clone();
    tmp.open().save(Some(A), Some(PIN)).unwrap();
    store = tmp.open();
    let current = fs::read(&store.path).unwrap();
    assert_eq!(store.save_checkpoint(&pending, idle).unwrap_err(), CONFLICT);
    assert_eq!(fs::read(&store.path).unwrap(), current);
    assert_eq!(store.opened(), Some(A));
    assert_eq!(store.draft(), Some(PIN));

    let pending = store.clone();
    tmp.open().save(Some(B), None).unwrap();
    assert_eq!(store.save_checkpoint(&pending, idle).unwrap_err(), CONFLICT);
    assert_eq!(tmp.open().opened(), Some(B));
    assert_eq!(tmp.open().draft(), Some(PIN));
    let different_profile = Temp::new().open();
    assert_eq!(
        store.save_checkpoint(&different_profile, idle).unwrap_err(),
        CONFLICT
    );
}

#[test]
fn cancelling_an_owned_pending_pin_preserves_the_song_and_can_retire_an_empty_session() {
    let tmp = Temp::new();
    let mut store = tmp.open();
    store.save(Some(B), Some(PIN)).unwrap();
    let owned = store.clone();
    assert!(store.retire_checkpoint(&owned, PIN).unwrap());
    assert_eq!(tmp.open().opened(), Some(B));
    assert_eq!(tmp.open().draft(), None);
    let after = fs::read(&store.path).unwrap();
    assert!(!store.retire_checkpoint(&owned, PIN).unwrap());
    assert_eq!(fs::read(&store.path).unwrap(), after);

    let separate = Temp::new();
    let mut store = separate.open();
    store.save(None, Some(PIN)).unwrap();
    let owned = store.clone();
    assert!(store.retire_checkpoint(&owned, PIN).unwrap());
    assert!(!store.path.exists());
    assert_eq!(separate.open().state, State::default());
    let parent = store.path.parent().unwrap();
    assert_eq!(fs::read_dir(parent).unwrap().count(), 1);
    assert_eq!(fs::read(parent.join("studio.pns.lease")).unwrap(), b"");
    // The same owner can publish a later edit after the cancellation.
    store.save(None, Some(PIN)).unwrap();
    assert_eq!(separate.open().draft(), Some(PIN));
}

#[test]
fn cancelling_pending_never_retires_a_newer_digest_revision_or_profile() {
    let tmp = Temp::new();
    let mut store = tmp.open();
    store.save(Some(A), Some(PIN)).unwrap();
    let owned = store.clone();
    let newer = Pin {
        digest: [9; 32],
        ..PIN
    };
    store.save(None, Some(newer)).unwrap();
    let bytes = fs::read(&store.path).unwrap();
    assert!(!store.retire_checkpoint(&owned, PIN).unwrap());
    assert!(!store.retire_checkpoint(&store.clone(), PIN).unwrap());
    assert_eq!(fs::read(&store.path).unwrap(), bytes);

    // A different owner can advance only the song while keeping the same
    // pending digest. The captured revision must still fail its disk CAS.
    let owned = store.clone();
    tmp.open().save(Some(B), None).unwrap();
    let bytes = fs::read(&store.path).unwrap();
    assert_eq!(
        store.retire_checkpoint(&owned, newer).unwrap_err(),
        CONFLICT
    );
    assert_eq!(fs::read(&store.path).unwrap(), bytes);
    store = tmp.open();
    assert!(!store.retire_checkpoint(&owned, newer).unwrap());
    assert_eq!(store.opened(), Some(B));
    assert_eq!(store.draft(), Some(newer));

    let other = Temp::new();
    let mut foreign = other.open();
    foreign.save(Some(B), Some(newer)).unwrap();
    assert!(!store.retire_checkpoint(&foreign, newer).unwrap());
    assert_eq!(tmp.open().draft(), Some(newer));
    assert_eq!(other.open().draft(), Some(newer));
}

#[test]
fn cancelled_pending_respects_a_foreign_stage_and_corrupt_or_deleted_session() {
    let tmp = Temp::new();
    let mut store = tmp.open();
    store.save(None, Some(PIN)).unwrap();
    let owned = store.clone();
    let bytes = fs::read(&store.path).unwrap();
    let stage = store.path.with_extension("pns.writing");
    fs::write(&stage, b"foreign write").unwrap();
    assert!(store.retire_checkpoint(&owned, PIN).is_err());
    assert_eq!(fs::read(&stage).unwrap(), b"foreign write");
    assert_eq!(fs::read(&store.path).unwrap(), bytes);
    fs::remove_file(&stage).unwrap();
    fs::write(&store.path, b"foreign invalid state").unwrap();
    assert!(store.retire_checkpoint(&owned, PIN).is_err());
    assert_eq!(fs::read(&store.path).unwrap(), b"foreign invalid state");
    assert!(!stage.exists());
    fs::remove_file(&store.path).unwrap();
    assert_eq!(store.retire_checkpoint(&owned, PIN).unwrap_err(), CONFLICT);
    assert!(!store.path.exists() && !stage.exists());
}

#[test]
fn a_refused_checkpoint_pin_keeps_the_exact_raw_snapshot_for_manual_recovery() {
    use crate::recovery::{Reason, Store as Versions};
    use pianino_midi::project_file::writing::{self, Draft};

    let tmp = Temp::new();
    let versions = Versions::new(tmp.0.join("Versions"));
    let raw = Draft {
        text: "; Припев 🎹\r\n[tu".into(),
        anchor: 0,
        caret: 0,
        top: 0,
        resume: true,
        dialect: writing::Dialect::StudioV1,
    };
    let data = writing::encode_loose(&raw).unwrap();
    let mut session = tmp.open();
    session.save(Some(B), Some(PIN)).unwrap();
    let expected = session.clone();
    let entry = versions.put(&data, Reason::Idle, "Припев").unwrap();
    tmp.open().save(Some(A), None).unwrap();
    assert_eq!(
        session
            .save_checkpoint(
                &expected,
                Pin {
                    digest: entry.digest,
                    link: None
                }
            )
            .unwrap_err(),
        CONFLICT
    );
    assert_eq!(versions.load(&entry).unwrap(), data);
    assert_eq!(
        writing::open_loose(&versions.load(&entry).unwrap())
            .unwrap()
            .unwrap()
            .0,
        raw
    );
    assert_eq!(tmp.open().opened(), Some(A));
    assert_eq!(tmp.open().draft(), Some(PIN));
}

#[test]
fn reject_corrupt_and_noncanonical_records_without_replacing_the_last_good_choice() {
    let tmp = Temp::new();
    let mut store = tmp.open();
    store.save(Some(A), Some(PIN)).unwrap();
    let original = fs::read(&store.path).unwrap();
    for i in 0..original.len() {
        assert!(State::decode(&original[..i]).is_none());
        let mut changed = original.clone();
        changed[i] ^= 1;
        assert!(State::decode(&changed).is_none());
    }
    let mut invalid = original.clone();
    invalid.push(0);
    assert!(State::decode(&invalid).is_none());
    let check = |mut data: Vec<u8>| {
        data.extend(sha256(&data));
        assert!(State::decode(&data).is_none());
    };
    for flags in [0, LINK, OPENED | LINK, 128] {
        let mut data = MAGIC.to_vec();
        data.push(flags);
        if flags & OPENED != 0 {
            data.extend(A.id.to_le_bytes());
            data.extend(A.digest);
            data.extend(A.frame.to_le_bytes());
        }
        check(data);
    }
    let mut data = MAGIC.to_vec();
    data.push(DRAFT);
    data.extend(PIN.digest);
    data.push(0);
    check(data);
    let mut bad = original[..original.len() - 32].to_vec();
    bad[0] ^= 1;
    check(bad);
    for offset in [9, 89] {
        let mut bad = original[..original.len() - 32].to_vec();
        bad[offset..offset + 8].fill(0);
        check(bad);
    }
    assert!(store.save(Some(Choice { id: 0, ..B }), None).is_err());
    assert!(
        store
            .save(
                None,
                Some(Pin {
                    link: Some((0, A.digest)),
                    ..PIN
                })
            )
            .is_err()
    );
    assert_eq!(fs::read(&store.path).unwrap(), original);
    assert_eq!((store.opened(), store.draft()), (Some(A), Some(PIN)));
    fs::write(&store.path, invalid).unwrap();
    assert!(Store::open(store.path.parent().unwrap().into()).is_err());
}

#[test]
fn displayed_choice_survives_a_newer_session_but_never_follows_replaced_content() {
    let tmp = Temp::new();
    let a = tmp.0.join("Первая.autoplay");
    let b = tmp.0.join("Вторая.mid");
    let score = include_bytes!("../../../../fixtures/t08-tail.autoplay");
    let midi = include_bytes!("../../../../fixtures/p06-dusk.mid");
    fs::write(&a, score).unwrap();
    fs::write(&b, midi).unwrap();
    let mut lib = Library::open(tmp.0.join("Music")).unwrap();
    let mut s = tmp.open();
    let first = Choice {
        frame: RATE as u64,
        digest: sha256(score),
        ..A
    };
    let last = Choice {
        digest: sha256(midi),
        ..B
    };
    lib.add(vec![(a.clone(), first.digest), (b.clone(), last.digest)])
        .unwrap();
    lib.rename(first.id, "Этюд").unwrap();
    lib.rename(last.id, "Этюд").unwrap();
    lib.shift_song(None, last.id, false).unwrap();
    s.save(Some(first), None).unwrap();
    let shown = Request::Displayed(s.opened().unwrap());
    tmp.open().save(Some(last), None).unwrap();
    let current = tmp.open().opened();
    assert_eq!(Request::Latest.resolve(current), Some(last));
    let chosen = shown.resolve(current).unwrap();
    assert_eq!(chosen, first);
    let read = |path: &Path| -> Result<(Book, [u8; 32]), String> {
        let data = fs::read(path).map_err(|e| e.to_string())?;
        Ok((Book::read(path, &data)?, sha256(&data)))
    };
    let moved = tmp.0.join("Новое имя.autoplay");
    fs::rename(&a, &moved).unwrap();
    assert!(chosen.prepare(&lib, read).is_err());
    lib.relink(first.id, moved.clone()).unwrap();
    let ready = chosen.prepare(&lib, read).unwrap();
    assert_eq!((ready.song.id, ready.frame), (first.id, first.frame));
    assert_eq!(ready.song.path, moved);
    let end = ready.book.project.song().duration_us * u64::from(RATE) / 1_000_000;
    assert!(
        Choice {
            frame: end,
            ..chosen
        }
        .prepare(&lib, read)
        .is_ok()
    );
    for frame in [end + 1, u64::MAX] {
        assert!(Choice { frame, ..chosen }.prepare(&lib, read).is_err());
    }
    fs::write(&moved, midi).unwrap();
    assert!(read(&moved).is_ok());
    assert!(chosen.prepare(&lib, read).is_err());
    lib.remove(&[first.id]).unwrap();
    assert!(
        chosen
            .prepare(&lib, |_| panic!("must not read a missing ID"))
            .is_err()
    );
    assert_eq!(tmp.open().opened(), Some(last));
}

#[test]
fn concurrent_windows_publish_one_complete_session_per_revision() {
    let tmp = Temp::new();
    // Repeat against both a missing file and a previously published one.
    for round in 1..=2 {
        let base = tmp.open();
        let gate = std::sync::Barrier::new(2);
        let attempts = std::thread::scope(|scope| {
            let workers = [A, B].map(|choice| {
                let mut writer = base.clone();
                let gate = &gate;
                scope.spawn(move || {
                    let opened = Some(Choice {
                        frame: round,
                        ..choice
                    });
                    let draft = Some(Pin {
                        digest: choice.digest,
                        link: None,
                    });
                    gate.wait();
                    let published = writer.save(opened, draft).is_ok();
                    (published, writer.state, State { opened, draft })
                })
            });
            workers.map(|worker| worker.join().unwrap())
        });
        let disk = tmp.open();
        assert_ne!(attempts[0].0, attempts[1].0);
        for (published, state, intended) in attempts {
            if published {
                assert_eq!(state, intended);
                assert_eq!(disk.state, intended);
            } else {
                assert_eq!(state, base.state);
            }
        }
        assert!(!disk.path.with_extension("pns.writing").exists());
    }
}

#[test]
#[ignore = "owned subprocess for actual interrupted studio publication"]
fn owned_session_crash_child() {
    let dir = PathBuf::from(std::env::var_os("PN_SESSION_CRASH_TEST_ROOT").unwrap());
    assert!(
        dir.is_absolute()
            && dir
                .parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("pn-session-")
    );
    let mode = std::env::var("PN_SESSION_CRASH_TEST_PHASE").unwrap();
    let store = Store::open(dir.clone()).unwrap();
    let scope = Scope::Studio(MAX_BYTES);
    let _lease = scope.acquire(&dir).unwrap();
    let pending = scope.pending(&dir.join("studio.pns.writing")).unwrap();
    let next = State {
        opened: Some(B),
        draft: Some(PIN),
    };
    pending.write(&next.encode().unwrap()).unwrap();
    if mode == "published" {
        pending.publish(&store.path, false).unwrap();
    } else {
        assert_eq!(mode, "pending");
    }
    fs::write(dir.join("child-ready"), b"ready").unwrap();
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

#[test]
fn forced_session_exit_preserves_actual_pending_or_published_choice_and_releases_lease() {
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
        let tmp = Temp::new();
        let mut store = tmp.open();
        store.save(Some(A), Some(PIN)).unwrap();
        let dir = store.path.parent().unwrap().to_owned();
        let original = store.state;
        let next = State {
            opened: Some(B),
            draft: Some(PIN),
        };
        let mut child = Owned(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "session::tests::owned_session_crash_child",
                    "--ignored",
                    "--nocapture",
                ])
                .env("PN_SESSION_CRASH_TEST_ROOT", &dir)
                .env("PN_SESSION_CRASH_TEST_PHASE", mode)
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
        let mut reopened = tmp.open();
        let expected = if mode == "pending" { original } else { next };
        assert_eq!(reopened.state, expected);
        assert!(reopened.interrupted_notice().is_some());
        let detached = Pin {
            link: None,
            ..PIN
        };
        assert!(reopened.save(None, Some(detached)).is_err());
        let stage = dir.join("studio.pns.writing");
        assert!(stage.is_dir());
        child.0.kill().unwrap();
        assert!(!child.0.wait().unwrap().success());
        reopened.save(expected.opened, expected.draft).unwrap();
        assert!(stage.exists());
        assert!(!dir.join("studio.pns.recovery-00").exists());
        reopened.save(None, Some(detached)).unwrap();
        assert_eq!(tmp.open().opened(), expected.opened);
        assert_eq!(tmp.open().draft(), Some(detached));
        let recovery = dir.join("studio.pns.recovery-00/interrupted");
        assert!(recovery.is_dir());
        if mode == "pending" {
            assert_eq!(
                fs::read(recovery.join("candidate.pns")).unwrap(),
                next.encode().unwrap()
            );
        } else {
            assert!(fs::read_dir(recovery).unwrap().next().is_none());
        }
        assert!(!stage.exists());
    }
}

#[test]
fn session_recovery_never_reclaims_unknown_legacy_or_exhausted_stage() {
    let tmp = Temp::new();
    let mut store = tmp.open();
    store.save(Some(A), Some(PIN)).unwrap();
    let dir = store.path.parent().unwrap().to_owned();
    let old = fs::read(&store.path).unwrap();
    let stage = dir.join("studio.pns.writing");
    fs::write(&stage, b"legacy partial").unwrap();
    assert!(store.save(Some(B), None).is_err());
    assert_eq!(fs::read(&stage).unwrap(), b"legacy partial");
    fs::remove_file(&stage).unwrap();
    fs::create_dir(&stage).unwrap();
    fs::write(stage.join("foreign"), b"keep").unwrap();
    assert!(store.save(Some(B), None).is_err());
    assert_eq!(fs::read(stage.join("foreign")).unwrap(), b"keep");
    fs::remove_file(stage.join("foreign")).unwrap();
    fs::write(stage.join("candidate.pns"), b"partial").unwrap();
    for index in 0..64 {
        fs::create_dir(dir.join(format!("studio.pns.recovery-{index:02}"))).unwrap();
    }
    assert!(store.save(Some(B), None).is_err());
    assert_eq!(fs::read(&store.path).unwrap(), old);
    assert_eq!(fs::read(stage.join("candidate.pns")).unwrap(), b"partial");
    assert_eq!(tmp.open().state, store.state);
}

#[test]
fn session_and_playback_queue_use_independent_owned_leases() {
    let tmp = Temp::new();
    let mut studio = tmp.open();
    studio.save(Some(A), Some(PIN)).unwrap();
    let dir = studio.path.parent().unwrap().to_owned();
    let session = Scope::Studio(MAX_BYTES).acquire(&dir).unwrap();
    let queue = Scope::Queue.acquire(&dir).unwrap();
    assert!(studio.save(Some(B), None).is_err());
    assert!(Scope::Queue.acquire(&dir).is_err());
    drop(session);
    studio.save(Some(B), None).unwrap();
    assert_eq!(tmp.open().opened(), Some(B));
    assert!(Scope::Queue.acquire(&dir).is_err());
    drop(queue);
    drop(Scope::Queue.acquire(&dir).unwrap());
}
