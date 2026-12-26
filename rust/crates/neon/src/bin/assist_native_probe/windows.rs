#[path = "midi.rs"]
mod midi;

use super::fixture::attempt;
use pianino_neon::{
    acapella::{
        assist::{
            Origin, PhysicalObserver,
            observer::{GapObservation, WindowsObserver},
        },
        assist_live::{Job, Phase, Request, Snapshot},
        commands::UiCommand,
        input::{
            InputBackend, TargetIdentity,
            windows::{Selection, WindowInput, selectable_windows},
        },
        midi_only::MidiCommands,
        voice_key::PhysicalKey,
    },
    keys::Mapping,
};
use std::{
    ffi::c_void,
    io::{BufRead, BufReader, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

type Handle = *mut c_void;
const POLL: Duration = Duration::from_millis(5);
const TAG: usize = 0x5049_414e;
const READ_COUNT: u32 = 0x8001;
const READ_SCAN: u32 = 0x8002;
const READ_EDGE: u32 = 0x8003;
const READ_TAG: u32 = 0x8004;
const READ_TIME: u32 = 0x8005;
const READ_HELD: u32 = 0x8006;
const ALLOW_FOREGROUND: u32 = 0x8007;
const REQUEST_FOREGROUND: u32 = 0x8008;
static EVENTS: Mutex<Vec<TargetEdge>> = Mutex::new(Vec::new());
static HELD: Mutex<[bool; 256]> = Mutex::new([false; 256]);

#[repr(C)]
struct WindowClass {
    style: u32,
    proc: Option<unsafe extern "system" fn(Handle, u32, usize, isize) -> isize>,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    class_name: *const u16,
}
#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}
#[repr(C)]
struct Message {
    hwnd: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    point: Point,
    private: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Keyboard {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra: usize,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Mouse {
    dx: i32,
    dy: i32,
    data: u32,
    flags: u32,
    time: u32,
    extra: usize,
}
#[repr(C)]
union InputData {
    keyboard: Keyboard,
    mouse: Mouse,
}
#[repr(C)]
struct Input {
    kind: u32,
    data: InputData,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        data: *mut c_void,
    ) -> Handle;
    fn DefWindowProcW(hwnd: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    fn GetMessageW(message: *mut Message, hwnd: Handle, min: u32, max: u32) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn PostQuitMessage(code: i32);
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn ShowWindow(hwnd: Handle, command: i32) -> i32;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn AllowSetForegroundWindow(process: u32) -> i32;
    fn GetForegroundWindow() -> Handle;
    fn GetWindowThreadProcessId(hwnd: Handle, process: *mut u32) -> u32;
    fn SendMessageTimeoutW(
        hwnd: Handle,
        message: u32,
        wparam: usize,
        lparam: isize,
        flags: u32,
        timeout: u32,
        result: *mut usize,
    ) -> isize;
    fn PostMessageW(hwnd: Handle, message: u32, wparam: usize, lparam: isize) -> i32;
    fn GetMessageExtraInfo() -> isize;
    fn SendInput(count: u32, input: *const Input, bytes: i32) -> u32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn GetCurrentThreadId() -> u32;
    fn WaitForSingleObject(handle: Handle, timeout: u32) -> u32;
}

#[derive(Clone)]
struct TargetEdge {
    scan: u16,
    down: bool,
    extra: usize,
    qpc_100ns: u64,
}

unsafe extern "system" fn procedure(
    hwnd: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    match message {
        0x0100 | 0x0101 | 0x0104 | 0x0105 => {
            let scan = ((lparam as usize >> 16) & 0xff) as u16
                | if lparam as usize & (1 << 24) != 0 {
                    0xe000
                } else {
                    0
                };
            let down = matches!(message, 0x0100 | 0x0104);
            let index = usize::from(scan & 0x7f) + if scan & 0xff00 == 0xe000 { 128 } else { 0 };
            HELD.lock().unwrap_or_else(|e| e.into_inner())[index] = down;
            let mut events = EVENTS.lock().unwrap_or_else(|e| e.into_inner());
            if events.len() < 256 {
                events.push(TargetEdge {
                    scan,
                    down,
                    // SAFETY: queried synchronously while dispatching this key message.
                    extra: unsafe { GetMessageExtraInfo() } as usize,
                    qpc_100ns: pianino_output::loopback::qpc::now().unwrap_or(0),
                });
            }
            return 0;
        }
        READ_COUNT => return EVENTS.lock().unwrap_or_else(|e| e.into_inner()).len() as isize,
        READ_HELD => {
            return HELD
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .filter(|&&v| v)
                .count() as isize;
        }
        ALLOW_FOREGROUND => {
            let Ok(pid) = u32::try_from(wparam) else {
                return 0;
            };
            // The controller has retained both Child/HWND identities. Only
            // the fixture that currently owns foreground can pass its right
            // to the other exact PID; ASFW_ANY is never accepted.
            if pid == 0
                || pid == u32::MAX
                || pid == std::process::id()
                || unsafe { GetForegroundWindow() } != hwnd
            {
                return 0;
            }
            return unsafe { AllowSetForegroundWindow(pid) } as isize;
        }
        REQUEST_FOREGROUND => {
            // Activate on the fixture's own message thread. Calling from
            // the background controller does not inherit a child's right.
            unsafe {
                ShowWindow(hwnd, 5);
                return SetForegroundWindow(hwnd) as isize;
            }
        }
        0x0008 => {
            // WM_KILLFOCUS ends this receiver's key-message state. Global
            // release is independently acknowledged by the actual helper.
            HELD.lock().unwrap_or_else(|e| e.into_inner()).fill(false);
        }
        READ_SCAN | READ_EDGE | READ_TAG | READ_TIME => {
            let events = EVENTS.lock().unwrap_or_else(|e| e.into_inner());
            return events.get(wparam).map_or(-1, |event| match message {
                READ_SCAN => event.scan as isize,
                READ_EDGE => isize::from(event.down),
                READ_TAG => event.extra as isize,
                _ => event.qpc_100ns as isize,
            });
        }
        0x0010 => {
            // SAFETY: only this process's owned fixture window.
            unsafe { DestroyWindow(hwnd) };
            return 0;
        }
        0x0002 => {
            // SAFETY: ends this fixture process's message loop.
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        _ => {}
    }
    // SAFETY: pass unhandled messages back to the native default procedure.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn target_main(name: &str) -> Result<(), String> {
    let class = wide("PianinoAssistOwnedProbe");
    let title = wide(name);
    // SAFETY: module identity lookup only.
    let instance = unsafe { GetModuleHandleW(null()) };
    let wc = WindowClass {
        style: 0,
        proc: Some(procedure),
        class_extra: 0,
        window_extra: 0,
        instance,
        icon: null_mut(),
        cursor: null_mut(),
        background: 6usize as Handle,
        menu: null(),
        class_name: class.as_ptr(),
    };
    // SAFETY: registered class/strings and message callback live throughout loop.
    if unsafe { RegisterClassW(&wc) } == 0 {
        return Err("owned target class registration failed".into());
    }
    // SAFETY: create only a new fixture window in this child process.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            0x10cf_0000,
            80,
            80,
            560,
            250,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        )
    };
    if hwnd.is_null() {
        return Err("owned target creation failed".into());
    }
    println!("{} {} {}", hwnd as usize, std::process::id(), unsafe {
        GetCurrentThreadId()
    });
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let mut message = Message {
        hwnd: null_mut(),
        message: 0,
        wparam: 0,
        lparam: 0,
        time: 0,
        point: Point { x: 0, y: 0 },
        private: 0,
    };
    loop {
        // SAFETY: own message pump and valid structure.
        let code = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
        if code == 0 {
            break;
        }
        if code < 0 {
            return Err("owned target message pump failed".into());
        }
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

struct Target {
    child: Child,
    hwnd: Handle,
    selection: Selection,
    title: String,
    thread: u32,
}

struct StartingChild(Option<Child>);
impl Drop for StartingChild {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

// The diagnostic receiver is our child, but a native failure must still
// have a finite deadline. A failed read cannot become a successful receipt.
unsafe fn owned_message(
    hwnd: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> Result<isize, String> {
    let mut result = 0usize;
    // SAFETY: scalar diagnostic message to a verified child HWND.
    if unsafe { SendMessageTimeoutW(hwnd, message, wparam, lparam, 2, 500, &mut result) } == 0 {
        Err("owned target diagnostic message failed or timed out".into())
    } else {
        isize::try_from(result)
            .map_err(|_| "owned target returned an invalid diagnostic value".into())
    }
}

impl Target {
    fn start(nonce: &str) -> Result<Self, String> {
        let title = format!("GTA V Pianino owned Assist {nonce}");
        let child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .args(["--owned-target", &title])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut starting = StartingChild(Some(child));
        let child = starting.0.as_mut().expect("owned fixture child");
        let stdout = match child.stdout.take() {
            Some(stdout) => stdout,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("no owned target stdout".into());
            }
        };
        let (sent, received) = mpsc::sync_channel(1);
        let reader = thread::Builder::new()
            .name("owned-fixture-ready".into())
            .spawn(move || {
                let mut line = String::new();
                let result = BufReader::new(stdout).read_line(&mut line).map(|_| line);
                let _ = sent.send(result);
            })
            .map_err(|e| e.to_string())?;
        let prepared = (|| -> Result<(Handle, Selection, u32), String> {
            let ready = received
                .recv_timeout(Duration::from_secs(5))
                .map_err(|_| "owned target readiness timed out")?
                .map_err(|e| e.to_string())?;
            let parts: Vec<_> = ready.split_whitespace().map(str::parse::<u64>).collect();
            if parts.len() != 3 || parts.iter().any(Result::is_err) {
                return Err("invalid owned target receipt".into());
            }
            let raw: Vec<_> = parts.into_iter().map(Result::unwrap).collect();
            let hwnd = raw[0] as Handle;
            let identity = TargetIdentity::new(raw[0], raw[2] as u32, raw[1] as u32)
                .ok_or("invalid owned target identity")?;
            let rows: Vec<_> = selectable_windows()?
                .into_iter()
                .filter(|row| row.label() == format!("{title} · PID {}", child.id()))
                .collect();
            if raw[1] != u64::from(child.id()) || rows.len() != 1 {
                return Err("owned target PID/picker mismatch".into());
            }
            let selection = rows.into_iter().next().unwrap();
            if WindowInput::selected(&selection)?.target_identity() != Some(identity) {
                return Err("owned target retained identity mismatch".into());
            }
            Ok((hwnd, selection, raw[2] as u32))
        })();
        if prepared.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = reader.join();
        let (hwnd, selection, thread) = prepared?;
        let child = starting.0.take().expect("retained fixture child");
        Ok(Self {
            child,
            hwnd,
            selection,
            title,
            thread,
        })
    }

    fn owns_window(&self) -> bool {
        let mut pid = 0;
        // SAFETY: retained owned Child process handle and HWND identity query.
        unsafe {
            WaitForSingleObject(self.child.as_raw_handle() as Handle, 0) == 0x102
                && GetWindowThreadProcessId(self.hwnd, &mut pid) == self.thread
                && pid == self.child.id()
        }
    }

    fn focus(&self, other: &Target) -> Result<(), String> {
        // SAFETY: the handle is checked against our live child, never a user window.
        if !self.owns_window() || !other.owns_window() {
            return Err("refusing focus for an unowned target".into());
        }
        let before = unsafe { GetForegroundWindow() };
        if before == self.hwnd {
            return Ok(());
        }
        let granted = if before == other.hwnd {
            // Windows keeps foreground permission per process, and input to
            // the active receiver revokes an earlier grant to the controller.
            // Transfer it from the *current* owned receiver immediately before
            // the next receiver activates. Do not attach input queues, inject
            // Alt/mouse events or change the system foreground-lock setting.
            let allowed = unsafe {
                owned_message(other.hwnd, ALLOW_FOREGROUND, self.child.id() as usize, 0)
            }?;
            if allowed == 0 {
                return Err(format!(
                    "owned foreground grant denied: from_pid={} to_pid={} result={allowed}",
                    other.child.id(),
                    self.child.id()
                ));
            }
            true
        } else {
            // Initial bootstrap may have no owned foreground yet. The child
            // still has to satisfy the ordinary Windows activation policy.
            // A denied request remains a failed proof, with its actual state.
            false
        };
        let activated = unsafe { owned_message(self.hwnd, REQUEST_FOREGROUND, 0, 0) }?;
        wait_result(
            || {
                if !self.owns_window() || !other.owns_window() {
                    return Err("owned target identity changed during activation".into());
                }
                Ok(unsafe { GetForegroundWindow() } == self.hwnd)
            },
            Duration::from_secs(2),
            "owned target foreground",
        )
        .map_err(|error| {
            format!(
                "{error}: target_pid={} before_hwnd={} after_hwnd={} granted={granted} activated={activated}",
                self.child.id(),
                before as usize,
                unsafe { GetForegroundWindow() } as usize
            )
        })
    }

    fn edges(&self, from: usize) -> Result<Vec<TargetEdge>, String> {
        if !self.owns_window() {
            return Err("owned target identity lost during receiver read".into());
        }
        // SAFETY: only bounded diagnostic messages to our own responsive child.
        let count = unsafe { owned_message(self.hwnd, READ_COUNT, 0, 0) }?;
        if !(0..256).contains(&count) || from > count as usize {
            return Err("owned target event range changed or overflowed".into());
        }
        let count = count as usize;
        (from..count)
            .map(|i| -> Result<TargetEdge, String> {
                let scan = unsafe { owned_message(self.hwnd, READ_SCAN, i, 0) }?;
                let edge = unsafe { owned_message(self.hwnd, READ_EDGE, i, 0) }?;
                let extra = unsafe { owned_message(self.hwnd, READ_TAG, i, 0) }?;
                let qpc = unsafe { owned_message(self.hwnd, READ_TIME, i, 0) }?;
                if !(1..=0xe07f).contains(&scan) || !matches!(edge, 0 | 1) || qpc <= 0 {
                    return Err("owned target event readback is invalid".into());
                }
                Ok(TargetEdge {
                    scan: scan as u16,
                    down: edge == 1,
                    extra: extra as usize,
                    qpc_100ns: qpc as u64,
                })
            })
            .collect()
    }

    fn held(&self) -> Result<usize, String> {
        if !self.owns_window() {
            return Err("owned target identity lost during held-key read".into());
        }
        let count = unsafe { owned_message(self.hwnd, READ_HELD, 0, 0) }?;
        if !(0..=256).contains(&count) {
            return Err("invalid owned target held count".into());
        }
        Ok(count as usize)
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_some() {
            return;
        }
        // SAFETY: close only the child window created by this probe.
        if self.owns_window() {
            unsafe { PostMessageW(self.hwnd, 0x0010, 0, 0) };
        }
        let since = Instant::now();
        while since.elapsed() < Duration::from_secs(2) {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(POLL);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn wait(mut check: impl FnMut() -> bool, limit: Duration, label: &str) -> Result<(), String> {
    wait_result(|| Ok(check()), limit, label)
}

fn wait_result(
    mut check: impl FnMut() -> Result<bool, String>,
    limit: Duration,
    label: &str,
) -> Result<(), String> {
    let since = Instant::now();
    while !check()? {
        if since.elapsed() >= limit {
            return Err(format!("timeout: {label}"));
        }
        thread::sleep(POLL);
    }
    Ok(())
}

fn inject_owned(target: &Target, scan: u16, down: bool) -> Result<(), String> {
    if down && (!target.owns_window() || unsafe { GetForegroundWindow() } != target.hwnd) {
        return Err("fixture injection target lost".into());
    }
    let mut data = InputData {
        mouse: Mouse {
            dx: 0,
            dy: 0,
            data: 0,
            flags: 0,
            time: 0,
            extra: 0,
        },
    };
    data.keyboard = Keyboard {
        vk: 0,
        scan,
        flags: 8 | if down { 0 } else { 2 },
        time: 0,
        extra: TAG,
    };
    let input = Input { kind: 1, data };
    if unsafe { SendInput(1, &input, std::mem::size_of::<Input>() as i32) } != 1 {
        return Err("owned fixture SendInput rejected".into());
    }
    Ok(())
}

struct InjectedKey<'a> {
    target: &'a Target,
    scan: u16,
    owned: bool,
}
impl<'a> InjectedKey<'a> {
    fn down(target: &'a Target, scan: u16) -> Result<Self, String> {
        if WindowInput::selected(&target.selection)?.already_down(PhysicalKey(scan))? {
            return Err("fixture key was already held".into());
        }
        inject_owned(target, scan, true)?;
        Ok(Self {
            target,
            scan,
            owned: true,
        })
    }
    fn release(&mut self) -> Result<(), String> {
        if self.owned {
            inject_owned(self.target, self.scan, false)?;
            self.owned = false;
        }
        Ok(())
    }
}
impl Drop for InjectedKey<'_> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

fn quote(value: &str) -> String {
    let mut result = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            c if c < ' ' => result.push_str(&format!("\\u{:04x}", c as u32)),
            c => result.push(c),
        }
    }
    result.push('"');
    result
}

fn edges_json(edges: &[TargetEdge]) -> String {
    format!(
        "[{}]",
        edges
            .iter()
            .enumerate()
            .map(|(i, e)| format!(
                "{{\"sequence\":{},\"scan\":{},\"edge\":{},\"extra\":{},\"qpc_100ns\":{}}}",
                i + 1,
                e.scan,
                quote(if e.down { "down" } else { "up" }),
                e.extra,
                e.qpc_100ns
            ))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn gap_json(observation: Option<GapObservation>) -> String {
    match observation {
        None => "null".into(),
        Some(
            gap @ GapObservation::LoopInterval {
                previous_ns,
                current_ns,
            },
        ) => format!(
            "{{\"source\":\"loop_interval\",\"previous_ns\":{previous_ns},\"current_ns\":{current_ns},\"interval_ns\":{},\"limit_ns\":{}}}",
            current_ns - previous_ns,
            gap.limit()
        ),
        Some(
            gap @ GapObservation::PacketAge {
                sampled_tick_ms,
                packet_tick_ms,
            },
        ) => format!(
            "{{\"source\":\"packet_age\",\"sampled_tick_ms\":{sampled_tick_ms},\"packet_tick_ms\":{packet_tick_ms},\"age_ms\":{},\"limit_ms\":{}}}",
            sampled_tick_ms.wrapping_sub(packet_tick_ms),
            gap.limit()
        ),
    }
}

fn snapshot_json(snapshot: &Snapshot) -> String {
    let score = snapshot.score.unwrap_or_default();
    format!(
        "{{\"phase\":{},\"frame\":{},\"duration\":{},\"origin_frame\":{},\"assigned_total\":{},\"committed_phrases\":{},\"scheduled_edges\":{},\"hits\":{},\"misses\":{},\"wrong\":{},\"points\":{},\"completed\":{},\"cleanup_confirmed\":{},\"helper_keys_clean\":{},\"helper_final_ack\":{},\"observer_started\":{},\"observer_stopped\":{},\"observer_gap\":{},\"error\":{}}}",
        quote(&format!("{:?}", snapshot.phase)),
        snapshot.frame,
        snapshot.duration,
        snapshot.origin_frame,
        snapshot.assigned_total,
        snapshot.committed_phrases,
        snapshot.scheduled_edges,
        score.results.hits(),
        score.results.miss,
        score.results.wrong,
        score.points,
        snapshot.completed,
        snapshot.cleanup_confirmed,
        snapshot.helper_keys_clean,
        snapshot.helper_final_ack,
        snapshot.observer_started,
        snapshot.observer_stopped,
        gap_json(snapshot.observer_gap),
        snapshot.error.as_deref().map_or("null".into(), quote)
    )
}

fn observer_case(target: &Target, alternate: &Target) -> Result<String, String> {
    target.focus(alternate)?;
    let input = WindowInput::selected(&target.selection)?;
    let observer = WindowsObserver::start(8001, input)?;
    let requested = observer.now_ns();
    let before = observer.current()?;
    let from = target.edges(0)?.len();
    let mut injected = InjectedKey::down(target, 0x14)?;
    thread::sleep(Duration::from_millis(20));
    let current = observer.current()?;
    injected.release()?;
    thread::sleep(Duration::from_millis(20));
    let mut events = Vec::new();
    let captured = observer.capture(&mut events)?;
    let nonconsuming = current.through_sequence > before.through_sequence && events.len() == 2;
    let logical_excluded =
        !current.held.contains(PhysicalKey(0x14)) && !captured.held.contains(PhysicalKey(0x14));
    let origins = events
        .iter()
        .map(|e| quote(&format!("{:?}", e.origin)))
        .collect::<Vec<_>>()
        .join(",");
    alternate.focus(target)?;
    thread::sleep(Duration::from_millis(30));
    target.focus(alternate)?;
    let after_return = observer.current();
    let rejected_return = after_return.is_err();
    let shutdown = observer.shutdown();
    let raw = target.edges(from)?;
    let physical_events = events.iter().map(|e| format!(
        "{{\"sequence\":{},\"at_ns\":{},\"scan\":{},\"edge\":{},\"origin\":{},\"repeat\":{}}}",
        e.sequence,e.at_ns,e.key.0,quote(&format!("{:?}",e.edge)),quote(&format!("{:?}",e.origin)),e.repeat
    )).collect::<Vec<_>>().join(",");
    let json = format!(
        "{{\"requested_ns\":{},\"before_ns\":{},\"current_ns\":{},\"captured_ns\":{},\"before_sequence\":{},\"current_sequence\":{},\"captured_sequence\":{},\"event_count\":{},\"origins\":[{}],\"physical_events\":[{}],\"current_held_scan\":{},\"captured_held_scan\":{},\"current_nonconsuming\":{},\"synthetic_held_excluded\":{},\"focus_return_rejected\":{},\"focus_error\":{},\"shutdown_ok\":{},\"target_events\":{}}}",
        requested,
        before.at_ns,
        current.at_ns,
        captured.at_ns,
        before.through_sequence,
        current.through_sequence,
        captured.through_sequence,
        events.len(),
        origins,
        physical_events,
        current.held.contains(PhysicalKey(0x14)),
        captured.held.contains(PhysicalKey(0x14)),
        nonconsuming,
        logical_excluded,
        rejected_return,
        after_return.err().as_deref().map_or("null".into(), quote),
        shutdown.is_ok(),
        edges_json(&raw)
    );
    if !nonconsuming
        || !logical_excluded
        || !rejected_return
        || shutdown.is_err()
        || before.at_ns < requested
        || events.iter().any(|e| e.origin != Origin::Injected)
        || raw.len() != 2
        || raw.iter().any(|e| e.extra != TAG)
    {
        return Err(format!("observer native receipt refused: {json}"));
    }
    Ok(json)
}

struct CaseTrace {
    since: Instant,
    stage: &'static str,
    transitions: Vec<String>,
    joined: Option<(Snapshot, Result<(), String>)>,
}
impl CaseTrace {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            stage: "setup",
            transitions: Vec::new(),
            joined: None,
        }
    }
    fn joined(&mut self, snapshot: &Snapshot, result: &Result<(), String>) {
        let final_json = snapshot_json(snapshot);
        if self.transitions.last() != Some(&final_json) {
            self.transitions.push(final_json);
        }
        self.joined = Some((snapshot.clone(), result.clone()));
    }
    fn failure_json(&self, name: &str, error: &str) -> String {
        let (joined, final_json, result_ok, result_error) = self.joined.as_ref().map_or_else(
            || ("null", "null".into(), "null".into(), "null".into()),
            |(snapshot, result)| {
                (
                    "true",
                    snapshot_json(snapshot),
                    result.is_ok().to_string(),
                    result
                        .as_ref()
                        .err()
                        .map_or("null".into(), |error| quote(error)),
                )
            },
        );
        format!(
            "{{\"name\":{},\"stage\":{},\"elapsed_ms\":{},\"error\":{},\"worker_joined\":{joined},\"result_ok\":{result_ok},\"result_error\":{result_error},\"transitions\":[{}],\"final\":{final_json}}}",
            quote(name),
            quote(self.stage),
            self.since.elapsed().as_millis(),
            quote(error),
            self.transitions.join(",")
        )
    }
}

fn run_case(
    root: &Path,
    name: &str,
    target: &Target,
    alternate: &Target,
    failed_case: &mut Option<String>,
) -> Result<String, String> {
    let mut trace = CaseTrace::new();
    let result = run_case_inner(root, name, target, alternate, &mut trace);
    if let Err(error) = &result {
        // Error propagation has already run the Job's ordinary destructor.
        // Only an explicitly observed join gets a final snapshot here; an
        // earlier `?` remains null rather than claiming an unseen cleanup.
        *failed_case = Some(trace.failure_json(name, error));
    }
    result
}

fn run_case_inner(
    root: &Path,
    name: &str,
    target: &Target,
    alternate: &Target,
    trace: &mut CaseTrace,
) -> Result<String, String> {
    target.focus(alternate)?;
    let since = Instant::now();
    let from = target.edges(0)?.len();
    let request = Request {
        diagnostic_root: root.join(name),
        attempt: attempt(name == "fixed-complete")?,
        layout: Mapping::Virtual.preparation(),
        target: target.selection.clone(),
        commands: MidiCommands::from_shortcuts([0x71, 0x72, 0x73]),
        authorized: true,
    };
    std::fs::create_dir_all(&request.diagnostic_root).map_err(|e| e.to_string())?;
    let job = Job::start(request)?;
    let handle = job.ui_handle();
    trace.transitions.push(snapshot_json(&job.snapshot()));
    trace.stage = "await_start";
    wait(
        || {
            (job.snapshot().phase == Phase::AwaitingStart
                && handle.state().enabled(UiCommand::Start))
                || job.finished()
        },
        Duration::from_secs(8),
        "Assist armed",
    )?;
    if job.finished() {
        let (snapshot, result) = job.finish_with_snapshot();
        trace.joined(&snapshot, &result);
        return Err(format!(
            "early Assist completion: {} {result:?}",
            snapshot_json(&snapshot)
        ));
    }
    trace.transitions.push(snapshot_json(&job.snapshot()));
    trace.stage = "start_command";
    handle
        .request(handle.state().ticket, UiCommand::Start)
        .map_err(str::to_owned)?;
    trace.stage = "await_playing";
    wait(
        || job.snapshot().phase == Phase::Playing || job.finished(),
        Duration::from_secs(8),
        "Assist playing",
    )?;
    if job.finished() {
        let (snapshot, result) = job.finish_with_snapshot();
        trace.joined(&snapshot, &result);
        return Err(format!(
            "Assist never played: {} {result:?}",
            snapshot_json(&snapshot)
        ));
    }
    trace.transitions.push(snapshot_json(&job.snapshot()));
    let mut pause_frame = None;
    let mut paused_frame_after = None;
    let mut pause_target_held_before = None;
    let mut pause_target_held_after = None;
    if name == "adaptive-pause-complete" {
        trace.stage = "pause";
        wait_result(
            || Ok(target.held()? > 0 || job.finished()),
            Duration::from_secs(5),
            "Assist pause with an actual held accompaniment key",
        )?;
        pause_target_held_before = Some(target.held()?);
        handle
            .request(handle.state().ticket, UiCommand::Pause)
            .map_err(str::to_owned)?;
        wait(
            || job.snapshot().phase == Phase::Paused || job.finished(),
            Duration::from_secs(2),
            "Assist paused",
        )?;
        trace.transitions.push(snapshot_json(&job.snapshot()));
        pause_frame = Some(job.snapshot().frame);
        wait_result(
            || Ok(target.held()? == 0),
            Duration::from_secs(2),
            "paused accompaniment release",
        )?;
        pause_target_held_after = Some(target.held()?);
        thread::sleep(Duration::from_millis(120));
        paused_frame_after = Some(job.snapshot().frame);
        trace.stage = "resume";
        handle
            .request(handle.state().ticket, UiCommand::Resume)
            .map_err(str::to_owned)?;
        wait(
            || job.snapshot().phase == Phase::Playing || job.finished(),
            Duration::from_secs(2),
            "Assist resumed",
        )?;
        trace.transitions.push(snapshot_json(&job.snapshot()));
    }
    if matches!(name, "stop-owned-key" | "focus-loss" | "drop-owned-key") {
        trace.stage = "await_owned_key";
        wait_result(
            || Ok(target.held()? > 0 || job.finished()),
            Duration::from_secs(5),
            "actual owned accompaniment key",
        )?;
        trace.transitions.push(snapshot_json(&job.snapshot()));
        if job.finished() {
            let (snapshot, result) = job.finish_with_snapshot();
            trace.joined(&snapshot, &result);
            return Err(format!(
                "no held automatic key: {} {result:?}",
                snapshot_json(&snapshot)
            ));
        }
        trace.stage = "interrupt";
        match name {
            "stop-owned-key" => job.stop(),
            "focus-loss" => alternate.focus(target)?,
            _ => {}
        }
    }
    trace.stage = "join";
    let (snapshot, result, joined) = if name == "drop-owned-key" {
        drop(job);
        let final_state = handle.snapshot();
        let result = final_state.error.clone().map_or(Ok(()), Err);
        (final_state, result, true)
    } else {
        let mut last_phase = job.snapshot().phase;
        wait(
            || {
                let state = job.snapshot();
                if state.phase != last_phase {
                    trace.transitions.push(snapshot_json(&state));
                    last_phase = state.phase;
                }
                job.finished()
            },
            Duration::from_secs(12),
            "Assist joined terminal",
        )?;
        let (snapshot, result) = job.finish_with_snapshot();
        (snapshot, result, true)
    };
    trace.joined(&snapshot, &result);
    trace.stage = "target_cleanup";
    target.focus(alternate)?;
    wait_result(
        || Ok(target.held()? == 0),
        Duration::from_secs(2),
        "receiver release queue",
    )?;
    let final_target_held = target.held()?;
    let final_target = WindowInput::selected(&target.selection)?;
    let mut final_global_keys_up = true;
    for key in Mapping::Virtual
        .preparation()
        .iter()
        .flatten()
        .map(|key| PhysicalKey(u16::from(key.code)))
        .chain([PhysicalKey(0x2a), PhysicalKey(0x36)])
    {
        final_global_keys_up &= !final_target.already_down(key)?;
    }
    let raw = target.edges(from)?;
    trace.stage = "case_validation";
    let expected_completion = matches!(name, "adaptive-pause-complete" | "fixed-complete");
    let expected_error = name == "focus-loss";
    let success = snapshot.phase == Phase::Closed
        && snapshot.cleanup_confirmed
        && snapshot.helper_keys_clean
        && snapshot.helper_final_ack
        && snapshot.observer_started
        && snapshot.observer_stopped
        && snapshot.completed == expected_completion
        && snapshot
            .score
            .is_some_and(|s| s.results.hits() == 0 && s.results.wrong == 0)
        && result.is_err() == expected_error
        && snapshot.error.is_some() == expected_error
        && (!expected_completion || snapshot.frame == snapshot.duration)
        && snapshot.assigned_total == 1
        && final_target_held == 0
        && final_global_keys_up
        && pause_frame == paused_frame_after
        && (name != "adaptive-pause-complete"
            || pause_target_held_before == Some(1) && pause_target_held_after == Some(0))
        && !raw.is_empty()
        && raw.iter().any(|e| e.down);
    let json = format!(
        "{{\"name\":{},\"elapsed_ms\":{},\"worker_joined\":{},\"result_ok\":{},\"result_error\":{},\"pause_frame\":{},\"paused_frame_after\":{},\"pause_target_held_before\":{},\"pause_target_held_after\":{},\"final_target_held\":{},\"final_global_keys_up\":{},\"transitions\":[{}],\"final\":{},\"target_events\":{}}}",
        quote(name),
        since.elapsed().as_millis(),
        joined,
        result.is_ok(),
        result.err().as_deref().map_or("null".into(), quote),
        pause_frame.map_or("null".into(), |n| n.to_string()),
        paused_frame_after.map_or("null".into(), |n| n.to_string()),
        pause_target_held_before.map_or("null".into(), |n| n.to_string()),
        pause_target_held_after.map_or("null".into(), |n| n.to_string()),
        final_target_held,
        final_global_keys_up,
        trace.transitions.join(","),
        snapshot_json(&snapshot),
        edges_json(&raw)
    );
    if !success {
        return Err(format!("native coordinator case refused: {json}"));
    }
    Ok(json)
}

pub fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() == 2 && args[0] == "--owned-target" {
        return target_main(&args[1]);
    }
    if args.len() != 1 {
        return Err("usage: assist_native_probe <fresh-absolute-output-directory>".into());
    }
    let root = PathBuf::from(&args[0]);
    if !root.is_absolute() || root.exists() {
        return Err("probe requires a fresh absolute output directory".into());
    }
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let nonce = format!(
        "{}-{}",
        std::process::id(),
        pianino_output::loopback::qpc::now().unwrap_or(0)
    );
    let target = Target::start(&format!("{nonce}-A"))?;
    let alternate = Target::start(&format!("{nonce}-B"))?;
    let mut failures = Vec::new();
    let observation = match observer_case(&target, &alternate) {
        Ok(json) => json,
        Err(error) => {
            failures.push(error);
            "null".into()
        }
    };
    let mut cases = Vec::new();
    let mut failed_case = None;
    if failures.is_empty() {
        for name in [
            "adaptive-pause-complete",
            "fixed-complete",
            "stop-owned-key",
            "focus-loss",
            "drop-owned-key",
        ] {
            match run_case(&root, name, &target, &alternate, &mut failed_case) {
                Ok(json) => cases.push(json),
                Err(error) => {
                    failures.push(error);
                    break;
                }
            }
        }
    }
    let output = format!(
        "{{\"schema\":\"pianino-assist-native-probe-v2\",\"scope\":\"owned Windows child targets and original synthetic notes\",\"physical_input_acceptance\":false,\"real_game_acceptance\":false,\"target_pid\":{},\"target_title\":{},\"observer\":{},\"cases\":[{}],\"failed_case\":{},\"failures\":[{}]}}\n",
        target.child.id(),
        quote(&target.title),
        observation,
        cases.join(","),
        failed_case.as_deref().unwrap_or("null"),
        failures
            .iter()
            .map(|e| quote(e))
            .collect::<Vec<_>>()
            .join(",")
    );
    std::fs::write(root.join("assist-native.json"), output).map_err(|e| e.to_string())?;
    if failures.is_empty() {
        println!(
            "Native Assist receipt: {}",
            root.join("assist-native.json").display()
        );
        midi::run(&root, &target, &alternate)
    } else {
        Err(failures.join("\n"))
    }
}
