//! Possible-output authority for a future independent Game Assist owner.
//!
//! This is a pure owner, not a supervisor or native sender. The future helper
//! must keep its own selected observer and this owner alive together. A
//! parent-side wrapper cannot authorize the helper's independent cleanup.
//! No existing BrokerInput, Accepted ledger, recovery lease or UI uses this
//! module yet.
//!
//! The gate's possible mask is the only ownership ledger. In particular, a
//! writer may confirm Down while a concurrent callback revokes the epoch.
//! That receipt is both delivered and terminal; it still needs guarded Up.

use super::{Edge, PhysicalKey};
use crate::acapella::{
    assist_input::Token,
    game_collision::{Delivery, Error as GateError, ProgramGate},
};
use std::panic::{AssertUnwindSafe, catch_unwind};

const LEFT_SHIFT: u16 = 0x2a;
const SHIFT_BIT: u64 = 1 << LEFT_SHIFT;
const KEY_LIMIT: u16 = 55;

/// An exact single-edge sender, without the legacy InputBackend's ambiguous
/// string errors or already-clean Up shortcut. The selected target must be
/// checked immediately before native dispatch, for cleanup as well as Down.
/// Rejected means zero dispatch; lost acknowledgements must be Unknown.
///
/// There is intentionally no blanket adapter from InputBackend/BrokerInput.
pub trait Writer {
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Delivery;
}

