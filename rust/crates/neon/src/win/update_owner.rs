//! Studio-side adapter for the exact Setup that created this process.
//! The normal UI only queues/polls a bounded worker. Native page calls happen
//! after releasing the bridge borrow. Commit is sent after explicit shutdown,
//! never by Drop; Setup still observes process/Job/journal completion itself.
use super::*;
use crate::{update_owner as protocol, update_owner_transport::ClientConnection};
use protocol::{
    Activity, AppEnd, Availability, ClientEvent, ClientPhase, ClientState, CloseDecision,
    ClosePermit, DrainState, GracefulFinalization, LoopEnd, Packet, RequestFrame, RequestId,
    WindowEnd,
};
use std::{
    cell::Cell,
    collections::VecDeque,
    time::{Duration, Instant},
};

#[path = "update_owner/channel.rs"]
mod channel;
use channel::Channel;
pub(super) use channel::ChannelView;

pub(super) const TIMER: usize = 59;
pub(super) const METRIC: u32 = 0x8183;
pub(super) const CHANNEL_METRIC: u32 = 0x8184;
const TIMEOUT: Duration = Duration::from_secs(5);
const UNAVAILABLE: &str = "Связанный мастер обновлений недоступен. Запрос не выполнен.";
const CANCELLED: &str = "Запрос обновления отменён. Studio продолжает работу.";

#[link(name = "user32")]
unsafe extern "system" {
    fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
    fn AllowSetForegroundWindow(process: u32) -> i32;
}

#[derive(Clone, Copy)]
struct Page {
    request: updates::OwnerRequest,
    generation: u64,
    abandoned: bool,
    channel: bool,
}

struct Closing {
    page: Page,
    permit: ClosePermit,
    posted: bool,
    accepted: bool,
    window: WindowEnd,
}

enum Effect {
    Finish(updates::OwnerRequest, &'static str),
    Close(Page),
    UpdateNotice(Option<String>),
}

struct Bridge {
    hwnd: Handle,
    connection: ClientConnection,
    client: ClientState,
    serial: u64,
    sent: u64,
    pending: Option<Page>,
    closing: Option<Closing>,
    deadline: Option<Instant>,
    failed: bool,
    hello: bool,
    channel: Option<Channel>,
    outbox: VecDeque<[u8; protocol::FRAME_LEN]>,
}

thread_local! {
    static BRIDGE: RefCell<Option<Bridge>> = const { RefCell::new(None) };
    static FAILED: Cell<bool> = const { Cell::new(false) };
    static TRIED: Cell<bool> = const { Cell::new(false) };
    static CLOSED_FAILURE: Cell<bool> = const { Cell::new(false) };
    static PENDING_POLICY: Cell<Option<protocol::channel::PersistedPolicy>> = const { Cell::new(None) };
}

fn activity(value: crate::updates::Activity) -> Activity {
    match value {
        crate::updates::Activity::Idle => Activity::Idle,
        crate::updates::Activity::Busy => Activity::Busy,
    }
}

impl Bridge {
    fn next_id(&mut self) -> Result<RequestId, &'static str> {
        let next = self.serial.checked_add(1).ok_or(UNAVAILABLE)?;
        let id = RequestId::new(next).map_err(|_| UNAVAILABLE)?;
        self.serial = next;
        Ok(id)
    }

