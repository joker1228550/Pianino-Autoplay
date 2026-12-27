//! Passive ownership interlock for a future Game Assist sender. This module
//! never sends, suppresses or replays input. The selected observer supplies
//! Windows non-injected state; it does not authenticate a physical device.
//!
//! A Down reservation is visible to the callback before the sender receives
//! its ticket. Both sides then recheck the other's state. Exact successful
//! Up receipts alone clear possibly delivered ownership. A reservation which
//! was demonstrably never dispatched, or explicitly rejected with zero
//! delivery, can be withdrawn without fabricating a release.
//!
//! This closes the software interleaving around publication and ACKs, not
//! the Windows focus race between a last guard and native SendInput. The
//! future sender still owns target validation, explicit Start and cleanup.

use super::{
    assist_input::{InputError, Token},
    input::Edge,
    voice_key::PhysicalKey,
};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
};

const LEFT_SHIFT: u8 = 0x2a;
const SHIFT: u64 = (1 << LEFT_SHIFT) | (1 << 0x36);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// The exact single edge was confirmed by the selected output owner.
    Accepted,
    /// No portion of this exact edge was sent. An error string is not proof.
    Rejected,
    /// Lost ACK, exception, or any other ambiguous result.
    Unknown,
    /// A partial native/IPC operation is never accepted as a complete edge.
    Partial,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Boundary(InputError),
    StaleToken,
    InvalidEdge,
    InFlight,
    WrongTicket,
    CaptureUnknown,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Boundary(error) => error.fmt(f),
            Self::StaleToken => f.write_str("Владелец игрового ввода относится к прежнему этапу."),
            Self::InvalidEdge => f.write_str("Программная клавиша не входит в текущую партию."),
            Self::InFlight => f.write_str("Предыдущее программное событие ещё не подтверждено."),
            Self::WrongTicket => {
                f.write_str("Подтверждение не соответствует программному событию.")
            }
            Self::CaptureUnknown => f.write_str("Состояние наблюдаемой клавиатуры неизвестно."),
        }
    }
}

impl std::error::Error for Error {}

/// One exact edge, one observer epoch and one serial operation. The ticket
/// cannot be fabricated by a caller or used to acknowledge a different key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    token: Token,
    serial: u64,
    code: u8,
    down: bool,
}

impl Ticket {
    pub fn token(self) -> Token {
        self.token
    }
    pub fn key(self) -> PhysicalKey {
        PhysicalKey(u16::from(self.code))
    }
    pub fn edge(self) -> Edge {
        if self.down { Edge::Down } else { Edge::Up }
    }
}

struct Shared {
    token: Token,
    modes: [u64; 2],
    human: AtomicU64,
    possible: AtomicU64,
    known: Arc<AtomicBool>,
    error: Arc<AtomicU8>,
}

impl Shared {
    fn close(&self, error: InputError) {
        if error.invalidates_capture() {
            self.known.store(false, Ordering::SeqCst);
        }
        let _ = self
            .error
            .compare_exchange(0, error as u8, Ordering::AcqRel, Ordering::Acquire);
    }

    fn status(&self) -> Result<(), Error> {
        InputError::stored_status(self.error.load(Ordering::Acquire)).map_err(Error::Boundary)
    }

    fn allowed(&self, key: PhysicalKey) -> Option<u8> {
        let code = u8::try_from(key.0).ok()?;
        (code < 55 && (code == LEFT_SHIFT || (self.modes[0] | self.modes[1]) & (1 << code) != 0))
            .then_some(code)
    }

    fn known(&self) -> Result<(), Error> {
        if !self.known.load(Ordering::SeqCst) {
            return Err(Error::CaptureUnknown);
        }
        Ok(())
    }

