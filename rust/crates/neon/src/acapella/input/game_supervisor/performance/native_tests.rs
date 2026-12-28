//! The runner owns both receiver windows; a separate launcher calls the
//! production API, which starts the real application helper. Only the helper
//! owns capture, scoring, scheduling and the durable output lease.
//! Synthetic fixture input never counts as a physical-human/game proof.
use super::{Cause, Error, Finished, protocol::Message as Packet, runtime};
use crate::{
    acapella::{
        game_performance::{Settings, payload::Payload},
        input::{
            supervisor::os::{self, Handle, TIMEOUT},
            windows::{self, WindowInput},
        },
        test_fs::TestDir,
    },
    keys::Mapping,
};
use pianino_assist::fixed::Assignment;
use pianino_midi::Project;
use pianino_preview::practice::{ReviewMode, ReviewOutcome, Session};
use std::{
    ffi::c_void,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    ptr,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

type Raw = *mut c_void;
const FIXTURE: &str =
    "acapella::input::game_supervisor::performance::native_tests::native_launcher_fixture";
const ROLE: &str = "PIANINO_G9F4_FIXTURE_ROOT";
const CASE: &str = "PIANINO_G9F4_FIXTURE_CASE";
const HWND: &str = "PIANINO_G9F4_FIXTURE_HWND";
const RECEIVER_PID: &str = "PIANINO_G9F4_RECEIVER_PID";
const EXE: &str = "PIANINO_GAME_SUPERVISOR_EXE";
const ARTIFACTS: &str = "PIANINO_GAME_PERFORMANCE_HELPER_ARTIFACTS";
const WAIT: Duration = Duration::from_secs(20);
const ADAPTIVE_WAIT: Duration = Duration::from_secs(75);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static OTHER: AtomicIsize = AtomicIsize::new(0);
static EDGES: Mutex<Vec<(u8, bool)>> = Mutex::new(Vec::new());
static OTHER_EDGES: Mutex<Vec<(u8, bool)>> = Mutex::new(Vec::new());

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

extern "system" fn receive(window: Raw, message: u32, wp: usize, lp: isize) -> isize {
    if matches!(message, 0x100 | 0x101 | 0x104 | 0x105) {
        let scan = ((lp as usize >> 16) & 255) as u8;
        if matches!(scan, 2..=11 | 16..=25 | 30..=38 | 42 | 44..=50 | 54) {
            let destination = if window as isize == TARGET.load(Ordering::Relaxed) {
                Some(&EDGES)
            } else if window as isize == OTHER.load(Ordering::Relaxed) {
                Some(&OTHER_EDGES)
            } else {
                None
            };
            if let Some(edges) = destination {
                edges
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .push((scan, matches!(message, 0x100 | 0x104)));
            }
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
fn await_value<T>(what: &str, next: impl FnMut() -> Option<T>) -> T {
    await_value_for(what, WAIT, next)
}
fn await_value_for<T>(what: &str, timeout: Duration, mut next: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + timeout;
    loop {
        pump();
        if let Some(value) = next() {
            return value;
        }
        assert!(Instant::now() < until, "native G9F4 timeout: {what}");
        thread::sleep(Duration::from_millis(2));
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
fn selected(hwnd: u64) -> windows::Selection {
    windows::selectable_windows()
        .unwrap()
        .into_iter()
        .find(|selection| {
            WindowInput::selected(selection).is_ok_and(|target| target.window_id() as u64 == hwnd)
        })
        .expect("exact third-process owned receiver")
}
fn vlq(mut value: u64, bytes: &mut Vec<u8>) {
    let mut encoded = [0; 10];
    let mut at = encoded.len() - 1;
    encoded[at] = (value & 127) as u8;
    value >>= 7;
    while value != 0 {
        at -= 1;
        encoded[at] = (value & 127) as u8 | 128;
        value >>= 7;
    }
    bytes.extend_from_slice(&encoded[at..]);
}

fn fixture_payload() -> Payload {
    // Original technical exercise: a long bass and eight isolated repeated
    // notes. The last repetition belongs to Human, all earlier notes to
    // Program. Its future attack cannot become a miss on an early cancel.
    let mut events = vec![(0, [0x90, 36, 70]), (4500, [0x80, 36, 0])];
    for index in 0..8 {
        let start = 500 + index * 600;
        let duration = if index == 7 { 1 } else { 20 };
        events.push((start, [0x90, 60, 80]));
        events.push((start + duration, [0x80, 60, 0]));
    }
    events.sort_unstable_by_key(|(at, bytes)| (*at, bytes[0]));
    let mut track = vec![0, 255, 81, 3, 0x0f, 0x42, 0x40];
    let mut previous = 0;
    for (at, bytes) in events {
        vlq(at - previous, &mut track);
        track.extend(bytes);
        previous = at;
    }
    vlq(1000, &mut track);
    track.extend([255, 47, 0]);
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x03\xe8MTrk".to_vec();
    bytes.extend((track.len() as u32).to_be_bytes());
    bytes.extend(track);
    let project = Project::new(&bytes).unwrap();
    let song = project.song();
    let record_keys = Mapping::Virtual.record_keys();
    let rows: Vec<_> = song
        .notes
        .iter()
        .enumerate()
        .map(|(index, note)| {
            let (key, modifier, key_position) = record_keys[usize::from(note.pitch)].unwrap();
            Assignment {
                id: index as i64 + 1,
                pitch: i32::from(note.pitch),
                key,
                modifier,
                key_position,
                start_ms: note.start_us as f64 / 1000.0,
                duration_ms: (note.end_us - note.start_us) as f64 / 1000.0,
                owner: i32::from(index != 8),
                auto_supported: true,
            }
        })
        .collect();
    let mut session = Session::new(song, "medium", 100).unwrap();
    session.restart_virtual(100, &rows).unwrap();
    let payload = Payload::capture(
        &project,
        &session,
        &Mapping::Virtual.preparation(),
        Settings {
            document: 77,
            timing: (0.0, 0),
            source_lead_ms: 400,
            max_late_ms: 40,
        },
        false,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(payload.summary().human_notes, 1);
    assert_eq!(payload.summary().accompaniment_notes, 8);
    assert_eq!(payload.summary().program_edges, 16);
    payload
}

fn adaptive_payload() -> Payload {
    let project = Project::new(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/p09/assist-adaptive-exercise.mid"
    )))
    .unwrap();
    let session = Session::new_virtual_adaptive(project.song(), "medium", 100, None).unwrap();
    Payload::capture(
        &project,
        &session,
        &Mapping::Virtual.preparation(),
        Settings {
            document: 77,
            timing: (0., 0),
            source_lead_ms: 400,
            max_late_ms: 40,
        },
        true,
        &AtomicBool::new(false),
    )
    .unwrap()
}

struct Launcher(Child);
impl Drop for Launcher {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

/// These are duplicated capabilities to the exact spawned helper, retained
/// before ARM. Any forced termination/Up below is only fixture teardown,
/// occurs after the recorded result, and cannot repair its cleanup proof.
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
        let mut held = 0u64;
        for &(code, down) in EDGES.lock().unwrap_or_else(|e| e.into_inner()).iter() {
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
                let until = Instant::now() + Duration::from_millis(40);
                while Instant::now() < until {
                    pump();
                    thread::sleep(Duration::from_millis(2));
                }
            }
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn result_json(root: &Path, child_pid: u32, result: &Finished, source_duration_frames: u64) {
    let score = result.progress().score();
    let stats = result.scheduler();
    write(
        root,
        "result.json",
        format!(
            concat!(
                "{{\"schema\":\"pianino.game-performance-helper-native.v4\",",
                "\"launcher_pid\":{},\"child_pid\":{},\"generation\":{},\"document\":{},",
                "\"epoch\":{},\"musical_frame\":{},\"source_duration_frames\":{},\"completed\":{},\"cause\":\"{:?}\",",
                "\"program_clean\":{},\"lease_clean\":{},\"storage_error\":{},",
                "\"output_possible\":{},\"scheduler_total\":{},\"scheduler_processed\":{},",
                "\"scheduler_delivered\":{},\"scheduler_skipped\":{},\"scheduler_restored\":{},",
                "\"deadline_failed\":{},\"score_hits\":{},\"score_miss\":{},",
                "\"detail_captured\":{},\"detail_available\":{},\"failure\":{},",
                "\"physical_input\":false,\"physical_game\":false,\"production_ui_launch\":false}}\n"
            ),
            std::process::id(),
            child_pid,
            result.progress().generation(),
            result.progress().document(),
            result.epoch(),
            result.progress().musical_frame().map_or_else(|| "null".into(), |frame| frame.to_string()),
            source_duration_frames,
            result.outcome() == ReviewOutcome::Completed,
            result.cause(),
            result.program_clean(),
            result.lease_clean(),
            result.storage_error(),
            result.possible_owned(),
            stats.total,
            stats.processed,
            stats.delivered,
            stats.skipped,
            stats.restored,
            stats.deadline_failed,
            score.results.hits(),
            score.results.miss,
            result.detail_captured(),
            result.detail_available(),
            result.failure().is_some(),
        )
        .as_bytes(),
    );
}

#[test]
fn native_launcher_fixture() {
    let Some(root) = std::env::var_os(ROLE).map(PathBuf::from) else {
        return;
    };
    let case = std::env::var(CASE).unwrap();
    let hwnd = std::env::var(HWND).unwrap().parse().unwrap();
    let selection = selected(hwnd);
    let adaptive = matches!(case.as_str(), "adaptive" | "adaptive-partial");
    let payload = if adaptive {
        adaptive_payload()
    } else {
        fixture_payload()
    };
    let summary = payload.summary();
    let contract = payload.review_contract();
    write(&root, "payload.bin", payload.bytes());
    let plans = contract
        .fixture_allowed_plans()
        .iter()
        .map(|plan| {
            format!(
                "\"{}\"",
                hex(&crate::review_archive::canonical_plan_bytes(plan).unwrap())
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let edges = contract.fixture_program_edges().map_or_else(
        || "null".into(),
        |counts| {
            format!(
                "[{}]",
                counts
                    .iter()
                    .map(|row| format!("{row:?}"))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        },
    );
    write(&root, "plan-variants.json", format!(
        "{{\"schema\":\"pianino.game-performance-plan-variants.v1\",\"plans_hex\":[{plans}],\"program_edges\":{edges}}}\n"
    ).as_bytes());
    let digest: String = summary
        .digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    write(
        &root,
        "source-binding.txt",
        format!(
            "{} {digest} {} {} {} {} {}\n",
            summary.document,
            summary.source_duration_frames,
            hex(&summary.source_digest),
            hex(&summary.project_digest),
            hex(&summary.input_digest),
            hex(&summary.review_plan_digest)
        )
        .as_bytes(),
    );
    let prepared = runtime::prepare_executable(
        &root.join("profile"),
        &selection,
        payload,
        true,
        &PathBuf::from(std::env::var_os(EXE).expect("built production Neon executable")),
        Stdio::from(fs::File::create(root.join("child-timing.log")).unwrap()),
    )
    .unwrap();
    assert_eq!(prepared.summary(), summary);
    write(&root, "binding.bin", &prepared.fixture_binding_bytes());
    assert!(prepared.target_current());
    let child_pid = prepared.child_pid();
    let receiver_pid = std::env::var(RECEIVER_PID).unwrap().parse().unwrap();
    // The runner is a known live test-owned receiver. Only this fixture
    // retains it by PID; production preparation already retained its target.
    let receiver = Handle::received(unsafe { OpenProcess(0x0010_1040, 0, receiver_pid) } as u64)
        .expect("retain owned receiver process for fixture teardown capabilities");
    let (process, cancel) = prepared.fixture_caps(&receiver).unwrap();
    write(
        &root,
        "caps",
        format!("{child_pid} {process} {cancel}\n").as_bytes(),
    );
    wait_file(&root, "continue");
    if matches!(case.as_str(), "pre-arm" | "stale-arm") {
        let mut digest = summary.digest;
        if case == "stale-arm" {
            digest[0] ^= 1;
        }
        let error = match prepared.arm(case != "pre-arm", digest) {
            Ok(_) => panic!("pre-arm refusal expected"),
            Err(error) => error,
        };
        assert_eq!(
            error.error,
            if case == "pre-arm" {
                Error::Cancelled
            } else {
                Error::Identity
            }
        );
        assert!(!error.output_possible);
        assert!(error.final_result.is_none());
        assert!(!root.join("profile/active-session.p09").exists());
        write(
            &root,
            "result.json",
            format!(
                concat!(
                    "{{\"schema\":\"pianino.game-performance-helper-native.v4\",",
                    "\"launcher_pid\":{},\"child_pid\":{},\"pre_arm_refused\":true,",
                    "\"output_possible\":false,\"terminal_claimed\":false,",
                    "\"physical_input\":false,\"physical_game\":false,\"production_ui_launch\":false}}\n"
                ),
                std::process::id(),
                child_pid
            )
            .as_bytes(),
        );
        return;
    }
    let run = prepared.arm(true, summary.digest).unwrap();
    write(&root, "armed", b"1");
    let deadline = Instant::now() + if adaptive { ADAPTIVE_WAIT } else { WAIT };
    let mut source_changed = false;
    let mut progress_seen = false;
    let mut initial_expected_seen = false;
    let mut adaptive_cancel = None;
    let mut positions = Vec::new();
    let mut progress_bytes = Vec::new();
    let result = loop {
        if let Some(result) = run.finished() {
            break result;
        }
        if let Some(progress) = run.read_progress() {
            assert_eq!(progress.document(), summary.document);
            assert_eq!(progress.score().results.hits(), 0);
            progress_seen = true;
            initial_expected_seen |= progress.expected_attacks() == summary.expected_attacks;
            if positions
                .last()
                .is_none_or(|&(sequence, _)| sequence != progress.sequence())
            {
                positions.push((progress.sequence(), progress.musical_frame()));
                progress_bytes.extend(Packet::Progress(progress).encode());
            }
            if case == "partial" && progress.score().results.miss == 1 {
                assert!(progress.musical_frame().unwrap() < summary.source_duration_frames as i64);
                break run.cancel_and_wait().unwrap();
            }
            if case == "adaptive-partial" && progress.expected_attacks() < summary.expected_attacks
            {
                // This is an actual child Progress after the scorer and
                // scheduler admitted their changed future plan. The parent
                // supplies no level, clock or Human event to cause it.
                assert!(initial_expected_seen);
                assert!(progress.score().results.miss > 0);
                assert!((progress.score().results.miss as usize) < progress.expected_attacks());
                assert!(progress.musical_frame().unwrap() < summary.source_duration_frames as i64);
                write(
                    &root,
                    "adaptive-cancel-progress.bin",
                    &Packet::Progress(progress).encode(),
                );
                adaptive_cancel = Some(progress);
                break run.cancel_and_wait().unwrap();
            }
        }
        if case == "cancel" && root.join("trigger").exists() {
            break run.cancel_and_wait().unwrap();
        }
        if case == "source-change" && root.join("trigger").exists() && !source_changed {
            let mut changed = summary.digest;
            changed[0] ^= 1;
            assert_eq!(run.pulse(changed, Instant::now()), Err(Error::Identity));
            source_changed = true;
        } else if case != "watchdog" && !source_changed {
            // The owner thread supplies real progress. Reader/writer
            // threads never pulse this independent watchdog on its behalf.
            let _ = run.pulse(summary.digest, Instant::now());
        }
        assert!(Instant::now() < deadline, "performance terminal result");
        thread::sleep(Duration::from_millis(5));
    };
    // Retain the child's exact terminal observation before asserting the
    // expected case. A failed native case must not erase its real cause,
    // scheduler position or guarded-cleanup evidence.
    write(
        &root,
        "result.bin",
        &Packet::Finished(result.clone()).encode(),
    );
    result_json(&root, child_pid, &result, summary.source_duration_frames);
    let progress_text: String = positions
        .iter()
        .map(|(sequence, frame)| {
            format!(
                "{sequence},{}\n",
                frame.map_or_else(|| "null".into(), |frame| frame.to_string())
            )
        })
        .collect();
    write(&root, "progress.txt", progress_text.as_bytes());
    write(&root, "progress.bin", &progress_bytes);
    write(
        &root,
        "terminal.txt",
        format!("{result:#?}\ntransport_failure={:?}\n", run.failure()).as_bytes(),
    );
    println!(
        "{case} returned {result:#?}; transport_failure={:?}",
        run.failure()
    );
    assert!(
        progress_seen,
        "child progress was observable before terminal"
    );
    assert!(
        positions
            .iter()
            .any(|(_, frame)| frame.is_some_and(|frame| frame < 0)),
        "actual child pre-roll was observed"
    );
    assert!(result.progress().musical_frame().is_some());
    assert_eq!(result.progress().document(), summary.document);
    assert_eq!(result.progress().score().results.hits(), 0);
    let has_detail = matches!(
        case.as_str(),
        "normal" | "partial" | "adaptive" | "adaptive-partial"
    );
    assert_eq!(result.detail_available(), has_detail);
    let publication = crate::acapella::game_performance_live::archive::publish(
        &result,
        summary,
        &contract,
        Some(
            &crate::acapella::game_performance_live::archive::Destination {
                root: root.join("Practice"),
                title: "Game Assist native exercise".into(),
            },
        ),
    );
    if has_detail {
        assert!(matches!(
            publication,
            crate::acapella::game_performance_live::archive::Publication::Saved { .. }
        ));
    } else {
        assert_eq!(
            publication,
            crate::acapella::game_performance_live::archive::Publication::Unavailable
        );
        assert!(!root.join("Practice").exists());
    }
    // Empty interruptions cannot invent events. The separate partial case
    // cancels after an actual Miss but before the unchanged source end.
    assert_eq!(result.detail_captured(), has_detail);
    // The raw result and any real partial archive are already retained.
    // Report a deadline/interruption before checking a completed adaptation.
    if matches!(case.as_str(), "normal" | "adaptive") {
        assert_eq!(result.outcome(), ReviewOutcome::Completed);
        assert_eq!(result.cause(), Cause::Completed);
    } else if case == "adaptive-partial" {
        assert_eq!(result.outcome(), ReviewOutcome::Interrupted);
        assert_eq!(result.cause(), Cause::Cancelled);
    }
    if adaptive {
        let detail = result.review().unwrap().unwrap();
        let plan = &detail.snapshot.plan;
        assert_eq!(plan.mode, ReviewMode::GameAdaptive);
        contract.validate_review_plan(plan).unwrap();
        assert!(
            plan.phrases
                .iter()
                .any(|phrase| phrase.level < plan.ceiling)
        );
        assert_ne!(
            crate::review_archive::plan_identity(plan).unwrap(),
            summary.review_plan_digest
        );
        assert_eq!(
            result.progress().expected_attacks(),
            contract.expected_attacks(plan).unwrap()
        );
        assert_eq!(
            result.scheduler().total,
            contract.program_edges(plan).unwrap()
        );
        if case == "adaptive-partial" {
            let trigger = adaptive_cancel.expect("actual changed child progress before cancel");
            assert_eq!(detail.snapshot.outcome, ReviewOutcome::Interrupted);
            assert_eq!(
                result.progress().expected_attacks(),
                trigger.expected_attacks()
            );
            assert_eq!(result.progress().score(), trigger.score());
            assert!(result.progress().sequence() > trigger.sequence());
            assert!(result.progress().musical_frame().unwrap() >= trigger.musical_frame().unwrap());
            assert!(result.scheduler().delivered > 0);
            assert!(result.scheduler().delivered < result.scheduler().total);
            assert_eq!(result.scheduler().processed, result.scheduler().delivered);
            assert!(!result.scheduler().deadline_failed);
            assert!(result.failure().is_none());
            assert!(!root.join("Practice/Records").exists());
            assert!(!root.join("Practice/practice.pnh").exists());
        }
    } else {
        assert_eq!(result.scheduler().total, summary.program_edges);
    }
    if matches!(case.as_str(), "normal" | "adaptive") {
        assert!(
            result.progress().musical_frame().unwrap() >= summary.source_duration_frames as i64
        );
        assert_eq!(
            result.progress().score().results.miss as usize,
            result.progress().expected_attacks()
        );
    } else {
        assert_eq!(result.outcome(), ReviewOutcome::Interrupted);
        if case != "adaptive-partial" {
            assert_eq!(
                result.progress().score().results.miss,
                u32::from(case == "partial")
            );
        }
        if matches!(case.as_str(), "partial" | "adaptive-partial") {
            assert!(
                result.progress().musical_frame().unwrap() < summary.source_duration_frames as i64
            );
        }
        assert_eq!(
            result.cause(),
            match case.as_str() {
                "cancel" | "partial" | "adaptive-partial" | "source-change" => Cause::Cancelled,
                "watchdog" => Cause::Watchdog,
                "focus-loss" => Cause::Coordinator,
                _ => panic!("unknown native case"),
            }
        );
    }
    if case == "source-change" {
        assert_eq!(run.failure(), Some(Error::Identity));
    } else {
        assert!(run.failure().is_none());
    }
}

fn held_mask(edges: &[(u8, bool)]) -> u64 {
    let mut held = 0u64;
    for &(code, down) in edges {
        let bit = 1u64 << code;
        if down {
            assert_eq!(held & bit, 0, "duplicate Program Down");
            held |= bit;
        } else {
            assert_ne!(held & bit, 0, "Up without an observed owned Down");
            held &= !bit;
        }
    }
    held
}
fn record_edges(root: &Path, name: &str, edges: &[(u8, bool)]) {
    write(
        root,
        name,
        edges
            .iter()
            .map(|(code, down)| format!("{code},{}\n", u8::from(*down)))
            .collect::<String>()
            .as_bytes(),
    );
}

#[test]
#[ignore = "requires an owned Windows desktop receiver and the built production helper"]
fn native_performance_helper_preserves_results_and_cleans_up_independently() {
    let temporary = TestDir::new("game-performance-helper-native");
    let base = std::env::var_os(ARTIFACTS).map_or_else(|| temporary.0.clone(), PathBuf::from);
    let executable =
        PathBuf::from(std::env::var_os(EXE).expect("built production Neon executable"));
    assert!(base.is_absolute() && executable.is_file());
    fs::create_dir_all(&base).unwrap();
    let target = Window::new(&format!(
        "Majestic performance helper receiver {}",
        std::process::id()
    ));
    TARGET.store(target.hwnd as isize, Ordering::Relaxed);
    let other = Window::new(&format!(
        "Other owned performance helper window {}",
        std::process::id()
    ));
    OTHER.store(other.hwnd as isize, Ordering::Relaxed);
    for case in [
        "normal",
        "partial",
        "cancel",
        "focus-loss",
        "source-change",
        "watchdog",
        "pre-arm",
        "stale-arm",
        "adaptive",
        "adaptive-partial",
    ] {
        let root = base.join(case);
        fs::create_dir(&root).unwrap();
        write(
            &root,
            "receiver-pid.txt",
            std::process::id().to_string().as_bytes(),
        );
        EDGES.lock().unwrap_or_else(|e| e.into_inner()).clear();
        OTHER_EDGES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        target.focus();
        let mut launcher = Launcher(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", FIXTURE, "--nocapture", "--test-threads=1"])
                .env(ROLE, &root)
                .env(CASE, case)
                .env(HWND, (target.hwnd as usize).to_string())
                .env(RECEIVER_PID, std::process::id().to_string())
                .env(EXE, &executable)
                .stdin(Stdio::null())
                .stdout(fs::File::create(root.join("launcher.stdout.log")).unwrap())
                .stderr(fs::File::create(root.join("launcher.stderr.log")).unwrap())
                .spawn()
                .unwrap(),
        );
        wait_file(&root, "caps");
        let caps: Vec<u64> = fs::read_to_string(root.join("caps"))
            .unwrap()
            .split_whitespace()
            .map(|value| value.parse().unwrap())
            .collect();
        assert_eq!(caps.len(), 3);
        let safety = ChildSafety {
            process: Handle::received(caps[1]).unwrap(),
            cancel: Handle::received(caps[2]).unwrap(),
            target: target.hwnd,
        };
        assert_eq!(u64::from(os::process_id(safety.process.raw())), caps[0]);
        assert_ne!(caps[0], u64::from(launcher.0.id()));
        assert_ne!(caps[0], u64::from(std::process::id()));
        write(&root, "continue", b"1");
        let pre_arm = matches!(case, "pre-arm" | "stale-arm");
        if !pre_arm {
            await_value("first actual Program Down", || {
                EDGES
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .iter()
                    .any(|(_, down)| *down)
                    .then_some(())
            });
            if matches!(case, "cancel" | "source-change") {
                write(&root, "trigger", b"1");
            } else if case == "focus-loss" {
                other.focus();
            }
        }
        let status = await_value_for(
            "launcher terminal result",
            if matches!(case, "adaptive" | "adaptive-partial") {
                ADAPTIVE_WAIT
            } else {
                WAIT
            },
            || launcher.0.try_wait().unwrap(),
        );
        await_value("real helper process exit", || {
            (safety.process.wait(0) != TIMEOUT).then_some(())
        });
        // Flush final window messages before taking the immutable proof
        // snapshot. Any later fixture teardown stays outside these files.
        let until = Instant::now() + Duration::from_millis(40);
        while Instant::now() < until {
            pump();
            thread::sleep(Duration::from_millis(2));
        }
        let received = EDGES.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let other_received = OTHER_EDGES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        record_edges(&root, "received.txt", &received);
        record_edges(&root, "other-received.txt", &other_received);
        let mut exit = 0;
        assert_ne!(
            unsafe { GetExitCodeProcess(safety.process.raw() as Raw, &mut exit) },
            0
        );
        write(&root, "helper-exit.txt", exit.to_string().as_bytes());
        assert!(
            status.success(),
            "{case}: inspect retained terminal and launcher stdout/stderr"
        );
        assert!(
            other_received.is_empty(),
            "Program never writes to the other window"
        );
        let lease_path = root.join("profile/active-session.p09");
        if pre_arm {
            assert!(received.is_empty());
            assert!(!lease_path.exists());
            assert!(!root.join("result.bin").exists());
            assert_eq!(exit, 72);
        } else {
            let bytes = fs::read(root.join("result.bin")).unwrap();
            let Packet::Finished(result) = Packet::read(&mut Cursor::new(bytes)).unwrap() else {
                panic!("exact returned terminal packet")
            };
            assert_eq!(result.progress().document(), 77);
            assert_eq!(result.progress().score().results.hits(), 0);
            let lease = fs::read(lease_path).unwrap();
            if matches!(case, "normal" | "adaptive") {
                assert_eq!(exit, 0);
                if case == "normal" {
                    assert_eq!(received.len(), 16);
                }
                assert_eq!(result.scheduler().delivered, received.len());
                assert_eq!(result.scheduler().delivered, result.scheduler().total);
                assert_eq!(result.outcome(), ReviewOutcome::Completed);
            } else if case == "focus-loss" {
                assert_eq!(exit, 73);
                assert_eq!(received.len(), 1);
                assert_eq!(result.scheduler().delivered, 1);
                assert_ne!(result.possible_owned(), 0);
                assert_eq!(held_mask(&received), result.possible_owned());
                assert!(!result.lease_clean());
                assert!(lease.starts_with(b"PNP09S01A"));
            } else {
                assert_eq!(exit, 72);
                assert_eq!(result.outcome(), ReviewOutcome::Interrupted);
                if case == "partial" {
                    assert_eq!(received.len(), 16);
                    assert_eq!(result.scheduler().delivered, 16);
                    assert!(result.detail_available());
                } else if case == "adaptive-partial" {
                    let delivered = result.scheduler().delivered;
                    assert!(delivered > 0 && delivered < result.scheduler().total);
                    assert_eq!(result.scheduler().processed, delivered);
                    assert!(received.len() >= delivered);
                    let pending = held_mask(&received[..delivered]);
                    assert_eq!(received.len(), delivered + pending.count_ones() as usize);
                    assert!(received[delivered..].iter().all(|(_, down)| !down));
                    assert_eq!(result.cause(), Cause::Cancelled);
                    assert!(!result.scheduler().deadline_failed);
                    assert!(result.failure().is_none());
                    assert!(result.detail_available());
                } else if case != "watchdog" {
                    assert_eq!(received.len(), 2);
                    assert_eq!(result.scheduler().delivered, 1);
                }
            }
            if case != "focus-loss" {
                assert_eq!(held_mask(&received), 0);
                assert!(result.program_clean() && result.lease_clean());
                assert_eq!(lease, b"PNP09S01C");
            }
        }
        drop(safety);
        drop(launcher);
    }
}