    fn send(&mut self, request: RequestFrame) -> Result<(), &'static str> {
        let raw = Packet::Request(request).encode().map_err(|_| UNAVAILABLE)?;
        self.enqueue(raw)?;
        self.sent = self.sent.checked_add(1).ok_or(UNAVAILABLE)?;
        self.deadline = Some(Instant::now() + TIMEOUT);
        Ok(())
    }

    fn enqueue(&mut self, raw: [u8; protocol::FRAME_LEN]) -> Result<(), &'static str> {
        if self.outbox.len() >= 8 {
            return Err(UNAVAILABLE);
        }
        self.outbox.push_back(raw);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), &'static str> {
        while let Some(raw) = self.outbox.front() {
            match self.connection.send(*raw) {
                Ok(()) => {
                    self.outbox.pop_front();
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => return Err(UNAVAILABLE),
            }
        }
        Ok(())
    }

    fn return_client(&mut self, channel: bool) -> Result<&mut ClientState, &'static str> {
        if channel {
            self.channel
                .as_mut()
                .and_then(|value| value.returning.client_mut())
                .ok_or(UNAVAILABLE)
        } else {
            Ok(&mut self.client)
        }
    }

    fn send_return(&mut self, request: RequestFrame, channel: bool) -> Result<(), &'static str> {
        if channel {
            let raw = protocol::channel::Packet::Return(Packet::Request(request))
                .encode()
                .map_err(|_| UNAVAILABLE)?;
            self.enqueue(raw)?;
            self.deadline = Some(Instant::now() + TIMEOUT);
            Ok(())
        } else {
            self.send(request)
        }
    }

    fn start(
        &mut self,
        request: updates::OwnerRequest,
        active: Activity,
    ) -> Result<(), &'static str> {
        if self.failed
            || self.pending.is_some()
            || self.closing.is_some()
            || self.channel.as_ref().is_some_and(|channel| {
                channel.client.return_active()
                    || channel.page.is_some_and(|page| page.action.is_restart())
            })
            || !self.connection.alive().map_err(|_| UNAVAILABLE)?
        {
            return Err(UNAVAILABLE);
        }
        let id = self.next_id()?;
        let frame = match request.action {
            updates::OwnerAction::ShowManager => self.client.show_manager(id),
            updates::OwnerAction::Restart => {
                let offer = self.client.offer().ok_or(UNAVAILABLE)?;
                self.client.begin_return(id, offer.id, id.get(), active)
            }
            _ => return Err(UNAVAILABLE),
        }
        .map_err(|_| UNAVAILABLE)?;
        self.pending = Some(Page {
            request,
            generation: id.get(),
            abandoned: false,
            channel: false,
        });
        self.send(frame)
    }

    fn cancel(&mut self, page: Page) -> Result<(), &'static str> {
        let id = self.next_id()?;
        let frame = self
            .return_client(page.channel)?
            .cancel_return(id)
            .map_err(|_| UNAVAILABLE)?;
        self.closing = None;
        self.pending = Some(Page {
            abandoned: true,
            ..page
        });
        self.send_return(frame, page.channel)
    }

    fn fail(&mut self, effects: &mut Vec<Effect>) {
        self.failed = true;
        self.client.disconnect();
        if let Some(channel) = self.channel.as_mut() {
            channel.fail(effects);
        }
        self.deadline = None;
        if let Some(page) = self.pending.take() {
            effects.push(Effect::Finish(page.request, UNAVAILABLE));
        }
        if let Some(closing) = self.closing.take() {
            effects.push(Effect::Finish(closing.page.request, UNAVAILABLE));
        }
        // No join in the window callback. A later tick can repeat this
        // nonblocking cancellation; final cleanup joins after the UI unwinds.
        let _ = self.connection.cancel();
    }

    fn poll(
        &mut self,
        stale: bool,
        active: Activity,
        effects: &mut Vec<Effect>,
    ) -> Result<(), &'static str> {
        if self.failed {
            let _ = self.connection.cancel();
            let _ = self.connection.poll();
            return Ok(());
        }
        if !self.connection.alive().map_err(|_| UNAVAILABLE)? {
            return Err(UNAVAILABLE);
        }
        if stale
            && let Some(page) = self.pending
            && !page.abandoned
            && page.request.action.is_restart()
        {
            self.return_client(page.channel)?
                .abandon_page(page.generation)
                .map_err(|_| UNAVAILABLE)?;
            self.pending.as_mut().ok_or(UNAVAILABLE)?.abandoned = true;
        }
        self.flush()?;
        for _ in 0..8 {
            let Some(raw) = self.connection.poll().map_err(|_| UNAVAILABLE)? else {
                break;
            };
            if protocol::channel::Packet::is_channel(&raw) {
                self.receive_channel(&raw, stale, active, effects)?;
            } else {
                self.receive_owner(
                    Packet::decode(&raw).map_err(|_| UNAVAILABLE)?,
                    false,
                    stale,
                    active,
                    effects,
                )?;
            }
        }
        if self.deadline.is_some_and(|until| Instant::now() >= until) {
            return Err(UNAVAILABLE);
        }
        self.channel_tick(active, effects)?;
        self.flush()
    }

    fn receive_owner(
        &mut self,
        packet: Packet,
        channel: bool,
        stale: bool,
        active: Activity,
        effects: &mut Vec<Effect>,
    ) -> Result<(), &'static str> {
        match packet {
            Packet::Status(status) => {
                let result = if channel {
                    self.channel
                        .as_mut()
                        .ok_or(UNAVAILABLE)?
                        .returning
                        .accept_status(status)
                } else {
                    self.client.accept_status(status)
                };
                match result {
                    Ok(()) => {}
                    Err(protocol::Rejection::Replayed) => return Ok(()),
                    Err(_) => return Err(UNAVAILABLE),
                }
                if !channel {
                    self.hello = true;
                }
                if self.pending.is_none() && self.closing.is_none() {
                    self.deadline = None;
                }
                if self.return_client(channel)?.phase() == ClientPhase::Unavailable {
                    return Err(UNAVAILABLE);
                }
                if channel {
                    self.begin_channel_return(stale, active, effects)?;
                }
            }
            Packet::Reply(response) => {
                let page = self.pending.ok_or(UNAVAILABLE)?;
                if page.channel != channel {
                    return Err(UNAVAILABLE);
                }
                let event = self
                    .return_client(channel)?
                    .receive(response)
                    .map_err(|_| UNAVAILABLE)?;
                self.deadline = None;
                match event {
                    ClientEvent::ManagerShown if !channel => {
                        self.pending = None;
                        effects.push(Effect::Finish(
                            page.request,
                            "Связанный мастер установки открыт.",
                        ));
                    }
                    ClientEvent::Rejected(protocol::Rejection::Busy)
                        if self.return_client(channel)?.phase() == ClientPhase::Attached =>
                    {
                        self.pending = None;
                        if channel {
                            self.channel
                                .as_mut()
                                .ok_or(UNAVAILABLE)?
                                .client
                                .return_cancelled();
                        }
                        effects.push(Effect::Finish(
                            page.request,
                            crate::updates::Reason::Busy.message(),
                        ));
                    }
                    ClientEvent::ManagerShown
                    | ClientEvent::ManagerUnavailable
                    | ClientEvent::Rejected(_) => return Err(UNAVAILABLE),
                    ClientEvent::ReturnGranted(_) => {
                        if stale || page.abandoned || active != Activity::Idle {
                            self.cancel(page)?;
                        } else {
                            let permit = self
                                .return_client(channel)?
                                .begin_closing(page.generation, active)
                                .map_err(|_| UNAVAILABLE)?;
                            self.pending = None;
                            self.closing = Some(Closing {
                                page,
                                permit,
                                posted: false,
                                accepted: false,
                                window: WindowEnd::StillOpen,
                            });
                            effects.push(Effect::Close(page));
                        }
                    }
                    ClientEvent::CancelRequired(_) => self.cancel(page)?,
                    ClientEvent::ReturnCancelled => {
                        self.pending = None;
                        if channel {
                            self.channel
                                .as_mut()
                                .ok_or(UNAVAILABLE)?
                                .client
                                .return_cancelled();
                        }
                        effects.push(Effect::Finish(page.request, CANCELLED));
                    }
                    ClientEvent::ReturnCommitted => return Err(UNAVAILABLE),
                }
            }
            Packet::Request(_) => return Err(UNAVAILABLE),
        }
        Ok(())
    }

    fn state(&self) -> crate::updates::OwnerState {
        use crate::updates::OwnerState;
        if self.failed {
            return OwnerState::Unavailable;
        }
        if self.channel.as_ref().is_some_and(|channel| {
            channel.client.return_active()
                || channel.page.is_some_and(|page| page.action.is_restart())
        }) {
            return OwnerState::Busy;
        }
        match self.client.phase() {
            ClientPhase::Connecting | ClientPhase::Unavailable => OwnerState::Unavailable,
            ClientPhase::Attached => match self.client.availability() {
                Availability::Available => OwnerState::Attached {
                    prepared: self.client.offer().is_some(),
                },
                Availability::Busy => OwnerState::Busy,
                Availability::Unavailable => OwnerState::Unavailable,
            },
            _ => OwnerState::Busy,
        }
    }

    fn final_commit(&mut self, app_dropped: bool) -> Result<(), &'static str> {
        let Some(closing) = self.closing.as_ref() else {
            return Ok(());
        };
        if self.failed
            || !closing.posted
            || !closing.accepted
            || closing.window != WindowEnd::DestroyedAfterAcceptedClose
            || !app_dropped
        {
            return Err(UNAVAILABLE);
        }
        let observed = GracefulFinalization {
            close: CloseDecision::Accepted,
            window: closing.window,
            message_loop: LoopEnd::Normal,
            // Only the explicit persistence drains are included. A device
            // worker may outlive App::drop; Setup waits for actual process and
            // Job exit before it can authorize applying the retained plan.
            drains: DrainState::Completed,
            app: AppEnd::Dropped,
        };
        let id = self.next_id()?;
        let closing = self.closing.take().ok_or(UNAVAILABLE)?;
        let channel = closing.page.channel;
        let commit = self
            .return_client(channel)?
            .commit_return(id, &closing.permit, observed)
            .map_err(|_| UNAVAILABLE)?;
        self.closing = Some(closing);
        self.send_return(commit, channel)?;
        let until = Instant::now() + TIMEOUT;
        while Instant::now() < until {
            self.flush()?;
            if !self.connection.alive().map_err(|_| UNAVAILABLE)? {
                return Err(UNAVAILABLE);
            }
            if let Some(raw) = self.connection.poll().map_err(|_| UNAVAILABLE)? {
                let Some(packet) = self.shutdown_packet(&raw, channel)? else {
                    continue;
                };
                match packet {
                    Packet::Status(status) => {
                        match self.return_client(channel)?.accept_status(status) {
                            Ok(()) | Err(protocol::Rejection::Replayed) => {}
                            Err(_) => return Err(UNAVAILABLE),
                        }
                    }
                    Packet::Reply(reply) => {
                        return match self
                            .return_client(channel)?
                            .receive(reply)
                            .map_err(|_| UNAVAILABLE)?
                        {
                            ClientEvent::ReturnCommitted => Ok(()),
                            _ => Err(UNAVAILABLE),
                        };
                    }
                    Packet::Request(_) => return Err(UNAVAILABLE),
                }
            } else {
                std::thread::sleep(Duration::from_millis(3));
            }
        }
        Err("Мастер не подтвердил возврат управления. Обновление не подтверждено.")
    }

    fn shutdown_packet(
        &mut self,
        raw: &[u8],
        channel: bool,
    ) -> Result<Option<Packet>, &'static str> {
        if protocol::channel::Packet::is_channel(raw) {
            match protocol::channel::Packet::decode(raw).map_err(|_| UNAVAILABLE)? {
                protocol::channel::Packet::Return(packet) if channel => Ok(Some(packet)),
                protocol::channel::Packet::Message(frame) => {
                    self.channel
                        .as_mut()
                        .ok_or(UNAVAILABLE)?
                        .client
                        .receive(frame)
                        .map_err(|_| UNAVAILABLE)?;
                    Ok(None)
                }
                _ => Err(UNAVAILABLE),
            }
        } else {
            let packet = Packet::decode(raw).map_err(|_| UNAVAILABLE)?;
            if channel {
                match packet {
                    Packet::Status(status) => match self.client.accept_status(status) {
                        Ok(()) | Err(protocol::Rejection::Replayed) => Ok(None),
                        Err(_) => Err(UNAVAILABLE),
                    },
                    _ => Err(UNAVAILABLE),
                }
            } else {
                Ok(Some(packet))
            }
        }
    }
}

