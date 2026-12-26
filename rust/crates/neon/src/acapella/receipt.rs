//! Bounded typed terminal evidence. A pending record is persisted before
//! releasing the helper lease; only the matching revision may finalize it.
//! No title, path, device ID, HWND, audio or physical key history is exported.
use super::{
    audio::fault::Faults, performance::StartTiming, profile::Mode, scheduler::TimingStats,
};
use pianino_midi::project_file::sha256;
use pianino_output::State;
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAGIC: &str = "P09-RECEIPT-2\n";
const LEGACY: &str = "P09-RECEIPT-1\n";
pub const LIMIT: usize = 4096;
const BAD: &str = "Не удалось сохранить или прочитать технический отчёт P09.";
const STALE: &str =
    "Отчёт P09 уже относится к следующему сеансу; прежний результат не заменил его.";
pub const FILE_NAME: &str = "last-performance.p09log";
const STAGE_NAME: &str = "last-performance.writing";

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
    WorkerUnresponsive,
    InputOwnerLost,
    UiUnavailable,
    SeekFailure,
    FinalizationPending,
    FinalizationFailure,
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
    pub audio: Option<State>,
    pub audio_faults: Option<Faults>,
    pub audio_cleanup: Option<bool>,
    pub input_cleanup: Option<bool>,
    pub cleanup_confirmed: bool,
    pub cleanup_failures: u32,
    pub start: StartTiming,
    pub timing: Option<TimingStats>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Finalization {
    Pending,
    Confirmed,
    Failed,
    LegacyUnobserved,
}

struct Record {
    receipt: Receipt,
    build: String,
    revision: u64,
    finalization: Finalization,
}

/// A successful pending publication, not an ownership token for input or
/// audio. Its digest prevents an old Job from overwriting a later receipt
/// after the helper has released the interlock.
pub struct PendingReceipt {
    root: PathBuf,
    receipt: Receipt,
    build: String,
    revision: u64,
    expected: [u8; 32],
}

fn checksum(body: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for byte in sha256(body) {
        write!(out, "{byte:02x}").expect("format into String");
    }
    out
}

fn build() -> String {
    option_env!("GITHUB_SHA")
        .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap_or("unidentified")
        .to_owned()
}

fn fault_codes(faults: Option<Faults>) -> String {
    match faults {
        None => "unobserved".into(),
        Some(faults) if faults.is_empty() => "none".into(),
        Some(faults) => faults
            .iter()
            .map(|fault| fault.code())
            .collect::<Vec<_>>()
            .join(","),
    }
}

