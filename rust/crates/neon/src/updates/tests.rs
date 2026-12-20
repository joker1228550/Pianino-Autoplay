use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Barrier,
        atomic::{AtomicU64, Ordering},
    },
};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-update-settings-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> PathBuf {
        self.0.join(SETTINGS_FILE)
    }

    fn store(&self) -> Store {
        Store::new(self.path())
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stage(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".writing");
    PathBuf::from(name)
}

#[test]
fn three_modes_keep_manual_requests_separate_from_automatic_policy() {
    assert_eq!(Mode::default(), Mode::NotifyOnly);
    assert_eq!(Model::default().mode(), Mode::NotifyOnly);
    let cases = [
        (
            Mode::Automatic,
            "Загружать автоматически",
            AutomaticPolicy::DownloadForNextLaunch,
            CheckDecision::Blocked(Reason::ChannelUnconfigured),
        ),
        (
            Mode::NotifyOnly,
            "Только уведомлять",
            AutomaticPolicy::Notify,
            CheckDecision::Blocked(Reason::ChannelUnconfigured),
        ),
        (
            Mode::Off,
            "Не проверять",
            AutomaticPolicy::Disabled,
            CheckDecision::NotScheduled,
        ),
    ];
    assert_eq!(Mode::ALL, cases.map(|row| row.0));
    for (mode, label, policy, automatic) in cases {
        let model = Model::new(mode);
        assert_eq!(mode.label(), label);
        assert_eq!(mode.automatic_policy(), policy);
        assert_eq!(model.check_request(Trigger::Automatic), automatic);
        assert_eq!(
            model.check_request(Trigger::Manual),
            CheckDecision::Blocked(Reason::ChannelUnconfigured)
        );
    }
    assert!(
        Mode::Automatic
            .description()
            .contains("При настроенном канале")
    );
    assert!(
        Mode::Automatic
            .description()
            .contains("при следующем запуске")
    );
    assert!(
        Mode::Off
            .description()
            .contains("Ручная проверка остаётся доступна")
    );
}

#[test]
fn configured_observation_only_requests_the_exact_idle_owner() {
    for mode in Mode::ALL {
        let mut model = Model::new(mode);
        model.set_channel(Channel::Inherited);
        assert_eq!(
            model.check_request(Trigger::Manual),
            CheckDecision::Blocked(Reason::OwnerAbsent)
        );
        model.set_context(Activity::Idle, OwnerState::Attached { prepared: false });
        assert_eq!(
            model.check_request(Trigger::Manual),
            CheckDecision::RequestOwner
        );
        assert_eq!(
            model.check_request(Trigger::Automatic),
            if mode == Mode::Off {
                CheckDecision::NotScheduled
            } else {
                CheckDecision::RequestOwner
            }
        );
        model.set_context(Activity::Busy, OwnerState::Attached { prepared: false });
        assert_eq!(
            model.check_request(Trigger::Manual),
            CheckDecision::Blocked(Reason::Busy)
        );
        model.set_context(Activity::Idle, OwnerState::Unavailable);
        assert_eq!(
            model.check_request(Trigger::Manual),
            CheckDecision::Blocked(Reason::ManagerUnavailable)
        );
        model.set_channel(Channel::Unconfigured);
        assert_eq!(
            model.check_request(Trigger::Manual),
            CheckDecision::Blocked(Reason::ChannelUnconfigured)
        );
    }
}

#[test]
fn unconfigured_channel_never_becomes_ready_after_mode_or_owner_changes() {
    let mut model = Model::default();
    for activity in [Activity::Idle, Activity::Busy] {
        for owner in [
            OwnerState::Absent,
            OwnerState::Unavailable,
            OwnerState::Busy,
            OwnerState::Attached { prepared: false },
            OwnerState::Attached { prepared: true },
        ] {
            model.set_context(activity, owner);
            for mode in Mode::ALL {
                model.set_mode(mode);
                let before = model;
                assert_eq!(model.channel(), Channel::Unconfigured);
                for _ in 0..3 {
                    assert_eq!(
                        model.check_request(Trigger::Manual),
                        CheckDecision::Blocked(Reason::ChannelUnconfigured)
                    );
                    let automatic = model.check_request(Trigger::Automatic);
                    assert_eq!(
                        automatic,
                        if mode == Mode::Off {
                            CheckDecision::NotScheduled
                        } else {
                            CheckDecision::Blocked(Reason::ChannelUnconfigured)
                        }
                    );
                }
                assert_eq!(model, before, "requests cannot queue a deferred operation");
            }
        }
    }
}