pub(super) fn initialize(hwnd: Handle) {
    if TRIED.replace(true) {
        return;
    }
    let connection = match ClientConnection::from_environment() {
        Ok(Some(connection)) => connection,
        Ok(None) => return,
        Err(_) => {
            FAILED.set(true);
            return;
        }
    };
    let client = match ClientState::new(connection.identity()) {
        Ok(client) => client,
        Err(_) => {
            FAILED.set(true);
            return;
        }
    };
    let ci = APP.with(|slot| slot.borrow().as_ref().is_some_and(|app| app.ci));
    let channel = connection.channel_capability().and_then(|identity| {
        updates::saved_policy(ci)
            .ok()
            .and_then(|policy| Channel::new(identity, policy).ok())
    });
    let bridge = Bridge {
        hwnd,
        connection,
        client,
        serial: 0,
        sent: 0,
        pending: None,
        closing: None,
        deadline: Some(Instant::now() + TIMEOUT),
        failed: false,
        hello: false,
        channel,
        outbox: VecDeque::new(),
    };
    BRIDGE.with(|slot| slot.replace(Some(bridge)));
    if unsafe { SetTimer(hwnd, TIMER, 40, 0) } == 0 {
        BRIDGE.with(|slot| {
            if let Some(bridge) = slot.borrow_mut().as_mut() {
                bridge.fail(&mut Vec::new());
            }
        });
        FAILED.set(true);
    }
}

