//! Game-only fixed-size requests and typed receipts. This is not the P09
//! launcher or a parent/child clock handshake. No P9I2 frame is accepted.
//!
//! Deadlines and receipt timestamps belong to the child's explicitly bound
//! epoch clock. A future Armed handshake must establish that origin before
//! a parent can construct requests. Receipt timestamps are output-owner
//! observations, never keyboard capture time or hardware delivery proof.
//!
//! Endpoint owns the real GameAccepted authority. It keeps delivered facts
//! even when a callback or elapsed deadline makes the operation terminal.
//! A State/Terminal reply can reconcile all remaining obligations; it can
//! never acknowledge an exact pending Up. There is no InputBackend adapter.

use super::{
    Edge, PhysicalKey,
    game_accepted::{DeliveryFact, Error as OwnerError, GameAccepted, Writer},
};
use crate::acapella::{
    assist_input::{InputError, Token},
    game_collision::Error as GateError,
};

pub const FRAME: usize = 80;
const MAGIC: &[u8; 4] = b"G9I1";

const fn valid_key(code: u16) -> bool {
    matches!(code, 2..=11 | 16..=25 | 30..=38 | 42 | 44..=50)
}

const fn allowed_mask() -> u64 {
    let mut mask = 0;
    let mut code = 0;
    while code < 64 {
        if valid_key(code) {
            mask |= 1u64 << code;
        }
        code += 1;
    }
    mask
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidFrame,
    InvalidIdentity,
    InvalidSequence,
    InvalidDeadline,
    InvalidKey,
    StaleIdentity,
    WrongReply,
    DuplicateReply,
}

/// Wire identity only. It cannot construct a capture Token or manufacture
/// Windows non-injected provenance from two received integers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    session: u64,
    epoch: u64,
}

