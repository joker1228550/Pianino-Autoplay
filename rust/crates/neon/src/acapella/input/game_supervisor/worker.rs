use super::{
    Error,
    capture::{CaptureCursor, ObservedBatch},
    hello::Hello,
    owner::Owner,
    protocol::{Message, ObservedFailure, ObservedFinal, ObservedReady, TerminalCause},
    runtime::START_TIMEOUT,
};
use crate::acapella::{
    assist_input::{CapturedEdge, QUEUE_CAPACITY},
    input::{
        game_final::EndReason,
        game_wire::Identity,
        supervisor::{
            os::{self, Handle, TIMEOUT},
            progress::Watchdog,
        },
        windows::{TargetToken, WindowInput},
    },
};
use std::{
    io::Write,
    os::windows::io::AsRawHandle,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

const CAPTURE_POLL: Duration = Duration::from_millis(20);
const CLEANUP_NS: u64 = 2_000_000_000;
const FINAL_WRITE_WAIT: Duration = Duration::from_millis(250);

enum Incoming {
    Hello(Hello),
    Message(Message),
    Broken,
}

struct Outbox {
    send: SyncSender<(u64, Message)>,
    failed: Arc<AtomicBool>,
    written: Arc<AtomicU64>,
    next: u64,
}

impl Outbox {
    fn send(&mut self, message: Message) -> Result<u64, Error> {
        if self.failed.load(Ordering::Acquire) {
            return Err(Error::Disconnected);
        }
        let id = self.next.checked_add(1).ok_or(Error::Sequence)?;
        self.send
            .try_send((id, message))
            .map_err(|_| Error::Capacity)?;
        self.next = id;
        Ok(id)
    }

    fn final_write(&mut self, message: Message) -> bool {
        // A stalled stdout never blocks capture/cleanup. This final bounded
        // publication budget is independent of every parent request deadline.
        let until = Instant::now() + FINAL_WRITE_WAIT;
        let mut queued = None;
        while Instant::now() < until && !self.failed.load(Ordering::Acquire) {
            if queued.is_none() {
                match self.send(message.clone()) {
                    Ok(id) => queued = Some(id),
                    Err(Error::Capacity) => {}
                    Err(_) => return false,
                }
            }
            if queued.is_some_and(|id| self.written.load(Ordering::Acquire) >= id) {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        false
    }
}

pub(super) fn run_stdio() -> i32 {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    if !os::is_pipe(stdin.as_raw_handle() as usize) || !os::is_pipe(stdout.as_raw_handle() as usize)
    {
        return 2;
    }
    let signal = match Handle::event(false) {
        Ok(event) => event,
        Err(_) => return 2,
    };
    let (input, receive) = mpsc::sync_channel(1);
    let input_signal = Arc::clone(&signal);
    if thread::Builder::new()
        .name("game-child-input".into())
        .spawn(move || {
            let mut input_stream = stdin.lock();
            let hello = match Hello::read(&mut input_stream) {
                Ok(hello) => Incoming::Hello(hello),
                Err(_) => Incoming::Broken,
            };
            let broken = matches!(hello, Incoming::Broken);
            if input.send(hello).is_err() {
                return;
            }
            input_signal.signal();
            if broken {
                return;
            }
            loop {
                let message = match Message::read(&mut input_stream) {
                    Ok(message) => Incoming::Message(message),
                    Err(_) => Incoming::Broken,
                };
                let broken = matches!(message, Incoming::Broken);
                if input.send(message).is_err() {
                    return;
                }
                input_signal.signal();
                if broken {
                    return;
                }
            }
        })
        .is_err()
    {
        return 2;
    }
    let hello = match receive.recv_timeout(START_TIMEOUT) {
        Ok(Incoming::Hello(hello)) => hello,
        _ => return 2,
    };
    if os::process_id(hello.parent as usize) != hello.parent_pid
        || os::process_id(hello.target as usize) != hello.descriptor.target.process_id()
    {
        return 2;
    }
    let Some(parent) = Handle::received(hello.parent) else {
        return 2;
    };
    let Some(cancel) = Handle::received(hello.cancel) else {
        return 2;
    };
    let Some(progress) = Handle::received(hello.progress) else {
        return 2;
    };
    if parent.wait(0) != TIMEOUT
        || !matches!(cancel.wait(0), 0 | TIMEOUT)
        || !matches!(progress.wait(0), 0 | TIMEOUT)
    {
        return 2;
    }
    let target = match WindowInput::from_retained(
        TargetToken {
            hwnd: hello.descriptor.target.window_id(),
            pid: hello.descriptor.target.process_id(),
            thread: hello.descriptor.target.thread_id(),
        },
        hello.target as usize,
    ) {
        Ok(target) => target,
        Err(_) => return 2,
    };
    let (send, output) = mpsc::sync_channel::<(u64, Message)>(4);
    let failed = Arc::new(AtomicBool::new(false));
    let written = Arc::new(AtomicU64::new(0));
    let writer_failed = Arc::clone(&failed);
    let writer_written = Arc::clone(&written);
    let output_signal = Arc::clone(&signal);
    if thread::Builder::new()
        .name("game-child-output".into())
        .spawn(move || {
            let mut stream = stdout.lock();
            while let Ok((id, message)) = output.recv() {
                if message
                    .write(&mut stream)
                    .and_then(|()| stream.flush().map_err(|_| Error::Disconnected))
                    .is_err()
                {
                    writer_failed.store(true, Ordering::Release);
                    output_signal.signal();
                    return;
                }
                writer_written.store(id, Ordering::Release);
                output_signal.signal();
            }
        })
        .is_err()
    {
        return 2;
    }
    let mut outbox = Outbox {
        send,
        failed,
        written,
        next: 0,
    };
    if outbox
        .send(Message::Prepared(hello.descriptor.clone()))
        .is_err()
    {
        return 2;
    }
    prepared_loop(
        hello,
        target,
        &parent,
        &cancel,
        &progress,
        &signal,
        &receive,
        &mut outbox,
    )
}

#[allow(clippy::too_many_arguments)]
fn prepared_loop(
    hello: Hello,
    target: WindowInput,
    parent: &Handle,
    cancel: &Handle,
    progress: &Handle,
    signal: &Handle,
    incoming: &Receiver<Incoming>,
    outbox: &mut Outbox,
) -> i32 {
    loop {
        if parent.wait(0) != TIMEOUT
            || cancel.wait(0) != TIMEOUT
            || outbox.failed.load(Ordering::Acquire)
            || !target.target_exists()
        {
            // No Owner/Lease/Source has been created and no output existed.
            return 72;
        }
        match incoming.try_recv() {
            Ok(Incoming::Message(Message::Arm(descriptor))) if descriptor == hello.descriptor => {
                // No alternate target, layout, generation or inherited
                // P9H2 READY can cross this explicit ARM boundary.
                let owner = Owner::arm(
                    &hello.root,
                    target,
                    &descriptor.mapping.layout(),
                    descriptor.generation,
                );
                let mut owner = match owner {
                    Ok(owner) => owner,
                    Err(error) => {
                        if let Ok(failure) = ObservedFailure::new(
                            descriptor.generation,
                            TerminalCause::Arming,
                            error.lease_clean(),
                            &error.to_string(),
                            error.persistence_error(),
                        ) {
                            let _ = outbox.final_write(Message::Failed(failure));
                        }
                        return 73;
                    }
                };
                let ready = owner.ready();
                let ready = match ObservedReady::checked(
                    descriptor.generation,
                    Identity::from_token(ready.token()),
                    ready.watermark().through_ns(),
                ) {
                    Ok(ready) => ready,
                    Err(_) => return 73,
                };
                if outbox.send(Message::Armed(ready)).is_err() {
                    return finish(&mut owner, outbox, TerminalCause::OutputClosed, 0);
                }
                return armed_loop(
                    &mut owner, &hello, ready, parent, cancel, progress, signal, incoming, outbox,
                );
            }
            Ok(Incoming::Message(Message::Request(request))) => {
                // A refused pre-ARM request is not an accepted native edge.
                if outbox.send(Message::Refused(request)).is_err() {
                    return 72;
                }
            }
            Ok(Incoming::Message(Message::Arm(_))) => {
                // Stale preparation does not arm or alter this generation.
                if outbox
                    .send(Message::Failed(
                        ObservedFailure::new(
                            hello.descriptor.generation,
                            TerminalCause::Preparation,
                            false,
                            "Подготовка относится к другой цели, раскладке или поколению.",
                            None,
                        )
                        .expect("bounded preparation diagnostic"),
                    ))
                    .is_err()
                {
                    return 72;
                }
            }
            Ok(_) | Err(mpsc::TryRecvError::Disconnected) => return 72,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if os::wait(&[parent, cancel, signal], 50) == u32::MAX {
            return 72;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn armed_loop(
    owner: &mut Owner,
    hello: &Hello,
    ready: ObservedReady,
    parent: &Handle,
    cancel: &Handle,
    progress: &Handle,
    signal: &Handle,
    incoming: &Receiver<Incoming>,
    outbox: &mut Outbox,
) -> i32 {
    let mut watchdog = Watchdog::default();
    let mut progress_waited = false;
    let mut next_capture = owner.origin();
    let mut sequence = 0u64;
    let mut edges: Vec<CapturedEdge> = Vec::with_capacity(QUEUE_CAPACITY + 1);
    let mut cursor = match CaptureCursor::new(
        ready.generation(),
        ready.identity(),
        hello.descriptor.mapping.clone(),
        ready.through_ns(),
    ) {
        Ok(cursor) => cursor,
        Err(_) => return 73,
    };
    let cause = loop {
        // Parent/cancel/liveness checks precede every command, regardless of
        // blocked transport threads. A late pulse cannot revive this epoch.
        if parent.wait(0) != TIMEOUT {
            break TerminalCause::ParentExited;
        }
        if cancel.wait(0) != TIMEOUT {
            break TerminalCause::Cancelled;
        }
        if outbox.failed.load(Ordering::Acquire) {
            break TerminalCause::OutputClosed;
        }
        let now = Instant::now();
        if watchdog.expired(now, true) {
            break TerminalCause::Watchdog;
        }
        let pulse = if progress_waited {
            0
        } else if watchdog.probe_due(now) {
            progress.wait(0)
        } else {
            TIMEOUT
        };
        match pulse {
            0 => watchdog.pulse(now),
            TIMEOUT => {}
            _ => break TerminalCause::Protocol,
        }
        progress_waited = false;

        if now >= next_capture {
            let watermark = match owner.drain_capture(&mut edges) {
                Ok(mark) => mark,
                Err(_) => break TerminalCause::Capture,
            };
            let Some(next) = sequence.checked_add(1) else {
                break TerminalCause::Capture;
            };
            let batch =
                match ObservedBatch::from_source(ready.generation(), next, &edges, watermark) {
                    Ok(batch) => batch,
                    Err(_) => break TerminalCause::Capture,
                };
            if cursor.accept(&batch).is_err() {
                break TerminalCause::Capture;
            }
            if outbox.send(Message::Capture(batch)).is_err() {
                break TerminalCause::OutputClosed;
            }
            sequence = next;
            next_capture = now + CAPTURE_POLL;
        }

        match incoming.try_recv() {
            Ok(Incoming::Message(Message::Request(request))) => {
                if request.identity() != ready.identity() {
                    // Stale epoch is refused before clock/sequence/Stop
                    // mutation of the current native owner.
                    if outbox.send(Message::Refused(request)).is_err() {
                        break TerminalCause::OutputClosed;
                    }
                    continue;
                }
                if parent.wait(0) != TIMEOUT {
                    break TerminalCause::ParentExited;
                }
                if cancel.wait(0) != TIMEOUT {
                    break TerminalCause::Cancelled;
                }
                if watchdog.expired(Instant::now(), true) {
                    break TerminalCause::Watchdog;
                }
                let reply = match owner.apply(request) {
                    Ok(reply) => reply,
                    Err(_) => break TerminalCause::Dispatch,
                };
                let terminal = reply.snapshot().terminal();
                if outbox.send(Message::Reply(reply)).is_err() {
                    break TerminalCause::OutputClosed;
                }
                if terminal {
                    break if matches!(
                        request.command(),
                        crate::acapella::input::game_wire::Command::Stop
                    ) {
                        TerminalCause::Cancelled
                    } else {
                        TerminalCause::Dispatch
                    };
                }
            }
            Ok(Incoming::Broken) | Err(mpsc::TryRecvError::Disconnected) => {
                break TerminalCause::InputClosed;
            }
            Ok(_) => break TerminalCause::Protocol,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        let wait = os::wait(
            &[parent, cancel, progress, signal],
            CAPTURE_POLL.as_millis() as u32,
        );
        progress_waited = wait == 2;
        if wait == u32::MAX {
            break TerminalCause::Protocol;
        }
    };
    finish(owner, outbox, cause, sequence)
}

fn finish(owner: &mut Owner, outbox: &mut Outbox, cause: TerminalCause, last_capture: u64) -> i32 {
    let reason = if cause == TerminalCause::Cancelled {
        EndReason::Cancelled
    } else {
        EndReason::Fault
    };
    let deadline = owner
        .elapsed_ns()
        .unwrap_or(u64::MAX)
        .saturating_add(CLEANUP_NS);
    let terminal = owner.terminal(reason, deadline);
    let receipt = match ObservedFinal::from_owner(
        cause,
        last_capture,
        terminal.reply(),
        &terminal.receipt(),
        terminal.persistence_error(),
    ) {
        Ok(receipt) => receipt,
        Err(_) => return 73,
    };
    let clean = terminal.program_clean() && terminal.lease_clean();
    let written = outbox.final_write(Message::Final(receipt));
    if clean && written {
        0
    } else if clean {
        72
    } else {
        73
    }
}
