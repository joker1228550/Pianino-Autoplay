use super::*;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write as IoWrite},
    path::{Component, Path, PathBuf},
};

const LOCK: &[u8] = b"PIANINO-AUDIO-LEASE-1\n";

fn local(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || path
            .to_str()
            .is_none_or(|s| s.chars().any(char::is_control))
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        || path.components().count() > 128
    {
        return Err(BAD.into());
    }
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return Err("Выберите локальный диск.".into());
    }
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(meta) if redirected(&meta) => return Err(BAD.into()),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(BAD.into()),
        }
    }
    Ok(())
}
fn redirected(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    false
}
fn identity(file: &File) -> Result<[u64; 2], String> {
    crate::file_identity::identity(file).map_err(|_| BAD.into())
}
struct Directory {
    path: PathBuf,
    canonical: PathBuf,
    file: File,
    id: [u64; 2],
}
impl Directory {
    fn open(path: &Path) -> Result<Self, String> {
        local(path)?;
        if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !redirected(&m)) {
            return Err(BAD.into());
        }
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(3).custom_flags(0x02200000);
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(0x10000 | 0x20000);
        }
        let file = options.open(path).map_err(|_| BAD)?;
        let id = identity(&file)?;
        let result = Self {
            path: path.into(),
            canonical: fs::canonicalize(path).map_err(|_| BAD)?,
            file,
            id,
        };
        result.check()?;
        Ok(result)
    }
    fn check(&self) -> Result<(), String> {
        local(&self.path)?;
        if fs::canonicalize(&self.path).map_err(|_| BAD)? != self.canonical
            || identity(&self.file)? != self.id
        {
            return Err(BAD.into());
        }
        #[cfg(unix)]
        {
            let f = File::open(&self.path).map_err(|_| BAD)?;
            if identity(&f)? != self.id {
                return Err(BAD.into());
            }
        }
        Ok(())
    }
    fn create(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.check()?;
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1);
        }
        let mut file = options.open(self.path.join(name)).map_err(|_| BAD)?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|_| BAD)?;
        self.check()
    }
}

struct Lease {
    file: File,
}

#[cfg(unix)]
fn flock(file: &File, operation: i32) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    unsafe extern "C" {
        #[link_name = "flock"]
        fn native_flock(fd: i32, operation: i32) -> i32;
    }
    loop {
        // SAFETY: the descriptor is borrowed for this one native call.
        if unsafe { native_flock(file.as_raw_fd(), operation) } == 0 {
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        // On Unix the lock belongs to the open file description. An
        // unrelated concurrent fork can temporarily retain a copy of that
        // description even with close-on-exec set. Explicitly unlock the
        // successfully acquired lease before closing our descriptor.
        #[cfg(unix)]
        let _ = flock(&self.file, 8);
        // Windows retains its exclusive sharing lease until File drops.
    }
}

impl Lease {
    fn open(root: &Path, new: bool) -> Result<Self, String> {
        let path = root.join("capture.lock");
        if !new
            && !fs::symlink_metadata(&path)
                .is_ok_and(|m| m.is_file() && !redirected(&m) && m.len() == LOCK.len() as u64)
        {
            return Err(BAD.into());
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(new);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0).custom_flags(0x00200000);
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(0x20000);
        }
        let file = options
            .open(&path)
            .map_err(|_| "Запись сейчас занята другим владельцем.".to_owned())?;
        #[cfg(unix)]
        flock(&file, 6).map_err(|_| "Запись сейчас занята другим владельцем.".to_owned())?;
        // Construct only after successful acquisition, but before any
        // fallible verification. A failed contender must never unlock.
        let mut lease = Self { file };
        if new {
            lease
                .file
                .write_all(LOCK)
                .and_then(|()| lease.file.sync_all())
                .map_err(|_| BAD)?;
        } else {
            let mut bytes = Vec::new();
            (&mut lease.file)
                .take(LOCK.len() as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| BAD)?;
            if bytes != LOCK {
                return Err(BAD.into());
            }
        }
        Ok(lease)
    }
}

