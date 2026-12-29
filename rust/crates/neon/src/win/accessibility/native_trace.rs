//! Explicit diagnostic-only UIA API brackets. No COM ownership is changed.
//!
//! The default build does not compile this module. Feature builds additionally
//! require PN_T34_UIA_TRACE=1 and an absolute, new PN_T34_UIA_TRACE_FILE. Producer
//! callbacks use only scalar Win32 queries, atomics and preallocated memory.
//! The existing outer pump drains into a prefaulted memory archive. A file is
//! opened only by explicit finish_after_cleanup(), after capture has stopped.
#[path = "trace_queue.rs"]
mod trace_queue;

use std::{
    cell::Cell,
    fs::{self, OpenOptions},
    io::{self, BufWriter, Write},
    marker::PhantomData,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicU32, AtomicU64, Ordering},
    time::{Duration, Instant},
};
use trace_queue::{Lease, Published, PushError, Queue};

const RING_CAPACITY: usize = 8192;
// Diagnostic-only preallocation: the actual 50-cycle proof emitted 244465 spans.
// Give it bounded headroom while retaining refusal for a genuinely incomplete trace.
const SPAN_CAPACITY: usize = 393216;
const DRAIN_CAPACITY: usize = 16384;
const DRAIN_BATCH: usize = 4096;
const SCHEMA: &str = "pianino.t34-uia-native-trace.v1";

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FileTime {
    low: u32,
    high: u32,
}
impl FileTime {
    fn value(self) -> u64 {
        u64::from(self.low) | (u64::from(self.high) << 32)
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn GetCurrentThread() -> isize;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetProcessHandleCount(process: isize, count: *mut u32) -> i32;
    fn GetProcessTimes(
        process: isize,
        a: *mut FileTime,
        b: *mut FileTime,
        c: *mut FileTime,
        d: *mut FileTime,
    ) -> i32;
    fn GetThreadTimes(
        thread: isize,
        a: *mut FileTime,
        b: *mut FileTime,
        c: *mut FileTime,
        d: *mut FileTime,
    ) -> i32;
    fn QueryPerformanceCounter(value: *mut i64) -> i32;
    fn QueryPerformanceFrequency(value: *mut i64) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(value: u32);
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetGuiResources(process: isize, flags: u32) -> u32;
}

#[repr(u32)]
#[derive(Clone, Copy)]
pub(crate) enum Site {
    ReturnRaw = 1,
    Host = 2,
    Disconnect = 3,
    ClearMap = 4,
    Structure = 5,
    Automation = 6,
    Property = 7,
    AddRef = 8,
    Release = 9,
    Query = 10,
    Flush = 11,
    Listening = 12,
    #[cfg(test)]
    CreateEventFixture = 101,
    #[cfg(test)]
    CloseEventFixture = 102,
    #[cfg(test)]
    CreateMenuFixture = 103,
    #[cfg(test)]
    DestroyMenuFixture = 104,
    #[cfg(test)]
    NestedParentFixture = 105,
    #[cfg(test)]
    NestedChildFixture = 106,
    #[cfg(test)]
    LifetimeFixture = 107,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Context {
    pub(crate) object: u64,
    pub(crate) serial: u32,
    pub(crate) hwnd: usize,
    pub(crate) owner_tid: u32,
    pub(crate) argument: i64,
}

#[derive(Clone, Copy, Default)]
struct Snapshot {
    qpc: u64,
    handles: u32,
    gdi: u32,
    user: u32,
    valid: u32,
    error: u32,
}

#[derive(Clone, Copy)]
enum Endpoint {
    Before,
    After,
}

fn thread_birth() -> (u64, bool) {
    let (mut a, mut b, mut c, mut d) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    // SAFETY: this pseudo handle denotes the calling, necessarily live thread;
    // all outputs are initialized locals. No real handle is opened or closed.
    let ok = unsafe { GetThreadTimes(GetCurrentThread(), &mut a, &mut b, &mut c, &mut d) } != 0;
    (a.value(), ok && a.value() != 0)
}

impl Snapshot {
    fn read_ordered(
        endpoint: Endpoint,
        clock: impl FnOnce(&mut Self),
        counters: impl FnOnce(&mut Self),
    ) -> Self {
        let mut result = Self::default();
        // The QPC interval must enclose every counter query. Otherwise a
        // callback during a post-counter query could appear outside the span
        // while changing its measured resource delta.
        match endpoint {
            Endpoint::Before => {
                clock(&mut result);
                counters(&mut result);
            }
            Endpoint::After => {
                counters(&mut result);
                clock(&mut result);
            }
        }
        result
    }

