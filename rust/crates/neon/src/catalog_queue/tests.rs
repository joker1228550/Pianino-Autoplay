use super::*;
use std::{fs, sync::atomic::Ordering};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "pianino-catalog-queue-{}-{}",
            std::process::id(),
            owner().unwrap()
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn dir(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn running() -> AtomicBool {
    AtomicBool::new(false)
}
fn song(id: u32) -> NewJob {
    NewJob {
        url: format!("https://onlinesequencer.net/{id}"),
        title: format!("Композиция {id}"),
    }
}
fn destination() -> Destination {
    Destination {
        id: "legacy-guid".into(),
        name: "Сохранённая подборка".into(),
    }
}

fn legacy(state: u8) -> Vec<u8> {
    format!("\u{feff}{{ \"Version\": 1, \"Jobs\": [{{\"Id\":\"legacy-id\",\"Url\":\"https://onlinesequencer.net/123\",\"Title\":null,\"CollectionId\":null,\"CollectionName\":\"Старая подборка\",\"State\":{state},\"Message\":null,\"EntryId\":null,\"Attempts\":2,\"CreatedUtcTicks\":639016965220000001,\"UpdatedUtcTicks\":639016965220000002,\"FutureJob\": {{ \"score\": 1.20e+2 }} }}],\"FutureQueue\":[true,\"\\u0041\"] }}\n").into_bytes()
}

fn write_fixture(dir: &Path, bytes: &[u8]) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(FILE_NAME), bytes).unwrap();
}

#[test]
fn reads_legacy_fields_states_nulls_ticks_and_preserves_foreign_values() {
    for state in 0..=4 {
        let document = codec::parse(&legacy(state)).unwrap();
        let job = &document.jobs[0];
        assert_eq!(job.state as u8, state);
        assert_eq!(job.created_utc_ticks, 639016965220000001);
        assert_eq!(job.updated_utc_ticks, 639016965220000002);
        assert_eq!(job.title, None);
        assert_eq!(job.collection_id, None);
        assert_eq!(job.title(), job.url);
        assert_eq!(job.destination_name(), "Старая подборка");
        let encoded = codec::encode(&document).unwrap();
        let decoded = codec::parse(&encoded).unwrap();
        assert_eq!(decoded.jobs, document.jobs);
        assert_eq!(decoded.extensions, document.extensions);
        assert!(
            std::str::from_utf8(&encoded)
                .unwrap()
                .contains("{ \"score\": 1.20e+2 }")
        );
    }
}

#[test]
fn strict_legacy_shape_urls_and_numeric_bounds_are_not_repaired() {
    let source = String::from_utf8(legacy(0)).unwrap();
    for broken in [
        source.replace("\"Version\": 1", "\"Version\": 2"),
        source.replace("\"Version\": 1", "\"Version\": 1,\"Version\":1"),
        source.replace("\"State\":0", "\"State\":5"),
        source.replace("\"Attempts\":2", "\"Attempts\":-1"),
        source.replace("\"Attempts\":2", "\"Attempts\":2147483648"),
        source.replace("639016965220000001", "9223372036854775808"),
        source.replace("\"Id\":\"legacy-id\"", "\"Id\":null"),
        source.replace("\"Url\":", "\"WrongUrl\":"),
        source.replace("\"Jobs\": [", "\"Jobs\": null, \"Other\":["),
    ] {
        assert!(
            matches!(codec::parse(broken.as_bytes()), Err(Error::Invalid)),
            "{broken}"
        );
    }
    for url in [
        "http://onlinesequencer.net/123",
        "https://www.onlinesequencer.net/123",
        "https://onlinesequencer.net/0123",
        "https://onlinesequencer.net/123/",
        "https://onlinesequencer.net/123?q=1",
        "https://onlinesequencer.net/123#x",
        "https://onlinesequencer.net/0",
        "https://onlinesequencer.net/1000000000",
        "https://onlinesequencer.net.evil/123",
        "https://127.0.0.1/123",
    ] {
        assert!(
            codec::parse(
                source
                    .replace("https://onlinesequencer.net/123", url)
                    .as_bytes()
            )
            .is_err()
        );
    }
    assert!(codec::parse(&vec![b' '; MAX_BYTES + 1]).is_err());
    let mut document = codec::parse(&legacy(0)).unwrap();
    Arc::make_mut(&mut document.jobs)[0].title = Some("🎹".repeat(4097));
    assert!(codec::encode(&document).is_err());
}

