//! Product owner for one frozen fixed-Assist helper. Preparation never arms
//! output. Start belongs to the retained foreground target and the current
//! visible command ticket; only the outer UI supplies progress heartbeats.
#![cfg_attr(not(windows), allow(dead_code))]
#[cfg(any(windows, test))]
use super::commands::UiCommand;
use super::{
    commands::{CommandGate, ControlPhase},
    game_performance::payload::Summary,
    input::game_supervisor::performance::{Finished, Progress},
};
use pianino_preview::practice::ReviewOutcome;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub mod archive;
pub mod guide;

#[cfg(windows)]
mod runtime;
#[cfg(windows)]
pub use runtime::{Job, Request, UiHandle};

const SOURCE_CHANGED: &str = "Исходная партия или настройки изменились. Исполнение остановлено.";
const UI_STALE: &str = "Студия перестала подтверждать текущий игровой сеанс.";
const HEARTBEAT_AGE: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Preparing,
    AwaitingStart,
    Arming,
    Playing,
    Cleaning,
    Closed,
}
impl Phase {
    fn controls(self) -> ControlPhase {
        match self {
            Self::AwaitingStart => ControlPhase::AwaitingStart,
            // This fixed source is continuous. Until a separate pause
            // protocol exists, no UI command may claim pause or seek.
            _ => ControlPhase::Unavailable,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Terminal {
    /// ARM was never sent; no performance or output lease was owned.
    NotStarted,
    /// Exact independently validated observation from this helper.
    Returned(Arc<Finished>),
    /// ARM may have reached the child, but no matching final was received.
    Unconfirmed,
}
impl Terminal {
    pub fn cleanup_confirmed(&self) -> bool {
        match self {
            Self::NotStarted => true,
            Self::Returned(result) => {
                result.program_clean() && result.lease_clean() && !result.storage_error()
            }
            Self::Unconfirmed => false,
        }
    }
    pub fn completed(&self) -> bool {
        matches!(self, Self::Returned(result) if result.outcome() == ReviewOutcome::Completed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub summary: Summary,
    pub phase: Phase,
    /// The child acknowledged ARM for this attempt. Retained through cleanup
    /// even when no UI poll happens to observe the short Playing phase.
    pub started: bool,
    pub progress: Option<Progress>,
    pub terminal: Option<Terminal>,
    pub error: Option<String>,
    pub review: archive::Publication,
}
impl Snapshot {
    fn new(summary: Summary) -> Self {
        Self {
            summary,
            phase: Phase::Preparing,
            started: false,
            progress: None,
            terminal: None,
            error: None,
            review: archive::Publication::Unavailable,
        }
    }
    pub fn cleanup_confirmed(&self) -> bool {
        self.phase == Phase::Closed
            && self
                .terminal
                .as_ref()
                .is_some_and(Terminal::cleanup_confirmed)
    }
    pub fn completed(&self) -> bool {
        self.terminal.as_ref().is_some_and(Terminal::completed)
    }

    /// A saved archive is a navigation target only after a returned child
    /// result and confirmed cleanup. The UI must additionally join its Job
    /// before leaving the retained game owner. Partial saved attempts remain
    /// viewable; this grants no playback, input or completed-rank authority.
    pub fn saved_review(&self) -> Option<&crate::review_archive::Receipt> {
        if !self.cleanup_confirmed() || !matches!(self.terminal, Some(Terminal::Returned(_))) {
            return None;
        }
        match &self.review {
            archive::Publication::Saved { receipt, .. } => Some(receipt),
            _ => None,
        }
    }

    pub fn saved_review_plan_digest(&self) -> Option<[u8; 32]> {
        self.saved_review()?;
        match self.review {
            archive::Publication::Saved { plan_digest, .. } => Some(plan_digest),
            _ => None,
        }
    }
}

/// One coalesced pulse; no queue can keep a stalled UI alive. The worker
/// may forward it once and only while the original UI timestamp is fresh.
#[derive(Default)]
struct Heartbeat {
    pending: Option<Instant>,
    last: Option<Instant>,
}
impl Heartbeat {
    fn publish(&mut self, now: Instant) -> Result<(), &'static str> {
        if self.last.is_some_and(|last| now <= last) {
            return Err(UI_STALE);
        }
        self.last = Some(now);
        self.pending = Some(now);
        Ok(())
    }
    fn take(&mut self, now: Instant) -> Result<Option<Instant>, &'static str> {
        let Some(issued) = self.pending.take() else {
            return Ok(None);
        };
        if now
            .checked_duration_since(issued)
            .is_none_or(|age| age > HEARTBEAT_AGE)
        {
            return Err(UI_STALE);
        }
        Ok(Some(issued))
    }
}

struct Control {
    digest: [u8; 32],
    cancelled: AtomicBool,
    commands: CommandGate,
    heartbeat: Mutex<Heartbeat>,
    failure: Mutex<Option<String>>,
    snapshot: Mutex<Snapshot>,
    #[cfg(windows)]
    cancellation: Mutex<Option<super::input::game_supervisor::performance::CancelHandle>>,
}
impl Control {
    fn new(summary: Summary) -> Result<Self, &'static str> {
        Ok(Self {
            digest: summary.digest,
            cancelled: AtomicBool::new(false),
            commands: CommandGate::new()?,
            heartbeat: Mutex::new(Heartbeat::default()),
            failure: Mutex::new(None),
            snapshot: Mutex::new(Snapshot::new(summary)),
            #[cfg(windows)]
            cancellation: Mutex::new(None),
        })
    }
    fn stopped(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    fn stop(&self) {
        self.commands.stop();
        self.cancelled.store(true, Ordering::Release);
        #[cfg(windows)]
        if let Some(cancel) = &*self.cancellation.lock().unwrap_or_else(|e| e.into_inner()) {
            cancel.cancel();
        }
    }
    fn fail(&self, reason: impl Into<String>) {
        self.failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(|| reason.into());
        self.stop();
    }
    fn pulse(&self, current: [u8; 32], now: Instant) -> Result<(), &'static str> {
        if self.stopped() {
            return Err("Игровой Assist уже остановлен.");
        }
        if current != self.digest {
            self.fail(SOURCE_CHANGED);
            return Err(SOURCE_CHANGED);
        }
        let result = self
            .heartbeat
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .publish(now);
        if let Err(reason) = result {
            self.fail(reason);
        }
        result
    }
    fn read(&self) -> Snapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    fn phase(&self, phase: Phase) {
        self.commands.publish_phase(phase.controls());
        self.snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .phase = phase;
    }
    fn playing(&self) {
        self.commands.publish_phase(Phase::Playing.controls());
        let mut snapshot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        snapshot.phase = Phase::Playing;
        snapshot.started = true;
    }
    fn close(&self, terminal: Terminal, error: Option<String>) {
        self.stop();
        let mut snapshot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if let Terminal::Returned(result) = &terminal {
            snapshot.progress = Some(result.progress());
        }
        snapshot.phase = Phase::Closed;
        snapshot.terminal = Some(terminal);
        snapshot.error = self
            .failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .or(error);
    }
}

#[cfg(test)]
mod tests;
