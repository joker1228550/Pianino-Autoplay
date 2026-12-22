//! Private-by-construction session telemetry, retained locally only.
//! No string fields originating from a device, command line, file, user,
//! song, exception or external service can enter this journal.
use pianino_midi::project_file::sha256;
use std::fmt::Write;

const MAGIC: &[u8; 8] = b"PNDIAG01";
const HEADER: usize = 41;
const RECORD: usize = 34;
const HASH: usize = 32;
pub(crate) const MAX_EXPORT: usize = 32 * 1024 * 1024;
const BAD: &str = "Повреждён или неизвестен формат технического журнала.";

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

fn build() -> [u8; 20] {
    let mut result = [0; 20];
    let Some(value) = option_env!("GITHUB_SHA") else {
        return result;
    };
    if value.len() != 40 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return result;
    }
    for (i, byte) in result.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16).unwrap();
    }
    result
}

fn arch() -> u8 {
    if cfg!(target_arch = "x86_64") {
        1
    } else if cfg!(target_arch = "aarch64") {
        2
    } else if cfg!(target_arch = "x86") {
        3
    } else {
        0
    }
}

fn os() -> u8 {
    if cfg!(windows) {
        1
    } else if cfg!(target_os = "linux") {
        2
    } else {
        0
    }
}

fn architecture(value: u8) -> &'static str {
    ["other", "x86_64", "aarch64", "x86"][usize::from(value)]
}

fn operating_system(value: u8) -> &'static str {
    ["other", "windows", "linux"][usize::from(value)]
}

fn build_label(value: &[u8]) -> String {
    if value.iter().all(|&b| b == 0) {
        "unidentified".into()
    } else {
        hex(value)
    }
}