#[test]
fn open_and_ineffective_commands_keep_exact_bytes_and_create_nothing() {
    let temp = Temp::new();
    let dir = temp.dir("empty");
    let flag = running();
    let mut empty = Queue::open(&dir).unwrap();
    assert_eq!(empty.cancel(&[], 1, &flag), Ok(0));
    assert_eq!(empty.retry(&[], 1, &flag), Ok(0));
    assert_eq!(empty.clear_finished(&flag), Ok(0));
    assert_eq!(empty.enqueue(&[], destination(), 1, &flag), Ok(0));
    assert!(empty.start_next(1, &flag).unwrap().is_none());
    assert!(!dir.exists());
    let dir = temp.dir("existing");
    let bytes = legacy(0);
    write_fixture(&dir, &bytes);
    let mut queue = Queue::open(&dir).unwrap();
    let initial = queue.snapshot();
    let target = Destination {
        id: String::new(),
        name: "Changed visible selection".into(),
    };
    assert_eq!(queue.enqueue(&[song(123)], target, 3, &flag), Ok(0));
    assert_eq!(queue.retry(&["legacy-id"], 3, &flag), Ok(0));
    assert_eq!(queue.cancel(&["missing"], 3, &flag), Ok(0));
    assert_eq!(queue.clear_finished(&flag), Ok(0));
    assert!(Arc::ptr_eq(&initial, &queue.snapshot()));
    assert_eq!(fs::read(queue.path()).unwrap(), bytes);
}

#[test]
fn cancellation_is_observed_even_for_noops_and_before_replacement() {
    let temp = Temp::new();
    let dir = temp.dir("cancelled");
    let mut queue = Queue::open(&dir).unwrap();
    let cancelled = AtomicBool::new(true);
    assert_eq!(queue.cancel(&[], 1, &cancelled), Err(Error::Cancelled));
    assert_eq!(queue.retry(&[], 1, &cancelled), Err(Error::Cancelled));
    assert_eq!(queue.clear_finished(&cancelled), Err(Error::Cancelled));
    assert_eq!(
        queue.enqueue(&[], destination(), 1, &cancelled),
        Err(Error::Cancelled)
    );
    assert_eq!(queue.start_next(1, &cancelled), Err(Error::Cancelled));
    assert!(!dir.exists());
    queue
        .enqueue(&[song(1)], destination(), 1, &running())
        .unwrap();
    let original = fs::read(queue.path()).unwrap();
    let flag = running();
    assert_eq!(
        queue
            .store
            .commit_with_hook(b"{}", queue.expected, &flag, || {
                flag.store(true, Ordering::Release);
                Ok(())
            }),
        Err(Error::Cancelled)
    );
    assert_eq!(fs::read(queue.path()).unwrap(), original);
    assert!(!queue.store.stage_path().exists());
}

