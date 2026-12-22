//! A maintenance child belongs to its owner's job before its first instruction.
//! No post-spawn assignment window is permitted: an owner crash must also end
//! the child. This module is used only on the background supervisor thread.
use std::{
    alloc::{Layout, alloc_zeroed, dealloc},
    ffi::{OsStr, OsString, c_void},
    fs::File,
    io,
    marker::PhantomData,
    mem::{size_of, size_of_val},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::ExitStatusExt,
    },
    path::Path,
    process::ExitStatus,
    ptr::{NonNull, null, null_mut},
};

type Handle = *mut c_void;
const HANDLE_LIST: usize = 0x0002_0002;
const JOB_LIST: usize = 0x0002_000d;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 258;
const INFINITE: u32 = u32::MAX;
const COMMAND_LIMIT: usize = 32_767;

#[repr(C)]
#[derive(Default)]
struct BasicLimits {
    process_time: i64,
    job_time: i64,
    flags: u32,
    working_set_min: usize,
    working_set_max: usize,
    active_processes: u32,
    affinity: usize,
    priority: u32,
    scheduling: u32,
}

#[repr(C)]
#[derive(Default)]
struct ExtendedLimits {
    basic: BasicLimits,
    io_counters: [u64; 6],
    process_memory: usize,
    job_memory: usize,
    peak_process_memory: usize,
    peak_job_memory: usize,
}

#[repr(C)]
#[derive(Default)]
struct StartupInfo {
    size: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    x: u32,
    y: u32,
    x_size: u32,
    y_size: u32,
    x_chars: u32,
    y_chars: u32,
    fill: u32,
    flags: u32,
    show: u16,
    reserved_size: u16,
    reserved_bytes: *mut u8,
    stdin: Handle,
    stdout: Handle,
    stderr: Handle,
}

#[repr(C)]
struct StartupInfoEx {
    basic: StartupInfo,
    attributes: *mut c_void,
}

#[repr(C)]
#[derive(Default)]
struct ProcessInfo {
    process: Handle,
    thread: Handle,
    process_id: u32,
    thread_id: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> Handle;
    fn SetInformationJobObject(job: Handle, class: i32, data: *const c_void, size: u32) -> i32;
    fn TerminateJobObject(job: Handle, code: u32) -> i32;
    fn CreatePipe(
        read: *mut Handle,
        write: *mut Handle,
        attributes: *const c_void,
        size: u32,
    ) -> i32;
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        attributes: *const c_void,
        creation: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
    fn SetHandleInformation(handle: Handle, mask: u32, flags: u32) -> i32;
    fn InitializeProcThreadAttributeList(
        list: *mut c_void,
        count: u32,
        flags: u32,
        size: *mut usize,
    ) -> i32;
    fn UpdateProcThreadAttribute(
        list: *mut c_void,
        flags: u32,
        attribute: usize,
        value: *mut c_void,
        size: usize,
        previous: *mut c_void,
        returned_size: *mut usize,
    ) -> i32;
    fn DeleteProcThreadAttributeList(list: *mut c_void);
    fn CreateProcessW(
        application: *const u16,
        command: *mut u16,
        process_attributes: *const c_void,
        thread_attributes: *const c_void,
        inherit_handles: i32,
        flags: u32,
        environment: *const c_void,
        directory: *const u16,
        startup: *mut StartupInfo,
        process: *mut ProcessInfo,
    ) -> i32;
    fn WaitForSingleObject(handle: Handle, timeout_ms: u32) -> u32;
    fn GetExitCodeProcess(process: Handle, code: *mut u32) -> i32;
}

fn checked(success: i32) -> io::Result<()> {
    if success == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

// Call only for a newly returned handle, before another Win32 call can
// replace its error. The two failure sentinels never become OwnedHandle.
unsafe fn owned(raw: Handle) -> io::Result<OwnedHandle> {
    if raw.is_null() || raw as isize == -1 {
        Err(io::Error::last_os_error())
    } else {
        // SAFETY: the caller transfers the newly created unique handle.
        Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
    }
}

struct Attributes<'a> {
    memory: NonNull<c_void>,
    layout: Layout,
    initialized: bool,
    values: PhantomData<&'a mut Handle>,
}