fn read(root: &Path, name: &str, limit: usize) -> Result<Option<Vec<u8>>, String> {
    let path = root.join(name);
    let meta = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(BAD.into()),
    };
    if !meta.is_file() || redirected(&meta) || meta.len() > limit as u64 {
        return Err(BAD.into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1).custom_flags(0x00200000);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0x20000);
    }
    let mut f = options.open(&path).map_err(|_| BAD)?;
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    (&mut f)
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BAD)?;
    if bytes.len() != meta.len() as usize || f.metadata().map_err(|_| BAD)?.len() != meta.len() {
        return Err(BAD.into());
    }
    Ok(Some(bytes))
}
fn text(bytes: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(bytes).map_err(|_| BAD.into())
}
fn required(root: &Path, name: &str, limit: usize) -> Result<Vec<u8>, String> {
    read(root, name, limit)?.ok_or_else(|| BAD.into())
}

#[derive(Clone)]
pub struct CapturePlan {
    pub root: PathBuf,
    pub endpoint: String,
    pub seconds: u32,
    pub fingerprint: String,
}
impl CapturePlan {
    pub fn new(root: PathBuf, endpoint: String, seconds: u32) -> Result<Self, String> {
        local(&root)?;
        if !id(root.file_name().and_then(|s| s.to_str()).unwrap_or(""))
            || !(1..=30).contains(&seconds)
            || endpoint.is_empty()
            || endpoint.len() > 32767
            || endpoint.chars().any(char::is_control)
            || fs::symlink_metadata(&root).is_ok()
        {
            return Err("Нужны выбранный выход, 1–30 секунд и новая папка записи GUID.".into());
        }
        let parent = Directory::open(root.parent().ok_or(BAD)?)?;
        let binding = format!(
            "{}\n{:?}\n{}\n{}\n{}",
            parent.canonical.display(),
            parent.id,
            root.file_name().unwrap().to_str().ok_or(BAD)?,
            seconds,
            endpoint
        );
        Ok(Self {
            root,
            endpoint,
            seconds,
            fingerprint: fingerprint(binding.as_bytes()),
        })
    }
}

