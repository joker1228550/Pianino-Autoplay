//! Native adapter: one dedicated message pump, one retained target/session,
//! bounded volatile scan events, and synchronous fresh-snapshot barriers.
//!
//! WH_KEYBOARD_LL is executed in this process, never injected into the game.
//! Microsoft documents silent removal on a hook timeout. The callback does
//! bounded work without locks or allocation; a delayed message pump is a
//! terminal continuity error. This is not a hardware/device attestation.
//! https://learn.microsoft.com/windows/win32/winmsg/lowlevelkeyboardproc
//! https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-kbdllhookstruct
use super::{
    CommandCursor, Fault, GapObservation, Stream, TerminalFault, commands, continuous, decode,
    packet_fresh,
};
use crate::acapella::{
    assist::{PhysicalEvent, PhysicalObserver, PhysicalSnapshot},
    input::{InputBackend, TargetIdentity, windows::WindowInput},
    live_input::Command,
    midi_only::MidiCommands,
    voice_key::PhysicalKey,
};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    ptr::{self, NonNull},
    rc::{Rc, Weak},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

type Handle = *mut c_void;
const REQUEST: u32 = 0x8000 + 0x51;
const WM_QUIT: u32 = 0x12;
const REQUEST_TIMEOUT: Duration = Duration::from_millis(50);

#[repr(C)]
struct Keyboard {
    vk: u32,
    scan: u32,
    flags: u32,
    time: u32,
    extra: usize,
}
#[repr(C)]
#[derive(Default)]
struct Message {
    window: Handle,
    message: u32,
    wp: usize,
    lp: isize,
    time: u32,
    x: i32,
    y: i32,
    private: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SetWindowsHookExW(
        kind: i32,
        callback: extern "system" fn(i32, usize, isize) -> isize,
        module: Handle,
        thread: u32,
    ) -> Handle;
    fn UnhookWindowsHookEx(hook: Handle) -> i32;
    fn CallNextHookEx(hook: Handle, code: i32, wp: usize, lp: isize) -> isize;
    fn SetWinEventHook(
        first: u32,
        last: u32,
        module: Handle,
        callback: extern "system" fn(Handle, u32, Handle, i32, i32, u32, u32),
        process: u32,
        thread: u32,
        flags: u32,
    ) -> Handle;
    fn UnhookWinEvent(hook: Handle) -> i32;
    fn PeekMessageW(
        message: *mut Message,
        window: Handle,
        first: u32,
        last: u32,
        remove: u32,
    ) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn PostThreadMessageW(thread: u32, message: u32, wp: usize, lp: isize) -> i32;
    fn MsgWaitForMultipleObjectsEx(
        count: u32,
        handles: *const Handle,
        timeout: u32,
        mask: u32,
        flags: u32,
    ) -> u32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryPerformanceCounter(value: *mut i64) -> i32;
    fn QueryPerformanceFrequency(value: *mut i64) -> i32;
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn GetCurrentThreadId() -> u32;
    fn GetTickCount64() -> u64;
}

#[derive(Clone, Copy)]
struct Clock {
    origin: i64,
    frequency: i64,
}
impl Clock {
    fn new() -> Result<Self, Fault> {
        let (mut origin, mut frequency) = (0, 0);
        // SAFETY: initialized, live scalar output pointers.
        if unsafe { QueryPerformanceFrequency(&mut frequency) } == 0
            || frequency <= 0
            || unsafe { QueryPerformanceCounter(&mut origin) } == 0
            || origin < 0
        {
            return Err(Fault::Clock);
        }
        Ok(Self { origin, frequency })
    }
    fn now(self) -> Result<u64, Fault> {
        let mut counter = 0;
        // SAFETY: initialized, live scalar output pointer.
        if unsafe { QueryPerformanceCounter(&mut counter) } == 0 || counter < self.origin {
            return Err(Fault::Clock);
        }
        u64::try_from((counter - self.origin) as u128 * 1_000_000_000 / self.frequency as u128)
            .map_err(|_| Fault::Clock)
    }
}

