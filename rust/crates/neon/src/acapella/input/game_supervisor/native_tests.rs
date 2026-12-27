//! Explicit Windows CI proof. Runner owns both receiver windows; launcher
//! and production helper are separate processes. No external target is
//! selected. Test teardown never counts as independent guarded cleanup.

use super::{
    LaunchGeneration, Mapping, TerminalCause,
    hello::Hello,
    protocol::{Descriptor, Message, ObservedFinal, TargetIdentity},
    runtime,
};
use crate::acapella::{
    input::{
        Edge,
        game_accepted::DeliveryFact,
        game_wire::{Command as EdgeCommand, Identity, Reply, Request},
        supervisor::os::{self, Handle, TIMEOUT},
        windows::{self, WindowInput},
    },
    test_fs::TestDir,
    voice_key::PhysicalKey,
};
use pianino_assist::majestic::{Key, Layout};
use std::{
    ffi::c_void,
    fs::{self, File},
    io::{Read, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    ptr,
    sync::{
        Mutex,
        atomic::{AtomicIsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

type Raw = *mut c_void;
const FIXTURE: &str = "acapella::input::game_supervisor::native_tests::native_launcher_fixture";
const ROLE: &str = "PIANINO_G9H1_FIXTURE_ROOT";
const CASE: &str = "PIANINO_G9H1_FIXTURE_CASE";
const HWND: &str = "PIANINO_G9H1_FIXTURE_HWND";
const RECEIVER_PID: &str = "PIANINO_G9H1_RECEIVER_PID";
const EXE: &str = "PIANINO_GAME_SUPERVISOR_EXE";
const WAIT: Duration = Duration::from_secs(8);
const MASK: u64 = (1 << 30) | (1 << 42);

#[repr(C)]
struct Class {
    style: u32,
    procedure: extern "system" fn(Raw, u32, usize, isize) -> isize,
    class_extra: i32,
    window_extra: i32,
    instance: Raw,
    icon: Raw,
    cursor: Raw,
    background: Raw,
    menu: *const u16,
    name: *const u16,
}
#[repr(C)]
#[derive(Default)]
struct WindowMessage {
    hwnd: Raw,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    point: [i32; 2],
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
    x: i32,
    y: i32,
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
    fn RegisterClassW(class: *const Class) -> u16;
    fn UnregisterClassW(name: *const u16, instance: Raw) -> i32;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Raw,
        menu: Raw,
        instance: Raw,
        data: Raw,
    ) -> Raw;
    fn DestroyWindow(window: Raw) -> i32;
    fn DefWindowProcW(window: Raw, message: u32, wp: usize, lp: isize) -> isize;
    fn ShowWindow(window: Raw, how: i32) -> i32;
    fn SetForegroundWindow(window: Raw) -> i32;
    fn GetForegroundWindow() -> Raw;
    fn GetWindowThreadProcessId(window: Raw, process: *mut u32) -> u32;
    fn SetFocus(window: Raw) -> Raw;
    fn PeekMessageW(
        message: *mut WindowMessage,
        window: Raw,
        first: u32,
        last: u32,
        remove: u32,
    ) -> i32;
    fn DispatchMessageW(message: *const WindowMessage) -> isize;
    fn SendInput(count: u32, inputs: *const Input, bytes: i32) -> u32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Raw;
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> Raw;
    fn GetExitCodeProcess(process: Raw, code: *mut u32) -> i32;
    fn TerminateProcess(process: Raw, code: u32) -> i32;
}

static TARGET: AtomicIsize = AtomicIsize::new(0);
static EDGES: Mutex<Vec<(u8, bool)>> = Mutex::new(Vec::new());

extern "system" fn receive(window: Raw, message: u32, wp: usize, lp: isize) -> isize {
    if window as isize == TARGET.load(Ordering::Relaxed)
        && matches!(message, 0x100 | 0x101 | 0x104 | 0x105)
    {
        let scan = ((lp as usize >> 16) & 0xff) as u8;
        if matches!(scan, 30 | 42) {
            EDGES
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((scan, matches!(message, 0x100 | 0x104)));
        }
    }
    // SAFETY: fixture's own ordinary top-level window procedure.
    unsafe { DefWindowProcW(window, message, wp, lp) }
}

struct Window {
    hwnd: Raw,
    class: Vec<u16>,
    instance: Raw,
}
impl Window {
    fn new(label: &str) -> Self {
        let class: Vec<_> = label.encode_utf16().chain(Some(0)).collect();
        let instance = unsafe { GetModuleHandleW(ptr::null()) };
        let definition = Class {
            style: 0,
            procedure: receive,
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: ptr::null_mut(),
            cursor: ptr::null_mut(),
            background: ptr::null_mut(),
            menu: ptr::null(),
            name: class.as_ptr(),
        };
        assert_ne!(unsafe { RegisterClassW(&definition) }, 0);
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0x10cf0000,
                50,
                50,
                460,
                180,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null_mut(),
            )
        };
        assert!(!hwnd.is_null());
        Self {
            hwnd,
            class,
            instance,
        }
    }
    fn focus(&self) {
        unsafe {
            ShowWindow(self.hwnd, 5);
            SetForegroundWindow(self.hwnd);
            SetFocus(self.hwnd);
        }
        await_value("owned receiver focus", || {
            (unsafe { GetForegroundWindow() } == self.hwnd).then_some(())
        });
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
            UnregisterClassW(self.class.as_ptr(), self.instance);
        }
    }
}

