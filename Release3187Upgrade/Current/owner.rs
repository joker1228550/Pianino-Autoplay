//! The Setup-side owner of one already accepted Studio launch. The protocol
//! never substitutes for process handles, Job accounting, journal or Plan.
mod channel;
use crate::{
    process::Process,
    update_owner::{
        self as protocol, ApplyPermit, Dispatch, Owner, OwnerPhase, Packet, PreparedOffer,
        ShowObservation, ShowPermit,
    },
    update_owner_transport::{self as transport, Endpoint, Inherited, LaunchSeed, ProcessHandle},
};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Write},
    os::windows::io::AsRawHandle,
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub seed: LaunchSeed,
    pub offer: Option<PreparedOffer>,
}

#[derive(Clone, Copy, Debug)]
pub struct Shown {
    pub owner_pid: u32,
    pub hwnd: usize,
    pub visible: bool,
    pub iconic: bool,
}

pub struct ShowRequest {
    pub config: Config,
    pub request: u64,
    pub response: SyncSender<Shown>,
}

struct Trace {
    file: File,
    bytes: usize,
}

impl Trace {
    fn line(&mut self, line: &str) -> io::Result<()> {
        let bytes = line
            .len()
            .checked_add(1)
            .ok_or(io::ErrorKind::InvalidData)?;
        let total = self
            .bytes
            .checked_add(bytes)
            .ok_or(io::ErrorKind::InvalidData)?;
        if total > 65_536 || line.contains(['\r', '\n']) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        writeln!(self.file, "{line}")?;
        self.file.flush()?;
        self.bytes = total;
        Ok(())
    }

    fn frame(&mut self, direction: &str, frame: &[u8; protocol::FRAME_LEN]) -> io::Result<()> {
        self.line(&format!("{direction} {}", hexadecimal(frame)))
    }
}

fn hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// This owns the single-use protocol permit and the same trace file used by
/// the launch. Only the store may consume it immediately before prepare().
pub struct Authorized {
    permit: ApplyPermit,
    trace: Trace,
    channel: bool,
}

impl Authorized {
    pub fn matches_seed(&self, seed: LaunchSeed) -> bool {
        let identity = self.permit.identity();
        identity.owner_pid == seed.owner_pid
            && identity.owner_nonce == seed.owner_nonce
            && identity.launch_nonce == seed.launch_nonce
            && identity.current_package == seed.current_package
    }
    pub fn matches(&self, config: Config) -> bool {
        let identity = self.permit.identity();
        identity.owner_pid == config.seed.owner_pid
            && identity.owner_nonce == config.seed.owner_nonce
            && identity.launch_nonce == config.seed.launch_nonce
            && identity.current_package == config.seed.current_package
            && Some(self.permit.offer()) == config.offer
    }

    pub fn offer(&self) -> PreparedOffer {
        self.permit.offer()
    }
    pub fn current(&self) -> [u8; 32] {
        self.permit.identity().current_package
    }

    pub fn begin(mut self) -> io::Result<()> {
        self.trace.line(&format!(
            "{} {} {:032x}",
            if self.channel {
                "CHANNEL_APPLY_START"
            } else {
                "APPLY_START"
            },
            self.permit.ticket().begin_request().get(),
            self.permit.offer().id.get()
        ))?;
        self.trace.file.sync_all()
    }
}

pub enum Returned {
    Legacy(Authorized),
    Channel(Authorized, crate::setup::update_channel::Prepared),
}

pub struct Service {
    config: Config,
    endpoint: Endpoint,
    protocol: Option<Owner>,
    studio: Option<ProcessHandle>,
    supervisor_pid: u32,
    show: Option<(ShowPermit, Receiver<Shown>, Instant)>,
    outbox: VecDeque<[u8; protocol::FRAME_LEN]>,
    trace: Trace,
    ended: bool,
    failure: Option<io::Error>,
    updates: Option<channel::Service>,
    #[cfg(current_owner_schedule)]
    schedule: Option<crate::owner_schedule::Gate>,
}

