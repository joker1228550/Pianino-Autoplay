//! B09.3c: one Windows owner for prepared audio, explicit target,
//! transport commands and cleanup. COM and keyboard ownership stay on this
//! worker. CI does not activate this path against a real game.

use super::{
    audio::analysis::{ScanDisplay, ScanProgress},
    binding::{Binding, SongIdentity},
    input::{
        InputBackend,
        windows::{Selection, WindowInput},
    },
    launch::Stage,
    live_input::{Command, Controls, Notes, voice_still_down},
    manual_sync::ChordKeys,
    performance::{Monotonic, StartTiming},
    profile::{Mode, Profile},
    receipt::{EndReason, Receipt},
    recovery::Lease,
    scheduler::TimingStats,
    session_plan::arm_windows,
};
use crate::keys::Mapping;
use pianino_assist::majestic::Review;
use pianino_output::{StartGate, State};
use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_millis(5);
const ARMED_HEALTH_INTERVAL: Duration = Duration::from_millis(50);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(30);
const WAIT: Duration = Duration::from_secs(120);
const RETRY: Duration = Duration::from_millis(250);

fn armed_health_due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|last| now.saturating_duration_since(last) >= ARMED_HEALTH_INTERVAL)
}

fn guarded<T>(operation: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    // Do not export arbitrary panic payloads. The caller retains the
    // actual resource owner and takes the ordinary confirmed Stop path.
    catch_unwind(AssertUnwindSafe(operation))
        .unwrap_or_else(|_| Err("Авария рабочего потока P09.".into()))
}

fn observe_unwind<T>(
    reason: &Cell<EndReason>,
    operation: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(operation)).unwrap_or_else(|_| {
        reason.set(EndReason::WorkerPanic);
        Err("Авария рабочего потока P09.".into())
    })
}

pub struct Request {
    pub diagnostic_root: PathBuf,
    pub expected: SongIdentity,
    pub binding: Binding,
    pub profile: Profile,
    pub review: Arc<Review>,
    pub mapping: Mapping,
    pub target: Selection,
    pub authorized: bool,
}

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
    pub signal_peak: u16,
    pub waiting: bool,
    pub chord: Option<(usize, usize)>,
    pub chord_keys: Option<ChordKeys>,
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
            signal_peak: 0,
            waiting: false,
            chord: None,
            chord_keys: None,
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
            || self.waiting != previous.waiting
            || self.chord != previous.chord
            || self.chord_keys != previous.chord_keys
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
}

struct Control {
    gate: Arc<StartGate>,
    cancel: Arc<AtomicBool>,
    snapshot: Mutex<Snapshot>,
    scan: Arc<ScanProgress>,
}

impl Control {
    fn publish(&self, snapshot: Snapshot) {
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
        self.gate.cancel();
        self.cancel.store(true, Ordering::Release);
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
        snapshot.chord_keys = None;
        snapshot.audio = if snapshot.cleanup_confirmed {
            State::Stopped
        } else {
            State::Failed
        };
        snapshot.error = result.as_ref().err().cloned();
        self.publish(snapshot);
    }
}

pub struct Job {
    control: Arc<Control>,
    thread: Option<JoinHandle<Result<(), String>>>,
}

