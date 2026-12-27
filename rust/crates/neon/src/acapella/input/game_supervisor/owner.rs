//! The child-side lifetime of one Game output owner. The existing P09
//! ACTIVE lease is durable before this wrapper can accept any request.
//! There is no disk write on the musical edge path and no second key ledger.

#[cfg(windows)]
use super::LaunchGeneration;
#[cfg(windows)]
use crate::acapella::{
    assist_input::{CapturedEdge, Watermark, windows::Source},
    input::{
        InputBackend,
        windows::{WindowInput, game_writer::GameWriter},
    },
    recovery::Lease,
};
use crate::acapella::{
    assist_input::{InputError, Token},
    game_collision::Error as GateError,
    input::{
        game_accepted::Writer,
        game_final::{EndReason, FinalReceipt, StorageError},
        game_wire::{
            Command, Endpoint, Error as WireError, Identity, Reply, Request, TransportStatus,
        },
    },
};
#[cfg(windows)]
use pianino_assist::majestic::Layout;
use std::fmt;
#[cfg(windows)]
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

const CLEANUP_NS: u64 = 2_000_000_000;
#[cfg(windows)]
const CLEANUP_POLL: Duration = Duration::from_millis(20);

#[cfg(windows)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ready {
    token: Token,
    watermark: Watermark,
}

#[cfg(windows)]
impl Ready {
    pub fn token(self) -> Token {
        self.token
    }
    pub fn watermark(self) -> Watermark {
        self.watermark
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Final {
    reply: Reply,
    receipt: FinalReceipt,
    persistence_error: Option<String>,
}

impl Final {
    pub fn reply(&self) -> Reply {
        self.reply
    }
    pub fn receipt(&self) -> FinalReceipt {
        self.receipt
    }
    pub fn program_clean(&self) -> bool {
        self.receipt.program_clean()
    }
    pub fn lease_clean(&self) -> bool {
        self.receipt.lease_clean()
    }
    pub fn persistence_error(&self) -> Option<&str> {
        self.persistence_error.as_deref()
    }
}

#[cfg(windows)]
#[derive(Debug)]
pub(crate) struct ArmError {
    message: String,
    lease_clean: bool,
    persistence_error: Option<String>,
}

#[cfg(windows)]
impl ArmError {
    pub fn lease_clean(&self) -> bool {
        self.lease_clean
    }
    pub fn persistence_error(&self) -> Option<&str> {
        self.persistence_error.as_deref()
    }
}

#[cfg(windows)]
impl fmt::Display for ArmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)?;
        if let Some(error) = &self.persistence_error {
            write!(
                f,
                " Клавиши не отправлялись, но завершение подготовки не сохранено: {error}"
            )
        } else if self.lease_clean {
            f.write_str(" Клавиши не отправлялись; запись этой подготовки закрыта.")
        } else {
            Ok(())
        }
    }
}

#[cfg(windows)]
impl std::error::Error for ArmError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Closed,
    Wire(WireError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => f.write_str("Игровой владелец уже завершён."),
            Self::Wire(error) => write!(f, "Игровая команда отклонена: {error:?}."),
        }
    }
}

impl std::error::Error for Error {}

// These private boundaries let tests exercise the actual lifetime code
// without constructing native capture provenance or sending real input.
trait CaptureBoundary {
    fn token(&self) -> Token;
    fn healthy(&self) -> bool;
    fn stop(&self, expected: Token) -> Result<(), InputError>;
}

trait DurableLease {
    fn finish(&mut self) -> Result<(), String>;
}

#[cfg(windows)]
impl DurableLease for Lease {
    fn finish(&mut self) -> Result<(), String> {
        Lease::finish(self, true).map_err(str::to_owned)
    }
}

#[cfg(windows)]
struct NativeCapture {
    source: Source,
    target: WindowInput,
}

#[cfg(windows)]
impl CaptureBoundary for NativeCapture {
    fn token(&self) -> Token {
        self.source.token()
    }
    fn healthy(&self) -> bool {
        self.source.status().is_ok() && self.target.target_current()
    }
    fn stop(&self, expected: Token) -> Result<(), InputError> {
        self.source.stop(expected)
    }
}

struct Lifecycle<C: CaptureBoundary, W: Writer, L: DurableLease> {
    generation: u64,
    token: Token,
    capture: C,
    endpoint: Endpoint<W>,
    // Last field: keep the interlock until capture and output have retired.
    lease: L,
    faulted: bool,
    finalized: Option<Final>,
}

