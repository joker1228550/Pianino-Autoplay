//! A PNUP4 child is created suspended inside a private kill-on-close Job.
//! The Job assignment is part of CreateProcessW, never a later operation.
//! See Microsoft's atomic assignment explanation:
//! https://devblogs.microsoft.com/oldnewthing/20230209-00/?p=107812
use crate::update_owner_transport::Inherited;
use std::{
    alloc::{Layout, alloc_zeroed, dealloc},
    ffi::{OsStr, OsString, c_void},
    fs::File,
    io::{self, Read},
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
    fn OpenJobObjectW(access: u32, inherit: i32, name: *const u16) -> Handle;
    fn QueryInformationJobObject(
        job: Handle,
        class: i32,
        data: *mut c_void,
        size: u32,
        actual: *mut u32,
    ) -> i32;
    fn SetLastError(code: u32);
    fn ResumeThread(thread: Handle) -> u32;
    fn CompareStringOrdinal(
        a: *const u16,
        a_len: i32,
        b: *const u16,
        b_len: i32,
        ignore_case: i32,
    ) -> i32;
    fn PeekNamedPipe(
        pipe: Handle,
        buffer: *mut c_void,
        size: u32,
        read: *mut u32,
        available: *mut u32,
        left: *mut u32,
    ) -> i32;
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
    #[cfg(current_setup)]
    fn IsProcessInJob(process: Handle, job: Handle, result: *mut i32) -> i32;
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
    fn new(handles: &'a mut [Handle], jobs: &'a mut [Handle; 1]) -> io::Result<Self> {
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

fn null_device(access: u32) -> io::Result<OwnedHandle> {
    let name: Vec<u16> = OsStr::new(r"\\.\NUL").encode_wide().chain([0]).collect();
    // SAFETY: the NUL device name is terminated and no handle is inherited
    // until SetHandleInformation succeeds. Caller supplies access, OPEN_EXISTING.
    let handle = unsafe {
        owned(CreateFileW(
            name.as_ptr(),
            access,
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

fn wide(value: &OsStr) -> io::Result<Vec<u16>> {
    let mut result: Vec<_> = value.encode_wide().collect();
    if result.contains(&0) || result.len() >= COMMAND_LIMIT {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    result.push(0);
    Ok(result)
}

fn environment(
    profile: &Path,
    token: Option<&str>,
    owner: Option<&Inherited>,
) -> io::Result<Vec<u16>> {
    let mut values: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(name, _)| {
            let name = name.to_string_lossy().to_ascii_uppercase();
            !name.starts_with("PIANINO_") && name != "LOCALAPPDATA" && name != "APPDATA"
        })
        .collect();
    values.push(("LOCALAPPDATA".into(), profile.as_os_str().to_owned()));
    values.push(("APPDATA".into(), profile.as_os_str().to_owned()));
    if let Some(token) = token {
        values.push(("PIANINO_TRIAL".into(), token.into()));
    }
    if let Some(owner) = owner {
        values.push(owner.environment());
        values.extend(owner.channel_environment());
    }
    #[cfg(current_native_proof)]
    values.push((
        "PIANINO_LIBRARY_DIR".into(),
        profile
            .join("PianinoStudio/NeonPreview/Music")
            .into_os_string(),
    ));
    #[cfg(current_native_proof)]
    if owner.and_then(Inherited::channel_environment).is_some() {
        // The native proof runs the unchanged Studio with --ci. Its editable
        // preference path must be the actual selected owner profile, never a
        // caller-supplied override. Old readonly owner peers have no channel
        // declaration and retain their previous temporary CI preference view.
        values.push((
            "PIANINO_UPDATES_PROFILE".into(),
            profile
                .join(crate::update_owner::channel::PREFERENCE_RELATIVE)
                .into_os_string(),
        ));
    }
    let mut values: Vec<(Vec<u16>, Vec<u16>)> = values
        .into_iter()
        .map(|(name, value)| Ok((wide(&name)?, wide(&value)?)))
        .collect::<io::Result<_>>()?;
    let mut comparison_failed = false;
    values.sort_by(|(left, _), (right, _)| {
        // SAFETY: both vectors are terminated, immutable and live. Windows
        // environment ordering uses a locale-independent case comparison.
        let order = unsafe { CompareStringOrdinal(left.as_ptr(), -1, right.as_ptr(), -1, 1) };
        comparison_failed |= order == 0;
        order.cmp(&2)
    });
    if comparison_failed {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut block = Vec::new();
    for (mut name, value) in values {
        name.pop();
        block.extend(name);
        block.push(b'=' as u16);
        block.extend(value);
        if block.len() > 65_535 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    block.push(0);
    Ok(block)
}

#[repr(C)]
#[derive(Default)]
struct Accounting {
    total_user: i64,
    total_kernel: i64,
    period_user: i64,
    period_kernel: i64,
    page_faults: u32,
    total: u32,
    active: u32,
    terminated: u32,
}

pub fn job_name(package: &str, nonce: u128) -> io::Result<String> {
    if package.len() != 64
        || !package
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        || nonce == 0
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(format!("Local\\Pianino.PNUP4.{package}.{nonce:032x}"))
}

/// No PID is terminated during recovery. Query only the Job name derived
/// from the authenticated package and the durable, unpredictable nonce.
pub fn job_active(package: &str, nonce: u128) -> io::Result<bool> {
    let name = wide(OsStr::new(&job_name(package, nonce)?))?;
    // SAFETY: QUERY only, never inherited; the name lives through the call.
    let raw = unsafe { OpenJobObjectW(4, 0, name.as_ptr()) };
    if raw.is_null() {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(2) {
            Ok(false)
        } else {
            Err(error)
        };
    }
    // SAFETY: a successful open supplied one new owned handle.
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    job_is_active(job.as_raw_handle())
}

fn job_is_active(job: Handle) -> io::Result<bool> {
    let mut data = Accounting::default();
    let mut actual = 0;
    // SAFETY: information class 1 writes its exact repr(C) accounting struct.
    checked(unsafe {
        QueryInformationJobObject(
            job,
            1,
            (&mut data as *mut Accounting).cast(),
            size_of::<Accounting>() as u32,
            &mut actual,
        )
    })?;
    if actual as usize != size_of::<Accounting>() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(data.active != 0)
}

pub struct Process {
    stdout: File,
    process: OwnedHandle,
    thread: Option<OwnedHandle>,
    job: Option<OwnedHandle>,
    status: Option<ExitStatus>,
    pid: u32,
    observe_job: bool,
    exited_job_inactive: Option<bool>,
}

impl Process {
    /// The initial Full importer is the exact companion from an already
    /// authenticated release. It receives no owner channel or Ready token.
    #[cfg(current_setup)]
    pub fn companion(
        exe: &Path,
        profile: &Path,
        args: &[String],
        package: &str,
        nonce: u128,
    ) -> io::Result<Self> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let mut process = Self::create(
            exe,
            profile,
            None,
            package,
            nonce,
            &args,
            0x0800_0000,
            None,
            None,
        )?;
        process.observe_job = true;
        Ok(process)
    }

    pub fn suspended(
        exe: &Path,
        profile: &Path,
        token: Option<&str>,
        package: &str,
        nonce: u128,
    ) -> io::Result<Self> {
        Self::suspended_with_owner(exe, profile, token, package, nonce, None)
    }

    pub fn suspended_with_owner(
        exe: &Path,
        profile: &Path,
        token: Option<&str>,
        package: &str,
        nonce: u128,
        owner: Option<&Inherited>,
    ) -> io::Result<Self> {
        #[cfg(current_native_proof)]
        let args = [OsString::from("--ci")];
        #[cfg(not(current_native_proof))]
        let args = [];
        Self::create(exe, profile, token, package, nonce, &args, 0, None, owner)
    }

    /// The wizard owns a second, outer Job before the helper can execute.
    /// The existing helper still owns the application's inner Job. Neither
    /// child can survive an abrupt wizard exit by inheriting a Job handle.
    #[cfg(current_setup)]
    pub fn supervisor(
        exe: &Path,
        profile: &Path,
        args: &[String],
        package: &str,
        nonce: u128,
    ) -> io::Result<Self> {
        Self::supervisor_with_owner(exe, profile, args, package, nonce, None)
    }

    #[cfg(current_setup)]
    pub fn supervisor_with_owner(
        exe: &Path,
        profile: &Path,
        args: &[String],
        package: &str,
        nonce: u128,
        owner: Option<&Inherited>,
    ) -> io::Result<Self> {
        let args: Vec<OsString> = std::iter::once(OsString::from("--supervise"))
            .chain(args.iter().map(OsString::from))
            .collect();
        let mut process = Self::create(
            exe,
            profile,
            None,
            package,
            nonce,
            &args,
            0x0800_0000,
            None,
            owner,
        )?;
        // Only Setup's outer helper Job needs a retained completion
        // observation. Studio's existing inner kill-on-close timing stays
        // unchanged when its helper observes application exit.
        process.observe_job = owner.is_some();
        Ok(process)
    }

    /// Only the download worker receives one extra, explicitly listed handle.
    /// The wizard retains the original exclusive file object across retries.
    #[cfg(current_setup)]
    pub fn supervisor_with_file(
        exe: &Path,
        profile: &Path,
        args: &[String],
        package: &str,
        nonce: u128,
        file: &File,
    ) -> io::Result<Self> {
        let duplicate = file.try_clone()?;
        // SAFETY: change only this new duplicate, never the retained owner.
        checked(unsafe { SetHandleInformation(duplicate.as_raw_handle(), 1, 1) })?;
        let args: Vec<OsString> = std::iter::once(OsString::from("--supervise"))
            .chain(args.iter().map(OsString::from))
            .chain(std::iter::once(OsString::from(
                (duplicate.as_raw_handle() as usize).to_string(),
            )))
            .collect();
        Self::create(
            exe,
            profile,
            None,
            package,
            nonce,
            &args,
            0x0800_0000,
            Some(duplicate.as_raw_handle()),
            None,
        )
    }

    fn create(
        exe: &Path,
        profile: &Path,
        token: Option<&str>,
        package: &str,
        nonce: u128,
        args: &[OsString],
        additional_flags: u32,
        owned_file: Option<Handle>,
        owner: Option<&Inherited>,
    ) -> io::Result<Self> {
        let (application, mut command) = command_line(exe, &args)?;
        let directory = wide(exe.parent().ok_or(io::ErrorKind::InvalidInput)?.as_os_str())?;
        let environment = environment(profile, token, owner)?;
        let name = wide(OsStr::new(&job_name(package, nonce)?))?;
        // SAFETY: null security attributes make the Job non-inheritable.
        // Reject an existing name before changing any of its limits.
        unsafe { SetLastError(0) };
        let raw = unsafe { CreateJobObjectW(null(), name.as_ptr()) };
        let error = io::Error::last_os_error();
        // SAFETY: successful creation/open returns a fresh owned handle.
        let job = unsafe { owned(raw)? };
        if error.raw_os_error() == Some(183) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let limits = ExtendedLimits {
            basic: BasicLimits {
                flags: 0x2000,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: JobObjectExtendedLimitInformation, with exact ABI and no
        // breakaway flags. Closing the last handle kills owned descendants.
        checked(unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                9,
                (&limits as *const ExtendedLimits).cast(),
                size_of::<ExtendedLimits>() as u32,
            )
        })?;
        let stdin = null_device(0x8000_0000)?;
        let stderr = null_device(0x4000_0000)?;
        let (stdout, out_child) = pipe()?;
        let mut inherited = vec![
            stdin.as_raw_handle(),
            out_child.as_raw_handle(),
            stderr.as_raw_handle(),
        ];
        inherited.extend(owned_file);
        if let Some(owner) = owner {
            if owned_file.is_some() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            inherited.extend(owner.handles());
        }
        let mut jobs = [job.as_raw_handle()];
        let attributes = Attributes::new(&mut inherited, &mut jobs)?;
        let mut startup = StartupInfoEx {
            basic: StartupInfo {
                size: size_of::<StartupInfoEx>() as u32,
                flags: 0x100,
                stdin: stdin.as_raw_handle(),
                stdout: out_child.as_raw_handle(),
                stderr: stderr.as_raw_handle(),
                ..Default::default()
            },
            attributes: attributes.memory.as_ptr(),
        };
        let mut result = ProcessInfo::default();
        // SAFETY: absolute executable, no shell, explicit UTF-16
        // environment, three std handles and only the explicit file or bridge.
        // The Job handle
        // is deliberately absent from HANDLE_LIST. Atomic Job assignment
        // plus CREATE_SUSPENDED closes both spawn-to-assign and pre-PID gaps.
        checked(unsafe {
            CreateProcessW(
                application.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                1,
                0x0008_0000 | 0x0000_0400 | 0x0000_0004 | additional_flags,
                environment.as_ptr().cast(),
                directory.as_ptr(),
                &mut startup.basic,
                &mut result,
            )
        })?;
        // SAFETY: successful creation returns independently owned handles.
        let process = unsafe { OwnedHandle::from_raw_handle(result.process) };
        let thread = unsafe { OwnedHandle::from_raw_handle(result.thread) };
        Ok(Self {
            stdout,
            process,
            thread: Some(thread),
            job: Some(job),
            status: None,
            pid: result.process_id,
            observe_job: false,
            exited_job_inactive: None,
        })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn raw_process(&self) -> Handle {
        self.process.as_raw_handle()
    }

    #[cfg(current_setup)]
    pub fn contains_process(&self, process: Handle) -> io::Result<bool> {
        let job = self.job.as_ref().ok_or(io::ErrorKind::NotFound)?;
        let mut member = 0;
        checked(unsafe { IsProcessInJob(process, job.as_raw_handle(), &mut member) })?;
        Ok(member != 0)
    }

    /// A bridge observes the same owned Job immediately after its helper has
    /// exited and before closing the last handle. No reopened name or PID is
    /// used as completion evidence; a failed query never authorizes apply.
    #[cfg(current_setup)]
    pub fn exited_job_inactive(&self) -> io::Result<bool> {
        self.exited_job_inactive
            .ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    pub fn resume(&mut self) -> io::Result<()> {
        let thread = self.thread.take().ok_or(io::ErrorKind::InvalidInput)?;
        // SAFETY: this is the initial thread created suspended above; no
        // other thread owns its handle or changes its suspension count.
        if unsafe { ResumeThread(thread.as_raw_handle()) } != 1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn observe(&mut self, timeout: u32) -> io::Result<Option<ExitStatus>> {
        if let Some(status) = self.status {
            return Ok(Some(status));
        }
        // SAFETY: the process handle remains alive throughout the wait.
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), timeout) } {
            WAIT_OBJECT_0 => {
                let mut code = 0;
                // SAFETY: signalled owned process; 259 is also a valid final exit code.
                checked(unsafe { GetExitCodeProcess(self.process.as_raw_handle(), &mut code) })?;
                let status = ExitStatus::from_raw(code);
                if self.observe_job {
                    // Process signalling can precede the last Job accounting
                    // update. Keep this exact Job handle while observing it;
                    // the deadline only refuses handoff, never proves exit.
                    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
                    loop {
                        self.exited_job_inactive = self
                            .job
                            .as_ref()
                            .and_then(|job| job_is_active(job.as_raw_handle()).ok())
                            .map(|active| !active);
                        if self.exited_job_inactive != Some(false)
                            || std::time::Instant::now() >= until
                        {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                }
                self.status = Some(status);
                self.job.take(); // Also release any descendant holding stdout.
                Ok(Some(status))
            }
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.observe(0)
    }

    /// Non-blocking, bounded helper output for the responsive wizard. The
    /// caller also bounds the entire transcript and observes this owned
    /// process; an empty read is never a readiness or completion decision.
    #[cfg(current_setup)]
    pub fn supervisor_output(&mut self) -> io::Result<Vec<u8>> {
        let mut available = 0;
        // SAFETY: live owned pipe and a writable output length; no buffer is
        // passed to the sizing query. ERROR_BROKEN_PIPE means no bytes remain.
        if unsafe {
            PeekNamedPipe(
                self.stdout.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                &mut available,
                null_mut(),
            )
        } == 0
        {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(109) {
                Ok(Vec::new())
            } else {
                Err(error)
            };
        }
        let count = usize::min(available as usize, 4096);
        let mut bytes = vec![0_u8; count];
        if count != 0 {
            let read = self.stdout.read(&mut bytes)?;
            bytes.truncate(read);
        }
        Ok(bytes)
    }

    fn read_available(&mut self, frame: &mut Vec<u8>) -> io::Result<bool> {
        let mut available = 0;
        // SAFETY: a live pipe handle and one writable u32, no data buffer.
        if unsafe {
            PeekNamedPipe(
                self.stdout.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                &mut available,
                null_mut(),
            )
        } == 0
        {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(109) {
                Ok(false)
            } else {
                Err(error)
            };
        }
        if available == 0 {
            return Ok(true);
        }
        let count = usize::min(available as usize, 161_usize.saturating_sub(frame.len()));
        if count == 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = [0_u8; 161];
        let got = self.stdout.read(&mut bytes[..count])?;
        frame.extend_from_slice(&bytes[..got]);
        Ok(got != 0)
    }

    /// No elapsed-time readiness decision. Polling the owned process alongside
    /// the private pipe prevents descendants from hiding the parent's exit.
    pub fn frame(&mut self) -> io::Result<Vec<u8>> {
        let mut frame = Vec::new();
        loop {
            let open = self.read_available(&mut frame)?;
            if frame.contains(&b'\n') || frame.len() == 161 {
                return Ok(frame);
            }
            if self.observe(25)?.is_some() {
                self.read_available(&mut frame)?;
                return Ok(frame);
            }
            if !open {
                return Ok(frame);
            }
        }
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        self.observe(INFINITE)?
            .ok_or_else(|| io::ErrorKind::TimedOut.into())
    }

    /// The application gets one challenge. Observe any extra child output
    /// separately so the proof can reject a repeated/unsolicited frame.
    pub fn finish(&mut self) -> io::Result<(ExitStatus, Vec<u8>)> {
        let mut extra = Vec::new();
        loop {
            self.read_available(&mut extra)?;
            if let Some(status) = self.observe(25)? {
                self.read_available(&mut extra)?;
                return Ok((status, extra));
            }
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.job.take();
        if self.status.is_none() {
            // SAFETY: owner thread only; drop must observe cleanup of its
            // own Job. Recovery never uses TerminateProcess on a raw PID.
            unsafe {
                WaitForSingleObject(self.process.as_raw_handle(), INFINITE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_x64_abi_and_bounded_unicode_arguments() {
        assert_eq!(size_of::<StartupInfo>(), 104);
        assert_eq!(size_of::<StartupInfoEx>(), 112);
        assert_eq!(size_of::<ProcessInfo>(), 24);
        assert_eq!(size_of::<ExtendedLimits>(), 144);
        assert_eq!(size_of::<Accounting>(), 48);
        let (_, command) = command_line(
            Path::new(r"C:\тест\Studio.exe"),
            &[OsString::from("a\\\"b\\")],
        )
        .unwrap();
        assert_eq!(
            String::from_utf16(&command[..command.len() - 1]).unwrap(),
            "\"C:\\тест\\Studio.exe\" \"a\\\\\\\"b\\\\\""
        );
        assert!(command_line(Path::new("relative.exe"), &[]).is_err());
        assert!(
            command_line(
                Path::new(r"C:\Studio.exe"),
                &[OsString::from("x".repeat(32767))]
            )
            .is_err()
        );
        assert!(job_name(&"a".repeat(64), 0).is_err());
        assert!(job_name(&"A".repeat(64), 1).is_err());
    }

    #[cfg(current_setup)]
    #[test]
    #[ignore = "bounded subprocess fixture, started only by setup_owned_job_closes_on_drop"]
    fn setup_owned_wait_child() {
        if std::env::var("PIANINO_TRIAL").as_deref() == Ok("setup-owned-job-fixture") {
            println!("SETUP-OWNED-ALIVE");
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
    }

    #[cfg(current_setup)]
    #[test]
    fn setup_owned_job_closes_on_drop() {
        use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let package = "a".repeat(64);
        let profile =
            std::env::temp_dir().join(format!("pianino-setup-job-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&profile).unwrap();
        let args = [
            "--ignored",
            "--exact",
            "process::tests::setup_owned_wait_child",
            "--nocapture",
        ]
        .map(OsString::from);
        let mut child = Process::create(
            &std::env::current_exe().unwrap(),
            &profile,
            Some("setup-owned-job-fixture"),
            &package,
            nonce,
            &args,
            0x0800_0000,
            None,
            None,
        )
        .unwrap();
        assert!(job_active(&package, nonce).unwrap());
        child.resume().unwrap();
        let until = Instant::now() + Duration::from_secs(4);
        let mut observed = Vec::new();
        while !String::from_utf8_lossy(&observed).contains("SETUP-OWNED-ALIVE") {
            observed.extend(child.supervisor_output().unwrap());
            assert!(observed.len() <= 4096 && Instant::now() < until);
            assert!(child.try_wait().unwrap().is_none());
            std::thread::sleep(Duration::from_millis(10));
        }
        let stopped = Instant::now();
        drop(child);
        assert!(stopped.elapsed() < Duration::from_secs(3));
        assert!(!job_active(&package, nonce).unwrap());
        std::fs::remove_dir(profile).unwrap();
    }
}
