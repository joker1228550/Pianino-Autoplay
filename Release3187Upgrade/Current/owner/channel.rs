//! One negotiated channel on an already validated, retained Studio launch.
//! Network/disk work has an owned cancellable thread; return consent delegates
//! to a separate original Owner whose counters survive cancelled attempts.
use super::protocol;
use crate::{
    setup::{store, update_channel as backend},
    update_owner::channel::{
        self as wire, Message, MessageFrame, OfferRef, Policy, Refusal, Trigger,
    },
};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread::JoinHandle,
};

enum ResultValue {
    NoUpdate,
    Disabled,
    Unconfigured,
    Available(backend::Observed),
    Staged(backend::Prepared),
}
struct Work {
    request: MessageFrame,
    reference: Option<OfferRef>,
    cancel: Arc<AtomicBool>,
    thread: JoinHandle<io::Result<ResultValue>>,
    progress: Arc<backend::Progress>,
    progress_bucket: Option<u64>,
}
struct Offer {
    reference: OfferRef,
    operation: protocol::RequestId,
    observed: Option<backend::Observed>,
    prepared: Option<backend::Prepared>,
}
struct Returning {
    owner: protocol::Owner,
    offer: protocol::PreparedOffer,
    request: protocol::RequestId,
    active: bool,
}

pub(super) struct Service {
    context: backend::Context,
    events: Sender<store::Event>,
    identity: Option<protocol::LaunchIdentity>,
    hello: bool,
    last_request: u64,
    work: Option<Work>,
    offer: Option<Offer>,
    returning: Option<Returning>,
    keep_staged: bool,
}

fn bad() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

impl Service {
    pub(super) fn new(context: backend::Context, events: Sender<store::Event>) -> Self {
        Self {
            context,
            events,
            identity: None,
            hello: false,
            last_request: 0,
            work: None,
            offer: None,
            returning: None,
            keep_staged: false,
        }
    }

    pub(super) fn bootstrap(&mut self, identity: protocol::LaunchIdentity) -> io::Result<()> {
        if self.identity.replace(identity).is_some() {
            return Err(bad());
        }
        Ok(())
    }

    fn reply(request: MessageFrame, message: Message) -> io::Result<[u8; protocol::FRAME_LEN]> {
        wire::Packet::Message(MessageFrame { message, ..request })
            .encode()
            .map_err(|_| bad())
    }

    fn stop_work(&mut self) -> io::Result<()> {
        if let Some(work) = self.work.take() {
            work.cancel.store(true, Ordering::Release);
            if let Ok(Ok(ResultValue::Staged(prepared))) = work.thread.join() {
                backend::discard(&prepared)?;
            }
        }
        Ok(())
    }

    fn clear_offer(&mut self) -> io::Result<()> {
        if let Some(offer) = self.offer.take()
            && let Some(prepared) = offer.prepared
        {
            backend::discard(&prepared)?;
        }
        self.returning = None;
        Ok(())
    }

    pub(super) fn abort(&mut self) {
        let _ = self.stop_work();
        let _ = self.clear_offer();
        self.hello = false;
    }

    pub(super) fn peer_closed(&mut self) -> io::Result<()> {
        self.stop_work()?;
        if let Some(returning) = &mut self.returning {
            returning.owner.peer_closed().map_err(|_| bad())?;
        }
        Ok(())
    }

