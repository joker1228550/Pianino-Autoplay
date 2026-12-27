//! Resource measurements belong only to an explicitly active manual check.
//! Numeric-only, source-bound sidecar. CPU is cumulative process time, not
//! physical latency or a percentage. No audio or user data is captured.
use super::{BAD, HASH, HEADER, Kind, MAGIC_V2, V2_PAYLOAD, number64, sha256};
use std::fmt::Write;

const MAGIC: &[u8; 8] = b"PNRSTAT1";
const PREFIX: usize = 44;
const HEAD: usize = PREFIX + HASH;
const PAYLOAD: usize = 69;
const RECORD: usize = PAYLOAD + HASH;
const INTERVAL_MS: u32 = 5_000;
const MAX_SAMPLES: usize = 8_192;
pub(crate) const LIMIT: u64 = (HEAD + MAX_SAMPLES * RECORD) as u64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Counters {
    cpu: u64,
    private: u64,
    working: u64,
    handles: u32,
    gdi: u32,
    user: u32,
}

#[derive(Clone, Copy)]
struct Sample {
    sequence: u64,
    start: u64,
    elapsed: u64,
    journal: u64,
    kind: u8,
    counters: Counters,
}

fn number32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

#[cfg(any(windows, test))]
fn header(identity: [u8; HASH]) -> Vec<u8> {
    let mut bytes = MAGIC.to_vec();
    bytes.extend(identity);
    bytes.extend(INTERVAL_MS.to_le_bytes());
    bytes.extend(sha256(&bytes));
    bytes
}

#[cfg(any(windows, test))]
fn encode(value: Sample) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(RECORD);
    for n in [value.sequence, value.start, value.elapsed, value.journal] {
        bytes.extend(n.to_le_bytes());
    }
    bytes.push(value.kind);
    let c = value.counters;
    for n in [c.cpu, c.private, c.working] {
        bytes.extend(n.to_le_bytes());
    }
    for n in [c.handles, c.gdi, c.user] {
        bytes.extend(n.to_le_bytes());
    }
    debug_assert_eq!(bytes.len(), PAYLOAD);
    bytes.extend(sha256(&bytes));
    bytes
}

fn decode(bytes: &[u8]) -> Result<Sample, &'static str> {
    if bytes.len() != RECORD || sha256(&bytes[..PAYLOAD]) != bytes[PAYLOAD..] {
        return Err(BAD);
    }
    let value = Sample {
        sequence: number64(bytes, 0),
        start: number64(bytes, 8),
        elapsed: number64(bytes, 16),
        journal: number64(bytes, 24),
        kind: bytes[32],
        counters: Counters {
            cpu: number64(bytes, 33),
            private: number64(bytes, 41),
            working: number64(bytes, 49),
            handles: number32(bytes, 57),
            gdi: number32(bytes, 61),
            user: number32(bytes, 65),
        },
    };
    if value.start == 0
        || value.journal < value.start
        || !(1..=4).contains(&value.kind)
        || value.counters.private == 0
        || value.counters.working == 0
        || value.counters.handles == 0
    {
        return Err(BAD);
    }
    Ok(value)
}

#[derive(Clone, Copy)]
struct Window {
    start: u64,
    start_ms: u64,
    end: Option<(u64, u64, u8)>,
}

/// The caller has already checked the complete journal chain using
/// decode_segments. Re-read its numeric boundaries from the SAME immutable
/// byte slices, never infer session ownership from a filename or wall clock.
fn windows(segments: &[&[u8]]) -> Result<(Vec<Window>, u64), &'static str> {
    let mut windows: Vec<Window> = Vec::new();
    let mut sequence = 0u64;
    let mut active = false;
    for (index, segment) in segments.iter().enumerate() {
        let offset = if index == 0 {
            HEADER + HASH
        } else {
            super::CONTINUATION_HEADER
        };
        let Some(body) = segment.get(offset..) else {
            if index != 0 && index + 1 == segments.len() {
                break; // torn last continuation; caller marked incomplete
            }
            return Err(BAD);
        };
        for row in body.chunks_exact(V2_PAYLOAD + HASH) {
            sequence += 1;
            if number64(row, 0) != sequence {
                return Err(BAD);
            }
            let time = number64(row, 38);
            match row[16] {
                k if k == Kind::ManualStart as u8 => {
                    if active || windows.len() >= MAX_SAMPLES {
                        return Err(BAD);
                    }
                    windows.push(Window {
                        start: sequence,
                        start_ms: time,
                        end: None,
                    });
                    active = true;
                }
                k if k == Kind::ManualStop as u8 => {
                    if !active {
                        return Err(BAD);
                    }
                    windows.last_mut().ok_or(BAD)?.end = Some((sequence, time, 3));
                    active = false;
                }
                3..=5 if active => {
                    windows.last_mut().ok_or(BAD)?.end = Some((sequence, time, 4));
                    active = false;
                }
                _ => {}
            }
        }
    }
    Ok((windows, sequence))
}