struct Local {
    target: WindowInput,
    stream: RefCell<Stream>,
    clock: Clock,
    reentrant: Cell<bool>,
}
impl Local {
    fn fail(&self, fault: Fault) {
        if let Ok(mut stream) = self.stream.try_borrow_mut() {
            stream.fail(fault);
        } else {
            self.reentrant.set(true);
        }
    }
    fn snapshot(&self) -> Result<PhysicalSnapshot, Fault> {
        if self.reentrant.get() {
            self.fail(Fault::Reentrant);
        }
        if !self.target.target_current() {
            self.fail(Fault::Focus);
        }
        let at = self.clock.now()?;
        self.stream
            .try_borrow_mut()
            .map_err(|_| Fault::Reentrant)?
            .snapshot(at)
    }
}

thread_local! {
    static LOCAL: RefCell<Weak<Local>> = const { RefCell::new(Weak::new()) };
}

extern "system" fn keyboard(code: i32, wp: usize, lp: isize) -> isize {
    if code == 0 && lp != 0 {
        LOCAL.with(|slot| {
            let Some(local) = slot.borrow().upgrade() else {
                return;
            };
            if !local.target.target_current() {
                local.fail(Fault::Focus);
                return;
            }
            // SAFETY: for HC_ACTION Windows supplies a KBDLLHOOKSTRUCT
            // valid only during this synchronous callback. Never retain it.
            let packet = unsafe { &*(lp as *const Keyboard) };
            // Message age bounds queueing before our QPC receipt timestamp.
            // GetTickCount's low DWORD uses the same wrapping millisecond
            // scale as this documented message timestamp.
            let sampled_tick_ms = unsafe { GetTickCount64() } as u32;
            if let Err(fault) = packet_fresh(sampled_tick_ms, packet.time) {
                local.fail(fault);
                return;
            }
            let event = decode(wp, packet.scan, packet.flags);
            let at = local.clock.now();
            let Ok(mut stream) = local.stream.try_borrow_mut() else {
                local.reentrant.set(true);
                return;
            };
            match (event, at) {
                (Ok((key, edge, origin)), Ok(at)) => stream.record(at, key, edge, origin),
                (Err(fault), _) | (_, Err(fault)) => stream.fail(fault),
            }
        });
    }
    // SAFETY: the hook never consumes a key, including negative hook codes.
    unsafe { CallNextHookEx(ptr::null_mut(), code, wp, lp) }
}

extern "system" fn foreground(
    _hook: Handle,
    event: u32,
    window: Handle,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if event == 3 {
        LOCAL.with(|slot| {
            if let Some(local) = slot.borrow().upgrade()
                && window as isize != local.target.window_id()
            {
                // Observe the transition, not just the final foreground.
                // A leave/return between two snapshots is still terminal.
                local.fail(Fault::Focus);
            }
        });
    }
}

