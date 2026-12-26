use super::{
    CLEAN_EXIT, INTERRUPTED_CLEAN_EXIT, START_TIMEOUT,
    hello::Hello,
    os::{self, Handle, TIMEOUT},
    progress::{OWNER_POLL, Watchdog},
    protocol::{ACK, Accepted, DOWN, FINAL, FINISH, FRAME, Frame, KEYS_CLEAN, READY, STALLED},
};
use crate::acapella::{
    input::{Edge, InputBackend, windows::WindowInput},
    recovery::Lease,
    voice_key::PhysicalKey,
};
use std::{
    io::{Read, Write},
    os::windows::io::AsRawHandle,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::Instant,
};

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;

enum Incoming {
    Hello(Hello),
    Request(Frame),
    Broken,
}

struct Writer(WindowInput);

impl InputBackend for Writer {
    fn target_current(&self) -> bool {
        self.0.target_current()
    }
    fn already_down(&self, key: PhysicalKey) -> Result<bool, String> {
        self.0.already_down(key)
    }
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
        self.0.send_owned(key, edge)
    }
    fn diagnostic_qpc(&self) -> Option<u64> {
        self.0.delivered_qpc()
    }
}

struct Outbox {
    queue: SyncSender<Frame>,
    failed: Arc<AtomicBool>,
    written: Arc<Mutex<Option<Frame>>>,
}