    pub(super) fn receive(&mut self, raw: &[u8]) -> io::Result<Vec<[u8; protocol::FRAME_LEN]>> {
        match wire::Packet::decode(raw).map_err(|_| bad())? {
            wire::Packet::Return(packet) => self.return_frame(packet),
            wire::Packet::Message(request) => {
                if Some(request.identity) != self.identity
                    || !request.message.is_request()
                    || request.id.get() <= self.last_request
                {
                    return Err(bad());
                }
                self.last_request = request.id.get();
                if matches!(request.message, Message::Hello) {
                    if self.hello {
                        return Err(bad());
                    }
                    self.hello = true;
                    return Ok(vec![Self::reply(
                        request,
                        Message::HelloAck {
                            configured: backend::configured(),
                        },
                    )?]);
                }
                if !self.hello {
                    return Err(bad());
                }
                let policy = self.context.policy()?;
                let claimed = match request.message {
                    Message::Sync { policy }
                    | Message::Check { policy, .. }
                    | Message::Fetch { policy, .. } => Some(policy),
                    _ => None,
                };
                if policy.epoch() != request.epoch || claimed.is_some_and(|p| p != policy.policy())
                {
                    self.stop_work()?;
                    self.clear_offer()?;
                    return Ok(vec![Self::reply(
                        request,
                        Message::Rejected(Refusal::StalePolicy),
                    )?]);
                }
                match request.message {
                    Message::Sync { .. } => {
                        self.stop_work()?;
                        self.clear_offer()?;
                        Ok(vec![Self::reply(request, Message::Synced)?])
                    }
                    Message::Cancel { request: target } => {
                        if let Some(returning) = &mut self.returning
                            && returning.request == target
                        {
                            if !matches!(returning.owner.phase(), protocol::OwnerPhase::Attached) {
                                return Ok(vec![Self::reply(
                                    request,
                                    Message::Rejected(Refusal::Busy),
                                )?]);
                            }
                            returning.active = false;
                            return Ok(vec![Self::reply(request, Message::Cancelled)?]);
                        }
                        if self.work.as_ref().is_some_and(|w| w.request.id == target)
                            || self.offer.as_ref().is_some_and(|o| o.operation == target)
                        {
                            self.stop_work()?;
                            self.clear_offer()?;
                            Ok(vec![Self::reply(request, Message::Cancelled)?])
                        } else {
                            Ok(vec![Self::reply(
                                request,
                                Message::Rejected(Refusal::StaleOffer),
                            )?])
                        }
                    }
                    Message::Check { policy, trigger } => {
                        if self.work.is_some()
                            || self.offer.as_ref().is_some_and(|o| o.prepared.is_some())
                            || self.returning.as_ref().is_some_and(|r| r.active)
                        {
                            return Ok(vec![Self::reply(
                                request,
                                Message::Rejected(Refusal::Busy),
                            )?]);
                        }
                        self.clear_offer()?;
                        let context = self.context.clone();
                        let events = self.events.clone();
                        let cancel = Arc::new(AtomicBool::new(false));
                        let worker_cancel = cancel.clone();
                        let progress = Arc::new(backend::Progress::default());
                        let worker_progress = progress.clone();
                        let thread = std::thread::Builder::new()
                            .name("pianino-channel-check".into())
                            .spawn(move || {
                                let result = backend::check(
                                    &context,
                                    request.epoch,
                                    trigger,
                                    &events,
                                    &worker_cancel,
                                )?;
                                match result {
                                    backend::Check::Disabled => Ok(ResultValue::Disabled),
                                    backend::Check::Unconfigured => Ok(ResultValue::Unconfigured),
                                    backend::Check::NoUpdate => Ok(ResultValue::NoUpdate),
                                    backend::Check::Available(observed)
                                        if trigger == Trigger::Automatic
                                            && policy == Policy::Automatic =>
                                    {
                                        backend::acquire(
                                            &context,
                                            observed,
                                            true,
                                            &events,
                                            &worker_cancel,
                                            &worker_progress,
                                        )
                                        .map(ResultValue::Staged)
                                    }
                                    backend::Check::Available(observed) => {
                                        Ok(ResultValue::Available(observed))
                                    }
                                }
                            })?;
                        self.work = Some(Work {
                            request,
                            reference: None,
                            cancel,
                            thread,
                            progress,
                            progress_bucket: None,
                        });
                        Ok(vec![])
                    }
                    Message::Fetch { offer, .. } => {
                        if self.work.is_some() || self.returning.as_ref().is_some_and(|r| r.active)
                        {
                            return Ok(vec![Self::reply(
                                request,
                                Message::Rejected(Refusal::Busy),
                            )?]);
                        }
                        if self
                            .offer
                            .as_ref()
                            .is_none_or(|o| o.reference != offer || o.observed.is_none())
                        {
                            return Ok(vec![Self::reply(
                                request,
                                Message::Rejected(Refusal::StaleOffer),
                            )?]);
                        }
                        let observed = self.offer.as_mut().unwrap().observed.take().unwrap();
                        let context = self.context.clone();
                        let events = self.events.clone();
                        let cancel = Arc::new(AtomicBool::new(false));
                        let worker_cancel = cancel.clone();
                        let progress = Arc::new(backend::Progress::default());
                        let worker_progress = progress.clone();
                        let thread = std::thread::Builder::new()
                            .name("pianino-channel-fetch".into())
                            .spawn(move || {
                                backend::acquire(
                                    &context,
                                    observed,
                                    false,
                                    &events,
                                    &worker_cancel,
                                    &worker_progress,
                                )
                                .map(ResultValue::Staged)
                            })?;
                        self.work = Some(Work {
                            request,
                            reference: Some(offer),
                            cancel,
                            thread,
                            progress,
                            progress_bucket: None,
                        });
                        Ok(vec![])
                    }
                    Message::PrepareReturn { offer } => {
                        if self.work.is_some()
                            || self
                                .offer
                                .as_ref()
                                .is_none_or(|o| o.reference != offer || o.prepared.is_none())
                        {
                            return Ok(vec![Self::reply(
                                request,
                                Message::Rejected(Refusal::StaleOffer),
                            )?]);
                        }
                        let prepared = self.offer.as_ref().unwrap().prepared.as_ref().unwrap();
                        if prepared.epoch() != request.epoch || prepared.validate().is_err() {
                            self.clear_offer()?;
                            return Ok(vec![Self::reply(
                                request,
                                Message::Rejected(Refusal::StaleOffer),
                            )?]);
                        }
                        let verified = prepared.identity()?;
                        let value = protocol::PreparedOffer {
                            id: offer.id,
                            package: verified.package,
                            sequence: verified.sequence,
                        };
                        let initial = self.returning.is_none();
                        if let Some(returning) = &mut self.returning {
                            if returning.offer != value
                                || !matches!(
                                    returning.owner.phase(),
                                    protocol::OwnerPhase::Attached
                                )
                            {
                                return Ok(vec![Self::reply(
                                    request,
                                    Message::Rejected(Refusal::Busy),
                                )?]);
                            }
                            returning.request = request.id;
                            returning.active = true;
                        } else {
                            self.returning = Some(Returning {
                                owner: protocol::Owner::new(request.identity, Some(value))
                                    .map_err(|_| bad())?,
                                offer: value,
                                request: request.id,
                                active: true,
                            });
                        }
                        let mut replies = vec![Self::reply(request, Message::ReturnReady(value))?];
                        if initial {
                            let status = self.returning.as_ref().unwrap().owner.status();
                            replies.push(
                                wire::Packet::Return(protocol::Packet::Status(status))
                                    .encode()
                                    .map_err(|_| bad())?,
                            );
                        }
                        Ok(replies)
                    }
                    _ => Err(bad()),
                }
            }
        }
    }