struct Hooks {
    keyboard: Option<NonNull<c_void>>,
    foreground: Option<NonNull<c_void>>,
}
impl Hooks {
    fn install() -> Result<Self, Fault> {
        let mut result = Self {
            keyboard: None,
            foreground: None,
        };
        // SAFETY: callback addresses remain in this executable for the
        // lifetime of the dedicated thread. WH_KEYBOARD_LL runs here, not
        // in another process; EVENT_SYSTEM_FOREGROUND is OUTOFCONTEXT.
        result.keyboard = NonNull::new(unsafe {
            SetWindowsHookExW(13, keyboard, GetModuleHandleW(ptr::null()), 0)
        });
        if result.keyboard.is_none() {
            return Err(Fault::Native);
        }
        result.foreground =
            NonNull::new(unsafe { SetWinEventHook(3, 3, ptr::null_mut(), foreground, 0, 0, 0) });
        if result.foreground.is_none() {
            return Err(Fault::Native);
        }
        Ok(result)
    }
    fn close(&mut self) -> Result<(), Fault> {
        let mut clean = true;
        // SAFETY: this thread removes only handles it received, once each.
        if let Some(hook) = self.keyboard.take() {
            clean &= unsafe { UnhookWindowsHookEx(hook.as_ptr()) } != 0;
        }
        if let Some(hook) = self.foreground.take() {
            clean &= unsafe { UnhookWinEvent(hook.as_ptr()) } != 0;
        }
        if clean { Ok(()) } else { Err(Fault::Cleanup) }
    }
}
impl Drop for Hooks {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[derive(Clone, Copy)]
enum Read {
    Current,
    Music,
    Commands,
}

struct Mail {
    request: Option<Read>,
    response: Option<Result<PhysicalSnapshot, Fault>>,
    events: Vec<PhysicalEvent>,
    command_events: Vec<commands::Event>,
    command_boundary: Option<commands::Boundary>,
}
struct Shared {
    mail: Mutex<Mail>,
    changed: Condvar,
    stopped: AtomicBool,
    terminal: Mutex<TerminalFault>,
    // First failure actually returned by a read, kept apart from worker
    // termination. A Gap can be followed by a completely clean hook join.
    observed: Mutex<TerminalFault>,
}
impl Shared {
    fn reason(&self, fallback: Fault) -> Fault {
        self.terminal
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .reason(fallback)
    }
}
struct Inner {
    // This original retained process is alive before the worker captures
    // the same HWND/TID/PID, and until after its thread has been joined.
    target: WindowInput,
    clock: Clock,
    thread_id: u32,
    shared: Arc<Shared>,
    join: RefCell<Option<JoinHandle<Result<(), Fault>>>>,
    cleanup: Cell<Option<Result<(), Fault>>>,
}
impl Inner {
    fn close(&self) -> Result<(), Fault> {
        if let Some(result) = self.cleanup.get() {
            return result;
        }
        self.shared.stopped.store(true, Ordering::Release);
        // SAFETY: wake only our known thread; it also checks the flag on
        // its bounded wait if posting fails during concurrent final exit.
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
        self.shared.changed.notify_all();
        let result = self
            .join
            .borrow_mut()
            .take()
            .map_or(Ok(()), |join| join.join().unwrap_or(Err(Fault::Cleanup)));
        let mut terminal = self
            .shared
            .terminal
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Err(fault) = result {
            terminal.record(fault);
        }
        let result = terminal.cleanup(result);
        self.cleanup.set(Some(result));
        result
    }
}
impl Drop for Inner {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// Cloneable session capability, deliberately !Send/!Sync like Owner and
/// WindowInput. Its dedicated native thread never executes owner code.
#[derive(Clone)]
pub struct WindowsObserver(Rc<Inner>);
impl WindowsObserver {
    /// Call only once the selected retained target is foreground and the
    /// coordinator has required release of its configured command keys.
    /// A focus leave/return after this point permanently faults this object.
    pub fn start(session: u64, target: WindowInput) -> Result<Self, String> {
        Self::launch(session, target, None)
    }

    /// Enable an independent bounded reader for the exact configured keys.
    /// After both release checks call begin_commands once to admit its cursor.
    pub fn start_with_commands(
        session: u64,
        target: WindowInput,
        commands: MidiCommands,
    ) -> Result<Self, String> {
        let scope = commands::Scope::new(commands).map_err(|fault| fault.message())?;
        Self::launch(session, target, Some(scope))
    }