impl Service {
    pub fn channel(config: Config) -> io::Result<(Endpoint, Inherited)> {
        transport::owner_channel(config.seed)
    }

    pub fn channel_with_updates(config: Config) -> io::Result<(Endpoint, Inherited)> {
        transport::owner_channel_with_updates(config.seed)
    }

    pub fn enable_updates(
        &mut self,
        context: crate::setup::update_channel::Context,
        events: std::sync::mpsc::Sender<crate::setup::store::Event>,
    ) -> io::Result<()> {
        if self.config.offer.is_some() || self.protocol.is_some() || self.updates.is_some() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.updates = Some(channel::Service::new(context, events));
        self.trace.line("CHANNEL_CAPABILITY PNUPCH1")
    }

    pub fn new(
        config: Config,
        endpoint: Endpoint,
        supervisor_pid: u32,
        file: File,
    ) -> io::Result<Self> {
        let offer = config.offer.map_or_else(
            || "0 0 -".into(),
            |offer| {
                format!(
                    "{:032x} {} {}",
                    offer.id.get(),
                    offer.sequence,
                    hexadecimal(&offer.package)
                )
            },
        );
        let mut trace = Trace { file, bytes: 0 };
        trace.line(&format!(
            "PNOWNER-TRACE1 {} {} {} {:032x} {:032x} {} {offer}",
            config.seed.owner_pid,
            supervisor_pid,
            config.seed.owner_hwnd,
            config.seed.owner_nonce,
            config.seed.launch_nonce,
            hexadecimal(&config.seed.current_package)
        ))?;
        Ok(Self {
            config,
            endpoint,
            protocol: None,
            studio: None,
            supervisor_pid,
            show: None,
            outbox: VecDeque::new(),
            trace,
            ended: false,
            failure: None,
            updates: None,
            #[cfg(current_owner_schedule)]
            schedule: if config.offer.is_some() {
                Some(crate::owner_schedule::take()?)
            } else {
                None
            },
        })
    }

    fn queue(&mut self, packet: Packet) -> io::Result<()> {
        if self.outbox.len() >= 8 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.outbox
            .push_back(packet.encode().map_err(|_| io::ErrorKind::InvalidData)?);
        #[cfg(current_owner_schedule)]
        if let Packet::Reply(protocol::ReplyFrame {
            id,
            reply: protocol::Reply::ReturnGranted(_),
            ..
        }) = packet
            && let Some(schedule) = &mut self.schedule
            && let Some(line) = schedule.arm(id.get())?
        {
            // The real Owner has accepted Begin and the unmodified Grant is
            // in this outbox. Only the separate test helper delays delivery.
            self.trace.line(&line)?;
            schedule.signal_held()?;
        }
        Ok(())
    }

    fn queue_updates(&mut self, frames: Vec<[u8; protocol::FRAME_LEN]>) -> io::Result<()> {
        if self.outbox.len() + frames.len() > 8 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.outbox.extend(frames);
        Ok(())
    }