#[test]
fn manager_status_distinguishes_active_work_missing_owner_and_unavailable_owner() {
    let mut model = Model::default();
    assert_eq!(
        model.manager_status(),
        ManagerStatus::Blocked(Reason::OwnerAbsent)
    );
    model.set_context(Activity::Idle, OwnerState::Unavailable);
    assert_eq!(
        model.manager_status(),
        ManagerStatus::Blocked(Reason::ManagerUnavailable)
    );
    model.set_context(Activity::Idle, OwnerState::Busy);
    assert_eq!(model.manager_status(), ManagerStatus::Blocked(Reason::Busy));
    for owner in [
        OwnerState::Absent,
        OwnerState::Unavailable,
        OwnerState::Busy,
        OwnerState::Attached { prepared: false },
        OwnerState::Attached { prepared: true },
    ] {
        model.set_context(Activity::Busy, owner);
        assert_eq!(model.manager_status(), ManagerStatus::Blocked(Reason::Busy));
    }
    for reason in [
        Reason::ChannelUnconfigured,
        Reason::Busy,
        Reason::OwnerAbsent,
        Reason::ManagerUnavailable,
    ] {
        assert!(!reason.message().is_empty());
    }
}

#[test]
fn an_observed_owner_can_show_the_manager_but_only_a_prepared_offer_can_restart() {
    let mut model = Model::new(Mode::Off);
    for prepared in [false, true] {
        model.set_context(Activity::Idle, OwnerState::Attached { prepared });
        let status = model.manager_status();
        assert!(status.can_show());
        assert_eq!(status.can_restart(), prepared);
        assert!(!status.message().is_empty());
        assert_eq!(
            model.check_request(Trigger::Automatic),
            CheckDecision::NotScheduled
        );
        assert_eq!(
            model.check_request(Trigger::Manual),
            CheckDecision::Blocked(Reason::ChannelUnconfigured)
        );
    }
    for owner in [
        OwnerState::Absent,
        OwnerState::Unavailable,
        OwnerState::Busy,
    ] {
        model.set_context(Activity::Idle, owner);
        assert!(!model.manager_status().can_show());
        assert!(!model.manager_status().can_restart());
    }
}

#[test]
fn missing_preferences_are_read_only_and_every_mode_survives_restart() {
    let temp = Temp::new();
    let store = temp.store();
    let mut opened = store.load().unwrap();
    assert_eq!(opened.mode(), Mode::NotifyOnly);
    assert!(!opened.exists());
    assert!(!temp.path().exists());
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 0);
    for (index, mode) in Mode::ALL.into_iter().enumerate() {
        opened = store.save(mode, &opened).unwrap();
        let restarted = temp.store().load().unwrap();
        assert_eq!(restarted, opened);
        assert!(restarted.exists());
        assert_eq!(restarted.mode(), mode);
        assert_eq!(
            fs::read(temp.path()).unwrap(),
            [
                b"PNUPREF2".as_slice(),
                &[mode as u8],
                &(index as u64 + 1).to_le_bytes(),
            ]
            .concat()
        );
        assert_eq!(opened.policy().revision(), index as u64 + 1);
        assert_eq!(opened.policy().epoch().get(), index as u64 + 2);
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
        assert!(!stage(&temp.path()).exists());
    }
}