/// Render only validated typed counters. A torn tail or a missing end is
/// explicitly partial. No sidecar bytes or uncontrolled text are exported.
pub(crate) fn report(bytes: &[u8], segments: &[&[u8]]) -> Result<String, &'static str> {
    let original = segments
        .first()
        .ok_or(BAD)?
        .get(..HEADER + HASH)
        .ok_or(BAD)?;
    if &original[..8] != MAGIC_V2 || bytes.len() as u64 > LIMIT {
        return Err(BAD);
    }
    let (head, body) = bytes.split_at_checked(HEAD).ok_or(BAD)?;
    if &head[..8] != MAGIC
        || head[8..40] != sha256(original)
        || number32(head, 40) != INTERVAL_MS
        || sha256(&head[..PREFIX]) != head[PREFIX..]
    {
        return Err(BAD);
    }
    let (windows, journal_count) = windows(segments)?;
    let mut rows = body.chunks_exact(RECORD);
    let mut text = String::new();
    let mut next = 0usize;
    let mut active: Option<Window> = None;
    let mut count = 0usize;
    let mut interrupted = false;
    let mut prior: Option<Sample> = None;
    let mut peak_private = 0;
    let mut peak_working = 0;
    let mut peak_handles = 0;
    let mut start_cpu = 0;
    let mut closed_cpu = 0u64;
    for row in &mut rows {
        let sample = decode(row)?;
        count += 1;
        if sample.sequence != count as u64
            || sample.journal > journal_count
            || prior.is_some_and(|p| {
                sample.elapsed < p.elapsed
                    || sample.journal < p.journal
                    || sample.counters.cpu < p.counters.cpu
            })
        {
            return Err(BAD);
        }
        let c = sample.counters;
        match sample.kind {
            1 => {
                let w = *windows.get(next).ok_or(BAD)?;
                if active.is_some()
                    || sample.start != w.start
                    || sample.journal != w.start
                    || sample.elapsed < w.start_ms
                {
                    return Err(BAD);
                }
                active = Some(w);
                next += 1;
                start_cpu = c.cpu;
            }
            2 => {
                let w = active.ok_or(BAD)?;
                if sample.start != w.start
                    || sample.elapsed < w.start_ms
                    || w.end.is_some_and(|(end, _, _)| sample.journal >= end)
                {
                    return Err(BAD);
                }
            }
            3 | 4 => {
                let w = active.take().ok_or(BAD)?;
                let (end, end_ms, kind) = w.end.ok_or(BAD)?;
                if sample.start != w.start
                    || sample.journal != end
                    || sample.elapsed < end_ms
                    || sample.kind != kind
                {
                    return Err(BAD);
                }
                interrupted |= kind == 4;
                closed_cpu = closed_cpu.checked_add(c.cpu - start_cpu).ok_or(BAD)?;
            }
            _ => return Err(BAD),
        }
        peak_private = peak_private.max(c.private);
        peak_working = peak_working.max(c.working);
        peak_handles = peak_handles.max(c.handles);
        writeln!(text,
            "resource.sample={};manual-start={};elapsed-ms={};journal-event={};kind={};cpu-100ns={};private-bytes={};working-set-bytes={};handles={};gdi={};user={}",
            sample.sequence, sample.start, sample.elapsed, sample.journal, sample.kind,
            c.cpu, c.private, c.working, c.handles, c.gdi, c.user
        ).unwrap();
        prior = Some(sample);
    }
    let partial = !rows.remainder().is_empty()
        || active.is_some()
        || next != windows.len()
        || count == 0
        || interrupted;
    let mut summary = format!(
        "resource.origin=owned-process-win32-v1\nresource.status={}\nresource.samples={count}\nresource.interval-ms={INTERVAL_MS}\nresource.manual-sessions={next}\nresource.closed-session-cpu-100ns={closed_cpu}\nresource.peak-private-bytes={peak_private}\nresource.peak-working-set-bytes={peak_working}\nresource.peak-handles={peak_handles}\nresource.scope=process-counters-not-physical-latency\n",
        if partial { "partial" } else { "complete" }
    );
    summary.push_str(&text);
    Ok(summary)
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        fs::File,
        io::{self, Write as _},
        path::{Path, PathBuf},
        time::{Duration, Instant},
    };

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    impl FileTime {
        fn ticks(self) -> u64 {
            (u64::from(self.high) << 32) | u64::from(self.low)
        }
    }

    #[repr(C)]
    struct Memory {
        size: u32,
        faults: u32,
        values: [usize; 9],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> std::os::windows::io::RawHandle;
        fn GetProcessTimes(
            handle: isize,
            created: *mut FileTime,
            exited: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn GetProcessHandleCount(handle: isize, count: *mut u32) -> i32;
    }
    #[link(name = "psapi")]
    unsafe extern "system" {
        fn GetProcessMemoryInfo(handle: isize, info: *mut Memory, size: u32) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetGuiResources(handle: isize, flags: u32) -> u32;
    }

    fn counters() -> io::Result<Counters> {
        let size = std::mem::size_of::<Memory>() as u32;
        let mut memory = Memory {
            size,
            faults: 0,
            values: [0; 9],
        };
        let (mut created, mut exited, mut kernel, mut user) = (
            FileTime::default(),
            FileTime::default(),
            FileTime::default(),
            FileTime::default(),
        );
        let mut handles = 0;
        // SAFETY: the pseudo-handle is this process, not an external PID.
        // All pointers refer to writable local structures with native ABI.
        unsafe {
            let process = GetCurrentProcess() as isize;
            if GetProcessMemoryInfo(process, &mut memory, size) == 0
                || GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) == 0
                || GetProcessHandleCount(process, &mut handles) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let result = Counters {
                cpu: kernel
                    .ticks()
                    .checked_add(user.ticks())
                    .ok_or_else(|| io::Error::other("CPU counter"))?,
                private: memory.values[8] as u64,
                working: memory.values[1] as u64,
                handles,
                gdi: GetGuiResources(process, 0),
                user: GetGuiResources(process, 1),
            };
            if result.private == 0 || result.working == 0 || result.handles == 0 {
                return Err(io::Error::other("Invalid process counters"));
            }
            Ok(result)
        }
    }

    pub(crate) struct Sampler {
        path: PathBuf,
        identity: [u8; HASH],
        origin: Instant,
        file: Option<File>,
        start: Option<u64>,
        due: Option<Instant>,
        count: usize,
        failed: bool,
    }

    impl Sampler {
        pub(crate) fn new(path: PathBuf, identity: [u8; HASH], origin: Instant) -> Self {
            Self {
                path,
                identity,
                origin,
                file: None,
                start: None,
                due: None,
                count: 0,
                failed: false,
            }
        }

        pub(crate) fn wait(&self) -> Option<Duration> {
            self.due
                .map(|due| due.saturating_duration_since(Instant::now()))
        }

        fn sample(&mut self, kind: u8, journal: u64) -> io::Result<()> {
            if self.count >= MAX_SAMPLES {
                return Err(io::Error::other("Resource sample limit"));
            }
            let counters = counters()?;
            let row = Sample {
                sequence: self.count as u64 + 1,
                start: self
                    .start
                    .ok_or_else(|| io::Error::other("Resource session absent"))?,
                elapsed: self.origin.elapsed().as_millis().min(u128::from(u64::MAX)) as u64,
                journal,
                kind,
                counters,
            };
            let file = self
                .file
                .as_mut()
                .ok_or_else(|| io::Error::other("Resource file absent"))?;
            file.write_all(&encode(row))?;
            file.sync_data()?;
            self.count += 1;
            self.due = Some(Instant::now() + Duration::from_millis(u64::from(INTERVAL_MS)));
            Ok(())
        }

        fn settled(&mut self, result: io::Result<()>) -> bool {
            if result.is_err() {
                // Resource failure must not discard ordinary journal records.
                // The reader will expose a missing or partial sidecar.
                self.failed = true;
                self.start = None;
                self.due = None;
            }
            !self.failed
        }

        pub(crate) fn poll(&mut self, journal: u64) -> bool {
            if self.due.is_some_and(|due| Instant::now() >= due) {
                let result = self.sample(2, journal);
                return self.settled(result);
            }
            !self.failed
        }

        pub(crate) fn event(
            &mut self,
            kind: Kind,
            journal: u64,
            create: impl FnOnce(&Path) -> io::Result<File>,
        ) -> bool {
            if self.failed {
                return false;
            }
            let result = (|| {
                if kind == Kind::ManualStart {
                    if self.start.is_some() {
                        return Err(io::Error::other("Duplicate resource start"));
                    }
                    if self.file.is_none() {
                        let mut file = create(&self.path)?;
                        file.write_all(&header(self.identity))?;
                        file.sync_all()?;
                        self.file = Some(file);
                    }
                    self.start = Some(journal);
                    self.sample(1, journal)?;
                } else if self.start.is_some()
                    && matches!(
                        kind,
                        Kind::ManualStop | Kind::Closed | Kind::LoopFailed | Kind::StartupFailed
                    )
                {
                    self.sample(if kind == Kind::ManualStop { 3 } else { 4 }, journal)?;
                    self.start = None;
                    self.due = None;
                }
                Ok(())
            })();
            self.settled(result)
        }
    }
}