    fn read(owner_tid: u32, endpoint: Endpoint) -> Self {
        #[cfg(test)]
        SNAPSHOT_READS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: scalar current-process queries and initialized outputs. GUI
        // APIs are used only on the already established window owner thread;
        // a background AddRef/Release never acquires its own GUI state here.
        unsafe {
            let saved = GetLastError();
            let result = Self::read_ordered(
                endpoint,
                |result| {
                    let mut qpc = 0;
                    if QueryPerformanceCounter(&mut qpc) != 0 && qpc > 0 {
                        result.qpc = qpc as u64;
                        result.valid |= 1;
                    } else {
                        result.error = GetLastError();
                    }
                },
                |result| {
                    let process = GetCurrentProcess() as isize;
                    if GetProcessHandleCount(process, &mut result.handles) != 0 {
                        result.valid |= 2;
                    } else {
                        result.error = GetLastError();
                    }
                    if owner_tid != 0 && GetCurrentThreadId() == owner_tid {
                        SetLastError(0);
                        result.gdi = GetGuiResources(process, 0);
                        let error = GetLastError();
                        if result.gdi != 0 || error == 0 {
                            result.valid |= 4;
                        } else {
                            result.error = error;
                        }
                        SetLastError(0);
                        result.user = GetGuiResources(process, 1);
                        let error = GetLastError();
                        if result.user != 0 || error == 0 {
                            result.valid |= 8;
                        } else {
                            result.error = error;
                        }
                    }
                },
            );
            SetLastError(saved);
            result
        }
    }

    fn write(&self, out: &mut impl Write) -> io::Result<()> {
        write!(
            out,
            "{{\"qpc\":{},\"handles\":{},\"gdi\":{},\"user\":{},\"valid\":{},\"error\":{}}}",
            self.qpc, self.handles, self.gdi, self.user, self.valid, self.error
        )
    }
}

#[derive(Clone, Copy, Default)]
struct Record {
    id: u64,
    parent: u64,
    site: u32,
    context: Context,
    tid: u32,
    thread_created_filetime: u64,
    identity_valid: bool,
    ref_before: i64,
    result: i64,
    aux: i64,
    completed: bool,
    active_begin: u32,
    active_end: u32,
    before: Snapshot,
    after: Snapshot,
}

struct State {
    queue: Queue<Record>,
    owner_tid: u32,
    objects: AtomicU64,
    started: AtomicU64,
    finished: AtomicU64,
    recorded: AtomicU64,
    full: AtomicU64,
    contended: AtomicU64,
    incomplete: AtomicU64,
    active: AtomicU32,
    maximum_active: AtomicU32,
}

static PUBLISHED: Published<State> = Published::new();
thread_local! {
    static PARENT: Cell<u64> = const { Cell::new(0) };
}
#[cfg(test)]
static SNAPSHOT_READS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn new_object_id() -> u64 {
    PUBLISHED.acquire().map_or(0, |state| {
        state
            .objects
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1)
    })
}

pub(crate) fn window_context(hwnd: usize) -> Context {
    Context {
        hwnd,
        owner_tid: PUBLISHED.acquire().map_or(0, |state| state.owner_tid),
        ..Context::default()
    }
}

pub(crate) struct Span {
    state: Option<Lease<'static, State>>,
    record: Record,
    lineage_valid: bool,
    _calling_thread: PhantomData<Rc<()>>,
}

impl Span {
    pub(crate) fn begin(site: Site, context: Context) -> Self {
        let mut result = Self {
            state: None,
            record: Record::default(),
            lineage_valid: false,
            _calling_thread: PhantomData,
        };
        let Some(state) = PUBLISHED.acquire() else {
            return result;
        };
        // Preserve the original caller's last-error value across diagnostics.
        let saved = unsafe { GetLastError() };
        let id = state
            .started
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        let parent = PARENT.try_with(|parent| parent.replace(id));
        let (birth, valid) = thread_birth();
        let active = state.active.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        state.maximum_active.fetch_max(active, Ordering::Relaxed);
        result.record = Record {
            id,
            parent: parent.as_ref().copied().unwrap_or(0),
            site: site as u32,
            context,
            tid: unsafe { GetCurrentThreadId() },
            thread_created_filetime: birth,
            identity_valid: valid,
            ref_before: -1,
            active_begin: active,
            before: Snapshot::read(state.owner_tid, Endpoint::Before),
            ..Record::default()
        };
        result.lineage_valid = parent.is_ok();
        result.state = Some(state);
        unsafe { SetLastError(saved) };
        result
    }