impl Record {
    fn encode(&self) -> String {
        let r = self.receipt;
        let mut text = String::from(MAGIC);
        writeln!(text, "build={}", self.build).unwrap();
        writeln!(text, "revision={}", self.revision).unwrap();
        writeln!(text, "finalization={:?}", self.finalization).unwrap();
        writeln!(text, "mode={:?}", r.mode).unwrap();
        writeln!(text, "monitor={}", r.monitor).unwrap();
        writeln!(text, "offset_ms={}", r.offset_ms).unwrap();
        writeln!(text, "correction_ms={}", r.correction_ms).unwrap();
        writeln!(text, "reason={:?}", r.reason).unwrap();
        writeln!(text, "frame={}", r.frame).unwrap();
        writeln!(text, "duration={}", r.duration).unwrap();
        match r.audio {
            Some(state) => writeln!(text, "audio={state:?}").unwrap(),
            None => text.push_str("audio=unobserved\n"),
        }
        match r.audio_faults {
            Some(faults) => writeln!(text, "audio_faults={}", faults.bits()).unwrap(),
            None => text.push_str("audio_faults=unobserved\n"),
        }
        writeln!(text, "audio_fault_codes={}", fault_codes(r.audio_faults)).unwrap();
        for (name, value) in [
            ("audio_cleanup", r.audio_cleanup),
            ("input_cleanup", r.input_cleanup),
        ] {
            match value {
                Some(value) => writeln!(text, "{name}={value}").unwrap(),
                None => writeln!(text, "{name}=unobserved").unwrap(),
            }
        }
        writeln!(text, "cleanup_confirmed={}", r.cleanup_confirmed).unwrap();
        writeln!(text, "cleanup_failures={}", r.cleanup_failures).unwrap();
        for (name, value) in [
            ("voice_ms", r.start.voice_ms),
            ("interaction_down_ms", r.start.interaction_down_ms),
            ("interaction_up_ms", r.start.interaction_up_ms),
            ("manual_ready_ms", r.start.manual_ready_ms),
            ("transport_ms", r.start.transport_ms),
            ("first_midi_ms", r.start.first_midi_ms),
            ("vocal_observed_ms", r.start.vocal_observed_ms),
            ("cleaned_ms", r.start.cleaned_ms),
            ("voice_lead_ms", r.start.voice_lead_ms()),
        ] {
            match value {
                Some(n) => writeln!(text, "{name}={n}").unwrap(),
                None => writeln!(text, "{name}=unobserved").unwrap(),
            }
        }
        if let Some(t) = r.timing {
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

    fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > LIMIT {
            return Err(BAD);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
        let (body, hash) = text.rsplit_once("sha256=").ok_or(BAD)?;
        if hash.strip_suffix('\n') != Some(checksum(body.as_bytes()).as_str()) {
            return Err(BAD);
        }
        let (legacy, body) = if let Some(body) = body.strip_prefix(MAGIC) {
            (false, body)
        } else if let Some(body) = body.strip_prefix(LEGACY) {
            (true, body)
        } else {
            return Err(BAD);
        };
        let mut values = BTreeMap::new();
        for line in body.lines() {
            let (name, value) = line.split_once('=').ok_or(BAD)?;
            if values.insert(name, value).is_some() {
                return Err(BAD);
            }
        }
        fn take<'a>(
            values: &mut BTreeMap<&'a str, &'a str>,
            key: &str,
        ) -> Result<&'a str, &'static str> {
            values.remove(key).ok_or(BAD)
        }
        fn number<'a, T: std::str::FromStr>(
            values: &mut BTreeMap<&'a str, &'a str>,
            key: &str,
        ) -> Result<T, &'static str> {
            take(values, key)?.parse().map_err(|_| BAD)
        }
        fn optional<'a, T: std::str::FromStr>(
            values: &mut BTreeMap<&'a str, &'a str>,
            key: &str,
        ) -> Result<Option<T>, &'static str> {
            match take(values, key)? {
                "unobserved" => Ok(None),
                value => value.parse().map(Some).map_err(|_| BAD),
            }
        }
        let build = take(&mut values, "build")?;
        if build != "unidentified"
            && !(build.len() == 40 && build.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(BAD);
        }
        let revision = if legacy {
            0
        } else {
            number(&mut values, "revision")?
        };
        let finalization = if legacy {
            Finalization::LegacyUnobserved
        } else {
            match take(&mut values, "finalization")? {
                "Pending" => Finalization::Pending,
                "Confirmed" => Finalization::Confirmed,
                "Failed" => Finalization::Failed,
                "LegacyUnobserved" => Finalization::LegacyUnobserved,
                _ => return Err(BAD),
            }
        };
        if revision == 0 && finalization != Finalization::LegacyUnobserved {
            return Err(BAD);
        }
        let mode = match take(&mut values, "mode")? {
            "Automatic" => Mode::Automatic,
            "Continuous" => Mode::Continuous,
            "Chords" => Mode::Chords,
            _ => return Err(BAD),
        };
        let monitor = number(&mut values, "monitor")?;
        let offset_ms = number(&mut values, "offset_ms")?;
        let correction_ms = number(&mut values, "correction_ms")?;
        let reason = match take(&mut values, "reason")? {
            "Completed" => EndReason::Completed,
            "Cancelled" => EndReason::Cancelled,
            "StopKey" => EndReason::StopKey,
            "PreparationFailure" => EndReason::PreparationFailure,
            "WaitFailure" => EndReason::WaitFailure,
            "WaitTimeout" => EndReason::WaitTimeout,
            "TargetLost" => EndReason::TargetLost,
            "VoiceLost" => EndReason::VoiceLost,
            "BindFailure" => EndReason::BindFailure,
            "TransportFailure" => EndReason::TransportFailure,
            "WorkerPanic" => EndReason::WorkerPanic,
            "WorkerUnresponsive" => EndReason::WorkerUnresponsive,
            "InputOwnerLost" => EndReason::InputOwnerLost,
            "UiUnavailable" => EndReason::UiUnavailable,
            "SeekFailure" => EndReason::SeekFailure,
            "FinalizationPending" => EndReason::FinalizationPending,
            "FinalizationFailure" => EndReason::FinalizationFailure,
            _ => return Err(BAD),
        };
        let frame = number(&mut values, "frame")?;
        let duration = number(&mut values, "duration")?;
        let (audio, audio_faults, audio_cleanup, input_cleanup) = if legacy {
            (None, None, None, None)
        } else {
            let audio = match take(&mut values, "audio")? {
                "Ready" => Some(State::Ready),
                "Playing" => Some(State::Playing),
                "Paused" => Some(State::Paused),
                "Stopped" => Some(State::Stopped),
                "Finished" => Some(State::Finished),
                "Failed" => Some(State::Failed),
                "unobserved" => None,
                _ => return Err(BAD),
            };
            let audio_faults = optional::<u64>(&mut values, "audio_faults")?
                .map(|bits| Faults::from_bits(bits).ok_or(BAD))
                .transpose()?;
            if take(&mut values, "audio_fault_codes")? != fault_codes(audio_faults) {
                return Err(BAD);
            }
            (
                audio,
                audio_faults,
                optional(&mut values, "audio_cleanup")?,
                optional(&mut values, "input_cleanup")?,
            )
        };
        let cleanup_confirmed: bool = number(&mut values, "cleanup_confirmed")?;
        let cleanup_failures = number(&mut values, "cleanup_failures")?;
        let start = StartTiming {
            voice_ms: optional(&mut values, "voice_ms")?,
            interaction_down_ms: optional(&mut values, "interaction_down_ms")?,
            interaction_up_ms: optional(&mut values, "interaction_up_ms")?,
            manual_ready_ms: optional(&mut values, "manual_ready_ms")?,
            transport_ms: optional(&mut values, "transport_ms")?,
            first_midi_ms: optional(&mut values, "first_midi_ms")?,
            vocal_observed_ms: optional(&mut values, "vocal_observed_ms")?,
            cleaned_ms: optional(&mut values, "cleaned_ms")?,
        };
        if optional::<u64>(&mut values, "voice_lead_ms")? != start.voice_lead_ms() {
            return Err(BAD);
        }
        let timing = if values.contains_key("midi_total") {
            Some(TimingStats {
                total: number(&mut values, "midi_total")?,
                processed: number(&mut values, "midi_processed")?,
                delivered: number(&mut values, "midi_delivered")?,
                skipped: number(&mut values, "midi_skipped")?,
                restored: number(&mut values, "midi_restored")?,
                max_due_lag_frames: number(&mut values, "max_due_lag_frames")?,
                deadline_failed: number(&mut values, "deadline_failed")?,
            })
        } else {
            None
        };
        if take(&mut values, "physical_audio_verified")? != "false"
            || take(&mut values, "physical_game_verified")? != "false"
            || !values.is_empty()
        {
            return Err(BAD);
        }
        if finalization == Finalization::LegacyUnobserved {
            if revision != 0
                || audio.is_some()
                || audio_faults.is_some()
                || audio_cleanup.is_some()
                || input_cleanup.is_some()
            {
                return Err(BAD);
            }
        } else if !legacy {
            if audio.is_none()
                || audio_faults.is_none()
                || audio_cleanup.is_none()
                || input_cleanup.is_none()
            {
                return Err(BAD);
            }
            if cleanup_confirmed != (audio_cleanup == Some(true) && input_cleanup == Some(true)) {
                return Err(BAD);
            }
            if reason == EndReason::Completed
                && (finalization != Finalization::Confirmed || !cleanup_confirmed)
            {
                return Err(BAD);
            }
            if reason == EndReason::FinalizationPending && finalization != Finalization::Pending {
                return Err(BAD);
            }
        }
        Ok(Self {
            receipt: Receipt {
                mode,
                monitor,
                offset_ms,
                correction_ms,
                reason,
                frame,
                duration,
                audio,
                audio_faults,
                audio_cleanup,
                input_cleanup,
                cleanup_confirmed,
                cleanup_failures,
                start,
                timing,
            },
            build: build.to_owned(),
            revision,
            finalization,
        })
    }
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, &'static str> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(BAD),
    };
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > LIMIT as u64 {
        return Err(BAD);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(BAD);
        }
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| BAD)?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BAD)?;
    if bytes.len() > LIMIT {
        return Err(BAD);
    }
    Ok(Some(bytes))
}