#[test]
fn fixed_destination_single_worker_and_old_snapshots_survive_mutations() {
    let temp = Temp::new();
    let mut queue = Queue::open(temp.dir("queue")).unwrap();
    let flag = running();
    let mut chosen = destination();
    queue
        .enqueue(&[song(1), song(2)], chosen.clone(), 10, &flag)
        .unwrap();
    chosen.id = "different".into();
    chosen.name = "Elsewhere".into();
    let snapshot = queue.snapshot();
    let lease = queue.start_next(20, &flag).unwrap().unwrap();
    assert_eq!(lease.job().destination_name(), "Сохранённая подборка");
    assert_eq!(lease.job().collection_id.as_deref(), Some("legacy-guid"));
    assert_eq!(lease.job().attempts, 1);
    assert!(queue.start_next(21, &flag).unwrap().is_none());
    assert_eq!(snapshot[0].state, State::Waiting);
    assert!(queue.complete(&lease, "retained-entry", 30, &flag).unwrap());
    assert_eq!(
        queue.snapshot()[0].entry_id.as_deref(),
        Some("retained-entry")
    );
    let reopened = Queue::open(temp.dir("queue")).unwrap();
    assert_eq!(reopened.snapshot()[0].state, State::Complete);
    assert_eq!(reopened.snapshot()[1].state, State::Waiting);
}

#[test]
fn cancelled_retried_and_reopened_jobs_reject_old_attempts() {
    let temp = Temp::new();
    let dir = temp.dir("queue");
    let flag = running();
    let mut queue = Queue::open(&dir).unwrap();
    queue.enqueue(&[song(1)], destination(), 1, &flag).unwrap();
    let first = queue.start_next(2, &flag).unwrap().unwrap();
    queue.cancel(&[&first.job.id], 3, &flag).unwrap();
    assert!(!queue.complete(&first, "stale", 4, &flag).unwrap());
    queue.retry(&[&first.job.id], 5, &flag).unwrap();
    let second = queue.start_next(6, &flag).unwrap().unwrap();
    assert_eq!(second.job.attempts, 2);
    assert!(!queue.fail(&first, "late failure", 7, &flag).unwrap());
    assert!(!queue.complete(&first, "late success", 8, &flag).unwrap());
    let mut reopened = Queue::open(&dir).unwrap();
    assert_eq!(reopened.snapshot()[0].state, State::Waiting);
    assert_eq!(reopened.snapshot()[0].attempts, 2);
    assert!(reopened.warning().is_some());
    assert!(!reopened.complete(&second, "old owner", 9, &flag).unwrap());
    assert_eq!(
        queue.complete(&second, "external stale", 10, &flag),
        Err(Error::Changed)
    );
    let third = reopened.start_next(11, &flag).unwrap().unwrap();
    assert_eq!(third.job.attempts, 3);
    assert!(reopened.complete(&third, "new-owner", 12, &flag).unwrap());
}

#[test]
fn busy_staging_and_write_failure_never_publish_or_invalidate_a_lease() {
    let temp = Temp::new();
    let mut queue = Queue::open(temp.dir("queue")).unwrap();
    let flag = running();
    queue.enqueue(&[song(1)], destination(), 1, &flag).unwrap();
    let lease = queue.start_next(2, &flag).unwrap().unwrap();
    let snapshot = queue.snapshot();
    let before = fs::read(queue.path()).unwrap();
    fs::write(queue.store.stage_path(), b"other writer").unwrap();
    assert_eq!(queue.cancel(&[&lease.job.id], 3, &flag), Err(Error::Busy));
    assert!(Arc::ptr_eq(&snapshot, &queue.snapshot()));
    assert_eq!(fs::read(queue.path()).unwrap(), before);
    assert_eq!(fs::read(queue.store.stage_path()).unwrap(), b"other writer");
    fs::remove_file(queue.store.stage_path()).unwrap();
    assert!(queue.complete(&lease, "retained", 4, &flag).unwrap());
}

