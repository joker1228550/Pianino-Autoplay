//! Real test-process lifecycle with a fake keyboard: runner -> launcher
//! -> independent owner. There is no production probe mode,
//! target window, SendInput call or audio endpoint is enabled.
use super::super::progress::{PULSE_INTERVAL, PulseBudget, STALL_TIMEOUT};
use super::super::protocol::{ACK_CANCELLED, UP};
use super::*;
use crate::acapella::{
    recovery::{self, RecoveryState},
    test_fs::TestDir,
};
use std::{
    cell::RefCell,
    ffi::c_void,
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    rc::Rc,
    time::{Duration, Instant},
};

const FIXTURE: &str = "acapella::input::supervisor::worker::tests::owner_process_fixture";
const ROLE: &str = "PIANINO_P09_HELPER_FIXTURE_ROLE";
const ROOT: &str = "PIANINO_P09_HELPER_FIXTURE_ROOT";
const CASE: &str = "PIANINO_P09_HELPER_FIXTURE_CASE";
const SESSION: u64 = 0x31_71_29;
const PREAMBLE: &[u8] = b"P09_OWNER_FIXTURE_PROTOCOL_V1\n";
const DEADLINE: Duration = Duration::from_secs(12);
const BURST_PAIRS: u32 = 64;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> *mut c_void;
    fn GetExitCodeProcess(process: *mut c_void, code: *mut u32) -> i32;
    fn TerminateProcess(process: *mut c_void, code: u32) -> i32;
}

struct Process(Option<Child>);

impl Drop for Process {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Retain the exact helper before allowing it to accept any fake Down.
/// Forced termination is only a bounded fixture teardown on assertion
/// failure; this process can never own real keyboard or audio resources.
struct Observed(Handle);

impl Observed {
    fn open(pid: u32) -> Self {
        // SAFETY: this PID was emitted by our launcher and is waiting at
        // the fixture barrier. No later PID lookup is used for teardown.
        let raw = unsafe { OpenProcess(0x0010_1001, 0, pid) };
        Self(Handle::received(raw as u64).expect("retain fixture owner"))
    }

    fn exit_code(&self) -> i32 {
        assert_eq!(
            self.0.wait(DEADLINE.as_millis() as u32),
            0,
            "independent owner did not finish"
        );
        let mut code = 0;
        // SAFETY: the retained process has signaled; read its exit code.
        assert_ne!(
            unsafe { GetExitCodeProcess(self.0.raw() as *mut c_void, &mut code) },
            0
        );
        code as i32
    }
}

impl Drop for Observed {
    fn drop(&mut self) {
        if self.0.wait(0) == TIMEOUT {
            // SAFETY: only the retained injection-free fixture process.
            unsafe { TerminateProcess(self.0.raw() as *mut c_void, 99) };
            self.0.wait(2_000);
        }
    }
}

fn namespace(root: &Path) -> String {
    format!(
        "Local\\PianinoStudio.P09.Helper.Test.{}",
        root.file_name().unwrap().to_str().unwrap()
    )
}

fn fixture(role: &str, root: &Path, case: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", FIXTURE, "--nocapture"])
        .env(ROLE, role)
        .env(ROOT, root)
        .env(CASE, case);
    command
}

fn await_value<T>(label: &str, mut read: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + DEADLINE;
    loop {
        if let Some(value) = read() {
            return value;
        }
        assert!(Instant::now() < until, "fixture timed out: {label}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn await_file(path: &Path) {
    await_value(&path.display().to_string(), || path.exists().then_some(()));
}

fn append(root: &Path, edge: &str, key: PhysicalKey) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("edges"))
        .map_err(|e| e.to_string())?;
    writeln!(file, "{edge}:{:x}", key.0).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())
}

#[derive(Default)]
struct NoteCounts {
    downs: u32,
    ups: u32,
    held: bool,
}

struct Fake {
    root: PathBuf,
    block_release: bool,
    memory_notes: bool,
    notes: Rc<RefCell<NoteCounts>>,
}

impl InputBackend for Fake {
    fn target_current(&self) -> bool {
        true
    }