    fn return_frame(
        &mut self,
        packet: protocol::Packet,
    ) -> io::Result<Vec<[u8; protocol::FRAME_LEN]>> {
        if !self.hello {
            return Err(bad());
        }
        let protocol::Packet::Request(request) = packet else {
            return Err(bad());
        };
        if Some(request.identity) != self.identity
            || matches!(request.request, protocol::Request::ShowManager)
        {
            return Err(bad());
        }
        let prepared = self
            .offer
            .as_ref()
            .and_then(|o| o.prepared.as_ref())
            .ok_or_else(bad)?;
        if prepared.epoch() != self.context.policy()?.epoch() {
            self.abort();
            return Err(bad());
        }
        let returning = self.returning.as_mut().ok_or_else(bad)?;
        if !returning.active {
            return Err(bad());
        }
        let reply = match returning.owner.receive(request) {
            Ok(protocol::Dispatch::Reply(reply)) => reply,
            Ok(protocol::Dispatch::Show(_)) => return Err(bad()),
            Err(reason) => protocol::ReplyFrame {
                identity: request.identity,
                id: request.id,
                reply: protocol::Reply::Rejected(reason),
            },
        };
        if matches!(reply.reply, protocol::Reply::ReturnCancelled(_)) {
            returning.active = false;
        }
        let status = returning.owner.status();
        Ok(vec![
            wire::Packet::Return(protocol::Packet::Reply(reply))
                .encode()
                .map_err(|_| bad())?,
            wire::Packet::Return(protocol::Packet::Status(status))
                .encode()
                .map_err(|_| bad())?,
        ])
    }

