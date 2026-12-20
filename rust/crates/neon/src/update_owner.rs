//! Bounded, local messages between an application and the Setup that owns it.
//!
//! This module has no I/O and supplies no publisher trust. A prepared offer is
//! supplied only after Setup's existing package verification. A return command
//! is consent, not evidence of process exit, readiness, journal cleanup or a
//! successful installation. The owner must observe those boundaries separately
//! and still use the existing installation lease and fresh-plan checks.

#[path = "update_owner/channel.rs"]
pub mod channel;
#[path = "update_owner/client.rs"]
mod client;
#[path = "update_owner/codec.rs"]
mod codec;
#[path = "update_owner/owner.rs"]
mod owner;

// Each executable consumes one half; both keep the same public protocol API.
#[allow(unused_imports)]
pub use client::{Abandonment, ClientEvent, ClientPhase, ClientState, ClosePermit};
#[allow(unused_imports)]
pub use owner::{ApplyPermit, Dispatch, Owner, OwnerPhase, ShowPermit};

/// Every message occupies exactly one frame. There are no variable strings,
/// paths, executable names, URLs, commands or embedded trust material.
pub const FRAME_LEN: usize = 192;
pub const VERSION: u16 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaunchIdentity {
    pub owner_pid: u32,
    pub supervisor_pid: u32,
    pub studio_pid: u32,
    pub owner_nonce: u128,
    /// A per-child bridge nonce. Its width matches journal::begin's u128,
    /// but it is a separate identity and never substitutes for PNLAUNCH2 or
    /// the PNREADY1 challenge. Setup observes the actual journal separately.
    pub launch_nonce: u128,
    pub current_package: [u8; 32],
}

impl LaunchIdentity {
    pub fn validate(self) -> Result<(), Error> {
        if self.owner_pid == 0
            || self.supervisor_pid == 0
            || self.studio_pid == 0
            || self.owner_pid == self.supervisor_pid
            || self.owner_pid == self.studio_pid
            || self.supervisor_pid == self.studio_pid
            || self.owner_nonce == 0
            || self.launch_nonce == 0
        {
            return Err(Error::Identity);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RequestId(u64);

impl RequestId {
    pub const fn new(value: u64) -> Result<Self, Error> {
        if value == 0 {
            Err(Error::Identifier)
        } else {
            Ok(Self(value))
        }
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfferId(u128);

impl OfferId {
    pub const fn new(value: u128) -> Result<Self, Error> {
        if value == 0 {
            Err(Error::Identifier)
        } else {
            Ok(Self(value))
        }
    }

    pub const fn get(self) -> u128 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreparedOffer {
    pub id: OfferId,
    pub package: [u8; 32],
    pub sequence: u64,
}

impl PreparedOffer {
    pub fn validate(self, identity: LaunchIdentity) -> Result<(), Error> {
        if self.sequence == 0 || self.package == identity.current_package {
            return Err(Error::Offer);
        }
        Ok(())
    }
}

/// The complete launch and offer are part of a ticket. Reusing an offer ID or
/// a numeric PID cannot transfer consent to another package or another launch.
/// Only an accepted BeginReturn creates a ticket in the owner state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReturnTicket {
    identity: LaunchIdentity,
    offer: PreparedOffer,
    begin: RequestId,
}

impl ReturnTicket {
    pub const fn identity(self) -> LaunchIdentity {
        self.identity
    }

    pub const fn offer(self) -> PreparedOffer {
        self.offer
    }

    pub const fn begin_request(self) -> RequestId {
        self.begin
    }

    fn validate(self, identity: LaunchIdentity) -> Result<(), Error> {
        if self.identity != identity {
            return Err(Error::Identity);
        }
        self.offer.validate(identity)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    ShowManager,
    BeginReturn(OfferId),
    CancelReturn(ReturnTicket),
    CommitReturn(ReturnTicket),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestFrame {
    pub identity: LaunchIdentity,
    pub id: RequestId,
    pub request: Request,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    ManagerShown,
    ManagerUnavailable,
    ReturnGranted(ReturnTicket),
    ReturnCancelled(ReturnTicket),
    /// The owner received consent. Studio and its helper may still be alive.
    ReturnCommitted(ReturnTicket),
    Rejected(Rejection),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplyFrame {
    pub identity: LaunchIdentity,
    pub id: RequestId,
    pub reply: Reply,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Available,
    Busy,
    Unavailable,
}

/// Initial handshake and subsequent observations of the same owner. A client
/// remains Connecting until it receives an exact, valid StatusFrame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusFrame {
    pub identity: LaunchIdentity,
    pub revision: u64,
    pub availability: Availability,
    pub offer: Option<PreparedOffer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Packet {
    Request(RequestFrame),
    Reply(ReplyFrame),
    Status(StatusFrame),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Length,
    Magic,
    Version,
    Tag,
    NonCanonical,
    Identity,
    Identifier,
    Offer,
    Ticket,
    State,
}

/// A rejection carries no free-form data. Receiving an invalid, stale or
/// foreign request never advances the owner's request counter or phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    Invalid,
    ForeignLaunch,
    Replayed,
    Busy,
    NoOffer,
    WrongOffer,
    WrongTicket,
    WrongPhase,
    Unavailable,
    Exhausted,
    StalePage,
    IncompleteShutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Idle,
    Busy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowObservation {
    /// Supplied only after the owner's actual window is observed visible.
    Visible {
        owner_pid: u32,
        hwnd: u64,
    },
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseDecision {
    Accepted,
    Cancelled,
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowEnd {
    DestroyedAfterAcceptedClose,
    StillOpen,
    UnexpectedDestroy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopEnd {
    Normal,
    Failed,
    Running,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrainState {
    Completed,
    Pending,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppEnd {
    Alive,
    Dropped,
}

/// Local Studio observations, never values accepted from a pipe. The normal
/// message-loop exit alone does not prove guards, WM_DESTROY or APP drains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GracefulFinalization {
    pub close: CloseDecision,
    pub window: WindowEnd,
    pub message_loop: LoopEnd,
    pub drains: DrainState,
    pub app: AppEnd,
}

impl GracefulFinalization {
    pub const fn complete(self) -> bool {
        matches!(self.close, CloseDecision::Accepted)
            && matches!(self.window, WindowEnd::DestroyedAfterAcceptedClose)
            && matches!(self.message_loop, LoopEnd::Normal)
            && matches!(self.drains, DrainState::Completed)
            && matches!(self.app, AppEnd::Dropped)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessObservation {
    Running { pid: u32 },
    Exited { pid: u32, code: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobObservation {
    Active,
    Inactive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JournalObservation {
    Pending,
    Cleared,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotObservation {
    Changed,
    Unchanged,
}

/// Native owner observations made from retained process handles and the exact
/// installation journal. This type has deliberately no wire encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Completion {
    pub identity: LaunchIdentity,
    pub current_package: [u8; 32],
    pub prepared: PreparedOffer,
    pub studio: ProcessObservation,
    pub supervisor: ProcessObservation,
    pub job: JobObservation,
    pub journal: JournalObservation,
    pub snapshot: SnapshotObservation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionError {
    NotCommitted,
    ForeignLaunch,
    OfferChanged,
    CurrentChanged,
    StudioRunning,
    StudioFailed,
    SupervisorRunning,
    SupervisorFailed,
    JobActive,
    JournalPending,
    SnapshotChanged,
    Busy,
    Exhausted,
}

#[cfg(test)]
#[path = "update_owner/tests.rs"]
mod tests;
