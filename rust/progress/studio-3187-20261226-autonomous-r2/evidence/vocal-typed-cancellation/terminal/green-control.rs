#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Preparing,
    AwaitingStart,
    Running(Stage),
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub phase: Phase,
    pub frame: u64,
    pub duration: u64,
    pub voice_held: bool,
    pub midi_done: bool,
    pub audio: State,
    pub audio_faults: Faults,
    pub signal_peak: u16,
    pub waiting: bool,
    pub seeking: bool,
    pub chord: Option<(usize, usize)>,
    pub chord_keys: Option<ChordKeys>,
    pub continuous_cue: Option<ContinuousCue>,
    pub timing: Option<TimingStats>,
    pub start_timing: StartTiming,
    pub cleanup_confirmed: bool,
    pub cleanup_failures: u32,
    pub receipt_saved: Option<bool>,
    pub error: Option<String>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            phase: Phase::Preparing,
            frame: 0,
            duration: 0,
            voice_held: false,
            midi_done: false,
            audio: State::Ready,
            audio_faults: Faults::default(),
            signal_peak: 0,
            waiting: false,
            seeking: false,
            chord: None,
            chord_keys: None,
            continuous_cue: None,
            timing: None,
            start_timing: StartTiming::default(),
            cleanup_confirmed: true, // No resources have been started.
            cleanup_failures: 0,
            receipt_saved: None,
            error: None,
        }
    }
}

impl Snapshot {
    fn urgent_change(&self, previous: &Self) -> bool {
        self.phase != previous.phase
            || self.duration != previous.duration
            || self.voice_held != previous.voice_held
            || self.midi_done != previous.midi_done
            || self.audio != previous.audio
            || self.audio_faults != previous.audio_faults
            || self.waiting != previous.waiting
            || self.seeking != previous.seeking
            || self.chord != previous.chord
            || self.chord_keys != previous.chord_keys
            || self.continuous_cue != previous.continuous_cue
            || self.start_timing != previous.start_timing
            || self.cleanup_confirmed != previous.cleanup_confirmed
            || self.cleanup_failures != previous.cleanup_failures
            || self.receipt_saved != previous.receipt_saved
            || self.error != previous.error
            || self.timing.map(|t| t.deadline_failed) != previous.timing.map(|t| t.deadline_failed)
    }

    fn publish_due(&self, previous: &Self, elapsed: Duration) -> bool {
        self.urgent_change(previous) || self != previous && elapsed >= PROGRESS_INTERVAL
    }

    fn confirm_finalization(&mut self, marker: &Result<(), String>) {
        if let Err(error) = marker {
            self.cleanup_confirmed = false;
            if self.error.is_none() {
                self.error = Some(error.clone());
            }
        }
    }

    fn control_phase(&self) -> ControlPhase {
        match self.phase {
            Phase::AwaitingStart => ControlPhase::AwaitingStart,
            Phase::Running(Stage::Paused) if self.seeking => ControlPhase::Seeking,
            Phase::Running(stage) => ControlPhase::from_stage(stage),
            _ => ControlPhase::Unavailable,
        }
    }
}

struct Control {
    gate: Arc<StartGate>,
    cancel: Arc<AtomicBool>,
    commands: CommandGate,
    input_cancel: Mutex<Option<CancelHandle>>,
    failure: Mutex<Option<&'static str>>,
    parent_clean: AtomicBool,
    input_clean: AtomicBool,
    snapshot: Mutex<Snapshot>,
    scan: Arc<ScanProgress>,
}

impl Control {
    fn check_generation(&self, session: u64) -> Result<(), OperationError> {
        if !self.gate.is_current(session) {
            return Err(OperationError::Cancelled);
        }
        OperationError::check_stop(&self.cancel)
    }

    fn check_completion_generation(&self, session: u64) -> Result<(), OperationError> {
        if self.gate.is_current(session) {
            Ok(())
        } else {
            Err(OperationError::Cancelled)
        }
    }

    fn operation_result<T>(
        &self,
        reason: &Cell<EndReason>,
        result: Result<T, OperationError>,
    ) -> Result<Option<T>, String> {
        match result {
            // A successful value may be the sole Armed/Performance owner.
            // Transfer it before checking UI failure; its caller must retain
            // it through the ordinary acknowledged cleanup path.
            Ok(value) => Ok(Some(value)),
            Err(OperationError::Cancelled) => {
                reason.set(EndReason::Cancelled);
                self.reported_result(reason, Ok(()))?;
                Ok(None)
            }
            Err(OperationError::Fault(error)) => {
                if matches!(
                    reason.get(),
                    EndReason::Completed | EndReason::Cancelled | EndReason::StopKey
                ) {
                    reason.set(EndReason::TransportFailure);
                }
                Err(error)
            }
        }
    }

    fn reported_result(
        &self,
        reason: &Cell<EndReason>,
        result: Result<(), String>,
    ) -> Result<(), String> {
        result?;
        if let Some(error) = *self.failure.lock().unwrap_or_else(|e| e.into_inner()) {
            reason.set(EndReason::UiUnavailable);
            return Err(error.into());
        }
        Ok(())
    }

    fn publish(&self, mut snapshot: Snapshot) {
        // Parent-side cleanup cannot certify a Down whose helper ACK
        // was lost. Never expose aggregate success before both owners.
        let input_clean = self.input_clean.load(Ordering::Acquire);
        let audio_clean = self.parent_clean.load(Ordering::Acquire);
        snapshot.cleanup_confirmed &= input_clean && audio_clean;
        if snapshot.phase == Phase::Closed {
            // A panic may leave the last sampled indicator stale. Clear
            // each only when its actual independent owner confirms Stop.
            if input_clean {
                snapshot.voice_held = false;
            }
            if audio_clean {
                snapshot.signal_peak = 0;
            }
        }
        self.commands.publish_phase(snapshot.control_phase());
        *self.snapshot.lock().unwrap_or_else(|e| e.into_inner()) = snapshot;
    }

    fn read(&self) -> Snapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    fn stop(&self) {
        self.commands.stop();
        self.gate.cancel();
        self.cancel.store(true, Ordering::Release);
        if let Some(cancel) = &*self.input_cancel.lock().unwrap_or_else(|e| e.into_inner()) {
            cancel.cancel();
        }
    }

    fn install_input_cancel(&self, cancel: CancelHandle) {
        self.input_clean.store(false, Ordering::Release);
        let mut slot = self.input_cancel.lock().unwrap_or_else(|e| e.into_inner());
        if self.cancelled() {
            cancel.cancel();
        }
        *slot = Some(cancel);
    }

    fn fail(&self, reason: &'static str) {
        self.failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert(reason);
        self.stop();
    }

    fn startup_failed(&self, error: StartFailure) -> Result<(), String> {
        self.input_clean
            .store(error.cleanup_confirmed, Ordering::Release);
        let result = Err(error.message);
        self.complete_if_open(&result);
        result
    }

    // Even preparation errors and cancellation before arm must publish
    // a terminal snapshot. Never claim reset after losing an armed owner.
    fn complete_if_open(&self, result: &Result<(), String>) {
        self.stop();
        let mut snapshot = self.read();
        if snapshot.phase == Phase::Closed {
            return;
        }
        snapshot.phase = Phase::Closed;
        snapshot.waiting = false;
        snapshot.seeking = false;
        snapshot.chord_keys = None;
        snapshot.continuous_cue = None;
        snapshot.audio = if self.parent_clean.load(Ordering::Acquire) {
            State::Stopped
        } else {
            State::Failed
        };
        snapshot.error = result.as_ref().err().cloned();
        self.publish(snapshot);
    }
}
