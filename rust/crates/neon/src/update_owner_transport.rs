//! A private inherited byte channel. Frames are not authority: the caller
//! validates the exact protocol identity and the separately retained processes.
//! Pipe I/O belongs to one cancellable worker, never to a window callback.
use crate::update_owner::{FRAME_LEN, LaunchIdentity};
#[cfg(test)]
#[path = "update_owner_transport/tests.rs"]
mod tests;
use std::{
    ffi::{OsString, c_void},
    fs::File,
    io::{self, Read, Write},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub const ENV: &str = "PIANINO_UPDATE_OWNER_V1";
pub const CHANNEL_ENV: &str = "PIANINO_UPDATE_CHANNEL_V1";
const QUERY_SYNC: u32 = 0x0010_1000;
const DUP_HANDLE: u32 = 0x0040;
const BOOT: &[u8; 8] = b"PNOWNB1\0";
static CLAIMED: AtomicBool = AtomicBool::new(false);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreatePipe(
        read: *mut RawHandle,
        write: *mut RawHandle,
        attrs: *const c_void,
        size: u32,
    ) -> i32;
    fn SetHandleInformation(handle: RawHandle, mask: u32, flags: u32) -> i32;
    fn GetHandleInformation(handle: RawHandle, flags: *mut u32) -> i32;
    fn GetFileType(handle: RawHandle) -> u32;
    fn GetStdHandle(which: u32) -> RawHandle;
    fn GetCurrentProcess() -> RawHandle;
    fn GetProcessId(handle: RawHandle) -> u32;
    fn DuplicateHandle(
        source_process: RawHandle,
        source: RawHandle,
        target_process: RawHandle,
        target: *mut RawHandle,
        access: u32,
        inherit: i32,
        options: u32,
    ) -> i32;
    fn WaitForSingleObject(handle: RawHandle, timeout: u32) -> u32;
    fn GetExitCodeProcess(handle: RawHandle, code: *mut u32) -> i32;
    fn PeekNamedPipe(
        handle: RawHandle,
        buffer: *mut c_void,
        size: u32,
        read: *mut u32,
        available: *mut u32,
        left: *mut u32,
    ) -> i32;
    fn CancelSynchronousIo(thread: RawHandle) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn IsWindow(window: usize) -> i32;
    fn GetWindowThreadProcessId(window: usize, process: *mut u32) -> u32;
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn checked(value: i32) -> io::Result<()> {
    if value != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
unsafe fn owned(raw: RawHandle) -> io::Result<OwnedHandle> {
    if raw.is_null() || raw as isize == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
    }
}
fn inheritable(handle: &OwnedHandle) -> io::Result<()> {
    checked(unsafe { SetHandleInformation(handle.as_raw_handle(), 1, 1) })
}
fn duplicate(handle: RawHandle, access: u32, inherit: bool) -> io::Result<OwnedHandle> {
    let mut result = null_mut();
    checked(unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle,
            GetCurrentProcess(),
            &mut result,
            access,
            i32::from(inherit),
            0,
        )
    })?;
    unsafe { owned(result) }
}
fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let (mut read, mut write) = (null_mut(), null_mut());
    checked(unsafe { CreatePipe(&mut read, &mut write, null(), 4096) })?;
    Ok(unsafe { (owned(read)?, owned(write)?) })
}
fn available(handle: RawHandle) -> io::Result<usize> {
    let mut count = 0;
    checked(unsafe { PeekNamedPipe(handle, null_mut(), 0, null_mut(), &mut count, null_mut()) })?;
    Ok(count as usize)
}
pub fn owner_window(window: usize, process: u32) -> bool {
    let mut actual = 0;
    window != 0
        && unsafe { IsWindow(window) != 0 && GetWindowThreadProcessId(window, &mut actual) != 0 }
        && actual == process
}

pub struct ProcessHandle {
    handle: OwnedHandle,
    pid: u32,
}
impl ProcessHandle {
    pub fn from_handle(handle: OwnedHandle, expected: u32) -> io::Result<Self> {
        if expected == 0 || unsafe { GetProcessId(handle.as_raw_handle()) } != expected {
            return Err(invalid());
        }
        Ok(Self {
            handle,
            pid: expected,
        })
    }
    pub fn pid(&self) -> u32 {
        self.pid
    }
    pub fn exit_code(&self) -> io::Result<Option<u32>> {
        match unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) } {
            258 => Ok(None),
            0 => {
                let mut code = 0;
                checked(unsafe { GetExitCodeProcess(self.handle.as_raw_handle(), &mut code) })?;
                Ok(Some(code))
            }
            _ => Err(io::Error::last_os_error()),
        }
    }
}
impl AsRawHandle for ProcessHandle {
    fn as_raw_handle(&self) -> RawHandle {
        self.handle.as_raw_handle()
    }
}