    fn launch(
        session: u64,
        target: WindowInput,
        commands: Option<commands::Scope>,
    ) -> Result<Self, String> {
        if session == 0 || !target.target_current() {
            return Err(Fault::Focus.message().into());
        }
        let identity = target.target_identity().ok_or(Fault::Focus.message())?;
        let clock = Clock::new().map_err(|fault| fault.message())?;
        let shared = Arc::new(Shared {
            mail: Mutex::new(Mail {
                request: None,
                response: None,
                events: Vec::with_capacity(super::super::MAX_INPUT_EVENTS),
                command_events: Vec::with_capacity(if commands.is_some() {
                    super::super::MAX_INPUT_EVENTS
                } else {
                    0
                }),
                command_boundary: None,
            }),
            changed: Condvar::new(),
            stopped: AtomicBool::new(false),
            terminal: Mutex::new(TerminalFault::default()),
            observed: Mutex::new(TerminalFault::default()),
        });
        let window = target.window_id();
        let thread_shared = Arc::clone(&shared);
        let (ready, received) = mpsc::sync_channel(1);
        let join = thread::Builder::new()
            .name("pianino-assist-observer".into())
            .spawn(move || {
                let result = run(
                    session,
                    window,
                    identity,
                    commands,
                    clock,
                    &thread_shared,
                    &ready,
                );
                // Ensure a failed setup cannot leave the caller waiting for
                // an unbounded interval; a second send is never blocking.
                if let Err(fault) = result {
                    thread_shared
                        .terminal
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .record(fault);
                    let _ = ready.try_send(Err(fault));
                }
                thread_shared.stopped.store(true, Ordering::Release);
                thread_shared.changed.notify_all();
                result
            })
            .map_err(|_| Fault::Native.message())?;
        match received.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(thread_id)) => Ok(Self(Rc::new(Inner {
                target,
                clock,
                thread_id,
                shared,
                join: RefCell::new(Some(join)),
                cleanup: Cell::new(None),
            }))),
            result => {
                shared.stopped.store(true, Ordering::Release);
                let _ = join.join();
                Err(shared
                    .reason(match result {
                        Ok(Err(fault)) => fault,
                        _ => Fault::Timeout,
                    })
                    .message()
                    .into())
            }
        }
    }

    /// Same QPC-derived nanosecond epoch used for every physical event and
    /// snapshot. An unavailable clock returns 0, which the owner rejects
    /// as a backwards/gapped clock; snapshot requests also report the error.
    pub fn now_ns(&self) -> u64 {
        self.0.clock.now().unwrap_or(0)
    }

    /// Idempotently stop observation, remove both hooks and join the worker.
    /// All clones become closed. Drop is a fallback, not a cleanup receipt.
    pub fn shutdown(&self) -> Result<(), String> {
        self.0.close().map_err(|fault| fault.message().into())
    }

    /// Read only the first failure returned to this observer's owner. Never
    /// poll Windows, retry a read, or reclassify its independent cleanup.
    pub fn gap_observation(&self) -> Option<GapObservation> {
        self.0
            .shared
            .observed
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .gap()
    }

    /// Drop only the pre-admission transport prefix. Musical capture is
    /// unaffected. A new cursor has no synthetic first-sample key edges.
    pub fn begin_commands(&self) -> Result<CommandCursor, String> {
        self.read(Read::Commands, |mail, snapshot| {
            let boundary = mail.command_boundary.ok_or(Fault::Unsupported.message())?;
            CommandCursor::admit(snapshot, boundary)
        })?
    }

    /// Consume transport edges through a fresh snapshot. The cursor verifies
    /// the complete batch before yielding Stop, Pause, Start or no command.
    pub fn command(&self, cursor: &mut CommandCursor) -> Result<Option<Command>, String> {
        self.read(Read::Commands, |mail, snapshot| {
            let boundary = mail.command_boundary.ok_or(Fault::Unsupported.message())?;
            cursor.reduce(snapshot, boundary, &mail.command_events, self.now_ns())
        })?
    }

