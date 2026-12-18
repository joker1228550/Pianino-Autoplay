use super::*;
use std::fs;

pub(super) struct Temp(PathBuf);
impl Temp {
    pub(super) fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "pianino-provider-queues-{}-{}",
            std::process::id(),
            owner().unwrap()
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    pub(super) fn dir(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
pub(super) fn flag() -> AtomicBool {
    AtomicBool::new(false)
}
pub(super) fn destination() -> Destination {
    Destination {
        id: "saved-destination".into(),
        name: "Captured collection".into(),
    }
}
pub(super) fn song(kind: Kind, id: usize) -> NewJob {
    NewJob {
        url: match kind {
            Kind::OnlineSequencer => format!("https://onlinesequencer.net/{id}"),
            Kind::VirtualPiano => format!("https://virtualpiano.net/music-sheet/fixture-{id}/"),
        },
        title: format!("Synthetic fixture {id}"),
    }
}
pub(super) fn job(kind: Kind, id: usize, state: State, ticks: i64) -> Job {
    let song = song(kind, id);
    Job {
        id: format!("{}-{id}", kind.index()),
        url: song.url,
        title: Some(song.title),
        collection_id: Some(destination().id),
        collection_name: Some(destination().name),
        state,
        attempts: if state == State::Waiting { 0 } else { 2 },
        created_utc_ticks: ticks,
        updated_utc_ticks: ticks + 1,
        ..Job::default()
    }
}
pub(super) fn seed(directory: &Path, kind: Kind, jobs: Vec<Job>) -> Vec<u8> {
    let bytes = codec::encode_kind(
        &Document {
            jobs: jobs.into(),
            ..Document::default()
        },
        kind,
    )
    .unwrap();
    fs::create_dir_all(directory).unwrap();
    fs::write(directory.join(kind.file_name()), &bytes).unwrap();
    bytes
}

#[test]
fn disjoint_stores_keep_os_bytes_and_mtime_through_virtual_lifecycle() {
    let temp = Temp::new();
    let dir = temp.dir("profile");
    let cancel = flag();
    let mut queues = Queues::open(&dir).unwrap();
    let empty = queues.snapshot();
    assert_eq!(queues.enqueue(&[], destination(), 1, &cancel), Ok(0));
    assert_eq!(queues.cancel(&[], 1, &cancel), Ok(0));
    assert_eq!(queues.retry(&[], 1, &cancel), Ok(0));
    assert_eq!(queues.clear_finished(&cancel), Ok(0));
    assert_eq!(queues.start_next(1, &cancel), Ok(None));
    assert!(Arc::ptr_eq(&empty, &queues.snapshot()));
    assert!(!dir.exists());
    queues
        .enqueue(&[song(Kind::OnlineSequencer, 1)], destination(), 2, &cancel)
        .unwrap();
    let os_id = queues.snapshot()[0].id.clone();
    queues.cancel(&[&os_id], 3, &cancel).unwrap();
    assert!(!dir.join(VP_FILE_NAME).exists());
    let os = fs::read(dir.join(FILE_NAME)).unwrap();
    let os_time = fs::metadata(dir.join(FILE_NAME))
        .unwrap()
        .modified()
        .unwrap();
    queues
        .enqueue(&[song(Kind::VirtualPiano, 2)], destination(), 4, &cancel)
        .unwrap();
    let before = queues.snapshot();
    let lease = queues.start_next(5, &cancel).unwrap().unwrap();
    assert_eq!(lease.job().url, song(Kind::VirtualPiano, 2).url);
    assert_eq!(
        lease.job().collection_id.as_deref(),
        Some("saved-destination")
    );
    assert_eq!(before[1].state, State::Waiting);
    assert!(
        queues
            .fail(&lease, "Synthetic failure", 6, &cancel)
            .unwrap()
    );
    assert_eq!(queues.retry(&[&lease.job().id], 7, &cancel), Ok(1));
    let next = queues.start_next(8, &cancel).unwrap().unwrap();
    assert_eq!(next.job().attempts, 2);
    assert!(queues.complete(&next, "saved-entry", 9, &cancel).unwrap());
    drop(queues);
    let reopened = Queues::open(&dir).unwrap();
    assert_eq!(reopened.snapshot()[0].state, State::Canceled);
    assert_eq!(reopened.snapshot()[1].state, State::Complete);
    assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), os);
    assert_eq!(
        fs::metadata(dir.join(FILE_NAME))
            .unwrap()
            .modified()
            .unwrap(),
        os_time
    );
    let vp = fs::read(dir.join(VP_FILE_NAME)).unwrap();
    assert!(vp.starts_with(b"{\"Version\":2,\"Provider\":\"virtual-piano\",\"Jobs\":["));
    assert!(codec::parse(&vp).is_err());
    assert!(codec::parse_kind(&os, Kind::VirtualPiano).is_err());
}

