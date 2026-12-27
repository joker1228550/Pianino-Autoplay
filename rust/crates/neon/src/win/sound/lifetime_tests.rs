//! Real sound owner transitions. No audio endpoint or HWND is required.
use super::*;
use std::{
    fs,
    sync::{atomic::AtomicU64, mpsc},
    thread,
    time::{Duration, Instant},
};

fn panel() -> Panel {
    let mut panel = Panel::new("local.mid".into());
    panel.open = true;
    panel
}

fn wait(panel: &mut Panel) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while panel.job.is_some() {
        panel.poll();
        assert!(Instant::now() < deadline, "sound worker did not finish");
        thread::yield_now();
    }
}

fn blocked(
    panel: &mut Panel,
    operation: Operation,
    result: Result<Done, Failure>,
) -> mpsc::Sender<()> {
    let (started, ready) = mpsc::channel();
    let (release, finish) = mpsc::channel();
    panel
        .start(operation, move |_| {
            started.send(()).unwrap();
            finish.recv().unwrap();
            result
        })
        .unwrap();
    ready.recv().unwrap();
    panel.matching = operation != Operation::SoundExport;
    panel.exporting = operation == Operation::SoundExport;
    release
}

fn outputs(failure: Option<&str>) -> Done {
    Done::Outputs(Outputs {
        audio: vec![("available".into(), "Available output".into())],
        midi: Vec::new(),
        sources: Vec::new(),
        warning: failure.unwrap_or("No MIDI outputs").into(),
        failure: failure.map(str::to_owned),
    })
}

#[test]
fn cancelled_preparation_retains_owner_and_never_installs_late_results() {
    for (operation, result) in [
        (
            Operation::SoundPreparation,
            Done::Measured(Levels {
                gains: [1., 0.8],
                frames: [100, 120],
            }),
        ),
        (
            Operation::SoundPreparation,
            Done::MidiReady {
                frames: 100,
                notes: 1,
            },
        ),
        (Operation::SoundOutputs, outputs(None)),
    ] {
        let mut panel = panel();
        let release = blocked(&mut panel, operation, Ok(result));
        panel.cancel();
        panel.poll();
        assert!(panel.job.is_some());
        assert!(panel.matching && panel.open);
        assert!(panel.start(operation, |_| Ok(Done::Saved)).is_err());
        assert!(panel.levels.is_none() && panel.picker.is_none());
        release.send(()).unwrap();
        wait(&mut panel);
        assert!(!panel.matching && !panel.exporting && !panel.error);
        assert!(panel.levels.is_none() && panel.picker.is_none());
        assert_eq!(panel.duration, 0);
        assert_eq!(panel.midi_notes, 0);
        assert_eq!(panel.exports, 0);
        assert!(panel.fault.is_none());
    }
}

#[test]
fn fault_text_is_not_cancellation_and_late_panic_remains_typed() {
    let mut panel = panel();
    let release = blocked(
        &mut panel,
        Operation::SoundPreparation,
        Err(Failure::Fault(Detail {
            message: wav::CANCELLED.into(),
            reason: Reason::Preparation,
        })),
    );
    panel.cancel();
    release.send(()).unwrap();
    wait(&mut panel);
    assert!(panel.error);
    assert_eq!(panel.status, wav::CANCELLED);
    assert_eq!(panel.fault.unwrap().reason, Reason::Preparation);

    panel.error = false;
    panel.fault = None;
    let (started, ready) = mpsc::channel();
    let (release, finish) = mpsc::channel();
    panel
        .start(Operation::SoundOutputs, move |_| {
            started.send(()).unwrap();
            finish.recv().unwrap();
            panic!("output enumeration panic");
        })
        .unwrap();
    ready.recv().unwrap();
    panel.cancel();
    release.send(()).unwrap();
    wait(&mut panel);
    assert!(panel.error);
    assert_eq!(
        panel.fault,
        Some(Fault {
            operation: Operation::SoundOutputs,
            reason: Reason::WorkerPanic,
        })
    );
}

#[test]
fn partial_output_fault_survives_cancel_but_benign_absence_is_not_failure() {
    let mut cancelled = panel();
    let release = blocked(
        &mut cancelled,
        Operation::SoundOutputs,
        Ok(outputs(Some("audio endpoint failure"))),
    );
    cancelled.cancel();
    release.send(()).unwrap();
    wait(&mut cancelled);
    assert!(cancelled.error && cancelled.picker.is_none());
    assert_eq!(cancelled.status, "audio endpoint failure");
    assert_eq!(
        cancelled.fault,
        Some(Fault {
            operation: Operation::SoundOutputs,
            reason: Reason::OutputEnumeration,
        })
    );

    let mut available = panel();
    let release = blocked(
        &mut available,
        Operation::SoundOutputs,
        Ok(outputs(Some("MIDI endpoint failure"))),
    );
    release.send(()).unwrap();
    wait(&mut available);
    assert!(available.picker.is_some() && !available.error);
    assert_eq!(available.status, "MIDI endpoint failure");
    assert_eq!(available.fault.unwrap().reason, Reason::OutputEnumeration);
}

#[test]
fn ordinary_close_survives_update_refusal_and_replays_once_after_join() {
    let mut panel = panel();
    let release = blocked(&mut panel, Operation::SoundOutputs, Ok(outputs(None)));
    assert!(panel.request_window_close(false));
    assert!(!panel.close_window_after_job);
    assert!(!panel.take_window_close(false));
    assert!(panel.request_window_close(true));
    assert!(panel.request_window_close(false));
    assert!(panel.close_window_after_job);
    assert!(!panel.take_window_close(false));
    release.send(()).unwrap();
    wait(&mut panel);
    assert!(!panel.take_window_close(true));
    assert!(panel.close_window_after_job);
    assert!(panel.take_window_close(false));
    panel.window_close_posted(false);
    assert!(panel.close_window_after_job && panel.error);
    assert!(panel.take_window_close(false));
    panel.window_close_posted(true);
    assert!(!panel.take_window_close(false));
}

