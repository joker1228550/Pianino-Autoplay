//! Actual Windows observation against a process owned by this fixture.
//! Only the controller sends tagged synthetic input. The product uses its
//! ordinary Selection, retained WindowInput, manual Job, lease and Strip.
//! No game, profile helper, voice, PCM, endpoint or production CI bypass.
#[path = "manual_admission_tests.rs"]
mod manual_admission_tests;

use super::*;
use crate::win::{DispatchMessageW, IsWindowVisible, Msg, SendMessageW, TranslateMessage};
use pianino_assist::majestic::{self, Tempo};
use pianino_midi::Project;
use pianino_neon::acapella::{
    input::windows::selectable_windows,
    manual_only::State as GuideState,
    midi_only::MidiCommands,
    recovery::{self, RecoveryState},
    voice_key::PhysicalKey,
};
use std::{
    cell::Cell,
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

const TARGET_TEST: &str =
    "win::game::acapella::controls::manual_target_tests::owned_manual_target_process";
const ACTIVATE: u32 = 0x8000 + 291;
const TEST_KEYS: [u16; 6] = [0x14, 0x16, 0x2a, 0x3c, 0x3d, 0x3e];

#[repr(C)]
#[derive(Clone, Copy)]
struct KeyboardInput {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MouseInput {
    dx: i32,
    dy: i32,
    data: u32,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
union PacketData {
    keyboard: KeyboardInput,
    mouse: MouseInput,
}

#[repr(C)]
struct Packet {
    kind: u32,
    data: PacketData,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> Handle;
    fn GetWindowThreadProcessId(hwnd: Handle, pid: *mut u32) -> u32;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn AllowSetForegroundWindow(pid: u32) -> i32;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn GetMessageExtraInfo() -> isize;
    fn GetSystemMetrics(index: i32) -> i32;
    fn GetClientRect(hwnd: Handle, rect: *mut Rect) -> i32;
    fn UpdateWindow(hwnd: Handle) -> i32;
    fn GetDC(hwnd: Handle) -> Handle;
    fn ReleaseDC(hwnd: Handle, dc: Handle) -> i32;
    fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
    fn PeekMessageW(message: *mut Msg, hwnd: Handle, first: u32, last: u32, remove: u32) -> i32;
    fn SendInput(count: u32, packets: *const Packet, bytes: i32) -> u32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn BitBlt(
        dst: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        source: Handle,
        source_x: i32,
        source_y: i32,
        operation: u32,
    ) -> i32;
}

thread_local! {
    static TARGET_LOG: RefCell<Option<File>> = const { RefCell::new(None) };
    static TARGET_LOG_FAILED: Cell<bool> = const { Cell::new(false) };
    static TARGET_WINDOWS: Cell<[Handle; 2]> = const { Cell::new([0, 0]) };
    static CONTROLLER_PID: Cell<u32> = const { Cell::new(0) };
}

extern "system" fn target_proc(hwnd: Handle, message: u32, wp: usize, lp: isize) -> isize {
    if matches!(message, 0x100 | 0x101 | 0x104 | 0x105) {
        let extra = unsafe { GetMessageExtraInfo() };
        TARGET_LOG.with(|slot| {
            if let Some(log) = slot.borrow_mut().as_mut()
                && writeln!(log, "{hwnd}\t{message}\t{wp}\t{lp}\t{extra}").is_err()
            {
                TARGET_LOG_FAILED.set(true);
            }
        });
        return 0;
    }
    if message == ACTIVATE {
        if let Some(&window) = TARGET_WINDOWS.get().get(wp) {
            // Both handles belong to this fixture's current process. No
            // global focus policy, input attachment or game is involved.
            unsafe {
                ShowWindow(window, 5);
                SetForegroundWindow(window);
                SetFocus(window);
                AllowSetForegroundWindow(CONTROLLER_PID.get());
            }
        }
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, message, wp, lp) }
}

fn pump() {
    let mut message = Msg::default();
    while unsafe { PeekMessageW(&mut message, 0, 0, 0, 1) } != 0 {
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

fn new_file(path: &Path) -> File {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap()
}

#[test]
#[ignore = "child fixture; invoked only by the isolated owned-target test"]
fn owned_manual_target_process() {
    let root = PathBuf::from(std::env::var_os("PIANINO_MANUAL_NATIVE_DIR").unwrap());
    let nonce = std::env::var("PIANINO_MANUAL_TARGET_NONCE").unwrap();
    let controller: u32 = std::env::var("PIANINO_MANUAL_CONTROLLER_PID")
        .unwrap()
        .parse()
        .unwrap();
    assert!(root.is_absolute() && root.is_dir());
    assert!(!nonce.is_empty() && nonce.len() < 80 && nonce.bytes().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(controller, std::process::id());
    CONTROLLER_PID.set(controller);
    TARGET_LOG.with(|slot| slot.replace(Some(new_file(&root.join("target.tsv")))));
    let name = wide(&format!("Pianino.OwnedManual.{nonce}"));
    let module = unsafe { GetModuleHandleW(null()) };
    let class = Class {
        size: size_of::<Class>() as u32,
        style: 0,
        proc: target_proc,
        cls: 0,
        extra: 0,
        module,
        icon: 0,
        cursor: unsafe { LoadCursorW(0, 32512) },
        background: 6,
        menu: null(),
        name: name.as_ptr(),
        small: 0,
    };
    assert_ne!(unsafe { RegisterClassExW(&class) }, 0);
    let width = (unsafe { GetSystemMetrics(0) } - 32).min(1050);
    let height = (unsafe { GetSystemMetrics(1) } - 48).min(680);
    assert!(
        width >= 560 && height >= 520,
        "interactive test desktop is too small"
    );
    let make = |caption: &str, x| unsafe {
        CreateWindowExW(
            0,
            name.as_ptr(),
            wide(caption).as_ptr(),
            0x00cf0000,
            x,
            24,
            width,
            height,
            0,
            0,
            module,
            0,
        )
    };
    let target = make(&format!("Pianino owned Majestic manual target {nonce}"), 16);
    let other = make(&format!("Pianino owned focus receiver {nonce}"), 16);
    assert_ne!(target, 0);
    assert_ne!(other, 0);
    TARGET_WINDOWS.set([target, other]);
    unsafe {
        ShowWindow(target, 5);
        SetForegroundWindow(target);
        SetFocus(target);
        AllowSetForegroundWindow(controller);
    }
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(target, &mut pid) };
    assert_eq!(pid, std::process::id());
    let mut ready = new_file(&root.join("identity.pending"));
    writeln!(
        ready,
        "{nonce}\t{controller}\t{pid}\t{tid}\t{target}\t{other}"
    )
    .unwrap();
    ready.sync_all().unwrap();
    drop(ready);
    fs::rename(root.join("identity.pending"), root.join("identity.tsv")).unwrap();
    let start = Instant::now();
    while !root.join("target.stop").exists() && start.elapsed() < Duration::from_secs(45) {
        pump();
        thread::sleep(Duration::from_millis(3));
    }
    unsafe {
        DestroyWindow(other);
        DestroyWindow(target);
    }
    TARGET_LOG.with(|slot| slot.borrow_mut().take().unwrap().sync_all().unwrap());
    assert!(!TARGET_LOG_FAILED.get());
    assert!(
        root.join("target.stop").exists(),
        "owned target watchdog expired"
    );
    eprintln!("PN_MANUAL_OWNED_TARGET_CLOSED");
}

struct Controller {
    child: Child,
    root: PathBuf,
    hwnd: Handle,
    other: Handle,
    thread: u32,
    marker: usize,
    held: BTreeSet<u16>,
    sent: File,
}

impl Controller {
    fn start(root: &Path) -> Self {
        let nonce = format!(
            "{:x}{:x}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                TARGET_TEST,
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("PIANINO_MANUAL_TARGET_NONCE", &nonce)
            .env(
                "PIANINO_MANUAL_CONTROLLER_PID",
                std::process::id().to_string(),
            )
            .stdin(Stdio::null())
            .stdout(new_file(&root.join("target.stdout.log")))
            .stderr(new_file(&root.join("target.stderr.log")))
            .spawn()
            .unwrap();
        let marker = 0x504e_4d31 ^ child.id() as usize;
        let mut result = Self {
            child,
            root: root.to_owned(),
            hwnd: 0,
            other: 0,
            thread: 0,
            marker,
            held: BTreeSet::new(),
            sent: new_file(&root.join("controller.tsv")),
        };
        let start = Instant::now();
        let ready = loop {
            assert!(
                result.child.try_wait().unwrap().is_none(),
                "target exited before ready"
            );
            if let Ok(ready) = fs::read_to_string(root.join("identity.tsv")) {
                break ready;
            }
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "owned target did not open"
            );
            pump();
            thread::sleep(Duration::from_millis(5));
        };
        let values: Vec<_> = ready.trim().split('\t').collect();
        assert_eq!(values.len(), 6);
        assert_eq!(values[0], nonce);
        assert_eq!(values[1].parse::<u32>().unwrap(), std::process::id());
        assert_eq!(values[2].parse::<u32>().unwrap(), result.child.id());
        result.thread = values[3].parse().unwrap();
        result.hwnd = values[4].parse().unwrap();
        result.other = values[5].parse().unwrap();
        assert!(result.identity(result.hwnd) && result.identity(result.other));
        result.activate(0);
        result
    }

    fn identity(&self, window: Handle) -> bool {
        let mut pid = 0;
        let tid = unsafe { GetWindowThreadProcessId(window, &mut pid) };
        tid != 0 && tid == self.thread && pid == self.child.id()
    }

    fn activate(&self, index: usize) {
        assert!(index < 2 && self.identity(self.hwnd) && self.identity(self.other));
        let expected = [self.hwnd, self.other][index];
        assert_ne!(unsafe { PostMessageW(self.hwnd, ACTIVATE, index, 0) }, 0);
        let start = Instant::now();
        while unsafe { GetForegroundWindow() } != expected {
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "owned foreground unavailable"
            );
            pump();
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn selection(&self) -> Selection {
        let nonce = fs::read_to_string(self.root.join("identity.tsv"))
            .unwrap()
            .split('\t')
            .next()
            .unwrap()
            .to_owned();
        let label = format!(
            "Pianino owned Majestic manual target {nonce} · PID {}",
            self.child.id()
        );
        let mut matching = selectable_windows()
            .unwrap()
            .into_iter()
            .filter(|s| s.label() == label);
        let selected = matching
            .next()
            .expect("normal picker did not see owned target");
        assert!(matching.next().is_none());
        let observer = WindowInput::selected(&selected).unwrap();
        assert_eq!(observer.window_id(), self.hwnd as isize);
        assert!(observer.target_exists() && observer.target_current());
        assert!(selected.same_window(&selected.refresh().unwrap()));
        selected
    }

    fn send(&mut self, observer: &WindowInput, scan: u16, down: bool) -> Result<(), &'static str> {
        // A test-only input writer, deliberately outside the product. Each
        // edge requires the original live child, exact HWND/TID/PID, retained
        // observer and current foreground. Never search or inject by title.
        if !TEST_KEYS.contains(&scan)
            || !self.identity(self.hwnd)
            || self.child.try_wait().map_err(|_| "child query")?.is_some()
            || observer.window_id() != self.hwnd as isize
            || !observer.target_current()
            || unsafe { GetForegroundWindow() } != self.hwnd
        {
            return Err("controller refuses a foreign or unfocused target");
        }
        if down == self.held.contains(&scan) {
            return Err("unpaired controller edge");
        }
        let before = observer
            .already_down(PhysicalKey(scan))
            .map_err(|_| "key query")?;
        if before == down {
            return Err("key is not exclusively owned by this controller");
        }
        let packet = Packet {
            kind: 1,
            data: PacketData {
                keyboard: KeyboardInput {
                    vk: 0,
                    scan,
                    flags: 0x8 | if down { 0 } else { 0x2 },
                    time: 0,
                    extra: self.marker,
                },
            },
        };
        if unsafe { SendInput(1, &packet, size_of::<Packet>() as i32) } != 1 {
            return Err("controller SendInput refused");
        }
        if down {
            self.held.insert(scan);
        } else {
            self.held.remove(&scan);
        }
        writeln!(
            self.sent,
            "{}\t{scan}\t{}\t{}",
            self.hwnd,
            u8::from(down),
            self.marker
        )
        .map_err(|_| "controller log")?;
        let start = Instant::now();
        loop {
            if !observer.target_current() {
                return Err("foreground changed during controller edge");
            }
            if observer
                .already_down(PhysicalKey(scan))
                .map_err(|_| "key readback")?
                == down
            {
                break;
            }
            if start.elapsed() >= Duration::from_secs(1) {
                return Err("physical key state did not change");
            }
            pump();
            thread::sleep(Duration::from_millis(3));
        }
        Ok(())
    }

    fn finish(&mut self) {
        assert!(
            self.held.is_empty(),
            "controller left its synthetic keys held"
        );
        let expected = fs::read_to_string(self.root.join("controller.tsv"))
            .unwrap()
            .lines()
            .count();
        let drained = Instant::now();
        loop {
            let received = fs::read_to_string(self.root.join("target.tsv")).unwrap();
            if received.ends_with('\n') && received.lines().count() >= expected {
                break;
            }
            assert!(
                drained.elapsed() < Duration::from_secs(3),
                "target input queue did not drain"
            );
            pump();
            thread::sleep(Duration::from_millis(3));
        }
        fs::write(
            self.root.join("target.stop"),
            b"owned controller finished\n",
        )
        .unwrap();
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "target child failed: {status}");
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "target child did not finish"
            );
            pump();
            thread::sleep(Duration::from_millis(5));
        }
        self.sent.sync_all().unwrap();
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        // Failure cleanup may release only this controller's own keys and
        // only while its original target still owns foreground. The normal
        // focus-loss scenario has already released every synthetic key.
        if !self.held.is_empty()
            && matches!(self.child.try_wait(), Ok(None))
            && self.identity(self.hwnd)
        {
            unsafe { PostMessageW(self.hwnd, ACTIVATE, 0, 0) };
            let started = Instant::now();
            while unsafe { GetForegroundWindow() } != self.hwnd
                && started.elapsed() < Duration::from_millis(500)
            {
                thread::sleep(Duration::from_millis(5));
            }
        }
        if self.identity(self.hwnd) && unsafe { GetForegroundWindow() } == self.hwnd {
            for &scan in &self.held {
                if !matches!(self.child.try_wait(), Ok(None))
                    || !self.identity(self.hwnd)
                    || unsafe { GetForegroundWindow() } != self.hwnd
                {
                    break;
                }
                let packet = Packet {
                    kind: 1,
                    data: PacketData {
                        keyboard: KeyboardInput {
                            vk: 0,
                            scan,
                            flags: 0xa,
                            time: 0,
                            extra: self.marker,
                        },
                    },
                };
                unsafe { SendInput(1, &packet, size_of::<Packet>() as i32) };
            }
        }
        let _ = fs::write(self.root.join("target.stop"), b"owned controller cleanup\n");
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

fn snapshot_until(
    job: &manual::Job,
    strip: &mut Strip,
    predicate: impl Fn(&manual::Snapshot) -> bool,
) -> manual::Snapshot {
    let start = Instant::now();
    loop {
        let snapshot = job.snapshot();
        strip.sync_manual(&snapshot).unwrap();
        pump();
        if predicate(&snapshot) {
            return snapshot;
        }
        assert!(snapshot.error.is_none(), "manual job failed: {snapshot:?}");
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "manual observation timeout: {snapshot:?}"
        );
        thread::sleep(Duration::from_millis(3));
    }
}

fn stable(job: &manual::Job, strip: &mut Strip, expected: &manual::Snapshot) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(90) {
        let next = job.snapshot();
        assert_eq!(&next, expected, "idle/held input advanced manual guide");
        strip.sync_manual(&next).unwrap();
        pump();
        thread::sleep(Duration::from_millis(3));
    }
}

fn observation(
    log: &mut File,
    stage: &str,
    snapshot: &manual::Snapshot,
    strip: &Strip,
    target: Handle,
) {
    let progress = snapshot.progress.unwrap();
    let remaining = progress.chord_keys.map_or(0, |keys| keys.remaining());
    let hint_remaining = strip
        .state
        .borrow()
        .chord
        .as_ref()
        .map_or(0, ChordHint::remaining);
    let visible = unsafe { IsWindowVisible(strip.popup.hwnd) } != 0;
    let foreground = unsafe { GetForegroundWindow() } == target;
    writeln!(log, "{stage}\t{:?}\t{:?}\t{}\t{}\t{}\t{}\t{}\t{remaining}\t{hint_remaining}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        snapshot.phase, progress.state, progress.chord.0, progress.chord.1, progress.hits,
        progress.total_notes, progress.extras, progress.frame, progress.duration,
        u8::from(visible), u8::from(foreground), u8::from(snapshot.cleanup_confirmed),
        u8::from(snapshot.completed), u8::from(snapshot.error.is_some())).unwrap();
    log.flush().unwrap();
    eprintln!("PN_MANUAL_TARGET_STAGE {stage}");
}

fn capture_strip(root: &Path, name: &str, strip: &Strip, target: Handle) {
    let hwnd = strip.popup.hwnd;
    assert!(strip.visible);
    assert_eq!(unsafe { GetForegroundWindow() }, target);
    // Capture the already-live native window. The existing owned DIB is
    // only a destination; no renderer call or synthetic screenshot occurs.
    unsafe { UpdateWindow(hwnd) };
    let mut rect = Rect::default();
    assert_ne!(unsafe { GetClientRect(hwnd, &mut rect) }, 0);
    assert!(
        rect.l == 0
            && rect.t == 0
            && (376..=1600).contains(&rect.r)
            && (60..=1200).contains(&rect.b)
    );
    let mut dib = layer::Dib::new([rect.r, rect.b]).unwrap();
    let dc = unsafe { GetDC(hwnd) };
    assert_ne!(dc, 0);
    let copied = unsafe { BitBlt(dib.context(), 0, 0, rect.r, rect.b, dc, 0, 0, 0x00cc0020) };
    assert_ne!(unsafe { ReleaseDC(hwnd, dc) }, 0);
    assert_ne!(copied, 0);
    let pixels = dib.pixels_mut();
    assert!(
        pixels
            .iter()
            .map(|pixel| pixel & 0x00ff_ffff)
            .collect::<BTreeSet<_>>()
            .len()
            > 8,
        "live window capture is blank or missing native text"
    );
    let bytes = (pixels.len() * 4) as u32;
    let mut bmp = Vec::with_capacity(54 + bytes as usize);
    bmp.extend(b"BM");
    bmp.extend((54 + bytes).to_le_bytes());
    bmp.extend([0; 4]);
    bmp.extend(54u32.to_le_bytes());
    bmp.extend(40u32.to_le_bytes());
    bmp.extend(rect.r.to_le_bytes());
    bmp.extend((-rect.b).to_le_bytes());
    bmp.extend(1u16.to_le_bytes());
    bmp.extend(32u16.to_le_bytes());
    bmp.extend(0u32.to_le_bytes());
    bmp.extend(bytes.to_le_bytes());
    bmp.extend([0; 16]);
    for pixel in pixels {
        bmp.extend(pixel.to_le_bytes());
    }
    new_file(&root.join(format!("{name}.bmp")))
        .write_all(&bmp)
        .unwrap();
    writeln!(
        new_file(&root.join(format!("{name}.tsv"))),
        "{hwnd}\t{}\t{}\t{target}",
        rect.r,
        rect.b
    )
    .unwrap();
    assert_eq!(unsafe { GetForegroundWindow() }, target);
    eprintln!("PN_MANUAL_LIVE_CAPTURE {name}");
}

fn keyboard_phase(
    controller: &mut Controller,
    observer: &WindowInput,
    job: &manual::Job,
    strip: &mut Strip,
    scan: u16,
    phase: manual::Phase,
) -> manual::Snapshot {
    controller.send(observer, scan, true).unwrap();
    let result = snapshot_until(job, strip, |s| s.phase == phase);
    controller.send(observer, scan, false).unwrap();
    // The observer samples edges. Give the real worker a released sample
    // before another use of the same transport key, without injecting state.
    stable(job, strip, &result);
    result
}

fn close_job(job: manual::Job, strip: &mut Strip, expect_error: bool) -> manual::Snapshot {
    let start = Instant::now();
    while !job.finished() {
        strip.sync_manual(&job.snapshot()).unwrap();
        pump();
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "manual worker did not finish"
        );
        thread::sleep(Duration::from_millis(3));
    }
    let snapshot = job.snapshot();
    assert_eq!(snapshot.phase, manual::Phase::Closed);
    let (snapshot, result) = job.finish_with_snapshot();
    assert_eq!(result.is_err(), expect_error);
    assert!(snapshot.cleanup_confirmed && !snapshot.completed);
    assert_eq!(snapshot.progress.unwrap().state, GuideState::Stopped);
    strip.sync_manual(&snapshot).unwrap();
    assert_eq!(unsafe { IsWindowVisible(strip.popup.hwnd) }, 0);
    snapshot
}