/// send only queues one frame. A successful call never means that the peer
/// received it, agreed to it or completed an operation.
pub struct Endpoint {
    outgoing: Option<SyncSender<[u8; FRAME_LEN]>>,
    incoming: Receiver<[u8; FRAME_LEN]>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<io::Result<()>>>,
    ended: Option<io::ErrorKind>,
}
impl Endpoint {
    fn new(read: OwnedHandle, write: OwnedHandle) -> io::Result<Self> {
        let (outgoing, send) = mpsc::sync_channel(1);
        let (receive, incoming) = mpsc::sync_channel(8);
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("update-owner-channel".into())
            .spawn(move || {
                let result = pump(
                    File::from(read),
                    File::from(write),
                    send,
                    receive,
                    &stopping,
                );
                match result {
                    Err(error)
                        if stopping.load(Ordering::Acquire)
                            && error.raw_os_error() == Some(995) =>
                    {
                        Ok(())
                    }
                    result => result,
                }
            })?;
        Ok(Self {
            outgoing: Some(outgoing),
            incoming,
            stop,
            worker: Some(worker),
            ended: None,
        })
    }
    pub fn send(&mut self, frame: [u8; FRAME_LEN]) -> io::Result<()> {
        if self.stop.load(Ordering::Acquire) || self.ended.is_some() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        self.outgoing
            .as_ref()
            .ok_or(io::ErrorKind::BrokenPipe)?
            .try_send(frame)
            .map_err(|error| {
                match error {
                    TrySendError::Full(_) => io::ErrorKind::WouldBlock,
                    TrySendError::Disconnected(_) => io::ErrorKind::BrokenPipe,
                }
                .into()
            })
    }
    pub fn poll(&mut self) -> io::Result<Option<[u8; FRAME_LEN]>> {
        match self.incoming.try_recv() {
            Ok(frame) => Ok(Some(frame)),
            Err(_)
                if self
                    .worker
                    .as_ref()
                    .is_some_and(|worker| !worker.is_finished()) =>
            {
                Ok(None)
            }
            Err(_) => {
                if let Some(worker) = self.worker.take() {
                    let outcome = worker
                        .join()
                        .map_err(|_| io::Error::other("Owner channel worker failed"))?;
                    self.ended = Some(
                        outcome
                            .err()
                            .map_or(io::ErrorKind::BrokenPipe, |error| error.kind()),
                    );
                }
                Err(self.ended.unwrap_or(io::ErrorKind::BrokenPipe).into())
            }
        }
    }
    /// Only Ok proves that this endpoint's worker has joined. A cancellation
    /// error must never be converted by the caller into a successful handoff.
    pub fn shutdown(&mut self) -> io::Result<()> {
        self.cancel()?;
        if let Some(worker) = self.worker.as_ref() {
            let until = Instant::now() + Duration::from_secs(2);
            while !worker.is_finished() {
                // Repeating handles the narrow race where stop is set just
                // before the worker enters a synchronous pipe write.
                if unsafe { CancelSynchronousIo(worker.as_raw_handle()) } == 0 {
                    let error = io::Error::last_os_error();
                    if error.raw_os_error() != Some(1168) {
                        return Err(error);
                    }
                }
                if Instant::now() >= until {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                thread::sleep(Duration::from_millis(1));
            }
        }
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| io::Error::other("Owner channel worker failed"))??;
        }
        Ok(())
    }

    /// Revoke the endpoint without waiting for its worker. A UI can retire it
    /// here and join it later outside a window callback using shutdown().
    pub fn cancel(&mut self) -> io::Result<()> {
        self.stop.store(true, Ordering::Release);
        self.outgoing.take();
        if let Some(worker) = self.worker.as_ref().filter(|worker| !worker.is_finished()) {
            if unsafe { CancelSynchronousIo(worker.as_raw_handle()) } == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(1168) {
                    return Err(error);
                }
            }
        }
        Ok(())
    }
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
fn pump(
    mut read: File,
    mut write: File,
    outgoing: Receiver<[u8; FRAME_LEN]>,
    incoming: SyncSender<[u8; FRAME_LEN]>,
    stop: &AtomicBool,
) -> io::Result<()> {
    let (mut frame, mut used) = ([0; FRAME_LEN], 0);
    let mut write_closed = false;
    loop {
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        match outgoing.try_recv() {
            Ok(frame) if !write_closed => {
                if let Err(error) = write.write_all(&frame) {
                    if matches!(error.raw_os_error(), Some(109 | 232)) {
                        // A peer can close its read side first. Continue
                        // validating every received byte through EOF; an
                        // unsent status must not conceal a partial last frame.
                        write_closed = true;
                    } else {
                        return Err(error);
                    }
                }
            }
            Ok(_) => {}
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => return Ok(()),
        }
        let count = match available(read.as_raw_handle()) {
            Ok(count) => count,
            Err(error) if error.raw_os_error() == Some(109) => {
                return Err(if used == 0 {
                    io::ErrorKind::BrokenPipe
                } else {
                    io::ErrorKind::UnexpectedEof
                }
                .into());
            }
            Err(error) => return Err(error),
        };
        if count > FRAME_LEN * 8 {
            return Err(invalid());
        }
        if count != 0 {
            let take = count.min(FRAME_LEN - used);
            let got = read.read(&mut frame[used..used + take])?;
            if got == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            used += got;
            if used == FRAME_LEN {
                incoming
                    .try_send(frame)
                    .map_err(|_| io::ErrorKind::InvalidData)?;
                used = 0;
            }
        } else {
            thread::sleep(Duration::from_millis(3));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaunchSeed {
    pub owner_pid: u32,
    pub owner_hwnd: usize,
    pub owner_nonce: u128,
    pub launch_nonce: u128,
    pub current_package: [u8; 32],
}

/// These handles are the only additions to the existing HANDLE_LIST. The
/// supervisor's original capability is never forwarded with DUP_HANDLE rights.
pub struct Inherited {
    seed: LaunchSeed,
    supervisor_pid: u32,
    read: OwnedHandle,
    write: OwnedHandle,
    owner: OwnedHandle,
    supervisor: Option<OwnedHandle>,
    updates: bool,
}
impl Inherited {
    pub fn handles(&self) -> Vec<RawHandle> {
        let mut handles = vec![
            self.read.as_raw_handle(),
            self.write.as_raw_handle(),
            self.owner.as_raw_handle(),
        ];
        handles.extend(self.supervisor.as_ref().map(AsRawHandle::as_raw_handle));
        handles
    }
    pub fn environment(&self) -> (OsString, OsString) {
        let seed = self.seed;
        let package: String = seed
            .current_package
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        (
            ENV.into(),
            format!(
                "PNOWNER1:{}:{}:{}:{}:{:032x}:{:032x}:{}:{}:{}:{}:{}",
                if self.supervisor.is_some() { "s" } else { "h" },
                seed.owner_pid,
                self.supervisor_pid,
                seed.owner_hwnd,
                seed.owner_nonce,
                seed.launch_nonce,
                package,
                self.read.as_raw_handle() as usize,
                self.write.as_raw_handle() as usize,
                self.owner.as_raw_handle() as usize,
                self.supervisor
                    .as_ref()
                    .map_or(0, |handle| handle.as_raw_handle() as usize)
            )
            .into(),
        )
    }
    /// An optional feature declaration bound to the entire existing inherited
    /// launch capability, including its handles, role, nonces and package.
    /// Older supervisors omit this additional entry when rebuilding the child
    /// environment. Studio still needs an exact full-identity HelloAck before
    /// sending any update request; this declaration alone authorizes no work.
    pub fn channel_environment(&self) -> Option<(OsString, OsString)> {
        self.updates.then(|| {
            let (_, owner) = self.environment();
            (
                CHANNEL_ENV.into(),
                format!("PNUPCH1|{}", owner.to_string_lossy()).into(),
            )
        })
    }
    pub fn from_supervisor_environment() -> io::Result<Option<Self>> {
        claim(false)
    }
    pub fn for_studio(&self, package: &[u8; 32]) -> io::Result<Self> {
        if self.supervisor.is_some() || package != &self.seed.current_package {
            return Err(invalid());
        }
        let read = self.read.try_clone()?;
        let write = self.write.try_clone()?;
        inheritable(&read)?;
        inheritable(&write)?;
        Ok(Self {
            seed: self.seed,
            supervisor_pid: std::process::id(),
            read,
            write,
            owner: duplicate(self.owner.as_raw_handle(), QUERY_SYNC, true)?,
            supervisor: Some(duplicate(unsafe { GetCurrentProcess() }, QUERY_SYNC, true)?),
            updates: self.updates,
        })
    }
    /// Publish the actual suspended child's handle into Setup before Studio
    /// receives a chance to write to this pipe. No stdout bytes are changed.
    pub fn publish_child(&self, process: RawHandle, studio_pid: u32) -> io::Result<()> {
        if self.supervisor.is_some() || unsafe { GetProcessId(process) } != studio_pid {
            return Err(invalid());
        }
        // Obtain the writer before transferring a handle into the owner, so
        // a local clone failure cannot strand a remote process handle.
        let mut writer = File::from(self.write.try_clone()?);
        let mut remote = null_mut();
        checked(unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                process,
                self.owner.as_raw_handle(),
                &mut remote,
                QUERY_SYNC,
                0,
                0,
            )
        })?;
        let mut frame = [0_u8; FRAME_LEN];
        frame[..8].copy_from_slice(BOOT);
        frame[8..12].copy_from_slice(&self.seed.owner_pid.to_le_bytes());
        frame[12..16].copy_from_slice(&std::process::id().to_le_bytes());
        frame[16..20].copy_from_slice(&studio_pid.to_le_bytes());
        frame[24..32].copy_from_slice(&(self.seed.owner_hwnd as u64).to_le_bytes());
        frame[32..48].copy_from_slice(&self.seed.owner_nonce.to_le_bytes());
        frame[48..64].copy_from_slice(&self.seed.launch_nonce.to_le_bytes());
        frame[64..96].copy_from_slice(&self.seed.current_package);
        frame[96..104].copy_from_slice(&(remote as u64).to_le_bytes());
        let result = writer.write_all(&frame);
        if result.is_err() {
            // Close the remote duplicate only through its owning process.
            let mut local = null_mut();
            if unsafe {
                DuplicateHandle(
                    self.owner.as_raw_handle(),
                    remote,
                    GetCurrentProcess(),
                    &mut local,
                    0,
                    0,
                    3,
                )
            } != 0
            {
                drop(unsafe { owned(local)? });
            }
        }
        result
    }
}

pub fn owner_channel(seed: LaunchSeed) -> io::Result<(Endpoint, Inherited)> {
    owner_channel_inner(seed, false)
}

pub fn owner_channel_with_updates(seed: LaunchSeed) -> io::Result<(Endpoint, Inherited)> {
    owner_channel_inner(seed, true)
}

fn owner_channel_inner(seed: LaunchSeed, updates: bool) -> io::Result<(Endpoint, Inherited)> {
    if seed.owner_pid != std::process::id()
        || seed.owner_nonce == 0
        || seed.launch_nonce == 0
        || !owner_window(seed.owner_hwnd, seed.owner_pid)
    {
        return Err(invalid());
    }
    let (server_read, child_write) = pipe()?;
    let (child_read, server_write) = pipe()?;
    inheritable(&child_read)?;
    inheritable(&child_write)?;
    let inherited = Inherited {
        seed,
        supervisor_pid: 0,
        read: child_read,
        write: child_write,
        owner: duplicate(
            unsafe { GetCurrentProcess() },
            QUERY_SYNC | DUP_HANDLE,
            true,
        )?,
        supervisor: None,
        updates,
    };
    Ok((Endpoint::new(server_read, server_write)?, inherited))
}

pub fn accept_bootstrap(
    frame: &[u8; FRAME_LEN],
    seed: LaunchSeed,
    supervisor_pid: u32,
) -> io::Result<(LaunchIdentity, ProcessHandle)> {
    if &frame[..8] != BOOT
        || frame[20..24]
            .iter()
            .chain(&frame[104..])
            .any(|&byte| byte != 0)
    {
        return Err(invalid());
    }
    let u32_at = |at| u32::from_le_bytes(frame[at..at + 4].try_into().unwrap());
    let u128_at = |at| u128::from_le_bytes(frame[at..at + 16].try_into().unwrap());
    let identity = LaunchIdentity {
        owner_pid: u32_at(8),
        supervisor_pid: u32_at(12),
        studio_pid: u32_at(16),
        owner_nonce: u128_at(32),
        launch_nonce: u128_at(48),
        current_package: frame[64..96].try_into().unwrap(),
    };
    identity.validate().map_err(|_| invalid())?;
    if identity.owner_pid != seed.owner_pid
        || identity.supervisor_pid != supervisor_pid
        || identity.owner_nonce != seed.owner_nonce
        || identity.launch_nonce != seed.launch_nonce
        || identity.current_package != seed.current_package
        || u64::from_le_bytes(frame[24..32].try_into().unwrap()) != seed.owner_hwnd as u64
    {
        return Err(invalid());
    }
    let raw = usize::try_from(u64::from_le_bytes(frame[96..104].try_into().unwrap()))
        .map_err(|_| invalid())?;
    let mut flags = 0;
    if raw == 0
        || raw == usize::MAX
        || unsafe { GetHandleInformation(raw as RawHandle, &mut flags) } == 0
        || unsafe { GetProcessId(raw as RawHandle) } != identity.studio_pid
    {
        return Err(invalid());
    }
    // Only the first frame, written by the supervisor before ResumeThread,
    // may transfer this uniquely owned duplicate to Setup.
    let handle = unsafe { owned(raw as RawHandle)? };
    Ok((
        identity,
        ProcessHandle::from_handle(handle, identity.studio_pid)?,
    ))
}

fn number(value: &str) -> io::Result<usize> {
    let parsed = value.parse::<usize>().map_err(|_| invalid())?;
    if parsed.to_string() != value {
        return Err(invalid());
    }
    Ok(parsed)
}
fn hex<const N: usize>(value: &str) -> io::Result<[u8; N]> {
    if value.len() != N * 2
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(invalid());
    }
    let mut bytes = [0; N];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).map_err(|_| invalid())?;
    }
    Ok(bytes)
}