#[test]
fn stale_snapshots_cannot_overwrite_created_changed_deleted_or_other_profile_files() {
    let temp = Temp::new();
    let store = temp.store();
    let absent = store.load().unwrap();
    let first = store.save(Mode::Off, &absent).unwrap();
    let saved = fs::read(temp.path()).unwrap();
    assert_eq!(
        store.save(Mode::Automatic, &absent),
        Err(StoreError::Changed)
    );
    assert_eq!(fs::read(temp.path()).unwrap(), saved);
    let latest = store.save(Mode::NotifyOnly, &first).unwrap();
    assert_eq!(
        store.save(Mode::Automatic, &first),
        Err(StoreError::Changed)
    );
    assert_eq!(store.load().unwrap(), latest);
    let other = Temp::new();
    assert_eq!(
        other.store().save(Mode::Automatic, &latest),
        Err(StoreError::Changed)
    );
    assert!(!other.path().exists());
    fs::remove_file(temp.path()).unwrap();
    assert_eq!(
        store.save(Mode::Automatic, &latest),
        Err(StoreError::Changed)
    );
    assert!(!temp.path().exists());
    assert!(!stage(&temp.path()).exists());
}

#[test]
fn same_default_created_after_open_is_still_a_conflict() {
    let temp = Temp::new();
    let store = temp.store();
    let first = store.load().unwrap();
    let second = store.load().unwrap();
    let saved = store.save(Mode::NotifyOnly, &second).unwrap();
    assert_eq!(store.save(Mode::Off, &first), Err(StoreError::Changed));
    assert_eq!(store.load().unwrap(), saved);
}

#[test]
fn unknown_corrupt_and_oversized_preferences_are_never_reset_or_replaced() {
    let cases: &[&[u8]] = &[
        b"",
        b"PNUPREF1",
        b"PNUPREF1\x03",
        b"PNUPREF2\x01",
        b"PNUPREF1\x01extra",
        b"official",
        b"Neon v2",
        &[0xff; 65],
    ];
    for raw in cases {
        let temp = Temp::new();
        let store = temp.store();
        let absent = store.load().unwrap();
        fs::write(temp.path(), raw).unwrap();
        assert_eq!(store.load(), Err(StoreError::Invalid));
        assert!(matches!(
            store.save(Mode::NotifyOnly, &absent),
            Err(StoreError::Changed | StoreError::Invalid)
        ));
        assert_eq!(fs::read(temp.path()).unwrap(), *raw);
        assert!(!stage(&temp.path()).exists());
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
    }
}

#[test]
fn abandoned_writer_is_not_removed_and_directory_failures_preserve_siblings() {
    let temp = Temp::new();
    let store = temp.store();
    let opened = store.load().unwrap();
    let pending = stage(&temp.path());
    fs::write(&pending, b"another writer or interrupted operation").unwrap();
    assert_eq!(store.save(Mode::Off, &opened), Err(StoreError::Busy));
    assert_eq!(
        fs::read(&pending).unwrap(),
        b"another writer or interrupted operation"
    );
    assert!(!temp.path().exists());
    fs::remove_file(pending).unwrap();
    fs::create_dir(temp.path()).unwrap();
    fs::write(temp.path().join("owner.txt"), b"keep").unwrap();
    assert_eq!(store.load(), Err(StoreError::Invalid));
    assert_eq!(
        store.save(Mode::Automatic, &opened),
        Err(StoreError::Invalid)
    );
    assert_eq!(fs::read(temp.path().join("owner.txt")).unwrap(), b"keep");
    assert!(!stage(&temp.path()).exists());
    let blocked_parent = temp.0.join("file-instead-of-directory");
    fs::write(&blocked_parent, b"owner").unwrap();
    assert!(
        Store::new(blocked_parent.join(SETTINGS_FILE))
            .load()
            .is_err()
    );
    assert!(
        Store::new(blocked_parent.join("missing").join(SETTINGS_FILE))
            .load()
            .is_err()
    );
    assert_eq!(fs::read(blocked_parent).unwrap(), b"owner");
    for error in [
        StoreError::Invalid,
        StoreError::Io,
        StoreError::Changed,
        StoreError::Busy,
    ] {
        assert!(!error.message().is_empty());
    }
}