impl<'a> Attributes<'a> {
    fn new(handles: &'a mut [Handle; 3], jobs: &'a mut [Handle; 1]) -> io::Result<Self> {
        let mut bytes = 0;
        // SAFETY: the documented sizing call writes only bytes and is
        // expected to fail with ERROR_INSUFFICIENT_BUFFER.
        let sized = unsafe { InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut bytes) };
        let error = io::Error::last_os_error();
        if sized != 0 || error.raw_os_error() != Some(122) || bytes == 0 || bytes > 65_536 {
            return Err(io::Error::other("Invalid process attribute buffer size"));
        }
        // Windows heap alignment is at most 16 for this opaque structure.
        let layout = Layout::from_size_align(bytes, 16)
            .map_err(|_| io::Error::other("Invalid process attribute layout"))?;
        // SAFETY: the validated nonzero layout is retained for deallocation.
        let memory = NonNull::new(unsafe { alloc_zeroed(layout) }.cast::<c_void>())
            .ok_or_else(|| io::Error::from(io::ErrorKind::OutOfMemory))?;
        let mut list = Self {
            memory,
            layout,
            initialized: false,
            values: PhantomData,
        };
        // SAFETY: memory has exactly the reported size and sufficient alignment.
        checked(unsafe {
            InitializeProcThreadAttributeList(list.memory.as_ptr(), 2, 0, &mut bytes)
        })?;
        list.initialized = true;
        for (attribute, values) in [(HANDLE_LIST, &mut handles[..]), (JOB_LIST, &mut jobs[..])] {
            // SAFETY: both arrays and all their owned handles live until
            // after DeleteProcThreadAttributeList, enforced by this borrow.
            checked(unsafe {
                UpdateProcThreadAttribute(
                    list.memory.as_ptr(),
                    0,
                    attribute,
                    values.as_mut_ptr().cast(),
                    size_of_val(values),
                    null_mut(),
                    null_mut(),
                )
            })?;
        }
        Ok(list)
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: delete only an initialized list, then free its original
        // allocation once. Attribute value storage still outlives this drop.
        unsafe {
            if self.initialized {
                DeleteProcThreadAttributeList(self.memory.as_ptr());
            }
            dealloc(self.memory.as_ptr().cast(), self.layout);
        }
    }
}

fn pipe() -> io::Result<(File, OwnedHandle)> {
    let (mut read, mut write) = (null_mut(), null_mut());
    // SAFETY: null security attributes create both ends non-inheritable.
    checked(unsafe { CreatePipe(&mut read, &mut write, null(), 0) })?;
    // SAFETY: successful CreatePipe returns two independently owned handles.
    let (read, write) = unsafe { (owned(read)?, owned(write)?) };
    // Only the child end becomes inheritable; the parent end never does.
    // SAFETY: write is a live handle and 1 is HANDLE_FLAG_INHERIT.
    checked(unsafe { SetHandleInformation(write.as_raw_handle(), 1, 1) })?;
    Ok((File::from(read), write))
}

fn stdin_cancel_pipe() -> io::Result<(OwnedHandle, File)> {
    let (mut read, mut write) = (null_mut(), null_mut());
    // SAFETY: both newly created handles start non-inheritable. Only the
    // child's read end is put in the existing explicit handle allowlist.
    checked(unsafe { CreatePipe(&mut read, &mut write, null(), 16 * 1024) })?;
    let (read, write) = unsafe { (owned(read)?, owned(write)?) };
    checked(unsafe { SetHandleInformation(read.as_raw_handle(), 1, 1) })?;
    Ok((read, File::from(write)))
}

fn stdin_null() -> io::Result<OwnedHandle> {
    let name: Vec<u16> = OsStr::new(r"\\.\NUL").encode_wide().chain([0]).collect();
    // SAFETY: the NUL device name is terminated and no handle is inherited
    // until SetHandleInformation succeeds. GENERIC_READ, OPEN_EXISTING.
    let handle = unsafe {
        owned(CreateFileW(
            name.as_ptr(),
            0x8000_0000,
            3,
            null(),
            3,
            0x80,
            null_mut(),
        ))?
    };
    // SAFETY: this is the child's dedicated, live stdin handle.
    checked(unsafe { SetHandleInformation(handle.as_raw_handle(), 1, 1) })?;
    Ok(handle)
}

fn append(out: &mut Vec<u16>, unit: u16, count: usize) -> io::Result<()> {
    if count > (COMMAND_LIMIT - 1).saturating_sub(out.len()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Command line is too long",
        ));
    }
    out.resize(out.len() + count, unit);
    Ok(())
}

