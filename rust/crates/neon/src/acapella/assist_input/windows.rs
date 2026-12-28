//! Passive WH_KEYBOARD_LL capture for one explicitly selected game session.
//! The callback runs on this module's message-loop thread, never in the game.
//! It neither suppresses input nor emits it. It reads no text, stores no key
//! history and publishes only the selected foreground piano/Shift positions.
//!
//! Microsoft contracts used here:
//! https://learn.microsoft.com/windows/win32/api/winuser/ns-winuser-kbdllhookstruct
//! https://learn.microsoft.com/windows/win32/winmsg/lowlevelkeyboardproc
//! https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-msgwaitformultipleobjectsex
//! https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwineventhook
//! https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-createeventw
//! https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-setevent
//! A timed-out low-level hook may be silently removed by Windows. A running
//! thread is not proof of hardware observation. This source does not claim
//! that unobserved physical input or its device can be reconstructed.
//! After revocation, no human edges are published. If the program gate still
//! has possible holds, at most two seconds of scoped observation remain for
//! guarded cleanup; Drop immediately ends this observation even without ACKs.

use super::{CapturedEdge, InputError, Token, Watermark, capture};
use crate::acapella::{
    input::{
        InputBackend,
        game_accepted::GameAccepted,
        windows::{RetainedTarget, Selection, WindowInput, game_writer::GameWriter},
    },
    voice_key::PhysicalKey,
};
use pianino_assist::majestic::Layout;
use std::{
    cell::RefCell,
    ffi::c_void,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    panic::{AssertUnwindSafe, catch_unwind},
    ptr,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

type Handle = *mut c_void;
type HookProc = extern "system" fn(i32, usize, isize) -> isize;
type EventProc = extern "system" fn(Handle, u32, Handle, i32, i32, u32, u32);

#[repr(C)]
#[derive(Clone, Copy)]
struct KeyboardEvent {
    vk: u32,
    scan: u32,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Default)]
struct Message {
    hwnd: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    point: [i32; 2],
    private: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SetWindowsHookExW(kind: i32, callback: HookProc, module: Handle, thread: u32) -> Handle;
    fn UnhookWindowsHookEx(hook: Handle) -> i32;
    fn CallNextHookEx(hook: Handle, code: i32, wparam: usize, lparam: isize) -> isize;
    fn SetWinEventHook(
        first: u32,
        last: u32,
        module: Handle,
        callback: EventProc,
        process: u32,
        thread: u32,
        flags: u32,
    ) -> Handle;
    fn UnhookWinEvent(hook: Handle) -> i32;
    fn PeekMessageW(message: *mut Message, hwnd: Handle, first: u32, last: u32, remove: u32)
    -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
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
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn CreateEventW(
        attributes: *const c_void,
        manual: i32,
        initial: i32,
        name: *const u16,
    ) -> Handle;
    fn SetEvent(event: Handle) -> i32;
}

/// A private coalesced wake, retained by both the consumer and observer.
/// It requests a new producer fence without supplying a time or an edge.
/// The handle stays alive until no message-loop wait can still refer to it.
struct Wake {
    event: OwnedHandle,
    #[cfg(test)]
    observed: std::sync::atomic::AtomicU64,
}

impl Wake {
    fn new() -> Result<Self, InputError> {
        // SAFETY: unnamed, initially nonsignalled auto-reset event. Null
        // security attributes make this handle non-inheritable.
        let event = unsafe { CreateEventW(ptr::null(), 0, 0, ptr::null()) };
        if event.is_null() {
            return Err(InputError::ObserverUnavailable);
        }
        Ok(Self {
            // SAFETY: this successful CreateEventW result is transferred
            // exactly once; OwnedHandle closes it after the last Arc drops.
            event: unsafe { OwnedHandle::from_raw_handle(event) },
            #[cfg(test)]
            observed: std::sync::atomic::AtomicU64::new(0),
        })
    }