    pub(crate) fn void(site: Site, context: Context) -> Self {
        let mut span = Self::begin(site, context);
        span.record.completed = true;
        span
    }

    pub(crate) fn finish(mut self, result: i64, ref_before: i64, aux: i64) {
        self.record.result = result;
        self.record.ref_before = ref_before;
        self.record.aux = aux;
        self.record.completed = true;
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        self.record.after = Snapshot::read(state.owner_tid, Endpoint::After);
        self.record.active_end = state.active.load(Ordering::Relaxed);
        self.record.completed &= self.lineage_valid && !std::thread::panicking();
        if PARENT
            .try_with(|parent| parent.set(self.record.parent))
            .is_err()
        {
            self.record.completed = false;
        }
        if !self.record.completed {
            state.incomplete.fetch_add(1, Ordering::Relaxed);
        }
        match state.queue.push(self.record) {
            Ok(()) => {
                state.recorded.fetch_add(1, Ordering::Relaxed);
            }
            Err(PushError::Full) => {
                state.full.fetch_add(1, Ordering::Relaxed);
            }
            Err(PushError::Contended) => {
                state.contended.fetch_add(1, Ordering::Relaxed);
            }
        }
        state.finished.fetch_add(1, Ordering::Relaxed);
        state.active.fetch_sub(1, Ordering::Relaxed);
        // The state lease leaves last. Neither Object nor Bridge is read here,
        // including after a traced final Release has destroyed its provider.
    }
}

#[derive(Clone, Copy, Default)]
struct Drain {
    before: Snapshot,
    after: Snapshot,
    copied: u32,
    pending: usize,
    archived: usize,
    full: u64,
    contended: u64,
    archive_overflow: u64,
}

struct Header {
    pid: u32,
    process_created_filetime: u64,
    owner_tid: u32,
    owner_created_filetime: u64,
    qpc_frequency: u64,
    allocated_bytes: usize,
    before: Snapshot,
    after: Snapshot,
}

pub(crate) struct Session {
    path: Option<PathBuf>,
    parent: Option<PathBuf>,
    state: Option<Box<State>>,
    header: Option<Header>,
    spans: Vec<Record>,
    drains: Vec<Drain>,
    span_count: usize,
    drain_count: usize,
    archive_overflow: u64,
    drain_overflow: u64,
    published: bool,
    _owner_thread: PhantomData<Rc<()>>,
}

impl Session {
    pub(crate) fn from_env() -> Result<Self, String> {
        if std::env::var_os("PN_T34_UIA_TRACE").as_deref() != Some(std::ffi::OsStr::new("1")) {
            return Ok(Self::empty());
        }
        let path = std::env::var_os("PN_T34_UIA_TRACE_FILE")
            .map(PathBuf::from)
            .ok_or("Native trace opt-in requires a new absolute output file")?;
        Self::configured(path)
    }

