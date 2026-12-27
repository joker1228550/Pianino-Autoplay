//! Real processes and private stdio IPC around the production Game wire and
//! GameAccepted, with a fake sender and controlled observer state. No target,
//! native hook, SendInput, production launcher or recovery lease is used.
use super::*;
use crate::acapella::{
    game_collision::{self, CaptureGuard, Delivery},
    test_fs::TestDir,
};
use std::{
    cell::RefCell,
    fs::{self, OpenOptions},
    io::{Read, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command as ProcessCommand, Stdio},
    rc::Rc,
    sync::{Arc, atomic::AtomicU8, mpsc},
    thread,
    time::{Duration, Instant},
};

const FIXTURE: &str = "acapella::input::game_wire::worker_tests::process_fixture";
const ROLE: &str = "PIANINO_GAME_WIRE_TEST_ROLE";
const ROOT: &str = "PIANINO_GAME_WIRE_TEST_ROOT";
const CASE: &str = "PIANINO_GAME_WIRE_TEST_CASE";
const PREAMBLE: &[u8] = b"GAME_WIRE_FAKE_PROCESS_V1\n";
const OWNER_LIMIT: Duration = Duration::from_secs(3);
const CLEANUP_LIMIT: Duration = Duration::from_millis(3_500);
const HARD_LIMIT: Duration = Duration::from_secs(4);
const TEST_LIMIT: Duration = Duration::from_secs(10);
const A: PhysicalKey = PhysicalKey(30);
const B: PhysicalKey = PhysicalKey(48);
const A_BIT: u64 = 1 << 30;
const CLEAN: i32 = 72;
const RETAINED: i32 = 73;