    fn send_queued(&mut self) -> io::Result<()> {
        #[cfg(current_owner_schedule)]
        if let Some(schedule) = &mut self.schedule {
            match schedule.poll()? {
                crate::owner_schedule::Decision::Hold => return Ok(()),
                crate::owner_schedule::Decision::Released(line) => self.trace.line(&line)?,
                crate::owner_schedule::Decision::Send => {}
            }
        }
        while let Some(frame) = self.outbox.front() {
            match self.endpoint.send(*frame) {
                Ok(()) => {
                    // Endpoint.send enqueues into the retained transport
                    // worker. UPTX, like TXQ, is not a delivery acknowledgement.
                    self.trace.frame(
                        if protocol::channel::Packet::is_channel(frame) {
                            "UPTX"
                        } else {
                            "TXQ"
                        },
                        frame,
                    )?;
                    self.outbox.pop_front();
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                    // poll still drains all complete received frames and the
                    // worker's precise terminal error before EOF is accepted.
                    self.outbox.clear();
                    break;
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// A protocol/trace failure revokes handoff, but does not terminate the
    /// user's running Studio. The ordinary owner still waits on its helper.
    pub fn tick(&mut self, helper: &Process, emit: &mut impl FnMut(ShowRequest) -> io::Result<()>) {
        if self.failure.is_some() || self.ended {
            return;
        }
        if let Err(error) = self.tick_inner(helper, emit) {
            if let Some(updates) = &mut self.updates {
                updates.abort();
            }
            if let Some(owner) = &mut self.protocol {
                let _ = owner.disconnect();
            }
            let _ = self.endpoint.shutdown();
            self.failure = Some(error);
        }
    }

    fn tick_inner(
        &mut self,
        helper: &Process,
        emit: &mut impl FnMut(ShowRequest) -> io::Result<()>,
    ) -> io::Result<()> {
        if helper.pid() != self.supervisor_pid
            || !transport::owner_window(self.config.seed.owner_hwnd, self.config.seed.owner_pid)
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if let Some((permit, receiver, until)) = self.show.take() {
            let observed = match receiver.try_recv() {
                Ok(observed) => Some((permit, observed)),
                Err(TryRecvError::Empty) if Instant::now() < until => {
                    self.show = Some((permit, receiver, until));
                    None
                }
                Err(_) => Some((
                    permit,
                    Shown {
                        owner_pid: 0,
                        hwnd: 0,
                        visible: false,
                        iconic: false,
                    },
                )),
            };
            if let Some((permit, observed)) = observed {
                self.trace.line(&format!(
                    "SHOW {} {} {} {} {}",
                    permit.request().get(),
                    observed.owner_pid,
                    observed.hwnd,
                    u8::from(observed.visible),
                    u8::from(observed.iconic)
                ))?;
                let observation = if observed.owner_pid == self.config.seed.owner_pid
                    && observed.hwnd == self.config.seed.owner_hwnd
                    && observed.visible
                    && !observed.iconic
                    && transport::owner_window(observed.hwnd, observed.owner_pid)
                {
                    ShowObservation::Visible {
                        owner_pid: observed.owner_pid,
                        hwnd: observed.hwnd as u64,
                    }
                } else {
                    ShowObservation::Unavailable
                };
                let owner = self.protocol.as_mut().ok_or(io::ErrorKind::InvalidData)?;
                let reply = owner
                    .complete_show(&permit, observation)
                    .map_err(|_| io::ErrorKind::InvalidData)?;
                let status = owner.status();
                self.queue(Packet::Reply(reply))?;
                self.queue(Packet::Status(status))?;
            }
        }
        self.send_queued()?;
        if let Some(updates) = &mut self.updates {
            let frames = updates.poll()?;
            self.queue_updates(frames)?;
        }
        for _ in 0..8 {
            let frame = match self.endpoint.poll() {
                Ok(Some(frame)) => frame,
                Ok(None) => break,
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                    if let Some(updates) = &mut self.updates {
                        updates.peer_closed()?;
                    }
                    if let Some(owner) = &mut self.protocol {
                        owner
                            .peer_closed()
                            .map_err(|_| io::ErrorKind::InvalidData)?;
                    }
                    self.trace.line("PEER_CLOSED")?;
                    self.ended = true;
                    break;
                }
                Err(error) => return Err(error),
            };
            if self.protocol.is_none() {
                self.trace.frame("BOOT", &frame)?;
                let (identity, studio) =
                    transport::accept_bootstrap(&frame, self.config.seed, self.supervisor_pid)?;
                if !helper.contains_process(studio.as_raw_handle())?
                    || studio.exit_code()?.is_some()
                {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let owner = Owner::new(identity, self.config.offer)
                    .map_err(|_| io::ErrorKind::InvalidData)?;
                if let Some(updates) = &mut self.updates {
                    updates.bootstrap(identity)?;
                }
                self.queue(Packet::Status(owner.status()))?;
                self.protocol = Some(owner);
                self.studio = Some(studio);
                continue;
            }
            if protocol::channel::Packet::is_channel(&frame) {
                self.trace.frame("UPRX", &frame)?;
                let frames = self
                    .updates
                    .as_mut()
                    .ok_or(io::ErrorKind::InvalidData)?
                    .receive(&frame)?;
                self.queue_updates(frames)?;
                continue;
            }
            self.trace.frame("RX", &frame)?;
            let Packet::Request(request) =
                Packet::decode(&frame).map_err(|_| io::ErrorKind::InvalidData)?
            else {
                return Err(io::ErrorKind::InvalidData.into());
            };
            let owner = self.protocol.as_mut().ok_or(io::ErrorKind::InvalidData)?;
            let dispatch = owner.receive(request);
            let status = owner.status();
            let identity = owner.identity();
            match dispatch {
                Ok(Dispatch::Show(permit)) => {
                    let (response, receiver) = mpsc::sync_channel(1);
                    emit(ShowRequest {
                        config: self.config,
                        request: permit.request().get(),
                        response,
                    })?;
                    self.show = Some((permit, receiver, Instant::now() + Duration::from_secs(2)));
                }
                Ok(Dispatch::Reply(reply)) => self.queue(Packet::Reply(reply))?,
                Err(reason) => self.queue(Packet::Reply(protocol::ReplyFrame {
                    identity,
                    id: request.id,
                    reply: protocol::Reply::Rejected(reason),
                }))?,
            }
            self.queue(Packet::Status(status))?;
        }
        self.send_queued()
    }

    pub fn finish(
        mut self,
        helper: &Process,
        helper_code: u32,
        current: [u8; 32],
        journal_cleared: bool,
        snapshot_unchanged: bool,
    ) -> io::Result<Option<Returned>> {
        // Both owned processes have exited. Drain the channel's final bytes
        // before cancellation; otherwise cancellation could hide malformed
        // trailing input. A final unacknowledged request cannot gain consent.
        let until = Instant::now() + Duration::from_secs(2);
        while !self.ended && self.failure.is_none() {
            match self.endpoint.poll() {
                Ok(Some(frame)) => {
                    if protocol::channel::Packet::is_channel(&frame) {
                        self.trace.frame("UPRX_LATE", &frame)?;
                        let packet = protocol::channel::Packet::decode(&frame)
                            .map_err(|_| io::ErrorKind::InvalidData)?;
                        let identity = match packet {
                            protocol::channel::Packet::Message(request)
                                if request.message.is_request() =>
                            {
                                request.identity
                            }
                            protocol::channel::Packet::Return(Packet::Request(request)) => {
                                request.identity
                            }
                            _ => return Err(io::ErrorKind::InvalidData.into()),
                        };
                        if self
                            .protocol
                            .as_ref()
                            .is_none_or(|p| p.identity() != identity)
                        {
                            return Err(io::ErrorKind::InvalidData.into());
                        }
                        self.updates
                            .as_mut()
                            .ok_or(io::ErrorKind::InvalidData)?
                            .abort();
                        continue;
                    }
                    self.trace.frame("RX", &frame)?;
                    let Packet::Request(request) =
                        Packet::decode(&frame).map_err(|_| io::ErrorKind::InvalidData)?
                    else {
                        return Err(io::ErrorKind::InvalidData.into());
                    };
                    let owner = self.protocol.as_mut().ok_or(io::ErrorKind::InvalidData)?;
                    if request.identity != owner.identity() {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    owner.disconnect().map_err(|_| io::ErrorKind::InvalidData)?;
                }
                Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(1)),
                Ok(None) => return Err(io::ErrorKind::TimedOut.into()),
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                    if let Some(updates) = &mut self.updates {
                        updates.peer_closed()?;
                    }
                    if let Some(owner) = &mut self.protocol {
                        owner
                            .peer_closed()
                            .map_err(|_| io::ErrorKind::InvalidData)?;
                    }
                    self.trace.line("PEER_CLOSED")?;
                    self.ended = true;
                }
                Err(error) => return Err(error),
            }
        }
        self.endpoint.shutdown()?;
        if let Some(error) = self.failure.take() {
            return Err(error);
        }
        let studio = self.studio.as_ref().ok_or(io::ErrorKind::InvalidData)?;
        let studio_code = studio.exit_code()?.ok_or(io::ErrorKind::WouldBlock)?;
        let inactive = helper.exited_job_inactive()?;
        self.trace.line(&format!(
            "EXIT {} {} {} {} {} {} {}",
            studio.pid(),
            studio_code,
            helper.pid(),
            helper_code,
            u8::from(inactive),
            u8::from(journal_cleared),
            u8::from(snapshot_unchanged)
        ))?;
        let owner = self.protocol.as_mut().ok_or(io::ErrorKind::InvalidData)?;
        if let Some(updates) = &mut self.updates {
            let completion = updates
                .prepared_offer()
                .map(|prepared| protocol::Completion {
                    identity: owner.identity(),
                    current_package: current,
                    prepared,
                    studio: protocol::ProcessObservation::Exited {
                        pid: studio.pid(),
                        code: studio_code,
                    },
                    supervisor: protocol::ProcessObservation::Exited {
                        pid: helper.pid(),
                        code: helper_code,
                    },
                    job: if inactive {
                        protocol::JobObservation::Inactive
                    } else {
                        protocol::JobObservation::Active
                    },
                    journal: if journal_cleared {
                        protocol::JournalObservation::Cleared
                    } else {
                        protocol::JournalObservation::Pending
                    },
                    snapshot: if snapshot_unchanged {
                        protocol::SnapshotObservation::Unchanged
                    } else {
                        protocol::SnapshotObservation::Changed
                    },
                });
            if let Some((permit, prepared)) = updates.finish(
                completion,
                studio_code == 0
                    && helper_code == 0
                    && inactive
                    && journal_cleared
                    && snapshot_unchanged,
            )? {
                self.trace.line(&format!(
                    "CHANNEL_APPLY_PERMIT {} {:032x}",
                    permit.ticket().begin_request().get(),
                    permit.offer().id.get()
                ))?;
                self.trace.file.sync_all()?;
                return Ok(Some(Returned::Channel(
                    Authorized {
                        permit,
                        trace: self.trace,
                        channel: true,
                    },
                    prepared,
                )));
            }
        }
        if !matches!(owner.phase(), OwnerPhase::AwaitingExit(_)) {
            self.trace.line("NO_APPLY")?;
            self.trace.file.sync_all()?;
            return Ok(None);
        }
        let prepared = self.config.offer.ok_or(io::ErrorKind::InvalidData)?;
        let permit = owner
            .finish(protocol::Completion {
                identity: owner.identity(),
                current_package: current,
                prepared,
                studio: protocol::ProcessObservation::Exited {
                    pid: studio.pid(),
                    code: studio_code,
                },
                supervisor: protocol::ProcessObservation::Exited {
                    pid: helper.pid(),
                    code: helper_code,
                },
                job: if inactive {
                    protocol::JobObservation::Inactive
                } else {
                    protocol::JobObservation::Active
                },
                journal: if journal_cleared {
                    protocol::JournalObservation::Cleared
                } else {
                    protocol::JournalObservation::Pending
                },
                snapshot: if snapshot_unchanged {
                    protocol::SnapshotObservation::Unchanged
                } else {
                    protocol::SnapshotObservation::Changed
                },
            })
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Возврат не подтверждён владельцем запуска.",
                )
            })?;
        self.trace.line(&format!(
            "APPLY_PERMIT {} {:032x}",
            permit.ticket().begin_request().get(),
            permit.offer().id.get()
        ))?;
        self.trace.file.sync_all()?;
        Ok(Some(Returned::Legacy(Authorized {
            permit,
            trace: self.trace,
            channel: false,
        })))
    }
}