fn pump() {
    let mut message = WindowMessage::default();
    while unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, 1) } != 0 {
        unsafe { DispatchMessageW(&message) };
    }
}
fn await_value<T>(what: &str, mut next: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + WAIT;
    loop {
        pump();
        if let Some(value) = next() {
            return value;
        }
        assert!(Instant::now() < until, "native G9H1 timeout: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}
fn wait_file(root: &Path, name: &str) {
    await_value(name, || root.join(name).exists().then_some(()));
}
fn write(root: &Path, name: &str, bytes: &[u8]) {
    let temporary = root.join(format!("{name}.new"));
    fs::write(&temporary, bytes).unwrap();
    fs::rename(temporary, root.join(name)).unwrap();
}
fn layout() -> Layout {
    let mut layout = [None; 128];
    layout[60] = Some(Key {
        code: 30,
        shift: false,
    });
    layout[61] = Some(Key {
        code: 30,
        shift: true,
    });
    layout
}
fn selected(hwnd: u64) -> windows::Selection {
    windows::selectable_windows()
        .unwrap()
        .into_iter()
        .find(|selection| {
            WindowInput::selected(selection).is_ok_and(|target| target.window_id() as u64 == hwnd)
        })
        .expect("only exact third-process owned receiver")
}

struct Launcher(Option<Child>);
impl Drop for Launcher {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
    }
}

/// Root retains these exact owned child/event instances before ARM. On a
/// failed assertion first cancel and wait; forced termination is last-resort
/// fixture teardown and is never reported as successful native cleanup.
struct ChildSafety {
    process: Handle,
    cancel: Handle,
    target: Raw,
}
impl Drop for ChildSafety {
    fn drop(&mut self) {
        self.cancel.signal();
        let until = Instant::now() + Duration::from_secs(3);
        while self.process.wait(0) == TIMEOUT && Instant::now() < until {
            pump();
            thread::sleep(Duration::from_millis(5));
        }
        if self.process.wait(0) == TIMEOUT {
            unsafe { TerminateProcess(self.process.raw() as Raw, 99) };
            self.process.wait(2_000);
        }
        // This separate packet is only owned fixture teardown after the
        // proof snapshot. It cannot change the helper's retained mask or
        // ACTIVE marker, and no external window is activated or targeted.
        let edges = EDGES.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut held = [false; 2];
        for (code, down) in edges {
            held[usize::from(code == 42)] = down;
        }
        if held.iter().any(|&down| down) {
            unsafe {
                SetForegroundWindow(self.target);
                SetFocus(self.target);
            }
            if unsafe { GetForegroundWindow() } == self.target {
                for (slot, code) in [30, 42].into_iter().enumerate() {
                    if held[slot] {
                        let input = Input {
                            kind: 1,
                            data: InputData {
                                keyboard: Keyboard {
                                    vk: 0,
                                    scan: code,
                                    flags: 0x0008 | 0x0002,
                                    time: 0,
                                    extra: 0,
                                },
                            },
                        };
                        unsafe { SendInput(1, &input, std::mem::size_of::<Input>() as i32) };
                    }
                }
                let until = Instant::now() + Duration::from_millis(40);
                while Instant::now() < until {
                    pump();
                    thread::sleep(Duration::from_millis(2));
                }
            }
        }
    }
}

fn receiver_process() -> Handle {
    let pid = std::env::var(RECEIVER_PID).unwrap().parse().unwrap();
    // Only the known live test runner/receiver, before ARM. Retain once;
    // the production child never uses this PID lookup to select a target.
    Handle::received(unsafe { OpenProcess(0x0010_1040, 0, pid) } as u64)
        .expect("retain test receiver")
}
fn publish_caps(
    root: &Path,
    receiver: &Handle,
    child: usize,
    cancel: &Handle,
    pipe: Option<usize>,
) {
    let process = os::duplicate(child, receiver.raw(), 0x0010_1001).unwrap();
    let cancel = os::duplicate(cancel.raw(), receiver.raw(), 0x0010_0002).unwrap();
    let pipe = pipe.map_or(0, |pipe| {
        os::duplicate(pipe, receiver.raw(), 0x8000_0000).unwrap()
    });
    write(
        root,
        "caps",
        format!("{} {process} {cancel} {pipe}\n", os::process_id(child)).as_bytes(),
    );
}
fn key_request(identity: Identity, sequence: u64, code: u16, deadline: u64) -> Request {
    Request::new(
        identity,
        sequence,
        EdgeCommand::Edge(PhysicalKey(code), Edge::Down),
        deadline,
    )
    .unwrap()
}
fn record_message(root: &Path, name: &str, message: &Message) {
    write(root, name, &message.encode());
}
fn record_capture(root: &Path, batch: &super::capture::ObservedBatch) {
    let name = format!("capture-{:020}.bin", batch.sequence());
    assert!(!root.join(&name).exists(), "duplicate capture packet");
    record_message(root, &name, &Message::Capture(batch.clone()));
}
fn capture_file_count(root: &Path) -> usize {
    fs::read_dir(root)
        .unwrap()
        .map(Result::unwrap)
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("capture-") && name.ends_with(".bin")
        })
        .count()
}
fn exact_reply(
    input: &mut impl Read,
    expected: Request,
    root: &Path,
    capture_count: &mut usize,
) -> Reply {
    let mut pending = crate::acapella::input::game_wire::Pending::new(expected);
    loop {
        match Message::read(input).unwrap() {
            Message::Capture(batch) => {
                assert!(batch.edges().is_empty());
                record_capture(root, &batch);
                *capture_count += 1;
            }
            Message::Reply(reply) => {
                let reply = pending.accept(reply).unwrap().reply();
                assert!(
                    matches!(reply, Reply::Edge(edge) if edge.delivery() == DeliveryFact::Accepted)
                );
                record_message(root, "shift-down.bin", &Message::Reply(reply));
                return reply;
            }
            other => panic!("unexpected native reply: {other:?}"),
        }
    }
}