#[test]
fn external_replacement_is_detected_at_open_snapshot_and_final_commit_boundary() {
    let temp = Temp::new();
    let dir = temp.dir("queue");
    let flag = running();
    let mut queue = Queue::open(&dir).unwrap();
    queue.enqueue(&[song(1)], destination(), 1, &flag).unwrap();
    let snapshot = queue.snapshot();
    let newer = legacy(2);
    fs::write(queue.path(), &newer).unwrap();
    assert_eq!(
        queue.enqueue(&[song(2)], destination(), 2, &flag),
        Err(Error::Changed)
    );
    assert!(Arc::ptr_eq(&snapshot, &queue.snapshot()));
    assert_eq!(fs::read(queue.path()).unwrap(), newer);
    let queue = Queue::open(&dir).unwrap();
    assert_eq!(
        queue
            .store
            .commit_with_hook(b"{}", queue.expected, &flag, || {
                fs::write(queue.path(), b"changed after staging").unwrap();
                Ok(())
            }),
        Err(Error::Changed)
    );
    assert_eq!(fs::read(queue.path()).unwrap(), b"changed after staging");
    assert!(!queue.store.stage_path().exists());
    let absent = Queue::open(temp.dir("absent")).unwrap();
    write_fixture(absent.path().parent().unwrap(), &legacy(0));
    assert_eq!(absent.store.commit(b"{}", None, &flag), Err(Error::Changed));
}

#[test]
fn retry_does_not_duplicate_active_work_and_clear_preserves_failures() {
    let temp = Temp::new();
    let mut queue = Queue::open(temp.dir("queue")).unwrap();
    let flag = running();
    queue
        .enqueue(&[song(1), song(2)], destination(), 1, &flag)
        .unwrap();
    let first = queue.snapshot()[0].id.clone();
    queue.cancel(&[&first], 2, &flag).unwrap();
    queue.enqueue(&[song(1)], destination(), 3, &flag).unwrap();
    let before = fs::read(queue.path()).unwrap();
    assert_eq!(queue.retry(&[&first], 4, &flag), Err(Error::Duplicate));
    assert_eq!(fs::read(queue.path()).unwrap(), before);
    let second = queue.start_next(5, &flag).unwrap().unwrap();
    assert!(queue.fail(&second, &"🎹".repeat(3000), 6, &flag).unwrap());
    assert_eq!(queue.clear_finished(&flag), Ok(1));
    assert_eq!(queue.snapshot().len(), 2);
    assert_eq!(queue.snapshot()[0].state, State::Failed);
    assert_eq!(codec::units(queue.snapshot()[0].message()), 4096);
}

#[test]
fn bounded_capacity_and_exhausted_attempt_preserve_existing_queue() {
    let temp = Temp::new();
    let mut queue = Queue::open(temp.dir("queue")).unwrap();
    let flag = running();
    let jobs: Vec<_> = (1..=MAX_JOBS as u32).map(song).collect();
    assert_eq!(queue.enqueue(&jobs, destination(), 1, &flag), Ok(MAX_JOBS));
    let before = fs::read(queue.path()).unwrap();
    assert_eq!(
        queue.enqueue(&[song(1000)], destination(), 2, &flag),
        Err(Error::Full)
    );
    assert_eq!(fs::read(queue.path()).unwrap(), before);
    let mut document = codec::parse(&legacy(0)).unwrap();
    Arc::make_mut(&mut document.jobs)[0].attempts = i32::MAX;
    let dir = temp.dir("attempts");
    let bytes = codec::encode(&document).unwrap();
    write_fixture(&dir, &bytes);
    let mut queue = Queue::open(&dir).unwrap();
    assert_eq!(queue.start_next(2, &flag), Err(Error::Exhausted));
    assert_eq!(fs::read(queue.path()).unwrap(), bytes);
}

