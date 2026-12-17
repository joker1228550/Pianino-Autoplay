//! A bounded local terminal receipt. Only numeric and enumerated data
//! enter it: no title, path, device ID, window handle, audio or key history.
//! Disk IO occurs after cleanup, never in the performance polling loop.
use super::{performance::StartTiming, profile::Mode, scheduler::TimingStats};
use pianino_midi::project_file::sha256;
use std::{
    fmt::Write as _,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

const MAGIC: &str = "P09-RECEIPT-1\n";
const LIMIT: usize = 4096;
const BAD: &str = "Не удалось сохранить технический отчёт P09.";
pub const FILE_NAME: &str = "last-performance.p09log";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    Completed,
    Cancelled,
    StopKey,
    PreparationFailure,
    WaitFailure,
    WaitTimeout,
    TargetLost,
    VoiceLost,
    BindFailure,
    TransportFailure,
    WorkerPanic,
}

#[derive(Clone, Copy, Debug)]
pub struct Receipt {
    pub mode: Mode,
    pub monitor: bool,
    pub offset_ms: i64,
    pub correction_ms: i64,
    pub reason: EndReason,
    pub frame: u64,
    pub duration: u64,
    pub cleanup_confirmed: bool,
    pub cleanup_failures: u32,
    pub start: StartTiming,
    pub timing: Option<TimingStats>,
}

fn checksum(body: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for byte in sha256(body) {
        write!(out, "{byte:02x}").expect("format into String");
    }
    out
}