    fn read<T>(
        &self,
        read: Read,
        answer: impl FnOnce(&Mail, PhysicalSnapshot) -> T,
    ) -> Result<T, String> {
        let shared = &self.0.shared;
        let fail = |fault: Fault| -> String {
            shared
                .observed
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .record(fault);
            fault.message().into()
        };
        if shared.stopped.load(Ordering::Acquire) {
            return Err(fail(shared.reason(Fault::Closed)));
        }
        if !self.0.target.target_current() {
            shared.stopped.store(true, Ordering::Release);
            return Err(fail(Fault::Focus));
        }
        let mut mail = shared.mail.lock().map_err(|_| fail(Fault::Reentrant))?;
        if mail.request.is_some() || mail.response.is_some() {
            shared.stopped.store(true, Ordering::Release);
            return Err(fail(Fault::Reentrant));
        }
        mail.request = Some(read);
        mail.events.clear();
        mail.command_events.clear();
        mail.command_boundary = None;
        // SAFETY: this private message carries no external pointer and only
        // wakes the already initialized, retained observer thread's mailbox.
        if unsafe { PostThreadMessageW(self.0.thread_id, REQUEST, 0, 0) } == 0 {
            shared.stopped.store(true, Ordering::Release);
            return Err(fail(shared.reason(Fault::Closed)));
        }
        let (mut mail, _timeout) = shared
            .changed
            .wait_timeout_while(mail, REQUEST_TIMEOUT, |mail| {
                mail.response.is_none() && !shared.stopped.load(Ordering::Acquire)
            })
            .map_err(|_| fail(Fault::Reentrant))?;
        let Some(result) = mail.response.take() else {
            shared.stopped.store(true, Ordering::Release);
            return Err(fail(shared.reason(Fault::Timeout)));
        };
        let snapshot = result.map_err(fail)?;
        let answer = answer(&mail, snapshot);
        mail.events.clear();
        mail.command_events.clear();
        mail.command_boundary = None;
        Ok(answer)
    }
}
impl PhysicalObserver for WindowsObserver {
    fn capture(&self, events: &mut Vec<PhysicalEvent>) -> Result<PhysicalSnapshot, String> {
        events.clear();
        self.read(Read::Music, |mail, snapshot| {
            events.extend_from_slice(&mail.events);
            snapshot
        })
    }
    fn current(&self) -> Result<PhysicalSnapshot, String> {
        self.read(Read::Current, |_, snapshot| snapshot)
    }
}

fn pump(local: &Local, shared: &Shared) -> Result<bool, Fault> {
    let mut message = Message::default();
    for _ in 0..512 {
        if shared.stopped.load(Ordering::Acquire) {
            return Ok(false);
        }
        // SAFETY: live initialized MSG output; this dedicated thread owns
        // no Studio windows. This also dispatches sent hook notifications.
        if unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, 1) } == 0 {
            return Ok(true);
        }
        if message.message == WM_QUIT {
            return Ok(false);
        }
        if message.message != REQUEST {
            // SAFETY: only messages dequeued from this dedicated thread.
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    local.fail(Fault::Overflow);
    Err(Fault::Overflow)
}