#[test]
fn damaged_primary_is_never_hidden_by_backup_and_recovery_is_a_new_copy() {
    let temp = Temp::new();
    let dir = temp.dir("queue");
    let corrupt = b"{\"Version\":";
    write_fixture(&dir, corrupt);
    let backup = legacy(1);
    fs::write(dir.join(format!("{FILE_NAME}.bak")), &backup).unwrap();
    assert!(matches!(Queue::open(&dir), Err(Error::Invalid)));
    let preview = Queue::preview_backup(&dir).unwrap();
    assert_eq!(preview.snapshot()[0].state, State::Downloading);
    assert_eq!(preview.source(), dir.join(format!("{FILE_NAME}.bak")));
    let restored = Queue::restore_backup_to(&preview, temp.dir("restored"), &running()).unwrap();
    assert_eq!(restored.snapshot()[0].state, State::Waiting);
    assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), corrupt);
    assert_eq!(
        fs::read(dir.join(format!("{FILE_NAME}.bak"))).unwrap(),
        backup
    );
    assert!(matches!(
        Queue::restore_backup_to(&preview, &dir, &running()),
        Err(Error::DestinationExists)
    ));
    fs::remove_file(dir.join(FILE_NAME)).unwrap();
    assert!(matches!(Queue::open(&dir), Err(Error::BackupAvailable)));
    assert!(matches!(
        Queue::restore_backup_to(&preview, temp.dir("stale"), &running()),
        Err(Error::Changed)
    ));
    assert!(!temp.dir("stale").exists());
}

#[test]
fn explicit_import_preserves_sources_and_recovery_never_starts_or_remaps_work() {
    let temp = Temp::new();
    let source = temp.dir("legacy");
    let original = legacy(1);
    write_fixture(&source, &original);
    let backup = b"do not consult or change";
    fs::write(source.join(format!("{FILE_NAME}.bak")), backup).unwrap();
    let target = temp.dir("imported");
    let queue = Queue::import_from(&source, &target, &running()).unwrap();
    assert_eq!(queue.snapshot()[0].state, State::Waiting);
    assert_eq!(queue.snapshot()[0].collection_id, None);
    assert_eq!(queue.snapshot()[0].destination_name(), "Старая подборка");
    assert_eq!(queue.snapshot()[0].attempts, 2);
    assert_eq!(fs::read(source.join(FILE_NAME)).unwrap(), original);
    assert_eq!(
        fs::read(source.join(format!("{FILE_NAME}.bak"))).unwrap(),
        backup
    );
    let before = fs::read(target.join(FILE_NAME)).unwrap();
    assert!(matches!(
        Queue::import_from(&source, &target, &running()),
        Err(Error::DestinationExists)
    ));
    assert_eq!(fs::read(target.join(FILE_NAME)).unwrap(), before);
    assert_eq!(
        Queue::open(&target).unwrap().snapshot()[0].state,
        State::Waiting
    );
    let source2 = temp.dir("exact");
    let exact = legacy(2);
    write_fixture(&source2, &exact);
    let queue2 = Queue::import_from(&source2, temp.dir("exact-copy"), &running()).unwrap();
    assert_eq!(fs::read(queue2.path()).unwrap(), exact);
}

#[test]
fn invalid_imports_and_stale_source_copy_leave_destination_uncreated() {
    let temp = Temp::new();
    let source = temp.dir("bad");
    write_fixture(&source, b"{");
    let target = temp.dir("target");
    assert!(matches!(
        Queue::import_from(&source, &target, &running()),
        Err(Error::Invalid)
    ));
    assert!(!target.exists());
    let mut duplicate = codec::parse(&legacy(0)).unwrap();
    duplicate.jobs = vec![duplicate.jobs[0].clone(), duplicate.jobs[0].clone()].into();
    assert!(codec::encode(&duplicate).is_err());
    let text = String::from_utf8(legacy(0)).unwrap();
    let at = text.find("[{\"Id\"").unwrap() + 1;
    let end = text.find("],\"FutureQueue\"").unwrap();
    let duplicated = format!(
        "{}{},{}{}",
        &text[..at],
        &text[at..end],
        &text[at..end],
        &text[end..]
    );
    write_fixture(&source, duplicated.as_bytes());
    assert!(matches!(
        Queue::import_from(&source, &target, &running()),
        Err(Error::Invalid)
    ));
    assert!(!target.exists());
    let doc = codec::parse(&legacy(0)).unwrap();
    assert!(matches!(
        Queue::copy_to(doc, legacy(0), &target, &running(), || Err(Error::Changed)),
        Err(Error::Changed)
    ));
    assert!(!target.exists());
}
