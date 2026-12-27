//! Retain queue work across Stop, replacement and library close. The window
//! thread only joins exited owners; final drain runs after the message pump.
use super::{Deck, Player, Track, reader::Sources};
use crate::runtime::ShutdownError;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FailureKind {
    Read,
    Preparation,
    Verification,
    Publication,
    ReaderPanic,
    Output,
    OutputPanic,
}

pub(super) struct Failure {
    pub generation: u64,
    pub kind: FailureKind,
    pub message: String,
}

/// Replies may be discarded, but a failed read still belongs to the captured
/// queue request. This channel carries no UI or publication authority.
#[derive(Clone, Default)]
pub(super) struct Failures(Arc<Mutex<Vec<Failure>>>);
impl Failures {
    pub fn record(&self, generation: u64, kind: FailureKind, message: String) {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(Failure {
                generation,
                kind,
                message,
            });
    }
    fn take(&self) -> Vec<Failure> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(|p| p.into_inner()))
    }
}

pub(super) struct Next {
    pub generation: u64,
    pub automatic: bool,
    pub sources: Sources,
    pub ids: Vec<u64>,
}

pub(super) struct Performance {
    pub identity: (u64, [u8; 32]),
    pub mode: pianino_neon::performance_mode::Mode,
}

#[derive(Default)]
pub(super) struct Ownership {
    pub generation: u64,
    pub retired: Option<(u64, Player)>,
    pub next: Option<Next>,
    pub ready: Option<(u64, Track)>,
    pub loading_generation: Option<u64>,
    pub closing: bool,
    pub library_close: bool,
    pub performance_after_close: Option<Performance>,
    pub reader_failures: Failures,
    pub failures: Vec<Failure>,
    pub starts: u64,
}
impl Ownership {
    pub fn advance(&mut self) -> Result<u64, String> {
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or("Слишком много действий очереди.")?;
        Ok(self.generation)
    }
    pub fn retire(&mut self, generation: u64, mut player: Player) {
        assert!(
            self.retired.is_none(),
            "queue cannot replace an owned output"
        );
        player.request_shutdown();
        self.retired = Some((generation, player));
    }
    fn output(&mut self, blocking: bool) -> Option<Failure> {
        if !self
            .retired
            .as_ref()
            .is_some_and(|(_, player)| blocking || !player.shutdown_pending())
        {
            return None;
        }
        let (generation, mut player) = self.retired.take().unwrap();
        let (kind, message) = match player.finish_shutdown() {
            Ok(()) => return None,
            Err(ShutdownError::Output(message)) => (FailureKind::Output, message),
            Err(ShutdownError::WorkerPanic) => (
                FailureKind::OutputPanic,
                "Прослушивание очереди аварийно завершилось.".into(),
            ),
        };
        Some(Failure {
            generation,
            kind,
            message,
        })
    }
}

impl Deck {
    /// Covers hidden playback, queued preparation, cancelled reads and output
    /// retirement. An idle persistent lane by itself does not block commands.
    pub fn busy(&self) -> bool {
        self.active.is_some()
            || self.loading.is_some()
            || self.info.is_some()
            || self.play_lane.busy()
            || self.info_lane.busy()
            || self.ownership.retired.is_some()
            || self.ownership.next.is_some()
            || self.ownership.ready.is_some()
            || self.ownership.closing
    }
    pub fn closing(&self) -> bool {
        self.ownership.closing
    }
    pub(super) fn pending_play(&self) -> bool {
        self.loading.is_some() || self.ownership.next.is_some() || self.ownership.ready.is_some()
    }
    pub(super) fn outputs_owned(&self) -> bool {
        self.active.is_some() || self.ownership.retired.is_some()
    }
    pub(super) fn stopped_owners(&self) -> bool {
        self.ownership.retired.is_none()
            && !self.play_lane.shutdown_pending()
            && !self.info_lane.shutdown_pending()
    }
    pub(super) fn prepare_next(&mut self) -> Result<(), String> {
        if self.closing() || self.ownership.retired.is_some() || self.play_lane.busy() {
            return Ok(());
        }
        if let Some(next) = self.ownership.next.take() {
            if next.generation != self.ownership.generation {
                return Ok(());
            }
            self.ownership.loading_generation = Some(next.generation);
            match next.sources.pick(next.ids, &mut self.play_lane) {
                Ok(task) => self.loading = Some(task),
                Err(message) => {
                    self.ownership.loading_generation = None;
                    self.ownership.failures.push(Failure {
                        generation: next.generation,
                        kind: FailureKind::Preparation,
                        message: message.clone(),
                    });
                    return Err(message);
                }
            }
        }
        Ok(())
    }
    pub(super) fn reap(&mut self, blocking: bool) {
        if let Some(failure) = self.ownership.output(blocking) {
            // A normal end cannot advance the queue if output teardown failed.
            // An independently requested Play/Next remains the newer intent.
            let automatic = self
                .ownership
                .next
                .as_ref()
                .is_some_and(|next| next.automatic);
            if automatic || failure.generation == self.ownership.generation {
                self.ownership.next = None;
                self.ownership.ready = None;
                self.phase = super::Phase::Error;
                self.notice(failure.message.clone(), true);
            }
            self.ownership.failures.push(failure);
        }
        if blocking {
            self.play_lane.finish_shutdown();
            self.info_lane.finish_shutdown();
        } else {
            self.play_lane.poll_shutdown();
            self.info_lane.poll_shutdown();
        }
        for failure in self
            .play_lane
            .take_failures()
            .into_iter()
            .chain(self.info_lane.take_failures())
        {
            self.ownership.failures.push(Failure {
                generation: 0,
                kind: FailureKind::ReaderPanic,
                message: failure.message,
            });
        }
        self.ownership
            .failures
            .extend(self.ownership.reader_failures.take());
    }
    pub(super) fn request_shutdown(&mut self) {
        self.halt();
        self.info = None;
        self.ownership.closing = true;
        self.play_lane.request_shutdown();
        self.info_lane.request_shutdown();
    }
    pub(super) fn drain(&mut self) {
        self.ownership.library_close = false;
        self.ownership.performance_after_close = None;
        self.request_shutdown();
        self.reap(true);
    }
}

impl Drop for Deck {
    fn drop(&mut self) {
        // Product callers keep a closing Deck until all owners joined. This
        // fallback is for construction failure and post-pump App destruction.
        self.drain();
    }
}