#[test]
#[ignore = "isolated actual Windows owned-target manual observation"]
fn native_manual_selected_target_keyboard_guide_and_focus_cleanup() {
    let root = PathBuf::from(std::env::var_os("PIANINO_MANUAL_NATIVE_DIR").unwrap());
    assert!(root.is_absolute());
    fs::create_dir(&root).unwrap();
    assert_eq!(
        size_of::<Packet>(),
        if size_of::<usize>() == 8 { 40 } else { 28 }
    );
    let mut controller = Controller::start(&root);
    let selection = controller.selection();
    let observer = WindowInput::selected(&selection).unwrap();
    for scan in TEST_KEYS
        .into_iter()
        .chain([0x1d, 0xe01d, 0x38, 0xe038, 0xe05b, 0xe05c])
    {
        assert!(
            !observer.already_down(PhysicalKey(scan)).unwrap(),
            "fixture key already held"
        );
    }
    let project = Project::open(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/t10-chords.mid"
    )))
    .unwrap();
    let review = Arc::new(
        majestic::prepare(&project, &Mapping::Virtual.preparation(), Tempo::Keep).unwrap(),
    );
    let diagnostics = root.join("isolated-diagnostics");
    let request = || manual::Request {
        diagnostic_root: diagnostics.clone(),
        review: Arc::clone(&review),
        mapping: Mapping::Virtual,
        target: selection.clone(),
        commands: MidiCommands::from_shortcuts([0x71, 0x72, 0x73]),
        authorized: true,
    };
    let mut log = new_file(&root.join("observations.tsv"));
    let mut strip = Strip::new(&selection, Mapping::Virtual, Mode::Chords).unwrap();
    let job = manual::Job::start(request()).unwrap();
    strip.attach_manual(job.ui_handle());
    let ready = snapshot_until(&job, &mut strip, |s| {
        s.phase == manual::Phase::AwaitingStart
    });
    assert_eq!(
        ready
            .progress
            .unwrap()
            .chord_keys
            .unwrap()
            .keys()
            .map(|(p, _)| p)
            .collect::<Vec<_>>(),
        [60, 61, 64]
    );
    assert_eq!(ready.progress.unwrap().hits, 0);
    assert!(strip.visible);
    assert_ne!(
        unsafe { GetWindowLongPtrW(strip.popup.hwnd, -20) } & 0x08000000,
        0
    );
    assert_eq!(
        unsafe { SendMessageW(strip.popup.hwnd, 0x21, controller.hwnd, 0) },
        3
    );
    assert_eq!(unsafe { GetForegroundWindow() }, controller.hwnd);
    observation(
        &mut log,
        "ready_noactivate",
        &ready,
        &strip,
        controller.hwnd,
    );
    controller.send(&observer, 0x14, true).unwrap();
    stable(&job, &mut strip, &ready);
    let started = keyboard_phase(
        &mut controller,
        &observer,
        &job,
        &mut strip,
        0x3c,
        manual::Phase::Playing,
    );
    assert_eq!(
        started.progress.unwrap().hits,
        0,
        "pre-start hold was credited"
    );
    observation(
        &mut log,
        "keyboard_start_held_ignored",
        &started,
        &strip,
        controller.hwnd,
    );
    controller.send(&observer, 0x14, false).unwrap();
    stable(&job, &mut strip, &started);
    controller.send(&observer, 0x14, true).unwrap();
    let partial = snapshot_until(&job, &mut strip, |s| {
        s.progress.is_some_and(|p| p.hits == 1)
    });
    controller.send(&observer, 0x14, false).unwrap();
    assert_eq!(partial.progress.unwrap().chord.0, 0);
    assert_eq!(strip.state.borrow().chord.as_ref().unwrap().remaining(), 2);
    observation(&mut log, "partial_chord", &partial, &strip, controller.hwnd);
    capture_strip(&root, "partial-live-strip", &strip, controller.hwnd);
    let paused = keyboard_phase(
        &mut controller,
        &observer,
        &job,
        &mut strip,
        0x3d,
        manual::Phase::Paused,
    );
    observation(&mut log, "keyboard_pause", &paused, &strip, controller.hwnd);
    controller.send(&observer, 0x16, true).unwrap();
    stable(&job, &mut strip, &paused);
    let resumed = keyboard_phase(
        &mut controller,
        &observer,
        &job,
        &mut strip,
        0x3d,
        manual::Phase::Playing,
    );
    assert_eq!(
        resumed.progress.unwrap().hits,
        1,
        "held resume note was credited"
    );
    observation(
        &mut log,
        "resume_held_ignored",
        &resumed,
        &strip,
        controller.hwnd,
    );
    controller.send(&observer, 0x16, false).unwrap();
    stable(&job, &mut strip, &resumed);
    controller.send(&observer, 0x16, true).unwrap();
    let fresh = snapshot_until(&job, &mut strip, |s| {
        s.progress.is_some_and(|p| p.hits == 2)
    });
    controller.send(&observer, 0x16, false).unwrap();
    observation(
        &mut log,
        "resume_fresh_attack",
        &fresh,
        &strip,
        controller.hwnd,
    );
    controller.send(&observer, 0x2a, true).unwrap();
    controller.send(&observer, 0x14, true).unwrap();
    let chord = snapshot_until(&job, &mut strip, |s| {
        s.progress.is_some_and(|p| p.chord.0 == 1)
    });
    controller.send(&observer, 0x14, false).unwrap();
    controller.send(&observer, 0x2a, false).unwrap();
    assert_eq!(chord.progress.unwrap().hits, 3);
    stable(&job, &mut strip, &chord);
    observation(
        &mut log,
        "complete_first_chord",
        &chord,
        &strip,
        controller.hwnd,
    );
    let paused = keyboard_phase(
        &mut controller,
        &observer,
        &job,
        &mut strip,
        0x3d,
        manual::Phase::Paused,
    );
    assert_eq!(paused.progress.unwrap().hits, 3);
    controller.send(&observer, 0x3e, true).unwrap();
    let stopped = snapshot_until(&job, &mut strip, |s| s.phase == manual::Phase::Closed);
    controller.send(&observer, 0x3e, false).unwrap();
    assert!(stopped.cleanup_confirmed);
    let stopped = close_job(job, &mut strip, false);
    assert_eq!(recovery::status(&diagnostics), RecoveryState::Ready);
    observation(
        &mut log,
        "keyboard_stop_clean",
        &stopped,
        &strip,
        controller.hwnd,
    );
    drop(strip);

    let mut strip = Strip::new(&selection, Mapping::Virtual, Mode::Chords).unwrap();
    let job = manual::Job::start(request()).unwrap();
    strip.attach_manual(job.ui_handle());
    let ready = snapshot_until(&job, &mut strip, |s| {
        s.phase == manual::Phase::AwaitingStart
    });
    assert_eq!(ready.progress.unwrap().hits, 0);
    assert_eq!(ready.progress.unwrap().chord.0, 0);
    // Let the normal polling owner observe released command keys before
    // asking for a fresh keyboard edge in this newly armed session.
    stable(&job, &mut strip, &ready);
    let started = keyboard_phase(
        &mut controller,
        &observer,
        &job,
        &mut strip,
        0x3c,
        manual::Phase::Playing,
    );
    observation(
        &mut log,
        "new_start_is_fresh",
        &started,
        &strip,
        controller.hwnd,
    );
    assert!(controller.held.is_empty());
    controller.activate(1);
    assert!(observer.target_exists() && !observer.target_current());
    assert!(selection.refresh().is_some());
    assert!(
        controller.send(&observer, 0x14, true).is_err(),
        "controller wrote outside its selected foreground"
    );
    let stopped = close_job(job, &mut strip, true);
    assert!(stopped.error.as_deref().unwrap().contains("фокус"));
    assert_eq!(stopped.progress.unwrap().hits, 0);
    assert_eq!(recovery::status(&diagnostics), RecoveryState::Ready);
    observation(
        &mut log,
        "focus_loss_clean",
        &stopped,
        &strip,
        controller.hwnd,
    );
    drop(strip);

    controller.activate(0);
    let mut strip = Strip::new(&selection, Mapping::Virtual, Mode::Chords).unwrap();
    let job = manual::Job::start(request()).unwrap();
    let dropped_handle = job.ui_handle();
    strip.attach_manual(dropped_handle.clone());
    let ready = snapshot_until(&job, &mut strip, |s| {
        s.phase == manual::Phase::AwaitingStart
    });
    observation(
        &mut log,
        "drop_awaiting_start",
        &ready,
        &strip,
        controller.hwnd,
    );
    let before_drop = Instant::now();
    drop(job);
    assert!(
        before_drop.elapsed() < Duration::from_secs(2),
        "observer Drop blocked"
    );
    assert!(dropped_handle.stopping());
    assert_eq!(recovery::status(&diagnostics), RecoveryState::Ready);
    drop(strip);
    eprintln!("PN_MANUAL_OWNER_DROP_JOINED");

    let wide = Project::open(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/t10-wide.mid"
    )))
    .unwrap();
    let wide_review =
        Arc::new(majestic::prepare(&wide, &Mapping::Virtual.preparation(), Tempo::Keep).unwrap());
    let mut strip = Strip::new(&selection, Mapping::Virtual, Mode::Chords).unwrap();
    let job = manual::Job::start(manual::Request {
        review: wide_review,
        ..request()
    })
    .unwrap();
    strip.attach_manual(job.ui_handle());
    let ready = snapshot_until(&job, &mut strip, |s| {
        s.phase == manual::Phase::AwaitingStart
    });
    assert_eq!(ready.progress.unwrap().chord_keys.unwrap().total(), 61);
    observation(&mut log, "wide_ready", &ready, &strip, controller.hwnd);
    stable(&job, &mut strip, &ready);
    let started = keyboard_phase(
        &mut controller,
        &observer,
        &job,
        &mut strip,
        0x3c,
        manual::Phase::Playing,
    );
    {
        let state = strip.state.borrow();
        let hint = state.chord.as_ref().unwrap();
        assert_eq!(hint.keys().len(), 61);
        assert_eq!(hint.remaining(), 61);
        let geometry = state.geometry.unwrap();
        for index in 0..61 {
            let [l, t, r, b] = geometry.key_pixels(index).unwrap();
            assert!(
                0 <= l && l < r && r <= geometry.width && 0 <= t && t < b && b <= geometry.height
            );
        }
    }
    assert!(strip.visible);
    assert_eq!(unsafe { GetForegroundWindow() }, controller.hwnd);
    observation(
        &mut log,
        "wide_61_live_hint",
        &started,
        &strip,
        controller.hwnd,
    );
    capture_strip(&root, "wide-live-strip", &strip, controller.hwnd);
    controller.send(&observer, 0x3e, true).unwrap();
    snapshot_until(&job, &mut strip, |s| s.phase == manual::Phase::Closed);
    controller.send(&observer, 0x3e, false).unwrap();
    let stopped = close_job(job, &mut strip, false);
    observation(
        &mut log,
        "wide_stop_clean",
        &stopped,
        &strip,
        controller.hwnd,
    );
    assert_eq!(recovery::status(&diagnostics), RecoveryState::Ready);
    drop(strip);
    controller.finish();
    assert!(!observer.target_exists());
    assert!(selection.refresh().is_none());
    log.sync_all().unwrap();
    fs::write(root.join("completed.txt"), b"retained_process_closed\ncontroller_foreign_focus_refused\nlease_ready_after_four_jobs\ndrop_join_releases_lease\n").unwrap();
    eprintln!("PN_MANUAL_TARGET_OBSERVATION_COMPLETE");
}