    fn guard(&self, code: u8, down: bool) -> Result<(), Error> {
        self.known()?;
        if down {
            self.status()?;
        } else if let Err(error) = self.status() {
            // A stopped/collided source may observe releases briefly for
            // cleanup. Lost/invalid observation cannot authorize another Up.
            if !matches!(
                error,
                Error::Boundary(
                    InputError::Stopped
                        | InputError::CommandModifier
                        | InputError::ProgramCollision
                        | InputError::ProgramDelivery
                )
            ) {
                return Err(error);
            }
        }
        let held = self.human.load(Ordering::SeqCst);
        let possible = self.possible.load(Ordering::SeqCst);
        let bit = 1u64 << code;
        let same = if code == LEFT_SHIFT {
            held & SHIFT
        } else {
            held & bit
        };
        let piano = self.modes[0] | self.modes[1];
        let conflict = same != 0
            || down
                && (held & SHIFT != 0
                    || held & possible != 0
                    || (code == LEFT_SHIFT || possible & SHIFT != 0) && held & piano != 0);
        if conflict {
            self.close(InputError::ProgramCollision);
            return Err(Error::Boundary(InputError::ProgramCollision));
        }
        // Modifier changes never rewrite a still-owned program note.
        if code == LEFT_SHIFT && possible & piano != 0 {
            self.close(InputError::ProgramCollision);
            return Err(Error::Boundary(InputError::ProgramCollision));
        }
        if down && code != LEFT_SHIFT {
            let mode = usize::from(possible & (1 << LEFT_SHIFT) != 0);
            if self.modes[mode] & bit == 0 {
                self.close(InputError::ProgramCollision);
                return Err(Error::InvalidEdge);
            }
        }
        self.known()?;
        if down {
            self.status()?;
        }
        Ok(())
    }
}

/// Sole program-side owner. The observer exposes this handle once; there is
/// no Clone implementation that could create two independent send sequences.
pub struct ProgramGate {
    shared: Arc<Shared>,
    serial: u64,
    pending: Option<Ticket>,
}

impl ProgramGate {
    pub fn token(&self) -> Token {
        self.shared.token
    }

    pub fn status(&self) -> Result<(), Error> {
        self.shared.status()
    }

    /// Includes an uncertain Down until an exact accepted Up. This is an
    /// obligation to the output owner, never proof of current logical state.
    pub fn possible_owned(&self) -> u64 {
        self.shared.possible.load(Ordering::SeqCst)
    }

    pub fn capture_known(&self) -> bool {
        self.shared.known.load(Ordering::SeqCst)
    }

    pub fn reserve(
        &mut self,
        expected: Token,
        key: PhysicalKey,
        edge: Edge,
    ) -> Result<Ticket, Error> {
        if expected != self.shared.token {
            return Err(Error::StaleToken);
        }
        if self.pending.is_some() {
            self.shared.close(InputError::ProgramDelivery);
            return Err(Error::InFlight);
        }
        let Some(code) = self.shared.allowed(key) else {
            self.shared.close(InputError::ProgramCollision);
            return Err(Error::InvalidEdge);
        };
        let down = edge == Edge::Down;
        let bit = 1u64 << code;
        if (self.possible_owned() & bit != 0) == down {
            self.shared.close(InputError::ProgramDelivery);
            return Err(Error::InvalidEdge);
        }
        self.shared.guard(code, down)?;
        self.serial = self.serial.checked_add(1).ok_or(Error::WrongTicket)?;
        let ticket = Ticket {
            token: expected,
            serial: self.serial,
            code,
            down,
        };
        if down {
            // Publish before returning a permission to call the output owner.
            self.shared.possible.fetch_or(bit, Ordering::SeqCst);
        }
        self.pending = Some(ticket);
        if let Err(error) = self.shared.guard(code, down) {
            self.withdraw_unsent(ticket);
            return Err(error);
        }
        Ok(ticket)
    }

    fn withdraw_unsent(&mut self, ticket: Ticket) {
        if ticket.down {
            self.shared
                .possible
                .fetch_and(!(1 << ticket.code), Ordering::SeqCst);
        }
        self.pending = None;
    }

    /// The closure receives the ticket's exact edge. Callback collisions may
    /// revoke scoring during the native operation; its successful ACK cannot
    /// revive the epoch. An exception is treated as ambiguous delivery.
    pub fn execute(
        &mut self,
        ticket: Ticket,
        send: impl FnOnce(PhysicalKey, Edge) -> Delivery,
    ) -> Result<(), Error> {
        if ticket.token != self.shared.token {
            return Err(Error::StaleToken);
        }
        if self.pending != Some(ticket) {
            self.shared.close(InputError::ProgramDelivery);
            return Err(Error::WrongTicket);
        }
        if let Err(error) = self.shared.guard(ticket.code, ticket.down) {
            self.withdraw_unsent(ticket);
            return Err(error);
        }
        let outcome = catch_unwind(AssertUnwindSafe(|| send(ticket.key(), ticket.edge())))
            .unwrap_or(Delivery::Unknown);
        self.pending = None;
        match outcome {
            Delivery::Accepted => {
                if !ticket.down {
                    self.shared
                        .possible
                        .fetch_and(!(1 << ticket.code), Ordering::SeqCst);
                    return Ok(()); // Confirmed cleanup does not revive status.
                }
                self.shared.status()
            }
            Delivery::Rejected => {
                if ticket.down {
                    self.shared
                        .possible
                        .fetch_and(!(1 << ticket.code), Ordering::SeqCst);
                }
                self.shared.close(InputError::ProgramDelivery);
                Err(Error::Boundary(InputError::ProgramDelivery))
            }
            Delivery::Unknown | Delivery::Partial => {
                self.shared.close(InputError::ProgramDelivery);
                Err(Error::Boundary(InputError::ProgramDelivery))
            }
        }
    }
}