    fn empty() -> Self {
        Self {
            path: None,
            parent: None,
            state: None,
            header: None,
            spans: Vec::new(),
            drains: Vec::new(),
            span_count: 0,
            drain_count: 0,
            archive_overflow: 0,
            drain_overflow: 0,
            published: false,
            _owner_thread: PhantomData,
        }
    }

    fn configured(path: PathBuf) -> Result<Self, String> {
        if !path.is_absolute() || path.file_name().is_none() || path.exists() {
            return Err("Native trace requires an absolute, new output file".into());
        }
        let parent = path.parent().ok_or("Native trace parent missing")?;
        let canonical = fs::canonicalize(parent).map_err(|e| e.to_string())?;
        if !canonical.is_dir() {
            return Err("Native trace parent is not a directory".into());
        }
        let mut result = Self::empty();
        result.path = Some(path);
        result.parent = Some(canonical);
        Ok(result)
    }

    pub(crate) fn activate_after_window_created(&mut self) -> Result<(), String> {
        if self.path.is_none() {
            return Ok(());
        }
        if self.state.is_some() || !PUBLISHED.quiescent() {
            return Err("Native trace session already active".into());
        }
        let owner_tid = unsafe { GetCurrentThreadId() };
        let before = Snapshot::read(owner_tid, Endpoint::Before);
        let (mut a, mut b, mut c, mut d) = (
            FileTime::default(),
            FileTime::default(),
            FileTime::default(),
            FileTime::default(),
        );
        let (owner_birth, owner_valid) = thread_birth();
        let mut frequency = 0;
        if unsafe { GetProcessTimes(GetCurrentProcess() as isize, &mut a, &mut b, &mut c, &mut d) }
            == 0
            || a.value() == 0
            || !owner_valid
            || unsafe { QueryPerformanceFrequency(&mut frequency) } == 0
            || frequency <= 0
        {
            return Err("Native trace current process/thread identity unavailable".into());
        }
        let queue = Queue::new(RING_CAPACITY).ok_or("Native trace ring capacity")?;
        // SAFETY: this queue is not published and has no producers/consumer.
        unsafe { queue.prefault(Record::default()) };
        self.spans
            .try_reserve_exact(SPAN_CAPACITY)
            .map_err(|e| e.to_string())?;
        self.spans.resize(SPAN_CAPACITY, Record::default());
        self.drains
            .try_reserve_exact(DRAIN_CAPACITY)
            .map_err(|e| e.to_string())?;
        self.drains.resize(DRAIN_CAPACITY, Drain::default());
        let bytes = queue.allocated_bytes()
            + self.spans.len() * size_of::<Record>()
            + self.drains.len() * size_of::<Drain>()
            + size_of::<State>();
        let mut state = Box::new(State {
            queue,
            owner_tid,
            objects: AtomicU64::new(0),
            started: AtomicU64::new(0),
            finished: AtomicU64::new(0),
            recorded: AtomicU64::new(0),
            full: AtomicU64::new(0),
            contended: AtomicU64::new(0),
            incomplete: AtomicU64::new(0),
            active: AtomicU32::new(0),
            maximum_active: AtomicU32::new(0),
        });
        let after = Snapshot::read(owner_tid, Endpoint::After);
        // SAFETY: Session owns this heap allocation until admission is closed
        // and all leases leave. Drop retains it if quiescence is unavailable.
        if !unsafe { PUBLISHED.install(&mut *state) } {
            return Err("Another native trace session is published".into());
        }
        self.published = true;
        self.header = Some(Header {
            pid: unsafe { GetCurrentProcessId() },
            process_created_filetime: a.value(),
            owner_tid,
            owner_created_filetime: owner_birth,
            qpc_frequency: frequency as u64,
            allocated_bytes: bytes,
            before,
            after,
        });
        self.state = Some(state);
        Ok(())
    }