#[test]
fn virtual_schema_and_urls_are_strict_without_changing_legacy_extensions() {
    let valid = r#"{"Version":2,"Provider":"virtual-piano","Jobs":[{"Id":"vp","Url":"https://virtualpiano.net/music-sheet/fixture/"}]}"#;
    assert!(codec::parse_kind(valid.as_bytes(), Kind::VirtualPiano).is_ok());
    for invalid in [
        valid.replace("\"Version\":2", "\"Version\":1"),
        valid.replace("\"Provider\":\"virtual-piano\",", ""),
        valid.replace("\"virtual-piano\"", "\"online-sequencer\""),
        valid.replace("\"Provider\":\"virtual-piano\"", "\"Provider\":null"),
        valid.replace(
            "\"Provider\":\"virtual-piano\"",
            "\"Provider\":\"virtual-piano\",\"Provider\":\"virtual-piano\"",
        ),
        valid.replace(
            "https://virtualpiano.net/music-sheet/fixture/",
            "https://onlinesequencer.net/1",
        ),
    ] {
        assert!(
            matches!(
                codec::parse_kind(invalid.as_bytes(), Kind::VirtualPiano),
                Err(Error::Invalid)
            ),
            "{invalid}"
        );
    }
    for invalid in [
        "http://virtualpiano.net/music-sheet/fixture/",
        "https://www.virtualpiano.net/music-sheet/fixture/",
        "https://virtualpiano.net:443/music-sheet/fixture/",
        "https://virtualpiano.net/music-sheet/fixture",
        "https://virtualpiano.net/music-sheet/fixture/?check=1",
        "https://virtualpiano.net/music-sheet/fixture/#notes",
        "https://virtualpiano.net/music-sheet/../",
        "https://virtualpiano.net/music-sheet/fi%78ture/",
        "https://virtualpiano.net/music-sheet/фрагмент/",
        "https://virtualpiano.net.evil/music-sheet/fixture/",
    ] {
        let bytes = valid.replace("https://virtualpiano.net/music-sheet/fixture/", invalid);
        assert!(
            matches!(
                codec::parse_kind(bytes.as_bytes(), Kind::VirtualPiano),
                Err(Error::Invalid)
            ),
            "{invalid}"
        );
    }
    let legacy = br#"{"Version":1,"Jobs":[],"Provider":{"future":"opaque"}}"#;
    let parsed = codec::parse(legacy).unwrap();
    assert_eq!(
        codec::encode(&parsed).unwrap(),
        [legacy.as_slice(), b"\n"].concat()
    );
    assert!(codec::parse(valid.as_bytes()).is_err());
    assert!(codec::parse_kind(&vec![b' '; MAX_BYTES + 1], Kind::VirtualPiano).is_err());
}

