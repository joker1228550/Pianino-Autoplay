//! Bounded capture transport. Decoding yields observations from one private
//! child channel, not CapturedEdge/Watermark or hardware authentication.
//! Every Shift/Up consumes sequence; no empty drain authorizes parent-now.

use super::{Error, LaunchGeneration, Mapping};
use crate::acapella::{
    assist_input::{CapturedEdge, QUEUE_CAPACITY, Watermark},
    input::game_wire::Identity,
};

pub const MAX_EDGES: usize = QUEUE_CAPACITY + 1;
pub(super) const HEADER: usize = 48;
pub(super) const EDGE_BYTES: usize = 24;
pub(super) const MAX_BYTES: usize = HEADER + MAX_EDGES * EDGE_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservedEdge {
    sequence: u64,
    at_ns: u64,
    code: u8,
    down: bool,
    pitch: Option<u8>,
}

impl ObservedEdge {
    pub fn sequence(self) -> u64 {
        self.sequence
    }
    pub fn at_ns(self) -> u64 {
        self.at_ns
    }
    pub fn code(self) -> u8 {
        self.code
    }
    pub fn down(self) -> bool {
        self.down
    }
    pub fn pitch(self) -> Option<u8> {
        self.pitch
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedBatch {
    generation: LaunchGeneration,
    identity: Identity,
    sequence: u64,
    through_ns: u64,
    edges: Vec<ObservedEdge>,
}

impl ObservedBatch {
    pub fn generation(&self) -> LaunchGeneration {
        self.generation
    }
    pub fn identity(&self) -> Identity {
        self.identity
    }
    pub fn sequence(&self) -> u64 {
        self.sequence
    }
    pub fn through_ns(&self) -> u64 {
        self.through_ns
    }
    pub fn edges(&self) -> &[ObservedEdge] {
        &self.edges
    }

    pub(super) fn from_source(
        generation: LaunchGeneration,
        sequence: u64,
        edges: &[CapturedEdge],
        watermark: Watermark,
    ) -> Result<Self, Error> {
        let identity = Identity::from_token(watermark.token());
        if generation.id() != identity.session() || identity.epoch() == 0 {
            return Err(Error::Identity);
        }
        if sequence == 0 || edges.len() > MAX_EDGES {
            return Err(Error::Capacity);
        }
        let mut observed = Vec::with_capacity(edges.len());
        for edge in edges {
            if edge.token() != watermark.token()
                || edge.sequence() == 0
                || edge.alt_context()
                || edge.at_ns() > watermark.through_ns()
            {
                return Err(Error::Capture);
            }
            observed.push(ObservedEdge {
                sequence: edge.sequence(),
                at_ns: edge.at_ns(),
                code: edge.code(),
                down: edge.down(),
                pitch: edge.pitch(),
            });
        }
        Ok(Self {
            generation,
            identity,
            sequence,
            through_ns: watermark.through_ns(),
            edges: observed,
        })
    }

    pub(super) fn encode(&self) -> Vec<u8> {
        let mut bytes = vec![0; HEADER + self.edges.len() * EDGE_BYTES];
        for (at, value) in [
            (0, self.generation.id()),
            (8, self.identity.session()),
            (16, self.identity.epoch()),
            (24, self.sequence),
            (32, self.through_ns),
        ] {
            bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
        }
        bytes[40..42].copy_from_slice(&(self.edges.len() as u16).to_le_bytes());
        for (chunk, edge) in bytes[HEADER..]
            .chunks_exact_mut(EDGE_BYTES)
            .zip(&self.edges)
        {
            chunk[..8].copy_from_slice(&edge.sequence.to_le_bytes());
            chunk[8..16].copy_from_slice(&edge.at_ns.to_le_bytes());
            chunk[16] = edge.code;
            chunk[17] = u8::from(edge.down);
            chunk[18] = edge.pitch.unwrap_or(0xff);
        }
        bytes
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if !(HEADER..=MAX_BYTES).contains(&bytes.len()) || bytes[42..48].iter().any(|&b| b != 0) {
            return Err(Error::Frame);
        }
        let count = usize::from(u16::from_le_bytes([bytes[40], bytes[41]]));
        if count > MAX_EDGES || HEADER + count * EDGE_BYTES != bytes.len() {
            return Err(Error::Capacity);
        }
        let number = |at| u64::from_le_bytes(bytes[at..at + 8].try_into().expect("bounded header"));
        let generation = LaunchGeneration::checked(number(0))?;
        let identity = Identity::new(number(8), number(16)).map_err(|_| Error::Identity)?;
        let sequence = number(24);
        if generation.id() != identity.session() || sequence == 0 {
            return Err(Error::Identity);
        }
        let mut edges = Vec::with_capacity(count);
        for chunk in bytes[HEADER..].chunks_exact(EDGE_BYTES) {
            if chunk[17] > 1
                || chunk[19..].iter().any(|&b| b != 0)
                || !(chunk[18] <= 127 || chunk[18] == 0xff)
            {
                return Err(Error::Frame);
            }
            edges.push(ObservedEdge {
                sequence: u64::from_le_bytes(chunk[..8].try_into().expect("edge width")),
                at_ns: u64::from_le_bytes(chunk[8..16].try_into().expect("edge width")),
                code: chunk[16],
                down: chunk[17] == 1,
                pitch: (chunk[18] != 0xff).then_some(chunk[18]),
            });
        }
        Ok(Self {
            generation,
            identity,
            sequence,
            through_ns: number(32),
            edges,
        })
    }
}

/// Per-channel contiguous cursor. Failure commits neither sequence nor
/// frontier. An admitted batch must still reach the musical owner; dropping
/// it is never permission to score later events or declare normal finish.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureCursor {
    generation: LaunchGeneration,
    identity: Identity,
    mapping: Mapping,
    batch: u64,
    event: u64,
    through_ns: u64,
}

impl CaptureCursor {
    pub(super) fn new(
        generation: LaunchGeneration,
        identity: Identity,
        mapping: Mapping,
        ready_ns: u64,
    ) -> Result<Self, Error> {
        if generation.id() != identity.session() || identity.epoch() == 0 {
            return Err(Error::Identity);
        }
        Ok(Self {
            generation,
            identity,
            mapping,
            batch: 0,
            event: 0,
            through_ns: ready_ns,
        })
    }