/// The existing exclusive create-new staging name is the writer lock,
/// shared by v1 writers too. The comparison occurs while that lock is held.
fn replace(
    root: &Path,
    expected: Option<[u8; 32]>,
    next: impl FnOnce(Option<Record>) -> Result<Record, &'static str>,
) -> Result<[u8; 32], &'static str> {
    if !root.is_absolute() || !root.is_dir() {
        return Err(BAD);
    }
    let target = root.join(FILE_NAME);
    let stage = root.join(STAGE_NAME);
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    let mut file = options.open(&stage).map_err(|_| BAD)?;
    let result = (|| {
        let previous = read_optional(&target)?;
        if expected.is_some_and(|expected| previous.as_deref().map(sha256) != Some(expected)) {
            return Err(STALE);
        }
        let previous = previous.as_deref().map(Record::decode).transpose()?;
        let text = next(previous)?.encode();
        Record::decode(text.as_bytes())?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|_| BAD)?;
        Ok(sha256(text.as_bytes()))
    })();
    drop(file);
    let result =
        result.and_then(|hash| fs::rename(&stage, &target).map(|()| hash).map_err(|_| BAD));
    if result.is_err() {
        let _ = fs::remove_file(stage);
    }
    result
}

impl Receipt {
    /// Persist explicitly unconfirmed finalization before helper FINISH.
    /// A crash here leaves Pending, never an invented Completed result.
    pub fn begin(self, root: &Path) -> Result<PendingReceipt, &'static str> {
        let build = build();
        let mut revision = 0;
        let expected = replace(root, None, |previous| {
            revision = previous
                .map_or(0, |record| record.revision)
                .checked_add(1)
                .ok_or(BAD)?;
            let mut pending = self;
            if pending.reason == EndReason::Completed {
                pending.reason = EndReason::FinalizationPending;
            }
            Ok(Record {
                receipt: pending,
                build: build.clone(),
                revision,
                finalization: Finalization::Pending,
            })
        })?;
        Ok(PendingReceipt {
            root: root.to_owned(),
            receipt: self,
            build,
            revision,
            expected,
        })
    }

    pub fn save(self, root: &Path) -> Result<(), &'static str> {
        self.begin(root)?.finish(true)
    }
}

