//! Bounded G9H1 control/capture envelopes. G9I1 remains an exact typed
//! receipt inside the envelope; no global clean signal acknowledges an Up.

use super::{
    Error, LaunchGeneration, Mapping,
    capture::{MAX_BYTES, ObservedBatch},
};
use crate::acapella::input::game_wire::{Identity, Reply, Request, StateKind};
use std::io::{Read, Write};

const MAGIC: &[u8; 4] = b"G9S1";
const HEADER: usize = 16;
const DESCRIPTOR: usize = 280;
const FINAL: usize = 112;
const MAX_DIAGNOSTIC: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetIdentity {
    hwnd: u64,
    pid: u32,
    thread: u32,
}

impl TargetIdentity {
    pub fn window_id(self) -> u64 {
        self.hwnd
    }
    pub fn process_id(self) -> u32 {
        self.pid
    }
    pub fn thread_id(self) -> u32 {
        self.thread
    }

    pub(super) fn new(hwnd: u64, pid: u32, thread: u32) -> Result<Self, Error> {
        if hwnd == 0 || hwnd > isize::MAX as u64 || pid == 0 || thread == 0 {
            return Err(Error::Identity);
        }
        Ok(Self { hwnd, pid, thread })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Descriptor {
    pub generation: LaunchGeneration,
    pub target: TargetIdentity,
    pub mapping: Mapping,
}

impl Descriptor {
    fn encode(&self) -> Vec<u8> {
        let mut bytes = vec![0; DESCRIPTOR];
        bytes[..8].copy_from_slice(&self.generation.id().to_le_bytes());
        bytes[8..16].copy_from_slice(&self.target.hwnd.to_le_bytes());
        bytes[16..20].copy_from_slice(&self.target.pid.to_le_bytes());
        bytes[20..24].copy_from_slice(&self.target.thread.to_le_bytes());
        bytes[24..].copy_from_slice(&self.mapping.0);
        bytes
    }
    fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() != DESCRIPTOR {
            return Err(Error::Frame);
        }
        Ok(Self {
            generation: LaunchGeneration::checked(number(bytes, 0))?,
            target: TargetIdentity::new(number(bytes, 8), small(bytes, 16), small(bytes, 20))?,
            mapping: Mapping::decode(&bytes[24..])?,
        })
    }
}

/// Readiness is the first actual empty native drain. It names only the
/// child-origin domain; it does not estimate parent/child clock offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservedReady {
    generation: LaunchGeneration,
    identity: Identity,
    through_ns: u64,
}

impl ObservedReady {
    pub fn generation(self) -> LaunchGeneration {
        self.generation
    }
    pub fn identity(self) -> Identity {
        self.identity
    }
    pub fn through_ns(self) -> u64 {
        self.through_ns
    }

    pub(super) fn checked(
        generation: LaunchGeneration,
        identity: Identity,
        through_ns: u64,
    ) -> Result<Self, Error> {
        if generation.id() != identity.session() || identity.epoch() == 0 {
            return Err(Error::Identity);
        }
        Ok(Self {
            generation,
            identity,
            through_ns,
        })
    }
    fn encode(self) -> Vec<u8> {
        [
            self.generation.id(),
            self.identity.session(),
            self.identity.epoch(),
            self.through_ns,
        ]
        .into_iter()
        .flat_map(u64::to_le_bytes)
        .collect()
    }
    fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() != 32 {
            return Err(Error::Frame);
        }
        Self::checked(
            LaunchGeneration::checked(number(bytes, 0))?,
            Identity::new(number(bytes, 8), number(bytes, 16)).map_err(|_| Error::Identity)?,
            number(bytes, 24),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TerminalCause {
    Cancelled = 1,
    ParentExited,
    Watchdog,
    InputClosed,
    OutputClosed,
    Capture,
    Protocol,
    Dispatch,
    Preparation,
    Arming,
}

impl TerminalCause {
    fn decode(value: u8) -> Result<Self, Error> {
        Ok(match value {
            1 => Self::Cancelled,
            2 => Self::ParentExited,
            3 => Self::Watchdog,
            4 => Self::InputClosed,
            5 => Self::OutputClosed,
            6 => Self::Capture,
            7 => Self::Protocol,
            8 => Self::Dispatch,
            9 => Self::Preparation,
            10 => Self::Arming,
            _ => return Err(Error::Frame),
        })
    }
}

/// An actual preparation refusal. Its durable-clean fact belongs only to
/// that failed, zero-output factory; it cannot reconcile an armed owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedFailure {
    generation: LaunchGeneration,
    cause: TerminalCause,
    lease_clean: bool,
    message: String,
    storage_diagnostic: Option<String>,
}

impl ObservedFailure {
    pub fn generation(&self) -> LaunchGeneration {
        self.generation
    }
    pub fn cause(&self) -> TerminalCause {
        self.cause
    }
    pub fn lease_clean(&self) -> bool {
        self.lease_clean
    }
    pub fn message(&self) -> &str {
        &self.message
    }
    pub fn storage_diagnostic(&self) -> Option<&str> {
        self.storage_diagnostic.as_deref()
    }