fn await_value<T>(label: &str, mut read: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + TEST_LIMIT;
    loop {
        if let Some(value) = read() {
            return value;
        }
        assert!(Instant::now() < until, "Game wire fixture timeout: {label}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn command(role: &str, root: &Path, case: &str) -> ProcessCommand {
    let mut command = ProcessCommand::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", FIXTURE, "--nocapture", "--test-threads=1"])
        .env(ROLE, role)
        .env(ROOT, root)
        .env(CASE, case);
    command
}

struct ChildGuard(Option<Child>, Option<PathBuf>);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            if let Some(root) = &self.1 {
                // A failed launcher assertion must first allow the real
                // child's independent finally cleanup, not kill it at once.
                let _ = fs::write(root.join("abort"), b"1");
                drop(child.stdin.take());
                let until = Instant::now() + HARD_LIMIT + Duration::from_millis(500);
                while Instant::now() < until {
                    if child.try_wait().is_ok_and(|status| status.is_some()) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(windows)]
mod observed {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, timeout: u32) -> u32;
        fn GetExitCodeProcess(handle: *mut c_void, code: *mut u32) -> i32;
        fn TerminateProcess(handle: *mut c_void, code: u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    pub struct Process(*mut c_void);
    impl Process {
        pub fn open(pid: u32) -> Self {
            // Same retained-fixture-process contract as supervisor tests:
            // launcher waits at a barrier before fake Down can be accepted.
            let handle = unsafe { OpenProcess(0x0010_1001, 0, pid) };
            assert!(!handle.is_null());
            Self(handle)
        }
        pub fn wait(&self) -> Option<i32> {
            assert_eq!(unsafe { WaitForSingleObject(self.0, 10_000) }, 0);
            let mut code = 0;
            assert_ne!(unsafe { GetExitCodeProcess(self.0, &mut code) }, 0);
            Some(code as i32)
        }
    }
    impl Drop for Process {
        fn drop(&mut self) {
            // Parent teardown has already requested graceful fixture cleanup.
            // Force only this retained fake-only process after its hard bound.
            unsafe {
                if WaitForSingleObject(self.0, 4_500) != 0 {
                    TerminateProcess(self.0, 99);
                    WaitForSingleObject(self.0, 1_000);
                }
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod observed {
    use super::*;
    // Read-only identity/liveness observation. Teardown never signals a PID
    // found again by lookup; the fake owner has its own hard lifetime limit.
    fn state(pid: u32) -> Option<(String, char, Option<i32>)> {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let fields: Vec<_> = stat.rsplit_once(") ")?.1.split_whitespace().collect();
        Some((
            fields.get(19)?.to_string(),
            fields.first()?.chars().next()?,
            fields
                .get(49)
                .and_then(|n| n.parse::<u32>().ok())
                .map(|n| (n >> 8) as i32),
        ))
    }
    pub struct Process {
        pid: u32,
        start: String,
    }
    impl Process {
        pub fn open(pid: u32) -> Self {
            Self {
                pid,
                start: state(pid).expect("fixture process at barrier").0,
            }
        }
        fn exited(&self) -> Option<Option<i32>> {
            match state(self.pid) {
                None => Some(None),
                Some((start, _, _)) if start != self.start => Some(None),
                Some((_, 'Z' | 'X', code)) => Some(code),
                _ => None,
            }
        }
        pub fn wait(&self) -> Option<i32> {
            await_value("independent fake child exit", || self.exited())
        }
    }
    impl Drop for Process {
        fn drop(&mut self) {
            let until = Instant::now() + HARD_LIMIT + Duration::from_secs(1);
            while self.exited().is_none() && Instant::now() < until {
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

struct CaseGuard {
    root: TestDir,
    launcher: ChildGuard,
    owner: Option<observed::Process>,
}

impl Drop for CaseGuard {
    fn drop(&mut self) {
        // Also runs when the parent assertion/await fails. Closing the real
        // launcher pipe and this marker both drive the child's finally path.
        let _ = fs::write(self.root.0.join("abort"), b"1");
        if let Some(child) = &mut self.launcher.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
        drop(self.owner.take()); // Keep the directory alive through cleanup.
    }
}

fn append(root: &Path, name: &str, value: &str) {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join(name))
        .unwrap();
    writeln!(file, "{value}").unwrap();
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

struct Fake {
    root: PathBuf,
    case: String,
    capture: Rc<RefCell<CaptureGuard>>,
}

impl Writer for Fake {
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Delivery {
        append(&self.root, "edges", &format!("{edge:?}:{}", key.0));
        if edge == Edge::Down {
            if matches!(
                self.case.as_str(),
                "accepted-revoked" | "parent-death-human"
            ) {
                let _ = self
                    .capture
                    .borrow_mut()
                    .observe(key.0 as u8, true, 1, false);
            } else if self.case == "parent-death-capture" {
                self.capture.borrow().invalidate();
            }
            fs::write(self.root.join("down-observed"), b"1").unwrap();
            if self.case == "unknown-delivery" {
                return Delivery::Unknown;
            }
        }
        if edge == Edge::Up && self.case == "parent-death-unknown-up" {
            return Delivery::Unknown;
        }
        Delivery::Accepted
    }
}

fn read_reply(input: &mut impl Read) -> Reply {
    let mut bytes = [0; FRAME];
    input.read_exact(&mut bytes).unwrap();
    Reply::decode(&bytes).expect("strict Game-only reply")
}

fn first_reply(output: &mut ChildStdout) -> Identity {
    // Only this test skips libtest's bounded prefix. Production decoding
    // never scans past malformed bytes or searches for another magic value.
    let mut matched = 0;
    for _ in 0..4_096 {
        let mut byte = [0];
        output.read_exact(&mut byte).unwrap();
        matched = if byte[0] == PREAMBLE[matched] {
            matched + 1
        } else {
            usize::from(byte[0] == PREAMBLE[0])
        };
        if matched == PREAMBLE.len() {
            let mut identity = [0; 16];
            output.read_exact(&mut identity).unwrap();
            return Identity::new(
                u64::from_le_bytes(identity[..8].try_into().unwrap()),
                u64::from_le_bytes(identity[8..].try_into().unwrap()),
            )
            .unwrap();
        }
    }
    panic!("fixture private protocol preamble missing");
}

fn exchange(input: &mut impl Write, output: &mut impl Read, request: Request) -> Reply {
    input.write_all(&request.encode()).unwrap();
    input.flush().unwrap();
    Pending::new(request)
        .accept(read_reply(output))
        .unwrap()
        .reply()
}

fn request(identity: Identity, sequence: u64, command: Command) -> Request {
    // Deliberately enormous. The child fixture lifetime is independent.
    Request::new(identity, sequence, command, u64::MAX).unwrap()
}

fn as_edge(reply: Reply) -> EdgeReply {
    let Reply::Edge(reply) = reply else {
        panic!("exact edge reply required")
    };
    reply
}

fn as_state(reply: Reply) -> StateReply {
    let Reply::State(reply) = reply else {
        panic!("global state reply required")
    };
    reply
}

fn launch_owner(root: &Path, case: &str) {
    let mut process = ChildGuard(
        Some(
            command("owner", root, case)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .spawn()
                .unwrap(),
        ),
        Some(root.to_path_buf()),
    );
    let child = process.0.as_mut().unwrap();
    fs::write(root.join("owner-pid"), child.id().to_string()).unwrap();
    await_value("parent retained child before fake output", || {
        root.join("go").exists().then_some(())
    });
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap();
    let identity = first_reply(&mut output);
    let down = request(identity, 1, Command::Edge(A, Edge::Down));
    if case == "lost-ack" {
        drop(output); // A real closed read end, while the launcher stays alive.
        input.write_all(&down.encode()).unwrap();
        input.flush().unwrap();
        await_value("cleanup after broken ACK pipe", || {
            root.join("done").exists().then_some(())
        });
        fs::write(root.join("launcher-alive-after-cleanup"), b"1").unwrap();
    } else if case.starts_with("parent-death") {
        input.write_all(&down.encode()).unwrap();
        input.flush().unwrap();
        await_value("accepted fake Down before parent death", || {
            root.join("down-observed").exists().then_some(())
        });
        std::process::exit(17); // No Rust Drop: only the independent child remains.
    } else {
        if case == "stale-epoch" {
            let stale = request(
                Identity::new(identity.session(), identity.epoch() + 1).unwrap(),
                99,
                Command::Stop,
            );
            input.write_all(&stale.encode()).unwrap();
        }
        let reply = as_edge(exchange(&mut input, &mut output, down));
        assert_eq!(reply.snapshot().possible_owned(), A_BIT);
        if case == "launcher-failure" {
            assert!(
                root.join("deliberately-missing-await-result").exists(),
                "fixture parent assertion failed after actual Down"
            );
        } else if case == "accepted-revoked" {
            assert_eq!(reply.delivery(), DeliveryFact::Accepted);
            assert!(reply.result().is_err());
            let retained = as_state(exchange(
                &mut input,
                &mut output,
                request(identity, 2, Command::Cleanup),
            ));
            assert!(!retained.clean());
            fs::write(root.join("allow-human-release"), b"1").unwrap();
            assert!(
                as_state(exchange(
                    &mut input,
                    &mut output,
                    request(identity, 3, Command::Cleanup)
                ))
                .clean()
            );
        } else if case == "local-stop" {
            assert_eq!(reply.delivery(), DeliveryFact::Accepted);
            let stopped = as_state(exchange(
                &mut input,
                &mut output,
                request(identity, 2, Command::Stop),
            ));
            assert_eq!(stopped.snapshot().boundary(), Ok(()));
            let denied = as_edge(exchange(
                &mut input,
                &mut output,
                request(identity, 3, Command::Edge(B, Edge::Down)),
            ));
            assert_eq!(denied.delivery(), DeliveryFact::WriterNotCalled);
            assert_eq!(denied.result(), Err(OwnerError::Stopped));
            assert!(
                as_state(exchange(
                    &mut input,
                    &mut output,
                    request(identity, 4, Command::Cleanup)
                ))
                .clean()
            );
        } else if case == "lifetime" {
            await_value("independent child lifetime bound", || {
                root.join("done").exists().then_some(())
            });
            fs::write(root.join("launcher-alive-after-cleanup"), b"1").unwrap();
        } else {
            assert_eq!(
                reply.delivery(),
                if case == "unknown-delivery" {
                    DeliveryFact::Unknown
                } else {
                    DeliveryFact::Accepted
                }
            );
            assert!(
                as_state(exchange(
                    &mut input,
                    &mut output,
                    request(identity, 2, Command::Cleanup)
                ))
                .clean()
            );
        }
    }
    drop(input);
    let status = await_value("child exit observed by launcher", || {
        child.try_wait().unwrap()
    });
    assert_eq!(status.code(), Some(CLEAN));
    fs::write(
        root.join("launcher-checked-exit"),
        status.code().unwrap().to_string(),
    )
    .unwrap();
}

fn run_owner(root: &Path, case: &str) -> i32 {
    let origin = Instant::now();
    // A final fallback bounds even an accidental blocking bug in this fake
    // test owner. It never declares clean or touches real input/resources.
    let watchdog_root = root.to_path_buf();
    thread::spawn(move || {
        thread::sleep(HARD_LIMIT);
        let _ = fs::write(watchdog_root.join("hard-timeout"), b"cleanup unconfirmed");
        std::process::exit(98);
    });
    let now = || u64::try_from(origin.elapsed().as_nanos()).unwrap();
    let (mut capture, gate) = game_collision::bind(
        Token::fixture(0x31_87_47, 19),
        [A_BIT | (1 << 48), A_BIT],
        Arc::new(AtomicU8::new(0)),
    );
    capture.seed(0, 0);
    let capture = Rc::new(RefCell::new(capture));
    let fake = Fake {
        root: root.to_path_buf(),
        case: case.to_owned(),
        capture: Rc::clone(&capture),
    };
    let mut endpoint = Endpoint::new(GameAccepted::new(gate, fake));
    let (send, receive) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut input = stdin.lock();
        loop {
            let mut bytes = [0; FRAME];
            let next = input.read_exact(&mut bytes).ok().map(|()| bytes);
            let closed = next.is_none();
            if send.send(next).is_err() || closed {
                return;
            }
        }
    });
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    let mut released = false;
    let mut release = || {
        if !released && root.join("allow-human-release").exists() {
            let _ = capture.borrow_mut().observe(30, false, 2, false);
            released = true;
        }
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        output.write_all(PREAMBLE).unwrap();
        output
            .write_all(&endpoint.identity().session().to_le_bytes())
            .unwrap();
        output
            .write_all(&endpoint.identity().epoch().to_le_bytes())
            .unwrap();
        output.flush().unwrap();
        loop {
            if root.join("abort").exists() {
                break "parent-test-abort";
            }
            if origin.elapsed() >= OWNER_LIMIT {
                break "lifetime";
            }
            release();
            let bytes = match receive.recv_timeout(Duration::from_millis(20)) {
                Ok(Some(bytes)) => bytes,
                Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => break "input-closed",
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
            };
            release();
            let request = match Request::decode(&bytes) {
                Ok(request) => request,
                Err(_) => break "invalid-frame",
            };
            let reply = match endpoint.apply(request, now) {
                Ok(reply) => reply,
                Err(Error::StaleIdentity) => {
                    fs::write(root.join("stale-rejected"), b"1").unwrap();
                    continue;
                }
                Err(_) => break "invalid-request",
            };
            let bytes = reply.encode();
            assert_eq!(Reply::decode(&bytes), Ok(reply));
            append(root, "replies", &hex(&bytes));
            if matches!(request.command(), Command::Edge(_, Edge::Down)) && request.sequence() == 1
            {
                fs::write(root.join("down-reply.bin"), bytes).unwrap();
            }
            if output
                .write_all(&bytes)
                .and_then(|()| output.flush())
                .is_err()
            {
                break "ack-broken";
            }
        }
    }));
    let reason = result.unwrap_or("fixture-panic");
    // This finally path is outside the request loop and also runs on panic,
    // parent disappearance, broken ACK, malformed data and timeout.
    let terminal = endpoint
        .interrupt(CLEANUP_LIMIT.as_nanos() as u64, now)
        .unwrap();
    let state = as_state(terminal);
    let code = if state.clean() { CLEAN } else { RETAINED };
    let bytes = terminal.encode();
    assert_eq!(Reply::decode(&bytes), Ok(terminal));
    let terminal_sent = output
        .write_all(&bytes)
        .and_then(|()| output.flush())
        .is_ok();
    fs::write(root.join("terminal.tmp"), bytes).unwrap();
    fs::rename(root.join("terminal.tmp"), root.join("terminal.bin")).unwrap();
    fs::write(
        root.join("outcome"),
        format!(
            "reason={reason}\ncode={code}\nterminal_sent={terminal_sent}\nowner_pid={}\n",
            std::process::id()
        ),
    )
    .unwrap();
    fs::write(root.join("done"), b"1").unwrap();
    code
}

#[test]
fn process_fixture() {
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

fn process_case(case: &str, expected_mask: u64) {
    let root = TestDir::new("game-wire-process");
    let launcher = command("launcher", &root.0, case)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let launcher_pid = launcher.id();
    let mut run = CaseGuard {
        root,
        launcher: ChildGuard(Some(launcher), None),
        owner: None,
    };
    let owner_pid = await_value("independent owner identity", || {
        fs::read_to_string(run.root.0.join("owner-pid"))
            .ok()?
            .parse::<u32>()
            .ok()
    });
    assert_ne!(owner_pid, launcher_pid);
    assert_ne!(owner_pid, std::process::id());
    run.owner = Some(observed::Process::open(owner_pid));
    fs::write(run.root.0.join("go"), b"1").unwrap();
    let exit = run.owner.as_ref().unwrap().wait();
    await_value("raw terminal receipt", || {
        run.root.0.join("done").exists().then_some(())
    });
    let expected_exit = if expected_mask == 0 { CLEAN } else { RETAINED };
    if let Some(exit) = exit {
        assert_eq!(exit, expected_exit, "{case}");
    }
    await_value("launcher exit", || {
        run.launcher.0.as_mut().unwrap().try_wait().unwrap()
    });
    let output = run.launcher.0.take().unwrap().wait_with_output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(if case.starts_with("parent-death") {
            17
        } else if case == "launcher-failure" {
            101
        } else {
            0
        }),
        "{case}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    if case == "launcher-failure" {
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("fixture parent assertion failed after actual Down")
        );
    }
    assert!(!run.root.0.join("hard-timeout").exists());
    let bytes = fs::read(run.root.0.join("terminal.bin")).unwrap();
    let terminal = Reply::decode(&bytes).unwrap();
    let state = as_state(terminal);
    assert_eq!(state.kind(), StateKind::Terminal);
    assert_eq!(state.snapshot().possible_owned(), expected_mask);
    assert_eq!(state.clean(), expected_mask == 0);
    assert!(state.snapshot().finished_ns() < HARD_LIMIT.as_nanos() as u64);
    let outcome = fs::read_to_string(run.root.0.join("outcome")).unwrap();
    assert!(outcome.contains(&format!("code={expected_exit}\n")));
    let reason = outcome
        .lines()
        .find_map(|line| line.strip_prefix("reason="))
        .unwrap();
    assert!(matches!(
        reason,
        "input-closed" | "ack-broken" | "parent-test-abort" | "lifetime"
    ));
    let terminal_sent = outcome
        .lines()
        .find_map(|line| line.strip_prefix("terminal_sent="))
        .unwrap();
    let trace = fs::read_to_string(run.root.0.join("edges")).unwrap();
    assert_eq!(trace.lines().filter(|&s| s == "Down:30").count(), 1);
    assert_eq!(trace.lines().filter(|&s| s == "Down:48").count(), 0);
    assert_eq!(
        trace.lines().filter(|&s| s == "Up:30").count(),
        usize::from(expected_mask == 0 || case == "parent-death-unknown-up")
    );
    let down =
        as_edge(Reply::decode(&fs::read(run.root.0.join("down-reply.bin")).unwrap()).unwrap());
    assert_eq!(
        down.delivery(),
        if case == "unknown-delivery" {
            DeliveryFact::Unknown
        } else {
            DeliveryFact::Accepted
        }
    );
    assert_eq!(down.snapshot().possible_owned(), A_BIT);
    if matches!(
        case,
        "accepted-revoked" | "parent-death-human" | "parent-death-capture"
    ) {
        assert!(down.result().is_err());
    }
    if matches!(case, "lost-ack" | "lifetime") {
        assert!(run.root.0.join("launcher-alive-after-cleanup").exists());
    }
    if case == "lost-ack" {
        assert!(outcome.contains("reason=ack-broken\n"));
    }
    if case == "stale-epoch" {
        assert!(run.root.0.join("stale-rejected").exists());
    }
    if case == "lifetime" {
        assert!(outcome.contains("reason=lifetime\n"));
        assert!(state.snapshot().received_ns() >= OWNER_LIMIT.as_nanos() as u64);
        assert_eq!(down.snapshot().deadline_ns(), u64::MAX);
    }
    let mut pending = Pending::new(request(state.identity(), 2, Command::Edge(A, Edge::Up)));
    assert_eq!(pending.accept(terminal), Err(Error::WrongReply));
    println!(
        "GAME_WIRE_CHILD_PASS case={case} launcher_pid={launcher_pid} owner_pid={owner_pid} reason={reason} terminal_sent={terminal_sent} remaining={expected_mask} received_ns={} finished_ns={} deadline_ns={} terminal_hex={} down_hex={} native_input=false production_launcher=false",
        state.snapshot().received_ns(),
        state.snapshot().finished_ns(),
        state.snapshot().deadline_ns(),
        hex(&bytes),
        hex(&Reply::Edge(down).encode())
    );
}

#[test]
fn child_preserves_accepted_revoked_delivery_and_guarded_cleanup() {
    process_case("accepted-revoked", 0);
}

#[test]
fn child_lost_ack_cleans_while_the_launcher_remains_alive() {
    process_case("lost-ack", 0);
}

#[test]
fn child_parent_assertion_failure_still_runs_independent_finally_cleanup() {
    process_case("launcher-failure", 0);
}

#[test]
fn child_parent_death_releases_only_known_unblocked_possible_output() {
    for (case, remaining) in [
        ("parent-death", 0),
        ("parent-death-human", A_BIT),
        ("parent-death-capture", A_BIT),
        ("parent-death-unknown-up", A_BIT),
    ] {
        process_case(case, remaining);
    }
}

#[test]
fn child_local_stop_and_stale_epoch_cannot_restart_current_output() {
    process_case("local-stop", 0);
    process_case("stale-epoch", 0);
}

#[test]
fn child_unknown_delivery_requires_an_exact_guarded_cleanup() {
    process_case("unknown-delivery", 0);
}

#[test]
fn child_lifetime_is_bounded_independently_of_parent_request_deadline() {
    process_case("lifetime", 0);
}