    fn already_down(&self, key: PhysicalKey) -> Result<bool, String> {
        Ok(self.memory_notes && key.0 == 0x1e && self.notes.borrow().held)
    }

    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
        if self.memory_notes && key.0 == 0x1e {
            // The IPC burst measures pipes and ownership bookkeeping,
            // without a file write, fsync or actual input for each note.
            let mut notes = self.notes.borrow_mut();
            match edge {
                Edge::Down => {
                    assert!(!notes.held);
                    notes.downs += 1;
                    notes.held = true;
                }
                Edge::Up => {
                    assert!(notes.held);
                    notes.ups += 1;
                    notes.held = false;
                }
            }
            return Ok(());
        }
        if edge == Edge::Up && self.block_release && !self.root.join("allow-up").exists() {
            append(&self.root, "rejected-up", key)?;
            fs::write(self.root.join("release-blocked"), b"1").map_err(|e| e.to_string())?;
            return Err("fixture release is not yet confirmed".into());
        }
        append(
            &self.root,
            if edge == Edge::Down { "down" } else { "up" },
            key,
        )
    }
}

fn send_frame(output: &mut impl Write, sequence: u64, kind: u8, key: u16, value: u64) {
    output
        .write_all(
            &Frame {
                kind,
                status: 0,
                key,
                session: SESSION,
                sequence,
                value,
                qpc: 0,
            }
            .encode(),
        )
        .unwrap();
}

fn read_frame(input: &mut impl Read) -> Frame {
    let mut bytes = [0; FRAME];
    input.read_exact(&mut bytes).unwrap();
    let frame = Frame::decode(bytes).expect("fixture reply frame");
    assert_eq!(frame.session, SESSION);
    frame
}

fn first_reply(input: &mut ChildStdout) -> Frame {
    // libtest writes its own startup prefix before entering a test. Only
    // this bounded fixture prefix is skipped, never a production reply.
    let mut matched = 0;
    for _ in 0..4_096 {
        let mut byte = [0];
        input.read_exact(&mut byte).unwrap();
        matched = if byte[0] == PREAMBLE[matched] {
            matched + 1
        } else {
            usize::from(byte[0] == PREAMBLE[0])
        };
        if matched == PREAMBLE.len() {
            return read_frame(input);
        }
    }
    panic!("fixture did not enter the private owner protocol");
}

fn reply(input: &mut impl Read, kind: u8, sequence: u64, status: u8) -> Frame {
    for _ in 0..4 {
        let frame = read_frame(input);
        if frame.kind == kind && frame.sequence == sequence {
            assert_eq!(frame.status, status);
            return frame;
        }
        assert_eq!(frame, Frame::signal(SESSION, KEYS_CLEAN));
    }
    panic!("missing fixture command acknowledgment");
}

fn assert_lease_held(root: &Path) {
    assert_eq!(
        recovery::status(&root.join("profile")),
        RecoveryState::Unavailable
    );
    let contender = root.join("contender");
    assert!(Lease::for_test(&contender, &namespace(root)).is_err());
    assert!(
        !contender.exists(),
        "unconfirmed cleanup released the output lease"
    );
}