impl PendingReceipt {
    /// A newer session may have acquired the lease after helper FINISH.
    /// Never replace its report, including an otherwise identical result.
    pub fn finish(self, confirmed: bool) -> Result<(), &'static str> {
        let reason = self.receipt.reason;
        self.finish_with_reason(confirmed, reason)
    }

    /// A late watchdog or UI failure may promote a normal outcome to a
    /// fault after FINAL. An explicit Stop may revoke only a candidate
    /// Completed outcome. Never replace an existing fault or promote a
    /// stopped session to completion. The original pending revision still
    /// owns the only allowed on-disk replacement.
    pub fn finish_with_reason(
        mut self,
        confirmed: bool,
        reason: EndReason,
    ) -> Result<(), &'static str> {
        if reason != self.receipt.reason
            && !matches!(
                (self.receipt.reason, reason),
                (
                    EndReason::Completed | EndReason::Cancelled | EndReason::StopKey,
                    EndReason::WorkerUnresponsive | EndReason::UiUnavailable
                ) | (EndReason::Completed, EndReason::Cancelled)
            )
        {
            return Err(BAD);
        }
        self.receipt.reason = reason;
        if !confirmed && self.receipt.reason == EndReason::Completed {
            self.receipt.reason = EndReason::FinalizationFailure;
        }
        replace(&self.root, Some(self.expected), |_| {
            Ok(Record {
                receipt: self.receipt,
                build: self.build,
                revision: self.revision,
                finalization: if confirmed {
                    Finalization::Confirmed
                } else {
                    Finalization::Failed
                },
            })
        })
        .map(|_| ())
    }
}