    fn notify(&self) -> Result<(), InputError> {
        // SAFETY: the owned event remains live throughout this call. An
        // already signalled auto-reset event coalesces repeated requests.
        if unsafe { SetEvent(self.event.as_raw_handle()) } == 0 {
            Err(InputError::ObserverUnavailable)
        } else {
            Ok(())
        }
    }
}

struct Context {
    producer: capture::Producer,
    target: WindowInput,
    origin: Instant,
    ready: bool,
}

thread_local! {
    static CONTEXT: RefCell<Option<Context>> = const { RefCell::new(None) };
    static SHARED: RefCell<Option<Arc<capture::Shared>>> = const { RefCell::new(None) };
}

#[cfg(test)]
static HOOK_THREAD_STARTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn fail(error: InputError) {
    SHARED.with(|state| {
        if let Ok(state) = state.try_borrow()
            && let Some(state) = state.as_ref()
        {
            state.close(error);
        }
    });
}

fn elapsed(origin: Instant) -> Result<u64, InputError> {
    let duration = Instant::now()
        .checked_duration_since(origin)
        .ok_or(InputError::ClockReversed)?;
    u64::try_from(duration.as_nanos()).map_err(|_| InputError::ClockReversed)
}

extern "system" fn foreground_changed(
    _: Handle,
    event: u32,
    window: Handle,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if event != 3 {
        return;
    }
    let result = catch_unwind(AssertUnwindSafe(|| {
        CONTEXT.with(|context| {
            let Ok(context) = context.try_borrow() else {
                fail(InputError::ObserverUnavailable);
                return;
            };
            if let Some(context) = context.as_ref()
                && window as isize != context.target.window_id()
            {
                // The event's HWND matters even if focus has already returned.
                // Retain only the terminal fact, never another window's identity.
                context.producer.revoke_capture(InputError::FocusLost);
            }
        })
    }));
    if result.is_err() {
        fail(InputError::ObserverUnavailable);
    }
}

extern "system" fn observe(code: i32, wparam: usize, lparam: isize) -> isize {
    if code == 0 && matches!(wparam, 0x100 | 0x101 | 0x104 | 0x105) && lparam != 0 {
        let result = catch_unwind(AssertUnwindSafe(|| {
            CONTEXT.with(|context| {
                let Ok(mut context) = context.try_borrow_mut() else {
                    fail(InputError::ObserverUnavailable);
                    return;
                };
                let Some(context) = context.as_mut() else {
                    return;
                };
                // Do not retain even a scoped event from a different window.
                // target_current checks the retained process and HWND/TID/PID.
                if !context.target.target_current() {
                    context.producer.revoke_capture(InputError::FocusLost);
                    return;
                }
                if !context.ready {
                    return;
                }
                // SAFETY: HC_ACTION keyboard messages provide a KBDLLHOOKSTRUCT
                // valid for this callback. Copy it; retain no foreign pointer.
                let event = unsafe { ptr::read(lparam as *const KeyboardEvent) };
                if event.flags & 0x12 != 0 {
                    #[cfg(test)]
                    if event.scan < capture::SLOTS as u32
                        && context.producer.scope().mask & (1 << event.scan) != 0
                    {
                        context
                            .producer
                            .shared
                            .observed_injected
                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    return;
                }
                let at_ns = match elapsed(context.origin) {
                    Ok(at_ns) => at_ns,
                    Err(error) => {
                        context.producer.shared.close(error);
                        return;
                    }
                };
                context.producer.observe(
                    capture::RawEdge {
                        code: event.scan,
                        flags: event.flags,
                        command_modifier: matches!(
                            event.vk,
                            0x11 | 0x12 | 0xa2..=0xa5 | 0x5b | 0x5c
                        ),
                        down: matches!(wparam, 0x100 | 0x104),
                        at_ns,
                    },
                    true,
                );
            });
        }));
        if result.is_err() {
            fail(InputError::ObserverUnavailable);
        }
    }
    // SAFETY: a passive observer always forwards the original message,
    // including negative nCode. No key is swallowed or replayed.
    unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) }
}

