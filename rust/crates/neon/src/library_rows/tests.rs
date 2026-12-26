use super::*;
use crate::notes::loading::observation::{self, Stage};
use pianino_midi::{Project, project_file::sha256};
use std::{
    fs,
    sync::{Arc, Mutex, atomic::AtomicU64, mpsc},
    thread,
    time::{Duration, Instant},
};

const MIDI: &[u8] = include_bytes!("../../../../fixtures/neon-etude.mid");

struct Fixture {
    directory: PathBuf,
    song: Song,
}
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "pianino-row-information-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("local.mid");
        fs::write(&path, MIDI).unwrap();
        let path = path.canonicalize().unwrap();
        Self {
            directory,
            song: Song {
                id: 1,
                title: "Локальное упражнение".into(),
                path,
                digest: sha256(MIDI),
                favorite: false,
            },
        }
    }
    fn revision(&self) -> Revision {
        (self.directory.join("music.pnlib"), Some([3; 32]))
    }
    fn rows(&self) -> Rows {
        let mut rows = Rows::default();
        rows.page(self.revision(), [Source::from(&self.song)]);
        rows
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn finish(rows: &mut Rows) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while rows.active.is_some() {
        rows.poll();
        assert!(Instant::now() < deadline, "row reader did not finish");
        thread::yield_now();
    }
}

#[test]
fn visible_source_information_is_exact_read_only_and_never_reads_on_the_caller() {
    let fixture = Fixture::new();
    let initial = fs::read(&fixture.song.path).unwrap();
    let callers = Arc::new(Mutex::new(Vec::new()));
    let observed = callers.clone();
    let _watch = observation::watch(&fixture.song.path, move |_| {
        observed.lock().unwrap().push(thread::current().id());
    });
    let mut rows = fixture.rows();
    let mut lane = ReaderLane::default();
    assert_eq!(rows.information(&fixture.song), Information::Unknown);
    assert!(callers.lock().unwrap().is_empty());
    assert!(rows.schedule(&mut lane));
    assert_eq!(rows.information(&fixture.song), Information::Pending);
    assert!(!rows.schedule(&mut lane));
    finish(&mut rows);
    assert_eq!(
        rows.information(&fixture.song),
        Information::Known(Project::open(MIDI).unwrap().song().duration_us)
    );
    assert!(!callers.lock().unwrap().is_empty());
    assert!(
        callers
            .lock()
            .unwrap()
            .iter()
            .all(|id| *id != thread::current().id())
    );
    let read_count = callers.lock().unwrap().len();
    for _ in 0..1000 {
        assert!(matches!(
            rows.information(&fixture.song),
            Information::Known(_)
        ));
        assert!(!rows.schedule(&mut lane));
    }
    assert_eq!(callers.lock().unwrap().len(), read_count);
    assert_eq!(fs::read(&fixture.song.path).unwrap(), initial);
    assert!(!fixture.directory.join("music.pnlib").exists());
}

#[test]
fn one_completed_row_is_published_before_the_next_file_is_read() {
    let first = Fixture::new();
    let mut second = Fixture::new();
    second.song.id = 2;
    let second_reads = Arc::new(Mutex::new(0));
    let observed = second_reads.clone();
    let _watch = observation::watch(&second.song.path, move |_| {
        *observed.lock().unwrap() += 1;
    });
    let mut rows = first.rows();
    rows.page(
        first.revision(),
        [Source::from(&first.song), Source::from(&second.song)],
    );
    let mut lane = ReaderLane::default();
    assert!(rows.schedule(&mut lane));
    finish(&mut rows);
    assert!(matches!(
        rows.information(&first.song),
        Information::Known(_)
    ));
    assert_eq!(rows.information(&second.song), Information::Unknown);
    assert_eq!(*second_reads.lock().unwrap(), 0);
    assert_eq!(rows.timer_delay(), 25);
    assert!(rows.schedule(&mut lane));
    assert!(matches!(
        rows.information(&first.song),
        Information::Known(_)
    ));
    finish(&mut rows);
    assert!(matches!(
        rows.information(&second.song),
        Information::Known(_)
    ));
    assert!(*second_reads.lock().unwrap() > 0);
    assert_eq!(rows.timer_delay(), 0);
}