pub fn package_digest(value: &str) -> io::Result<[u8; 32]> {
    hex(value)
}
fn claim(studio: bool) -> io::Result<Option<Inherited>> {
    let Some(raw) = std::env::var_os(ENV) else {
        return Ok(None);
    };
    let raw = raw
        .to_str()
        .filter(|raw| raw.len() <= 512 && raw.is_ascii())
        .ok_or_else(invalid)?;
    let updates = channel_declaration(raw, std::env::var_os(CHANNEL_ENV).as_deref())?;
    let parts: Vec<_> = raw.split(':').collect();
    let [
        magic,
        role,
        owner_pid,
        supervisor_pid,
        owner_hwnd,
        owner_nonce,
        launch_nonce,
        package,
        read,
        write,
        owner,
        supervisor,
    ] = parts.as_slice()
    else {
        return Err(invalid());
    };
    if *magic != "PNOWNER1" || *role != if studio { "s" } else { "h" } {
        return Err(invalid());
    }
    let owner_pid = u32::try_from(number(owner_pid)?).map_err(|_| invalid())?;
    let supervisor_pid = u32::try_from(number(supervisor_pid)?).map_err(|_| invalid())?;
    let seed = LaunchSeed {
        owner_pid,
        owner_hwnd: number(owner_hwnd)?,
        owner_nonce: u128::from_be_bytes(hex(owner_nonce)?),
        launch_nonce: u128::from_be_bytes(hex(launch_nonce)?),
        current_package: hex(package)?,
    };
    let handles = [
        number(read)?,
        number(write)?,
        number(owner)?,
        number(supervisor)?,
    ];
    let count = if studio { 4 } else { 3 };
    if owner_pid == 0
        || owner_pid == std::process::id()
        || seed.owner_nonce == 0
        || seed.launch_nonce == 0
        || studio
            && (supervisor_pid == 0
                || supervisor_pid == owner_pid
                || supervisor_pid == std::process::id())
        || !studio && (supervisor_pid != 0 || handles[3] != 0)
        || !owner_window(seed.owner_hwnd, owner_pid)
    {
        return Err(invalid());
    }
    for (index, &raw) in handles[..count].iter().enumerate() {
        let mut flags = 0;
        if raw == 0
            || raw == usize::MAX
            || handles[..index].contains(&raw)
            || unsafe { GetHandleInformation(raw as RawHandle, &mut flags) } == 0
            || flags & 1 == 0
            || [-10_i32, -11, -12]
                .iter()
                .any(|&which| unsafe { GetStdHandle(which as u32) } == raw as RawHandle)
        {
            return Err(invalid());
        }
    }
    if unsafe { GetFileType(handles[0] as RawHandle) } != 3
        || unsafe { GetFileType(handles[1] as RawHandle) } != 3
        || unsafe { GetProcessId(handles[2] as RawHandle) } != owner_pid
        || studio && unsafe { GetProcessId(handles[3] as RawHandle) } != supervisor_pid
    {
        return Err(invalid());
    }
    if CLAIMED.swap(true, Ordering::AcqRel) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let mut claimed = Vec::new();
    for &raw in &handles[..count] {
        // The dedicated environment capability is consumed at most once.
        claimed.push(unsafe { owned(raw as RawHandle)? });
    }
    for handle in &claimed {
        checked(unsafe { SetHandleInformation(handle.as_raw_handle(), 1, 0) })?;
    }
    let supervisor = studio.then(|| claimed.remove(3));
    let owner = claimed.remove(2);
    let write = claimed.remove(1);
    let read = claimed.remove(0);
    Ok(Some(Inherited {
        seed,
        supervisor_pid,
        read,
        write,
        owner,
        supervisor,
        updates,
    }))
}

