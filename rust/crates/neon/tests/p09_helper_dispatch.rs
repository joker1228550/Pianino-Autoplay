#![cfg(windows)]
//! Exercise the real application entry point without a valid helper request.
//! No target, input backend, audio device or recovery lease is authorized.
use std::{
    ffi::c_void,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const FLAG: &str = "--p09-input-owner-v1";
const REJECTED: i32 = 2;
static NEXT: AtomicU64 = AtomicU64::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        loop {
            let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "pianino-p09-dispatch-{}-{stamp}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("dispatch fixture: {error}"),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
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

type Handle = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(callback: extern "system" fn(Handle, isize) -> i32, data: isize) -> i32;
    fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
}

fn owns_window(pid: u32) -> bool {
    struct Search {
        pid: u32,
        found: bool,
    }
    extern "system" fn visit(window: Handle, data: isize) -> i32 {
        // SAFETY: EnumWindows calls synchronously with this exclusive local
        // Search; the HWND is used only to query its process identity.
        let search = unsafe { &mut *(data as *mut Search) };
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(window, &mut owner) };
        search.found |= owner == search.pid;
        1
    }
    let mut search = Search { pid, found: false };
    // SAFETY: the callback and Search remain live throughout enumeration.
    assert_ne!(
        unsafe { EnumWindows(visit, (&mut search as *mut Search) as isize) },
        0,
        "could not inspect helper windows"
    );
    search.found
}

fn rejects_without_ui(exe: &Path, scratch: &Path, args: &[&str], payload: &[u8]) {
    assert!(
        payload.len() <= 32,
        "fixture must not fill the private pipe"
    );
    let profile = scratch.join("never-open-profile");
    let diagnostics = scratch.join("never-open-diagnostics");
    let mut process = Process(Some(
        Command::new(exe)
            .args(args)
            .current_dir(scratch)
            .env("LOCALAPPDATA", &profile)
            // Ordinary UI startup would reject this inherited copy origin
            // before loading a bank. Its exit code is 1, not helper code 2.
            .env("PIANINO_COPY", "invalid-copy-origin")
            .env("PIANINO_DIAGNOSTICS_DIR", &diagnostics)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start real application helper dispatch"),
    ));
    let child = process.0.as_mut().unwrap();
    let pid = child.id();
    {
        let mut input = child.stdin.take().expect("private helper input");
        // A bad argument may be rejected before reading stdin. BrokenPipe
        // is therefore allowed; all other write errors remain failures.
        if let Err(error) = input.write_all(payload) {
            assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
        }
    }
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        assert!(!owns_window(pid), "helper invocation opened a UI window");
        if let Some(status) = child.try_wait().unwrap() {
            assert_eq!(status.code(), Some(REJECTED), "args: {args:?}");
            break;
        }
        assert!(Instant::now() < deadline, "helper rejection did not finish");
        thread::sleep(Duration::from_millis(10));
    }
    process.0.take().unwrap().wait_with_output().unwrap();
    assert!(!profile.exists(), "helper touched the normal user profile");
    assert!(
        !diagnostics.exists(),
        "helper entered normal startup diagnostics"
    );
}

// Windows can briefly retain a mapped executable after the owned child has
// exited (including antivirus scanning). Retry only a sharing/lock violation;
// the deletion and final empty-directory assertions remain mandatory.
fn remove_released_executable(exe: &Path) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match fs::remove_file(exe) {
            Ok(()) => return,
            Err(error)
                if matches!(error.raw_os_error(), Some(32 | 33))
                    && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(20));
            }
            Err(error) => panic!("remove owned fixture executable: {error}"),
        }
    }
}

#[test]
fn fixture_cleanup_waits_only_for_a_released_windows_lock() {
    use std::os::windows::fs::OpenOptionsExt;
    let scratch = Scratch::new();
    let exe = scratch.0.join("locked.exe");
    fs::write(&exe, b"owned fixture").unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&exe)
        .unwrap();
    assert!(matches!(
        fs::remove_file(&exe).unwrap_err().raw_os_error(),
        Some(32 | 33)
    ));
    let release = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        drop(lock);
    });
    remove_released_executable(&exe);
    release.join().unwrap();
    assert!(!exe.exists());
}

#[test]
fn malformed_helper_is_rejected_before_ui_for_build_and_portable_names() {
    let scratch = Scratch::new();
    let source = Path::new(env!("CARGO_BIN_EXE_pianino-neon"));
    for name in ["pianino-neon.exe", "Pianino_Studio.exe"] {
        let exe = scratch.0.join(name);
        let bytes = fs::copy(source, &exe).expect("stage the exact application bytes");
        assert_eq!(bytes, source.metadata().unwrap().len());
        assert!(!scratch.0.join("bank.bin").exists());
        for args in [
            [FLAG, "--unexpected"],
            [FLAG, FLAG],
            [FLAG, "--ci"],
            ["--ci", FLAG],
            [FLAG, "--recognition-queue"],
        ] {
            rejects_without_ui(&exe, &scratch.0, &args, b"");
        }
        // The sole recognized flag must also reject a missing/truncated
        // private handshake, instead of falling back to ordinary startup.
        rejects_without_ui(&exe, &scratch.0, &[FLAG], b"");
        rejects_without_ui(&exe, &scratch.0, &[FLAG], &[0, 0, 0]);
        remove_released_executable(&exe);
    }
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 0);
}