impl<F: FnMut(PhysicalKey, Edge) -> Delivery> Writer for F {
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Delivery {
        self(key, edge)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryFact {
    WriterNotCalled,
    Accepted,
    DefinitelyNotSent,
    Unknown,
    Partial,
    Panicked,
}

impl From<Delivery> for DeliveryFact {
    fn from(value: Delivery) -> Self {
        match value {
            Delivery::Accepted => Self::Accepted,
            Delivery::Rejected => Self::DefinitelyNotSent,
            Delivery::Unknown => Self::Unknown,
            Delivery::Partial => Self::Partial,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Stopped,
    Gate(GateError),
}

/// An immutable observation of one call, not an IPC acknowledgement or a
/// permission to clear another owner's ledger. Delivery and boundary status
/// are separate: an error never erases an actual accepted edge. Its boundary
/// is one captured observation, not an atomic lease against later callbacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt {
    token: Token,
    key: PhysicalKey,
    edge: Edge,
    delivery: DeliveryFact,
    result: Result<(), Error>,
    boundary: Result<(), GateError>,
    possible: u64,
}

impl Receipt {
    pub fn token(self) -> Token {
        self.token
    }
    pub fn key(self) -> PhysicalKey {
        self.key
    }
    pub fn edge(self) -> Edge {
        self.edge
    }
    pub fn delivery(self) -> DeliveryFact {
        self.delivery
    }
    pub fn result(self) -> Result<(), Error> {
        self.result
    }
    pub fn boundary(self) -> Result<(), GateError> {
        self.boundary
    }
    pub fn possible_owned(self) -> u64 {
        self.possible
    }
}

/// One bounded cleanup pass. A nonzero remainder is retained even after a
/// permanently lost observer. This report never marks a recovery lease clean.
pub struct Cleanup {
    receipts: Vec<Receipt>,
    remaining: u64,
}

impl Cleanup {
    pub fn receipts(&self) -> &[Receipt] {
        &self.receipts
    }
    pub fn remaining(&self) -> u64 {
        self.remaining
    }
    pub fn complete(&self) -> bool {
        self.remaining == 0
    }
}

/// Sole output authority. Moving the gate here prevents a second sequence
/// from bypassing cleanup. The writer is private and cannot be extracted.
pub struct GameAccepted<W: Writer> {
    gate: ProgramGate,
    writer: W,
    stopped: bool,
}

impl<W: Writer> GameAccepted<W> {
    pub fn new(gate: ProgramGate, writer: W) -> Self {
        Self {
            gate,
            writer,
            stopped: false,
        }
    }

    pub fn token(&self) -> Token {
        self.gate.token()
    }

    pub fn possible_owned(&self) -> u64 {
        self.gate.possible_owned()
    }

    pub fn count(&self) -> u32 {
        self.possible_owned().count_ones()
    }

    /// Empty ownership is terminally clean only after local Stop. No future
    /// Down can then turn an empty cleanup report back into owned output.
    pub fn clean(&self) -> bool {
        self.stopped && self.possible_owned() == 0
    }

    pub fn boundary(&self) -> Result<(), GateError> {
        if !self.gate.capture_known() {
            Err(GateError::CaptureUnknown)
        } else {
            self.gate.status()
        }
    }

    pub fn status(&self) -> Result<(), Error> {
        self.boundary().map_err(Error::Gate)?;
        if self.stopped {
            Err(Error::Stopped)
        } else {
            Ok(())
        }
    }

    /// Stops output locally even if the observer has not yet seen Stop.
    /// The future coordinator must stop scoring independently; this method
    /// deliberately neither revives nor replaces the observer epoch.
    pub fn stop(&mut self) {
        self.stopped = true;
    }

    pub fn edge(&mut self, token: Token, key: PhysicalKey, edge: Edge) -> Receipt {
        // An old session is not allowed to poison or stop the current owner.
        if token != self.token() {
            return self.receipt(
                token,
                key,
                edge,
                DeliveryFact::WriterNotCalled,
                Err(Error::Gate(GateError::StaleToken)),
                self.boundary(),
            );
        }
        if edge == Edge::Down && self.stopped {
            return self.receipt(
                token,
                key,
                edge,
                DeliveryFact::WriterNotCalled,
                Err(Error::Stopped),
                self.boundary(),
            );
        }
        let ticket = match self.gate.reserve(token, key, edge) {
            Ok(ticket) => ticket,
            Err(error) => {
                self.stop();
                return self.receipt(
                    token,
                    key,
                    edge,
                    DeliveryFact::WriterNotCalled,
                    Err(Error::Gate(error)),
                    self.boundary(),
                );
            }
        };
        let writer = &mut self.writer;
        let mut delivery = DeliveryFact::WriterNotCalled;
        let mut result = self
            .gate
            .execute(ticket, |actual, actual_edge| {
                match catch_unwind(AssertUnwindSafe(|| writer.send(actual, actual_edge))) {
                    Ok(outcome) => {
                        delivery = outcome.into();
                        outcome
                    }
                    Err(_) => {
                        delivery = DeliveryFact::Panicked;
                        Delivery::Unknown
                    }
                }
            })
            .map_err(Error::Gate);
        let boundary = self.boundary();
        // The independent validity bit may be revoked before the first-error
        // latch is stored. A delivered Down is then terminal all the same.
        if edge == Edge::Down && result.is_ok() {
            result = boundary.map_err(Error::Gate);
        }
        if result.is_err() || boundary.is_err() {
            self.stop();
        }
        self.receipt(token, key, edge, delivery, result, boundary)
    }

    fn receipt(
        &self,
        token: Token,
        key: PhysicalKey,
        edge: Edge,
        delivery: DeliveryFact,
        result: Result<(), Error>,
        boundary: Result<(), GateError>,
    ) -> Receipt {
        Receipt {
            token,
            key,
            edge,
            delivery,
            result,
            boundary,
            possible: self.possible_owned(),
        }
    }

    /// Stops locally, then tries each possibly owned note at most once. Each
    /// Up passes through the same live Human/capture guard as normal output.
    /// Shift is attempted only after all notes have confirmed releases.
    ///
    /// No waits, retries, native input or detached cleanup are hidden here.
    /// A future helper must bound its retry lifetime and retain a failed
    /// recovery marker if observation is lost or Human holds do not release.
    pub fn cleanup(&mut self) -> Cleanup {
        self.stop();
        let mut receipts = Vec::with_capacity(self.count() as usize);
        for code in 0..KEY_LIMIT {
            if code != LEFT_SHIFT && self.possible_owned() & (1u64 << code) != 0 {
                receipts.push(self.edge(self.token(), PhysicalKey(code), Edge::Up));
            }
        }
        if self.possible_owned() == SHIFT_BIT {
            receipts.push(self.edge(self.token(), PhysicalKey(LEFT_SHIFT), Edge::Up));
        }
        Cleanup {
            receipts,
            remaining: self.possible_owned(),
        }
    }
}

#[cfg(test)]
mod tests;