fn valid(bytes: &[u8]) -> bool {
    if bytes.len() > LIMIT {
        return false;
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let Some((body, hash)) = text.rsplit_once("sha256=") else {
        return false;
    };
    body.starts_with(MAGIC)
        && hash
            .strip_suffix('\n')
            .is_some_and(|s| s == checksum(body.as_bytes()))
}

impl Receipt {
    fn encode(self) -> String {
        let mut text = String::from(MAGIC);
        let build = option_env!("GITHUB_SHA")
            .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .unwrap_or("unidentified");
        writeln!(text, "build={build}").unwrap();
        writeln!(text, "mode={:?}", self.mode).unwrap();
        writeln!(text, "monitor={}", self.monitor).unwrap();
        writeln!(text, "offset_ms={}", self.offset_ms).unwrap();
        writeln!(text, "correction_ms={}", self.correction_ms).unwrap();
        writeln!(text, "reason={:?}", self.reason).unwrap();
        writeln!(text, "frame={}", self.frame).unwrap();
        writeln!(text, "duration={}", self.duration).unwrap();
        writeln!(text, "cleanup_confirmed={}", self.cleanup_confirmed).unwrap();
        writeln!(text, "cleanup_failures={}", self.cleanup_failures).unwrap();
        for (name, value) in [
            ("voice_ms", self.start.voice_ms),
            ("interaction_down_ms", self.start.interaction_down_ms),
            ("interaction_up_ms", self.start.interaction_up_ms),
            ("manual_ready_ms", self.start.manual_ready_ms),
            ("transport_ms", self.start.transport_ms),
            ("first_midi_ms", self.start.first_midi_ms),
            ("vocal_observed_ms", self.start.vocal_observed_ms),
            ("cleaned_ms", self.start.cleaned_ms),
            ("voice_lead_ms", self.start.voice_lead_ms()),
        ] {
            match value {
                Some(n) => writeln!(text, "{name}={n}").unwrap(),
                None => writeln!(text, "{name}=unobserved").unwrap(),
            }
        }
        if let Some(t) = self.timing {
            writeln!(text, "midi_total={}", t.total).unwrap();
            writeln!(text, "midi_processed={}", t.processed).unwrap();
            writeln!(text, "midi_delivered={}", t.delivered).unwrap();
            writeln!(text, "midi_skipped={}", t.skipped).unwrap();
            writeln!(text, "midi_restored={}", t.restored).unwrap();
            writeln!(text, "max_due_lag_frames={}", t.max_due_lag_frames).unwrap();
            writeln!(text, "deadline_failed={}", t.deadline_failed).unwrap();
        }
        text.push_str("physical_audio_verified=false\nphysical_game_verified=false\n");
        let hash = checksum(text.as_bytes());
        writeln!(text, "sha256={hash}").unwrap();
        text
    }

    /// Replace only a recognized receipt; an interrupted or foreign
    /// staging file is preserved, not truncated. All writes stay local.
    pub fn save(self, root: &Path) -> Result<(), &'static str> {
        if !root.is_absolute() || !root.is_dir() {
            return Err(BAD);
        }
        let target = root.join(FILE_NAME);
        let stage = root.join("last-performance.writing");
        let text = self.encode();
        if text.len() > LIMIT {
            return Err(BAD);
        }
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .open(&stage)
            .map_err(|_| BAD)?;
        let result = (|| {
            match fs::symlink_metadata(&target) {
                Ok(meta) => {
                    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > LIMIT as u64
                    {
                        return Err(BAD);
                    }
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        if meta.file_attributes() & 0x400 != 0 {
                            return Err(BAD);
                        }
                    }
                    let mut previous = Vec::new();
                    File::open(&target)
                        .map_err(|_| BAD)?
                        .take(LIMIT as u64 + 1)
                        .read_to_end(&mut previous)
                        .map_err(|_| BAD)?;
                    if !valid(&previous) {
                        return Err(BAD);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(BAD),
            }
            file.write_all(text.as_bytes())
                .and_then(|()| file.sync_all())
                .map_err(|_| BAD)
        })();
        drop(file);
        let result = result.and_then(|()| fs::rename(&stage, &target).map_err(|_| BAD));
        if result.is_err() {
            let _ = fs::remove_file(stage);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::test_fs::TestDir;

    fn record(reason: EndReason) -> Receipt {
        Receipt {
            mode: Mode::Automatic,
            monitor: false,
            offset_ms: -100,
            correction_ms: 11,
            reason,
            frame: 100,
            duration: 44100,
            cleanup_confirmed: true,
            cleanup_failures: 2,
            start: StartTiming {
                voice_ms: Some(7),
                interaction_down_ms: Some(1007),
                ..StartTiming::default()
            },
            timing: None,
        }
    }

    #[test]
    fn receipt_is_bounded_checksummed_and_replaces_only_own_format() {
        let root = TestDir::new("p09-receipt");
        let path = root.0.join(FILE_NAME);
        record(EndReason::Cancelled).save(&root.0).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(valid(&bytes));
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(text.contains("voice_lead_ms=1000\n"));
        assert!(text.contains("vocal_observed_ms=unobserved\n"));
        assert!(text.contains("physical_game_verified=false\n"));
        assert!(text.len() <= LIMIT);
        record(EndReason::TargetLost).save(&root.0).unwrap();
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("reason=TargetLost\n")
        );
        fs::write(&path, b"foreign").unwrap();
        assert!(record(EndReason::Completed).save(&root.0).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"foreign");
        assert!(!root.0.join("last-performance.writing").exists());
    }

    #[test]
    fn interrupted_writer_and_tampering_are_not_overwritten() {
        let root = TestDir::new("p09-interrupt");
        let path = root.0.join(FILE_NAME);
        record(EndReason::TransportFailure).save(&root.0).unwrap();
        let original = fs::read(&path).unwrap();
        let stage = root.file("last-performance.writing", b"interrupted");
        assert!(record(EndReason::Completed).save(&root.0).is_err());
        assert_eq!(fs::read(&stage).unwrap(), b"interrupted");
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::remove_file(stage).unwrap();
        let mut tampered = original;
        tampered[MAGIC.len()] ^= 1;
        fs::write(&path, &tampered).unwrap();
        assert!(record(EndReason::Completed).save(&root.0).is_err());
        assert_eq!(fs::read(&path).unwrap(), tampered);
    }
}