pub struct Session {
    root: PathBuf,
    parent: Directory,
    directory: Directory,
    _lease: Lease,
    plan: CapturePlan,
}
impl Session {
    pub fn begin(plan: CapturePlan) -> Result<Self, String> {
        let verified = CapturePlan::new(plan.root.clone(), plan.endpoint.clone(), plan.seconds)?;
        if verified.fingerprint != plan.fingerprint {
            return Err(BAD.into());
        }
        let parent = Directory::open(plan.root.parent().ok_or(BAD)?)?;
        #[cfg(windows)]
        pianino_output::wasapi::capture::create_private(&plan.root)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&plan.root)
                .map_err(|_| BAD)?;
        }
        let directory = Directory::open(&plan.root)?;
        let lease = Lease::open(&plan.root, true)?;
        let pending = format!(
            "PIANINO-AUDIO-PENDING-1\nid={}\nseconds={}\nendpoint.sha256={}\n",
            plan.root.file_name().unwrap().to_str().ok_or(BAD)?,
            plan.seconds,
            hex(&sha256(plan.endpoint.as_bytes()))
        );
        directory.create("capture.pending", pending.as_bytes())?;
        parent.check()?;
        Ok(Self {
            root: plan.root.clone(),
            parent,
            directory,
            _lease: lease,
            plan,
        })
    }
    pub fn finish(
        self,
        recording: Option<pianino_output::loopback::Recording>,
        termination: &str,
        started: u64,
        ended: u64,
        mut sender: Snapshot,
    ) -> Result<Inspection, String> {
        if !matches!(
            termination,
            "finished" | "stopped" | "cancelled" | "device-error" | "no-packets" | "incomplete"
        ) {
            return Err(BAD.into());
        }
        self.parent.check()?;
        self.directory.check()?;
        // New writers must not publish an automatic short capture as
        // finished. The reader still recognizes older V1 receipts.
        if termination == "incomplete" && recording.is_none()
            || recording.as_ref().is_some_and(|r| {
                termination == "finished" && !r.facts.limit_reached || termination == "no-packets"
            })
        {
            return Err(BAD.into());
        }
        if let Some(mut recording) = recording {
            sender
                .notes
                .retain(|n| started != 0 && ended >= started && n.qpc >= started && n.qpc <= ended);
            sender.notes.sort_by_key(|n| n.qpc);
            let sender_bytes = sender_encode(&sender).into_bytes();
            sender_decode(text(&sender_bytes)?)?;
            let mut raw = String::from("[");
            for (i, n) in sender.notes.iter().enumerate() {
                if i != 0 {
                    raw.push(',');
                }
                write!(
                    raw,
                    "{{\"Midi\":{},\"Down\":{},\"Qpc100ns\":{},\"Session\":{}}}",
                    n.pitch, n.down, n.qpc, n.session
                )
                .unwrap();
            }
            raw.push(']');
            recording.metadata=recording.metadata.replace("\"SentNotes\":[]",&format!("\"SentNotes\":{raw},\"SenderCoverage\":\"p09-owned-musical-input\",\"SenderLost\":{},\"CaptureStartedQpc100ns\":{started},\"CaptureEndedQpc100ns\":{ended}",sender.lost));
            recording.metadata = recording.metadata.replace(
                "\"AnalysisEngine\":\"basic-pitch\"",
                "\"AnalysisEngine\":\"not-started\"",
            );
            if recording.metadata.len() > META_LIMIT {
                return Err(BAD.into());
            }
            let receipt = Receipt {
                id: self.root.file_name().unwrap().to_str().ok_or(BAD)?.into(),
                seconds: self.plan.seconds,
                endpoint: sha256(self.plan.endpoint.as_bytes()),
                termination: termination.into(),
                started,
                ended,
                wav: sha256(&recording.wav),
                metadata: sha256(recording.metadata.as_bytes()),
                sender: sha256(&sender_bytes),
                facts: recording.facts,
            };
            let encoded = receipt.encode();
            Receipt::decode(&encoded)?;
            if wave(&recording.wav)?
                != (
                    receipt.facts.frames,
                    receipt.facts.leading,
                    receipt.facts.trailing,
                    receipt.facts.clipped,
                )
            {
                return Err(BAD.into());
            }
            // Persist the expected complete image before payload publication.
            // Recovery can only finish this exact image, never guess a WAV.
            self.directory
                .create("capture.staged", encoded.as_bytes())?;
            self.directory.create("capture.wav", &recording.wav)?;
            self.directory
                .create("take.json", recording.metadata.as_bytes())?;
            self.directory.create("sender.manifest", &sender_bytes)?;
            verify_capture(&self.root, &receipt)?;
            self.directory
                .create("capture.receipt", encoded.as_bytes())?;
        } else {
            let reason = if termination == "cancelled" {
                "cancelled"
            } else if termination == "device-error" {
                "device-error"
            } else {
                "no-packets"
            };
            self.directory.create(
                "capture.stopped",
                format!("PIANINO-AUDIO-STOPPED-1\nstate={reason}\n").as_bytes(),
            )?;
        }
        // Read back the exact publication while the same lease and directory
        // ownership are still held. No drop/reopen gap for a second writer.
        let result = Inspection::load(&self.root)?;
        self.directory.check()?;
        self.parent.check()?;
        Ok(result)
    }
}

fn verify_capture(root: &Path, receipt: &Receipt) -> Result<(Vec<u8>, Snapshot), String> {
    let wav = required(root, "capture.wav", WAV_LIMIT)?;
    let meta = required(root, "take.json", META_LIMIT)?;
    let sender = required(root, "sender.manifest", 2 * 1024 * 1024)?;
    if sha256(&wav) != receipt.wav
        || sha256(&meta) != receipt.metadata
        || sha256(&sender) != receipt.sender
        || wave(&wav)?
            != (
                receipt.facts.frames,
                receipt.facts.leading,
                receipt.facts.trailing,
                receipt.facts.clipped,
            )
        || !text(&meta)?.starts_with("{\"Schema\":1,")
        || !text(&meta)?.ends_with("}\n")
    {
        return Err(BAD.into());
    }
    let sender = sender_decode(text(&sender)?)?;
    if sender
        .notes
        .iter()
        .any(|n| receipt.started == 0 || n.qpc < receipt.started || n.qpc > receipt.ended)
    {
        return Err(BAD.into());
    }
    Ok((wav, sender))
}