impl Outbox {
    fn send(&self, frame: Frame) -> bool {
        if self.failed.load(Ordering::Acquire) || self.queue.try_send(frame).is_err() {
            self.failed.store(true, Ordering::Release);
            false
        } else {
            true
        }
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
        Ok(signal) => signal,
        Err(_) => return 2,
    };
    let (send, receive) = mpsc::sync_channel(1);
    let input_signal = Arc::clone(&signal);
    if thread::Builder::new()
        .name("p09-owner-input".into())
        .spawn(move || {
            let mut input = stdin.lock();
            let Some(hello) = Hello::read(&mut input) else {
                let _ = send.send(Incoming::Broken);
                input_signal.signal();
                return;
            };
            if send.send(Incoming::Hello(hello)).is_err() {
                return;
            }
            input_signal.signal();
            loop {
                let mut bytes = [0; FRAME];
                let next = if input.read_exact(&mut bytes).is_ok() {
                    Frame::decode(bytes)
                        .map(Incoming::Request)
                        .unwrap_or(Incoming::Broken)
                } else {
                    Incoming::Broken
                };
                let broken = matches!(next, Incoming::Broken);
                if send.send(next).is_err() {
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
    // Validate the capabilities before adopting or closing any supplied
    // handle. GetProcessId requires only limited identity-query rights;
    // the handles are still exact instances duplicated by this launcher.
    if os::process_id(hello.parent as usize) != hello.parent_pid
        || os::process_id(hello.target as usize) != hello.token.pid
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
    let target = match WindowInput::from_retained(hello.token, hello.target as usize) {
        Ok(target) => target,
        Err(_) => return 2,
    };
    let owner = if hello.voice == 0 && hello.interaction == 0 {
        Accepted::new_music_only(Writer(target), hello.session, hello.music)
    } else {
        Accepted::new(
            Writer(target),
            hello.session,
            PhysicalKey(hello.voice),
            PhysicalKey(hello.interaction),
            hello.music,
        )
    };
    let mut owner = match owner {
        Some(owner) => owner,
        None => return 2,
    };
    // The helper, not its launcher, owns BOTH interlocks before any parent
    // endpoint can open. Parent death never unlocks a still-owned keyboard.
    let mut lease = match Lease::begin(&hello.root) {
        Ok(lease) => lease,
        Err(_) => return 2,
    };
    let (outgoing, output) = mpsc::sync_channel::<Frame>(4);
    let failed = Arc::new(AtomicBool::new(false));
    let written = Arc::new(Mutex::new(None));
    let writer_failed = Arc::clone(&failed);
    let writer_written = Arc::clone(&written);
    let output_signal = Arc::clone(&signal);
    if thread::Builder::new()
        .name("p09-owner-output".into())
        .spawn(move || {
            let mut output_stream = stdout.lock();
            while let Ok(frame) = output.recv() {
                if output_stream
                    .write_all(&frame.encode())
                    .and_then(|()| output_stream.flush())
                    .is_err()
                {
                    writer_failed.store(true, Ordering::Release);
                    output_signal.signal();
                    return;
                }
                *writer_written.lock().unwrap_or_else(|e| e.into_inner()) = Some(frame);
                output_signal.signal();
            }
        })
        .is_err()
    {
        return INTERRUPTED_CLEAN_EXIT;
    }
    let outbox = Outbox {
        queue: outgoing,
        failed,
        written,
    };
    if !outbox.send(Frame::signal(hello.session, READY)) {
        return INTERRUPTED_CLEAN_EXIT;
    }
    owner_loop(
        &mut owner,
        &mut lease,
        hello.session,
        &parent,
        &cancel,
        &progress,
        &signal,
        &receive,
        &outbox,
    )
}

#[allow(clippy::too_many_arguments)]
fn owner_loop<B: InputBackend>(
    owner: &mut Accepted<B>,
    lease: &mut Lease,
    session: u64,
    parent: &Handle,
    cancel: &Handle,
    progress: &Handle,
    signal: &Handle,
    incoming: &Receiver<Incoming>,
    outbox: &Outbox,
) -> i32 {
    let mut orphaned = false;
    let mut clean_published = false;
    let mut final_reply = None;
    let mut final_code = INTERRUPTED_CLEAN_EXIT;
    let mut watchdog = Watchdog::default();
    let mut progress_waited = false;
    loop {
        // These checks precede every queued event. A blocked pipe reader or
        // writer cannot prevent this owner from reacting to death or Stop.
        if parent.wait(0) != TIMEOUT || outbox.failed.load(Ordering::Acquire) {
            orphaned = true;
        }
        let cancellation = cancel.wait(0);
        if orphaned
            || !matches!(cancellation, 0 | TIMEOUT)
            || owner.count() != 0 && !owner.target_current()
        {
            owner.stop_faulted();
        }
        if !owner.stopped() {
            let now = Instant::now();
            let held = owner.count() != 0;
            // The deadline is checked before consuming even a latched
            // event. A resumed, late parent can never extend expired input.
            if watchdog.expired(now, held) {
                orphaned |= !stop_stalled(owner, session, outbox);
            } else if held {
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
                    _ => {
                        orphaned = true;
                        owner.stop_faulted();
                    }
                }
            }
        }
        // A distinct cancellation receipt requires this actual event and
        // no previously observed terminal fault. Check the watchdog first
        // so a late Stop cannot relabel an already expired owned session.
        if cancellation == 0 {
            owner.cancel();
        }
        progress_waited = false;
        if owner.stopped() {
            if !owner.stop() {
                // Keep the lease and accepted ledger while retrying failed
                // Up, even if the launcher is already gone. No new Down.
                signal.wait(250);
                continue;
            }
            if orphaned {
                return INTERRUPTED_CLEAN_EXIT;
            }
            if !clean_published {
                if !outbox.send(Frame::signal(session, KEYS_CLEAN)) {
                    orphaned = true;
                    continue;
                }
                clean_published = true;
            }
        }
        if let Some(reply) = final_reply {
            if *outbox.written.lock().unwrap_or_else(|e| e.into_inner()) == Some(reply) {
                return final_code;
            }
        } else {
            match incoming.try_recv() {
                Ok(Incoming::Request(frame)) => {
                    if !owner.accept_sequence(frame) {
                        orphaned = true;
                        continue;
                    }
                    // Recheck at the command boundary, including a busy
                    // stream that does not enter the blocking wait below.
                    if !owner.stopped() && watchdog.expired(Instant::now(), owner.count() != 0) {
                        orphaned |= !stop_stalled(owner, session, outbox);
                    }
                    if frame.kind == FINISH {
                        if frame.key != 0 || frame.value != 1 {
                            orphaned = true;
                            continue;
                        }
                        if !owner.stop() {
                            continue;
                        }
                        if !clean_published {
                            if !outbox.send(Frame::signal(session, KEYS_CLEAN)) {
                                orphaned = true;
                                continue;
                            }
                            clean_published = true;
                        }
                        let clean = lease.finish(true).is_ok();
                        final_code = if clean {
                            CLEAN_EXIT
                        } else {
                            INTERRUPTED_CLEAN_EXIT
                        };
                        let reply = frame.response(FINAL, clean, 0);
                        if !outbox.send(reply) {
                            orphaned = true;
                        }
                        final_reply = Some(reply);
                    } else {
                        // A cancellation becoming visible just after the
                        // first check still forbids this queued Down.
                        if frame.kind == DOWN {
                            let cancellation = cancel.wait(0);
                            if parent.wait(0) != TIMEOUT
                                || outbox.failed.load(Ordering::Acquire)
                                || !matches!(cancellation, 0 | TIMEOUT)
                            {
                                owner.stop_faulted();
                            } else if cancellation == 0 {
                                owner.cancel();
                            }
                        }
                        let status = owner.edge_status(frame);
                        let delivered_qpc = owner.delivered_qpc();
                        if !owner.stopped() && watchdog.expired(Instant::now(), owner.count() != 0)
                        {
                            orphaned |= !stop_stalled(owner, session, outbox);
                        }
                        if !outbox.send(Frame {
                            status,
                            qpc: delivered_qpc,
                            ..frame.response(ACK, status == 0, owner.count())
                        }) {
                            orphaned = true;
                        }
                    }
                    continue;
                }
                Ok(Incoming::Broken | Incoming::Hello(_))
                | Err(mpsc::TryRecvError::Disconnected) => {
                    orphaned = true;
                    continue;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let timeout = if owner.count() == 0 {
            u32::MAX
        } else {
            OWNER_POLL.as_millis() as u32
        };
        let result = if owner.stopped() {
            os::wait(&[parent, signal], timeout)
        } else if owner.count() != 0 {
            let result = os::wait(&[parent, cancel, progress, signal], timeout);
            progress_waited = result == 2;
            result
        } else {
            os::wait(&[parent, cancel, signal], timeout)
        };
        if result == u32::MAX {
            orphaned = true;
        }
    }
}

fn stop_stalled<B: InputBackend>(owner: &mut Accepted<B>, session: u64, outbox: &Outbox) -> bool {
    // One terminal reason, before KEYS_CLEAN. Input cleanup is not an
    // audio-clean proof, so the live parent's lease still requires FINISH.
    let reported = outbox.send(Frame::signal(session, STALLED));
    owner.stop_faulted();
    reported
}