#[test]
fn an_absent_profile_directory_is_read_only_until_an_explicit_save() {
    let temp = Temp::new();
    let parent = temp.0.join("new-profile").join("preferences");
    let path = parent.join(SETTINGS_FILE);
    let store = Store::new(path.clone());
    let opened: Snapshot = store.load().unwrap();
    assert_eq!(opened.mode(), Mode::NotifyOnly);
    assert!(!opened.exists());
    assert!(!parent.exists());
    let saved = store.save(Mode::Off, &opened).unwrap();
    assert_eq!(saved.mode(), Mode::Off);
    assert_eq!(store.load().unwrap(), saved);
    assert_eq!(
        fs::read(path).unwrap(),
        [b"PNUPREF2\x02".as_slice(), &1_u64.to_le_bytes()].concat()
    );
}

#[test]
fn legacy_read_never_writes_and_a_returned_mode_cannot_revive_a_stale_epoch() {
    let temp = Temp::new();
    let original = b"PNUPREF1\x00";
    fs::write(temp.path(), original).unwrap();
    let store = temp.store();
    let legacy = store.load().unwrap();
    assert_eq!(legacy.mode(), Mode::Automatic);
    assert_eq!(legacy.policy().revision(), 0);
    assert_eq!(fs::read(temp.path()).unwrap(), original);
    let first = store.save(Mode::Automatic, &legacy).unwrap();
    let first_bytes = fs::read(temp.path()).unwrap();
    let disabled = store.save(Mode::Off, &first).unwrap();
    let returned = store.save(Mode::Automatic, &disabled).unwrap();
    assert_eq!(returned.mode(), first.mode());
    assert_ne!(returned.policy().epoch(), first.policy().epoch());
    assert_ne!(fs::read(temp.path()).unwrap(), first_bytes);
    assert_eq!(store.save(Mode::Off, &first), Err(StoreError::Changed));
    assert_eq!(store.load().unwrap(), returned);
}

#[test]
fn exhausted_revision_refuses_save_without_changing_the_preference() {
    let temp = Temp::new();
    let raw = [b"PNUPREF2\x00".as_slice(), &(u64::MAX - 1).to_le_bytes()].concat();
    fs::write(temp.path(), &raw).unwrap();
    let store = temp.store();
    let opened = store.load().unwrap();
    assert_eq!(opened.policy().epoch().get(), u64::MAX);
    assert_eq!(store.save(Mode::Off, &opened), Err(StoreError::Invalid));
    assert_eq!(fs::read(temp.path()).unwrap(), raw);
    assert!(!stage(&temp.path()).exists());
}

#[test]
fn simultaneous_writers_keep_exactly_one_selection_and_no_partial_file() {
    let temp = Temp::new();
    let store = temp.store();
    let opened = store.load().unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let threads: Vec<_> = [Mode::Automatic, Mode::Off]
        .into_iter()
        .map(|mode| {
            let (store, opened, barrier) = (store.clone(), opened.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                (mode, store.save(mode, &opened))
            })
        })
        .collect();
    let results: Vec<_> = threads
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect();
    assert_eq!(
        results.iter().filter(|(_, result)| result.is_ok()).count(),
        1
    );
    let winner = results.iter().find(|(_, result)| result.is_ok()).unwrap().0;
    assert_eq!(temp.store().load().unwrap().mode(), winner);
    for (_, result) in results {
        if let Err(error) = result {
            assert!(matches!(error, StoreError::Busy | StoreError::Changed));
        }
    }
    assert!(!stage(&temp.path()).exists());
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn linked_settings_do_not_write_the_external_target() {
    let temp = Temp::new();
    let store = temp.store();
    let absent = store.load().unwrap();
    let outside = temp.0.join("owner-data");
    fs::write(&outside, b"PNUPREF1\x00").unwrap();
    std::os::unix::fs::symlink(&outside, temp.path()).unwrap();
    assert_eq!(store.load(), Err(StoreError::Invalid));
    assert_eq!(store.save(Mode::Off, &absent), Err(StoreError::Invalid));
    assert_eq!(fs::read(&outside).unwrap(), b"PNUPREF1\x00");
    assert!(
        fs::symlink_metadata(temp.path())
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(!stage(&temp.path()).exists());
}
