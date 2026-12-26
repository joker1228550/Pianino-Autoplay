//! Independent, same-executable P09 input owner. Private bounded pipes
//! carry acknowledged commands; only the helper may emit SendInput. The
//! helper owns the recovery lease until its accepted keys are released.
use super::{
    Edge, InputBackend, PhysicalKey, slot,
    windows::{Selection, WindowInput},
};
use crate::acapella::{launch::Config, operation::OperationError};
use pianino_assist::majestic::Layout;
use std::{
    io::{Read, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::Path,
    process::{Command, Stdio},
    rc::Rc,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

mod hello;
mod os;
mod progress;
mod protocol;
mod worker;
use hello::Hello;
use progress::PulseBudget;
use protocol::{
    ACK, ACK_CANCELLED, DOWN, FINAL, FINISH, FRAME, Frame, KEYS_CLEAN, READY, STALLED, UP,
};

pub(super) const FLAG: &str = "--p09-input-owner-v1";
const START_TIMEOUT: Duration = Duration::from_secs(5);
/// A coordinator may wait for accepted-key cleanup for the same bounded
/// handshake budget. Expiry does not release the independent helper lease.
pub(crate) const COORDINATOR_CLEANUP_TIMEOUT: Duration = START_TIMEOUT;
const ACK_TIMEOUT: Duration = Duration::from_millis(250);
pub(super) const CLEAN_EXIT: i32 = 0;
pub(super) const INTERRUPTED_CLEAN_EXIT: i32 = 72;
pub(super) const UNCERTAIN_EXIT: i32 = 73;
const FAILED: &str = "Связь с независимым владельцем P09 прервана. Новые нажатия запрещены.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupervisionFailure {
    WorkerUnresponsive,
}

struct ProgressPulse {
    event: Arc<os::Handle>,
    budget: PulseBudget,
}

impl ProgressPulse {
    fn emit(&self, now: Instant) -> bool {
        !self.budget.claim(now) || self.event.signal()
    }
}

#[derive(Clone)]
pub struct CancelHandle {
    event: Arc<os::Handle>,
    cancelled: Arc<AtomicBool>,
}

impl CancelHandle {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.event.signal();
    }
}

#[derive(Default)]
struct State {
    ready: bool,
    pending: Option<Frame>,
    reply: Option<Frame>,
    keys_clean: bool,
    supervision_failure: Option<SupervisionFailure>,
    failed: bool,
    exit: Option<i32>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    cancel: CancelHandle,
    session: u64,
}

impl Shared {
    fn fail(&self) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).failed = true;
        self.cancel.cancel();
        self.changed.notify_all();
    }

    fn response(&self, reply: Frame) -> bool {
        if reply.session != self.session {
            return false;
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match reply.kind {
            READY if reply == Frame::signal(self.session, READY) && !state.ready => {
                state.ready = true;
            }
            KEYS_CLEAN
                if state.ready
                    && !state.keys_clean
                    && reply == Frame::signal(self.session, KEYS_CLEAN) =>
            {
                state.keys_clean = true;
                self.cancel.cancelled.store(true, Ordering::Release);
            }
            STALLED
                if state.ready
                    && !state.keys_clean
                    && state.supervision_failure.is_none()
                    && reply == Frame::signal(self.session, STALLED) =>
            {
                state.supervision_failure = Some(SupervisionFailure::WorkerUnresponsive);
                // Input is terminal, but this pipe can still carry the
                // parent's audio-clean FINISH after independent key cleanup.
                self.cancel.cancelled.store(true, Ordering::Release);
            }
            ACK | FINAL
                if state.ready
                    && state.pending.is_some_and(|request| {
                        reply.sequence == request.sequence
                            && reply.key == request.key
                            && reply.kind == if request.kind == FINISH { FINAL } else { ACK }
                            && if reply.status == ACK_CANCELLED {
                                request.kind == DOWN
                                    && reply.kind == ACK
                                    && reply.value == 0
                                    && reply.qpc == 0
                                    && slot(PhysicalKey(reply.key)).is_some()
                            } else {
                                reply.status <= 1
                            }
                            && if reply.kind == FINAL {
                                reply.value == 0 && reply.qpc == 0
                            } else {
                                reply.value <= 256
                            }
                    }) =>
            {
                state.reply = Some(reply)
            }
            _ => return false,
        }
        self.changed.notify_all();
        true
    }

    fn keys_clean(&self) -> bool {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.keys_clean
            || matches!(state.exit, Some(CLEAN_EXIT | INTERRUPTED_CLEAN_EXIT)) && state.ready
    }

    fn cleanup_unavailable(&self) -> bool {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        !state.keys_clean
            && state
                .exit
                .is_some_and(|code| !matches!(code, CLEAN_EXIT | INTERRUPTED_CLEAN_EXIT))
    }

    fn supervision_failure(&self) -> Option<SupervisionFailure> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .supervision_failure
    }
}

struct Client {
    shared: Arc<Shared>,
    outgoing: SyncSender<Frame>,
    sequence: Mutex<u64>,
}