fn launcher_raw(root: &Path, case: &str, hwnd: u64) {
    let selection = selected(hwnd);
    let target = WindowInput::selected(&selection).unwrap();
    let target_token = target.token();
    let receiver = receiver_process();
    let cancel = Handle::event(true).unwrap();
    let progress = Handle::event(false).unwrap();
    let mut child = Command::new(std::env::var_os(EXE).expect("built production Neon executable"))
        .arg(runtime::FLAG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .unwrap();
    let child_handle = child.as_raw_handle() as usize;
    let descriptor = Descriptor {
        generation: LaunchGeneration::fixture(100_907),
        target: TargetIdentity::new(target_token.hwnd, target_token.pid, target_token.thread)
            .unwrap(),
        mapping: Mapping::new(&layout()).unwrap(),
    };
    let hello = Hello {
        descriptor: descriptor.clone(),
        parent: os::duplicate_parent(child_handle).unwrap(),
        target: os::duplicate_process(target.process_handle(), child_handle).unwrap(),
        cancel: os::duplicate_event(cancel.raw(), child_handle).unwrap(),
        progress: os::duplicate_event(progress.raw(), child_handle).unwrap(),
        parent_pid: std::process::id(),
        root: root.to_path_buf(),
    };
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap();
    input.write_all(&hello.encode().unwrap()).unwrap();
    input.flush().unwrap();
    let prepared = Message::read(&mut output).unwrap();
    assert_eq!(prepared, Message::Prepared(descriptor.clone()));
    record_message(root, "prepared.bin", &prepared);
    publish_caps(root, &receiver, child_handle, &cancel, None);
    wait_file(root, "continue");
    if case == "pre-arm" {
        let request = key_request(
            Identity::new(descriptor.generation.id(), 1).unwrap(),
            1,
            30,
            u64::MAX,
        );
        Message::Request(request).write(&mut input).unwrap();
        let refused = Message::read(&mut output).unwrap();
        assert_eq!(refused, Message::Refused(request));
        record_message(root, "pre-arm-refused.bin", &refused);
        cancel.signal();
        let code = child.wait().unwrap().code().unwrap();
        assert_eq!(code, 72);
        write(root, "result", b"72 0 0\n");
        return;
    }
    Message::Arm(descriptor).write(&mut input).unwrap();
    let armed = Message::read(&mut output).unwrap();
    if case == "arm-focus" {
        assert!(matches!(&armed, Message::Failed(failure)
            if failure.cause() == TerminalCause::Arming && failure.lease_clean()
                && failure.storage_diagnostic().is_none() && !failure.message().is_empty()));
        record_message(root, "arm-refused.bin", &armed);
        assert_eq!(child.wait().unwrap().code(), Some(73));
        assert_eq!(
            fs::read(root.join("active-session.p09")).unwrap(),
            b"PNP09S01C"
        );
        write(root, "result", b"73 0 0\n");
        return;
    }
    record_message(root, "armed.bin", &armed);
    let Message::Armed(ready) = armed else {
        panic!("actual ARMED missing")
    };
    progress.signal();
    let deadline = ready.through_ns().checked_add(5_000_000_000).unwrap();
    let shift = key_request(ready.identity(), 1, 42, deadline);
    Message::Request(shift).write(&mut input).unwrap();
    let mut captures = 0;
    exact_reply(&mut output, shift, root, &mut captures);
    let note = key_request(ready.identity(), 2, 30, deadline);
    if case == "parent-death" {
        let pipe =
            os::duplicate(output.as_raw_handle() as usize, receiver.raw(), 0x8000_0000).unwrap();
        write(root, "capture-pipe", pipe.to_string().as_bytes());
        drop(output);
        Message::Request(note).write(&mut input).unwrap();
        wait_file(root, "target-down");
        // The launcher never reads note ACK. Third receiver stays alive and
        // passively retains the pipe so the final raw receipt is reviewable.
        thread::sleep(Duration::from_millis(100));
        std::process::exit(17);
    }
    Message::Request(note).write(&mut input).unwrap();
    wait_file(root, "target-down");
    if case == "lost-ack" {
        drop(output); // Real lost ACK; stdin and the launcher remain alive.
        await_value("lost ACK independent child cleanup", || {
            child.try_wait().unwrap()
        });
        assert_eq!(
            fs::read(root.join("active-session.p09")).unwrap(),
            b"PNP09S01C"
        );
        write(root, "launcher-alive-after-cleanup", b"1");
        write(root, "result", format!("72 {captures} 0\n").as_bytes());
        return;
    }
    // A transport reader alone does not produce progress pulses. This is
    // intentional for Watchdog; focus-loss is triggered by the third owner.
    let terminal = loop {
        match Message::read(&mut output).unwrap() {
            Message::Capture(batch) => {
                captures += 1;
                assert!(batch.edges().is_empty());
                record_capture(root, &batch);
            }
            Message::Reply(reply) => record_message(root, "note-down.bin", &Message::Reply(reply)),
            Message::Final(receipt) => break receipt,
            other => panic!("unexpected terminal message: {other:?}"),
        }
    };
    record_message(root, "terminal.bin", &Message::Final(terminal.clone()));
    if case == "watchdog" {
        assert_eq!(terminal.cause(), TerminalCause::Watchdog);
    } else {
        assert!(matches!(
            terminal.cause(),
            TerminalCause::Capture | TerminalCause::Dispatch
        ));
    }
    let code = child.wait().unwrap().code().unwrap();
    assert_eq!(code, if case == "watchdog" { 0 } else { 73 });
    if case == "watchdog" {
        write(root, "launcher-alive-after-cleanup", b"1");
    }
    write(root, "result", format!("{code} {captures} 0\n").as_bytes());
}

fn launcher_api(root: &Path, hwnd: u64) {
    let receiver = receiver_process();
    let selection = selected(hwnd);
    let executable = PathBuf::from(std::env::var_os(EXE).unwrap());
    let prepared =
        runtime::prepare_executable(root, &selection, &layout(), true, &executable).unwrap();
    let child =
        Handle::received(unsafe { OpenProcess(0x0010_1001, 0, prepared.child_pid()) } as u64)
            .unwrap();
    assert_eq!(os::process_id(child.raw()), prepared.child_pid());
    publish_caps(
        root,
        &receiver,
        child.raw(),
        &prepared.cancellation().event,
        None,
    );
    write(root, "prepared-api", b"1");
    wait_file(root, "continue");
    let mut armed = prepared.arm(true).unwrap();
    record_message(root, "armed.bin", &Message::Armed(armed.ready()));
    let deadline = armed
        .ready()
        .through_ns()
        .checked_add(5_000_000_000)
        .unwrap();
    for code in [42, 30] {
        let reply = armed
            .request(EdgeCommand::Edge(PhysicalKey(code), Edge::Down), deadline)
            .unwrap()
            .reply();
        assert!(
            matches!(reply, Reply::Edge(edge) if edge.delivery() == DeliveryFact::Accepted && edge.result().is_ok())
        );
        record_message(
            root,
            if code == 42 {
                "shift-down.bin"
            } else {
                "note-down.bin"
            },
            &Message::Reply(reply),
        );
    }
    wait_file(root, "target-down");
    let until = Instant::now() + Duration::from_millis(120);
    let mut batches = Vec::new();
    while Instant::now() < until {
        armed.pulse(Instant::now()).unwrap();
        armed.drain_capture(&mut batches);
        thread::sleep(Duration::from_millis(5));
    }
    let terminal = armed.cancel_and_wait().unwrap();
    armed.drain_capture(&mut batches);
    assert!(!batches.is_empty());
    assert!(batches.iter().all(|batch| batch.edges().is_empty()));
    for batch in &batches {
        record_capture(root, batch);
    }
    assert!(terminal.program_clean() && terminal.lease_clean());
    record_message(root, "terminal.bin", &Message::Final(terminal));
    await_value("public API child exit", || {
        (child.wait(0) == 0).then_some(())
    });
    write(
        root,
        "result",
        format!("0 {} 0\n", batches.len()).as_bytes(),
    );
}

#[test]
fn native_launcher_fixture() {
    let Some(root) = std::env::var_os(ROLE) else {
        return;
    };
    let root = PathBuf::from(root);
    let case = std::env::var(CASE).unwrap();
    let hwnd = std::env::var(HWND).unwrap().parse().unwrap();
    if case == "api-cancel" {
        launcher_api(&root, hwnd);
    } else {
        launcher_raw(&root, &case, hwnd);
    }
}

fn retained_caps(root: &Path, window: &Window) -> (ChildSafety, u32) {
    let words: Vec<u64> = fs::read_to_string(root.join("caps"))
        .unwrap()
        .split_whitespace()
        .map(|word| word.parse().unwrap())
        .collect();
    assert_eq!(words.len(), 4);
    assert_eq!(words[3], 0);
    let process = Handle::received(words[1]).unwrap();
    assert_eq!(os::process_id(process.raw()), words[0] as u32);
    let cancel = Handle::received(words[2]).unwrap();
    (
        ChildSafety {
            process,
            cancel,
            target: window.hwnd,
        },
        words[0] as u32,
    )
}
fn read_parent_death(root: &Path) -> mpsc::Receiver<(ObservedFinal, usize)> {
    let raw: usize = fs::read_to_string(root.join("capture-pipe"))
        .unwrap()
        .parse()
        .unwrap();
    // SAFETY: launcher duplicated this exact stdout read end into this
    // runner, published once, and dropped its own read end before death.
    let mut file = unsafe { File::from_raw_handle(raw as Raw) };
    let root = root.to_path_buf();
    let (send, receive) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut captures = 0;
        loop {
            match Message::read(&mut file).unwrap() {
                Message::Capture(batch) => {
                    assert!(batch.edges().is_empty());
                    record_capture(&root, &batch);
                    captures += 1;
                }
                Message::Reply(reply) => {
                    record_message(&root, "note-down.bin", &Message::Reply(reply))
                }
                Message::Final(receipt) => {
                    let _ = send.send((receipt, captures));
                    break;
                }
                other => panic!("unexpected passive receiver message: {other:?}"),
            }
        }
    });
    receive
}