    pub(super) fn poll(&mut self) -> io::Result<Vec<[u8; protocol::FRAME_LEN]>> {
        let Some(active) = self.work.as_mut() else {
            return Ok(vec![]);
        };
        if !active.thread.is_finished() {
            if let Some((received, total)) = active.progress.snapshot()? {
                // At most 21 actual observations per operation. Coalesce
                // intermediate chunks without manufacturing byte counts.
                let bucket = received * 20 / total;
                if active.progress_bucket != Some(bucket) {
                    active.progress_bucket = Some(bucket);
                    return Ok(vec![Self::reply(
                        active.request,
                        Message::Progress { received, total },
                    )?]);
                }
            }
            return Ok(vec![]);
        }
        let work = self.work.take().unwrap();
        let result = work
            .thread
            .join()
            .map_err(|_| io::Error::other("Получатель канала завершился с ошибкой."))?;
        let fresh = self
            .context
            .policy()
            .is_ok_and(|p| p.epoch() == work.request.epoch)
            && !work.cancel.load(Ordering::Acquire);
        if !fresh {
            if let Ok(ResultValue::Staged(prepared)) = result {
                backend::discard(&prepared)?;
            }
            self.clear_offer()?;
            return Ok(vec![Self::reply(
                work.request,
                Message::Rejected(Refusal::StalePolicy),
            )?]);
        }
        let message = match result {
            Ok(ResultValue::Disabled) => Message::Rejected(Refusal::Disabled),
            Ok(ResultValue::Unconfigured) => Message::Rejected(Refusal::Unconfigured),
            Ok(ResultValue::NoUpdate) => Message::NoUpdate,
            Ok(ResultValue::Available(observed)) => {
                if observed.epoch() != work.request.epoch {
                    return Err(bad());
                }
                let reference = OfferRef::new(
                    protocol::OfferId::new(store::nonce()?).map_err(|_| bad())?,
                    observed.identity()?,
                )
                .map_err(|_| bad())?;
                self.offer = Some(Offer {
                    reference,
                    operation: work.request.id,
                    observed: Some(observed),
                    prepared: None,
                });
                Message::Available(reference)
            }
            Ok(ResultValue::Staged(prepared)) => {
                if prepared.epoch() != work.request.epoch {
                    backend::discard(&prepared)?;
                    return Err(bad());
                }
                let verified = prepared.identity()?;
                let reference = match work.reference {
                    Some(reference)
                        if reference.sequence == verified.sequence
                            && reference.build == verified.build
                            && reference.length == verified.length =>
                    {
                        reference
                    }
                    Some(_) => {
                        backend::discard(&prepared)?;
                        return Err(bad());
                    }
                    None => OfferRef::new(
                        protocol::OfferId::new(store::nonce()?).map_err(|_| bad())?,
                        verified,
                    )
                    .map_err(|_| bad())?,
                };
                self.offer = Some(Offer {
                    reference,
                    operation: work.request.id,
                    observed: None,
                    prepared: Some(prepared),
                });
                Message::Staged(reference)
            }
            Err(error) => {
                // Fetch consumed its exact Observed. A failed acquisition
                // requires a new metadata observation before another Fetch.
                self.clear_offer()?;
                let text: String = error.to_string().chars().take(240).collect();
                let _ = self.events.send(store::Event::Text(format!(
                    "Проверка обновления не завершена: {text}"
                )));
                Message::Rejected(Refusal::Unavailable)
            }
        };
        Ok(vec![Self::reply(work.request, message)?])
    }

    pub(super) fn prepared_offer(&self) -> Option<protocol::PreparedOffer> {
        self.returning
            .as_ref()
            .filter(|r| matches!(r.owner.phase(), protocol::OwnerPhase::AwaitingExit(_)))
            .map(|r| r.offer)
    }

    pub(super) fn finish(
        &mut self,
        observed: Option<protocol::Completion>,
        clean: bool,
    ) -> io::Result<Option<(protocol::ApplyPermit, backend::Prepared)>> {
        self.stop_work()?;
        if self.prepared_offer().is_none() {
            // A normal accepted close keeps a completed automatic stage for
            // the next launch. Crashes/cancelled waits never reach this point.
            self.keep_staged = clean;
            return Ok(None);
        }
        let prepared = self
            .offer
            .as_ref()
            .and_then(|o| o.prepared.as_ref())
            .ok_or_else(bad)?;
        prepared.validate()?;
        let permit = self
            .returning
            .as_mut()
            .unwrap()
            .owner
            .finish(observed.ok_or_else(bad)?)
            .map_err(|_| bad())?;
        let prepared = self.offer.as_mut().unwrap().prepared.take().unwrap();
        Ok(Some((permit, prepared)))
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.stop_work();
        if !self.keep_staged {
            let _ = self.clear_offer();
        }
    }
}