pub struct Inspection {
    pub report: Report,
    pub receipt: Option<Receipt>,
    pub wav: Option<Vec<u8>>,
    pub sender: Snapshot,
    pub root: PathBuf,
}
impl Inspection {
    pub fn open(root: &Path) -> Result<Self, String> {
        let dir = Directory::open(root)?;
        let _lease = Lease::open(root, false)?;
        let result = Self::load(root)?;
        dir.check()?;
        Ok(result)
    }
    fn load(root: &Path) -> Result<Self, String> {
        let name = root.file_name().and_then(|s| s.to_str()).ok_or(BAD)?;
        if !id(name) {
            return Err(BAD.into());
        }
        let pending = required(root, "capture.pending", 4096)?;
        let m = fields(text(&pending)?, "PIANINO-AUDIO-PENDING-1", 4096)?;
        if m.len() != 3 || m.get("id") != Some(&name) {
            return Err(BAD.into());
        }
        let seconds = number(m.get("seconds").ok_or(BAD)?, 30)?;
        if seconds == 0 {
            return Err(BAD.into());
        }
        digest(m.get("endpoint.sha256").ok_or(BAD)?)?;
        let mut binding = Vec::from(root.as_os_str().to_str().ok_or(BAD)?.as_bytes());
        binding.extend(&pending);
        let published = read(root, "capture.receipt", 4096)?;
        let staged = read(root, "capture.staged", 4096)?;
        let stopped = read(root, "capture.stopped", 256)?;
        for bytes in [&published, &staged, &stopped] {
            match bytes {
                Some(b) => {
                    binding.push(1);
                    binding.extend(sha256(b));
                }
                None => binding.push(0),
            }
        }
        if published.is_some() && published != staged
            || stopped.is_some() && (published.is_some() || staged.is_some())
        {
            return Err(BAD.into());
        }
        let (state, receipt, wav, sender) =
            if let Some(bytes) = published.as_ref().or(staged.as_ref()) {
                let receipt = Receipt::decode(text(bytes)?)?;
                if receipt.id != name
                    || u64::from(receipt.seconds) != seconds
                    || hex(&receipt.endpoint) != *m.get("endpoint.sha256").ok_or(BAD)?
                {
                    return Err(BAD.into());
                }
                let (wav, sender) = verify_capture(root, &receipt)?;
                (
                    if published.is_some() {
                        State::Recorded
                    } else {
                        State::Unpublished
                    },
                    Some(receipt),
                    Some(wav),
                    sender,
                )
            } else if let Some(bytes) = stopped {
                let fields = fields(text(&bytes)?, "PIANINO-AUDIO-STOPPED-1", 256)?;
                if fields.len() != 1 {
                    return Err(BAD.into());
                }
                let state = match fields.get("state").copied() {
                    Some("no-packets") => State::NoPackets,
                    Some("cancelled") => State::Cancelled,
                    Some("device-error") => State::DeviceError,
                    _ => return Err(BAD.into()),
                };
                (state, None, None, Snapshot::default())
            } else {
                (State::Interrupted, None, None, Snapshot::default())
            };
        let analysis = read(root, "analysis.receipt", 4096)?;
        let candidate = read(root, "analysis.staged", 4096)?;
        let heard = read(root, "heard.mid", MIDI_LIMIT)?;
        let proof = read(root, "recognition-result.receipt", 4096)?;
        for b in [&analysis, &candidate, &heard, &proof] {
            match b {
                Some(b) => {
                    binding.push(1);
                    binding.extend(sha256(b));
                }
                None => binding.push(0),
            }
        }
        let complete = analysis
            .as_ref()
            .is_some_and(|a| Some(a) == candidate.as_ref())
            && receipt.as_ref().is_some_and(|r| {
                analysis_valid(r, analysis.as_deref(), heard.as_deref(), proof.as_deref())
            });
        let resumable = analysis.is_none()
            && receipt.as_ref().is_some_and(|r| {
                analysis_valid(r, candidate.as_deref(), heard.as_deref(), proof.as_deref())
            });
        let status = if complete {
            "completed"
        } else if resumable {
            "unpublished"
        } else if analysis.is_some() || candidate.is_some() || heard.is_some() || proof.is_some() {
            "stale-or-unbound"
        } else {
            "absent"
        };
        let comparison = if complete {
            super::compare::report(receipt.as_ref().unwrap(), &sender, heard.as_ref().unwrap())
        } else {
            "Нет проверенного сравнения для этой записи".into()
        };
        let facts = receipt.as_ref().map(|r| r.facts).unwrap_or_default();
        let report = Report {
            fingerprint: fingerprint(&binding),
            state,
            termination: receipt
                .as_ref()
                .map_or_else(|| state.label().to_owned(), |r| r.termination.clone()),
            frames: facts.frames,
            packets: facts.packets,
            partial: receipt.as_ref().is_some_and(Receipt::partial),
            silent: facts.frames > 0 && facts.leading == facts.frames,
            sender_notes: sender.notes.iter().filter(|n| n.down).count(),
            sender_lost: sender.lost,
            gaps: facts.inserted,
            overlaps: facts.overlap,
            timestamp_errors: facts.timestamp_errors,
            leading: facts.leading,
            trailing: facts.trailing,
            clipped: facts.clipped,
            first_qpc: facts.first_qpc,
            analysis: status.into(),
            comparison,
        };
        Ok(Self {
            report,
            receipt,
            wav,
            sender,
            root: root.into(),
        })
    }
}