fn launch_owner(root: &Path, case: &str) {
    let mut process = Process(Some(
        fixture("owner", root, case)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap(),
    ));
    let child = process.0.as_mut().unwrap();
    fs::write(root.join("owner-pid"), child.id().to_string()).unwrap();
    await_file(&root.join("release-go"));
    let cancel = Handle::event(true).unwrap();
    let progress = Handle::event(false).unwrap();
    let pulse_budget = PulseBudget::default();
    let child_handle = child.as_raw_handle() as usize;
    let parent = os::duplicate_parent(child_handle).unwrap();
    let cancellation = os::duplicate_event(cancel.raw(), child_handle).unwrap();
    let progress_handle = os::duplicate_event(progress.raw(), child_handle).unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap();
    for handle in [parent, cancellation, progress_handle] {
        input.write_all(&handle.to_le_bytes()).unwrap();
    }
    assert_eq!(first_reply(&mut output), Frame::signal(SESSION, READY));
    if case == "steady-progress" {
        // Lengthy input-free preparation has no watchdog deadline.
        thread::sleep(STALL_TIMEOUT + PULSE_INTERVAL);
    }
    assert!(pulse_budget.claim(Instant::now()));
    assert!(progress.signal());
    if case == "midi-cancel-before-down" {
        assert!(cancel.signal());
        send_frame(&mut input, 1, DOWN, 0x1e, 0);
        let refused = reply(&mut output, ACK, 1, ACK_CANCELLED);
        assert_eq!(refused.key, 0x1e);
        assert_eq!(refused.value, 0);
        assert_eq!(refused.qpc, 0);
        assert_lease_held(root); // refusing Down is not a final cleanup receipt
        send_frame(&mut input, 2, FINISH, 0, 1);
        reply(&mut output, FINAL, 2, 0);
    } else if case.starts_with("midi-") {
        // Actual independent owner loop, but only the fake note backend.
        // A is the sole mapped note; PTT and E seating have no authority.
        send_frame(&mut input, 1, DOWN, 0x1e, 0);
        if case == "midi-parent-death" {
            await_value("accepted MIDI Down before launcher death", || {
                fs::read_to_string(root.join("edges"))
                    .ok()
                    .filter(|trace| trace.lines().any(|line| line == "down:1e"))
            });
            std::process::exit(0);
        }
        assert_eq!(reply(&mut output, ACK, 1, 0).value, 1);
        match case {
            "midi-complete" => {
                send_frame(&mut input, 2, UP, 0x1e, 0);
                assert_eq!(reply(&mut output, ACK, 2, 0).value, 0);
            }
            "midi-forbidden-voice" | "midi-forbidden-interact" => {
                let denied = if case == "midi-forbidden-voice" {
                    0x38
                } else {
                    0x12
                };
                send_frame(&mut input, 2, DOWN, denied, 0);
                reply(&mut output, ACK, 2, 1);
            }
            "midi-cancel" => {
                assert!(cancel.signal());
                await_file(&root.join("release-blocked"));
                assert_lease_held(root);
                send_frame(&mut input, 2, DOWN, 0x1e, 0);
                fs::write(root.join("allow-up"), b"1").unwrap();
                reply(&mut output, ACK, 2, 1);
            }
            _ => panic!("unexpected MIDI fixture"),
        }
        send_frame(&mut input, 3, FINISH, 0, 1);
        reply(&mut output, FINAL, 3, 0);
    } else if case == "lost-ack" {
        drop(output);
        send_frame(&mut input, 1, DOWN, 0x38, 0);
        await_file(&root.join("outcome"));
        // This proof is written by the still-live launcher after the
        // independent owner reacted to a genuinely closed ACK pipe.
        fs::write(root.join("launcher-alive-after-cleanup"), b"1").unwrap();
    } else {
        send_frame(&mut input, 1, DOWN, 0x38, 0);
        if case == "parent-death" {
            await_value("accepted Down before launcher death", || {
                fs::read_to_string(root.join("edges"))
                    .ok()
                    .filter(|trace| trace.lines().any(|line| line == "down:38"))
            });
            // Simulate abrupt launcher termination before consuming ACK.
            // Only the independent child can release this accepted Down.
            std::process::exit(0);
        }
        reply(&mut output, ACK, 1, 0);
        if matches!(case, "cancel" | "cancel-clean") {
            assert!(cancel.signal());
            if case == "cancel" {
                await_file(&root.join("release-blocked"));
                assert_lease_held(root);
            }
            send_frame(&mut input, 2, DOWN, 0x1e, 0);
            let expected = if case == "cancel" {
                fs::write(root.join("allow-up"), b"1").unwrap();
                1 // the release failure remains a real fault after retry
            } else {
                ACK_CANCELLED
            };
            let refused = reply(&mut output, ACK, 2, expected);
            assert_eq!(refused.key, 0x1e);
            assert_eq!(refused.value, 0);
            assert_eq!(refused.qpc, 0);
            assert_lease_held(root);
            send_frame(&mut input, 3, FINISH, 0, 1);
            reply(&mut output, FINAL, 3, 0);
        } else if matches!(case, "stalled" | "stalled-up" | "stalled-cancel") {
            // The parent remains alive, and its input/output pipes remain
            // open. Only absence of real control-loop progress can stop it.
            assert_eq!(
                reply(&mut output, STALLED, 0, 0),
                Frame::signal(SESSION, STALLED)
            );
            fs::write(root.join("stalled-observed"), b"1").unwrap();
            if case == "stalled-up" {
                await_file(&root.join("release-blocked"));
            } else {
                assert_eq!(
                    reply(&mut output, KEYS_CLEAN, 0, 0),
                    Frame::signal(SESSION, KEYS_CLEAN)
                );
            }
            assert_lease_held(root);
            if case == "stalled-cancel" {
                assert!(cancel.signal()); // must not relabel the prior STALLED
            }
            // Even a resumed producer and fresh input cannot revive this
            // owner's expired session. Failed Up still retains its ledger.
            assert!(progress.signal());
            send_frame(&mut input, 2, DOWN, 0x1e, 0);
            if case == "stalled-up" {
                fs::write(root.join("allow-up"), b"1").unwrap();
            }
            reply(&mut output, ACK, 2, 1);
            assert_lease_held(root); // Keys clean does not imply audio clean.
            send_frame(&mut input, 3, FINISH, 0, 1);
            reply(&mut output, FINAL, 3, 0);
        } else if case == "steady-progress" {
            let until = Instant::now() + STALL_TIMEOUT + PULSE_INTERVAL * 4;
            while Instant::now() < until {
                // This is the fixture's actual paused/manual-wait loop,
                // never an independently running heartbeat timer thread.
                if pulse_budget.claim(Instant::now()) {
                    assert!(progress.signal());
                }
                thread::sleep(Duration::from_millis(50));
            }
            let trace = fs::read_to_string(root.join("edges")).unwrap();
            assert!(
                !trace.lines().any(|line| line == "up:38"),
                "steady paused voice was released"
            );
            send_frame(&mut input, 2, UP, 0x38, 0);
            assert_eq!(reply(&mut output, ACK, 2, 0).value, 0);
            fs::write(root.join("steady-progress-confirmed"), b"1").unwrap();
            send_frame(&mut input, 3, FINISH, 0, 1);
            reply(&mut output, FINAL, 3, 0);
        } else {
            assert_eq!(case, "finish");
            let burst_started = Instant::now();
            let mut maximum = Duration::ZERO;
            let mut sequence = 2;
            for _ in 0..BURST_PAIRS {
                for (kind, held) in [(DOWN, 2), (UP, 1)] {
                    let started = Instant::now();
                    if pulse_budget.claim(started) {
                        assert!(progress.signal());
                    }
                    // Exactly one command in flight; the helper queues
                    // also retain their production bounds of one/four.
                    send_frame(&mut input, sequence, kind, 0x1e, 0);
                    let acknowledgment = reply(&mut output, ACK, sequence, 0);
                    assert_eq!(acknowledgment.key, 0x1e);
                    assert_eq!(acknowledgment.value, held);
                    maximum = maximum.max(started.elapsed());
                    sequence += 1;
                }
            }
            let elapsed = burst_started.elapsed();
            assert!(elapsed >= maximum);
            fs::write(
                root.join("burst-latency"),
                format!(
                    "pairs={BURST_PAIRS} roundtrips={} elapsed_ns={} max_roundtrip_ns={}",
                    BURST_PAIRS * 2,
                    elapsed.as_nanos(),
                    maximum.as_nanos()
                ),
            )
            .unwrap();
            // FINISH itself begins cleanup here. Its FINAL must remain
            // observable after KEYS_CLEAN, even without a prior Cancel.
            send_frame(&mut input, sequence, FINISH, 0, 1);
            reply(&mut output, FINAL, sequence, 0);
        }
    }
    let status = await_value("owner child exit", || child.try_wait().unwrap());
    assert_eq!(
        status.code(),
        Some(if case == "lost-ack" {
            INTERRUPTED_CLEAN_EXIT
        } else {
            CLEAN_EXIT
        })
    );
}