impl Job {
    pub fn start(request: Request) -> Result<Self, String> {
        if !request.authorized {
            return Err("Нужен явный допуск выбранной цели и разрешённого режима.".into());
        }
        let gate = Arc::new(StartGate::new());
        let session = gate.request();
        let control = Arc::new(Control {
            gate,
            cancel: Arc::new(AtomicBool::new(false)),
            snapshot: Mutex::new(Snapshot::default()),
            scan: Arc::new(ScanProgress::default()),
        });
        let owner = Arc::clone(&control);
        let thread = thread::Builder::new()
            .name("p09-performance".into())
            .spawn(move || {
                let reason = Cell::new(EndReason::PreparationFailure);
                let root = request.diagnostic_root.clone();
                // Acquire on the worker, before opening any endpoint.
                let mut lease = match Lease::begin(&root) {
                    Ok(lease) => lease,
                    Err(error) => {
                        let result = Err(error.into());
                        owner.complete_if_open(&result);
                        return result;
                    }
                };
                let mode = request.profile.mode;
                let monitor = request.profile.monitor.is_some();
                let offset_ms = request.binding.settings.offset_ms;
                let correction_ms = request.profile.correction_ms;
                let result = observe_unwind(&reason, || run(request, session, &owner, &reason));
                owner.complete_if_open(&result);
                let mut snapshot = owner.read();
                // Do not mark an error or unconfirmed cleanup as a completed
                // performance, even if a final frame was reached.
                let end = if result.is_err() && reason.get() == EndReason::Completed {
                    EndReason::TransportFailure
                } else {
                    reason.get()
                };
                let receipt = Receipt {
                    mode,
                    monitor,
                    offset_ms,
                    correction_ms,
                    reason: end,
                    frame: snapshot.frame,
                    duration: snapshot.duration,
                    cleanup_confirmed: snapshot.cleanup_confirmed,
                    cleanup_failures: snapshot.cleanup_failures,
                    start: snapshot.start_timing,
                    timing: snapshot.timing,
                };
                snapshot.receipt_saved = Some(receipt.save(&root).is_ok());
                let marker = lease.finish(snapshot.cleanup_confirmed);
                if snapshot.cleanup_confirmed && marker.is_err() {
                    snapshot.error =
                        Some("Очистка подтверждена, но маркер P09 не обновлён.".into());
                }
                owner.publish(snapshot);
                result.and_then(|()| marker.map_err(str::to_owned))
            })
            .map_err(|_| "Не удалось создать рабочий поток выступления.")?;
        Ok(Self {
            control,
            thread: Some(thread),
        })
    }

    pub fn snapshot(&self) -> Snapshot {
        self.control.read()
    }

    pub fn preparation_progress(&self, snapshot: &Snapshot) -> Option<ScanDisplay> {
        if snapshot.phase != Phase::Preparing || self.control.cancelled() {
            return None;
        }
        self.control.scan.display()
    }

    pub fn stopping(&self) -> bool {
        self.control.cancelled()
    }

    pub fn stop(&self) {
        self.control.stop();
        if let Some(worker) = &self.thread {
            // A token also covers Stop arriving immediately before park.
            worker.thread().unpark();
        }
    }

    pub fn finished(&self) -> bool {
        self.thread.as_ref().is_some_and(JoinHandle::is_finished)
    }

    /// The UI calls this only after finished(). Cleanup failure in the
    /// active loop keeps its owner alive for retry instead of permitting
    /// another performance with a possibly held voice.
    pub fn finish(mut self) -> Result<(), String> {
        self.thread
            .take()
            .expect("finished session")
            .join()
            .unwrap_or_else(|_| Err("Рабочий поток выступления прерван.".into()))
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
    }
}

// Even without submitted PCM, a failed reset must not masquerade as
// a closed session. Retain the armed owner and retry, as in live cleanup.
fn close_armed(
    control: &Control,
    mut snapshot: Snapshot,
    result: Result<(), String>,
    mut stop: impl FnMut() -> Result<(), String>,
    mut retry: impl FnMut(),
) -> Result<(), String> {
    control.stop();
    snapshot.waiting = false;
    snapshot.chord_keys = None;
    loop {
        match guarded(&mut stop) {
            Ok(()) => {
                snapshot.phase = Phase::Closed;
                snapshot.audio = State::Stopped;
                snapshot.cleanup_confirmed = true;
                snapshot.error = result.as_ref().err().cloned();
                control.publish(snapshot);
                return result;
            }
            Err(error) => {
                snapshot.phase = Phase::Running(Stage::CleanupFailed);
                snapshot.audio = State::Failed;
                snapshot.cleanup_confirmed = false;
                snapshot.cleanup_failures = snapshot.cleanup_failures.saturating_add(1);
                snapshot.error = Some(error);
                control.publish(snapshot.clone());
                retry();
            }
        }
    }
}