impl<C: CaptureBoundary, W: Writer, L: DurableLease> Lifecycle<C, W, L> {
    fn binding_current(&self) -> bool {
        self.generation != 0
            && self.token.session() == self.generation
            && self.capture.token() == self.token
            && self.endpoint.identity() == Identity::from_token(self.token)
    }

    fn apply(&mut self, request: Request, clock: impl FnMut() -> u64) -> Result<Reply, Error> {
        if self.finalized.is_some() {
            return Err(Error::Closed);
        }
        let reply = self.endpoint.apply(request, clock).map_err(Error::Wire)?;
        if reply.snapshot().terminal()
            || matches!(request.command(), Command::Stop | Command::Cleanup)
        {
            self.faulted = true;
        }
        Ok(reply)
    }

    fn terminal(
        &mut self,
        mut reason: EndReason,
        requested_deadline_ns: u64,
        mut clock: impl FnMut() -> u64,
        mut pause: impl FnMut(),
    ) -> Final {
        if let Some(finalized) = &self.finalized {
            return finalized.clone();
        }
        let bound = self.binding_current();
        if !bound || reason == EndReason::Normal && (self.faulted || !self.capture.healthy()) {
            reason = EndReason::Fault;
        }
        // No synthetic wire Stop and no sequence consumption. The live
        // Source remains present throughout every guarded cleanup attempt.
        self.endpoint.stop();
        if self.capture.stop(self.token).is_err() {
            reason = EndReason::Fault;
        }
        let started = clock();
        let maximum = started.saturating_add(CLEANUP_NS);
        let deadline = requested_deadline_ns.min(maximum);
        let mut reply = if !bound || deadline == 0 {
            reason = EndReason::Fault;
            // A zero cleanup budget produces a terminal observation without
            // attempting any Up. This does not borrow a replacement Source.
            let at = started.max(1);
            self.endpoint
                .interrupt(at, || at)
                .expect("nonzero terminal observation")
        } else {
            self.endpoint
                .interrupt(deadline, &mut clock)
                .expect("nonzero cleanup deadline")
        };
        while bound
            && deadline != 0
            && reply.snapshot().possible_owned() != 0
            && reply.snapshot().boundary() != Err(GateError::CaptureUnknown)
            && reply.snapshot().transport() == TransportStatus::Current
            && clock() < deadline
        {
            pause();
            reply = self
                .endpoint
                .interrupt(deadline, &mut clock)
                .expect("nonzero cleanup deadline");
        }
        if reason == EndReason::Normal {
            // Capture may be revoked after the pre-stop health check. Only
            // our own expected Stop remains a normal terminal boundary;
            // empty ownership alone cannot turn lost observation into a
            // healthy musical completion. Delivery/lease facts stay separate.
            let stopped_normally = matches!(
                reply.snapshot().boundary(),
                Ok(()) | Err(GateError::Boundary(InputError::Stopped))
            );
            if !stopped_normally || reply.snapshot().transport() != TransportStatus::Current {
                reason = EndReason::Fault;
            }
        }
        let remaining = self.endpoint.possible_owned();
        let same_owner = bound
            && self.binding_current()
            && matches!(reply, Reply::State(state)
                if state.identity() == Identity::from_token(self.token)
                    && state.snapshot().terminal()
                    && state.snapshot().possible_owned() == remaining);
        // Runtime ownership, never Human held state or a received wire mask,
        // determines whether this child may attempt the sole CLEAN write.
        let commit = (same_owner && remaining == 0).then(|| self.lease.finish());
        let persistence_error = commit
            .as_ref()
            .and_then(|result| result.as_ref().err())
            .cloned();
        let lease = commit.map(|result| result.map_err(|_| StorageError::CommitFailed));
        let receipt = FinalReceipt::from_terminal_owner(
            self.generation,
            self.token,
            reason,
            remaining,
            lease,
        )
        .expect("immutable child binding and guarded clean commit");
        let finalized = Final {
            reply,
            receipt,
            persistence_error,
        };
        self.finalized = Some(finalized.clone());
        finalized
    }
}

/// Prepared/ARM admission belongs to the G9H1 child loop. That loop calls
/// this constructor only after exact generation-bound ARM validation. This
/// wrapper exposes neither its Source nor its writer/ownership endpoint.
#[cfg(windows)]
pub(crate) struct Owner {
    lifecycle: Lifecycle<NativeCapture, GameWriter, Lease>,
    origin: Instant,
    ready: Ready,
}

