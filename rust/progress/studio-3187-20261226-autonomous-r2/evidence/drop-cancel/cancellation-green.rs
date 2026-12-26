#![allow(dead_code)]
// Exact production transport and tests; only Win32 event is a local stub.
#[path="/workspace/scratch/01742ca393fd/native-ack-repair/rust/crates/neon/src/acapella/operation.rs"] mod operation;
mod exchange {
use std::{sync::{Arc,Condvar,Mutex,atomic::{AtomicBool,Ordering},mpsc::{self,SyncSender}},thread,time::{Duration,Instant}};
use crate::operation::OperationError;
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub struct PhysicalKey(pub u16);
mod os { use super::*; pub(super) struct Handle(AtomicBool);
impl Handle {pub fn event(_:bool)->Result<Arc<Self>,String>{Ok(Arc::new(Self(AtomicBool::new(false))))}
pub fn signal(&self)->bool{self.0.store(true,Ordering::Release);true}}}
const START_TIMEOUT: Duration = Duration::from_secs(5);
const ACK_TIMEOUT: Duration = Duration::from_millis(250);
pub(super) const CLEAN_EXIT: i32 = 0;
pub(super) const INTERRUPTED_CLEAN_EXIT: i32 = 72;
pub(super) const UNCERTAIN_EXIT: i32 = 73;
const FAILED: &str = "Связь с независимым владельцем P09 прервана. Новые нажатия запрещены.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupervisionFailure {
    WorkerUnresponsive,
}

pub(super) fn slot(key: PhysicalKey) -> Option<usize> {
    match key.0 {
        1..=0x7f => Some(key.0 as usize),
        0xe001..=0xe07f => Some((key.0 & 0x7f) as usize + 128),
        _ => None,
    }
}
pub(super) const DOWN: u8 = 1;
pub(super) const UP: u8 = 2;
pub(super) const FINISH: u8 = 3;
pub(super) const READY: u8 = 128;
pub(super) const ACK: u8 = 129;
pub(super) const KEYS_CLEAN: u8 = 130;
pub(super) const FINAL: u8 = 131;
pub(super) const STALLED: u8 = 132;
/// A valid, unsent Down refused specifically by the helper's cancel event.
/// This is not a successful edge and never carries a delivery timestamp.
pub(super) const ACK_CANCELLED: u8 = 2;
pub(super) const FRAME: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Frame {
    pub kind: u8,
    pub status: u8,
    pub key: u16,
    pub session: u64,
    pub sequence: u64,
    pub value: u64,
    pub qpc: u64,
}

impl Frame {
    pub fn encode(self) -> [u8; FRAME] {
        let mut bytes = [0; FRAME];
        bytes[..4].copy_from_slice(b"P9I2");
        bytes[4] = self.kind;
        bytes[5] = self.status;
        bytes[6..8].copy_from_slice(&self.key.to_le_bytes());
        bytes[8..16].copy_from_slice(&self.session.to_le_bytes());
        bytes[16..24].copy_from_slice(&self.sequence.to_le_bytes());
        bytes[24..32].copy_from_slice(&self.value.to_le_bytes());
        bytes[32..].copy_from_slice(&self.qpc.to_le_bytes());
        bytes
    }

    pub fn decode(bytes: [u8; FRAME]) -> Option<Self> {
        if &bytes[..4] != b"P9I2" {
            return None;
        }
        let frame = Self {
            kind: bytes[4],
            status: bytes[5],
            key: u16::from_le_bytes(bytes[6..8].try_into().ok()?),
            session: u64::from_le_bytes(bytes[8..16].try_into().ok()?),
            sequence: u64::from_le_bytes(bytes[16..24].try_into().ok()?),
            value: u64::from_le_bytes(bytes[24..32].try_into().ok()?),
            qpc: u64::from_le_bytes(bytes[32..].try_into().ok()?),
        };
        if frame.status <= 1
            || frame.status == ACK_CANCELLED
                && frame.kind == ACK
                && slot(PhysicalKey(frame.key)).is_some()
                && frame.value == 0
                && frame.qpc == 0
        {
            Some(frame)
        } else {
            None
        }
    }

    pub fn response(self, kind: u8, ok: bool, value: u64) -> Self {
        Self {
            kind,
            status: u8::from(!ok),
            value,
            ..self
        }
    }

    pub fn signal(session: u64, kind: u8) -> Self {
        Self {
            kind,
            status: 0,
            key: 0,
            session,
            sequence: 0,
            value: 0,
            qpc: 0,
        }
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

#[cfg(test)]mod tests {use super::*;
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
    }}
}
mod command {use std::sync::atomic::{AtomicBool,Ordering};use crate::operation::OperationError;#[derive(Debug,PartialEq,Eq)]enum Command {Start}
fn command_boundary(
    target_current: impl Fn() -> bool,
    stop: &AtomicBool,
    read: impl FnOnce() -> Result<Option<Command>, String>,
) -> Result<Option<Command>, OperationError> {
    if !target_current() {
        return Err("Выбранное игровое окно потеряло фокус до команды Assist.".into());
    }
    OperationError::check_stop(stop)?;
    let command = read()?;
    if !target_current() {
        return Err("Выбранное игровое окно потеряло фокус во время команды Assist.".into());
    }
    OperationError::check_stop(stop)?;
    Ok(command)
}
#[cfg(test)]mod tests {use super::*;
    #[test]
    fn explicit_drop_between_command_checks_is_cancelled_without_focus_loss() {
        let stop = AtomicBool::new(false);
        let result = command_boundary(
            || true,
            &stop,
            || {
                stop.store(true, Ordering::Release);
                Ok(Some(Command::Start))
            },
        );
        assert_eq!(result, Err(OperationError::Cancelled));
    }

    #[test]
    fn command_observer_and_actual_focus_faults_survive_a_concurrent_stop() {
        let stop = AtomicBool::new(false);
        assert_eq!(
            command_boundary(
                || true,
                &stop,
                || {
                    stop.store(true, Ordering::Release);
                    Err("fixture observer lost".into())
                }
            ),
            Err(OperationError::Fault("fixture observer lost".into()))
        );
        stop.store(false, Ordering::Release);
        let focused = std::cell::Cell::new(true);
        let result = command_boundary(
            || focused.get(),
            &stop,
            || {
                focused.set(false);
                stop.store(true, Ordering::Release);
                Ok(None)
            },
        );
        assert!(matches!(result, Err(OperationError::Fault(_))));
    }

    #[test]
    fn command_cancel_before_admission_does_not_read_or_admit_start() {
        let stop = AtomicBool::new(true);
        assert_eq!(
            command_boundary(|| true, &stop, || panic!("cancelled command read")),
            Err(OperationError::Cancelled)
        );
        assert!(matches!(
            command_boundary(|| false, &stop, || panic!("lost target read")),
            Err(OperationError::Fault(_))
        ));
    }}
}