fn run(
    request: Request,
    session: u64,
    control: &Control,
    reason: &Cell<EndReason>,
) -> Result<(), String> {
    let target = WindowInput::selected(&request.target)?;
    if control.cancelled() {
        reason.set(EndReason::Cancelled);
        return Ok(());
    }
    let mut armed = match arm_windows(
        request.expected,
        request.binding,
        &request.profile,
        &request.review,
        request.mapping,
        Arc::clone(&control.gate),
        session,
        Arc::clone(&control.cancel),
        Arc::clone(&control.scan),
    ) {
        Ok(armed) => armed,
        Err(_) if control.cancelled() => {
            reason.set(EndReason::Cancelled);
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    let mut snapshot = Snapshot {
        phase: Phase::AwaitingStart,
        duration: armed.timeline().duration(),
        cleanup_confirmed: false,
        ..Snapshot::default()
    };
    control.publish(snapshot.clone());
    let commands = armed.commands();
    let voice = armed.config().voice.physical();
    let mut controls = Controls::default();
    let started_wait = Instant::now();
    let mut last_health = None;
    // Arming does not accept a held Start key or automatically switch focus.
    reason.set(EndReason::WaitFailure);
    let wait = observe_unwind(reason, || {
        loop {
            if control.cancelled() {
                reason.set(EndReason::Cancelled);
                return Ok(false);
            }
            if !target.target_exists() {
                reason.set(EndReason::TargetLost);
                return Err("Выбранный игровой процесс завершён.".into());
            }
            if started_wait.elapsed() >= WAIT {
                reason.set(EndReason::WaitTimeout);
                return Err(format!(
                    "Время ожидания {} истекло. Подготовьте выступление снова.",
                    super::profile::key_label(commands.start)
                ));
            }
            if armed_health_due(last_health, Instant::now()) {
                armed.check_health()?;
                last_health = Some(Instant::now());
            }
            match controls.sample(&target, commands)? {
                Some(Command::Start) => {
                    // Never use the idle health cache to authorize Start.
                    armed.check_health()?;
                    return Ok(true);
                }
                Some(Command::Stop) => {
                    reason.set(EndReason::StopKey);
                    return Ok(false);
                }
                _ => {}
            }
            if !control.cancelled() {
                thread::park_timeout(POLL);
            }
        }
    });
    match wait {
        Ok(true) if !control.cancelled() => {}
        other => {
            if matches!(other, Ok(true)) {
                reason.set(EndReason::Cancelled);
            }
            return close_armed(
                control,
                snapshot,
                other.map(|_| ()),
                || armed.stop(),
                || thread::sleep(RETRY),
            );
        }
    }
    // Bind only while foreground and after a new observed Start edge.
    reason.set(EndReason::BindFailure);
    let mut performance =
        armed.bind_with_recovery(target.clone(), Monotonic::default(), |error, stop| {
            close_armed(control, snapshot.clone(), Err(error), stop, || {
                thread::sleep(RETRY)
            })
            .expect_err("binding failure")
        })?;
    snapshot.phase = Phase::Running(Stage::Idle);
    snapshot.cleanup_confirmed = false;
    control.publish(snapshot.clone());
    let mut published = snapshot.clone();
    let mut published_at = Instant::now();
    let mut notes = (request.profile.mode == Mode::Chords).then(|| Notes::new(request.mapping));
    let mut edges = Vec::new();
    if notes.is_some() {
        edges.reserve_exact(54);
    }
    reason.set(EndReason::TransportFailure);
    let result = observe_unwind(reason, || {
        if control.cancelled() {
            reason.set(EndReason::Cancelled);
            return Ok(());
        }
        performance.start(request.authorized)?;
        loop {
            snapshot.phase = Phase::Running(performance.stage());
            snapshot.frame = performance.frame();
            snapshot.voice_held = performance.voice_held();
            snapshot.audio = performance.audio_status().state;
            snapshot.signal_peak = performance.signal_peak();
            snapshot.midi_done = performance.midi_done();
            snapshot.waiting = performance.waiting_for_chord();
            snapshot.chord = performance.manual_progress();
            snapshot.chord_keys = if matches!(
                snapshot.phase,
                Phase::Running(Stage::Playing | Stage::Paused)
            ) {
                performance.manual_chord_keys()
            } else {
                None
            };
            snapshot.timing = performance.timing_stats();
            snapshot.start_timing = performance.start_timing();
            snapshot.cleanup_confirmed = performance.cleanup_confirmed();
            // The UI samples every 35 ms. Only throttle routine progress,
            // never state changes, error reporting or safety checks.
            if snapshot.publish_due(&published, published_at.elapsed()) {
                control.publish(snapshot.clone());
                published.clone_from(&snapshot);
                published_at = Instant::now();
            }
            if performance.cleanup_confirmed() {
                if performance.stage() == Stage::Completed {
                    reason.set(EndReason::Completed);
                    return Ok(());
                }
                return Err("Выступление завершилось с ошибкой.".into());
            }
            if control.cancelled() {
                reason.set(EndReason::Cancelled);
                return Ok(());
            }
            if !target.target_current() {
                reason.set(EndReason::TargetLost);
                return Err("Выбранное окно потеряло фокус. Выступление остановлено.".into());
            }
            if performance.voice_held() && !voice_still_down(&target, voice)? {
                reason.set(EndReason::VoiceLost);
                return Err("Удержание голоса прервано. Сядьте за пианино заново.".into());
            }
            match controls.sample(&target, commands)? {
                Some(Command::Stop) => {
                    reason.set(EndReason::StopKey);
                    return Ok(());
                }
                Some(Command::Start) if performance.stage() == Stage::ManualReady => {
                    performance.manual_ready(session)?;
                }
                Some(Command::Pause)
                    if matches!(performance.stage(), Stage::Playing | Stage::Paused) =>
                {
                    performance.toggle_pause(session)?;
                }
                _ => {}
            }
            if let Some(notes) = &mut notes
                && matches!(performance.stage(), Stage::Playing | Stage::Paused)
            {
                // First sample seeds held keys; a note from preparation or
                // a previously held E cannot advance the first chord.
                notes.sample_into(&target, &mut edges)?;
                for &(pitch, down) in &edges {
                    performance.manual_note(session, pitch, down, false)?;
                }
            }
            performance.poll()?;
            thread::sleep(POLL);
        }
    });
    control.stop();
    snapshot.error = result.as_ref().err().cloned();
    // Retry failed release/reset while retaining the session owner. The
    // UI may not launch another session or close normally until cleanup.
    while !performance.cleanup_confirmed() {
        if let Err(error) = guarded(|| performance.stop(session)) {
            snapshot.phase = Phase::Running(Stage::CleanupFailed);
            snapshot.voice_held = performance.voice_held();
            snapshot.audio = performance.audio_status().state;
            snapshot.signal_peak = 0;
            snapshot.waiting = false;
            snapshot.chord_keys = None;
            snapshot.start_timing = performance.start_timing();
            snapshot.error = Some(error);
            snapshot.cleanup_confirmed = false;
            snapshot.cleanup_failures = snapshot.cleanup_failures.saturating_add(1);
            control.publish(snapshot.clone());
            thread::sleep(RETRY);
        } else if !performance.cleanup_confirmed() {
            snapshot.cleanup_failures = snapshot.cleanup_failures.saturating_add(1);
            snapshot.error = Some("Очистка не подтверждена.".into());
            control.publish(snapshot.clone());
            thread::sleep(RETRY);
        }
    }
    snapshot.phase = Phase::Closed;
    snapshot.frame = performance.frame();
    snapshot.voice_held = false;
    snapshot.waiting = false;
    snapshot.chord = performance.manual_progress();
    snapshot.chord_keys = None;
    snapshot.audio = performance.audio_status().state;
    snapshot.signal_peak = 0;
    snapshot.midi_done = performance.midi_done();
    snapshot.timing = performance.timing_stats();
    snapshot.start_timing = performance.start_timing();
    snapshot.cleanup_confirmed = true;
    snapshot.error = result.as_ref().err().cloned();
    control.publish(snapshot);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn control(snapshot: Snapshot) -> Control {
        let gate = Arc::new(StartGate::new());
        gate.request();
        Control {
            gate,
            cancel: Arc::new(AtomicBool::new(false)),
            snapshot: Mutex::new(snapshot),
            scan: Arc::new(ScanProgress::default()),
        }
    }

    #[test]
    fn armed_health_has_bounded_cadence_without_throttling_keyboard_polling() {
        let start = Instant::now();
        let mut last = None;
        let mut checked = 0;
        for ms in (0..1000).step_by(POLL.as_millis() as usize) {
            let now = start + Duration::from_millis(ms);
            if armed_health_due(last, now) {
                last = Some(now);
                checked += 1;
            }
        }
        assert_eq!(checked, 20);
        assert!(!armed_health_due(
            Some(start),
            start + Duration::from_millis(49)
        ));
        assert!(armed_health_due(
            Some(start),
            start + Duration::from_millis(50)
        ));
    }

    #[test]
    fn stop_wakes_a_waiting_worker_without_waiting_for_timeout() {
        use std::sync::mpsc;

        let control = Arc::new(control(Snapshot::default()));
        let owner = Arc::clone(&control);
        let (ready_tx, ready_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            ready_tx.send(()).unwrap();
            let start = Instant::now();
            while !owner.cancelled() && start.elapsed() < Duration::from_secs(10) {
                thread::park_timeout(Duration::from_secs(10));
            }
            done_tx.send(owner.cancelled()).unwrap();
            Ok(())
        });
        let job = Job {
            control,
            thread: Some(worker),
        };
        ready_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        job.stop();
        assert_eq!(done_rx.recv_timeout(Duration::from_secs(3)), Ok(true));
        job.finish().unwrap();
    }

    #[test]
    fn live_preparation_progress_disappears_on_stop_or_new_phase() {
        let job = Job {
            control: Arc::new(control(Snapshot::default())),
            thread: None,
        };
        let preparing = job.snapshot();
        assert!(job.preparation_progress(&preparing).is_none());
        job.control.scan.publish_hash(42);
        assert!(job.preparation_progress(&preparing).is_some());
        let awaiting = Snapshot {
            phase: Phase::AwaitingStart,
            ..preparing.clone()
        };
        assert!(job.preparation_progress(&awaiting).is_none());
        job.control.scan.clear();
        assert!(job.preparation_progress(&preparing).is_none());
        job.control.scan.publish_hash(99);
        job.stop();
        assert!(job.preparation_progress(&preparing).is_none());
    }

    #[test]
    fn armed_reset_failure_retains_owner_until_success_and_keeps_original_error() {
        let snapshot = Snapshot {
            phase: Phase::AwaitingStart,
            cleanup_confirmed: false,
            ..Snapshot::default()
        };
        let control = control(snapshot.clone());
        let attempts = Cell::new(0);
        let result = close_armed(
            &control,
            snapshot,
            Err("fixture wait failed".into()),
            || {
                let count = attempts.get() + 1;
                attempts.set(count);
                if count == 1 {
                    Err("fixture reset failed".into())
                } else {
                    Ok(())
                }
            },
            || {
                let state = control.read();
                assert_eq!(state.phase, Phase::Running(Stage::CleanupFailed));
                assert!(!state.cleanup_confirmed);
                assert_eq!(state.audio, State::Failed);
                assert_eq!(state.error.as_deref(), Some("fixture reset failed"));
                assert!(control.cancelled());
            },
        );
        assert_eq!(result.unwrap_err(), "fixture wait failed");
        assert_eq!(attempts.get(), 2);
        let state = control.read();
        assert_eq!(state.phase, Phase::Closed);
        assert!(state.cleanup_confirmed);
        assert_eq!(state.audio, State::Stopped);
        assert_eq!(state.error.as_deref(), Some("fixture wait failed"));
    }

    #[test]
    fn caught_unwind_keeps_armed_cleanup_available_for_retry() {
        let snapshot = Snapshot {
            phase: Phase::AwaitingStart,
            cleanup_confirmed: false,
            ..Snapshot::default()
        };
        let control = control(snapshot.clone());
        let result = guarded::<()>(|| panic!("fixture private payload"));
        let attempts = Cell::new(0);
        let returned = close_armed(
            &control,
            snapshot,
            result,
            || {
                attempts.set(attempts.get() + 1);
                assert_ne!(attempts.get(), 1, "fixture reset panic");
                Ok(())
            },
            || {
                assert!(!control.read().cleanup_confirmed);
                assert_eq!(control.read().phase, Phase::Running(Stage::CleanupFailed));
            },
        );
        assert_eq!(returned.unwrap_err(), "Авария рабочего потока P09.");
        assert_eq!(attempts.get(), 2);
        assert!(control.read().cleanup_confirmed);
        assert_eq!(control.read().phase, Phase::Closed);
    }

    #[test]
    fn accepted_chord_keys_are_urgent_even_without_a_step_change() {
        use super::super::{audio::Timeline, manual_sync::ManualPlan};

        let project =
            pianino_midi::Project::open(include_bytes!("../../../../fixtures/t10-chords.mid"))
                .unwrap();
        let song = project.song();
        let timeline = Timeline::from_midi(song, 44_100, 0).unwrap();
        let mut plan = ManualPlan::prepare(song, Mapping::Virtual, timeline).unwrap();
        let previous = Snapshot {
            phase: Phase::Running(Stage::Playing),
            waiting: true,
            chord: Some(plan.progress()),
            chord_keys: plan.chord_keys(),
            ..Snapshot::default()
        };
        assert!(!plan.observe(true, 60, true, false));
        let current = Snapshot {
            chord_keys: plan.chord_keys(),
            ..previous.clone()
        };
        assert_eq!(current.chord, previous.chord);
        assert!(current.publish_due(&previous, Duration::ZERO));
    }

    #[test]
    fn progress_cadence_never_delays_critical_state_changes() {
        let previous = Snapshot {
            phase: Phase::Running(Stage::Playing),
            voice_held: true,
            cleanup_confirmed: false,
            ..Snapshot::default()
        };
        let mut current = previous.clone();
        assert!(!current.publish_due(&previous, PROGRESS_INTERVAL));
        current.frame = 220;
        assert!(!current.publish_due(&previous, Duration::ZERO));
        assert!(current.publish_due(&previous, PROGRESS_INTERVAL));
        current.voice_held = false;
        assert!(current.publish_due(&previous, Duration::ZERO));
        current = previous.clone();
        current.phase = Phase::Running(Stage::Paused);
        assert!(current.publish_due(&previous, Duration::ZERO));
        current = previous.clone();
        current.error = Some("fixture failure".into());
        assert!(current.publish_due(&previous, Duration::ZERO));
    }

    #[test]
    fn early_completion_reports_error_and_never_invents_cleanup() {
        for cleanup_confirmed in [true, false] {
            let control = control(Snapshot {
                cleanup_confirmed,
                ..Snapshot::default()
            });
            control.complete_if_open(&Err("fixture prepare or bind failed".into()));
            let state = control.read();
            assert_eq!(state.phase, Phase::Closed);
            assert_eq!(state.cleanup_confirmed, cleanup_confirmed);
            assert_eq!(
                state.audio,
                if cleanup_confirmed {
                    State::Stopped
                } else {
                    State::Failed
                }
            );
            assert_eq!(
                state.error.as_deref(),
                Some("fixture prepare or bind failed")
            );
            assert!(control.cancelled());
        }
    }
}
