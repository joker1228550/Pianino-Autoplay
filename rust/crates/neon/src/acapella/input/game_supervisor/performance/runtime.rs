use super::{
    Error, FLAG, LaunchGeneration, Mapping,
    channel::Channel,
    protocol::{Binding, Finished, Message, Progress},
};
use crate::acapella::{
    game_performance::payload::{Payload, Summary},
    game_performance_live::guide::Guide,
    input::{
        InputBackend,
        game_supervisor::{
            hello::Hello,
            protocol::{Descriptor, TargetIdentity},
        },
        supervisor::{os, progress::PulseBudget},
        windows::{Selection, WindowInput},
    },
};
use std::{
    io::Write,
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

pub(super) const PREPARE_TIMEOUT: Duration = Duration::from_secs(15);
pub(super) const ARM_TIMEOUT: Duration = Duration::from_secs(5);
const FINAL_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug)]
pub struct StartFailure {
    pub error: Error,
    /// True until an exact rejection/final observation proves otherwise.
    pub output_possible: bool,
    pub diagnostic: Option<String>,
    pub lease_clean: Option<bool>,
    pub final_result: Option<Box<Finished>>,
}
impl From<Error> for StartFailure {
    fn from(error: Error) -> Self {
        Self {
            error,
            output_possible: false,
            diagnostic: None,
            lease_clean: None,
            final_result: None,
        }
    }
}

#[derive(Clone)]
pub struct CancelHandle {
    pub(super) event: Arc<os::Handle>,
    cancelled: Arc<AtomicBool>,
}
impl CancelHandle {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.event.signal();
    }
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}
struct Shared {
    state: Mutex<Channel>,
    changed: Condvar,
    cancel: CancelHandle,
}
impl Shared {
    fn fail(&self, error: Error) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fail(error);
        self.cancel.cancel();
        self.changed.notify_all();
    }
}
struct Connection {
    shared: Arc<Shared>,
    outgoing: SyncSender<Message>,
    progress: Arc<os::Handle>,
    pulse: PulseBudget,
    target: WindowInput,
    child_pid: u32,
    summary: Summary,
    #[cfg(test)]
    fixture_process: os::Handle,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.shared.cancel.cancel();
    }
}
impl Connection {
    fn enqueue(&self, message: Message) -> Result<(), Error> {
        self.outgoing.try_send(message).map_err(|_| {
            self.shared.fail(Error::Capacity);
            Error::Capacity
        })
    }
    fn pulse(&self, digest: [u8; 32], now: Instant) -> Result<(), Error> {
        if digest != self.summary.digest {
            self.shared.fail(Error::Identity);
            return Err(Error::Identity);
        }
        if self.shared.cancel.cancelled() {
            return Err(Error::Cancelled);
        }
        if self.pulse.claim(now) && !self.progress.signal() {
            self.shared.fail(Error::Disconnected);
            return Err(Error::Disconnected);
        }
        Ok(())
    }
}

