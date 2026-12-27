use super::*;
use pianino_midi::project_file::sha256;
use std::{
    sync::{atomic::AtomicU64, mpsc},
    time::{Duration, Instant},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "pianino-library-import-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }
    fn input(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }
    fn panel(&self, scan: Option<Scan>) -> Panel {
        let directory = self.0.join("Music");
        Panel::new(
            Library::open(directory.clone()).unwrap(),
            playlist::Deck::new(Some(directory)),
            scan,
            None,
        )
    }
    fn bytes(&self) -> Vec<u8> {
        fs::read(self.0.join("Music/music.pnlib")).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn finish(panel: &mut Panel) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !panel.finish_import() {
        assert!(
            Instant::now() < deadline,
            "library reader did not terminate"
        );
        std::thread::yield_now();
    }
    assert!(!panel.busy());
}

#[test]
fn full_library_cancel_close_reopen_retains_one_reader_and_never_commits_its_late_batch() {
    let fixture = Fixture::new();
    let existing = fixture.input("Existing.txt", b"t y u");
    let fresh = fixture.input("Fresh.txt", b"u y t");
    let mut panel = fixture.panel(None);
    panel.lib.add(vec![(existing, sha256(b"t y u"))]).unwrap();
    panel.view.query = "Existing".into();
    panel.rebuild(Some(1));
    panel.focus = Search;
    let before = fixture.bytes();
    let (entered, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let input = fresh.clone();
    panel.scan = Some(
        Scan::spawn(move |cancel, counts| {
            let files = prepare(vec![input], cancel, |done, total| {
                counts.update(done, total)
            })?;
            entered.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            Ok(files)
        })
        .unwrap(),
    );
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(panel.progress(), Some((1, 1)));
    assert!(panel.cancel_import());
    assert!(panel.busy());
    assert!(panel.cancelling());
    assert_eq!(panel.progress(), None);
    assert_eq!(panel.view.query, "Existing");
    assert_eq!(panel.view.selected(&panel.lib), Some(1));
    assert!(!panel.finish_import());
    // Admission returns before touching a timer or creating another reader.
    start(0, &mut panel, vec![fresh.clone()], false).unwrap();
    assert!(panel.busy());
    assert!(!panel.cancel_import());
    let mut retired = None;
    retire_scan(&mut panel.scan, &mut retired);
    assert!(panel.scan.is_none());
    assert!(retired.is_some());
    assert!(Scan::take_finished(&mut retired).is_none());
    drop(panel);

    let mut reopened = fixture.panel(retired.take());
    assert!(reopened.cancelling());
    assert!(reopened.busy());
    assert_eq!(reopened.message, DRAINING);
    start(0, &mut reopened, vec![fresh.clone()], false).unwrap();
    assert_eq!(fixture.bytes(), before);
    release.send(()).unwrap();
    finish(&mut reopened);
    assert_eq!(reopened.message, CANCELLED);
    assert!(!reopened.error);
    assert_eq!(reopened.lib.songs().len(), 1);
    assert_eq!(fixture.bytes(), before);
    assert!(!fixture.0.join("Music/music.pnlib.writing").exists());

    reopened.scan = Some(
        Scan::spawn(move |cancel, counts| {
            prepare(vec![fresh], cancel, |done, total| {
                counts.update(done, total)
            })
        })
        .unwrap(),
    );
    finish(&mut reopened);
    assert!(!reopened.error, "{}", reopened.message);
    assert_eq!(reopened.lib.songs().len(), 2);
    assert_ne!(fixture.bytes(), before);
    assert_eq!(reopened.view.selected(&reopened.lib), Some(1));
}

#[test]
fn full_library_failed_batch_does_not_commit_a_valid_prefix() {
    let fixture = Fixture::new();
    let existing = fixture.input("Existing.txt", b"t y u");
    let fresh = fixture.input("Fresh.txt", b"u y t");
    let broken = fixture.input("Broken.mid", b"MThd\0\0\0\x06\0");
    let mut panel = fixture.panel(None);
    panel.lib.add(vec![(existing, sha256(b"t y u"))]).unwrap();
    panel.rebuild(Some(1));
    let before = fixture.bytes();
    panel.scan = Some(
        Scan::spawn(move |cancel, counts| {
            prepare(vec![fresh, broken], cancel, |done, total| {
                counts.update(done, total)
            })
        })
        .unwrap(),
    );
    finish(&mut panel);
    assert!(panel.error);
    assert!(panel.message.contains("Broken.mid"));
    assert_eq!(panel.lib.songs().len(), 1);
    assert_eq!(fixture.bytes(), before);
    assert!(!fixture.0.join("Music/music.pnlib.writing").exists());
}