struct Hook(Handle);
struct ForegroundHook(Handle);

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: this message-loop thread owns exactly this installed hook.
        // Its callback and TLS remain valid until after unhook and thread exit.
        if unsafe { UnhookWindowsHookEx(self.0) } == 0 {
            fail(InputError::ObserverUnavailable);
        }
    }
}

impl Drop for ForegroundHook {
    fn drop(&mut self) {
        // SAFETY: WinEvent must be unregistered on its installing thread.
        if unsafe { UnhookWinEvent(self.0) } == 0 {
            fail(InputError::ObserverUnavailable);
        }
    }
}

fn run(
    factory: impl FnOnce() -> Result<WindowInput, String>,
    producer: capture::Producer,
    origin: Instant,
    ready: mpsc::SyncSender<Result<(), InputError>>,
    wake: Arc<Wake>,
) -> Result<(), InputError> {
    #[cfg(test)]
    HOOK_THREAD_STARTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    producer.shared.status()?;
    let target = factory().map_err(|_| InputError::ObserverUnavailable)?;
    if !target.target_current() {
        return Err(InputError::FocusLost);
    }
    let shared = Arc::clone(&producer.shared);
    SHARED.with(|slot| *slot.borrow_mut() = Some(Arc::clone(&shared)));
    CONTEXT.with(|slot| {
        *slot.borrow_mut() = Some(Context {
            producer,
            target,
            origin,
            ready: false,
        })
    });
    let result = (|| {
        let mut message = Message::default();
        // SAFETY: create and service this thread's own message queue. The
        // low-level hook is called back on the installing thread.
        unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, 0) };
        // SAFETY: only EVENT_SYSTEM_FOREGROUND, out of context, on this
        // thread. Do not skip our process: returning to Studio also revokes
        // this source. No accessibility objects or window titles are read.
        let foreground =
            unsafe { SetWinEventHook(3, 3, ptr::null_mut(), foreground_changed, 0, 0, 0) };
        if foreground.is_null() {
            return Err(InputError::ObserverUnavailable);
        }
        let _foreground = ForegroundHook(foreground);
        // SAFETY: WH_KEYBOARD_LL uses the process callback on this thread;
        // no DLL or code is installed into the selected game's process.
        let hook = unsafe { SetWindowsHookExW(13, observe, GetModuleHandleW(ptr::null()), 0) };
        if hook.is_null() {
            return Err(InputError::ObserverUnavailable);
        }
        let _hook = Hook(hook);
        shared.status()?;
        CONTEXT.with(|slot| {
            let mut slot = slot.borrow_mut();
            let context = slot.as_mut().ok_or(InputError::ObserverUnavailable)?;
            let mut initial = 0u64;
            let mut command_held = false;
            // Initial Ctrl/Alt/Win context cannot be authenticated. Refuse the
            // epoch conservatively; a later release never creates a score.
            for code in [0x1d, 0xe01d, 0x38, 0xe038, 0xe05b, 0xe05c] {
                command_held |= context
                    .target
                    .already_down(PhysicalKey(code))
                    .map_err(|_| InputError::ObserverUnavailable)?;
            }
            // Only initial logical holds are sampled. They are quarantined,
            // never advertised as physical attacks or used to infer origin.
            for code in 0..capture::SLOTS {
                if context.producer.scope().mask & (1 << code) != 0 {
                    if !context.target.target_current() {
                        return Err(InputError::FocusLost);
                    }
                    if context
                        .target
                        .already_down(PhysicalKey(code as u16))
                        .map_err(|_| InputError::ObserverUnavailable)?
                    {
                        initial |= 1 << code;
                    }
                }
            }
            if !context.target.target_current() {
                return Err(InputError::FocusLost);
            }
            context
                .producer
                .seed(initial, command_held, elapsed(origin)?)?;
            context.ready = true;
            Ok(())
        })?;
        ready.try_send(Ok(())).map_err(|_| InputError::Stopped)?;
        let mut cleanup_since = None;
        loop {
            if shared.shutdown.load(std::sync::atomic::Ordering::Acquire) {
                return Err(shared.status().err().unwrap_or(InputError::Stopped));
            }
            if let Err(error) = shared.status() {
                let since = cleanup_since.get_or_insert_with(Instant::now);
                let pending = CONTEXT.with(|slot| {
                    slot.borrow().as_ref().is_some_and(|context| {
                        context.producer.cleanup_pending() && context.target.target_current()
                    })
                });
                if !pending || since.elapsed() >= Duration::from_secs(2) {
                    return Err(error);
                }
            }
            // SAFETY: no external windows belong to this observer thread.
            // PeekMessage dispatches pending low-level callbacks; Dispatch is
            // only for messages in this thread's own queue.
            while unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, 1) } != 0 {
                if message.message == 0x12 {
                    return Err(InputError::Stopped);
                }
                unsafe { DispatchMessageW(&message) };
            }
            CONTEXT.with(|slot| {
                let mut slot = slot.borrow_mut();
                let context = slot.as_mut().ok_or(InputError::ObserverUnavailable)?;
                if !context.target.target_current() {
                    context.producer.revoke_capture(InputError::FocusLost);
                    return Err(InputError::FocusLost);
                }
                context.producer.fence_or_cleanup(elapsed(origin)?)?;
                Ok(())
            })?;
            // SAFETY: this Arc owns the event throughout the wait. Consumer
            // polls may wake the producer, but only the next loop's actual
            // pump and target check can publish a new timestamp. The same
            // five-ms fallback still checks focus/Stop without a consumer.
            let event = wake.event.as_raw_handle();
            let wait = unsafe { MsgWaitForMultipleObjectsEx(1, &event, 5, 0x04ff, 0x0004) };
            if !matches!(wait, 0 | 1 | 258) {
                return Err(InputError::ObserverUnavailable);
            }
            #[cfg(test)]
            if wait == 0 {
                wake.observed
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
    })();
    shared.close(
        result
            .as_ref()
            .err()
            .copied()
            .unwrap_or(InputError::Stopped),
    );
    CONTEXT.with(|slot| *slot.borrow_mut() = None);
    SHARED.with(|slot| *slot.borrow_mut() = None);
    result
}