pub(super) fn state() -> crate::updates::OwnerState {
    BRIDGE.with(|slot| match slot.try_borrow() {
        Ok(slot) => slot.as_ref().map_or_else(
            || {
                if FAILED.get() {
                    crate::updates::OwnerState::Unavailable
                } else {
                    crate::updates::OwnerState::Absent
                }
            },
            Bridge::state,
        ),
        Err(_) => crate::updates::OwnerState::Busy,
    })
}

pub(super) fn request(hwnd: Handle, active: crate::updates::Activity) {
    let Some(request) = updates::take_owner_request() else {
        return;
    };
    if !updates::owner_request_current(request) {
        return;
    }
    if request.action.is_channel() {
        let mut effects = Vec::new();
        BRIDGE.with(|slot| {
            let mut slot = slot.borrow_mut();
            let result = if active == crate::updates::Activity::Busy
                && request.action != updates::OwnerAction::CancelChannel
            {
                Err(crate::updates::Reason::Busy.message())
            } else {
                slot.as_mut().ok_or(UNAVAILABLE).and_then(|bridge| {
                    let result = bridge.start_channel(request);
                    if result == Err(UNAVAILABLE) {
                        bridge.fail(&mut effects);
                    }
                    result
                })
            };
            if let Err(reason) = result {
                effects.push(Effect::Finish(request, reason));
            }
        });
        dispatch(hwnd, effects);
        return;
    }
    // A queued click may arrive after App/owner activity has changed. This is
    // a normal refusal, not a broken transport or a reason to discard a live
    // connection. No protocol request counter advances on this branch.
    let blocked = if active == crate::updates::Activity::Busy {
        Some(crate::updates::Reason::Busy.message())
    } else {
        match state() {
            crate::updates::OwnerState::Attached { prepared }
                if request.action == updates::OwnerAction::ShowManager || prepared =>
            {
                None
            }
            crate::updates::OwnerState::Attached { .. } => {
                Some("Связанный мастер ещё не подготовил проверенное обновление.")
            }
            crate::updates::OwnerState::Busy => Some(crate::updates::Reason::Busy.message()),
            crate::updates::OwnerState::Absent => {
                Some(crate::updates::Reason::OwnerAbsent.message())
            }
            crate::updates::OwnerState::Unavailable => Some(UNAVAILABLE),
        }
    };
    if let Some(reason) = blocked {
        updates::finish_owner_request(request, reason);
        return;
    }
    let owner_pid = BRIDGE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|bridge| bridge.client.identity().owner_pid)
    });
    if request.action == updates::OwnerAction::ShowManager
        && let Some(owner_pid) = owner_pid
    {
        // User action grants foreground permission only to the retained owner.
        // Showing and acknowledging that window remain the owner's work.
        unsafe { AllowSetForegroundWindow(owner_pid) };
    }
    let mut effects = Vec::new();
    BRIDGE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(bridge) = slot.as_mut() {
            if bridge.start(request, activity(active)).is_err() {
                bridge.fail(&mut effects);
                effects.push(Effect::Finish(request, UNAVAILABLE));
            }
        } else {
            effects.push(Effect::Finish(request, UNAVAILABLE));
        }
    });
    dispatch(hwnd, effects);
}