fn case(root: &Path, name: &str, target: &Window, other: &Window) {
    fs::create_dir(root).unwrap();
    EDGES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    target.focus();
    let stdout = File::create(root.join("launcher.stdout")).unwrap();
    let stderr = File::create(root.join("launcher.stderr")).unwrap();
    let mut launcher = Launcher(Some(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", FIXTURE, "--nocapture", "--test-threads=1"])
            .env(ROLE, root)
            .env(CASE, name)
            .env(HWND, (target.hwnd as usize).to_string())
            .env(RECEIVER_PID, std::process::id().to_string())
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(stderr)
            .creation_flags(0x0800_0000)
            .spawn()
            .unwrap(),
    ));
    wait_file(root, "caps");
    let (safety, child_pid) = retained_caps(root, target);
    assert_eq!(safety.process.wait(0), TIMEOUT);
    assert!(EDGES.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
    assert!(
        !root.join("active-session.p09").exists(),
        "prepared must not start Lease/output"
    );
    if name == "arm-focus" {
        other.focus();
    }
    write(root, "continue", b"1");
    let mut passive = None;
    if name == "parent-death" {
        wait_file(root, "capture-pipe");
        passive = Some(read_parent_death(root));
    }
    if !matches!(name, "pre-arm" | "arm-focus") {
        await_value("actual owned target note Down", || {
            EDGES
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains(&(30, true))
                .then_some(())
        });
        if name == "focus-loss" {
            other.focus();
        }
        write(root, "target-down", b"1");
    }
    let mut captured_batches = 0;
    if let Some(passive) = passive {
        let (terminal, captured) =
            await_value("parent-death native terminal", || passive.try_recv().ok());
        // Kernel process signaling and closing its final stdin handle may
        // be observed in either order. Both follow the verified exit17.
        assert!(matches!(
            terminal.cause(),
            TerminalCause::ParentExited | TerminalCause::InputClosed
        ));
        assert!(terminal.program_clean() && terminal.lease_clean());
        assert!(captured > 0);
        captured_batches = capture_file_count(root);
        record_message(root, "terminal.bin", &Message::Final(terminal));
    }
    let exit = await_value("launcher exit", || {
        launcher.0.as_mut().unwrap().try_wait().unwrap()
    });
    assert_eq!(
        exit.code(),
        Some(if name == "parent-death" { 17 } else { 0 }),
        "launcher log {}",
        root.join("launcher.stderr").display()
    );
    await_value("retained child exit", || {
        (safety.process.wait(0) == 0).then_some(())
    });
    let mut child_exit = u32::MAX;
    assert_ne!(
        unsafe { GetExitCodeProcess(safety.process.raw() as Raw, &mut child_exit) },
        0
    );
    pump();
    let mut receiver_pid = 0;
    assert_ne!(
        unsafe { GetWindowThreadProcessId(target.hwnd, &mut receiver_pid) },
        0
    );
    assert_eq!(receiver_pid, std::process::id());
    let edges = EDGES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let ordered = format!(
        "[{}]",
        edges
            .iter()
            .map(|(code, down)| format!("[{code},{down}]"))
            .collect::<Vec<_>>()
            .join(",")
    );
    write(root, "native-edges.json", ordered.as_bytes());
    let expected = if matches!(name, "pre-arm" | "arm-focus") {
        vec![]
    } else if name == "focus-loss" {
        vec![(42, true), (30, true)]
    } else {
        vec![(42, true), (30, true), (30, false), (42, false)]
    };
    assert_eq!(
        edges, expected,
        "native event order before fixture teardown"
    );
    let marker = fs::read(root.join("active-session.p09")).ok();
    if name == "pre-arm" {
        assert!(marker.is_none());
        assert_eq!(child_exit, 72);
    } else if name == "focus-loss" {
        assert_eq!(marker.as_deref(), Some(b"PNP09S01A".as_slice()));
        assert_eq!(child_exit, 73);
        let Message::Final(terminal) =
            Message::read(&mut fs::File::open(root.join("terminal.bin")).unwrap()).unwrap()
        else {
            unreachable!()
        };
        assert!(!terminal.program_clean() && !terminal.lease_clean());
        assert_eq!(terminal.reply().snapshot().possible_owned(), MASK);
    } else {
        assert_eq!(marker.as_deref(), Some(b"PNP09S01C".as_slice()));
        assert_eq!(
            child_exit,
            if name == "arm-focus" {
                73
            } else if name == "lost-ack" {
                72
            } else {
                0
            }
        );
    }
    if name != "parent-death" {
        let result: Vec<u64> = fs::read_to_string(root.join("result"))
            .unwrap()
            .split_whitespace()
            .map(|word| word.parse().unwrap())
            .collect();
        assert_eq!(result.len(), 3);
        assert_eq!(result[2], 0);
        captured_batches = result[1] as usize;
    }
    assert_eq!(captured_batches, capture_file_count(root));
    if matches!(name, "api-cancel" | "parent-death" | "watchdog") {
        assert!(captured_batches > 0);
    }
    if matches!(name, "watchdog" | "lost-ack") {
        assert!(root.join("launcher-alive-after-cleanup").exists());
    }
    if !matches!(name, "pre-arm" | "arm-focus" | "lost-ack") {
        let Message::Reply(Reply::Edge(reply)) =
            Message::read(&mut File::open(root.join("note-down.bin")).unwrap()).unwrap()
        else {
            unreachable!()
        };
        assert_eq!(reply.delivery(), DeliveryFact::Accepted);
        assert_eq!(reply.snapshot().possible_owned(), MASK);
    }
    let receipt = format!(
        "{{\"case\":\"{name}\",\"child_pid\":{child_pid},\"child_exit\":{child_exit},\"launcher_exit\":{},\"native_edges\":{},\"capture_batches\":{captured_batches},\"human_edges\":0,\"target_survived\":true,\"program_clean\":{},\"lease_clean\":{},\"retained_mask\":{}}}",
        exit.code().unwrap(),
        edges.len(),
        !matches!(name, "focus-loss"),
        !matches!(name, "focus-loss" | "pre-arm"),
        if name == "focus-loss" { MASK } else { 0 }
    );
    write(root, "receipt.json", receipt.as_bytes());
    println!("PN_G9H1_NATIVE_CASE {receipt}");
    drop(safety); // Every assertion ran before any fixture teardown packet.
}

#[test]
#[ignore = "requires owned Windows desktop receivers and built production Neon helper"]
fn native_game_supervisor_owns_capture_output_and_cleanup_after_launcher_exit() {
    assert!(
        PathBuf::from(
            std::env::var_os(EXE).expect("PIANINO_GAME_SUPERVISOR_EXE must name built Neon.exe")
        )
        .is_file()
    );
    let temporary = TestDir::new("game-supervisor-native");
    let base = std::env::var_os("PIANINO_GAME_SUPERVISOR_ARTIFACTS")
        .map_or_else(|| temporary.0.clone(), PathBuf::from);
    assert!(base.is_absolute());
    let base = base.join("cases");
    fs::create_dir(&base).unwrap();
    let target = Window::new(&format!(
        "Majestic G9H1 owned receiver {}",
        std::process::id()
    ));
    TARGET.store(target.hwnd as isize, Ordering::Relaxed);
    let other = Window::new(&format!("G9H1 other owned receiver {}", std::process::id()));
    for name in [
        "pre-arm",
        "arm-focus",
        "api-cancel",
        "parent-death",
        "lost-ack",
        "watchdog",
        "focus-loss",
    ] {
        case(&base.join(name), name, &target, &other);
    }
    TARGET.store(0, Ordering::Relaxed);
}