/// Reconstruct exclusively known numeric/enumerated fields. A valid
/// checksum alone never authorizes exporting arbitrary text or paths.
pub fn diagnostic_summary(bytes: &[u8]) -> Result<String, &'static str> {
    Ok(Record::decode(bytes)?.encode())
}

pub fn load_summary(root: &Path) -> Result<String, &'static str> {
    if !root.is_absolute() || !root.is_dir() {
        return Err(BAD);
    }
    let bytes = read_optional(&root.join(FILE_NAME))?.ok_or("Отчёт P09 ещё не сохранён.")?;
    diagnostic_summary(&bytes)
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
            audio: Some(State::Stopped),
            audio_faults: Some(Faults::default()),
            audio_cleanup: Some(true),
            input_cleanup: Some(true),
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

    fn rehash(body: &str) -> Vec<u8> {
        format!("{body}sha256={}\n", checksum(body.as_bytes())).into_bytes()
    }

    #[test]
    fn receipt_is_bounded_checksummed_and_replaces_only_own_format() {
        let root = TestDir::new("p09-receipt");
        let path = root.0.join(FILE_NAME);
        record(EndReason::Cancelled).save(&root.0).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(Record::decode(&bytes).is_ok());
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
        assert!(!root.0.join(STAGE_NAME).exists());
    }

    #[test]
    fn interrupted_writer_and_tampering_are_not_overwritten() {
        let root = TestDir::new("p09-interrupt");
        let path = root.0.join(FILE_NAME);
        record(EndReason::TransportFailure).save(&root.0).unwrap();
        let original = fs::read(&path).unwrap();
        let stage = root.file(STAGE_NAME, b"interrupted");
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

    #[test]
    fn finalization_failure_and_interruption_never_leave_a_completed_receipt() {
        let root = TestDir::new("p09-finalize");
        let pending = record(EndReason::Completed).begin(&root.0).unwrap();
        let bytes = fs::read(root.0.join(FILE_NAME)).unwrap();
        let parsed = Record::decode(&bytes).unwrap();
        assert_eq!(parsed.finalization, Finalization::Pending);
        assert_eq!(parsed.receipt.reason, EndReason::FinalizationPending);
        assert!(parsed.receipt.cleanup_confirmed);
        pending.finish(false).unwrap();
        let parsed = Record::decode(&fs::read(root.0.join(FILE_NAME)).unwrap()).unwrap();
        assert_eq!(parsed.finalization, Finalization::Failed);
        assert_eq!(parsed.receipt.reason, EndReason::FinalizationFailure);
        record(EndReason::Completed).save(&root.0).unwrap();
        let parsed = Record::decode(&fs::read(root.0.join(FILE_NAME)).unwrap()).unwrap();
        assert_eq!(parsed.finalization, Finalization::Confirmed);
        assert_eq!(parsed.receipt.reason, EndReason::Completed);
    }

    #[test]
    fn late_finalize_cannot_overwrite_the_newer_identical_performance() {
        let root = TestDir::new("p09-receipt-order");
        let old = record(EndReason::Completed).begin(&root.0).unwrap();
        let new = record(EndReason::Completed).begin(&root.0).unwrap();
        let newer = fs::read(root.0.join(FILE_NAME)).unwrap();
        assert_eq!(old.finish(false), Err(STALE));
        assert_eq!(fs::read(root.0.join(FILE_NAME)).unwrap(), newer);
        new.finish(true).unwrap();
        let parsed = Record::decode(&fs::read(root.0.join(FILE_NAME)).unwrap()).unwrap();
        assert_eq!(parsed.revision, 2);
        assert_eq!(parsed.finalization, Finalization::Confirmed);
    }

    #[test]
    fn late_watchdog_finalization_keeps_exact_receipt_metadata_and_resource_cleanup() {
        for initial in [
            EndReason::Completed,
            EndReason::Cancelled,
            EndReason::StopKey,
        ] {
            for confirmed in [true, false] {
                let root = TestDir::new("p09-late-watchdog-receipt");
                let mut receipt = record(initial);
                receipt.monitor = true;
                receipt.start.cleaned_ms = Some(2007);
                receipt.timing = Some(TimingStats {
                    total: 12,
                    processed: 10,
                    delivered: 9,
                    skipped: 1,
                    restored: 2,
                    max_due_lag_frames: 17,
                    deadline_failed: false,
                });
                let pending = receipt.begin(&root.0).unwrap();
                let path = root.0.join(FILE_NAME);
                let begun = Record::decode(&fs::read(&path).unwrap()).unwrap();
                assert_eq!(begun.finalization, Finalization::Pending);
                pending
                    .finish_with_reason(confirmed, EndReason::WorkerUnresponsive)
                    .unwrap();
                let actual = fs::read(&path).unwrap();
                receipt.reason = EndReason::WorkerUnresponsive;
                let expected = Record {
                    receipt,
                    build: begun.build,
                    revision: begun.revision,
                    finalization: if confirmed {
                        Finalization::Confirmed
                    } else {
                        Finalization::Failed
                    },
                };
                assert_eq!(actual, expected.encode().as_bytes());
                let parsed = Record::decode(&actual).unwrap();
                assert_eq!(parsed.receipt.reason, EndReason::WorkerUnresponsive);
                assert_eq!(parsed.receipt.audio_cleanup, Some(true));
                assert_eq!(parsed.receipt.input_cleanup, Some(true));
                assert!(parsed.receipt.cleanup_confirmed);
            }
        }
    }

    #[test]
    fn late_stop_revokes_only_candidate_completion_and_preserves_receipt_metadata() {
        for confirmed in [false, true] {
            let root = TestDir::new("p09-late-stop-receipt");
            let mut receipt = record(EndReason::Completed);
            receipt.frame = receipt.duration;
            receipt.monitor = true;
            receipt.start.cleaned_ms = Some(2007);
            let pending = receipt.begin(&root.0).unwrap();
            let path = root.0.join(FILE_NAME);
            let begun = Record::decode(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(begun.receipt.reason, EndReason::FinalizationPending);
            pending
                .finish_with_reason(confirmed, EndReason::Cancelled)
                .unwrap();
            receipt.reason = EndReason::Cancelled;
            let expected = Record {
                receipt,
                build: begun.build,
                revision: begun.revision,
                finalization: if confirmed {
                    Finalization::Confirmed
                } else {
                    Finalization::Failed
                },
            };
            assert_eq!(fs::read(path).unwrap(), expected.encode().as_bytes());
        }
    }

    #[test]
    fn late_ui_failure_promotes_only_normal_outcomes_without_losing_cleanup() {
        for initial in [
            EndReason::Completed,
            EndReason::Cancelled,
            EndReason::StopKey,
        ] {
            for confirmed in [false, true] {
                let root = TestDir::new("p09-late-ui-receipt");
                let receipt = record(initial);
                receipt
                    .begin(&root.0)
                    .unwrap()
                    .finish_with_reason(confirmed, EndReason::UiUnavailable)
                    .unwrap();
                let parsed = Record::decode(&fs::read(root.0.join(FILE_NAME)).unwrap()).unwrap();
                assert_eq!(parsed.receipt.reason, EndReason::UiUnavailable);
                assert_eq!(parsed.receipt.frame, receipt.frame);
                assert_eq!(parsed.receipt.start, receipt.start);
                assert_eq!(parsed.receipt.audio_cleanup, Some(true));
                assert_eq!(parsed.receipt.input_cleanup, Some(true));
                assert_eq!(
                    parsed.finalization,
                    if confirmed {
                        Finalization::Confirmed
                    } else {
                        Finalization::Failed
                    }
                );
            }
        }
    }

    #[test]
    fn late_reason_cannot_replace_a_fault_or_promote_stopped_playback_to_completed() {
        let faults = [
            EndReason::PreparationFailure,
            EndReason::WaitFailure,
            EndReason::WaitTimeout,
            EndReason::TargetLost,
            EndReason::VoiceLost,
            EndReason::BindFailure,
            EndReason::TransportFailure,
            EndReason::WorkerPanic,
            EndReason::WorkerUnresponsive,
            EndReason::InputOwnerLost,
            EndReason::UiUnavailable,
            EndReason::SeekFailure,
            EndReason::FinalizationFailure,
        ];
        let normal = [
            EndReason::Completed,
            EndReason::Cancelled,
            EndReason::StopKey,
        ];
        for previous in faults.into_iter().chain(normal) {
            for next in normal
                .into_iter()
                .chain([EndReason::WorkerUnresponsive, EndReason::UiUnavailable])
            {
                if next == previous
                    || (normal.contains(&previous)
                        && matches!(
                            next,
                            EndReason::WorkerUnresponsive | EndReason::UiUnavailable
                        ))
                    || (previous == EndReason::Completed && next == EndReason::Cancelled)
                {
                    continue;
                }
                let root = TestDir::new("p09-no-terminal-downgrade");
                let pending = record(previous).begin(&root.0).unwrap();
                let path = root.0.join(FILE_NAME);
                let original = fs::read(&path).unwrap();
                assert_eq!(pending.finish_with_reason(true, next), Err(BAD));
                assert_eq!(fs::read(&path).unwrap(), original);
                assert!(!root.0.join(STAGE_NAME).exists());
            }
        }
    }

    #[test]
    fn late_stop_cannot_replace_a_newer_pending_session() {
        let root = TestDir::new("p09-late-stop-order");
        let old = record(EndReason::Completed).begin(&root.0).unwrap();
        let new = record(EndReason::StopKey).begin(&root.0).unwrap();
        let path = root.0.join(FILE_NAME);
        let newer = fs::read(&path).unwrap();
        assert_eq!(
            old.finish_with_reason(true, EndReason::Cancelled),
            Err(STALE)
        );
        assert_eq!(fs::read(&path).unwrap(), newer);
        new.finish(true).unwrap();
        let parsed = Record::decode(&fs::read(path).unwrap()).unwrap();
        assert_eq!(parsed.revision, 2);
        assert_eq!(parsed.receipt.reason, EndReason::StopKey);
    }

    #[test]
    fn late_watchdog_cannot_replace_a_newer_pending_session() {
        let root = TestDir::new("p09-late-watchdog-order");
        let old = record(EndReason::Completed).begin(&root.0).unwrap();
        let new = record(EndReason::Cancelled).begin(&root.0).unwrap();
        let path = root.0.join(FILE_NAME);
        let newer = fs::read(&path).unwrap();
        assert_eq!(
            old.finish_with_reason(true, EndReason::WorkerUnresponsive),
            Err(STALE)
        );
        assert_eq!(fs::read(&path).unwrap(), newer);
        new.finish(true).unwrap();
        let parsed = Record::decode(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(parsed.revision, 2);
        assert_eq!(parsed.receipt.reason, EndReason::Cancelled);
        assert_eq!(parsed.finalization, Finalization::Confirmed);
    }

    #[test]
    fn export_refuses_unknown_fields_even_with_a_matching_checksum() {
        let root = TestDir::new("p09-private-report");
        record(EndReason::StopKey).save(&root.0).unwrap();
        let bytes = fs::read(root.0.join(FILE_NAME)).unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        let body = text.rsplit_once("sha256=").unwrap().0;
        assert!(diagnostic_summary(&rehash(&format!("{body}path=C:/private/song.mp3\n"))).is_err());
        assert!(diagnostic_summary(&rehash(&format!("{body}frame=7\n"))).is_err());
        assert!(
            diagnostic_summary(&rehash(
                &body.replace("reason=StopKey", "reason=private-name")
            ))
            .is_err()
        );
        assert!(
            diagnostic_summary(&rehash(&body.replace(
                "physical_game_verified=false",
                "physical_game_verified=true"
            )))
            .is_err()
        );
        // A v2 record cannot pretend that observed cleanup is a legacy
        // record to bypass the agreement between both owners.
        let forged = body
            .replace("finalization=Confirmed", "finalization=LegacyUnobserved")
            .replace("audio_cleanup=true", "audio_cleanup=false");
        assert!(diagnostic_summary(&rehash(&forged)).is_err());
        assert!(diagnostic_summary(&rehash(&forged.replace("revision=1", "revision=0"))).is_err());
        assert!(diagnostic_summary(&vec![b'X'; LIMIT + 1]).is_err());
        assert_eq!(diagnostic_summary(&bytes).unwrap().as_bytes(), bytes);
    }

    #[test]
    fn typed_faults_survive_cleanup_and_export_only_fixed_codes() {
        use super::super::audio::fault::{Fault, FaultLog};
        let root = TestDir::new("p09-typed-faults");
        let log = FaultLog::default();
        log.record(Fault::Underrun);
        log.record(Fault::MonitorReset);
        let mut receipt = record(EndReason::TransportFailure);
        receipt.audio_faults = Some(log.snapshot());
        receipt.save(&root.0).unwrap();
        let bytes = fs::read(root.0.join(FILE_NAME)).unwrap();
        let text = diagnostic_summary(&bytes).unwrap();
        assert!(text.contains("audio=Stopped\n"));
        assert!(text.contains("audio_fault_codes=underrun,monitor_reset\n"));
        let body = text.rsplit_once("sha256=").unwrap().0;
        let forged = body.replace(
            &format!("audio_faults={}", log.snapshot().bits()),
            &format!("audio_faults={}", u64::MAX),
        );
        assert!(diagnostic_summary(&rehash(&forged)).is_err());
        assert!(
            diagnostic_summary(&rehash(&body.replace(
                "audio_fault_codes=underrun,monitor_reset",
                "audio_fault_codes=C:/private/song.mp3"
            )))
            .is_err()
        );
        assert!(
            diagnostic_summary(&rehash(&body.replace(
                "audio_fault_codes=underrun,monitor_reset",
                "audio_fault_codes=none"
            )))
            .is_err()
        );
        assert_eq!(fs::read(root.0.join(FILE_NAME)).unwrap(), bytes);
    }

    #[test]
    fn legacy_receipt_is_read_without_claiming_helper_finalization() {
        let root = TestDir::new("p09-old-receipt");
        record(EndReason::Completed).save(&root.0).unwrap();
        let text = fs::read_to_string(root.0.join(FILE_NAME)).unwrap();
        let body = text.rsplit_once("sha256=").unwrap().0;
        let mut legacy = String::from(LEGACY);
        for line in body.lines().skip(1) {
            if ![
                "revision=",
                "finalization=",
                "audio=",
                "audio_faults=",
                "audio_fault_codes=",
                "audio_cleanup=",
                "input_cleanup=",
            ]
            .iter()
            .any(|prefix| line.starts_with(prefix))
            {
                writeln!(legacy, "{line}").unwrap();
            }
        }
        let bytes = rehash(&legacy);
        fs::write(root.0.join(FILE_NAME), &bytes).unwrap();
        let exported = diagnostic_summary(&bytes).unwrap();
        assert!(exported.contains("finalization=LegacyUnobserved\n"));
        assert!(exported.contains("audio_cleanup=unobserved\n"));
        assert!(exported.contains("audio_faults=unobserved\naudio_fault_codes=unobserved\n"));
        assert!(exported.contains("input_cleanup=unobserved\n"));
        record(EndReason::Cancelled).save(&root.0).unwrap();
        assert_eq!(
            Record::decode(&fs::read(root.0.join(FILE_NAME)).unwrap())
                .unwrap()
                .revision,
            1
        );
    }
}