#[test]
fn maximum_virtual_slug_round_trips_and_longer_url_creates_nothing() {
    let temp = Temp::new();
    let dir = temp.dir("long");
    let url = format!("https://virtualpiano.net/music-sheet/{}/", "a".repeat(512));
    let mut queue = Queue::open_virtual(&dir).unwrap();
    assert_eq!(
        queue.enqueue(
            &[NewJob {
                url: url.clone(),
                title: String::new()
            }],
            destination(),
            1,
            &flag()
        ),
        Ok(1)
    );
    let reopened = Queue::open_virtual(&dir).unwrap();
    assert_eq!(reopened.snapshot()[0].url, url);
    assert_eq!(reopened.snapshot()[0].title(), url);
    assert!(!dir.join(FILE_NAME).exists());
    let initial = fs::read(dir.join(VP_FILE_NAME)).unwrap();
    let invalid = NewJob {
        url: format!("https://virtualpiano.net/music-sheet/{}/", "a".repeat(513)),
        title: "Too long".into(),
    };
    assert_eq!(
        queue.enqueue(&[invalid], destination(), 2, &flag()),
        Err(Error::Invalid)
    );
    assert_eq!(fs::read(dir.join(VP_FILE_NAME)).unwrap(), initial);
}

#[test]
fn opening_checks_both_formats_and_cross_store_ids_before_any_recovery_write() {
    let temp = Temp::new();
    let dir = temp.dir("profile");
    let os = seed(
        &dir,
        Kind::OnlineSequencer,
        vec![job(Kind::OnlineSequencer, 1, State::Downloading, 1)],
    );
    fs::write(dir.join(VP_FILE_NAME), b"broken VP").unwrap();
    assert!(matches!(
        Queues::open(&dir),
        Err(QueuesError::Queue(Error::Invalid))
    ));
    assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), os);
    let mut collision = job(Kind::VirtualPiano, 2, State::Waiting, 2);
    collision.id = "0-1".into();
    let vp = seed(&dir, Kind::VirtualPiano, vec![collision]);
    assert!(matches!(
        Queues::open(&dir),
        Err(QueuesError::Queue(Error::Invalid))
    ));
    assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), os);
    assert_eq!(fs::read(dir.join(VP_FILE_NAME)).unwrap(), vp);
    fs::write(dir.join(VP_FILE_NAME), &os).unwrap();
    assert!(matches!(
        Queues::open(&dir),
        Err(QueuesError::Queue(Error::Invalid))
    ));
    assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), os);
    fs::remove_file(dir.join(VP_FILE_NAME)).unwrap();
    fs::write(
        dir.join(format!("{VP_FILE_NAME}.bak")),
        b"explicit recovery only",
    )
    .unwrap();
    assert!(matches!(
        Queues::open(&dir),
        Err(QueuesError::Queue(Error::BackupAvailable))
    ));
    assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), os);
}

#[test]
fn merged_fifo_preserves_each_store_order_and_one_global_lease() {
    let temp = Temp::new();
    let dir = temp.dir("ordered");
    // Historical clocks can be nonmonotonic. Preserve OS 1,2 despite OS 2's earlier date.
    seed(
        &dir,
        Kind::OnlineSequencer,
        vec![
            job(Kind::OnlineSequencer, 1, State::Waiting, 30),
            job(Kind::OnlineSequencer, 2, State::Waiting, 10),
        ],
    );
    seed(
        &dir,
        Kind::VirtualPiano,
        vec![
            job(Kind::VirtualPiano, 1, State::Waiting, 20),
            job(Kind::VirtualPiano, 2, State::Waiting, 30),
        ],
    );
    let mut queues = Queues::open(&dir).unwrap();
    let ids = queues
        .snapshot()
        .iter()
        .map(|j| j.id.clone())
        .collect::<Vec<_>>();
    assert_eq!(ids, ["1-1", "0-1", "0-2", "1-2"]);
    let first = queues.start_next(40, &flag()).unwrap().unwrap();
    assert_eq!(first.job().id, ids[0]);
    assert_eq!(queues.start_next(41, &flag()), Ok(None));
    let waiting_os = queues.snapshot()[1].clone();
    assert_eq!(
        queues.resume_prepared(&waiting_os, 42, &flag()),
        Err(QueuesError::Queue(Error::Busy))
    );
    assert!(queues.complete(&first, "first-entry", 43, &flag()).unwrap());
    let second = queues.start_next(44, &flag()).unwrap().unwrap();
    assert_eq!(second.job().id, ids[1]);
    assert!(!queues.fail(&first, "stale worker", 45, &flag()).unwrap());
    assert_eq!(queues.start_next(46, &flag()), Ok(None));
    assert!(
        queues
            .fail(&second, "next synthetic failure", 47, &flag())
            .unwrap()
    );
}