    pub(crate) fn drain(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        if state.queue.pending() == 0 {
            return;
        }
        let Some(mut consumer) = state.queue.consumer() else {
            return;
        };
        let before = Snapshot::read(state.owner_tid, Endpoint::Before);
        let mut copied = 0;
        for _ in 0..DRAIN_BATCH {
            let Some(record) = consumer.pop() else {
                break;
            };
            if let Some(slot) = self.spans.get_mut(self.span_count) {
                *slot = record;
                self.span_count += 1;
                copied += 1;
            } else {
                self.archive_overflow += 1;
            }
        }
        let after = Snapshot::read(state.owner_tid, Endpoint::After);
        let record = Drain {
            before,
            after,
            copied,
            pending: state.queue.pending(),
            archived: self.span_count,
            full: state.full.load(Ordering::Relaxed),
            contended: state.contended.load(Ordering::Relaxed),
            archive_overflow: self.archive_overflow,
        };
        if let Some(slot) = self.drains.get_mut(self.drain_count) {
            *slot = record;
            self.drain_count += 1;
        } else {
            self.drain_overflow += 1;
        }
    }

    fn stop_admission(&mut self) {
        if self.published {
            if let Some(state) = self.state.as_ref() {
                // A callback may still have a shared state lease. Derive a
                // raw address without creating an overlapping &mut State.
                PUBLISHED.clear(std::ptr::from_ref(state.as_ref()).cast_mut());
            }
            self.published = false;
        }
    }

    pub(crate) fn finish_after_cleanup(&mut self) -> Result<(), String> {
        if self.state.is_none() {
            return Ok(());
        }
        self.stop_admission();
        let deadline = Instant::now() + Duration::from_millis(500);
        while !PUBLISHED.quiescent() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        // At most one ring's worth can remain after admission closes. Every
        // individual drain is bounded; no GUI dispatch or COM call is added.
        for _ in 0..=RING_CAPACITY / DRAIN_BATCH {
            self.drain();
        }
        let quiescent = PUBLISHED.quiescent();
        let write = self.write_dump(quiescent);
        if !quiescent && let Some(state) = self.state.take() {
            // An abnormal outstanding callback still owns its lease. Keeping
            // this bounded allocation is preferable to freeing underneath it;
            // the footer explicitly refuses completeness and normal success.
            let _ = Box::into_raw(state);
        }
        write.map_err(|e| e.to_string())?;
        if !quiescent {
            return Err("Native trace callbacks did not quiesce".into());
        }
        Ok(())
    }