pub(super) fn poll(hwnd: Handle, active: crate::updates::Activity) {
    let page = BRIDGE.with(|slot| {
        slot.try_borrow().ok().and_then(|slot| {
            let bridge = slot.as_ref()?;
            bridge.pending.map(|page| page.request).or_else(|| {
                bridge
                    .channel
                    .as_ref()?
                    .page
                    .filter(|page| page.action.is_restart())
            })
        })
    });
    let stale = page.is_some_and(|page| !updates::owner_request_current(page));
    let mut effects = Vec::new();
    BRIDGE.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(bridge) = slot.as_mut()
            && bridge.poll(stale, activity(active), &mut effects).is_err()
        {
            bridge.fail(&mut effects);
        }
    });
    dispatch(hwnd, effects);
}

fn dispatch(hwnd: Handle, effects: Vec<Effect>) {
    for effect in effects {
        match effect {
            Effect::UpdateNotice(message) => {
                APP.with(|slot| {
                    if let Ok(mut slot) = slot.try_borrow_mut()
                        && let Some(app) = slot.as_mut()
                    {
                        let busy = notice_bridge::performing(app);
                        let event = message.map(|message| {
                            pianino_neon::notifications::Event::new(
                                pianino_neon::notifications::Category::Updates,
                                "Обновления Pianino",
                                message,
                            )
                        });
                        app.notifications.set_update(hwnd, event, busy);
                    }
                });
            }
            Effect::Finish(request, message) => updates::finish_owner_request(request, message),
            Effect::Close(page) => {
                let idle = APP.with(|slot| {
                    slot.try_borrow().ok().is_some_and(|slot| {
                        slot.as_ref().is_some_and(|app| {
                            updates_activity(hwnd, app) == crate::updates::Activity::Idle
                        })
                    })
                });
                if !idle || !updates::owner_request_current(page.request) {
                    cancel_close(hwnd);
                    continue;
                }
                let posted = BRIDGE.with(|slot| {
                    let mut slot = slot.borrow_mut();
                    let Some(closing) = slot.as_mut().and_then(|bridge| bridge.closing.as_mut())
                    else {
                        return false;
                    };
                    if closing.page.request != page.request {
                        return false;
                    }
                    closing.posted = true;
                    true
                });
                if posted {
                    // These calls may synchronously re-enter the main window.
                    // Neither the bridge nor APP is borrowed across them.
                    updates::close_all();
                    if unsafe { PostMessageW(hwnd, 0x10, 0, 0) } == 0 {
                        cancel_close(hwnd);
                    }
                }
            }
        }
    }
}