#[test]
fn restart_recovers_both_without_autostart_and_reacquires_exact_virtual_attempt() {
    let temp = Temp::new();
    let dir = temp.dir("recovered");
    seed(
        &dir,
        Kind::OnlineSequencer,
        vec![job(Kind::OnlineSequencer, 1, State::Downloading, 2)],
    );
    seed(
        &dir,
        Kind::VirtualPiano,
        vec![job(Kind::VirtualPiano, 1, State::Downloading, 1)],
    );
    let mut queues = Queues::open(&dir).unwrap();
    let snapshot = queues.snapshot();
    assert_eq!(snapshot.len(), 2);
    assert!(
        snapshot
            .iter()
            .all(|j| j.state == State::Waiting && j.attempts == 2)
    );
    assert!(
        queues
            .warning()
            .unwrap()
            .contains("автоматически не запускается")
    );
    let expected = snapshot[0].clone();
    let resumed = queues.resume_prepared(&expected, 8, &flag()).unwrap();
    assert_eq!(resumed.job().attempts, 2);
    assert_eq!(
        queues.resume_prepared(&expected, 9, &flag()),
        Err(QueuesError::Queue(Error::Busy))
    );
    assert_eq!(queues.cancel(&[&expected.id], 10, &flag()), Ok(1));
    assert!(!queues.complete(&resumed, "late", 11, &flag()).unwrap());
    assert_eq!(queues.retry(&[&expected.id], 12, &flag()), Ok(1));
    let retry = queues.start_next(13, &flag()).unwrap().unwrap();
    assert_eq!(retry.job().id, expected.id);
    assert_eq!(retry.job().attempts, 3);
    drop(queues);
    let mut reopened = Queues::open(&dir).unwrap();
    assert!(
        reopened
            .snapshot()
            .iter()
            .all(|j| j.state == State::Waiting)
    );
    assert!(!reopened.fail(&retry, "old owner", 14, &flag()).unwrap());
    let recovered = reopened.snapshot()[0].clone();
    let resumed = reopened.resume_prepared(&recovered, 15, &flag()).unwrap();
    assert_eq!(resumed.job().attempts, 3);
}

#[test]
fn mixed_enqueue_is_rejected_and_dedup_is_provider_and_destination_specific() {
    let temp = Temp::new();
    let dir = temp.dir("enqueue");
    let mut queues = Queues::open(&dir).unwrap();
    assert_eq!(
        queues.enqueue(
            &[song(Kind::OnlineSequencer, 1), song(Kind::VirtualPiano, 1)],
            destination(),
            1,
            &flag()
        ),
        Err(QueuesError::Queue(Error::Invalid))
    );
    assert!(!dir.exists());
    let song = song(Kind::VirtualPiano, 1);
    assert_eq!(
        queues.enqueue(&[song.clone(), song.clone()], destination(), 2, &flag()),
        Ok(1)
    );
    let snapshot = queues.snapshot();
    let bytes = fs::read(dir.join(VP_FILE_NAME)).unwrap();
    assert_eq!(
        queues.enqueue(std::slice::from_ref(&song), destination(), 3, &flag()),
        Ok(0)
    );
    assert!(Arc::ptr_eq(&snapshot, &queues.snapshot()));
    assert_eq!(fs::read(dir.join(VP_FILE_NAME)).unwrap(), bytes);
    let other = Destination {
        id: "other".into(),
        name: "Other destination".into(),
    };
    assert_eq!(queues.enqueue(&[song], other, 4, &flag()), Ok(1));
    assert_eq!(
        queues.snapshot()[0].collection_id.as_deref(),
        Some("saved-destination")
    );
    assert_eq!(queues.snapshot()[1].collection_id.as_deref(), Some("other"));
}

