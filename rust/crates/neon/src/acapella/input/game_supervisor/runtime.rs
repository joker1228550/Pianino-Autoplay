use super::{
    Error, LaunchGeneration, Mapping,
    capture::ObservedBatch,
    channel::Channel,
    hello::Hello,
    protocol::{
        Descriptor, Message, ObservedFailure, ObservedFinal, ObservedReady, TargetIdentity,
    },
};
use crate::acapella::input::{
    InputBackend,
    game_wire::{CheckedReply, Command as WireCommand, Request},
    supervisor::{os, progress::PulseBudget},
    windows::{Selection, WindowInput},
};
use pianino_assist::majestic::Layout;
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

pub(super) const FLAG: &str = "--game-input-owner-v1";
pub(super) const START_TIMEOUT: Duration = Duration::from_secs(5);
const ACK_TIMEOUT: Duration = Duration::from_millis(300);
const FINAL_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug)]
pub struct StartFailure {
    pub error: Error,
    /// Once ARM may have crossed the pipe, only an exact final receipt can
    /// prove cleanup. An absent ARMED or exit zero supplies no such proof.
    pub output_possible: bool,
    pub diagnostic: Option<ObservedFailure>,
}

impl From<Error> for StartFailure {
    fn from(error: Error) -> Self {
        Self {
            error,
            output_possible: false,
            diagnostic: None,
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
    fn is_cancelled(&self) -> bool {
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
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.shared.cancel.cancel();
    }
}

impl Connection {
    fn enqueue(&self, message: Message) -> Result<(), Error> {
        if self.outgoing.try_send(message).is_err() {
            self.shared.fail(Error::Capacity);
            return Err(Error::Capacity);
        }
        Ok(())
    }
    fn pulse(&self, now: Instant) -> Result<(), Error> {
        if self.shared.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if self.pulse.claim(now) && !self.progress.signal() {
            self.shared.fail(Error::Disconnected);
            return Err(Error::Disconnected);
        }
        Ok(())
    }
}

/// Preparation has retained capabilities but cannot send any key or begin
/// capture. ARM is a consuming, explicitly authorized operation.
pub struct Prepared {
    connection: Connection,
}

impl Prepared {
    pub fn generation(&self) -> LaunchGeneration {
        self.connection
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .descriptor
            .generation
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

    pub fn arm(self, authorized: bool) -> Result<Armed, StartFailure> {
        if !authorized || !self.target_current() || self.connection.shared.cancel.is_cancelled() {
            return Err(Error::Cancelled.into());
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
                error,
                output_possible: true,
                diagnostic: None,
            })?;
        let shared = &self.connection.shared;
        let until = Instant::now() + START_TIMEOUT;
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        let ready = loop {
            if let Some(ready) = state.ready {
                break ready;
            }
            if let Some(error) = state.failure {
                return Err(StartFailure {
                    error,
                    output_possible: true,
                    diagnostic: state.arm_failure.clone(),
                });
            }
            // A flushed refusal can still be buffered when the exit watcher
            // wins the race. Wait for this channel's reader/EOF (bounded by
            // START_TIMEOUT) so its real cleanup/storage diagnostic survives.
            if shared.cancel.is_cancelled() || Instant::now() >= until {
                return Err(StartFailure {
                    error: Error::Timeout,
                    output_possible: true,
                    diagnostic: state.arm_failure.clone(),
                });
            }
            state = shared
                .changed
                .wait_timeout(state, until.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        };
        if state.failure.is_some() || state.final_receipt.is_some() || shared.cancel.is_cancelled()
        {
            return Err(StartFailure {
                error: Error::Cancelled,
                output_possible: true,
                diagnostic: state.arm_failure.clone(),
            });
        }
        drop(state);
        self.connection
            .pulse(Instant::now())
            .map_err(|error| StartFailure {
                error,
                output_possible: true,
                diagnostic: None,
            })?;
        Ok(Armed {
            connection: self.connection,
            ready,
            sequence: 0,
        })
    }
}

pub struct Armed {
    connection: Connection,
    ready: ObservedReady,
    sequence: u64,
}

impl Armed {
    pub fn ready(&self) -> ObservedReady {
        self.ready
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

    /// Called by actual owner/control progress, never a background heartbeat.
    /// No timestamp supplied here enters capture or musical scoring.
    pub fn pulse(&self, now: Instant) -> Result<(), Error> {
        self.connection.pulse(now)
    }

    /// Deadline is expressed in the ARMED child's origin, never parent-now.
    /// A successful IPC round trip returns the exact typed receipt even when
    /// its delivery was Accepted and its boundary subsequently revoked.
    pub fn request(
        &mut self,
        command: WireCommand,
        deadline_ns: u64,
    ) -> Result<CheckedReply, Error> {
        if self.connection.shared.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let next = self.sequence.checked_add(1).ok_or(Error::Sequence)?;
        let request = Request::new(self.ready.identity(), next, command, deadline_ns)
            .map_err(|_| Error::Frame)?;
        let shared = &self.connection.shared;
        shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .begin(request)?;
        self.sequence = next;
        self.connection.enqueue(Message::Request(request))?;
        let until = Instant::now() + ACK_TIMEOUT;
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(reply) = state.take_response()? {
                return Ok(reply);
            }
            let error = state
                .failure
                .or_else(|| {
                    (state.final_receipt.is_some() || state.exit.is_some())
                        .then_some(Error::Disconnected)
                })
                .or_else(|| (Instant::now() >= until).then_some(Error::Timeout));
            if let Some(error) = error {
                drop(state);
                shared.fail(error);
                return Err(error);
            }
            state = shared
                .changed
                .wait_timeout(state, until.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    pub fn take_observed_reply(&mut self) -> Result<Option<CheckedReply>, Error> {
        self.connection
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take_response()
    }

    /// Removes every queued sealed observation without discarding any
    /// Human/Shift/Up event. The application must consume these packets.
    pub fn drain_capture(&mut self, output: &mut Vec<ObservedBatch>) {
        self.connection
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain_capture(output);
    }

    pub fn failure(&self) -> Option<Error> {
        self.connection
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .failure
    }

    pub fn final_receipt(&self) -> Option<ObservedFinal> {
        self.connection
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .final_receipt
            .clone()
    }

    pub fn cancel_and_wait(&mut self) -> Result<ObservedFinal, Error> {
        self.connection.shared.cancel.cancel();
        let shared = &self.connection.shared;
        let until = Instant::now() + FINAL_TIMEOUT;
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(receipt) = &state.final_receipt {
                return Ok(receipt.clone());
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
    mapping: &Layout,
    authorized: bool,
) -> Result<Prepared, StartFailure> {
    let executable = std::env::current_exe().map_err(|_| Error::Disconnected)?;
    prepare_executable(root, selection, mapping, authorized, &executable)
}

pub(super) fn prepare_executable(
    root: &Path,
    selection: &Selection,
    mapping: &Layout,
    authorized: bool,
    executable: &Path,
) -> Result<Prepared, StartFailure> {
    if !authorized || !root.is_absolute() {
        return Err(Error::Cancelled.into());
    }
    let mapping = Mapping::new(mapping)?;
    let generation = LaunchGeneration::fresh()?;
    let target = WindowInput::selected(selection).map_err(|_| Error::Identity)?;
    let token = target.token();
    let descriptor = Descriptor {
        generation,
        target: TargetIdentity::new(token.hwnd, token.pid, token.thread)?,
        mapping,
    };
    let cancel = CancelHandle {
        event: os::Handle::event(true).map_err(|_| Error::Disconnected)?,
        cancelled: Arc::new(AtomicBool::new(false)),
    };
    let progress = os::Handle::event(false).map_err(|_| Error::Disconnected)?;
    let mut child = Command::new(executable)
        .arg(FLAG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|_| Error::Disconnected)?;
    let child_pid = child.id();
    let handshake = (|| {
        let process = child.as_raw_handle() as usize;
        Hello {
            descriptor: descriptor.clone(),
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
    let handshake = match handshake {
        Ok(bytes) => bytes,
        Err(error) => {
            // No Hello/ARM was transmitted. This process cannot have output.
            drop(child.stdin.take());
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.into());
        }
    };
    let shared = Arc::new(Shared {
        state: Mutex::new(Channel::new(descriptor)),
        changed: Condvar::new(),
        cancel,
    });
    let (outgoing, queue) = mpsc::sync_channel::<Message>(1);
    let connection = Connection {
        shared: Arc::clone(&shared),
        outgoing,
        progress,
        pulse: PulseBudget::default(),
        target,
        child_pid,
    };
    let mut stdin = child.stdin.take().ok_or(Error::Disconnected)?;
    let mut stdout = child.stdout.take().ok_or(Error::Disconnected)?;
    let writer = Arc::clone(&shared);
    thread::Builder::new()
        .name("game-owner-write".into())
        .spawn(move || {
            if stdin
                .write_all(&handshake)
                .and_then(|()| stdin.flush())
                .is_err()
            {
                writer.fail(Error::Disconnected);
                return;
            }
            while let Ok(message) = queue.recv() {
                if message.write(&mut stdin).is_err() {
                    writer.fail(Error::Disconnected);
                    return;
                }
            }
        })
        .map_err(|_| Error::Disconnected)?;
    let reader = Arc::clone(&shared);
    thread::Builder::new()
        .name("game-owner-read".into())
        .spawn(move || {
            loop {
                let message = match Message::read(&mut stdout) {
                    Ok(message) => message,
                    Err(error) => {
                        if reader
                            .state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .final_receipt
                            .is_none()
                        {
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
        .name("game-owner-exit".into())
        .spawn(move || {
            let code = child.wait().ok().and_then(|exit| exit.code()).unwrap_or(73);
            watcher.state.lock().unwrap_or_else(|e| e.into_inner()).exit = Some(code);
            watcher.changed.notify_all();
        })
        .map_err(|_| Error::Disconnected)?;
    let until = Instant::now() + START_TIMEOUT;
    let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
    while !state.prepared {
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
