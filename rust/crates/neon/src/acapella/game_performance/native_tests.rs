//! Native integration proof on an owned receiver. The production coordinator,
//! Source hook, GameWriter and durable lease execute in a separate test child.
//! Synthetic SendInput is never promoted to a human scoring event. This is
//! not a production Studio launcher or a physical/game acceptance test.
use super::*;
use crate::{
    acapella::{
        game_clock::tests::fixture_complete,
        input::{game_supervisor::LaunchGeneration, windows::WindowInput},
        test_fs::TestDir,
    },
    keys::Mapping,
};
use pianino_preview::practice::ReviewOutcome;
use std::{
    ffi::c_void,
    fs,
    path::PathBuf,
    process::{Child, Command as ProcessCommand, Stdio},
    ptr,
    sync::{
        Mutex,
        atomic::{AtomicIsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

type Raw = *mut c_void;
const ROOT: &str = "PIANINO_GAME_PERFORMANCE_ROOT";
const TARGET_ENV: &str = "PIANINO_GAME_PERFORMANCE_TARGET";
const FIXTURE: &str = "acapella::game_performance::native_tests::native_child";
const WAIT: Duration = Duration::from_secs(15);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static EDGES: Mutex<Vec<(u8, bool)>> = Mutex::new(Vec::new());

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
struct Message {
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
    fn SetFocus(window: Raw) -> Raw;
    fn GetForegroundWindow() -> Raw;
    fn PeekMessageW(message: *mut Message, window: Raw, first: u32, last: u32, remove: u32) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn SendInput(count: u32, input: *const Input, bytes: i32) -> u32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Raw;
}

extern "system" fn receive(window: Raw, message: u32, wp: usize, lp: isize) -> isize {
    if window as isize == TARGET.load(Ordering::Relaxed)
        && matches!(message, 0x100 | 0x101 | 0x104 | 0x105)
    {
        let scan = ((lp as usize >> 16) & 255) as u8;
        if matches!(scan, 2..=11 | 16..=25 | 30..=38 | 42 | 44..=50) {
            EDGES
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push((scan, matches!(message, 0x100 | 0x104)));
        }
    }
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
        assert_ne!(
            unsafe {
                RegisterClassW(&Class {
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
                })
            },
            0
        );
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
        await_value("owned window focus", || {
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
    let mut message = Message::default();
    while unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, 1) } != 0 {
        unsafe { DispatchMessageW(&message) };
    }
}
fn await_value<T>(name: &str, mut read: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + WAIT;
    loop {
        pump();
        if let Some(value) = read() {
            return value;
        }
        assert!(Instant::now() < until, "native coordinator timeout: {name}");
        thread::sleep(Duration::from_millis(1));
    }
}

struct ChildGuard {
    child: Child,
    root: PathBuf,
    target: Raw,
}
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = fs::write(self.root.join("cancel"), b"1");
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            pump();
            if self.child.try_wait().is_ok_and(|status| status.is_some()) {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        if self.child.try_wait().is_ok_and(|status| status.is_none()) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        // Only fixture teardown after the recorded final receipt. It cannot
        // change the coordinator's possible ledger or the durable ACTIVE mark.
        let mut held = 0u64;
        for &(code, down) in EDGES
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
        {
            if down {
                held |= 1 << code;
            } else {
                held &= !(1 << code);
            }
        }
        if held != 0 {
            unsafe {
                SetForegroundWindow(self.target);
                SetFocus(self.target);
            }
            if unsafe { GetForegroundWindow() } == self.target {
                for code in 0..64 {
                    if held & (1 << code) != 0 {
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
                for _ in 0..20 {
                    pump();
                    thread::sleep(Duration::from_millis(1));
                }
            }
        }
    }
}

#[test]
fn native_child() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
        return;
    };
    let hwnd: isize = std::env::var(TARGET_ENV).unwrap().parse().unwrap();
    let (song, session, _) = fixture_complete(0.0, false, 1000, false);
    let prepared = Prepared::new(
        session,
        Arc::new(song),
        &Mapping::Virtual.preparation(),
        Settings {
            document: 77,
            timing: (0.0, 0),
            source_lead_ms: 400,
            max_late_ms: 40,
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    let target = WindowInput::capture(hwnd).unwrap();
    let mut run = Native::arm(
        prepared,
        &root.join("profile"),
        target,
        LaunchGeneration::fixture(91),
        true,
    )
    .unwrap();
    let context = run.context();
    fs::write(root.join("armed"), b"1").unwrap();
    let deadline = Instant::now() + WAIT;
    let observation_start = Instant::now();
    let mut previous_poll = observation_start;
    let mut poll_count = 0u64;
    let mut max_gap_ns = 0u128;
    let mut max_poll_ns = 0u128;
    let mut last_poll_ns = 0u128;
    let mut poll_error = None;
    let mut previous_watermark = None;
    let mut max_frontier_step_ns = 0u64;
    let mut max_capture_age_ns = 0u64;
    let reason = loop {
        if root.join("cancel").exists() {
            break EndReason::Cancelled;
        }
        let before = Instant::now();
        max_gap_ns = max_gap_ns.max(before.duration_since(previous_poll).as_nanos());
        previous_poll = before;
        poll_count += 1;
        let result = run.poll(context);
        last_poll_ns = before.elapsed().as_nanos();
        max_poll_ns = max_poll_ns.max(last_poll_ns);
        if let Some(observation) = run.clock_observation() {
            if let Some(previous) = previous_watermark {
                max_frontier_step_ns =
                    max_frontier_step_ns.max(observation.watermark_ns.saturating_sub(previous));
            }
            previous_watermark = Some(observation.watermark_ns);
            max_capture_age_ns = max_capture_age_ns.max(
                observation
                    .last_clock_ns
                    .saturating_sub(observation.watermark_ns),
            );
        }
        match result {
            Ok(true) => break EndReason::Normal,
            Ok(false) => {}
            Err(error) => {
                poll_error = Some(error);
                break EndReason::Fault;
            }
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    };
    let clock = run.clock_observation();
    let closed = run.close(context, reason);
    // Keep exact failure text and observed scheduling gaps even when the
    // parent rejects this take. These diagnostics never relax the 40 ms
    // deadline or turn an interrupted native run into an accepted one.
    let mut diagnostics = format!(
        "elapsed_ns={}\npoll_count={}\nmax_poll_gap_ns={}\nmax_poll_duration_ns={}\nlast_poll_duration_ns={}\npoll_error={:?}\nclose_failure={:?}\n",
        observation_start.elapsed().as_nanos(),
        poll_count,
        max_gap_ns,
        max_poll_ns,
        last_poll_ns,
        poll_error,
        closed.failure,
    );
    if let Some(clock) = clock {
        diagnostics.push_str(&format!(
            "start_at_ns={}\nlast_watermark_ns={}\nlast_clock_ns={}\nnext_event_frame={:?}\nmax_due_lag_frames={}\nmax_frontier_step_ns={}\nmax_capture_age_ns={}\n",
            clock.start_at_ns,
            clock.watermark_ns,
            clock.last_clock_ns,
            clock.next_event_frame,
            clock.max_due_lag_frames,
            max_frontier_step_ns,
            max_capture_age_ns,
        ));
    }
    fs::write(root.join("poll-observation.txt"), diagnostics).unwrap();
    let completed = closed.take.outcome == ReviewOutcome::Completed;
    if let Some(snapshot) = &closed.take.snapshot {
        snapshot.validate().unwrap();
    }
    fs::write(
        root.join("result.json"),
        format!(
            concat!(
                "{{\"schema\":\"pianino.game-performance-native.v1\",",
                "\"child_pid\":{},\"completed\":{},\"program_clean\":{},\"lease_clean\":{},",
                "\"output_possible\":{},\"scheduler_total\":{},\"scheduler_delivered\":{},",
                "\"scheduler_skipped\":{},\"scheduler_restored\":{},\"deadline_failed\":{},",
                "\"score_hits\":{},\"score_miss\":{},\"failure\":{},\"physical_input\":false,",
                "\"physical_game\":false,\"production_ui_launch\":false}}\n"
            ),
            std::process::id(),
            completed,
            closed.output.program_clean(),
            closed.output.lease_clean(),
            closed.output.possible_owned(),
            closed.scheduler.total,
            closed.scheduler.delivered,
            closed.scheduler.skipped,
            closed.scheduler.restored,
            closed.scheduler.deadline_failed,
            closed.take.session.score().results.hits(),
            closed.take.session.score().results.miss,
            closed.failure.is_some()
        ),
    )
    .unwrap();
}

#[test]
#[ignore = "requires an owned Windows desktop receiver; sends only to the fixture window"]
fn native_fixed_game_performance_completes_cancels_and_rejects_focus_loss() {
    let temporary = TestDir::new("game-performance-native");
    let base = std::env::var_os("PIANINO_GAME_PERFORMANCE_ARTIFACTS")
        .map_or_else(|| temporary.0.clone(), PathBuf::from);
    assert!(base.is_absolute());
    fs::create_dir_all(&base).unwrap();
    let target = Window::new(&format!(
        "Majestic fixed Assist receiver {}",
        std::process::id()
    ));
    TARGET.store(target.hwnd as isize, Ordering::Relaxed);
    let other = Window::new(&format!(
        "Other owned fixed Assist window {}",
        std::process::id()
    ));
    for case in ["normal", "cancel", "focus-loss"] {
        let root = base.join(case);
        fs::create_dir(&root).unwrap();
        fs::write(
            root.join("receiver-pid.txt"),
            std::process::id().to_string(),
        )
        .unwrap();
        EDGES
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
        target.focus();
        let child = ProcessCommand::new(std::env::current_exe().unwrap())
            .args(["--exact", FIXTURE, "--nocapture", "--test-threads=1"])
            .env(ROOT, &root)
            .env(TARGET_ENV, (target.hwnd as isize).to_string())
            .stdin(Stdio::null())
            .stdout(fs::File::create(root.join("stdout.log")).unwrap())
            .stderr(fs::File::create(root.join("stderr.log")).unwrap())
            .spawn()
            .unwrap();
        let mut guard = ChildGuard {
            child,
            root: root.clone(),
            target: target.hwnd,
        };
        await_value("actual first Program Down", || {
            let received = EDGES
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone();
            if received.iter().any(|(_, down)| *down) {
                return Some(());
            }
            if let Some(status) = guard.child.try_wait().unwrap() {
                pump();
                let received = EDGES
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .clone();
                if received.iter().any(|(_, down)| *down) {
                    return Some(());
                }
                fs::write(
                    root.join("received.txt"),
                    received
                        .iter()
                        .map(|(key, down)| format!("{key},{}\n", u8::from(*down)))
                        .collect::<String>(),
                )
                .unwrap();
                panic!(
                    "{case}: coordinator exited before its first Program Down ({status}); retained result: {}",
                    fs::read_to_string(root.join("result.json"))
                        .unwrap_or_else(|error| format!("unavailable: {error}")),
                );
            }
            None
        });
        if case == "cancel" {
            fs::write(root.join("cancel"), b"1").unwrap();
        }
        if case == "focus-loss" {
            other.focus();
        }
        let status = await_value("coordinator child exit", || guard.child.try_wait().unwrap());
        assert!(
            status.success(),
            "{case}: read the retained child stdout/stderr"
        );
        let result = fs::read_to_string(root.join("result.json")).unwrap();
        let received = EDGES
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        fs::write(
            root.join("received.txt"),
            received
                .iter()
                .map(|(key, down)| format!("{key},{}\n", u8::from(*down)))
                .collect::<String>(),
        )
        .unwrap();
        if case == "normal" {
            assert!(result.contains("\"completed\":true"), "{result}");
            assert!(result.contains("\"program_clean\":true"));
            assert!(result.contains("\"lease_clean\":true"));
            assert!(result.contains("\"score_hits\":0"));
            assert!(result.contains("\"score_miss\":1"));
            assert!(result.contains("\"scheduler_delivered\":16"));
            assert_eq!(received.len(), 16);
        } else {
            assert!(result.contains("\"completed\":false"), "{result}");
            assert!(received.iter().filter(|(_, down)| *down).count() <= 2);
            if case == "cancel" {
                assert!(result.contains("\"program_clean\":true"), "{result}");
                assert!(result.contains("\"lease_clean\":true"), "{result}");
            } else {
                assert!(result.contains("\"failure\":true"), "{result}");
            }
        }
        drop(guard);
    }
    TARGET.store(0, Ordering::Relaxed);
}