    pub(super) fn new(
        generation: LaunchGeneration,
        cause: TerminalCause,
        lease_clean: bool,
        message: &str,
        storage_diagnostic: Option<&str>,
    ) -> Result<Self, Error> {
        let value = Self {
            generation,
            cause,
            lease_clean,
            message: bounded_text(message)?,
            storage_diagnostic: storage_diagnostic.map(bounded_text).transpose()?,
        };
        Self::decode(&value.encode())
    }

    fn encode(&self) -> Vec<u8> {
        let mut bytes = vec![0; 16];
        bytes[..8].copy_from_slice(&self.generation.id().to_le_bytes());
        bytes[8] = self.cause as u8;
        bytes[9] = u8::from(self.lease_clean);
        bytes[10] = u8::from(self.storage_diagnostic.is_some());
        bytes[12..14].copy_from_slice(&(self.message.len() as u16).to_le_bytes());
        let storage = self.storage_diagnostic.as_deref().unwrap_or_default();
        bytes[14..16].copy_from_slice(&(storage.len() as u16).to_le_bytes());
        bytes.extend(self.message.as_bytes());
        bytes.extend(storage.as_bytes());
        bytes
    }

    fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if !(17..=16 + MAX_DIAGNOSTIC * 2).contains(&bytes.len())
            || bytes[9] > 1
            || bytes[10] > 1
            || bytes[11] != 0
        {
            return Err(Error::Frame);
        }
        let message_length = usize::from(u16::from_le_bytes([bytes[12], bytes[13]]));
        let storage_length = usize::from(u16::from_le_bytes([bytes[14], bytes[15]]));
        if message_length == 0
            || message_length > MAX_DIAGNOSTIC
            || storage_length > MAX_DIAGNOSTIC
            || 16 + message_length + storage_length != bytes.len()
            || (bytes[10] == 1) != (storage_length != 0)
            || bytes[9] == 1 && storage_length != 0
        {
            return Err(Error::Frame);
        }
        let cause = TerminalCause::decode(bytes[8])?;
        if !matches!(cause, TerminalCause::Preparation | TerminalCause::Arming)
            || cause == TerminalCause::Preparation && (bytes[9] != 0 || storage_length != 0)
        {
            return Err(Error::Frame);
        }
        Ok(Self {
            generation: LaunchGeneration::checked(number(bytes, 0))?,
            cause,
            lease_clean: bytes[9] == 1,
            message: text(&bytes[16..16 + message_length])?,
            storage_diagnostic: if storage_length == 0 {
                None
            } else {
                Some(text(&bytes[16 + message_length..])?)
            },
        })
    }
}

/// A typed terminal observation from this private pipe. It is not a native
/// FinalReceipt and cannot by itself close a same-child musical Session.
/// Normal completion is intentionally unavailable in this protocol version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedFinal {
    generation: LaunchGeneration,
    cause: TerminalCause,
    cancelled: bool,
    program_clean: bool,
    lease_clean: bool,
    storage_error: bool,
    storage_diagnostic: Option<String>,
    last_capture_batch: u64,
    reply: Reply,
}