impl Drop for ProgramGate {
    fn drop(&mut self) {
        // Only a reservation that never reached execute can be withdrawn.
        if let Some(ticket) = self.pending.take() {
            self.withdraw_unsent(ticket);
        }
        self.shared.close(InputError::Stopped);
    }
}

/// Only the selected non-injected observer receives this endpoint. No queue,
/// locks, output call, allocation or logging occurs in its callback methods.
#[cfg(any(windows, test))]
pub(crate) struct CaptureGuard {
    shared: Arc<Shared>,
    last_ns: u64,
}

#[cfg(any(windows, test))]
impl CaptureGuard {
    pub(crate) fn validity(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.shared.known)
    }

    pub(crate) fn seed(&mut self, held: u64, at_ns: u64) {
        if self.shared.status().is_err() {
            self.shared.known.store(false, Ordering::SeqCst);
            return;
        }
        self.last_ns = at_ns;
        self.shared.human.store(held, Ordering::SeqCst);
        self.shared.known.store(true, Ordering::SeqCst);
    }

    pub(crate) fn observe(
        &mut self,
        code: u8,
        down: bool,
        at_ns: u64,
        command: bool,
    ) -> Result<(), InputError> {
        if !command
            && (code >= 55
                || ((self.shared.modes[0] | self.shared.modes[1] | SHIFT) & (1 << code)) == 0)
        {
            self.shared.known.store(false, Ordering::SeqCst);
            self.shared.close(InputError::InvalidEvent);
            return Err(InputError::InvalidEvent);
        }
        if at_ns < self.last_ns {
            self.shared.known.store(false, Ordering::SeqCst);
            self.shared.close(InputError::ClockReversed);
            return Err(InputError::ClockReversed);
        }
        self.last_ns = at_ns;
        if command {
            self.shared.close(InputError::CommandModifier);
            return Err(InputError::CommandModifier);
        }
        let bit = 1u64 << code;
        if down {
            self.shared.human.fetch_or(bit, Ordering::SeqCst);
        } else {
            self.shared.human.fetch_and(!bit, Ordering::SeqCst);
        }
        let owned = self.shared.possible.load(Ordering::SeqCst);
        let piano = self.shared.modes[0] | self.shared.modes[1];
        if owned != 0
            && (owned & bit != 0 || bit & SHIFT != 0 || owned & SHIFT != 0 && bit & piano != 0)
        {
            self.shared.close(InputError::ProgramCollision);
            return Err(InputError::ProgramCollision);
        }
        Ok(())
    }

    pub(crate) fn cleanup_pending(&self) -> bool {
        self.shared.known.load(Ordering::SeqCst) && self.shared.possible.load(Ordering::SeqCst) != 0
    }

    pub(crate) fn invalidate(&self) {
        self.shared.known.store(false, Ordering::SeqCst);
    }
}

#[cfg(any(windows, test))]
impl Drop for CaptureGuard {
    fn drop(&mut self) {
        self.shared.known.store(false, Ordering::SeqCst);
        self.shared.close(InputError::ObserverUnavailable);
    }
}

#[cfg(any(windows, test))]
pub(crate) fn bind(
    token: Token,
    modes: [u64; 2],
    error: Arc<AtomicU8>,
) -> (CaptureGuard, ProgramGate) {
    let shared = Arc::new(Shared {
        token,
        modes,
        human: AtomicU64::new(0),
        possible: AtomicU64::new(0),
        known: Arc::new(AtomicBool::new(false)),
        error,
    });
    (
        CaptureGuard {
            shared: Arc::clone(&shared),
            last_ns: 0,
        },
        ProgramGate {
            shared,
            serial: 0,
            pending: None,
        },
    )
}

#[cfg(test)]
mod tests;