fn answer(local: &Local, shared: &Shared) -> Result<(), Fault> {
    let request = shared
        .mail
        .lock()
        .map_err(|_| Fault::Reentrant)?
        .request
        .take();
    let Some(read) = request else {
        return Ok(());
    };
    let mut snapshot = local.snapshot();
    let mut mail = shared.mail.lock().map_err(|_| Fault::Reentrant)?;
    if snapshot.is_ok() {
        match read {
            Read::Current => {}
            Read::Music => local
                .stream
                .try_borrow_mut()
                .map_err(|_| Fault::Reentrant)?
                .drain(&mut mail.events),
            Read::Commands => {
                match local
                    .stream
                    .try_borrow_mut()
                    .map_err(|_| Fault::Reentrant)?
                    .drain_commands(&mut mail.command_events)
                {
                    Ok(boundary) => mail.command_boundary = Some(boundary),
                    Err(fault) => snapshot = Err(fault),
                }
            }
        }
    }
    mail.response = Some(snapshot);
    shared.changed.notify_all();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run(
    session: u64,
    window: isize,
    identity: TargetIdentity,
    commands: Option<commands::Scope>,
    clock: Clock,
    shared: &Shared,
    ready: &mpsc::SyncSender<Result<u32, Fault>>,
) -> Result<(), Fault> {
    // The caller keeps its original process handle alive throughout this
    // new thread. Capturing the exact HWND and checking the entire identity
    // cannot switch to a same-title or rediscovered replacement process.
    let target = WindowInput::capture(window).map_err(|_| Fault::Focus)?;
    if target.target_identity() != Some(identity) {
        return Err(Fault::Focus);
    }
    let mut stream = Stream::new(session, identity)?;
    stream.commands = commands.map(commands::Queue::new);
    let local = Rc::new(Local {
        target,
        stream: RefCell::new(stream),
        clock,
        reentrant: Cell::new(false),
    });
    LOCAL.with(|slot| *slot.borrow_mut() = Rc::downgrade(&local));
    let mut message = Message::default();
    // SAFETY: establish this thread's queue before sending its ID to caller.
    unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, 0) };
    let mut hooks = Hooks::install()?;
    let result = (|| {
        // Logical state is a conservative admission veto, never a physical
        // event or a held-state seed. Anything already down must be released
        // before a new observer can be admitted. Transport keys are also
        // checked by the coordinator before calling start.
        for key in (2..=53)
            .filter(|&key| matches!(key, 2..=13 | 16..=27 | 30..=41 | 43..=53))
            .chain([0x1d, 0x2a, 0x36, 0x38, 0xe01d, 0xe038, 0xe05b, 0xe05c])
        {
            if local
                .target
                .already_down(PhysicalKey(key))
                .map_err(|_| Fault::Focus)?
            {
                return Err(Fault::Baseline);
            }
        }
        if !pump(&local, shared)? {
            return Err(Fault::Closed);
        }
        if local.snapshot()?.held.reserved() {
            return Err(Fault::Baseline);
        }
        // SAFETY: native ID of this executing dedicated thread.
        ready
            .send(Ok(unsafe { GetCurrentThreadId() }))
            .map_err(|_| Fault::Closed)?;
        let mut last = clock.now()?;
        while !shared.stopped.load(Ordering::Acquire) {
            let now = clock.now()?;
            if let Err(fault) = continuous(last, now) {
                local.fail(fault);
            }
            last = now;
            if !pump(&local, shared)? {
                break;
            }
            if !local.target.target_current() {
                local.fail(Fault::Focus);
            }
            answer(&local, shared)?;
            // SAFETY: zero handles; bounded wait for this thread's queue.
            // MWMO_INPUTAVAILABLE wakes for already queued notifications.
            let waited = unsafe { MsgWaitForMultipleObjectsEx(0, ptr::null(), 8, 0x04ff, 4) };
            if waited == u32::MAX {
                return Err(Fault::Native);
            }
        }
        Ok(())
    })();
    let cleanup = hooks.close();
    LOCAL.with(|slot| *slot.borrow_mut() = Weak::new());
    result.and(cleanup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn keyboard_and_message_match_native_sdk_layout() {
        let wide = size_of::<usize>() == 8;
        assert_eq!(size_of::<Keyboard>(), if wide { 24 } else { 20 });
        assert_eq!(offset_of!(Keyboard, extra), 16);
        assert_eq!(size_of::<Message>(), if wide { 48 } else { 32 });
        assert_eq!(offset_of!(Message, wp), if wide { 16 } else { 8 });
    }

    #[test]
    fn observer_clock_uses_one_monotonic_epoch() {
        let clock = Clock::new().unwrap();
        let copy = clock;
        let a = clock.now().unwrap();
        let b = copy.now().unwrap();
        assert!(b >= a);
        assert!(b - a < 1_000_000_000);
    }
}