/// A future Game Assist worker opens this only for its selected foreground
/// target, before program notes start. Reading or creating this source does
/// not start playback, audio, or SendInput. Polling Chords uses another route.
pub struct Source {
    inbox: capture::Inbox,
    target: WindowInput,
    origin: Instant,
    worker: Option<JoinHandle<()>>,
    wake: Arc<Wake>,
}

impl Source {
    pub fn start(
        selection: &Selection,
        mapping: &Layout,
        session: u64,
        origin: Instant,
    ) -> Result<Self, InputError> {
        let target =
            WindowInput::selected(selection).map_err(|_| InputError::ObserverUnavailable)?;
        Self::start_retained(&target, mapping, session, origin)
    }

    /// Observe the exact process capability already held by the caller.
    /// The reader retains a local clone; the hook thread adopts its own
    /// duplicate. No numeric PID is reopened and no raw retarget is accepted.
    pub fn start_retained(
        target: &WindowInput,
        mapping: &Layout,
        session: u64,
        origin: Instant,
    ) -> Result<Self, InputError> {
        if !target.target_current() {
            return Err(InputError::FocusLost);
        }
        let hook_target = target
            .duplicate_for_thread()
            .map_err(|_| InputError::ObserverUnavailable)?;
        Self::start_with(target.clone(), hook_target, mapping, session, origin)
    }

