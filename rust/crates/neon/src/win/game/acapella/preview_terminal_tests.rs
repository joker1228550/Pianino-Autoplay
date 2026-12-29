//! Real mailbox/join and Panel::poll integration with a controlled terminal worker.
use super::*;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "pianino-preview-terminal-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn panel(&self) -> Panel {
        use pianino_assist::majestic::{self, Tempo};
        use pianino_neon::acapella::audio::analysis::PreparedVocal;

        // One bounded test note and an existing synthetic decoder fixture.
        const MIDI: &[u8] = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\x80MTrk\x00\x00\x00\x0d\x00\x90\x3c\x40\x83\x00\x80\x3c\x00\x00\xff\x2f\x00";
        let project = pianino_midi::Project::open(MIDI).unwrap();
        let mapping = keys::Mapping::Virtual;
        let review = majestic::prepare(&project, &mapping.preparation(), Tempo::Keep).unwrap();
        let mut panel = Panel::from_root(
            self.0.clone(),
            Some((1, [1; 32])),
            "Terminal preview fixture".into(),
            Arc::new(review),
            mapping,
            [0x77, 0x78, 0x79],
        );
        let (binding, reader) = PreparedVocal::attach(
            SongIdentity {
                id: 1,
                digest: [1; 32],
            },
            PathBuf::from(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/p09/synthetic.ogg"
            )),
            Settings::default(),
            &AtomicBool::new(false),
        )
        .unwrap();
        panel.binding = Some(binding);
        panel.report = Some(reader.verified_report().unwrap());
        assert!(panel.preview_position().unwrap().1 > 1900);
        panel
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wait_finished(panel: &Panel) {
    let start = Instant::now();
    while !panel.preview.as_ref().unwrap().finished() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "terminal worker did not finish"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn late_preview_seek_survives_eof_mailbox_and_panel_poll() {
    let fixture = Fixture::new();
    let mut panel = fixture.panel();
    let duration = panel.preview_position().unwrap().1;
    let (job, ready, release) = preview::terminal_stub(duration, true, Ok(()));
    panel.preview = Some(job);
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    // Finished is already published, but the thread still owns cleanup.
    // A stale terminal status alone cannot finalize or remove the Job.
    assert!(!panel.preview.as_ref().unwrap().finished());
    assert!(panel.poll());
    assert!(panel.preview_active());
    assert_eq!(
        panel.preview_status.unwrap().state,
        pianino_output::State::Finished
    );
    assert_eq!(panel.preview_cue, 0);
    // Accepted after the worker's final EOF check, before cleanup completes.
    panel.seek_vocal(1000);
    panel.preview.as_ref().unwrap().seek_by(250);
    panel.preview.as_ref().unwrap().seek_by(-25);
    assert_eq!(panel.preview_position(), Some((1225, duration)));
    let _ = panel.poll();
    assert!(panel.preview_active());
    assert_eq!(panel.preview_cue, 0); // mailbox position is not yet a local cue
    assert_eq!(panel.preview_position(), Some((1225, duration)));
    release.send(()).unwrap();
    wait_finished(&panel);
    assert!(panel.poll());
    assert_eq!(panel.preview_position(), Some((1225, duration)));
    assert_eq!(panel.preview_cue, 1225);
    assert!(panel.preview_status.is_none());
    assert!(!panel.preview_active());
    assert!(!panel.live_active());
    assert!(!panel.checking());
    assert!(!panel.error);
    assert!(!panel.poll());
    // A subsequent idle seek also stays local and starts nothing.
    panel.seek_vocal(1500);
    assert_eq!(panel.preview_position(), Some((1500, duration)));
    assert!(!panel.preview_active());
    assert!(std::fs::read_dir(&fixture.0).unwrap().next().is_none());
}

#[test]
fn preview_seek_after_worker_exit_is_preserved_until_the_next_explicit_play() {
    let fixture = Fixture::new();
    let mut panel = fixture.panel();
    let duration = panel.preview_position().unwrap().1;
    let (job, ready, release) = preview::terminal_stub(duration, true, Ok(()));
    panel.preview = Some(job);
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    release.send(()).unwrap();
    wait_finished(&panel);
    assert!(!panel.preview_stopping()); // internal cleanup is not a UI Stop
    panel.command(0, true, PREVIEW); // pause toggle cannot reopen the device
    assert!(panel.preview_paused());
    panel.seek_vocal(1700);
    assert!(panel.poll());
    assert_eq!(panel.preview_cue, 1700);
    assert_eq!(panel.preview_position(), Some((1700, duration)));
    assert!(!panel.preview_active());
    assert!(!panel.live_active());
}

#[test]
fn preview_terminal_stop_failure_and_cleanup_uncertainty_win_over_seek() {
    for case in 0..3 {
        let fixture = Fixture::new();
        let mut panel = fixture.panel();
        let duration = panel.preview_position().unwrap().1;
        let result = if case == 1 {
            Err("terminal fixture error".into())
        } else {
            Ok(())
        };
        let (job, ready, release) = preview::terminal_stub(duration, case != 2, result);
        panel.preview = Some(job);
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        panel.seek_vocal(1700);
        if case == 0 {
            panel.command(0, true, PREVIEW_STOP);
            panel.seek_vocal(1900); // late input cannot override explicit Stop
        }
        release.send(()).unwrap();
        wait_finished(&panel);
        assert!(panel.poll());
        assert_eq!(panel.preview_cue, 0, "case {case}");
        assert_eq!(panel.preview_position(), Some((0, duration)), "case {case}");
        assert!(!panel.preview_active());
        assert!(panel.preview_status.is_none());
        assert_eq!(panel.uncertain_cleanup, case == 2);
        assert_eq!(panel.error, case != 0);
    }
}

#[test]
fn preview_natural_eof_without_seek_keeps_the_original_end_position() {
    let fixture = Fixture::new();
    let mut panel = fixture.panel();
    let duration = panel.preview_position().unwrap().1;
    let (job, ready, release) = preview::terminal_stub(duration, true, Ok(()));
    panel.preview = Some(job);
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    release.send(()).unwrap();
    wait_finished(&panel);
    assert!(panel.poll());
    assert_eq!(panel.preview_position(), Some((duration, duration)));
    assert_eq!(
        panel.preview_status.unwrap().state,
        pianino_output::State::Finished
    );
    assert!(!panel.error);
    assert!(!panel.preview_active());
}