#[test]
fn missing_changed_invalid_and_cancelled_sources_are_distinct_without_repairs() {
    let fixture = Fixture::new();
    let source = Source::from(&fixture.song);
    let cancel = AtomicBool::new(false);
    let mut other = source.clone();
    other.digest[0] ^= 1;
    assert_eq!(read(&other, &cancel), Information::Changed);
    assert_eq!(fs::read(&source.path).unwrap(), MIDI);
    fs::write(&source.path, b"invalid score").unwrap();
    assert_eq!(read(&source, &cancel), Information::Invalid);
    fs::remove_file(&source.path).unwrap();
    assert_eq!(read(&source, &cancel), Information::Missing);
    cancel.store(true, Ordering::Release);
    assert_eq!(read(&source, &cancel), Information::Unknown);
    assert!(!source.path.exists());
}

#[test]
fn retired_page_or_library_revision_cannot_publish_to_the_current_rows() {
    let fixture = Fixture::new();
    let source = Source::from(&fixture.song);
    let mut rows = fixture.rows();
    rows.pending.push(source.clone());
    let old = rows.generation;
    let mut new_source = source.clone();
    new_source.id = 2;
    assert!(rows.page(fixture.revision(), [new_source.clone()]));
    rows.pending.push(new_source.clone());
    assert!(!rows.receive(Answer {
        generation: old,
        revision: fixture.revision(),
        rows: vec![(source.clone(), Information::Known(17))]
    }));
    assert!(rows.cache.is_empty());
    let mut different = fixture.revision();
    different.1 = Some([5; 32]);
    assert!(!rows.receive(Answer {
        generation: rows.generation,
        revision: different,
        rows: vec![(new_source.clone(), Information::Known(18))]
    }));
    assert!(!rows.receive(Answer {
        generation: rows.generation,
        revision: fixture.revision(),
        rows: vec![(source, Information::Known(19))]
    }));
    assert!(rows.cache.is_empty());
    assert!(rows.receive(Answer {
        generation: rows.generation,
        revision: fixture.revision(),
        rows: vec![(new_source, Information::Known(20))]
    }));
    assert_eq!(rows.cache.len(), 1);
    assert_eq!(rows.cache[0].information, Information::Known(20));
}

#[test]
fn source_path_and_digest_changes_never_reuse_another_cache_entry() {
    let fixture = Fixture::new();
    let mut rows = fixture.rows();
    rows.store(Source::from(&fixture.song), Information::Known(10));
    let mut other = fixture.song.clone();
    other.path = other.path.with_file_name("moved.mid");
    assert_eq!(rows.information(&other), Information::Unknown);
    other.path = fixture.song.path.clone();
    other.digest[10] ^= 1;
    assert_eq!(rows.information(&other), Information::Unknown);
    rows.store(Source::from(&other), Information::Changed);
    assert_eq!(rows.information(&fixture.song), Information::Unknown);
    assert_eq!(rows.cache.len(), 1);
    assert_eq!(rows.information(&other), Information::Changed);
}