pub(crate) fn environment() -> String {
    format!(
        "version={}\nbuild.git={}\narchitecture={}\nos={}\nrole=profile-tool\nnetwork=none\n",
        env!("CARGO_PKG_VERSION"),
        build_label(&build()),
        architecture(arch()),
        operating_system(os())
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub phase: u8,
    pub mode: u8,
    pub dpi: u16,
    pub backend: u8,
    pub buffer_frames: u32,
    pub volume: u8,
    pub midi: u8,
    pub queue_phase: u8,
    pub queue_items: u16,
    pub flags: u16,
    pub speed: u8,
}

impl Snapshot {
    fn valid(self) -> bool {
        self.phase <= 9
            && self.mode <= 4
            && (self.dpi == 0 || (48..=768).contains(&self.dpi))
            && self.backend <= 2
            && self.buffer_frames <= 1_000_000
            && self.volume <= 100
            && self.midi <= 4
            && (self.queue_phase <= 9 || self.queue_phase == 255)
            && (self.queue_items <= 10_000 || self.queue_items == u16::MAX)
            && self.flags & !0x01ff == 0
            && (self.speed == 0 || (25..=200).contains(&self.speed))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Started = 1,
    Changed = 2,
    Closed = 3,
    StartupFailed = 4,
    LoopFailed = 5,
    LostEvents = 6,
    ManualMarker = 7,
    ManualStart = 8,
    ManualStop = 9,
}

impl Kind {
    fn label(value: u8) -> Option<&'static str> {
        Some(match value {
            1 => "started",
            2 => "state-change",
            3 => "closed",
            4 => "startup-failed",
            5 => "message-loop-failed",
            6 => "lost-events",
            7 => "manual-marker",
            8 => "manual-start",
            9 => "manual-stop",
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Event {
    pub kind: Kind,
    pub time_ms: u64,
    pub state: Snapshot,
    pub lost: u32,
}

fn header(time: u64) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(HEADER + HASH);
    bytes.extend(MAGIC);
    bytes.extend(build());
    bytes.extend([3, 18, 7, arch(), os()]);
    bytes.extend(time.to_le_bytes());
    debug_assert_eq!(bytes.len(), HEADER);
    bytes.extend(sha256(&bytes));
    bytes
}

fn record(sequence: u64, event: Event) -> Vec<u8> {
    let s = event.state;
    let mut data = Vec::with_capacity(RECORD + HASH);
    data.extend(sequence.to_le_bytes());
    data.extend(event.time_ms.to_le_bytes());
    data.extend([event.kind as u8, s.phase, s.mode]);
    data.extend(s.dpi.to_le_bytes());
    data.push(s.backend);
    data.extend(s.buffer_frames.to_le_bytes());
    data.extend([s.volume, s.midi, s.queue_phase]);
    data.extend(s.queue_items.to_le_bytes());
    data.extend(s.flags.to_le_bytes());
    data.push(s.speed);
    // Lost-event count is a separate, checksummed four-byte payload.
    data.extend(event.lost.to_le_bytes());
    data.extend(sha256(&data));
    data
}

fn number16(bytes: &[u8], index: usize) -> u16 {
    u16::from_le_bytes(bytes[index..index + 2].try_into().unwrap())
}
fn number32(bytes: &[u8], index: usize) -> u32 {
    u32::from_le_bytes(bytes[index..index + 4].try_into().unwrap())
}
fn number64(bytes: &[u8], index: usize) -> u64 {
    u64::from_le_bytes(bytes[index..index + 8].try_into().unwrap())
}

pub(crate) struct Decoded {
    pub text: String,
    pub records: usize,
    pub incomplete: bool,
}

/// Validate every complete record before rendering it. A partial suffix
/// is reported explicitly. An invalid full record refuses the whole log.
/// Never export the original bytes or arbitrary strings from a journal.
pub(crate) fn decode(bytes: &[u8]) -> Result<Decoded, &'static str> {
    let (h, body) = bytes.split_at_checked(HEADER + HASH).ok_or(BAD)?;
    if &h[..8] != MAGIC
        || h[28..31] != [3, 18, 7]
        || h[31] > 3
        || h[32] > 2
        || sha256(&h[..HEADER]) != h[HEADER..]
    {
        return Err(BAD);
    }
    let mut text = format!(
        "origin=rust-session-journal-v1;version=3.18.7;build={};arch={};os={};started.utc-ms={}\n",
        build_label(&h[8..28]),
        architecture(h[31]),
        operating_system(h[32]),
        number64(h, 33)
    );
    const PAYLOAD: usize = RECORD + 4;
    let mut chunks = body.chunks_exact(PAYLOAD + HASH);
    let mut count = 0usize;
    let mut last = 0u8;
    let mut manual_open = false;
    for entry in &mut chunks {
        if sha256(&entry[..PAYLOAD]) != entry[PAYLOAD..]
            || number64(entry, 0) != count as u64 + 1
            || matches!(last, 3..=5)
        {
            return Err(BAD);
        }
        let state = Snapshot {
            phase: entry[17],
            mode: entry[18],
            dpi: number16(entry, 19),
            backend: entry[21],
            buffer_frames: number32(entry, 22),
            volume: entry[26],
            midi: entry[27],
            queue_phase: entry[28],
            queue_items: number16(entry, 29),
            flags: number16(entry, 31),
            speed: entry[33],
        };
        let kind = entry[16];
        let name = Kind::label(kind).ok_or(BAD)?;
        let lost = number32(entry, RECORD);
        if !state.valid()
            || (kind == Kind::LostEvents as u8) != (lost != 0)
            || (count == 0 && !matches!(kind, 1 | 4))
            || (count != 0 && kind == 1)
        {
            return Err(BAD);
        }
        if kind == Kind::ManualStart as u8 {
            if manual_open {
                return Err(BAD);
            }
            manual_open = true;
        } else if kind == Kind::ManualStop as u8 {
            if !manual_open {
                return Err(BAD);
            }
            manual_open = false;
        }
        count += 1;
        last = kind;
        // Enumerations have a documented finite domain; no secret-bearing
        // text, IDs, path hashes, frame positions or note data are retained.
        writeln!(
            text,
            "event={count};utc-ms={};kind={name};phase={};mode={};dpi={};backend={};buffer-frames={};volume={};midi={};queue-phase={};queue-items={};flags={};speed={};lost={lost}",
            number64(entry, 8),
            state.phase,
            state.mode,
            state.dpi,
            state.backend,
            state.buffer_frames,
            state.volume,
            state.midi,
            state.queue_phase,
            state.queue_items,
            state.flags,
            state.speed,
        )
        .unwrap();
        if text.len() > MAX_EXPORT {
            return Err("Технический журнал превышает предел экспорта; исходник сохранён.");
        }
    }
    let incomplete = manual_open || !chunks.remainder().is_empty() || !matches!(last, 3..=5);
    if manual_open {
        writeln!(text, "manual-verification=interrupted").unwrap();
    }
    writeln!(
        text,
        "records={count};terminal={};partial-tail={}",
        matches!(last, 3..=5),
        !chunks.remainder().is_empty()
    )
    .unwrap();
    Ok(Decoded {
        text,
        records: count,
        incomplete,
    })
}

#[cfg(any(windows, test))]
mod writer {
    use super::*;
    use std::{
        fs::{self, File, OpenOptions},
        io::{self, Write as _},
        path::{Component, Path, PathBuf},
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicU64, Ordering},
            mpsc::{self, SyncSender, TrySendError},
        },
        thread::{self, JoinHandle},
        time::{Instant, SystemTime, UNIX_EPOCH},
    };

    fn clock() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis().min(u128::from(u64::MAX)) as u64)
    }

    fn plain_directory(path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok_and(|meta| {
            if !meta.is_dir() || meta.file_type().is_symlink() {
                return false;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                meta.file_attributes() & 0x400 == 0
            }
            #[cfg(not(windows))]
            true
        })
    }

    fn ensure(path: &Path) -> io::Result<()> {
        let bad = || io::Error::other("Invalid diagnostic directory");
        if !path.is_absolute()
            || path.components().any(|c| c == Component::ParentDir)
            || path
                .to_str()
                .is_none_or(|s| s.chars().any(char::is_control))
        {
            return Err(bad());
        }
        #[cfg(windows)]
        {
            use std::path::Prefix;
            if !matches!(path.components().next(), Some(Component::Prefix(p))
                if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
            {
                return Err(bad());
            }
        }
        let mut missing = Vec::new();
        let mut current = path;
        loop {
            match fs::symlink_metadata(current) {
                Ok(_) if plain_directory(current) => break,
                Ok(_) => return Err(bad()),
                Err(e) if e.kind() == io::ErrorKind::NotFound => missing.push(current),
                Err(e) => return Err(e),
            }
            current = current.parent().ok_or_else(bad)?;
        }
        if !current.ancestors().all(plain_directory) {
            return Err(bad());
        }
        for folder in missing.into_iter().rev() {
            match fs::create_dir(folder) {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e),
            }
            if !plain_directory(folder) {
                return Err(bad());
            }
        }
        if !path.ancestors().all(plain_directory) {
            return Err(bad());
        }
        Ok(())
    }

    fn new_file(directory: &Path) -> io::Result<(File, File)> {
        ensure(directory)?;
        let canonical = fs::canonicalize(directory)?;
        let mut opts = OpenOptions::new();
        opts.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            opts.share_mode(3).custom_flags(0x02200000);
        }
        let guard = opts.open(directory)?;
        if !plain_directory(directory) || fs::canonicalize(directory)? != canonical {
            return Err(io::Error::other("Diagnostic root changed"));
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        for suffix in 0..64 {
            let path = directory.join(format!(
                "session-{stamp:032x}-{:08x}-{suffix:02x}.pndiag",
                std::process::id()
            ));
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            match opts.open(path) {
                Ok(file) => return Ok((guard, file)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("Diagnostic name exhausted"))
    }

    #[derive(Default)]
    struct Progress {
        bytes: AtomicU64,
        boundaries: AtomicU64,
        failed: AtomicBool,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct Status {
        pub ready: bool,
        pub failed: bool,
        pub active: bool,
        pub pending: bool,
        pub seconds: u64,
        pub bytes: u64,
    }

    impl Status {
        pub(crate) fn label(self) -> String {
            let state = if self.failed {
                "Ошибка записи"
            } else if !self.ready {
                "Открытие журнала…"
            } else if self.pending {
                if self.active {
                    "Начало ожидает записи"
                } else {
                    "Конец ожидает записи"
                }
            } else if self.active {
                "Ручная запись идёт"
            } else {
                "Ручная запись не идёт"
            };
            format!(
                "{state}\r\n{:02}:{:02}:{:02} · {} Б",
                self.seconds / 3600,
                self.seconds / 60 % 60,
                self.seconds % 60,
                self.bytes
            )
        }
    }

    fn run(
        directory: PathBuf,
        receiver: mpsc::Receiver<Event>,
        progress: &Progress,
    ) -> io::Result<()> {
        let (_guard, mut file) = new_file(&directory)?;
        file.write_all(&header(clock()))?;
        file.sync_all()?;
        progress
            .bytes
            .store((HEADER + HASH) as u64, Ordering::Release);
        let mut sequence = 0u64;
        for event in receiver {
            sequence += 1;
            file.write_all(&record(sequence, event))?;
            // Preserve already written events through an ordinary process
            // interruption; physical power-loss safety is not assumed.
            file.sync_data()?;
            progress
                .bytes
                .fetch_add((RECORD + 4 + HASH) as u64, Ordering::Release);
            if matches!(event.kind, Kind::ManualStart | Kind::ManualStop) {
                progress.boundaries.fetch_add(1, Ordering::Release);
            }
        }
        file.sync_all()
    }

    pub(crate) struct Logger {
        sender: Option<SyncSender<Event>>,
        worker: Option<JoinHandle<io::Result<()>>>,
        previous: Option<Snapshot>,
        lost: u32,
        manual_open: bool,
        progress: Arc<Progress>,
        boundaries: u64,
        manual_since: Option<Instant>,
        manual_seconds: u64,
    }

    impl Logger {
        pub(crate) fn start(directory: PathBuf) -> Option<Self> {
            let (sender, receiver) = mpsc::sync_channel(256);
            let progress = Arc::new(Progress::default());
            let worker_progress = Arc::clone(&progress);
            let worker = thread::Builder::new()
                .name("Pianino diagnostics".into())
                .spawn(move || {
                    let result = run(directory, receiver, &worker_progress);
                    if result.is_err() {
                        worker_progress.failed.store(true, Ordering::Release);
                    }
                    result
                })
                .ok()?;
            Some(Self {
                sender: Some(sender),
                worker: Some(worker),
                previous: None,
                lost: 0,
                manual_open: false,
                progress,
                boundaries: 0,
                manual_since: None,
                manual_seconds: 0,
            })
        }

        fn send(&mut self, event: Event) -> bool {
            match self.sender.as_ref().map(|sender| sender.try_send(event)) {
                Some(Ok(())) => true,
                Some(Err(TrySendError::Full(_))) => false,
                _ => {
                    self.sender = None;
                    false
                }
            }
        }

        pub(crate) fn observe(&mut self, state: Snapshot) {
            if !state.valid() || self.previous == Some(state) {
                return;
            }
            let kind = if self.previous.is_none() {
                Kind::Started
            } else {
                Kind::Changed
            };
            if self.lost != 0
                && self.previous.is_some()
                && self.send(Event {
                    kind: Kind::LostEvents,
                    time_ms: clock(),
                    state,
                    lost: self.lost,
                })
            {
                self.lost = 0;
            }
            if self.send(Event {
                kind,
                time_ms: clock(),
                state,
                lost: 0,
            }) {
                self.previous = Some(state);
            } else {
                self.lost = self.lost.saturating_add(1);
            }
        }

        /// Queue an explicit, content-free marker even if the state has not changed.
        /// Success means queued, not yet synced by the background writer.
        pub(crate) fn mark(&mut self, state: Snapshot) -> bool {
            self.explicit(Kind::ManualMarker, state)
        }

        pub(crate) fn manual_boundary(&mut self, start: bool, state: Snapshot) -> bool {
            if self.manual_open == start {
                return false;
            }
            let kind = if start {
                Kind::ManualStart
            } else {
                Kind::ManualStop
            };
            if !self.explicit(kind, state) {
                return false;
            }
            self.manual_open = start;
            self.boundaries = self.boundaries.saturating_add(1);
            if start {
                self.manual_since = Some(Instant::now());
                self.manual_seconds = 0;
            } else if let Some(since) = self.manual_since.take() {
                self.manual_seconds = since.elapsed().as_secs();
            }
            true
        }

        pub(crate) fn status(&self) -> Status {
            // Only confirmed writes are counted. No file I/O or blocking in
            // the UI thread; monotonic time ignores system-clock corrections.
            let synced = self.progress.boundaries.load(Ordering::Acquire);
            let bytes = self.progress.bytes.load(Ordering::Acquire);
            Status {
                ready: bytes != 0,
                failed: self.progress.failed.load(Ordering::Acquire)
                    || self.worker.as_ref().is_some_and(JoinHandle::is_finished),
                active: self.manual_open,
                pending: synced < self.boundaries,
                seconds: self
                    .manual_since
                    .map_or(self.manual_seconds, |t| t.elapsed().as_secs()),
                bytes,
            }
        }

        fn explicit(&mut self, kind: Kind, state: Snapshot) -> bool {
            self.observe(state);
            if self.previous.is_none() || !state.valid() {
                return false;
            }
            let queued = self.send(Event {
                kind,
                time_ms: clock(),
                state,
                lost: 0,
            });
            if !queued {
                self.lost = self.lost.saturating_add(1);
            }
            queued
        }

        /// Only called after the window message pump is finished (never
        /// inside audio, a render callback or a key handler).
        pub(crate) fn finish(mut self, kind: Kind, state: Snapshot) -> bool {
            let mut good = true;
            if let Some(sender) = self.sender.take() {
                if self.previous.is_none() && kind != Kind::StartupFailed {
                    good &= sender
                        .send(Event {
                            kind: Kind::Started,
                            time_ms: clock(),
                            state,
                            lost: 0,
                        })
                        .is_ok();
                }
                if self.lost != 0 && kind != Kind::StartupFailed {
                    good &= sender
                        .send(Event {
                            kind: Kind::LostEvents,
                            time_ms: clock(),
                            state,
                            lost: self.lost,
                        })
                        .is_ok();
                }
                good &= sender
                    .send(Event {
                        kind,
                        time_ms: clock(),
                        state,
                        lost: 0,
                    })
                    .is_ok();
            } else {
                good = false;
            }
            let written = self
                .worker
                .take()
                .is_some_and(|worker| worker.join().is_ok_and(|r| r.is_ok()));
            good && written
        }
    }
}
#[cfg(any(windows, test))]
#[allow(unused_imports)]
pub(crate) use writer::{Logger, Status};

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
    };

    #[test]
    fn journal_checks_all_records_without_accepting_an_arbitrary_suffix() {
        let state = Snapshot {
            dpi: 120,
            backend: 2,
            buffer_frames: 512,
            volume: 65,
            queue_items: 2,
            ..Snapshot::default()
        };
        let mut bytes = header(123);
        for (index, kind) in [Kind::Started, Kind::Changed, Kind::Closed]
            .into_iter()
            .enumerate()
        {
            bytes.extend(record(
                index as u64 + 1,
                Event {
                    kind,
                    time_ms: 124 + index as u64,
                    state,
                    lost: 0,
                },
            ));
        }
        let decoded = decode(&bytes).unwrap();
        assert_eq!(decoded.records, 3);
        assert!(!decoded.incomplete);
        assert!(decoded.text.contains("dpi=120;backend=2;buffer-frames=512"));
        let partial = decode(&bytes[..bytes.len() - 1]).unwrap();
        assert_eq!(partial.records, 2);
        assert!(partial.incomplete);
        bytes[HEADER + HASH + 21] ^= 1;
        assert!(decode(&bytes).is_err());
        assert!(decode(b"cookie=PRIVATE").is_err());
    }

    #[test]
    fn decoder_preserves_an_unfinished_manual_check_without_calling_it_complete() {
        let state = Snapshot::default();
        let mut bytes = header(789);
        for (i, kind) in [Kind::Started, Kind::ManualStart, Kind::Closed]
            .into_iter()
            .enumerate()
        {
            bytes.extend(record(
                i as u64 + 1,
                Event {
                    kind,
                    time_ms: 790 + i as u64,
                    state,
                    lost: 0,
                },
            ));
        }
        let decoded = decode(&bytes).unwrap();
        assert!(decoded.incomplete);
        assert!(decoded.text.contains("manual-verification=interrupted"));
    }

    #[test]
    fn manual_status_distinguishes_queued_synced_and_writer_failure() {
        use std::time::{Duration, Instant};
        let dir = std::env::temp_dir().join(format!("pn-diag-status-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let wait = |check: &dyn Fn() -> bool| {
            let until = Instant::now() + Duration::from_secs(5);
            while !check() {
                assert!(Instant::now() < until, "diagnostics writer did not settle");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let mut logger = Logger::start(dir.clone()).unwrap();
        assert!(logger.manual_boundary(true, Snapshot::default()));
        wait(&|| logger.status().ready && !logger.status().pending);
        let active = logger.status();
        assert!(active.active && !active.failed && active.bytes >= 73 + 2 * 70);
        assert!(active.label().contains("Ручная запись идёт"));
        assert!(logger.mark(Snapshot::default()));
        assert!(logger.manual_boundary(false, Snapshot::default()));
        wait(&|| !logger.status().pending && logger.status().bytes >= active.bytes + 2 * 70);
        assert!(!logger.status().active);
        assert!(logger.status().label().contains("Ручная запись не идёт"));
        assert!(logger.finish(Kind::Closed, Snapshot::default()));
        let invalid = dir.join("not-a-directory");
        fs::write(&invalid, b"protected").unwrap();
        let broken = Logger::start(invalid.clone()).unwrap();
        wait(&|| broken.status().failed);
        assert!(!broken.status().ready);
        assert!(broken.status().label().contains("Ошибка записи"));
        assert!(!broken.finish(Kind::Closed, Snapshot::default()));
        assert_eq!(fs::read(&invalid).unwrap(), b"protected");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn actual_local_writer_keeps_entire_session_and_distinct_files() {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pn-diag-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let mut first = Logger::start(dir.clone()).unwrap();
        first.observe(Snapshot::default());
        first.observe(Snapshot {
            phase: 2,
            ..Snapshot::default()
        });
        first.observe(Snapshot {
            phase: 2,
            ..Snapshot::default()
        });
        assert!(first.manual_boundary(true, Snapshot::default()));
        assert!(!first.manual_boundary(true, Snapshot::default()));
        assert!(first.mark(Snapshot {
            phase: 2,
            ..Snapshot::default()
        }));
        assert!(first.manual_boundary(false, Snapshot::default()));
        assert!(!first.manual_boundary(false, Snapshot::default()));
        assert!(first.finish(Kind::Closed, Snapshot::default()));
        let second = Logger::start(dir.clone()).unwrap();
        assert!(second.finish(Kind::StartupFailed, Snapshot::default()));
        let logs: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| decode(&fs::read(entry.unwrap().path()).unwrap()).unwrap())
            .collect();
        assert_eq!(logs.len(), 2);
        assert!(logs.iter().all(|log| !log.incomplete));
        assert!(logs.iter().any(|log| {
            log.text.contains("kind=manual-start;")
                && log.text.contains("kind=manual-marker;phase=2;")
                && log.text.contains("kind=manual-stop;")
        }));
        assert!(
            logs.iter()
                .any(|log| log.text.contains("kind=startup-failed"))
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