#[cfg(windows)]
impl Owner {
    pub fn arm(
        root: &Path,
        target: WindowInput,
        mapping: &Layout,
        generation: LaunchGeneration,
    ) -> Result<Self, ArmError> {
        let mut lease = Lease::begin(root).map_err(|message| ArmError {
            message: message.into(),
            lease_clean: false,
            persistence_error: None,
        })?;
        let origin = Instant::now();
        let prepared = (|| -> Result<_, String> {
            let mut source = Source::start_retained(&target, mapping, generation.id(), origin)
                .map_err(|error| error.to_string())?;
            let token = source.token();
            let mut edges = Vec::with_capacity(crate::acapella::assist_input::QUEUE_CAPACITY + 1);
            let watermark = source
                .drain_into(token, &mut edges)
                .map_err(|error| error.to_string())?;
            if !edges.is_empty() || watermark.token() != token || token.session() != generation.id()
            {
                return Err("Наблюдение изменилось до готовности игрового владельца.".into());
            }
            let output = source
                .take_game_output()
                .map_err(|error| error.to_string())?
                .ok_or("Программный владелец уже получен.")?;
            let endpoint = Endpoint::new(output);
            if endpoint.identity() != Identity::from_token(token) {
                return Err("Программный владелец относится к другому наблюдению.".into());
            }
            Ok((
                NativeCapture { source, target },
                endpoint,
                Ready { token, watermark },
            ))
        })();
        match prepared {
            Ok((capture, endpoint, ready)) => Ok(Self {
                lifecycle: Lifecycle {
                    generation: generation.id(),
                    token: ready.token,
                    capture,
                    endpoint,
                    lease,
                    faulted: false,
                    finalized: None,
                },
                origin,
                ready,
            }),
            Err(message) => {
                // Only construction/readiness operations were reachable;
                // no request or program send escaped this private factory.
                // Never run this branch when Lease::begin itself refused an
                // old ACTIVE marker or somebody else's exclusive handle.
                let closed = lease.finish(true).map_err(str::to_owned);
                Err(ArmError {
                    message,
                    lease_clean: closed.is_ok(),
                    persistence_error: closed.err(),
                })
            }
        }
    }

    pub fn ready(&self) -> Ready {
        self.ready
    }
    pub fn origin(&self) -> Instant {
        self.origin
    }
    pub fn elapsed_ns(&self) -> Result<u64, InputError> {
        elapsed(self.origin)
    }
    pub fn apply(&mut self, request: Request) -> Result<Reply, Error> {
        let origin = self.origin;
        let mut clock_failed = false;
        let reply = self.lifecycle.apply(request, || match elapsed(origin) {
            Ok(now) => now,
            Err(_) => {
                clock_failed = true;
                u64::MAX
            }
        });
        if clock_failed {
            // A late clock failure cannot erase an actual Accepted fact in
            // the reply. Freeze subsequent output independently instead.
            self.lifecycle.faulted = true;
            self.lifecycle.endpoint.stop();
            let _ = self.lifecycle.capture.stop(self.ready.token);
        }
        reply
    }
    pub fn drain_capture(
        &mut self,
        edges: &mut Vec<CapturedEdge>,
    ) -> Result<Watermark, InputError> {
        if self.lifecycle.finalized.is_some() {
            edges.clear();
            return Err(InputError::Stopped);
        }
        let result = self
            .lifecycle
            .capture
            .source
            .drain_into(self.ready.token, edges);
        if result.is_err() {
            self.lifecycle.faulted = true;
            self.lifecycle.endpoint.stop();
            let _ = self.lifecycle.capture.stop(self.ready.token);
        }
        result
    }
    pub fn terminal(&mut self, reason: EndReason, deadline_ns: u64) -> Final {
        let origin = self.origin;
        self.lifecycle.terminal(
            reason,
            deadline_ns,
            || elapsed(origin).unwrap_or(u64::MAX),
            || thread::sleep(CLEANUP_POLL),
        )
    }
}

#[cfg(windows)]
impl Drop for Owner {
    fn drop(&mut self) {
        if self.lifecycle.finalized.is_none() {
            let deadline = elapsed(self.origin)
                .unwrap_or(u64::MAX)
                .saturating_add(CLEANUP_NS);
            let _ = self.terminal(EndReason::Fault, deadline);
        }
    }
}

#[cfg(windows)]
fn elapsed(origin: Instant) -> Result<u64, InputError> {
    let elapsed = Instant::now()
        .checked_duration_since(origin)
        .ok_or(InputError::ClockReversed)?;
    u64::try_from(elapsed.as_nanos()).map_err(|_| InputError::ClockReversed)
}

#[cfg(test)]
mod tests;