#[test]
fn page_and_cache_are_bounded_and_index_revision_revalidates_information() {
    let fixture = Fixture::new();
    let source = Source::from(&fixture.song);
    let mut rows = Rows::default();
    let sources: Vec<_> = (0..1000)
        .map(|id| Source {
            id,
            ..source.clone()
        })
        .collect();
    assert!(rows.page(fixture.revision(), sources.clone()));
    assert_eq!(rows.visible.len(), PAGE_LIMIT);
    assert!(!rows.page(fixture.revision(), sources.clone()));
    for source in sources {
        rows.store(source, Information::Known(1));
    }
    assert_eq!(rows.cache.len(), CACHE_LIMIT);
    rows.store(source.clone(), Information::Missing);
    assert_eq!(rows.information(&fixture.song), Information::Missing);
    rows.page(fixture.revision(), [source.clone()]);
    assert_eq!(rows.timer_delay(), 0);
    let mut lane = ReaderLane::default();
    assert!(!rows.schedule(&mut lane));
    let mut revision = fixture.revision();
    revision.1 = Some([7; 32]);
    assert!(rows.page(revision, [source]));
    assert_eq!(rows.information(&fixture.song), Information::Unknown);
    assert_eq!(rows.timer_delay(), 25);
    assert!(rows.cache.is_empty());
    rows.hide();
    assert!(rows.visible.is_empty() && rows.pending.is_empty());
    assert_eq!(rows.timer_delay(), 0);
}

#[test]
fn subpanel_return_keeps_read_information_but_retires_pending_publication() {
    let fixture = Fixture::new();
    let mut rows = fixture.rows();
    let source = Source::from(&fixture.song);
    rows.store(source.clone(), Information::Known(3000));
    let generation = rows.generation;
    rows.pending.push(source.clone());
    rows.hide();
    assert!(!rows.receive(Answer {
        generation,
        revision: fixture.revision(),
        rows: vec![(source.clone(), Information::Invalid)]
    }));
    assert_eq!(rows.timer_delay(), 0);
    assert!(rows.page(fixture.revision(), [source]));
    assert_eq!(rows.information(&fixture.song), Information::Known(3000));
    assert!(!rows.schedule(&mut ReaderLane::default()));
    assert_eq!(rows.timer_delay(), 0);
}

#[test]
fn changing_page_during_read_retires_the_receiver_and_preserves_the_new_source() {
    let fixture = Fixture::new();
    let replacement = Fixture::new();
    let (arrived, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let stages = Arc::new(Mutex::new(Vec::new()));
    let observed = stages.clone();
    let _watch = observation::watch(&fixture.song.path, move |stage| {
        observed.lock().unwrap().push(stage);
        if matches!(stage, Stage::Read(_)) {
            arrived.send(()).unwrap();
            wait.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }
    });
    let mut rows = fixture.rows();
    let mut lane = ReaderLane::default();
    assert!(rows.schedule(&mut lane));
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!rows.poll());
    assert!(rows.page(replacement.revision(), [Source::from(&replacement.song)]));
    assert!(rows.schedule(&mut lane));
    release.send(()).unwrap();
    finish(&mut rows);
    assert!(
        stages
            .lock()
            .unwrap()
            .iter()
            .all(|stage| matches!(stage, Stage::Read(_)))
    );
    assert_eq!(rows.information(&fixture.song), Information::Unknown);
    assert!(matches!(
        rows.information(&replacement.song),
        Information::Known(_)
    ));
    assert_eq!(rows.cache.len(), 1);
}

#[test]
fn visible_labels_keep_precise_time_source_format_tags_and_user_check_separate() {
    let fixture = Fixture::new();
    assert_eq!(clock(61_999_999), "01:01.999");
    assert_eq!(clock(3_661_001_999), "1:01:01.001");
    assert_eq!(format(&fixture.song), "MIDI");
    assert_eq!(tags(&[]), "Теги: нет");
    let text = help(
        &fixture.song,
        Information::Changed,
        &["Руки".into(), "Ёж 🎹".into()],
        true,
    );
    for part in [
        fixture.song.path.to_string_lossy().as_ref(),
        "Формат файла: MIDI",
        "Длительность партитуры: неизвестна",
        "файл изменился; требуется явное обновление",
        "Теги: Руки, Ёж 🎹",
        "Проверено пользователем: да",
    ] {
        assert!(text.contains(part), "missing {part}");
    }
    assert!(!text.contains("длительность исходной партитуры"));
}