#[test]
fn timer_failure_retains_unfinished_job_and_its_final_fault() {
    let mut panel = panel();
    let release = blocked(
        &mut panel,
        Operation::SoundPreparation,
        Err(Failure::Fault(Detail {
            message: "late preparation failure".into(),
            reason: Reason::Preparation,
        })),
    );
    panel.timer_failed();
    panel.poll();
    assert!(panel.job.is_some() && panel.matching);
    assert!(panel.error);
    assert!(
        panel
            .start(Operation::SoundOutputs, |_| Ok(outputs(None)))
            .is_err()
    );
    release.send(()).unwrap();
    wait(&mut panel);
    assert!(panel.error && panel.job.is_none());
    assert_eq!(panel.status, "late preparation failure");
    panel.timer_failed();
    assert_eq!(panel.status, "late preparation failure");
    assert_eq!(panel.fault.unwrap().reason, Reason::Preparation);
}

#[test]
fn post_pump_drain_joins_once_and_preserves_late_fault() {
    let mut panel = panel();
    let (started, ready) = mpsc::channel();
    panel
        .start(Operation::SoundExport, move |cancel| {
            started.send(()).unwrap();
            while !cancel.load(Ordering::Acquire) {
                thread::yield_now();
            }
            Err(Failure::Fault(Detail {
                message: "publication failed".into(),
                reason: Reason::Publication,
            }))
        })
        .unwrap();
    ready.recv().unwrap();
    panel.exporting = true;
    panel.drain();
    assert!(panel.error && panel.job.is_none() && !panel.exporting);
    let fault = panel.fault.take().unwrap();
    assert_eq!(
        fault,
        Fault {
            operation: Operation::SoundExport,
            reason: Reason::Publication,
        }
    );
    panel.drain();
    assert!(panel.fault.is_none());
    assert_eq!(panel.status, "publication failed");
}

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "pianino-sound-lifetime-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).unwrap();
        Self(directory)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn bank() -> Bank {
    let mut bytes = b"PNPIANO1".to_vec();
    bytes.extend(44_100_i32.to_le_bytes());
    bytes.extend(66_i32.to_le_bytes());
    bytes.extend(0.6_f64.to_le_bytes());
    for (low, high) in [(1, 80), (81, 127)] {
        for region in 0..33_i32 {
            let first = 21 + region * 88 / 33;
            let last = 20 + (region + 1) * 88 / 33;
            for value in [first, last, first, low, high, -1, -1, 2] {
                bytes.extend(value.to_le_bytes());
            }
            bytes.extend(0_f64.to_le_bytes());
            bytes.extend(1_f64.to_le_bytes());
            bytes.extend(100_i16.to_le_bytes());
            bytes.extend((-100_i16).to_le_bytes());
        }
    }
    Bank::decode(&bytes).unwrap()
}

#[test]
fn published_wav_survives_late_cancel_and_is_reported_saved_once() {
    published_wav(false);
}

#[test]
fn published_wav_preserves_timer_failure_and_success_as_separate_facts() {
    published_wav(true);
}

fn published_wav(timer_failure: bool) {
    let directory = Directory::new();
    let source = directory.0.join("source.mid");
    // One quarter-note C4 at 96 ticks per quarter. The production preview
    // rejects a note-off at the same tick as its note-on before any WAV exists.
    let score =
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x50\x60\x80\x3c\0\0\xff\x2f\0";
    fs::write(&source, score).unwrap();
    let path = directory.0.join("saved.wav");
    let output = path.clone();
    let (published, publication) = mpsc::channel();
    let (release, finish) = mpsc::channel();
    let mut panel = Panel::new(source.clone());
    panel.file = "saved.wav".into();
    panel
        .start(Operation::SoundExport, move |cancel| {
            let song = pianino_midi::parse(score).unwrap();
            let bank = bank();
            let preview = pianino_preview::Preview::prepare(&song, &bank).unwrap();
            wav::export_stereo(&output, preview, cancel)
                .map_err(|error| preview_failure(error, Reason::Publication))?;
            published.send(()).unwrap();
            finish.recv().unwrap();
            Ok(Done::Saved)
        })
        .unwrap();
    panel.exporting = true;
    publication.recv().unwrap();
    let saved = fs::read(&path).unwrap();
    assert_eq!(&saved[..4], b"RIFF");
    assert!(panel.request_window_close(true));
    if timer_failure {
        panel.timer_failed();
    }
    panel.poll();
    assert!(panel.job.is_some());
    release.send(()).unwrap();
    wait(&mut panel);
    assert_eq!(panel.exports, 1);
    assert_eq!(panel.error, timer_failure);
    assert!(panel.fault.is_none());
    if timer_failure {
        assert!(panel.status.contains("Не удалось запустить таймер окна"));
        assert!(panel.status.contains("WAV сохранён"));
    } else {
        assert!(panel.status.contains("Сохранено"));
    }
    assert_eq!(fs::read(&path).unwrap(), saved);
    assert_eq!(fs::read(&source).unwrap(), score);
    panel.drain();
    assert_eq!(panel.exports, 1);
    assert!(panel.take_window_close(false));
}