/// Preparation owns retained capabilities but no native observer, output
/// lease or performance. Its child has already validated the whole payload.
pub struct Prepared {
    connection: Connection,
}
impl Prepared {
    #[cfg(test)]
    pub(super) fn fixture_binding_bytes(&self) -> Vec<u8> {
        let state = self
            .connection
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        Message::Prepared(state.binding.clone()).encode()
    }
    pub fn summary(&self) -> Summary {
        self.connection.summary
    }
    pub fn child_pid(&self) -> u32 {
        self.connection.child_pid
    }
    pub fn cancellation(&self) -> CancelHandle {
        self.connection.shared.cancel.clone()
    }
    pub fn target_current(&self) -> bool {
        self.connection.target.target_current()
    }
    /// Native fixtures retain the exact spawned process and cancellation
    /// capability before ARM. This is fixture teardown, never a production
    /// PID lookup or evidence of successful guarded cleanup.
    #[cfg(test)]
    pub(super) fn fixture_caps(&self, receiver: &os::Handle) -> Result<(u64, u64), Error> {
        let process = os::duplicate(
            self.connection.fixture_process.raw(),
            receiver.raw(),
            0x0010_1001,
        )
        .map_err(|_| Error::Identity)?;
        let cancel = os::duplicate(
            self.connection.shared.cancel.event.raw(),
            receiver.raw(),
            0x0010_0002,
        )
        .map_err(|_| Error::Identity)?;
        Ok((process, cancel))
    }
    pub fn arm(self, authorized: bool, current_digest: [u8; 32]) -> Result<Run, StartFailure> {
        if !authorized || self.connection.shared.cancel.cancelled() {
            return Err(Error::Cancelled.into());
        }
        if current_digest != self.summary().digest || !self.target_current() {
            return Err(Error::Identity.into());
        }
        let message = self
            .connection
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .arm()?;
        self.connection
            .enqueue(message)
            .map_err(|error| StartFailure {
                output_possible: true,
                ..error.into()
            })?;
        let shared = &self.connection.shared;
        let until = Instant::now() + ARM_TIMEOUT;
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(rejected) = &state.rejected {
                return Err(StartFailure {
                    error: Error::Phase,
                    output_possible: false,
                    diagnostic: Some(rejected.message.clone()),
                    lease_clean: rejected.lease_clean,
                    final_result: None,
                });
            }
            if !state.armed
                && let Some(result) = &state.finished
            {
                return Err(StartFailure {
                    error: Error::Phase,
                    output_possible: !result.program_clean(),
                    diagnostic: result.failure().map(str::to_owned),
                    lease_clean: Some(result.lease_clean()),
                    final_result: Some(Box::new(result.clone())),
                });
            }
            if state.armed && state.failure.is_none() {
                break;
            }
            // An exit watcher may win the race with the final flushed
            // diagnostic. The reader/EOF or this deadline decides failure.
            if let Some(error) = state
                .failure
                .or_else(|| (Instant::now() >= until).then_some(Error::Timeout))
            {
                return Err(StartFailure {
                    error,
                    output_possible: true,
                    diagnostic: None,
                    lease_clean: state.finished.as_ref().map(Finished::lease_clean),
                    final_result: state.finished.clone().map(Box::new),
                });
            }
            state = shared
                .changed
                .wait_timeout(state, until.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        drop(state);
        // This pulse comes from the actual explicit ARM completion; no
        // background thread can keep an unresponsive product owner alive.
        self.connection
            .pulse(current_digest, Instant::now())
            .map_err(|error| StartFailure {
                output_possible: true,
                ..error.into()
            })?;
        Ok(Run {
            connection: self.connection,
        })
    }
}

pub struct Run {
    connection: Connection,
}
impl Run {
    pub fn summary(&self) -> Summary {
        self.connection.summary
    }
    pub fn child_pid(&self) -> u32 {
        self.connection.child_pid
    }
    pub fn cancellation(&self) -> CancelHandle {
        self.connection.shared.cancel.clone()
    }
    /// Caller supplies the current document/settings binding on real owner
    /// progress. A changed source cancels this generation before a pulse.
    pub fn pulse(&self, current_digest: [u8; 32], now: Instant) -> Result<(), Error> {
        self.connection.pulse(current_digest, now)
    }
    pub fn read_progress(&self) -> Option<Progress> {
        self.connection
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .progress
    }
    pub fn finished(&self) -> Option<Finished> {
        self.connection
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .finished
            .clone()
    }
    pub fn failure(&self) -> Option<Error> {
        self.connection
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .failure
    }
    pub fn cancel_and_wait(&self) -> Result<Finished, Error> {
        self.connection.shared.cancel.cancel();
        let shared = &self.connection.shared;
        let until = Instant::now() + FINAL_TIMEOUT;
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(result) = &state.finished {
                return Ok(result.clone());
            }
            if Instant::now() >= until {
                return Err(Error::Timeout);
            }
            state = shared
                .changed
                .wait_timeout(state, until.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

pub fn prepare(
    root: &Path,
    selection: &Selection,
    payload: Payload,
    authorized: bool,
) -> Result<Prepared, StartFailure> {
    let executable = std::env::current_exe().map_err(|_| Error::Disconnected)?;
    prepare_executable(
        root,
        selection,
        payload,
        authorized,
        &executable,
        Stdio::null(),
    )
}

pub(super) fn prepare_executable(
    root: &Path,
    selection: &Selection,
    payload: Payload,
    authorized: bool,
    executable: &Path,
    diagnostics: Stdio,
) -> Result<Prepared, StartFailure> {
    if !authorized || !root.is_absolute() {
        return Err(Error::Cancelled.into());
    }
    let summary = payload.summary();
    let review_contract = payload.review_contract();
    let guide = Guide::prepare(payload.fixed_plan()).map_err(|_| Error::Identity)?;
    let mapping = Mapping::new(&payload.mapping())?;
    let source = payload.into_bytes();
    let generation = LaunchGeneration::fresh()?;
    let target = WindowInput::selected(selection).map_err(|_| Error::Identity)?;
    let token = target.token();
    let descriptor = Descriptor {
        generation,
        target: TargetIdentity::new(token.hwnd, token.pid, token.thread)?,
        mapping,
    };
    let binding = Binding::new(descriptor.clone(), summary)?;
    let channel = Channel::with_contract(binding, review_contract, guide)?;
    let cancel = CancelHandle {
        event: os::Handle::event(true).map_err(|_| Error::Disconnected)?,
        cancelled: Arc::new(AtomicBool::new(false)),
    };
    let progress = os::Handle::event(false).map_err(|_| Error::Disconnected)?;
    let mut child = Command::new(executable)
        .arg(FLAG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(diagnostics)
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|_| Error::Disconnected)?;
    let child_pid = child.id();
    let hello = (|| {
        let process = child.as_raw_handle() as usize;
        Hello {
            descriptor,
            parent: os::duplicate_parent(process).map_err(|_| Error::Identity)?,
            target: os::duplicate_process(target.process_handle(), process)
                .map_err(|_| Error::Identity)?,
            cancel: os::duplicate_event(cancel.event.raw(), process)
                .map_err(|_| Error::Identity)?,
            progress: os::duplicate_event(progress.raw(), process).map_err(|_| Error::Identity)?,
            parent_pid: std::process::id(),
            root: root.to_path_buf(),
        }
        .encode()
    })();
    let hello = match hello {
        Ok(value) => value,
        Err(error) => {
            drop(child.stdin.take());
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.into());
        }
    };
    #[cfg(test)]
    let fixture_process = {
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
        }
        // SAFETY: the source is the still-owned spawned Child. The target
        // pseudo handle is this launcher, before any helper ARM can occur.
        let retained = os::duplicate(
            child.as_raw_handle() as usize,
            unsafe { GetCurrentProcess() } as usize,
            0x0010_1001,
        )
        .ok()
        .and_then(os::Handle::received);
        match retained {
            Some(handle) => handle,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Identity.into());
            }
        }
    };
    let shared = Arc::new(Shared {
        state: Mutex::new(channel),
        changed: Condvar::new(),
        cancel,
    });
    let (outgoing, receive) = mpsc::sync_channel::<Message>(1);
    let connection = Connection {
        shared: Arc::clone(&shared),
        outgoing,
        progress,
        pulse: PulseBudget::default(),
        target,
        child_pid,
        summary,
        #[cfg(test)]
        fixture_process,
    };
    let mut stdin = child.stdin.take().ok_or(Error::Disconnected)?;
    let mut stdout = child.stdout.take().ok_or(Error::Disconnected)?;
    let writer = Arc::clone(&shared);
    thread::Builder::new()
        .name("game-performance-write".into())
        .spawn(move || {
            if stdin
                .write_all(&hello)
                .and_then(|()| stdin.write_all(&source))
                .and_then(|()| stdin.flush())
                .is_err()
            {
                writer.fail(Error::Disconnected);
                return;
            }
            while let Ok(message) = receive.recv() {
                if message.write(&mut stdin).is_err() {
                    writer.fail(Error::Disconnected);
                    return;
                }
            }
        })
        .map_err(|_| Error::Disconnected)?;
    let reader = Arc::clone(&shared);
    thread::Builder::new()
        .name("game-performance-read".into())
        .spawn(move || {
            loop {
                let message = match Message::read(&mut stdout) {
                    Ok(message) => message,
                    Err(error) => {
                        let terminal = {
                            let state = reader.state.lock().unwrap_or_else(|e| e.into_inner());
                            state.finished.is_some() || state.rejected.is_some()
                        };
                        if !terminal {
                            reader.fail(error);
                        }
                        return;
                    }
                };
                let result = reader
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .accept(message);
                if let Err(error) = result {
                    reader.fail(error);
                    return;
                }
                reader.changed.notify_all();
            }
        })
        .map_err(|_| Error::Disconnected)?;
    let watcher = Arc::clone(&shared);
    thread::Builder::new()
        .name("game-performance-exit".into())
        .spawn(move || {
            let code = child.wait().ok().and_then(|exit| exit.code()).unwrap_or(73);
            watcher.state.lock().unwrap_or_else(|e| e.into_inner()).exit = Some(code);
            watcher.changed.notify_all();
        })
        .map_err(|_| Error::Disconnected)?;
    let until = Instant::now() + PREPARE_TIMEOUT;
    let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
    while !state.prepared {
        if let Some(rejected) = &state.rejected {
            return Err(StartFailure {
                error: Error::Phase,
                output_possible: false,
                diagnostic: Some(rejected.message.clone()),
                lease_clean: rejected.lease_clean,
                final_result: None,
            });
        }
        if let Some(error) = state.failure {
            return Err(error.into());
        }
        if state.exit.is_some() || Instant::now() >= until {
            return Err(Error::Timeout.into());
        }
        state = shared
            .changed
            .wait_timeout(state, until.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
    if state.failure.is_some() || state.exit.is_some() {
        return Err(Error::Disconnected.into());
    }
    drop(state);
    Ok(Prepared { connection })
}