fn analysis_valid(
    capture: &Receipt,
    metadata: Option<&[u8]>,
    midi: Option<&[u8]>,
    proof: Option<&[u8]>,
) -> bool {
    let result = (|| -> Result<(), String> {
        let metadata = metadata.ok_or(BAD)?;
        let midi = midi.ok_or(BAD)?;
        let proof = proof.ok_or(BAD)?;
        let m = fields(text(metadata)?, "PIANINO-AUDIO-ANALYSIS-1", 4096)?;
        if m.len() != 8
            || digest(m.get("wave.sha256").ok_or(BAD)?)? != capture.wav
            || digest(m.get("midi.sha256").ok_or(BAD)?)? != sha256(midi)
            || digest(m.get("receipt.sha256").ok_or(BAD)?)? != sha256(proof)
            || number(m.get("midi.bytes").ok_or(BAD)?, MIDI_LIMIT as u64)? != midi.len() as u64
            || m.get("network") != Some(&"none")
            || !matches!(
                m.get("engine").copied(),
                Some("basic-pitch" | "dettato-native")
            )
            || pianino_midi::parse(midi).map_err(|_| BAD)?.notes.is_empty()
        {
            return Err(BAD.into());
        }
        digest(m.get("input.sha256").ok_or(BAD)?)?;
        if number(m.get("input.bytes").ok_or(BAD)?, WAV_LIMIT as u64)? < 44 {
            return Err(BAD.into());
        }
        Ok(())
    })();
    result.is_ok()
}

pub struct AnalysisBinding {
    pub engine: &'static str,
    pub input_sha256: [u8; 32],
    pub input_bytes: u64,
    pub source_sha256: [u8; 32],
    pub source_bytes: u64,
    pub midi: Vec<u8>,
    pub midi_sha256: [u8; 32],
    pub receipt: Vec<u8>,
}
pub fn attach(root: &Path, expected: &str, binding: AnalysisBinding) -> Result<Inspection, String> {
    AnalysisSession::begin(root, expected)?.finish(binding)
}

