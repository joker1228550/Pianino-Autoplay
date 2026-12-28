use super::{
    Error,
    protocol::{Binding, Cause, Finished, Message, Progress, Rejected, bounded_text},
    runtime::PREPARE_TIMEOUT,
};
use crate::acapella::{
    game_performance::{Native, payload::Payload},
    game_performance_live::guide::Guide,
    input::{
        game_final::EndReason,
        game_supervisor::hello::Hello,
        supervisor::{
            os::{self, Handle, TIMEOUT},
            progress::Watchdog,
        },
        windows::{TargetToken, WindowInput},
    },
};
use std::{
    os::windows::io::AsRawHandle,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

mod poll_wait;
mod timing;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

enum Incoming {
    Prepared(Hello, Box<Payload>),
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
    fn terminal(&mut self, message: Message) -> bool {
        // Output has already been released before a final journal is sent.
        // Its bounded bytes may take longer than a small control frame.
        let until = Instant::now() + Duration::from_secs(2);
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
        Ok(value) => value,
        Err(_) => return 2,
    };
    let stop = Arc::new(AtomicBool::new(false));
    let parsing_stop = Arc::clone(&stop);
    let (send, incoming) = mpsc::sync_channel(1);
    let wake = Arc::clone(&signal);
    if thread::Builder::new()
        .name("performance-child-input".into())
        .spawn(move || {
            let mut stream = stdin.lock();
            let first = Hello::read(&mut stream)
                .ok()
                .and_then(|hello| {
                    Payload::read(&mut stream, &parsing_stop)
                        .ok()
                        .map(|payload| Incoming::Prepared(hello, Box::new(payload)))
                })
                .unwrap_or(Incoming::Broken);
            let broken = matches!(first, Incoming::Broken);
            if send.send(first).is_err() {
                return;
            }
            wake.signal();
            if broken {
                return;
            }
            loop {
                let next = Message::read(&mut stream)
                    .map(Incoming::Message)
                    .unwrap_or(Incoming::Broken);
                let broken = matches!(next, Incoming::Broken);
                if send.send(next).is_err() {
                    return;
                }
                wake.signal();
                if broken {
                    return;
                }
            }
        })
        .is_err()
    {
        return 2;
    }
    let (hello, payload) = match incoming.recv_timeout(PREPARE_TIMEOUT) {
        Ok(Incoming::Prepared(hello, payload)) => (hello, *payload),
        _ => {
            stop.store(true, Ordering::Release);
            return 2;
        }
    };
    if os::process_id(hello.parent as usize) != hello.parent_pid
        || os::process_id(hello.target as usize) != hello.descriptor.target.process_id()
        || payload.mapping() != hello.descriptor.mapping.layout()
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
    let binding = match Binding::new(hello.descriptor.clone(), payload.summary()) {
        Ok(value) => value,
        Err(_) => return 2,
    };
    let (send, outgoing) = mpsc::sync_channel::<(u64, Message)>(4);
    let failed = Arc::new(AtomicBool::new(false));
    let written = Arc::new(AtomicU64::new(0));
    let writer_failed = Arc::clone(&failed);
    let writer_written = Arc::clone(&written);
    let wake = Arc::clone(&signal);
    if thread::Builder::new()
        .name("performance-child-output".into())
        .spawn(move || {
            let mut stream = stdout.lock();
            while let Ok((id, message)) = outgoing.recv() {
                if message.write(&mut stream).is_err() {
                    writer_failed.store(true, Ordering::Release);
                    wake.signal();
                    return;
                }
                writer_written.store(id, Ordering::Release);
                wake.signal();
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
    // Own the short polling wake before readiness or ARM can be accepted.
    let poll_wait = match poll_wait::PollWait::new() {
        Ok(value) => value,
        Err(message) => {
            let _ = outbox.terminal(Message::Rejected(Rejected {
                binding,
                message,
                lease_clean: None,
            }));
            return 72;
        }
    };
    // Finish all bounded guidance allocation before publishing readiness.
    // A refusal here has never accepted ARM or owned an output lease.
    let mut guide = match Guide::prepare(payload.fixed_plan()) {
        Ok(guide) => guide,
        Err(message) => {
            let _ = outbox.terminal(Message::Rejected(Rejected {
                binding,
                message: message.into(),
                lease_clean: None,
            }));
            return 72;
        }
    };
    if outbox.send(Message::Prepared(binding.clone())).is_err() {
        return 72;
    }
    let mut controls = Controls {
        parent,
        cancel,
        progress,
        signal,
        incoming,
        poll_wait,
    };
    loop {
        if controls.parent.wait(0) != TIMEOUT
            || controls.cancel.wait(0) != TIMEOUT
            || outbox.failed.load(Ordering::Acquire)
            || !target.target_exists()
        {
            return 72;
        }
        match controls.incoming.try_recv() {
            Ok(Incoming::Message(Message::Arm(request))) if request == binding => break,
            Ok(Incoming::Message(Message::Arm(_))) => {
                let _ = outbox.terminal(Message::Rejected(Rejected {
                    binding: binding.clone(),
                    message: "Исходник, цель или настройки игрового Assist изменились.".into(),
                    lease_clean: None,
                }));
                return 72;
            }
            Ok(_) | Err(mpsc::TryRecvError::Disconnected) => return 72,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if os::wait(&[&controls.parent, &controls.cancel, &controls.signal], 50) == u32::MAX {
            return 72;
        }
    }
    let native = match Native::arm(
        payload.into_prepared(),
        &hello.root,
        target,
        binding.descriptor.generation,
        true,
    ) {
        Ok(value) => value,
        Err(rejected) => {
            let _ = outbox.terminal(Message::Rejected(Rejected {
                binding,
                message: bounded_text(&rejected.error)
                    .unwrap_or_else(|_| "Игровой Assist не подготовлен.".into()),
                lease_clean: rejected.cleanup.map(|receipt| receipt.lease_clean()),
            }));
            return 73;
        }
    };
    if outbox.send(Message::Armed(binding.clone())).is_err() {
        return finish(native, &binding, 1, Cause::OutputClosed, &mut outbox).0;
    }
    run(native, &binding, &mut controls, &mut outbox, &mut guide)
}

struct Controls {
    parent: Handle,
    cancel: Handle,
    progress: Handle,
    signal: Arc<Handle>,
    incoming: Receiver<Incoming>,
    poll_wait: poll_wait::PollWait,
}

fn run(
    mut native: Native,
    binding: &Binding,
    controls: &mut Controls,
    outbox: &mut Outbox,
    guide: &mut Guide,
) -> i32 {
    let mut watchdog = Watchdog::default();
    let mut sequence = 0u64;
    let mut next_progress = Instant::now();
    let mut pulse_waited = false;
    let mut timing = timing::Timing::new(controls.poll_wait.mode());
    let cause = loop {
        if controls.parent.wait(0) != TIMEOUT {
            break Cause::ParentExited;
        }
        if controls.cancel.wait(0) != TIMEOUT {
            break Cause::Cancelled;
        }
        if outbox.failed.load(Ordering::Acquire) {
            break Cause::OutputClosed;
        }
        let now = Instant::now();
        if watchdog.expired(now, true) {
            break Cause::Watchdog;
        }
        let pulse = if pulse_waited {
            0
        } else if watchdog.probe_due(now) {
            controls.progress.wait(0)
        } else {
            TIMEOUT
        };
        match pulse {
            0 => watchdog.pulse(now),
            TIMEOUT => {}
            _ => break Cause::Protocol,
        }
        match controls.incoming.try_recv() {
            Ok(Incoming::Broken) | Err(mpsc::TryRecvError::Disconnected) => {
                break Cause::InputClosed;
            }
            Ok(_) => break Cause::Protocol,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        let context = native.context();
        let poll_started = timing.begin_poll();
        let polled = native.poll(context);
        timing.end_poll(poll_started, native.clock_observation());
        match polled {
            Ok(true) => break Cause::Completed,
            Err(_) => break Cause::Coordinator,
            Ok(false) => {}
        }
        if now >= next_progress {
            let progress_started = Instant::now();
            let Some(next) = sequence.checked_add(1) else {
                break Cause::Protocol;
            };
            let progress = match Progress::from_session(binding, next, native.session(), guide) {
                Ok(value) => value,
                Err(_) => break Cause::Protocol,
            };
            if outbox.send(Message::Progress(progress)).is_err() {
                break Cause::OutputClosed;
            }
            sequence = next;
            next_progress = now + PROGRESS_INTERVAL;
            timing.progressed(progress_started);
        }
        let wait_started = Instant::now();
        let result = controls.poll_wait.wait([
            &controls.parent,
            &controls.cancel,
            &controls.progress,
            &controls.signal,
        ]);
        timing.waited(wait_started, &result);
        let Ok(result) = result else {
            break Cause::Protocol;
        };
        pulse_waited = result == 2;
    };
    let (result, final_cause) = finish(native, binding, sequence.saturating_add(1), cause, outbox);
    timing.report(final_cause);
    result
}

fn finish(
    native: Native,
    binding: &Binding,
    sequence: u64,
    cause: Cause,
    outbox: &mut Outbox,
) -> (i32, Cause) {
    let context = native.context();
    let reason = match cause {
        Cause::Completed => EndReason::Normal,
        Cause::Cancelled | Cause::ParentExited => EndReason::Cancelled,
        _ => EndReason::Fault,
    };
    let closed = native.close(context, reason);
    let cause = if cause == Cause::Completed
        && closed.take.outcome != pianino_preview::practice::ReviewOutcome::Completed
    {
        Cause::Coordinator
    } else {
        cause
    };
    let result = match Finished::from_closed(binding, sequence, cause, &closed) {
        Ok(value) => value,
        Err(_) => return (73, cause),
    };
    let complete = result.outcome() == pianino_preview::practice::ReviewOutcome::Completed;
    let clean = result.program_clean() && result.lease_clean();
    if !outbox.terminal(Message::Finished(result)) {
        return (73, cause);
    }
    if complete {
        (0, cause)
    } else if clean {
        (72, cause)
    } else {
        (73, cause)
    }
}