    pub fn through_ns(&self) -> u64 {
        self.through_ns
    }
    pub fn last_event_sequence(&self) -> u64 {
        self.event
    }
    pub(super) fn last_batch_sequence(&self) -> u64 {
        self.batch
    }

    pub(super) fn accept(&mut self, batch: &ObservedBatch) -> Result<(), Error> {
        if batch.generation != self.generation || batch.identity != self.identity {
            return Err(Error::Identity);
        }
        if self.batch.checked_add(1) != Some(batch.sequence) {
            return Err(Error::Sequence);
        }
        if batch.through_ns < self.through_ns {
            return Err(Error::Clock);
        }
        if batch.edges.len() > MAX_EDGES {
            return Err(Error::Capacity);
        }
        let mut event = self.event;
        let mut at_ns = self.through_ns;
        for edge in &batch.edges {
            if event.checked_add(1) != Some(edge.sequence) {
                return Err(Error::Sequence);
            }
            if edge.at_ns < at_ns || edge.at_ns > batch.through_ns {
                return Err(Error::Clock);
            }
            if !self.mapping.contains(edge.code, edge.pitch) {
                return Err(Error::Capture);
            }
            event = edge.sequence;
            at_ns = edge.at_ns;
        }
        self.batch = batch.sequence;
        self.event = event;
        self.through_ns = batch.through_ns;
        Ok(())
    }
}