pub(super) fn policy_saved(policy: protocol::channel::PersistedPolicy) {
    PENDING_POLICY.set(Some(policy));
}

pub(super) fn channel_view() -> ChannelView {
    BRIDGE.with(|slot| {
        slot.try_borrow()
            .ok()
            .and_then(|slot| slot.as_ref().map(Bridge::channel_view))
            .unwrap_or_default()
    })
}

pub(super) fn channel_metric(key: usize) -> isize {
    channel::metric(key)
}

fn cancel_close(hwnd: Handle) {
    let mut effects = Vec::new();
    BRIDGE.with(|slot| {
        if let Some(bridge) = slot.borrow_mut().as_mut()
            && let Some(page) = bridge.closing.as_ref().map(|closing| closing.page)
            && bridge.cancel(page).is_err()
        {
            bridge.fail(&mut effects);
        }
    });
    dispatch(hwnd, effects);
}

pub(super) fn closing() -> bool {
    BRIDGE.with(|slot| {
        slot.try_borrow().ok().is_some_and(|slot| {
            slot.as_ref().is_some_and(|bridge| {
                bridge
                    .closing
                    .as_ref()
                    .is_some_and(|closing| closing.posted)
            })
        })
    })
}

pub(super) fn close_result(hwnd: Handle, accepted: bool) {
    if !closing() {
        return;
    }
    if !accepted {
        cancel_close(hwnd);
    } else {
        BRIDGE.with(|slot| {
            if let Some(closing) = slot
                .borrow_mut()
                .as_mut()
                .and_then(|bridge| bridge.closing.as_mut())
            {
                closing.accepted = true;
            }
        });
    }
}