impl ObservedFinal {
    pub fn generation(&self) -> LaunchGeneration {
        self.generation
    }
    pub fn cause(&self) -> TerminalCause {
        self.cause
    }
    pub fn program_clean(&self) -> bool {
        self.program_clean
    }
    pub fn lease_clean(&self) -> bool {
        self.lease_clean
    }
    pub fn storage_error(&self) -> bool {
        self.storage_error
    }
    pub fn storage_diagnostic(&self) -> Option<&str> {
        self.storage_diagnostic.as_deref()
    }
    pub fn last_capture_batch(&self) -> u64 {
        self.last_capture_batch
    }
    pub fn reply(&self) -> Reply {
        self.reply
    }

    #[cfg(windows)]
    pub(super) fn from_owner(
        cause: TerminalCause,
        last_capture_batch: u64,
        reply: Reply,
        receipt: &crate::acapella::input::game_final::FinalReceipt,
        storage_diagnostic: Option<&str>,
    ) -> Result<Self, Error> {
        use crate::acapella::input::game_final::EndReason;
        let cancelled = match receipt.reason() {
            EndReason::Cancelled => true,
            EndReason::Fault => false,
            EndReason::Normal => return Err(Error::Phase),
        };
        let value = Self {
            generation: LaunchGeneration::checked(receipt.generation())?,
            cause,
            cancelled,
            program_clean: receipt.program_clean(),
            lease_clean: receipt.lease_clean(),
            storage_error: receipt.storage_error().is_some(),
            storage_diagnostic: storage_diagnostic.map(bounded_text).transpose()?,
            last_capture_batch,
            reply,
        };
        if identity(reply) != Identity::from_token(receipt.token()) {
            return Err(Error::Identity);
        }
        Self::decode(&value.encode())
    }

    fn encode(&self) -> Vec<u8> {
        let mut bytes = vec![0; FINAL];
        bytes[..8].copy_from_slice(&self.generation.id().to_le_bytes());
        bytes[8] = self.cause as u8;
        bytes[9] = u8::from(self.cancelled);
        bytes[10] = u8::from(self.program_clean);
        bytes[11] = u8::from(self.lease_clean);
        bytes[12] = u8::from(self.storage_error);
        let diagnostic = self.storage_diagnostic.as_deref().unwrap_or_default();
        bytes[14..16].copy_from_slice(&(diagnostic.len() as u16).to_le_bytes());
        bytes[16..24].copy_from_slice(&self.last_capture_batch.to_le_bytes());
        bytes[32..].copy_from_slice(&self.reply.encode());
        bytes.extend(diagnostic.as_bytes());
        bytes
    }

    fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if !(FINAL..=FINAL + MAX_DIAGNOSTIC).contains(&bytes.len())
            || bytes[9..13].iter().any(|&b| b > 1)
            || bytes[13] != 0
            || bytes[24..32].iter().any(|&b| b != 0)
        {
            return Err(Error::Frame);
        }
        let generation = LaunchGeneration::checked(number(bytes, 0))?;
        let cause = TerminalCause::decode(bytes[8])?;
        let diagnostic_length = usize::from(u16::from_le_bytes([bytes[14], bytes[15]]));
        if FINAL + diagnostic_length != bytes.len() || (bytes[12] == 1) != (diagnostic_length != 0)
        {
            return Err(Error::Frame);
        }
        let storage_diagnostic = if diagnostic_length == 0 {
            None
        } else {
            Some(text(&bytes[FINAL..])?)
        };
        let reply = Reply::decode(&bytes[32..FINAL]).map_err(|_| Error::Frame)?;
        let Reply::State(state) = reply else {
            return Err(Error::Frame);
        };
        let program_clean = bytes[10] == 1;
        let lease_clean = bytes[11] == 1;
        let storage_error = bytes[12] == 1;
        if state.kind() != StateKind::Terminal
            || !state.snapshot().terminal()
            || state.identity().session() != generation.id()
            || program_clean != (state.snapshot().possible_owned() == 0)
            || lease_clean && (!program_clean || storage_error)
            || storage_error && (!program_clean || lease_clean)
            || bytes[9] == 1 && cause != TerminalCause::Cancelled
            || matches!(cause, TerminalCause::Preparation | TerminalCause::Arming)
        {
            return Err(Error::Frame);
        }
        Ok(Self {
            generation,
            cause,
            cancelled: bytes[9] == 1,
            program_clean,
            lease_clean,
            storage_error,
            storage_diagnostic,
            last_capture_batch: number(bytes, 16),
            reply,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Message {
    Prepared(Descriptor),
    Arm(Descriptor),
    Armed(ObservedReady),
    Request(Request),
    Reply(Reply),
    Capture(ObservedBatch),
    Final(ObservedFinal),
    Refused(Request),
    Failed(ObservedFailure),
}

impl Message {
    pub fn write(&self, writer: &mut impl Write) -> Result<(), Error> {
        writer
            .write_all(&self.encode())
            .and_then(|()| writer.flush())
            .map_err(|_| Error::Disconnected)
    }
    pub fn encode(&self) -> Vec<u8> {
        let (kind, body) = match self {
            Self::Prepared(value) => (1, value.encode()),
            Self::Arm(value) => (2, value.encode()),
            Self::Armed(value) => (3, value.encode()),
            Self::Request(value) => (4, value.encode().to_vec()),
            Self::Reply(value) => (5, value.encode().to_vec()),
            Self::Capture(value) => (6, value.encode()),
            Self::Final(value) => (7, value.encode()),
            Self::Refused(value) => (8, value.encode().to_vec()),
            Self::Failed(value) => (9, value.encode()),
        };
        let mut bytes = vec![0; HEADER];
        bytes[..4].copy_from_slice(MAGIC);
        bytes[4..8].copy_from_slice(&(body.len() as u32).to_le_bytes());
        bytes[8] = kind;
        bytes.extend(body);
        bytes
    }
    pub fn read(reader: &mut impl Read) -> Result<Self, Error> {
        let mut header = [0; HEADER];
        reader
            .read_exact(&mut header)
            .map_err(|_| Error::Disconnected)?;
        if &header[..4] != MAGIC || header[9..].iter().any(|&b| b != 0) {
            return Err(Error::Frame);
        }
        let size = small(&header, 4) as usize;
        let (minimum, maximum) = match header[8] {
            1 | 2 => (DESCRIPTOR, DESCRIPTOR),
            3 => (32, 32),
            4 | 5 | 8 => (80, 80),
            6 => (super::capture::HEADER, MAX_BYTES),
            7 => (FINAL, FINAL + MAX_DIAGNOSTIC),
            9 => (17, 16 + MAX_DIAGNOSTIC * 2),
            _ => return Err(Error::Frame),
        };
        if !(minimum..=maximum).contains(&size) {
            return Err(Error::Capacity);
        }
        let mut body = vec![0; size];
        reader
            .read_exact(&mut body)
            .map_err(|_| Error::Disconnected)?;
        Ok(match header[8] {
            1 => Self::Prepared(Descriptor::decode(&body)?),
            2 => Self::Arm(Descriptor::decode(&body)?),
            3 => Self::Armed(ObservedReady::decode(&body)?),
            4 => Self::Request(Request::decode(&body).map_err(|_| Error::Frame)?),
            5 => Self::Reply(Reply::decode(&body).map_err(|_| Error::Frame)?),
            6 => Self::Capture(ObservedBatch::decode(&body)?),
            7 => Self::Final(ObservedFinal::decode(&body)?),
            8 => Self::Refused(Request::decode(&body).map_err(|_| Error::Frame)?),
            9 => Self::Failed(ObservedFailure::decode(&body)?),
            _ => unreachable!("kind checked before allocation"),
        })
    }
}

pub(super) fn identity(reply: Reply) -> Identity {
    match reply {
        Reply::Edge(edge) => edge.request().identity(),
        Reply::State(state) => state.identity(),
    }
}

fn number(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().expect("bounded frame"))
}
fn small(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("bounded frame"))
}

fn bounded_text(value: &str) -> Result<String, Error> {
    if value.is_empty() || value.contains('\0') {
        return Err(Error::Frame);
    }
    let mut end = value.len().min(MAX_DIAGNOSTIC);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    Ok(value[..end].to_owned())
}

fn text(bytes: &[u8]) -> Result<String, Error> {
    if bytes.is_empty() || bytes.len() > MAX_DIAGNOSTIC || bytes.contains(&0) {
        return Err(Error::Frame);
    }
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| Error::Frame)
}