fn run_owner(root: &Path, case: &str) -> i32 {
    let stdin = std::io::stdin();
    let mut bytes = [0; 24];
    stdin.lock().read_exact(&mut bytes).unwrap();
    let parent = Handle::received(u64::from_le_bytes(bytes[..8].try_into().unwrap())).unwrap();
    let cancel = Handle::received(u64::from_le_bytes(bytes[8..16].try_into().unwrap())).unwrap();
    let progress = Handle::received(u64::from_le_bytes(bytes[16..].try_into().unwrap())).unwrap();
    assert_eq!(parent.wait(0), TIMEOUT);
    let signal = Handle::event(false).unwrap();
    let (send, receive) = mpsc::sync_channel(1);
    let input_signal = Arc::clone(&signal);
    thread::spawn(move || {
        let mut input = stdin.lock();
        loop {
            let mut bytes = [0; FRAME];
            let next = if input.read_exact(&mut bytes).is_ok() {
                Frame::decode(bytes)
                    .map(Incoming::Request)
                    .unwrap_or(Incoming::Broken)
            } else {
                Incoming::Broken
            };
            let broken = matches!(next, Incoming::Broken);
            if send.send(next).is_err() {
                return;
            }
            input_signal.signal();
            if broken {
                return;
            }
        }
    });
    let (queue, output) = mpsc::sync_channel::<Frame>(4);
    let failed = Arc::new(AtomicBool::new(false));
    let written = Arc::new(Mutex::new(None));
    let writer_failed = Arc::clone(&failed);
    let writer_written = Arc::clone(&written);
    let output_signal = Arc::clone(&signal);
    thread::spawn(move || {
        let stdout = std::io::stdout();
        let mut stream = stdout.lock();
        stream.write_all(PREAMBLE).unwrap();
        while let Ok(frame) = output.recv() {
            if stream
                .write_all(&frame.encode())
                .and_then(|()| stream.flush())
                .is_err()
            {
                writer_failed.store(true, Ordering::Release);
                output_signal.signal();
                return;
            }
            *writer_written.lock().unwrap() = Some(frame);
            output_signal.signal();
        }
    });
    let outbox = Outbox {
        queue,
        failed,
        written,
    };
    let notes = Rc::new(RefCell::new(NoteCounts::default()));
    if case == "midi-cancel-before-down" {
        fs::write(root.join("edges"), b"").unwrap();
    }
    let fake = Fake {
        root: root.to_path_buf(),
        block_release: matches!(case, "cancel" | "stalled-up" | "midi-cancel"),
        memory_notes: case == "finish",
        notes: Rc::clone(&notes),
    };
    let mut owner = if case.starts_with("midi-") {
        Accepted::new_music_only(fake, SESSION, [1 << 0x1e, 0, 0, 0])
    } else {
        Accepted::new(
            fake,
            SESSION,
            PhysicalKey(0x38),
            PhysicalKey(0x12),
            [1 << 0x1e, 0, 0, 0],
        )
    }
    .unwrap();
    let mut lease = Lease::for_test(&root.join("profile"), &namespace(root)).unwrap();
    assert!(outbox.send(Frame::signal(SESSION, READY)));
    let code = owner_loop(
        &mut owner, &mut lease, SESSION, &parent, &cancel, &progress, &signal, &receive, &outbox,
    );
    assert_eq!(owner.count(), 0);
    let notes = notes.borrow();
    assert!(!notes.held);
    if case == "finish" {
        assert_eq!(notes.downs, BURST_PAIRS);
        assert_eq!(notes.ups, BURST_PAIRS);
        fs::write(
            root.join("burst-accepted"),
            format!("downs={} ups={} held=0", notes.downs, notes.ups),
        )
        .unwrap();
    }
    drop(lease);
    fs::write(
        root.join("outcome"),
        format!("code={code}\nheld={}\n", owner.count()),
    )
    .unwrap();
    code
}