impl Client {
    fn request(&self, kind: u8, key: u16, value: u64) -> Result<(), String> {
        self.observed_request(kind, key, value, &mut None)
    }
    fn observed_request(
        &self,
        kind: u8,
        key: u16,
        value: u64,
        stamp: &mut Option<u64>,
    ) -> Result<(), String> {
        self.observed_request_cancellable(kind, key, value, stamp, None)
            .map_err(String::from)
    }

    fn observed_request_cancellable(
        &self,
        kind: u8,
        key: u16,
        value: u64,
        stamp: &mut Option<u64>,
        explicit_stop: Option<&AtomicBool>,
    ) -> Result<(), OperationError> {
        *stamp = None;
        if kind == UP && self.shared.keys_clean() {
            return Ok(());
        }
        let mut sequence = self.sequence.lock().unwrap_or_else(|e| e.into_inner());
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.failed || state.exit.is_some() {
            return Err(FAILED.into());
        }
        if kind == DOWN {
            // Classify only this new request's admission. A later Stop must
            // not rename a missing or rejected acknowledgement below.
            if state.supervision_failure.is_some() {
                return Err(FAILED.into());
            }
            if let Some(stop) = explicit_stop {
                OperationError::check_stop(stop)?;
            }
            if self.shared.cancel.cancelled.load(Ordering::Acquire) {
                return Err(FAILED.into());
            }
        }
        *sequence = sequence.checked_add(1).ok_or(FAILED)?;
        let request = Frame {
            kind,
            status: 0,
            key,
            session: self.shared.session,
            sequence: *sequence,
            value,
            qpc: 0,
        };
        state.reply = None;
        state.pending = Some(request);
        if self.outgoing.try_send(request).is_err() {
            drop(state);
            self.shared.fail();
            return Err(FAILED.into());
        }
        let until = Instant::now() + ACK_TIMEOUT;
        loop {
            if let Some(reply) = state.reply
                && reply.sequence == request.sequence
            {
                if reply.status == ACK_CANCELLED {
                    // This exact response proves only that this DOWN was
                    // refused before delivery because of the cancel event.
                    // It cannot acknowledge an Up, erase a real fault, or
                    // substitute for the later FINISH/FINAL transaction.
                    if kind != DOWN
                        || reply.kind != ACK
                        || reply.key != request.key
                        || reply.value != 0
                        || reply.qpc != 0
                        || state.failed
                        || state.exit.is_some()
                        || state.supervision_failure.is_some()
                        || !explicit_stop.is_some_and(|stop| stop.load(Ordering::Acquire))
                    {
                        drop(state);
                        self.shared.fail();
                        return Err(FAILED.into());
                    }
                    state.pending = None;
                    return Err(OperationError::Cancelled);
                }
                *stamp = (reply.qpc != 0).then_some(reply.qpc);
                if reply.key != request.key
                    || reply.kind != if kind == FINISH { FINAL } else { ACK }
                    || reply.status != 0
                {
                    drop(state);
                    self.shared.fail();
                    return Err("Владелец P09 отклонил клавиатурную команду.".into());
                }
                state.pending = None;
                return Ok(());
            }
            // Once sent, this request owns its sequence until the exact
            // ACK/FINAL is consumed. KEYS_CLEAN confirms the helper ledger,
            // not an in-flight Up: returning early lets FINISH overwrite
            // pending before the valid Up ACK reaches the pipe reader.
            // The exit watcher can also precede a buffered final reply.
            // Reader failure/EOF or the bound still rejects any missing ACK.
            if state.failed || Instant::now() >= until {
                drop(state);
                self.shared.fail();
                return Err(FAILED.into());
            }
            let wait = until.saturating_duration_since(Instant::now());
            state = self
                .shared
                .changed
                .wait_timeout(state, wait)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

#[derive(Clone)]
pub struct BrokerInput {
    target: WindowInput,
    client: Arc<Client>,
    progress: Rc<ProgressPulse>,
    delivered_qpc: Option<u64>,
    explicit_stop: Option<Arc<AtomicBool>>,
}

impl BrokerInput {
    pub fn check_owner(&self) -> Result<(), OperationError> {
        let state = self
            .client
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !state.ready
            || state.failed
            || state.exit.is_some()
            || state.supervision_failure.is_some()
        {
            return Err(FAILED.into());
        }
        if let Some(stop) = &self.explicit_stop {
            OperationError::check_stop(stop)?;
        }
        if self.client.shared.cancel.cancelled.load(Ordering::Acquire) {
            return Err(FAILED.into());
        }
        Ok(())
    }

    pub fn with_stop_token(mut self, stop: Arc<AtomicBool>) -> Self {
        self.explicit_stop = Some(stop);
        self
    }

    /// Called by the actual live control loop, including ordinary pause
    /// and manual/chord waiting. Never call from a background timer.
    /// Reuse the loop's monotonic timestamp; native signaling is limited
    /// to once per 250ms across all clones, with no heartbeat pipe traffic.
    pub fn pulse(&self, now: Instant) -> Result<(), String> {
        if self.client.shared.cancel.cancelled.load(Ordering::Acquire) {
            return Ok(()); // A late pulse cannot revive a stopped owner.
        }
        if !self.progress.emit(now) {
            self.client.shared.fail();
            return Err("Не удалось подтвердить работу управляющего потока P09.".into());
        }
        Ok(())
    }

    pub fn supervision_failure(&self) -> Option<SupervisionFailure> {
        self.client.shared.supervision_failure()
    }

    pub fn cleanup_unavailable(&self) -> bool {
        self.client.shared.cleanup_unavailable()
    }

    pub fn target_exists(&self) -> bool {
        self.target.target_exists()
    }

    pub fn helper_available(&self) -> bool {
        let state = self
            .client
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        state.ready
            && !state.failed
            && state.exit.is_none()
            && !self.client.shared.cancel.cancelled.load(Ordering::Acquire)
    }

    pub fn window_id(&self) -> isize {
        self.target.window_id()
    }
}

impl InputBackend for BrokerInput {
    fn check_physical_cancellable(&self) -> Result<bool, OperationError> {
        // An armed reader may ignore absent foreground, but must not use
        // helper eligibility as that foreground fact. Only the retained
        // WindowInput answers it; owner faults and explicit Stop stay typed.
        if !self.target.target_current() {
            return Ok(false);
        }
        self.check_owner()?;
        Ok(true)
    }

    fn check_target(&self) -> Result<(), OperationError> {
        // Foreground/identity and actual helper faults are independent of
        // the coordinator token. Shared cancellation alone is never normal
        // Stop: it also represents protocol and supervision failures.
        if !self.target.target_current() {
            return Err("Игровое окно больше не является активной целью.".into());
        }
        self.check_owner()
    }

    fn already_down_cancellable(&self, key: PhysicalKey) -> Result<bool, OperationError> {
        self.check_target()?;
        self.target.already_down(key).map_err(OperationError::from)
    }

    fn send_cancellable(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), OperationError> {
        self.client.observed_request_cancellable(
            if edge == Edge::Down { DOWN } else { UP },
            key.0,
            0,
            &mut self.delivered_qpc,
            self.explicit_stop.as_deref(),
        )
    }

    fn confirmed_keys_clean(&self) -> bool {
        self.client.shared.keys_clean()
    }

    fn target_identity(&self) -> Option<super::TargetIdentity> {
        self.target.target_identity()
    }

    fn target_current(&self) -> bool {
        self.helper_available() && self.target.target_current()
    }

    fn already_down(&self, key: PhysicalKey) -> Result<bool, String> {
        if !self.target_current() {
            return Err(FAILED.into());
        }
        self.target.already_down(key)
    }

    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
        self.client.observed_request(
            if edge == Edge::Down { DOWN } else { UP },
            key.0,
            0,
            &mut self.delivered_qpc,
        )
    }
    fn diagnostic_observed(&self) -> bool {
        true
    }
    fn diagnostic_qpc(&self) -> Option<u64> {
        self.delivered_qpc
    }
}

/// A failed startup is clean only while no Hello could have reached the
/// independent owner. After that boundary even an absent Ready cannot
/// certify the durable lease or the child's final state.
#[derive(Debug)]
pub struct StartFailure {
    pub message: String,
    pub cleanup_confirmed: bool,
}

impl StartFailure {
    fn uncertain(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            cleanup_confirmed: false,
        }
    }
}

impl From<String> for StartFailure {
    fn from(message: String) -> Self {
        Self {
            message,
            cleanup_confirmed: true,
        }
    }
}

impl From<&str> for StartFailure {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

/// Cancel every partial pipe/thread startup, including a reader or
/// exit-watcher spawn failure after the writer may have sent Hello.
struct StartupCancel(Option<CancelHandle>);

impl StartupCancel {
    fn disarm(mut self) {
        self.0 = None;
    }
}

impl Drop for StartupCancel {
    fn drop(&mut self) {
        if let Some(cancel) = &self.0 {
            cancel.cancel();
        }
    }
}

pub struct Supervisor {
    backend: BrokerInput,
}

impl Supervisor {
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        root: &Path,
        selection: &Selection,
        config: Config,
        layout: &Layout,
        session: u64,
        authorized: bool,
    ) -> Result<Self, StartFailure> {
        Self::start_policy(
            root,
            selection,
            layout,
            session,
            authorized,
            config.voice.physical().0,
            config.interaction.0,
        )
    }