#[cfg(windows)]
pub(crate) use native::Sampler;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::{
        Entry, Event, Finding, Routes, Snapshot, header_with_magic, record_v2,
    };

    fn journal() -> Vec<u8> {
        let routes = Routes::parse("T24,T34").unwrap();
        let mut raw = header_with_magic(100, MAGIC_V2);
        for (i, kind) in [
            Kind::Started,
            Kind::ManualStart,
            Kind::Changed,
            Kind::ManualStop,
            Kind::Closed,
        ]
        .into_iter()
        .enumerate()
        {
            raw.extend(record_v2(
                i as u64 + 1,
                &Entry {
                    event: Event {
                        kind,
                        time_ms: 100,
                        state: Snapshot::default(),
                        lost: 0,
                    },
                    elapsed_ms: i as u64 * 5_000,
                    routes: if (1..=3).contains(&i) {
                        routes
                    } else {
                        Routes::default()
                    },
                    finding: Finding::None,
                    comment: None,
                    failure: None,
                },
            ));
        }
        raw
    }

    fn sample(sequence: u64, journal: u64, elapsed: u64, kind: u8) -> Sample {
        Sample {
            sequence,
            start: 2,
            elapsed,
            journal,
            kind,
            counters: Counters {
                cpu: 100 * sequence,
                private: 1000 + sequence,
                working: 900,
                handles: 12,
                gdi: 4,
                user: 3,
            },
        }
    }

    #[test]
    fn exact_resource_binding_partial_tail_and_negative_controls() {
        let journal = journal();
        let segments = [journal.as_slice()];
        super::super::decode_segments(&segments).unwrap();
        let mut bytes = header(sha256(&journal[..HEADER + HASH]));
        for row in [
            sample(1, 2, 5_100, 1),
            sample(2, 3, 10_100, 2),
            sample(3, 4, 15_100, 3),
        ] {
            bytes.extend(encode(row));
        }
        let text = report(&bytes, &segments).unwrap();
        assert!(text.contains("resource.status=complete"));
        assert!(text.contains("resource.closed-session-cpu-100ns=200"));
        assert!(text.contains("resource.peak-private-bytes=1003"));
        assert!(
            report(&bytes[..bytes.len() - 1], &segments)
                .unwrap()
                .contains("resource.status=partial")
        );
        assert!(
            report(&bytes[..HEAD], &segments)
                .unwrap()
                .contains("resource.status=partial")
        );
        let mut wrong = bytes.clone();
        wrong[HEAD + 41] ^= 1;
        assert!(report(&wrong, &segments).is_err());
        wrong = bytes.clone();
        wrong[HEAD..HEAD + RECORD].copy_from_slice(&encode(sample(1, 3, 5_100, 1)));
        assert!(report(&wrong, &segments).is_err());
        wrong = bytes.clone();
        wrong[HEAD + RECORD..HEAD + 2 * RECORD].copy_from_slice(&encode(sample(2, 4, 10_100, 2)));
        assert!(report(&wrong, &segments).is_err());
        let mut bad_cpu = sample(2, 3, 10_100, 2);
        bad_cpu.counters.cpu = 1;
        wrong = bytes.clone();
        wrong[HEAD + RECORD..HEAD + 2 * RECORD].copy_from_slice(&encode(bad_cpu));
        assert!(report(&wrong, &segments).is_err());
        let mut other = journal.clone();
        other[33] ^= 1;
        assert!(report(&bytes, &[&other]).is_err());
    }
}
