//! Pure scheduler and reply binding for an already validated inherited channel.
//! No request is automatic until the exact owner has acknowledged Hello.
use super::{
    Message, MessageFrame, OfferRef, PersistedPolicy, Policy, PolicyEpoch, Refusal, Trigger,
};
use crate::update_owner::{LaunchIdentity, PreparedOffer, RequestId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientError {
    Invalid,
    Foreign,
    Replay,
    Stale,
    Busy,
    Unconfigured,
    Unavailable,
    Exhausted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfferState {
    Available(OfferRef),
    Staged { offer: OfferRef, automatic: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientEvent {
    Ignored,
    Negotiated {
        configured: bool,
    },
    Synced,
    NoUpdate,
    Available(OfferRef),
    Staged {
        offer: OfferRef,
        automatic: bool,
    },
    Cancelled,
    Progress {
        received: u64,
        total: u64,
    },
    Refused(Refusal),
    ReturnReady(PreparedOffer),
    /// A retired PrepareReturn may already have emitted its initial Status.
    /// Retain only its dormant protocol client; this never permits BeginReturn.
    DormantReturnReady(PreparedOffer),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Hello,
    Sync,
    Check(Trigger),
    Fetch,
    PrepareReturn(OfferRef),
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pending {
    frame: MessageFrame,
    kind: Kind,
    progress: Option<(u64, u64)>,
}

pub struct Client {
    identity: LaunchIdentity,
    policy: PersistedPolicy,
    configured: Option<bool>,
    alive: bool,
    serial: u64,
    retired: u64,
    automatic_due: bool,
    pending: Option<Pending>,
    operation: Option<RequestId>,
    offer: Option<OfferState>,
    returning: Option<PreparedOffer>,
    return_request: Option<RequestId>,
    retired_return: Option<(RequestId, PolicyEpoch, OfferRef)>,
}

impl Client {
    /// The native adapter must first validate the launch-bound inherited
    /// capability. Construction alone never marks this client negotiated.
    pub fn new(identity: LaunchIdentity, policy: PersistedPolicy) -> Result<Self, ClientError> {
        identity.validate().map_err(|_| ClientError::Invalid)?;
        Ok(Self {
            identity,
            policy,
            configured: None,
            alive: true,
            serial: 0,
            retired: 0,
            automatic_due: policy.policy() != Policy::Off,
            pending: None,
            operation: None,
            offer: None,
            returning: None,
            return_request: None,
            retired_return: None,
        })
    }

    pub const fn configured(&self) -> Option<bool> {
        self.configured
    }

    pub const fn policy(&self) -> PersistedPolicy {
        self.policy
    }

    pub const fn offer(&self) -> Option<OfferState> {
        self.offer
    }

    pub const fn busy(&self) -> bool {
        self.pending.is_some() || self.returning.is_some()
    }

    pub const fn return_active(&self) -> bool {
        self.returning.is_some()
    }

    pub const fn pending_id(&self) -> Option<RequestId> {
        match self.pending {
            Some(pending) => Some(pending.frame.id),
            None => None,
        }
    }

    /// Read-only observation of actual scheduler state for native diagnostics.
    pub const fn pending_kind(&self) -> u8 {
        match self.pending {
            None => 0,
            Some(Pending {
                kind: Kind::Hello, ..
            }) => 1,
            Some(Pending {
                kind: Kind::Sync, ..
            }) => 2,
            Some(Pending {
                kind: Kind::Check(Trigger::Automatic),
                ..
            }) => 3,
            Some(Pending {
                kind: Kind::Check(Trigger::Manual),
                ..
            }) => 4,
            Some(Pending {
                kind: Kind::Fetch, ..
            }) => 5,
            Some(Pending {
                kind: Kind::PrepareReturn(_),
                ..
            }) => 6,
            Some(Pending {
                kind: Kind::Cancel, ..
            }) => 7,
        }
    }

    pub fn can_cancel(&self) -> bool {
        self.alive
            && self.returning.is_none()
            && match self.pending {
                Some(Pending {
                    kind: Kind::Check(_) | Kind::Fetch | Kind::PrepareReturn(_),
                    ..
                }) => true,
                Some(_) => false,
                None => matches!(self.offer, Some(OfferState::Staged { .. })),
            }
    }

    pub fn disconnect(&mut self) {
        self.alive = false;
        self.configured = None;
        self.pending = None;
        self.returning = None;
        self.return_request = None;
        self.retired_return = None;
        self.offer = None;
        self.automatic_due = false;
    }

    fn queue(&mut self, message: Message, kind: Kind) -> Result<MessageFrame, ClientError> {
        if !self.alive {
            return Err(ClientError::Unavailable);
        }
        if self.busy() {
            return Err(ClientError::Busy);
        }
        let serial = self.serial.checked_add(1).ok_or(ClientError::Exhausted)?;
        let id = RequestId::new(serial).map_err(|_| ClientError::Exhausted)?;
        let frame = MessageFrame {
            identity: self.identity,
            id,
            epoch: self.policy.epoch(),
            message,
        };
        self.serial = serial;
        self.pending = Some(Pending {
            frame,
            kind,
            progress: None,
        });
        Ok(frame)
    }

    fn ready(&self) -> Result<(), ClientError> {
        if !self.alive {
            Err(ClientError::Unavailable)
        } else if self.configured != Some(true) {
            Err(ClientError::Unconfigured)
        } else if self.busy() || matches!(self.offer, Some(OfferState::Staged { .. })) {
            Err(ClientError::Busy)
        } else {
            Ok(())
        }
    }

    pub fn hello(&mut self) -> Result<MessageFrame, ClientError> {
        if self.configured.is_some() {
            return Err(ClientError::Invalid);
        }
        self.queue(Message::Hello, Kind::Hello)
    }

    /// Apply calls this only after the preference CAS succeeds. A newer saved
    /// revision retires every old metadata/download reply before synchronizing.
    pub fn set_policy(
        &mut self,
        policy: PersistedPolicy,
    ) -> Result<Option<MessageFrame>, ClientError> {
        if policy == self.policy {
            return Ok(None);
        }
        if !self.alive {
            return Err(ClientError::Unavailable);
        }
        if self.returning.is_some() {
            return Err(ClientError::Busy);
        }
        if policy.epoch() <= self.policy.epoch() {
            return Err(ClientError::Stale);
        }
        if let Some(old) = self.pending.take() {
            self.retire_return(old);
            self.retired = self.retired.max(old.frame.id.get());
        }
        self.policy = policy;
        self.offer = None;
        self.operation = None;
        self.automatic_due = policy.policy() != Policy::Off;
        match self.configured {
            None => self.hello().map(Some),
            Some(false) => Ok(None),
            Some(true) => self
                .queue(
                    Message::Sync {
                        policy: policy.policy(),
                    },
                    Kind::Sync,
                )
                .map(Some),
        }
    }

    /// At most one automatic operation per accepted saved revision and launch.
    /// Busy application work postpones it; Off creates no automatic request.
    pub fn automatic(&mut self, idle: bool) -> Result<Option<MessageFrame>, ClientError> {
        if !self.alive
            || !idle
            || !self.automatic_due
            || self.policy.policy() == Policy::Off
            || self.configured != Some(true)
            || self.busy()
            || self.offer.is_some()
        {
            return Ok(None);
        }
        let frame = self.check(Trigger::Automatic)?;
        self.automatic_due = false;
        Ok(Some(frame))
    }

    pub fn check(&mut self, trigger: Trigger) -> Result<MessageFrame, ClientError> {
        self.ready()?;
        if trigger == Trigger::Automatic && self.policy.policy() == Policy::Off {
            return Err(ClientError::Invalid);
        }
        let frame = self.queue(
            Message::Check {
                policy: self.policy.policy(),
                trigger,
            },
            Kind::Check(trigger),
        )?;
        self.operation = Some(frame.id);
        self.offer = None;
        self.automatic_due = false;
        Ok(frame)
    }

    pub fn fetch(&mut self, offer: OfferRef) -> Result<MessageFrame, ClientError> {
        self.ready()?;
        if self.offer != Some(OfferState::Available(offer)) {
            return Err(ClientError::Stale);
        }
        let frame = self.queue(
            Message::Fetch {
                policy: self.policy.policy(),
                offer,
            },
            Kind::Fetch,
        )?;
        self.operation = Some(frame.id);
        Ok(frame)
    }

    pub fn prepare_return(&mut self, offer: OfferRef) -> Result<MessageFrame, ClientError> {
        if !self.alive || self.configured != Some(true) {
            return Err(ClientError::Unavailable);
        }
        if !matches!(self.offer, Some(OfferState::Staged { offer: current, .. }) if current == offer)
        {
            return Err(ClientError::Stale);
        }
        self.queue(Message::PrepareReturn { offer }, Kind::PrepareReturn(offer))
    }

    pub fn cancel(&mut self) -> Result<MessageFrame, ClientError> {
        if !self.alive || self.configured != Some(true) {
            return Err(ClientError::Unavailable);
        }
        if self.returning.is_some() {
            return Err(ClientError::Busy);
        }
        let (target, preserve) = match self.pending {
            Some(Pending {
                frame,
                kind: Kind::Check(_) | Kind::Fetch,
                ..
            }) => (frame.id, false),
            Some(Pending {
                frame,
                kind: Kind::PrepareReturn(_),
                ..
            }) => (frame.id, true),
            Some(_) => return Err(ClientError::Busy),
            None if matches!(self.offer, Some(OfferState::Staged { .. })) => {
                (self.operation.ok_or(ClientError::Invalid)?, false)
            }
            None => return Err(ClientError::Invalid),
        };
        if let Some(old) = self.pending.take() {
            self.retire_return(old);
        }
        self.retired = self.retired.max(target.get());
        if !preserve {
            self.offer = None;
            self.operation = None;
        }
        self.queue(Message::Cancel { request: target }, Kind::Cancel)
    }

    /// Called only after the separate original return state machine confirms
    /// cancellation. A return-ready reference is never itself close consent.
    pub fn return_cancelled(&mut self) {
        self.returning = None;
        self.return_request = None;
    }

    /// Before BeginReturn only: retire a late ReturnReady after its page closed.
    /// Once a ticket exists, the adapter must use the original CancelReturn.
    pub fn abandon_ready(&mut self) -> Result<MessageFrame, ClientError> {
        if self.returning.is_none() {
            return Err(ClientError::Invalid);
        }
        let request = self.return_request.ok_or(ClientError::Invalid)?;
        self.returning = None;
        self.return_request = None;
        self.queue(Message::Cancel { request }, Kind::Cancel)
    }

    pub fn receive(&mut self, frame: MessageFrame) -> Result<ClientEvent, ClientError> {
        if !self.alive {
            return Err(ClientError::Unavailable);
        }
        if frame.identity != self.identity {
            return Err(ClientError::Foreign);
        }
        if frame.message.is_request() {
            return Err(ClientError::Invalid);
        }
        if frame.id.get() <= self.retired {
            if let (Some((id, epoch, expected)), Message::ReturnReady(offer)) =
                (self.retired_return, frame.message)
                && frame.id == id
                && frame.epoch == epoch
            {
                offer
                    .validate(self.identity)
                    .map_err(|_| ClientError::Invalid)?;
                if offer.id != expected.id || offer.sequence != expected.sequence {
                    return Err(ClientError::Stale);
                }
                self.retired_return = None;
                return Ok(ClientEvent::DormantReturnReady(offer));
            }
            return Ok(ClientEvent::Ignored);
        }
        let pending = self.pending.ok_or(ClientError::Replay)?;
        if frame.id != pending.frame.id {
            return Err(ClientError::Replay);
        }
        if frame.epoch != pending.frame.epoch || frame.epoch != self.policy.epoch() {
            return Err(ClientError::Stale);
        }
        let event = match (pending.kind, frame.message) {
            (Kind::Hello, Message::HelloAck { configured }) => {
                self.configured = Some(configured);
                ClientEvent::Negotiated { configured }
            }
            (Kind::Hello, _) => return Err(ClientError::Invalid),
            (_, _) if self.configured != Some(true) => return Err(ClientError::Unconfigured),
            (Kind::Sync, Message::Synced) => ClientEvent::Synced,
            (Kind::Check(_), Message::NoUpdate) => ClientEvent::NoUpdate,
            (Kind::Check(trigger), Message::Available(offer))
                if trigger == Trigger::Manual || self.policy.policy() == Policy::NotifyOnly =>
            {
                offer.validate().map_err(|_| ClientError::Invalid)?;
                self.offer = Some(OfferState::Available(offer));
                ClientEvent::Available(offer)
            }
            (Kind::Check(Trigger::Automatic), Message::Staged(offer))
                if self.policy.policy() == Policy::Automatic =>
            {
                self.staged(offer, true)?
            }
            (Kind::Fetch, Message::Staged(offer))
                if self.offer == Some(OfferState::Available(offer)) =>
            {
                self.staged(offer, false)?
            }
            (Kind::Cancel, Message::Cancelled) => ClientEvent::Cancelled,
            (Kind::PrepareReturn(expected), Message::ReturnReady(offer)) => {
                offer
                    .validate(self.identity)
                    .map_err(|_| ClientError::Invalid)?;
                if offer.id != expected.id || offer.sequence != expected.sequence {
                    return Err(ClientError::Stale);
                }
                self.returning = Some(offer);
                self.return_request = Some(frame.id);
                ClientEvent::ReturnReady(offer)
            }
            (
                Kind::Check(Trigger::Automatic) | Kind::Fetch,
                Message::Progress { received, total },
            ) if pending.kind == Kind::Fetch || self.policy.policy() == Policy::Automatic => {
                if total == 0
                    || total > super::MAX_PACKAGE_BYTES
                    || received > total
                    || pending
                        .progress
                        .is_some_and(|(old, size)| received < old || total != size)
                {
                    return Err(ClientError::Invalid);
                }
                self.pending.as_mut().unwrap().progress = Some((received, total));
                return Ok(ClientEvent::Progress { received, total });
            }
            (_, Message::Rejected(reason)) => {
                if pending.kind == Kind::Fetch {
                    // Setup consumes its authenticated observation when fetch
                    // begins. A failed acquisition requires a fresh probe;
                    // keeping Available would advertise an unusable handle.
                    self.offer = None;
                    self.operation = None;
                }
                ClientEvent::Refused(reason)
            }
            _ => return Err(ClientError::Invalid),
        };
        self.pending = None;
        self.retired = self.retired.max(frame.id.get());
        Ok(event)
    }

    fn staged(&mut self, offer: OfferRef, automatic: bool) -> Result<ClientEvent, ClientError> {
        offer.validate().map_err(|_| ClientError::Invalid)?;
        self.offer = Some(OfferState::Staged { offer, automatic });
        Ok(ClientEvent::Staged { offer, automatic })
    }

    fn retire_return(&mut self, pending: Pending) {
        if let Kind::PrepareReturn(offer) = pending.kind {
            self.retired_return = Some((pending.frame.id, pending.frame.epoch, offer));
        }
    }
}