#[test]
fn owner_process_fixture() {
    let Some(role) = std::env::var_os(ROLE) else {
        return;
    };
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
    let case = std::env::var(CASE).unwrap();
    if role == "launcher" {
        launch_owner(&root, &case);
        std::process::exit(0);
    }
    assert_eq!(role, "owner");
    std::process::exit(run_owner(&root, &case));
}

fn process_case(case: &str) {
    let root = TestDir::new("p09-helper-process");
    let mut launcher = Process(Some(
        fixture("launcher", &root.0, case)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    ));
    let pid = await_value("owner process identity", || {
        fs::read_to_string(root.0.join("owner-pid"))
            .ok()?
            .trim()
            .parse()
            .ok()
    });
    let owner = Observed::open(pid);
    fs::write(root.0.join("release-go"), b"1").unwrap();
    let clean = !matches!(case, "parent-death" | "lost-ack" | "midi-parent-death");
    let expected = if clean {
        CLEAN_EXIT
    } else {
        INTERRUPTED_CLEAN_EXIT
    };
    assert_eq!(owner.exit_code(), expected, "case: {case}");
    await_value("launcher exit", || {
        launcher.0.as_mut().unwrap().try_wait().unwrap()
    });
    let output = launcher.0.take().unwrap().wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "case {case}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(root.0.join("outcome")).unwrap(),
        format!("code={expected}\nheld=0\n")
    );
    let trace = fs::read_to_string(root.0.join("edges")).unwrap();
    if case.starts_with("midi-") {
        let expected_edges = usize::from(case != "midi-cancel-before-down");
        assert_eq!(
            trace.lines().filter(|line| *line == "down:1e").count(),
            expected_edges,
            "{case}"
        );
        assert_eq!(
            trace.lines().filter(|line| *line == "up:1e").count(),
            expected_edges,
            "{case}"
        );
        assert!(
            !trace
                .lines()
                .any(|line| line.ends_with(":38") || line.ends_with(":12")),
            "non-note action accepted: {trace}"
        );
        if case == "midi-cancel" {
            assert!(trace.contains("rejected-up:1e"));
            assert!(!root.0.join("contender").exists());
        }
    } else {
        assert_eq!(
            trace.lines().filter(|line| *line == "down:38").count(),
            1,
            "case: {case}"
        );
        assert_eq!(
            trace.lines().filter(|line| *line == "up:38").count(),
            1,
            "case: {case}"
        );
        assert!(
            !trace.lines().any(|line| line.ends_with(":1e")),
            "late Down was accepted: {trace}"
        );
    }
    assert_eq!(
        fs::read(root.0.join("profile/active-session.p09")).unwrap(),
        if clean { b"PNP09S01C" } else { b"PNP09S01A" }
    );
    assert_eq!(
        recovery::status(&root.0.join("profile")),
        if clean {
            RecoveryState::Ready
        } else {
            RecoveryState::Interrupted
        }
    );
    if matches!(case, "cancel" | "stalled-up") {
        assert!(trace.contains("rejected-up:38"));
        assert!(!root.0.join("contender").exists());
    }
    if case == "lost-ack" {
        assert!(root.0.join("launcher-alive-after-cleanup").exists());
    }
    if matches!(case, "stalled" | "stalled-up" | "stalled-cancel") {
        assert!(root.0.join("stalled-observed").exists());
    }
    if case == "steady-progress" {
        assert!(root.0.join("steady-progress-confirmed").exists());
    }
    if case == "finish" {
        assert_eq!(
            fs::read_to_string(root.0.join("burst-accepted")).unwrap(),
            format!("downs={BURST_PAIRS} ups={BURST_PAIRS} held=0")
        );
        let timing = fs::read_to_string(root.0.join("burst-latency")).unwrap();
        // Direct Write keeps this bounded receipt in successful CI
        // output as well, independent of libtest's print capture.
        writeln!(
            std::io::stdout().lock(),
            "\nP09_HELPER_IPC_BURST {timing} held=0"
        )
        .unwrap();
    }
}

#[test]
fn independent_process_cleans_accepted_input_on_parent_death_cancel_and_ack_loss() {
    for case in ["parent-death", "lost-ack", "cancel", "finish"] {
        process_case(case);
    }
}

#[test]
fn alive_parent_requires_real_progress_and_late_pulses_never_restart_owner() {
    for case in ["stalled", "stalled-up", "stalled-cancel", "steady-progress"] {
        process_case(case);
    }
}

#[test]
fn cancellation_of_queued_down_is_explicit_and_still_requires_final() {
    for case in ["midi-cancel-before-down", "cancel-clean"] {
        process_case(case);
    }
}

#[test]
fn independent_music_only_owner_rejects_voice_and_interaction_releases_notes() {
    for case in [
        "midi-complete",
        "midi-forbidden-voice",
        "midi-forbidden-interact",
        "midi-cancel",
        "midi-parent-death",
    ] {
        process_case(case);
    }
}