#[test]
fn total_limit_applies_before_recovery_or_enqueue_in_either_store() {
    let temp = Temp::new();
    let dir = temp.dir("full");
    let os = seed(
        &dir,
        Kind::OnlineSequencer,
        (1..=300)
            .map(|id| job(Kind::OnlineSequencer, id, State::Waiting, 1))
            .collect(),
    );
    let vp = seed(
        &dir,
        Kind::VirtualPiano,
        (1..=200)
            .map(|id| job(Kind::VirtualPiano, id, State::Waiting, 2))
            .collect(),
    );
    let mut queues = Queues::open(&dir).unwrap();
    assert_eq!(
        queues.enqueue(&[song(Kind::VirtualPiano, 1)], destination(), 3, &flag()),
        Ok(0)
    );
    for kind in [Kind::OnlineSequencer, Kind::VirtualPiano] {
        assert_eq!(
            queues.enqueue(&[song(kind, 400)], destination(), 3, &flag()),
            Err(QueuesError::Queue(Error::Full))
        );
    }
    assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), os);
    assert_eq!(fs::read(dir.join(VP_FILE_NAME)).unwrap(), vp);
    let os = seed(
        &dir,
        Kind::OnlineSequencer,
        (1..=301)
            .map(|id| job(Kind::OnlineSequencer, id, State::Downloading, 1))
            .collect(),
    );
    assert!(matches!(
        Queues::open(&dir),
        Err(QueuesError::Queue(Error::Full))
    ));
    assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), os);
    assert_eq!(fs::read(dir.join(VP_FILE_NAME)).unwrap(), vp);
}

#[test]
fn retry_prevalidates_both_stores_before_mutation_and_clear_retains_failures() {
    let temp = Temp::new();
    let dir = temp.dir("retry");
    let os = seed(
        &dir,
        Kind::OnlineSequencer,
        vec![job(Kind::OnlineSequencer, 1, State::Failed, 1)],
    );
    let mut duplicate = job(Kind::VirtualPiano, 2, State::Canceled, 3);
    duplicate.url = song(Kind::VirtualPiano, 1).url;
    let vp = seed(
        &dir,
        Kind::VirtualPiano,
        vec![job(Kind::VirtualPiano, 1, State::Waiting, 2), duplicate],
    );
    let mut queues = Queues::open(&dir).unwrap();
    assert_eq!(
        queues.retry(&["0-1", "1-2"], 5, &flag()),
        Err(QueuesError::Queue(Error::Duplicate))
    );
    assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), os);
    assert_eq!(fs::read(dir.join(VP_FILE_NAME)).unwrap(), vp);
    assert_eq!(queues.clear_finished(&flag()), Ok(1));
    assert_eq!(
        queues
            .snapshot()
            .iter()
            .map(|j| j.state)
            .collect::<Vec<_>>(),
        [State::Failed, State::Waiting]
    );
    assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), os);
    assert_eq!(queues.retry(&["0-1"], 6, &flag()), Ok(1));
    assert_eq!(queues.cancel(&["0-1", "1-1"], 7, &flag()), Ok(2));
    assert_eq!(queues.retry(&["0-1", "1-1"], 8, &flag()), Ok(2));
    assert!(queues.snapshot().iter().all(|j| j.state == State::Waiting));
}