/// Retains the capture lease while the companion runs recognition. Another
/// instance cannot concurrently publish/recover a take's analysis.
pub struct AnalysisSession {
    directory: Directory,
    _lease: Lease,
    before: Inspection,
}
impl AnalysisSession {
    pub fn begin(root: &Path, expected: &str) -> Result<Self, String> {
        let directory = Directory::open(root)?;
        let lease = Lease::open(root, false)?;
        let before = Inspection::load(root)?;
        if before.report.fingerprint != expected
            || before.report.state != State::Recorded
            || before.report.analysis != "absent"
        {
            return Err(BAD.into());
        }
        directory.check()?;
        Ok(Self {
            directory,
            _lease: lease,
            before,
        })
    }
    pub fn receipt(&self) -> &Receipt {
        self.before.receipt.as_ref().expect("validated capture")
    }
    pub fn check(&self) -> Result<(), String> {
        self.directory.check()?;
        let current = Inspection::load(&self.before.root)?;
        if current.report.fingerprint != self.before.report.fingerprint {
            return Err(BAD.into());
        }
        Ok(())
    }
    pub fn finish(self, binding: AnalysisBinding) -> Result<Inspection, String> {
        self.check()?;
        let root = &self.before.root;
        let dir = &self.directory;
        let before = &self.before;
        let capture = before.receipt.as_ref().ok_or(BAD)?;
        let wav = before.wav.as_ref().ok_or(BAD)?;
        let prepared = crate::recognition_selection::prepare(
            wav,
            crate::recognition_selection::Selection {
                start_us: 0,
                end_us: None,
            },
        )?;
        let exact_input = (binding.input_sha256 == capture.wav
            && binding.input_bytes == wav.len() as u64)
            || (binding.input_sha256 == sha256(&prepared.bytes)
                && binding.input_bytes == prepared.bytes.len() as u64);
        if !exact_input
            || binding.source_sha256 != capture.wav
            || binding.source_bytes != wav.len() as u64
            || sha256(&binding.midi) != binding.midi_sha256
            || binding.receipt.len() > 4096
        {
            return Err(BAD.into());
        }
        let metadata = format!(
            "PIANINO-AUDIO-ANALYSIS-1\nwave.sha256={}\ninput.sha256={}\ninput.bytes={}\nengine={}\nmidi.sha256={}\nmidi.bytes={}\nreceipt.sha256={}\nnetwork=none\n",
            hex(&capture.wav),
            hex(&binding.input_sha256),
            binding.input_bytes,
            binding.engine,
            hex(&binding.midi_sha256),
            binding.midi.len(),
            hex(&sha256(&binding.receipt))
        );
        if !analysis_valid(
            capture,
            Some(metadata.as_bytes()),
            Some(&binding.midi),
            Some(&binding.receipt),
        ) {
            return Err(BAD.into());
        }
        dir.create("analysis.staged", metadata.as_bytes())?;
        dir.create("heard.mid", &binding.midi)?;
        dir.create("recognition-result.receipt", &binding.receipt)?;
        verify_capture(root, capture)?;
        dir.check()?;
        dir.create("analysis.receipt", metadata.as_bytes())?;
        let result = Inspection::load(root)?;
        dir.check()?;
        Ok(result)
    }
}

pub fn recover(root: &Path, expected: &str) -> Result<Inspection, String> {
    let dir = Directory::open(root)?;
    let _lease = Lease::open(root, false)?;
    let before = Inspection::load(root)?;
    if before.report.fingerprint != expected {
        return Err(BAD.into());
    }
    if before.report.state == State::Unpublished {
        dir.create("capture.receipt", &required(root, "capture.staged", 4096)?)?;
    } else if before.report.state == State::Recorded && before.report.analysis == "unpublished" {
        dir.create(
            "analysis.receipt",
            &required(root, "analysis.staged", 4096)?,
        )?;
    } else {
        return Err("Готовой незавершённой публикации нет. Частичные файлы сохранены; новую запись запустите явно.".into());
    }
    let result = Inspection::load(root)?;
    dir.check()?;
    Ok(result)
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