fn quoted(out: &mut Vec<u16>, argument: &OsStr) -> io::Result<()> {
    append(out, b'"' as u16, 1)?;
    let mut slashes = 0;
    for unit in argument.encode_wide() {
        if unit == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "NUL in process argument",
            ));
        }
        if unit == b'\\' as u16 {
            slashes += 1;
            if slashes >= COMMAND_LIMIT {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Command line is too long",
                ));
            }
            continue;
        }
        append(
            out,
            b'\\' as u16,
            if unit == b'"' as u16 {
                slashes * 2 + 1
            } else {
                slashes
            },
        )?;
        append(out, unit, 1)?;
        slashes = 0;
    }
    append(out, b'\\' as u16, slashes * 2)?;
    append(out, b'"' as u16, 1)
}

fn command_line(exe: &Path, args: &[OsString]) -> io::Result<(Vec<u16>, Vec<u16>)> {
    if !exe.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Executable path must be absolute",
        ));
    }
    let mut application = Vec::new();
    for unit in exe.as_os_str().encode_wide() {
        if unit == 0 || unit == b'"' as u16 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid executable path",
            ));
        }
        append(&mut application, unit, 1)?;
    }
    application.push(0);
    let mut line = Vec::new();
    quoted(&mut line, exe.as_os_str())?;
    for argument in args {
        append(&mut line, b' ' as u16, 1)?;
        quoted(&mut line, argument)?;
    }
    line.push(0);
    Ok((application, line))
}

pub(in crate::win) struct Process {
    pub(in crate::win) stdout: Option<File>,
    pub(in crate::win) stderr: Option<File>,
    cancel_input: Option<File>,
    process: OwnedHandle,
    job: Option<OwnedHandle>,
    status: Option<ExitStatus>,
    #[cfg(test)]
    pid: u32,
}

impl Process {
    pub(in crate::win) fn spawn(exe: &Path, args: &[OsString]) -> io::Result<Self> {
        Self::spawn_mode(exe, args, false)
    }

    /// A private pipe, not a public named event or a filesystem marker.
    pub(in crate::win) fn spawn_cancellable(exe: &Path, args: &[OsString]) -> io::Result<Self> {
        Self::spawn_mode(exe, args, true)
    }