    fn start_with(
        target: WindowInput,
        hook_target: RetainedTarget,
        mapping: &Layout,
        session: u64,
        origin: Instant,
    ) -> Result<Self, InputError> {
        if !hook_target.matches(&target) {
            return Err(InputError::InvalidSession);
        }
        if !target.target_current() {
            return Err(InputError::FocusLost);
        }
        elapsed(origin)?;
        let (producer, inbox) = capture::open(mapping, session)?;
        let shared = Arc::clone(&inbox.shared);
        let worker_shared = Arc::clone(&shared);
        let wake = Arc::new(Wake::new()?);
        let worker_wake = Arc::clone(&wake);
        let (ready, receive) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("game-assist-input".into())
            .spawn(move || {
                let startup_result = ready.clone();
                let result = catch_unwind(AssertUnwindSafe(|| {
                    run(
                        move || hook_target.into_window(),
                        producer,
                        origin,
                        ready,
                        worker_wake,
                    )
                }));
                let error = match result {
                    Ok(Err(error)) => error,
                    _ => InputError::ObserverUnavailable,
                };
                worker_shared.close(error);
                // Preserve the actual cause before a disconnected startup
                // handshake can be mistaken for an unexplained failure.
                let _ = startup_result.try_send(Err(error));
            })
            .map_err(|_| InputError::ObserverUnavailable)?;
        match receive.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) if shared.publication_status().is_ok() && target.target_current() => {
                Ok(Self {
                    inbox,
                    target,
                    origin,
                    worker: Some(worker),
                    wake,
                })
            }
            _ => {
                let error = shared
                    .status()
                    .err()
                    .unwrap_or(InputError::ObserverUnavailable);
                shared.close(error);
                let _ = wake.notify();
                // A startup timeout does not wait for a blocked native call.
                // The shared terminal flag prevents every later publication.
                if worker.is_finished() {
                    let _ = worker.join();
                }
                Err(error)
            }
        }
    }

    pub fn token(&self) -> Token {
        self.inbox.token()
    }
    pub fn origin(&self) -> Instant {
        self.origin
    }
    pub fn stop_handle(&self) -> super::StopHandle {
        self.inbox.stop_handle()
    }
    /// Exactly one sender can acquire the program ownership endpoint. The
    /// callback endpoint is already bound to this source and its initial
    /// quarantine; taking it does not emit input or authorize live playback.
    pub fn take_program_gate(&mut self) -> Option<crate::acapella::game_collision::ProgramGate> {
        self.inbox.program.take()
    }

    /// Create the sole typed native output owner from this observer's exact
    /// retained target and program gate. No alternate writer target can be
    /// supplied, and creating the owner does not dispatch or start anything.
    pub fn take_game_output(&mut self) -> Result<Option<GameAccepted<GameWriter>>, InputError> {
        self.inbox.shared.publication_status()?;
        if !self.target.target_current() {
            self.inbox.shared.close(InputError::FocusLost);
            return Err(InputError::FocusLost);
        }
        Ok(self
            .inbox
            .program
            .take()
            .map(|gate| GameAccepted::new(gate, GameWriter::from_source(self.target.clone()))))
    }
    pub fn stop(&self, expected: Token) -> Result<(), InputError> {
        self.inbox.stop_handle().stop(expected)
    }
    pub fn status(&self) -> Result<(), InputError> {
        self.inbox.shared.publication_status()
    }
    /// No event from an old token or a changed target is published. Process
    /// this batch first, then advance only up to the returned clock watermark.
    pub fn drain_into(
        &mut self,
        expected: Token,
        edges: &mut Vec<CapturedEdge>,
    ) -> Result<Watermark, InputError> {
        let target = &self.target;
        let result = self
            .inbox
            .drain_into(expected, || target.target_current(), edges);
        if result.is_ok()
            && let Err(error) = self.wake.notify()
        {
            edges.clear();
            self.inbox.shared.close(error);
            return Err(error);
        }
        result
    }
    /// Conservative held state includes quarantined initial logical holds.
    /// It is not a device-authenticated physical keyboard snapshot.
    pub fn held_mask(&self, expected: Token) -> Result<u64, InputError> {
        let held = self
            .inbox
            .held_mask(expected, self.target.target_current())?;
        if !self.target.target_current() {
            self.inbox.shared.close(InputError::FocusLost);
            return Err(InputError::FocusLost);
        }
        self.inbox.shared.publication_status()?;
        Ok(held)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.stop(self.token());
        self.inbox
            .shared
            .shutdown
            .store(true, std::sync::atomic::Ordering::Release);
        let _ = self.wake.notify();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests;