impl Identity {
    pub fn new(session: u64, epoch: u64) -> Result<Self, Error> {
        if session == 0 || epoch == 0 {
            return Err(Error::InvalidIdentity);
        }
        Ok(Self { session, epoch })
    }
    pub fn from_token(token: Token) -> Self {
        Self {
            session: token.session(),
            epoch: token.epoch(),
        }
    }
    pub fn session(self) -> u64 {
        self.session
    }
    pub fn epoch(self) -> u64 {
        self.epoch
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Edge(PhysicalKey, Edge),
    Stop,
    Cleanup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    identity: Identity,
    sequence: u64,
    command: Command,
    deadline_ns: u64,
}

impl Request {
    pub fn new(
        identity: Identity,
        sequence: u64,
        command: Command,
        deadline_ns: u64,
    ) -> Result<Self, Error> {
        Identity::new(identity.session, identity.epoch)?;
        if sequence == 0 {
            return Err(Error::InvalidSequence);
        }
        if deadline_ns == 0 {
            return Err(Error::InvalidDeadline);
        }
        if let Command::Edge(key, _) = command
            && !valid_key(key.0)
        {
            return Err(Error::InvalidKey);
        }
        Ok(Self {
            identity,
            sequence,
            command,
            deadline_ns,
        })
    }
    pub fn identity(self) -> Identity {
        self.identity
    }
    pub fn sequence(self) -> u64 {
        self.sequence
    }
    pub fn command(self) -> Command {
        self.command
    }
    pub fn deadline_ns(self) -> u64 {
        self.deadline_ns
    }
    pub fn encode(self) -> [u8; FRAME] {
        let mut bytes = header(self.identity, self.sequence, self.deadline_ns);
        encode_command(&mut bytes, self.command);
        bytes
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        check_frame(bytes)?;
        if bytes[32..64].iter().any(|&b| b != 0) {
            return Err(Error::InvalidFrame);
        }
        Self::new(
            identity(bytes)?,
            number(bytes, 24),
            decode_command(bytes, bytes[4])?,
            number(bytes, 64),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportStatus {
    Current,
    Expired,
    OutOfOrder,
    ClockReversed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    boundary: Result<(), GateError>,
    possible: u64,
    terminal: bool,
    received_ns: u64,
    finished_ns: u64,
    deadline_ns: u64,
    transport: TransportStatus,
}

impl Snapshot {
    pub fn boundary(self) -> Result<(), GateError> {
        self.boundary
    }
    pub fn possible_owned(self) -> u64 {
        self.possible
    }
    pub fn terminal(self) -> bool {
        self.terminal
    }
    pub fn received_ns(self) -> u64 {
        self.received_ns
    }
    pub fn finished_ns(self) -> u64 {
        self.finished_ns
    }
    pub fn deadline_ns(self) -> u64 {
        self.deadline_ns
    }
    pub fn transport(self) -> TransportStatus {
        self.transport
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeReply {
    request: Request,
    delivery: DeliveryFact,
    result: Result<(), OwnerError>,
    snapshot: Snapshot,
}

impl EdgeReply {
    pub fn request(self) -> Request {
        self.request
    }
    pub fn delivery(self) -> DeliveryFact {
        self.delivery
    }
    pub fn result(self) -> Result<(), OwnerError> {
        self.result
    }
    pub fn snapshot(self) -> Snapshot {
        self.snapshot
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateKind {
    Stop,
    Cleanup,
    Terminal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateReply {
    identity: Identity,
    sequence: u64,
    kind: StateKind,
    snapshot: Snapshot,
}

impl StateReply {
    pub fn identity(self) -> Identity {
        self.identity
    }
    pub fn sequence(self) -> u64 {
        self.sequence
    }
    pub fn kind(self) -> StateKind {
        self.kind
    }
    pub fn snapshot(self) -> Snapshot {
        self.snapshot
    }
    /// Only a global ownership observation. No specific Up is implied and
    /// no recovery lease or parent audio state is confirmed by this bit.
    pub fn clean(self) -> bool {
        self.snapshot.terminal && self.snapshot.possible == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Edge(EdgeReply),
    State(StateReply),
}

impl Reply {
    pub fn snapshot(self) -> Snapshot {
        match self {
            Self::Edge(reply) => reply.snapshot,
            Self::State(reply) => reply.snapshot,
        }
    }
    pub fn encode(self) -> [u8; FRAME] {
        let mut bytes = match self {
            Self::Edge(reply) => {
                let mut bytes = reply.request.encode();
                bytes[4] = 0x81;
                bytes[32] = delivery_code(reply.delivery);
                bytes[33] = owner_code(reply.result);
                bytes
            }
            Self::State(reply) => {
                let mut bytes = header(reply.identity, reply.sequence, reply.snapshot.deadline_ns);
                bytes[4] = match reply.kind {
                    StateKind::Stop => 0x82,
                    StateKind::Cleanup => 0x83,
                    StateKind::Terminal => 0x90,
                };
                bytes
            }
        };
        let state = self.snapshot();
        bytes[34] = gate_code(state.boundary);
        bytes[35] = match state.transport {
            TransportStatus::Current => 0,
            TransportStatus::Expired => 1,
            TransportStatus::OutOfOrder => 2,
            TransportStatus::ClockReversed => 3,
        };
        bytes[36] = u8::from(state.terminal);
        bytes[40..48].copy_from_slice(&state.possible.to_le_bytes());
        bytes[48..56].copy_from_slice(&state.received_ns.to_le_bytes());
        bytes[56..64].copy_from_slice(&state.finished_ns.to_le_bytes());
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        check_frame(bytes)?;
        let identity = identity(bytes)?;
        let sequence = number(bytes, 24);
        let possible = number(bytes, 40);
        let deadline_ns = number(bytes, 64);
        if possible & !allowed_mask() != 0 || bytes[36] > 1 || deadline_ns == 0 {
            return Err(Error::InvalidFrame);
        }
        let transport = match bytes[35] {
            0 => TransportStatus::Current,
            1 => TransportStatus::Expired,
            2 => TransportStatus::OutOfOrder,
            3 => TransportStatus::ClockReversed,
            _ => return Err(Error::InvalidFrame),
        };
        let snapshot = Snapshot {
            boundary: decode_gate(bytes[34])?,
            possible,
            terminal: bytes[36] == 1,
            received_ns: number(bytes, 48),
            finished_ns: number(bytes, 56),
            deadline_ns,
            transport,
        };
        if (!snapshot.terminal
            && (snapshot.boundary.is_err() || transport != TransportStatus::Current))
            || (snapshot.finished_ns < snapshot.received_ns
                && transport != TransportStatus::ClockReversed)
            || (transport == TransportStatus::Current
                && (snapshot.received_ns >= deadline_ns || snapshot.finished_ns > deadline_ns))
            || (transport == TransportStatus::Expired
                && snapshot.received_ns < deadline_ns
                && snapshot.finished_ns <= deadline_ns)
        {
            return Err(Error::InvalidFrame);
        }
        match bytes[4] {
            0x81 => {
                let request =
                    Request::new(identity, sequence, decode_command(bytes, 1)?, deadline_ns)?;
                let delivery = decode_delivery(bytes[32])?;
                let result = decode_owner(bytes[33])?;
                let Command::Edge(key, edge) = request.command else {
                    return Err(Error::InvalidFrame);
                };
                let owned = possible & (1u64 << key.0) != 0;
                let valid = match delivery {
                    DeliveryFact::Accepted => {
                        owned == (edge == Edge::Down)
                            && if edge == Edge::Down {
                                result.is_ok() == snapshot.boundary.is_ok()
                            } else {
                                result.is_ok()
                            }
                    }
                    DeliveryFact::DefinitelyNotSent => {
                        result.is_err() && snapshot.terminal && owned == (edge == Edge::Up)
                    }
                    DeliveryFact::Unknown | DeliveryFact::Partial | DeliveryFact::Panicked => {
                        result.is_err() && snapshot.terminal && owned
                    }
                    DeliveryFact::WriterNotCalled => result.is_err() && snapshot.terminal,
                };
                if !valid
                    || (result.is_err() && !snapshot.terminal)
                    || (transport == TransportStatus::OutOfOrder
                        && delivery != DeliveryFact::WriterNotCalled)
                    || (transport == TransportStatus::Expired
                        && snapshot.received_ns >= deadline_ns
                        && delivery != DeliveryFact::WriterNotCalled)
                {
                    return Err(Error::InvalidFrame);
                }
                Ok(Self::Edge(EdgeReply {
                    request,
                    delivery,
                    result,
                    snapshot,
                }))
            }
            0x82 | 0x83 | 0x90 => {
                if bytes[5..8].iter().any(|&b| b != 0)
                    || bytes[32..34].iter().any(|&b| b != 0)
                    || !snapshot.terminal
                    || (sequence == 0 && bytes[4] != 0x90)
                {
                    return Err(Error::InvalidFrame);
                }
                Ok(Self::State(StateReply {
                    identity,
                    sequence,
                    kind: match bytes[4] {
                        0x82 => StateKind::Stop,
                        0x83 => StateKind::Cleanup,
                        _ => StateKind::Terminal,
                    },
                    snapshot,
                }))
            }
            _ => Err(Error::InvalidFrame),
        }
    }
}

/// One exact outstanding request. A missing reply remains missing; neither
/// a clean terminal observation nor a repeated old receipt can fill it in.
pub struct Pending {
    request: Request,
    completed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckedReply(Reply);

impl CheckedReply {
    pub fn reply(self) -> Reply {
        self.0
    }
}

impl Pending {
    pub fn new(request: Request) -> Self {
        Self {
            request,
            completed: false,
        }
    }
    pub fn accept(&mut self, reply: Reply) -> Result<CheckedReply, Error> {
        if self.completed {
            return Err(Error::DuplicateReply);
        }
        let matches = match reply {
            Reply::Edge(edge) => edge.request == self.request,
            Reply::State(state) => {
                state.identity == self.request.identity
                    && state.sequence == self.request.sequence
                    && state.snapshot.deadline_ns == self.request.deadline_ns
                    && matches!(
                        (self.request.command, state.kind),
                        (Command::Stop, StateKind::Stop) | (Command::Cleanup, StateKind::Cleanup)
                    )
            }
        };
        if !matches {
            return Err(Error::WrongReply);
        }
        self.completed = true;
        Ok(CheckedReply(reply))
    }
}

/// A pure child-side consumer of this protocol and the sole GameAccepted
/// owner. No launcher, pipe, capture hook or native writer is started here.
pub struct Endpoint<W: Writer> {
    owner: GameAccepted<W>,
    sequence: u64,
    last_ns: u64,
}

impl<W: Writer> Endpoint<W> {
    pub fn new(owner: GameAccepted<W>) -> Self {
        Self {
            owner,
            sequence: 0,
            last_ns: 0,
        }
    }
    pub fn identity(&self) -> Identity {
        Identity::from_token(self.owner.token())
    }
    pub fn possible_owned(&self) -> u64 {
        self.owner.possible_owned()
    }

    /// Child lifecycle control without inventing a wire request or consuming
    /// its sequence. Cleanup and capture shutdown remain separate steps.
    #[cfg(any(windows, test))]
    pub(super) fn stop(&mut self) {
        self.owner.stop();
    }

    pub fn apply(
        &mut self,
        request: Request,
        mut clock: impl FnMut() -> u64,
    ) -> Result<Reply, Error> {
        // Identity is checked before sequence, clock or local Stop mutations.
        if request.identity != self.identity() {
            return Err(Error::StaleIdentity);
        }
        let received = clock();
        let expected = self.sequence.checked_add(1);
        let mut transport = if received < self.last_ns {
            TransportStatus::ClockReversed
        } else if Some(request.sequence) != expected {
            TransportStatus::OutOfOrder
        } else if received >= request.deadline_ns {
            TransportStatus::Expired
        } else {
            TransportStatus::Current
        };
        if Some(request.sequence) == expected && received >= self.last_ns {
            self.sequence = request.sequence;
        }
        if transport != TransportStatus::Current {
            self.owner.stop();
        }
        let mut delivery = DeliveryFact::WriterNotCalled;
        let mut result = Err(OwnerError::Stopped);
        let (boundary, possible) = if transport == TransportStatus::Current {
            match request.command {
                Command::Edge(key, edge) => {
                    let receipt = self.owner.edge(self.owner.token(), key, edge);
                    delivery = receipt.delivery();
                    result = receipt.result();
                    (receipt.boundary(), receipt.possible_owned())
                }
                Command::Stop => {
                    self.owner.stop();
                    (self.owner.boundary(), self.owner.possible_owned())
                }
                Command::Cleanup => {
                    let cleanup = self.owner.cleanup();
                    (self.owner.boundary(), cleanup.remaining())
                }
            }
        } else {
            (self.owner.boundary(), self.owner.possible_owned())
        };
        let finished = clock();
        if finished < received || finished < self.last_ns {
            transport = TransportStatus::ClockReversed;
        } else if transport == TransportStatus::Current && finished > request.deadline_ns {
            transport = TransportStatus::Expired;
        }
        self.last_ns = self.last_ns.max(received).max(finished);
        if transport != TransportStatus::Current {
            self.owner.stop();
        }
        let snapshot = Snapshot {
            boundary,
            possible,
            terminal: self.owner.status().is_err(),
            received_ns: received,
            finished_ns: finished,
            deadline_ns: request.deadline_ns,
            transport,
        };
        Ok(match request.command {
            Command::Edge(_, _) => Reply::Edge(EdgeReply {
                request,
                delivery,
                result,
                snapshot,
            }),
            Command::Stop | Command::Cleanup => Reply::State(StateReply {
                identity: request.identity,
                sequence: request.sequence,
                kind: if request.command == Command::Stop {
                    StateKind::Stop
                } else {
                    StateKind::Cleanup
                },
                snapshot,
            }),
        })
    }

    /// One independent cleanup pass after EOF, a lost ACK or cancellation.
    /// The caller bounds retries/lifetime separately from request deadlines.
    /// This out-of-band reply cannot complete any Pending request.
    pub fn interrupt(
        &mut self,
        deadline_ns: u64,
        mut clock: impl FnMut() -> u64,
    ) -> Result<Reply, Error> {
        self.owner.stop();
        if deadline_ns == 0 {
            return Err(Error::InvalidDeadline);
        }
        let received = clock();
        let mut transport = if received < self.last_ns {
            TransportStatus::ClockReversed
        } else if received >= deadline_ns {
            TransportStatus::Expired
        } else {
            TransportStatus::Current
        };
        if transport == TransportStatus::Current {
            let _ = self.owner.cleanup();
        }
        let finished = clock();
        if finished < received || finished < self.last_ns {
            transport = TransportStatus::ClockReversed;
        } else if transport == TransportStatus::Current && finished > deadline_ns {
            transport = TransportStatus::Expired;
        }
        self.last_ns = self.last_ns.max(received).max(finished);
        Ok(Reply::State(StateReply {
            identity: self.identity(),
            sequence: self.sequence,
            kind: StateKind::Terminal,
            snapshot: Snapshot {
                boundary: self.owner.boundary(),
                possible: self.owner.possible_owned(),
                terminal: true,
                received_ns: received,
                finished_ns: finished,
                deadline_ns,
                transport,
            },
        }))
    }
}

fn header(identity: Identity, sequence: u64, deadline_ns: u64) -> [u8; FRAME] {
    let mut bytes = [0; FRAME];
    bytes[..4].copy_from_slice(MAGIC);
    bytes[8..16].copy_from_slice(&identity.session.to_le_bytes());
    bytes[16..24].copy_from_slice(&identity.epoch.to_le_bytes());
    bytes[24..32].copy_from_slice(&sequence.to_le_bytes());
    bytes[64..72].copy_from_slice(&deadline_ns.to_le_bytes());
    bytes
}

fn check_frame(bytes: &[u8]) -> Result<(), Error> {
    if bytes.len() != FRAME
        || &bytes[..4] != MAGIC
        || bytes[37..40].iter().any(|&b| b != 0)
        || bytes[72..].iter().any(|&b| b != 0)
    {
        return Err(Error::InvalidFrame);
    }
    Ok(())
}

fn number(bytes: &[u8], start: usize) -> u64 {
    u64::from_le_bytes(bytes[start..start + 8].try_into().expect("fixed frame"))
}

fn identity(bytes: &[u8]) -> Result<Identity, Error> {
    Identity::new(number(bytes, 8), number(bytes, 16))
}

fn encode_command(bytes: &mut [u8; FRAME], command: Command) {
    bytes[4] = match command {
        Command::Edge(key, edge) => {
            bytes[5] = if edge == Edge::Down { 1 } else { 2 };
            bytes[6..8].copy_from_slice(&key.0.to_le_bytes());
            1
        }
        Command::Stop => 2,
        Command::Cleanup => 3,
    };
}

fn decode_command(bytes: &[u8], kind: u8) -> Result<Command, Error> {
    let key = u16::from_le_bytes(bytes[6..8].try_into().expect("fixed frame"));
    match kind {
        1 if valid_key(key) => Ok(Command::Edge(
            PhysicalKey(key),
            match bytes[5] {
                1 => Edge::Down,
                2 => Edge::Up,
                _ => return Err(Error::InvalidFrame),
            },
        )),
        2 if key == 0 && bytes[5] == 0 => Ok(Command::Stop),
        3 if key == 0 && bytes[5] == 0 => Ok(Command::Cleanup),
        _ => Err(Error::InvalidFrame),
    }
}

fn delivery_code(value: DeliveryFact) -> u8 {
    match value {
        DeliveryFact::WriterNotCalled => 1,
        DeliveryFact::Accepted => 2,
        DeliveryFact::DefinitelyNotSent => 3,
        DeliveryFact::Unknown => 4,
        DeliveryFact::Partial => 5,
        DeliveryFact::Panicked => 6,
    }
}

fn decode_delivery(value: u8) -> Result<DeliveryFact, Error> {
    Ok(match value {
        1 => DeliveryFact::WriterNotCalled,
        2 => DeliveryFact::Accepted,
        3 => DeliveryFact::DefinitelyNotSent,
        4 => DeliveryFact::Unknown,
        5 => DeliveryFact::Partial,
        6 => DeliveryFact::Panicked,
        _ => return Err(Error::InvalidFrame),
    })
}

fn gate_code(value: Result<(), GateError>) -> u8 {
    match value {
        Ok(()) => 0,
        Err(GateError::Boundary(error)) => error as u8,
        Err(GateError::StaleToken) => 16,
        Err(GateError::InvalidEdge) => 17,
        Err(GateError::InFlight) => 18,
        Err(GateError::WrongTicket) => 19,
        Err(GateError::CaptureUnknown) => 20,
    }
}

fn decode_gate(value: u8) -> Result<Result<(), GateError>, Error> {
    let error = match value {
        0 => return Ok(Ok(())),
        1 => InputError::Stopped,
        2 => InputError::FocusLost,
        3 => InputError::Overflow,
        4 => InputError::ClockReversed,
        5 => InputError::ObserverUnavailable,
        6 => InputError::InvalidEvent,
        7 => InputError::StaleToken,
        8 => InputError::InvalidMapping,
        9 => InputError::InvalidSession,
        10 => InputError::CommandModifier,
        11 => InputError::ProgramCollision,
        12 => InputError::ProgramDelivery,
        16 => return Ok(Err(GateError::StaleToken)),
        17 => return Ok(Err(GateError::InvalidEdge)),
        18 => return Ok(Err(GateError::InFlight)),
        19 => return Ok(Err(GateError::WrongTicket)),
        20 => return Ok(Err(GateError::CaptureUnknown)),
        _ => return Err(Error::InvalidFrame),
    };
    Ok(Err(GateError::Boundary(error)))
}

fn owner_code(value: Result<(), OwnerError>) -> u8 {
    match value {
        Ok(()) => 0,
        Err(OwnerError::Stopped) => 64,
        Err(OwnerError::Gate(error)) => gate_code(Err(error)),
    }
}

fn decode_owner(value: u8) -> Result<Result<(), OwnerError>, Error> {
    if value == 64 {
        return Ok(Err(OwnerError::Stopped));
    }
    Ok(decode_gate(value)?.map_err(OwnerError::Gate))
}

#[cfg(test)]
mod tests;
#[cfg(all(test, any(windows, target_os = "linux")))]
mod worker_tests;