    fn spawn_mode(exe: &Path, args: &[OsString], cancellable: bool) -> io::Result<Self> {
        let (application, mut command) = command_line(exe, args)?;
        // SAFETY: an unnamed job with null security attributes is not
        // inheritable. It is never included in HANDLE_LIST below.
        let job = unsafe { owned(CreateJobObjectW(null(), null()))? };
        let limits = ExtendedLimits {
            basic: BasicLimits {
                flags: 0x2000,
                ..Default::default()
            }, // KILL_ON_JOB_CLOSE
            ..Default::default()
        };
        // SAFETY: class 9 is JobObjectExtendedLimitInformation, with its
        // exact repr(C) structure size. No breakaway limit is enabled.
        checked(unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                9,
                (&limits as *const ExtendedLimits).cast(),
                size_of::<ExtendedLimits>() as u32,
            )
        })?;
        let (stdin, cancel_input) = if cancellable {
            let (reader, writer) = stdin_cancel_pipe()?;
            (reader, Some(writer))
        } else {
            (stdin_null()?, None)
        };
        let (stdout, out_child) = pipe()?;
        let (stderr, err_child) = pipe()?;
        let mut inherited = [
            stdin.as_raw_handle(),
            out_child.as_raw_handle(),
            err_child.as_raw_handle(),
        ];
        let mut jobs = [job.as_raw_handle()];
        let attributes = Attributes::new(&mut inherited, &mut jobs)?;
        let mut startup = StartupInfoEx {
            basic: StartupInfo {
                size: size_of::<StartupInfoEx>() as u32,
                flags: 0x100, // STARTF_USESTDHANDLES
                stdin: stdin.as_raw_handle(),
                stdout: out_child.as_raw_handle(),
                stderr: err_child.as_raw_handle(),
                ..Default::default()
            },
            attributes: attributes.memory.as_ptr(),
        };
        let mut result = ProcessInfo::default();
        // SAFETY: every pointer remains live for the call. The explicit
        // application path bypasses shell/PATH lookup. JOB_LIST assigns
        // before execution; HANDLE_LIST permits only the three child ends.
        // EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW.
        checked(unsafe {
            CreateProcessW(
                application.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                1,
                0x0008_0000 | 0x0800_0000,
                null(),
                null(),
                &mut startup.basic,
                &mut result,
            )
        })?;
        // SAFETY: successful creation transfers two unique handles. The
        // primary thread handle is unnecessary after atomic job assignment.
        let process = unsafe { OwnedHandle::from_raw_handle(result.process) };
        // SAFETY: the primary thread handle is independently owned.
        drop(unsafe { OwnedHandle::from_raw_handle(result.thread) });
        Ok(Self {
            stdout: Some(stdout),
            stderr: Some(stderr),
            cancel_input,
            process,
            job: Some(job),
            status: None,
            #[cfg(test)]
            pid: result.process_id,
        })
    }

    pub(in crate::win) fn authorize_cancellable(&mut self) -> io::Result<()> {
        self.authorize_cancellable_packet(b"S")
    }

    pub(in crate::win) fn authorize_cancellable_packet(&mut self, packet: &[u8]) -> io::Result<()> {
        use std::io::Write;
        if packet.is_empty() || packet.len() > 8195 {
            return Err(io::Error::other("Invalid private request length"));
        }
        self.cancel_input
            .as_mut()
            .ok_or_else(|| io::Error::other("Missing private cancellation pipe"))?
            .write_all(packet)
    }

    pub(in crate::win) fn request_cooperative_cancel(&mut self) {
        // EOF releases the child's blocking reader without a named object,
        // a shared path, a second process, or any unowned file deletion.
        self.cancel_input.take();
    }

    fn observe(&mut self, timeout_ms: u32) -> io::Result<Option<ExitStatus>> {
        if let Some(status) = self.status {
            return Ok(Some(status));
        }
        // SAFETY: the process handle remains owned throughout the wait.
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), timeout_ms) } {
            WAIT_OBJECT_0 => {
                let mut code = 0;
                // SAFETY: the signalled process has a final code; 259 is
                // allowed as an actual exit code and is not a liveness test.
                checked(unsafe { GetExitCodeProcess(self.process.as_raw_handle(), &mut code) })?;
                let status = ExitStatus::from_raw(code);
                self.status = Some(status);
                // A descendant may still hold the companion's inherited
                // stdout/stderr after its direct parent has exited. Close
                // the private job before the supervisor joins pipe readers;
                // waiting for EOF first would keep both the job and those
                // descendants alive indefinitely.
                self.job.take();
                Ok(Some(status))
            }
            WAIT_TIMEOUT => Ok(None),
            u32::MAX => Err(io::Error::last_os_error()),
            _ => Err(io::Error::other("Unexpected process wait result")),
        }
    }

    pub(in crate::win) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.observe(0)
    }

    pub(in crate::win) fn wait(&mut self) -> io::Result<ExitStatus> {
        self.observe(INFINITE)?
            .ok_or_else(|| io::Error::other("Process wait timed out"))
    }

    pub(in crate::win) fn kill(&mut self) -> io::Result<()> {
        if self.try_wait()?.is_some() {
            return Ok(());
        }
        let job = self
            .job
            .as_ref()
            .ok_or_else(|| io::Error::other("Process job is closed"))?;
        // SAFETY: only this child's private job and its descendants are
        // terminated. Callers use this for read-only scans, not live cleanup.
        checked(unsafe { TerminateJobObject(job.as_raw_handle(), 1) })
    }

    #[cfg(test)]
    pub(super) fn pid(&self) -> u32 {
        self.pid
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.stdout.take();
        self.stderr.take();
        self.cancel_input.take();
        // Closing the last, never-inherited job handle terminates remaining
        // children even during unwinding. The same close happens in Windows
        // if this owner is killed, without requiring any Rust code to run.
        self.job.take();
        if self.status.is_none() {
            // SAFETY: this is the supervisor thread, never an HWND callback.
            // Retain the process handle until termination has been observed.
            unsafe {
                WaitForSingleObject(self.process.as_raw_handle(), INFINITE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Child, Command, Stdio},
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };

    const GATE: &str = "PIANINO_MAINTENANCE_PROCESS_FIXTURE";
    const CHILD: &str = "win::data::process::tests::native_fixture_child";
    const SUPERVISOR: &str = "win::data::process::tests::native_fixture_supervisor";
    const TREE: &str = "win::data::process::tests::native_fixture_tree";
    const TREE_SUPERVISOR: &str = "win::data::process::tests::native_fixture_tree_supervisor";
    const READY: &str = "PIANINO_MAINTENANCE_CHILD_READY";

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn TerminateProcess(process: Handle, code: u32) -> i32;
    }

    struct Supervisor(Child);
    impl Drop for Supervisor {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    struct TestChild(OwnedHandle);
    impl Drop for TestChild {
        fn drop(&mut self) {
            // SAFETY: the handle was opened for the exact PID reported by
            // our fixture, while its supervisor and child were still alive.
            // This fallback also removes an orphan if the regression fails.
            unsafe {
                if WaitForSingleObject(self.0.as_raw_handle(), 0) == WAIT_TIMEOUT {
                    TerminateProcess(self.0.as_raw_handle(), 1);
                    WaitForSingleObject(self.0.as_raw_handle(), 5_000);
                }
            }
        }
    }

    #[test]
    fn native_fixture_child() {
        if std::env::var(GATE).as_deref() != Ok("1") {
            return;
        }
        println!("\n{READY}");
        io::stdout().flush().unwrap();
        loop {
            thread::park();
        }
    }

    #[test]
    fn native_fixture_supervisor() {
        if std::env::var(GATE).as_deref() != Ok("1") {
            return;
        }
        let exe = std::env::current_exe().unwrap();
        let args = ["--exact", CHILD, "--nocapture", "--test-threads=1"].map(OsString::from);
        let mut child = Process::spawn(&exe, &args).unwrap();
        println!("\nPIANINO_MAINTENANCE_CHILD_PID={}", child.pid());
        io::stdout().flush().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        loop {
            line.clear();
            assert!(
                reader.read_line(&mut line).unwrap() > 0,
                "child exited before ready"
            );
            assert!(line.len() < 1024);
            if line.trim() == READY {
                break;
            }
        }
        println!("\n{READY}");
        io::stdout().flush().unwrap();
        // The outer test uses TerminateProcess on this supervisor. No Drop,
        // cancellation marker, pipe EOF or graceful-exit path runs here.
        loop {
            thread::park();
        }
    }

    #[test]
    fn native_fixture_tree() {
        if std::env::var(GATE).as_deref() != Ok("1") {
            return;
        }
        // The descendant inherits this fixture's output handles and outlives
        // the direct companion. Dropping Child does not terminate it.
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", CHILD, "--nocapture", "--test-threads=1"])
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        println!("\nPIANINO_MAINTENANCE_DESCENDANT={}", child.id());
        io::stdout().flush().unwrap();
        drop(child);
    }

    #[test]
    fn native_fixture_tree_supervisor() {
        if std::env::var(GATE).as_deref() != Ok("1") {
            return;
        }
        let exe = std::env::current_exe().unwrap();
        let args = ["--exact", TREE, "--nocapture", "--test-threads=1"].map(OsString::from);
        let mut child = Process::spawn(&exe, &args).unwrap();
        let output = child.stdout.take().unwrap();
        let (send, receive) = mpsc::sync_channel(1);
        let reader = thread::spawn(move || {
            let lines = BufReader::new(output)
                .lines()
                .collect::<io::Result<Vec<_>>>();
            let _ = send.send(lines);
        });
        assert!(child.wait().unwrap().success());
        let output = receive.recv_timeout(Duration::from_secs(5));
        // Also terminate the descendant on failure, before propagating the
        // assertion, so the regression never leaves its fixture behind.
        drop(child);
        reader.join().unwrap();
        let output = output
            .expect("exited companion left a descendant holding its output pipe")
            .unwrap();
        assert!(
            output
                .iter()
                .any(|line| line.starts_with("PIANINO_MAINTENANCE_DESCENDANT="))
        );
    }

    #[test]
    fn companion_exit_closes_job_before_joining_output_readers() {
        assert!(
            std::env::var_os(GATE).is_none(),
            "fixture gate leaked into test runner"
        );
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                TREE_SUPERVISOR,
                "--nocapture",
                "--test-threads=1",
            ])
            .env(GATE, "1")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "descendant supervision failed: {} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }

    #[test]
    fn hard_parent_exit_ends_child_before_timeout() {
        assert!(
            std::env::var_os(GATE).is_none(),
            "fixture gate leaked into test runner"
        );
        let mut supervisor = Supervisor(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", SUPERVISOR, "--nocapture", "--test-threads=1"])
                .env(GATE, "1")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .spawn()
                .unwrap(),
        );
        let output = supervisor.0.stdout.take().unwrap();
        let (send, receive) = mpsc::sync_channel(32);
        let reader = thread::spawn(move || {
            for line in BufReader::new(output).lines().take(32) {
                if send.send(line.unwrap_or_default()).is_err() {
                    break;
                }
            }
        });
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut child = None;
        let mut ready = false;
        while !ready {
            let line = receive
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("supervisor did not confirm a live child");
            if let Some(pid) = line.trim().strip_prefix("PIANINO_MAINTENANCE_CHILD_PID=") {
                let pid: u32 = pid.parse().unwrap();
                // SAFETY: only our just-created fixture PID is accepted.
                // SYNCHRONIZE | PROCESS_TERMINATE, no inherited handle.
                let handle = unsafe { owned(OpenProcess(0x0010_0001, 0, pid)) }.unwrap();
                assert!(
                    child.replace(TestChild(handle)).is_none(),
                    "duplicate child PID"
                );
            }
            ready = line.trim() == READY;
        }
        let child = child.expect("ready child was not identified");
        // SAFETY: this handle keeps the exact process object alive even
        // after its PID is released, avoiding any reuse-based false result.
        assert_eq!(
            unsafe { WaitForSingleObject(child.0.as_raw_handle(), 0) },
            WAIT_TIMEOUT
        );
        supervisor.0.kill().unwrap();
        supervisor.0.wait().unwrap();
        // This is the regression: hard parent termination must end the
        // still-running child without normal Process::drop being invoked.
        assert_eq!(
            unsafe { WaitForSingleObject(child.0.as_raw_handle(), 5_000) },
            WAIT_OBJECT_0
        );
        reader.join().unwrap();
    }

    #[test]
    #[ignore = "private stdin child, only selected by its supervisor test"]
    fn recognition_wav_pipe_child() {
        use std::io::Read;
        let mut start = [0];
        io::stdin().read_exact(&mut start).unwrap();
        assert_eq!(start, *b"S");
        println!("WAV_PIPE_AUTHORIZED");
        io::stdout().flush().unwrap();
        assert_eq!(io::stdin().read(&mut start).unwrap(), 0);
        println!("WAV_PIPE_EOF_ACK");
    }

    #[test]
    fn recognition_wav_private_pipe_authorizes_then_delivers_eof() {
        let exe = std::env::current_exe().unwrap();
        let args = [
            "--exact",
            "win::data::process::tests::recognition_wav_pipe_child",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ]
        .map(OsString::from);
        let mut child = Process::spawn_cancellable(&exe, &args).unwrap();
        let output = child.stdout.take().unwrap();
        let (send, receive) = mpsc::sync_channel(32);
        let reader = thread::spawn(move || {
            for line in BufReader::new(output).lines().take(32) {
                if send.send(line.unwrap_or_default()).is_err() {
                    break;
                }
            }
        });
        child.authorize_cancellable().unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let line = receive
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .expect("child did not acknowledge start");
            if line.contains("WAV_PIPE_AUTHORIZED") {
                break;
            }
        }
        assert!(child.try_wait().unwrap().is_none());
        child.request_cooperative_cancel();
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            assert!(Instant::now() < until, "child did not exit after EOF");
            thread::sleep(Duration::from_millis(10));
        }
        drop(child);
        reader.join().unwrap();
        assert!(
            receive
                .try_iter()
                .any(|line| line.contains("WAV_PIPE_EOF_ACK"))
        );
    }

    #[test]
    fn argv_quotes_empty_unicode_quotes_and_trailing_backslashes() {
        let exe = Path::new(r"C:\Program Files\Pianino\pianino-profile.exe");
        let args = ["", "русский путь", "a\"b", "tail\\", "x\\\"y"].map(OsString::from);
        let (_, line) = command_line(exe, &args).unwrap();
        let text = String::from_utf16(&line[..line.len() - 1]).unwrap();
        assert_eq!(
            text,
            "\"C:\\Program Files\\Pianino\\pianino-profile.exe\" \"\" \"русский путь\" \"a\\\"b\" \"tail\\\\\" \"x\\\\\\\"y\""
        );
        let nul = OsString::from("bad\0arg");
        assert_eq!(
            command_line(exe, &[nul]).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(command_line(Path::new("relative.exe"), &[]).is_err());
        assert!(command_line(exe, &[OsString::from("x".repeat(COMMAND_LIMIT))]).is_err());
    }
}