pub(super) fn destroyed() {
    BRIDGE.with(|slot| {
        if let Some(closing) = slot
            .borrow_mut()
            .as_mut()
            .and_then(|bridge| bridge.closing.as_mut())
        {
            closing.window = if closing.posted && closing.accepted {
                WindowEnd::DestroyedAfterAcceptedClose
            } else {
                WindowEnd::UnexpectedDestroy
            };
        }
    });
}

/// Called only on the explicit normal-loop path after persistence cleanup and
/// APP drop. Queueing Commit is insufficient: wait for its exact reply before
/// cancelling/joining the I/O worker and returning from the process.
pub(super) fn finish_after_shutdown() -> Result<(), String> {
    let Some(mut bridge) = BRIDGE.with(|slot| slot.borrow_mut().take()) else {
        return Ok(());
    };
    unsafe { KillTimer(bridge.hwnd, TIMER) };
    let app_dropped = APP.with(|slot| slot.try_borrow().ok().is_some_and(|slot| slot.is_none()));
    let result = bridge.final_commit(app_dropped);
    let joined = bridge.connection.shutdown();
    if result.is_err() || joined.is_err() {
        CLOSED_FAILURE.set(true);
        return Err(result
            .err()
            .unwrap_or("Не удалось завершить канал связанного мастера.")
            .into());
    }
    Ok(())
}

/// Error/startup/unconditional Drop cleanup never generates Commit.
pub(super) fn abort() {
    if let Some(mut bridge) = BRIDGE.with(|slot| slot.borrow_mut().take()) {
        unsafe { KillTimer(bridge.hwnd, TIMER) };
        bridge.client.disconnect();
        let _ = bridge.connection.shutdown();
    }
}

pub(super) fn closed_failure() -> bool {
    CLOSED_FAILURE.get()
}

pub(super) fn metric(key: usize) -> isize {
    BRIDGE.with(|slot| {
        let Ok(slot) = slot.try_borrow() else {
            return -1;
        };
        let Some(bridge) = slot.as_ref() else {
            return if key == 0 {
                isize::from(FAILED.get()) * 2
            } else {
                -1
            };
        };
        let identity = bridge.client.identity();
        match key {
            0 => {
                if bridge.failed {
                    2
                } else {
                    1
                }
            }
            1 => phase_metric(bridge.client.phase()),
            2 => identity.owner_pid as isize,
            3 => identity.supervisor_pid as isize,
            4 => identity.studio_pid as isize,
            5 => isize::from(bridge.hello),
            6 => isize::from(bridge.client.offer().is_some()),
            7 => isize::from(bridge.pending.is_some()),
            8 => isize::from(bridge.closing.is_some()),
            9 => isize::from(
                bridge
                    .closing
                    .as_ref()
                    .is_some_and(|closing| closing.accepted),
            ),
            10 => {
                isize::from(bridge.closing.as_ref().is_some_and(|closing| {
                    closing.window == WindowEnd::DestroyedAfterAcceptedClose
                }))
            }
            11 => bridge.sent as isize,
            _ => -1,
        }
    })
}

fn phase_metric(phase: ClientPhase) -> isize {
    match phase {
        ClientPhase::Connecting => 0,
        ClientPhase::Attached => 1,
        ClientPhase::ShowPending => 2,
        ClientPhase::BeginPending => 3,
        ClientPhase::Armed => 4,
        ClientPhase::Closing => 5,
        ClientPhase::CancelPending => 6,
        ClientPhase::CommitPending => 7,
        ClientPhase::Committed => 8,
        ClientPhase::Unavailable => 9,
    }
}