    fn write_dump(&self, quiescent: bool) -> io::Result<()> {
        let path = self
            .path
            .as_ref()
            .ok_or_else(|| io::Error::other("trace path missing"))?;
        if fs::canonicalize(path.parent().unwrap_or(Path::new("")))?.as_path()
            != self
                .parent
                .as_deref()
                .ok_or_else(|| io::Error::other("trace parent missing"))?
        {
            return Err(io::Error::other("trace output parent changed"));
        }
        let state = self
            .state
            .as_ref()
            .ok_or_else(|| io::Error::other("trace state missing"))?;
        let header = self
            .header
            .as_ref()
            .ok_or_else(|| io::Error::other("trace header missing"))?;
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        let mut out = BufWriter::new(file);
        write!(
            out,
            "{{\"kind\":\"header\",\"schema\":\"{}\",\"pid\":{},\"process_created_filetime\":{},\"owner_tid\":{},\"owner_created_filetime\":{},\"qpc_frequency\":{},\"ring_capacity\":{},\"span_capacity\":{},\"drain_capacity\":{},\"record_bytes\":{},\"allocated_bytes\":{},\"preallocation_before\":",
            SCHEMA,
            header.pid,
            header.process_created_filetime,
            header.owner_tid,
            header.owner_created_filetime,
            header.qpc_frequency,
            RING_CAPACITY,
            SPAN_CAPACITY,
            DRAIN_CAPACITY,
            size_of::<Record>(),
            header.allocated_bytes
        )?;
        header.before.write(&mut out)?;
        write!(out, ",\"preallocation_after\":")?;
        header.after.write(&mut out)?;
        writeln!(out, "}}")?;
        for record in &self.spans[..self.span_count] {
            write!(
                out,
                "{{\"kind\":\"span\",\"id\":{},\"parent\":{},\"site\":{},\"object\":{},\"serial\":{},\"hwnd\":{},\"owner_tid\":{},\"tid\":{},\"thread_created_filetime\":{},\"identity_valid\":{},\"argument\":{},\"ref_before\":{},\"result\":{},\"aux\":{},\"completed\":{},\"active_begin\":{},\"active_end\":{},\"before\":",
                record.id,
                record.parent,
                record.site,
                record.context.object,
                record.context.serial,
                record.context.hwnd,
                record.context.owner_tid,
                record.tid,
                record.thread_created_filetime,
                record.identity_valid,
                record.context.argument,
                record.ref_before,
                record.result,
                record.aux,
                record.completed,
                record.active_begin,
                record.active_end
            )?;
            record.before.write(&mut out)?;
            write!(out, ",\"after\":")?;
            record.after.write(&mut out)?;
            writeln!(out, "}}")?;
        }
        for (index, record) in self.drains[..self.drain_count].iter().enumerate() {
            write!(
                out,
                "{{\"kind\":\"drain\",\"ordinal\":{},\"before\":",
                index + 1
            )?;
            record.before.write(&mut out)?;
            write!(out, ",\"after\":")?;
            record.after.write(&mut out)?;
            writeln!(
                out,
                ",\"copied\":{},\"queue_pending_after\":{},\"archive_records\":{},\"dropped_full\":{},\"dropped_contended\":{},\"archive_overflow\":{}}}",
                record.copied,
                record.pending,
                record.archived,
                record.full,
                record.contended,
                record.archive_overflow
            )?;
        }
        let started = state.started.load(Ordering::Relaxed);
        let finished = state.finished.load(Ordering::Relaxed);
        let recorded = state.recorded.load(Ordering::Relaxed);
        let full = state.full.load(Ordering::Relaxed);
        let contended = state.contended.load(Ordering::Relaxed);
        let incomplete = state.incomplete.load(Ordering::Relaxed);
        let active = state.active.load(Ordering::Relaxed);
        let acquirers = PUBLISHED.count();
        let pending = state.queue.pending();
        let complete = quiescent
            && started == finished
            && finished == recorded
            && recorded == self.span_count as u64
            && full == 0
            && contended == 0
            && self.archive_overflow == 0
            && self.drain_overflow == 0
            && incomplete == 0
            && active == 0
            && acquirers == 0
            && pending == 0;
        writeln!(
            out,
            "{{\"kind\":\"footer\",\"normal_shutdown\":{},\"complete\":{},\"spans_started\":{},\"spans_finished\":{},\"recorded_spans\":{},\"written_spans\":{},\"written_drains\":{},\"dropped_full\":{},\"dropped_contended\":{},\"archive_overflow\":{},\"drain_overflow\":{},\"incomplete_spans\":{},\"unfinished_spans\":{},\"global_acquirers\":{},\"queue_pending\":{},\"maximum_active_spans\":{},\"state_retained_for_active_callbacks\":{},\"dump_after_cleanup\":true,\"strict_t34_accepted\":false,\"root_cause_proven\":false,\"physical_acceptance\":false}}",
            quiescent,
            complete,
            started,
            finished,
            recorded,
            self.span_count,
            self.drain_count,
            full,
            contended,
            self.archive_overflow,
            self.drain_overflow,
            incomplete,
            active,
            acquirers,
            pending,
            state.maximum_active.load(Ordering::Relaxed),
            !quiescent
        )?;
        out.flush()?;
        out.get_ref().sync_all()?;
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop_admission();
        if !PUBLISHED.quiescent()
            && let Some(state) = self.state.take()
        {
            let _ = Box::into_raw(state);
        }
    }
}

#[cfg(test)]
mod tests;