fn channel_declaration(owner: &str, raw: Option<&std::ffi::OsStr>) -> io::Result<bool> {
    let Some(raw) = raw else { return Ok(false) };
    let value = raw
        .to_str()
        .filter(|value| value.len() <= 520 && value.is_ascii())
        .ok_or_else(invalid)?;
    if value.strip_prefix("PNUPCH1|") != Some(owner) {
        return Err(invalid());
    }
    Ok(true)
}

pub struct ClientConnection {
    identity: LaunchIdentity,
    hwnd: usize,
    endpoint: Endpoint,
    owner: ProcessHandle,
    supervisor: ProcessHandle,
    updates: bool,
}
impl ClientConnection {
    /// Kernel-handle validation and worker creation only. This does not wait
    /// for a peer or accept the environment metadata as a protocol handshake.
    pub fn from_environment() -> io::Result<Option<Self>> {
        let Some(inherited) = claim(true)? else {
            return Ok(None);
        };
        let identity = LaunchIdentity {
            owner_pid: inherited.seed.owner_pid,
            supervisor_pid: inherited.supervisor_pid,
            studio_pid: std::process::id(),
            owner_nonce: inherited.seed.owner_nonce,
            launch_nonce: inherited.seed.launch_nonce,
            current_package: inherited.seed.current_package,
        };
        identity.validate().map_err(|_| invalid())?;
        let connection = Self {
            identity,
            hwnd: inherited.seed.owner_hwnd,
            owner: ProcessHandle::from_handle(inherited.owner, identity.owner_pid)?,
            supervisor: ProcessHandle::from_handle(
                inherited.supervisor.ok_or_else(invalid)?,
                identity.supervisor_pid,
            )?,
            endpoint: Endpoint::new(inherited.read, inherited.write)?,
            updates: inherited.updates,
        };
        if !connection.alive()? {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        Ok(Some(connection))
    }
    pub fn identity(&self) -> LaunchIdentity {
        self.identity
    }
    /// The complete identity includes this actual Studio PID and the retained
    /// owner/supervisor process handles. It must be acknowledged over the pipe.
    pub fn channel_capability(&self) -> Option<LaunchIdentity> {
        self.updates.then_some(self.identity)
    }
    pub fn owner_hwnd(&self) -> usize {
        self.hwnd
    }
    pub fn alive(&self) -> io::Result<bool> {
        Ok(self.owner.exit_code()?.is_none()
            && self.supervisor.exit_code()?.is_none()
            && owner_window(self.hwnd, self.identity.owner_pid))
    }
    pub fn send(&mut self, frame: [u8; FRAME_LEN]) -> io::Result<()> {
        self.endpoint.send(frame)
    }
    pub fn poll(&mut self) -> io::Result<Option<[u8; FRAME_LEN]>> {
        self.endpoint.poll()
    }
    pub fn shutdown(&mut self) -> io::Result<()> {
        self.endpoint.shutdown()
    }
    pub fn cancel(&mut self) -> io::Result<()> {
        self.endpoint.cancel()
    }
}