#[test]
fn changed_peer_and_busy_second_stage_refuse_first_store_changes() {
    let temp = Temp::new();
    let dir = temp.dir("cas");
    let os = seed(
        &dir,
        Kind::OnlineSequencer,
        vec![job(Kind::OnlineSequencer, 1, State::Waiting, 1)],
    );
    let vp = seed(
        &dir,
        Kind::VirtualPiano,
        vec![job(Kind::VirtualPiano, 1, State::Waiting, 2)],
    );
    let mut queues = Queues::open(&dir).unwrap();
    let stage = dir.join(format!("{VP_FILE_NAME}.queue-writing"));
    fs::write(&stage, b"another writer").unwrap();
    assert_eq!(
        queues.cancel(&["0-1", "1-1"], 3, &flag()),
        Err(QueuesError::Queue(Error::Busy))
    );
    assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), os);
    assert_eq!(fs::read(dir.join(VP_FILE_NAME)).unwrap(), vp);
    fs::remove_file(stage).unwrap();
    let mut changed = os.clone();
    changed.push(b' ');
    fs::write(dir.join(FILE_NAME), &changed).unwrap();
    assert_eq!(
        queues.cancel(&["1-1"], 4, &flag()),
        Err(QueuesError::Queue(Error::Changed))
    );
    assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), changed);
    assert_eq!(fs::read(dir.join(VP_FILE_NAME)).unwrap(), vp);
    assert_eq!(
        queues.start_next(5, &flag()),
        Err(QueuesError::Queue(Error::Changed))
    );
}

#[test]
fn canceled_commands_and_noops_never_create_stores() {
    let temp = Temp::new();
    let dir = temp.dir("canceled");
    let mut queues = Queues::open(&dir).unwrap();
    let cancel = AtomicBool::new(true);
    assert_eq!(
        queues.enqueue(&[], destination(), 1, &cancel),
        Err(QueuesError::Queue(Error::Cancelled))
    );
    assert_eq!(
        queues.cancel(&[], 1, &cancel),
        Err(QueuesError::Queue(Error::Cancelled))
    );
    assert_eq!(
        queues.retry(&[], 1, &cancel),
        Err(QueuesError::Queue(Error::Cancelled))
    );
    assert_eq!(
        queues.clear_finished(&cancel),
        Err(QueuesError::Queue(Error::Cancelled))
    );
    assert_eq!(
        queues.start_next(1, &cancel),
        Err(QueuesError::Queue(Error::Cancelled))
    );
    assert!(!dir.exists());
}

#[test]
fn legacy_import_keeps_both_sources_and_only_copies_os_to_a_new_profile() {
    let temp = Temp::new();
    let source = temp.dir("source");
    let os = seed(
        &source,
        Kind::OnlineSequencer,
        vec![job(Kind::OnlineSequencer, 1, State::Canceled, 1)],
    );
    let vp = seed(
        &source,
        Kind::VirtualPiano,
        vec![job(Kind::VirtualPiano, 1, State::Downloading, 2)],
    );
    let target = temp.dir("imported");
    let queues = Queues::import_from(&source, &target, &flag()).unwrap();
    assert_eq!(queues.snapshot().len(), 1);
    assert_eq!(queues.snapshot()[0].state, State::Canceled);
    assert_eq!(fs::read(target.join(FILE_NAME)).unwrap(), os);
    assert!(!target.join(VP_FILE_NAME).exists());
    assert_eq!(fs::read(source.join(FILE_NAME)).unwrap(), os);
    assert_eq!(fs::read(source.join(VP_FILE_NAME)).unwrap(), vp);
    assert!(matches!(
        Queues::import_from(&source, &source, &flag()),
        Err(QueuesError::Queue(Error::DestinationExists))
    ));
    let existing = temp.dir("existing-vp");
    seed(&existing, Kind::VirtualPiano, vec![]);
    assert!(matches!(
        Queues::import_from(&source, &existing, &flag()),
        Err(QueuesError::Queue(Error::DestinationExists))
    ));
    assert!(!existing.join(FILE_NAME).exists());
    let canceled = temp.dir("canceled-import");
    assert!(matches!(
        Queues::import_from(&source, &canceled, &AtomicBool::new(true)),
        Err(QueuesError::Queue(Error::Cancelled))
    ));
    assert!(!canceled.exists());
}