    /// Same independently supervised cleanup lease; no microphone or
    /// seating key is authorized in the child protocol.
    pub fn start_music_only(
        root: &Path,
        selection: &Selection,
        layout: &Layout,
        session: u64,
        authorized: bool,
    ) -> Result<Self, StartFailure> {
        Self::start_policy(root, selection, layout, session, authorized, 0, 0)
    }

    #[allow(clippy::too_many_arguments)]
    fn start_policy(
        root: &Path,
        selection: &Selection,
        layout: &Layout,
        session: u64,
        authorized: bool,
        voice: u16,
        interaction: u16,
    ) -> Result<Self, StartFailure> {
        if !authorized || session == 0 || !root.is_absolute() {
            return Err("Нужен явный допуск сеанса P09.".into());
        }
        let target = WindowInput::selected(selection)?;
        let cancel = CancelHandle {
            event: os::Handle::event(true)?,
            cancelled: Arc::new(AtomicBool::new(false)),
        };
        let progress = Rc::new(ProgressPulse {
            event: os::Handle::event(false)?,
            budget: PulseBudget::default(),
        });
        let mut child = Command::new(std::env::current_exe().map_err(|_| FAILED)?)
            .arg(FLAG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW; no focus change.
            .spawn()
            .map_err(|_| "Не удалось запустить независимого владельца P09.")?;
        let handshake = (|| {
            let process = child.as_raw_handle() as usize;
            let mut music = [0u64; 4];
            for key in layout.iter().flatten() {
                let index = slot(PhysicalKey(u16::from(key.code))).ok_or(FAILED)?;
                music[index / 64] |= 1 << (index % 64);
                if key.shift {
                    music[0] |= (1 << 0x2a) | (1 << 0x36);
                }
            }
            Hello {
                session,
                parent: os::duplicate_parent(process)?,
                target: os::duplicate_process(target.process_handle(), process)?,
                cancel: os::duplicate_event(cancel.event.raw(), process)?,
                progress: os::duplicate_event(progress.event.raw(), process)?,
                token: target.token(),
                parent_pid: std::process::id(),
                voice,
                interaction,
                music,
                root: root.to_path_buf(),
            }
            .encode()
            .ok_or_else(|| "Недопустимый профиль владельца P09.".to_owned())
        })();
        let handshake = match handshake {
            Ok(bytes) => bytes,
            Err(error) => {
                // No Hello and no keyboard request was sent; this child
                // cannot own keys or a profile. Close its startup pipes.
                drop(child.stdin.take());
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.into());
            }
        };
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            cancel,
            session,
        });
        let startup = StartupCancel(Some(shared.cancel.clone()));
        let (outgoing, requests) = mpsc::sync_channel::<Frame>(1);
        let mut stdin = child.stdin.take().ok_or(FAILED)?;
        let mut stdout = child.stdout.take().ok_or(FAILED)?;
        let writer = Arc::clone(&shared);
        thread::Builder::new()
            .name("p09-owner-write".into())
            .spawn(move || {
                if stdin.write_all(&handshake).is_err() {
                    writer.fail();
                    return;
                }
                while let Ok(frame) = requests.recv() {
                    if stdin.write_all(&frame.encode()).is_err() {
                        writer.fail();
                        return;
                    }
                }
            })
            .map_err(|_| FAILED)?;
        let reader = Arc::clone(&shared);
        thread::Builder::new()
            .name("p09-owner-read".into())
            .spawn(move || {
                loop {
                    let mut bytes = [0; FRAME];
                    if stdout.read_exact(&mut bytes).is_err() {
                        reader.fail();
                        return;
                    }
                    if !Frame::decode(bytes).is_some_and(|frame| reader.response(frame)) {
                        reader.fail();
                        return;
                    }
                }
            })
            .map_err(|_| StartFailure::uncertain(FAILED))?;
        let watcher = Arc::clone(&shared);
        thread::Builder::new()
            .name("p09-owner-exit".into())
            .spawn(move || {
                let code = child.wait().ok().and_then(|status| status.code());
                let mut state = watcher.state.lock().unwrap_or_else(|e| e.into_inner());
                state.exit = Some(code.unwrap_or(UNCERTAIN_EXIT));
                watcher.cancel.cancelled.store(true, Ordering::Release);
                watcher.changed.notify_all();
            })
            .map_err(|_| StartFailure::uncertain(FAILED))?;
        let client = Arc::new(Client {
            shared,
            outgoing,
            sequence: Mutex::new(0),
        });
        let supervisor = Self {
            backend: BrokerInput {
                target,
                client,
                progress,
                delivered_qpc: None,
                explicit_stop: None,
            },
        };
        let shared = &supervisor.backend.client.shared;
        let until = Instant::now() + START_TIMEOUT;
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        while !state.ready {
            if state.failed || state.exit.is_some() || Instant::now() >= until {
                drop(state);
                supervisor.cancel();
                return Err(StartFailure::uncertain(
                    "Независимый владелец P09 не подтвердил подготовку.",
                ));
            }
            state = shared
                .changed
                .wait_timeout(state, until.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        if state.failed || state.exit.is_some() || shared.cancel.cancelled.load(Ordering::Acquire) {
            drop(state);
            supervisor.cancel();
            return Err(StartFailure::uncertain(
                "Независимый владелец P09 прервал подготовку.",
            ));
        }
        drop(state);
        startup.disarm();
        Ok(supervisor)
    }

    pub fn backend(&self) -> BrokerInput {
        self.backend.clone()
    }

    pub fn cancellation(&self) -> CancelHandle {
        self.backend.client.shared.cancel.clone()
    }

    pub fn cancel(&self) {
        self.backend.client.shared.cancel.cancel();
    }

    pub fn keys_clean(&self) -> bool {
        self.backend.client.shared.keys_clean()
    }

    pub fn supervision_failure(&self) -> Option<SupervisionFailure> {
        self.backend.supervision_failure()
    }

    /// An exact child exit is observed without an accepted-key cleanup
    /// proof. No retry can reach that owner; this never means keys clean.
    pub fn cleanup_unavailable(&self) -> bool {
        self.backend.client.shared.cleanup_unavailable()
    }

    pub fn finish(&mut self, audio_clean: bool) -> Result<(), String> {
        if !audio_clean || !self.keys_clean() {
            return Err("Очистка P09 ещё не подтверждена.".into());
        }
        self.backend.client.request(FINISH, 0, 1)?;
        let shared = &self.backend.client.shared;
        let until = Instant::now() + START_TIMEOUT;
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(code) = state.exit {
                return if code == CLEAN_EXIT {
                    Ok(())
                } else {
                    Err("Клавиши очищены, но маркер сеанса P09 не подтверждён.".into())
                };
            }
            if Instant::now() >= until {
                return Err("Владелец P09 не подтвердил завершение.".into());
            }
            state = shared
                .changed
                .wait_timeout(state, until.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Must run before GUI startup, profile selection, single-copy handshakes
/// or error dialogs. A malformed helper request can never fall into UI.
pub fn dispatch_helper() -> Option<i32> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if !args.iter().any(|arg| arg == FLAG) {
        return None;
    }
    if args.len() != 1 {
        return Some(2);
    }
    Some(worker::run_stdio())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared() -> Arc<Shared> {
        Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            cancel: CancelHandle {
                event: os::Handle::event(true).unwrap(),
                cancelled: Arc::new(AtomicBool::new(false)),
            },
            session: 5,
        })
    }

    #[test]
    fn failed_startup_signals_cancel_and_only_ready_transfer_disarms_guard() {
        let failed = shared();
        {
            let _guard = StartupCancel(Some(failed.cancel.clone()));
        }
        assert!(failed.cancel.cancelled.load(Ordering::Acquire));
        assert_eq!(failed.cancel.event.wait(0), 0);
        assert!(!failed.keys_clean());

        let ready = shared();
        assert!(ready.response(Frame::signal(5, READY)));
        StartupCancel(Some(ready.cancel.clone())).disarm();
        assert!(!ready.cancel.cancelled.load(Ordering::Acquire));
        assert_eq!(ready.cancel.event.wait(0), os::TIMEOUT);
        assert!(!ready.keys_clean());
    }

    #[test]
    fn startup_failure_distinguishes_pre_hello_from_unconfirmed_owner() {
        let early = StartFailure::from("preflight refused");
        let late = StartFailure::uncertain("Ready lost");
        assert!(early.cleanup_confirmed);
        assert!(!late.cleanup_confirmed);
        assert_eq!(late.message, "Ready lost");
    }

    #[test]
    fn uncertain_ack_cancels_and_only_confirmed_empty_owner_reconciles_up() {
        let shared = shared();
        assert!(shared.response(Frame::signal(5, READY)));
        let (outgoing, requests) = mpsc::sync_channel(1);
        let client = Client {
            shared: Arc::clone(&shared),
            outgoing,
            sequence: Mutex::new(0),
        };
        let reader = thread::spawn(move || {
            let request = requests.recv_timeout(START_TIMEOUT).unwrap();
            assert_eq!(request.kind, DOWN);
            // The helper accepted it but its ACK never reached the parent.
            // No second input command is needed for independent cleanup.
        });
        assert!(client.request(DOWN, 0x1e, 0).is_err());
        reader.join().unwrap();
        assert_eq!(shared.cancel.event.wait(0), 0);
        assert!(!shared.keys_clean());
        assert!(client.request(UP, 0x1e, 0).is_err());
        assert!(shared.response(Frame::signal(5, KEYS_CLEAN)));
        let sequence = *client.sequence.lock().unwrap();
        assert!(client.request(UP, 0x1e, 0).is_ok());
        assert_eq!(*client.sequence.lock().unwrap(), sequence);
        assert!(client.request(DOWN, 0x1e, 0).is_err());
    }

    #[test]
    fn keys_clean_before_up_ack_does_not_overtake_finish() {
        let shared = shared();
        assert!(shared.response(Frame::signal(5, READY)));
        let (outgoing, requests) = mpsc::sync_channel::<Frame>(1);
        let client = Client {
            shared: Arc::clone(&shared),
            outgoing,
            sequence: Mutex::new(0),
        };
        let reader = Arc::clone(&shared);
        let helper = thread::spawn(move || {
            let down = requests.recv_timeout(START_TIMEOUT).unwrap();
            assert_eq!(down.kind, DOWN);
            assert!(reader.response(down.response(ACK, true, 1)));
            let up = requests.recv_timeout(START_TIMEOUT).unwrap();
            assert_eq!(up.kind, UP);
            // The helper's Stop releases its ledger and publishes cleanup
            // before acknowledging this already queued, now harmless Up.
            assert!(reader.response(Frame::signal(5, KEYS_CLEAN)));
            let premature_finish = requests.recv_timeout(Duration::from_millis(50)).ok();
            let acknowledged_up = reader.response(up.response(ACK, true, 0));
            if !acknowledged_up {
                // The real pipe reader terminates on an unmatched reply.
                reader.fail();
            }
            let finish = premature_finish
                .or_else(|| requests.recv_timeout(START_TIMEOUT).ok())
                .expect("parent FINISH after its Up exchange");
            assert_eq!(finish.kind, FINISH);
            if acknowledged_up {
                assert!(reader.response(finish.response(FINAL, true, 0)));
            }
            (premature_finish.is_some(), acknowledged_up)
        });
        client.request(DOWN, 0x1e, 0).unwrap();
        shared.cancel.cancel();
        client.request(UP, 0x1e, 0).unwrap();
        let final_ack = client.request(FINISH, 0, 1);
        let (premature_finish, acknowledged_up) = helper.join().unwrap();
        assert_eq!(
            (premature_finish, acknowledged_up, final_ack.is_ok()),
            (false, true, true),
            "KEYS_CLEAN must not replace an in-flight Up ACK or lose the real FINAL"
        );
        assert!(shared.keys_clean());
        assert!(!shared.state.lock().unwrap().failed);
    }

    #[test]
    fn missing_up_ack_is_not_replaced_by_keys_clean() {
        let shared = shared();
        assert!(shared.response(Frame::signal(5, READY)));
        let (outgoing, requests) = mpsc::sync_channel::<Frame>(1);
        let client = Client {
            shared: Arc::clone(&shared),
            outgoing,
            sequence: Mutex::new(0),
        };
        let reader = Arc::clone(&shared);
        let helper = thread::spawn(move || {
            let up = requests.recv_timeout(START_TIMEOUT).unwrap();
            assert_eq!(up.kind, UP);
            assert!(reader.response(Frame::signal(5, KEYS_CLEAN)));
            up // The helper's individual Up ACK never reaches the client.
        });
        let result = client.request(UP, 0x1e, 0);
        let up = helper.join().unwrap();
        assert!(result.is_err(), "cleanup is not the missing request ACK");
        assert!(shared.keys_clean());
        assert!(shared.state.lock().unwrap().failed);
        // A late response cannot repair the failed transport or authorize
        // another Down/FINISH after the bounded exchange already failed.
        let _ = shared.response(up.response(ACK, true, 0));
        assert!(client.request(FINISH, 0, 1).is_err());
        assert!(client.request(DOWN, 0x1e, 0).is_err());
    }

    #[test]
    fn clean_exit_before_buffered_final_still_requires_exact_final() {
        let shared = shared();
        assert!(shared.response(Frame::signal(5, READY)));
        assert!(shared.response(Frame::signal(5, KEYS_CLEAN)));
        let (outgoing, requests) = mpsc::sync_channel::<Frame>(1);
        let (returned, observed_return) = mpsc::sync_channel(1);
        let client = Client {
            shared: Arc::clone(&shared),
            outgoing,
            sequence: Mutex::new(0),
        };
        let reader = Arc::clone(&shared);
        let helper = thread::spawn(move || {
            let finish = requests.recv_timeout(START_TIMEOUT).unwrap();
            assert_eq!(finish.kind, FINISH);
            // The exit watcher can run before the stdout reader drains
            // FINAL that the helper has already written to the real pipe.
            reader.state.lock().unwrap().exit = Some(CLEAN_EXIT);
            reader.changed.notify_all();
            let premature_return = observed_return
                .recv_timeout(Duration::from_millis(50))
                .is_ok();
            let acknowledged = reader.response(finish.response(FINAL, true, 0));
            (premature_return, acknowledged)
        });
        let final_ack = client.request(FINISH, 0, 1);
        let _ = returned.send(());
        let (premature_return, acknowledged) = helper.join().unwrap();
        assert_eq!(
            (premature_return, acknowledged, final_ack.is_ok()),
            (false, true, true),
            "the child exit cannot discard its still buffered exact FINAL"
        );
        assert!(!shared.state.lock().unwrap().failed);
        // No new request is permitted after the observed process exit.
        assert!(client.request(FINISH, 0, 1).is_err());
    }

    #[test]
    fn clean_exit_without_final_cannot_complete_the_exchange() {
        let shared = shared();
        assert!(shared.response(Frame::signal(5, READY)));
        assert!(shared.response(Frame::signal(5, KEYS_CLEAN)));
        let (outgoing, requests) = mpsc::sync_channel::<Frame>(1);
        let client = Client {
            shared: Arc::clone(&shared),
            outgoing,
            sequence: Mutex::new(0),
        };
        let reader = Arc::clone(&shared);
        let helper = thread::spawn(move || {
            let finish = requests.recv_timeout(START_TIMEOUT).unwrap();
            assert_eq!(finish.kind, FINISH);
            reader.state.lock().unwrap().exit = Some(CLEAN_EXIT);
            reader.changed.notify_all();
            // No FINAL is supplied. Even this clean exit plus KEYS_CLEAN
            // cannot settle the request in place of its missing reply.
        });
        let result = client.request(FINISH, 0, 1);
        helper.join().unwrap();
        assert!(result.is_err());
        assert!(shared.keys_clean());
        assert!(shared.state.lock().unwrap().failed);
    }

    #[test]
    fn exact_child_terminal_requires_ready_and_unknown_exit_is_never_clean() {
        let shared = shared();
        assert!(!shared.response(Frame::signal(5, KEYS_CLEAN)));
        shared.state.lock().unwrap().exit = Some(INTERRUPTED_CLEAN_EXIT);
        assert!(!shared.keys_clean());
        assert!(!shared.cleanup_unavailable());
        assert!(shared.response(Frame::signal(5, READY)));
        assert!(shared.keys_clean());
        shared.state.lock().unwrap().exit = Some(UNCERTAIN_EXIT);
        assert!(!shared.keys_clean());
        assert!(shared.cleanup_unavailable());
        shared.state.lock().unwrap().exit = Some(1);
        assert!(!shared.keys_clean());
        let stray = Frame {
            kind: ACK,
            status: 0,
            key: 0x1e,
            session: 5,
            sequence: 1,
            value: 0,
            qpc: 0,
        };
        assert!(!shared.response(stray));
        assert!(!shared.response(Frame::signal(6, READY)));
    }

    #[test]
    fn stalled_owner_blocks_down_without_claiming_cleanup_or_breaking_finish_transport() {
        let shared = shared();
        assert!(!shared.response(Frame::signal(5, STALLED)));
        assert!(shared.response(Frame::signal(5, READY)));
        assert!(shared.response(Frame::signal(5, STALLED)));
        assert_eq!(
            shared.supervision_failure(),
            Some(SupervisionFailure::WorkerUnresponsive)
        );
        assert!(!shared.keys_clean());
        assert!(!shared.state.lock().unwrap().failed);
        let (outgoing, requests) = mpsc::sync_channel(1);
        let client = Client {
            shared: Arc::clone(&shared),
            outgoing,
            sequence: Mutex::new(0),
        };
        assert!(client.request(DOWN, 0x38, 0).is_err());
        assert!(matches!(
            requests.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        assert!(shared.response(Frame::signal(5, KEYS_CLEAN)));
        assert!(client.request(UP, 0x38, 0).is_ok());
        assert!(!shared.response(Frame::signal(5, STALLED)));
        assert_eq!(
            shared.supervision_failure(),
            Some(SupervisionFailure::WorkerUnresponsive)
        );
    }

    #[test]
    fn progress_event_coalesces_and_clones_share_one_emission_budget() {
        let pulse = Rc::new(ProgressPulse {
            event: os::Handle::event(false).unwrap(),
            budget: PulseBudget::default(),
        });
        let clone = Rc::clone(&pulse);
        let start = Instant::now();
        assert!(pulse.emit(start));
        assert_eq!(pulse.event.wait(0), 0);
        assert!(clone.emit(start + Duration::from_millis(5)));
        assert_eq!(pulse.event.wait(0), os::TIMEOUT);
        assert!(clone.emit(start + progress::PULSE_INTERVAL));
        assert!(pulse.emit(start + progress::PULSE_INTERVAL * 2));
        assert_eq!(pulse.event.wait(0), 0);
        assert_eq!(pulse.event.wait(0), os::TIMEOUT); // No queued pulses.
    }

    fn exchange_fixture() -> (Arc<Shared>, Arc<Client>, mpsc::Receiver<Frame>) {
        let shared = shared();
        assert!(shared.response(Frame::signal(5, READY)));
        let (outgoing, requests) = mpsc::sync_channel(1);
        let client = Arc::new(Client {
            shared: Arc::clone(&shared),
            outgoing,
            sequence: Mutex::new(0),
        });
        (shared, client, requests)
    }

    fn cancelled_ack(request: Frame) -> Frame {
        Frame {
            kind: ACK,
            status: ACK_CANCELLED,
            value: 0,
            qpc: 0,
            ..request
        }
    }

    #[test]
    fn explicit_stop_before_down_admission_sends_nothing_and_keeps_sequence() {
        let (shared, client, requests) = exchange_fixture();
        shared.cancel.cancel();
        let stop = AtomicBool::new(true);
        let mut stamp = Some(42);
        assert_eq!(
            client.observed_request_cancellable(DOWN, 0x1e, 0, &mut stamp, Some(&stop)),
            Err(OperationError::Cancelled)
        );
        assert_eq!(stamp, None);
        assert_eq!(*client.sequence.lock().unwrap(), 0);
        assert!(requests.try_recv().is_err());
        assert!(!shared.state.lock().unwrap().failed);
    }

    #[test]
    fn helper_failure_or_unowned_cancellation_is_not_a_normal_stop() {
        for explicit in [false, true] {
            let (shared, client, requests) = exchange_fixture();
            shared.cancel.cancel();
            if explicit {
                shared.state.lock().unwrap().failed = true;
            }
            let stop = AtomicBool::new(explicit);
            assert!(matches!(
                client.observed_request_cancellable(DOWN, 0x1e, 0, &mut None, Some(&stop)),
                Err(OperationError::Fault(_))
            ));
            assert!(requests.try_recv().is_err());
            assert_eq!(*client.sequence.lock().unwrap(), 0);
        }
    }

    #[test]
    fn exact_cancelled_down_ack_is_drained_before_the_required_finish() {
        let (shared, client, requests) = exchange_fixture();
        let stop = Arc::new(AtomicBool::new(false));
        let child = Arc::clone(&client);
        let child_stop = Arc::clone(&stop);
        let worker = thread::spawn(move || {
            let down =
                child.observed_request_cancellable(DOWN, 0x1e, 0, &mut None, Some(&child_stop));
            let finish = child.request(FINISH, 0, 1);
            (down, finish)
        });
        let request = requests.recv_timeout(START_TIMEOUT).unwrap();
        assert_eq!(request.kind, DOWN);
        stop.store(true, Ordering::Release);
        assert!(shared.response(Frame::signal(5, KEYS_CLEAN)));
        assert!(requests.recv_timeout(Duration::from_millis(50)).is_err());
        assert!(!worker.is_finished());
        assert!(shared.response(cancelled_ack(request)));
        let finish = requests.recv_timeout(START_TIMEOUT).unwrap();
        assert_eq!(
            (finish.kind, finish.sequence),
            (FINISH, request.sequence + 1)
        );
        assert!(!worker.is_finished());
        assert!(shared.response(finish.response(FINAL, true, 0)));
        assert_eq!(
            worker.join().unwrap(),
            (Err(OperationError::Cancelled), Ok(()))
        );
        let state = shared.state.lock().unwrap();
        assert!(state.pending.is_none() && !state.failed);
    }

    #[test]
    fn ordinary_rejected_down_ack_and_missing_ack_remain_faults_after_stop() {
        for rejected_ack in [false, true] {
            let (shared, client, requests) = exchange_fixture();
            let stop = Arc::new(AtomicBool::new(false));
            let child = Arc::clone(&client);
            let child_stop = Arc::clone(&stop);
            let worker = thread::spawn(move || {
                child.observed_request_cancellable(DOWN, 0x1e, 0, &mut None, Some(&child_stop))
            });
            let request = requests.recv_timeout(START_TIMEOUT).unwrap();
            stop.store(true, Ordering::Release);
            assert!(shared.response(Frame::signal(5, KEYS_CLEAN)));
            if rejected_ack {
                assert!(shared.response(request.response(ACK, false, 0)));
            }
            assert!(matches!(
                worker.join().unwrap(),
                Err(OperationError::Fault(_))
            ));
            assert!(shared.state.lock().unwrap().failed);
            assert!(client.request(FINISH, 0, 1).is_err());
        }
    }

    #[test]
    fn cancelled_down_ack_without_explicit_control_stop_remains_a_fault() {
        let (shared, client, requests) = exchange_fixture();
        let child = Arc::clone(&client);
        let worker = thread::spawn(move || {
            child.observed_request_cancellable(
                DOWN,
                0x1e,
                0,
                &mut None,
                Some(&AtomicBool::new(false)),
            )
        });
        let request = requests.recv_timeout(START_TIMEOUT).unwrap();
        assert!(shared.response(cancelled_ack(request)));
        assert!(matches!(
            worker.join().unwrap(),
            Err(OperationError::Fault(_))
        ));
        assert!(shared.state.lock().unwrap().failed);
    }

    #[test]
    fn cancelled_ack_never_matches_up_finish_wrong_identity_or_delivery() {
        let (shared, _, _) = exchange_fixture();
        let request = Frame {
            kind: DOWN,
            status: 0,
            key: 0x1e,
            session: 5,
            sequence: 1,
            value: 0,
            qpc: 0,
        };
        for pending in [
            Frame {
                kind: UP,
                ..request
            },
            Frame {
                kind: FINISH,
                ..request
            },
        ] {
            shared.state.lock().unwrap().pending = Some(pending);
            assert!(!shared.response(cancelled_ack(pending)));
        }
        shared.state.lock().unwrap().pending = Some(request);
        let reply = cancelled_ack(request);
        for invalid in [
            Frame {
                sequence: 2,
                ..reply
            },
            Frame {
                session: 6,
                ..reply
            },
            Frame { key: 0x20, ..reply },
            Frame { qpc: 1, ..reply },
            Frame { value: 1, ..reply },
            Frame {
                kind: FINAL,
                ..reply
            },
        ] {
            assert!(!shared.response(invalid));
        }
        assert!(shared.state.lock().unwrap().reply.is_none());
    }
}
