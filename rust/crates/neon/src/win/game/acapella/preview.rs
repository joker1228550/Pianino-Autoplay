//! One local audition worker. No HWND capture, keyboard input or cable
//! output; the decoder and WASAPI COM objects never leave this thread.
use pianino_neon::acapella::{
    audio::{
        MonitorRoute, Route,
        analysis::{Preparation, ScanDisplay, ScanProgress, VerifiedReport},
        audition::Audition,
        test_signal,
    },
    binding::Binding,
    recovery::Lease,
};
use pianino_output::{State, Status, wasapi::Wasapi};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const INTERVAL: Duration = Duration::from_millis(5);
const PAUSED_INTERVAL: Duration = Duration::from_millis(100);

mod completion;

pub(super) struct Completion {
    pub(super) cleaned: bool,
    pub(super) result: Result<(), String>,
    pub(super) cue: u64,
    pub(super) selected: bool,
}

fn guarded(operation: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(operation))
        .unwrap_or_else(|_| Err("Авария рабочего потока аудио P09.".into()))
}

// An unwind outside the guarded playback/reset region cannot inherit a
// previously clean flag. A durable marker failure also revokes cleanup.
fn owned_result(
    confirmed: &AtomicBool,
    operation: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(operation)).unwrap_or_else(|_| {
        confirmed.store(false, Ordering::Release);
        Err("Авария владельца аудио P09.".into())
    })
}

fn finish_marker(
    confirmed: &AtomicBool,
    result: Result<(), String>,
    finish: impl FnOnce(bool) -> Result<(), &'static str>,
) -> Result<(), String> {
    if let Err(error) = finish(confirmed.load(Ordering::Acquire)) {
        confirmed.store(false, Ordering::Release);
        return match result {
            Ok(()) => Err(error.into()),
            Err(primary) => Err(format!("{primary} · {error}")),
        };
    }
    result
}

fn final_join(
    confirmed: bool,
    joined: thread::Result<Result<(), String>>,
) -> (bool, Result<(), String>) {
    match joined {
        Ok(result) if confirmed => (true, result),
        Ok(Err(error)) => (false, Err(error)),
        Ok(Ok(())) => (
            false,
            Err("Очистка аудиовыхода P09 не подтверждена.".into()),
        ),
        Err(_) => (false, Err("Предпрослушивание прервалось.".into())),
    }
}

/// Keep the owned endpoint on this worker until cleanup is confirmed.
/// Retry only within a bounded count; an unresolved result blocks the
/// next live session rather than pretending the route was flushed.
fn confirm_cleanup(
    confirmed: &AtomicBool,
    mut reset: impl FnMut() -> Result<(), String>,
    mut retry: impl FnMut(),
) -> Result<(), String> {
    let mut last = None;
    for i in 0..4 {
        if i != 0 {
            retry();
        }
        match guarded(&mut reset) {
            Ok(()) => {
                confirmed.store(true, Ordering::Release);
                return Ok(());
            }
            Err(error) => last = Some(error),
        }
    }
    Err(last.expect("at least one reset attempt"))
}

/// One bounded command mailbox. Relative seeks accumulate from the
/// newest requested target even while the worker is resetting a device.
/// Position and request acknowledgement share one lock, never held
/// during decoder or WASAPI calls.
#[derive(Default)]
struct Progress {
    status: Option<Status>,
    report: Option<VerifiedReport>,
    prepared: bool,
    initial: Option<(u64, u64)>,
    pending: Option<u64>,
    in_flight: Option<u64>,
}

impl Progress {
    fn publish_report(&mut self, report: VerifiedReport) {
        let duration = report.analysis().frames;
        if self.status.is_none() {
            let at = self.initial.map_or(0, |(at, _)| at.min(duration));
            self.initial = Some((at, duration));
            self.pending = self.pending.map(|at| at.min(duration));
        }
        self.report = Some(report);
        self.prepared = true;
    }

    fn observe(&mut self) -> (Option<Status>, Option<VerifiedReport>, bool) {
        (self.status, self.report.take(), self.prepared)
    }

    fn position_and_duration(&self) -> Option<(u64, u64)> {
        let (at, duration) = self
            .status
            .map(|s| (s.position, s.duration))
            .or(self.initial)?;
        Some((
            self.pending.or(self.in_flight).unwrap_or(at).min(duration),
            duration,
        ))
    }

    fn seek_by(&mut self, delta: i64) {
        if let Some((at, duration)) = self.position_and_duration() {
            self.pending = Some(at.saturating_add_signed(delta).min(duration));
        }
    }

    fn seek_to(&mut self, frame: u64) {
        if let Some((_, duration)) = self.position_and_duration() {
            self.pending = Some(frame.min(duration));
        }
    }

    fn take_seek(&mut self) -> Option<u64> {
        let frame = self.pending.take()?;
        self.in_flight = Some(frame);
        Some(frame)
    }

    fn acknowledge_seek(&mut self, status: Status) {
        self.status = Some(status);
        self.in_flight = None;
    }
}

struct Control {
    // Audition also sets this decoder cancellation flag during normal
    // cleanup. It must not be mistaken for an explicit UI Stop.
    stop: Arc<AtomicBool>,
    stop_requested: AtomicBool,
    paused: AtomicBool,
    command: AtomicU64,
    progress: Mutex<Progress>,
    scan: ScanProgress,
    changed: Condvar,
    cleanup_confirmed: AtomicBool,
}

impl Control {
    fn position(&self) -> Option<(u64, u64)> {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .position_and_duration()
    }

    fn wait(&self, paused: bool) {
        let progress = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        let delay = if paused { PAUSED_INTERVAL } else { INTERVAL };
        let _ = self.changed.wait_timeout_while(progress, delay, |p| {
            !self.stop.load(Ordering::Acquire)
                && self.paused.load(Ordering::Acquire) == paused
                && p.pending.is_none()
        });
    }

    fn publish(&self, status: Status) {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .status = Some(status);
    }

    #[cfg(test)]
    fn status(&self) -> Option<Status> {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .status
    }

    fn publish_report(&self, report: VerifiedReport) {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .publish_report(report);
    }

    fn observe(&self) -> (Option<Status>, Option<VerifiedReport>, bool) {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .observe()
    }

    fn take_seek(&self) -> Option<u64> {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take_seek()
    }

    fn acknowledge_seek(&self, status: Status) {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .acknowledge_seek(status);
    }

    // Capture readiness and revision under the same command mailbox lock.
    // The start predicate then uses only atomics during decoder I/O.
    fn play_ticket(&self) -> Option<u64> {
        let progress = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        (!self.stop.load(Ordering::Acquire)
            && !self.paused.load(Ordering::Acquire)
            && progress.pending.is_none()
            && progress.in_flight.is_none())
        .then(|| self.command.load(Ordering::Acquire))
    }

    fn play_ready(&self, ticket: u64) -> bool {
        self.command.load(Ordering::Acquire) == ticket
            && !self.stop.load(Ordering::Acquire)
            && !self.paused.load(Ordering::Acquire)
    }

    fn has_seek(&self) -> bool {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pending
            .is_some()
    }
}

pub(super) struct Job {
    control: Arc<Control>,
    thread: Option<JoinHandle<Result<(), String>>>,
    test_signal: bool,
}

impl Job {
    pub(super) fn start(
        binding: Binding,
        route: MonitorRoute,
        root: PathBuf,
        initial: Option<(u64, u64)>,
        cached: Option<VerifiedReport>,
    ) -> Result<Self, String> {
        let cue = initial.map_or(0, |(frame, _)| frame);
        Self::spawn(false, root, initial, move |control| {
            run(binding, &route, cue, cached.as_ref(), control)
        })
    }

    pub(super) fn start_test(route: Route, root: PathBuf) -> Result<Self, String> {
        Self::spawn(true, root, None, move |control| run_test(&route, control))
    }

    fn spawn(
        test_signal: bool,
        root: PathBuf,
        initial: Option<(u64, u64)>,
        run: impl FnOnce(&Control) -> Result<(), String> + Send + 'static,
    ) -> Result<Self, String> {
        let control = Arc::new(Control {
            stop: Arc::new(AtomicBool::new(false)),
            stop_requested: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            command: AtomicU64::new(0),
            progress: Mutex::new(Progress {
                initial,
                ..Progress::default()
            }),
            scan: ScanProgress::default(),
            changed: Condvar::new(),
            cleanup_confirmed: AtomicBool::new(true),
        });
        let worker = Arc::clone(&control);
        let thread = thread::Builder::new()
            .name("p09-local-preview".into())
            .spawn(move || {
                let mut lease = Lease::begin(&root)?;
                let result = owned_result(&worker.cleanup_confirmed, || run(&worker));
                finish_marker(&worker.cleanup_confirmed, result, |confirmed| {
                    lease.finish(confirmed)
                })
            })
            .map_err(|_| "Не удалось создать поток предпрослушивания.")?;
        Ok(Self {
            control,
            thread: Some(thread),
            test_signal,
        })
    }

    pub(super) fn is_test(&self) -> bool {
        self.test_signal
    }

    pub(super) fn scan_display(&self) -> Option<ScanDisplay> {
        self.control.scan.display()
    }

    pub(super) fn observe(&self) -> (Option<Status>, Option<VerifiedReport>, bool) {
        self.control.observe()
    }

    pub(super) fn position(&self) -> Option<(u64, u64)> {
        self.control.position()
    }

    pub(super) fn stopping(&self) -> bool {
        self.control.stop_requested.load(Ordering::Acquire)
    }

    pub(super) fn paused(&self) -> bool {
        self.control.paused.load(Ordering::Acquire)
    }

    pub(super) fn toggle_pause(&self) {
        if !self.stopping() && !self.test_signal {
            let _guard = self
                .control
                .progress
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            self.control.paused.fetch_xor(true, Ordering::AcqRel);
            self.control.command.fetch_add(1, Ordering::AcqRel);
            self.control.changed.notify_one();
        }
    }

    pub(super) fn seek_by(&self, delta: i64) {
        if self.stopping() || self.test_signal {
            return;
        }
        let mut progress = self
            .control
            .progress
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        progress.seek_by(delta);
        self.control.command.fetch_add(1, Ordering::AcqRel);
        self.control.changed.notify_one();
    }

    pub(super) fn seek_to(&self, frame: u64) {
        if self.stopping() || self.test_signal {
            return;
        }
        let mut progress = self
            .control
            .progress
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        progress.seek_to(frame);
        self.control.command.fetch_add(1, Ordering::AcqRel);
        self.control.changed.notify_one();
    }

    pub(super) fn stop(&self) {
        let _guard = self
            .control
            .progress
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        self.control.stop_requested.store(true, Ordering::Release);
        self.control.stop.store(true, Ordering::Release);
        self.control.changed.notify_one();
    }

    pub(super) fn finished(&self) -> bool {
        self.thread.as_ref().is_some_and(JoinHandle::is_finished)
    }

    pub(super) fn finish_with_cleanup(mut self) -> Completion {
        if !self.finished() {
            self.stop();
            return Completion {
                cleaned: false,
                result: Err("Предпрослушивание ещё завершает работу.".into()),
                cue: 0,
                selected: false,
            };
        }
        let joined = self.thread.take().expect("finished preview").join();
        let (cleaned, result) = final_join(
            self.control.cleanup_confirmed.load(Ordering::Acquire),
            joined,
        );
        // The worker may have passed its final EOF mailbox check before
        // the UI accepted another seek. Join first, then consume that last
        // request under the same lock as seek/Stop. Consuming this Job
        // closes the mailbox; only a local cue survives, never audio work.
        let mut progress = self
            .control
            .progress
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let pending = progress.pending.take();
        progress.in_flight = None;
        let cue = completion::cue_after_join(
            progress.status,
            pending,
            cleaned,
            result.is_ok(),
            self.stopping(),
        );
        drop(progress);
        Completion {
            cleaned,
            result,
            cue: cue.frame,
            selected: cue.selected,
        }
    }
}

#[cfg(test)]
pub(super) fn terminal_stub(
    duration: u64,
    cleaned: bool,
    result: Result<(), String>,
) -> (
    Job,
    std::sync::mpsc::Receiver<()>,
    std::sync::mpsc::SyncSender<()>,
) {
    use std::sync::mpsc::sync_channel;

    let control = Arc::new(Control {
        stop: Arc::new(AtomicBool::new(false)),
        stop_requested: AtomicBool::new(false),
        paused: AtomicBool::new(false),
        command: AtomicU64::new(0),
        progress: Mutex::new(Progress::default()),
        scan: ScanProgress::default(),
        changed: Condvar::new(),
        cleanup_confirmed: AtomicBool::new(false),
    });
    let worker = Arc::clone(&control);
    let (arrived, ready) = sync_channel(1);
    let (release, resume) = sync_channel(1);
    // This test worker stops exactly beyond the final EOF mailbox check.
    // It opens no endpoint and acquires no session-wide live-input lease.
    let thread = thread::spawn(move || {
        worker.publish(Status {
            state: State::Finished,
            position: duration,
            duration,
            queued: 0,
        });
        assert!(!worker.has_seek());
        arrived.send(()).unwrap();
        resume.recv_timeout(Duration::from_secs(5)).unwrap();
        // Match Audition::stop even on a natural EOF, not just user Stop.
        worker.stop.store(true, Ordering::Release);
        worker.cleanup_confirmed.store(cleaned, Ordering::Release);
        result
    });
    (
        Job {
            control,
            thread: Some(thread),
            test_signal: false,
        },
        ready,
        release,
    )
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(
    binding: Binding,
    route: &MonitorRoute,
    cue: u64,
    cached: Option<&VerifiedReport>,
    c: &Control,
) -> Result<(), String> {
    let volume = binding.settings.volume;
    let reader = match Preparation::tracked(&c.stop, &c.scan).open_for_preview(binding, cached) {
        Ok(reader) => reader,
        Err(_) if c.stop.load(Ordering::Acquire) => return Ok(()),
        Err(error) => return Err(error),
    };
    if c.stop.load(Ordering::Acquire) {
        return Ok(());
    }
    // Even a previously saved attachment now restores its waveform
    // after successful preparation, before any device is opened.
    c.publish_report(reader.verified_report()?);
    if c.stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let mut output = Audition::new_monitor(
        reader,
        route,
        volume,
        Arc::clone(&c.stop),
        Wasapi::open_endpoint,
    )?;
    c.cleanup_confirmed.store(false, Ordering::Release);
    let result = guarded(|| {
        let duration = output.status().duration;
        if cue != 0 {
            output.seek(cue.min(duration))?;
        }
        c.publish(output.status());
        loop {
            if c.stop.load(Ordering::Acquire) {
                return Ok(());
            }
            if let Some(seek) = c.take_seek() {
                output.seek(seek.min(duration))?;
                c.acknowledge_seek(output.status());
                // Coalesce requests that arrived during the reset.
                if c.has_seek() {
                    continue;
                }
            }
            if output.status().state == State::Finished {
                c.publish(output.status());
                if c.has_seek() {
                    continue;
                }
                return Ok(());
            }
            let paused = c.paused.load(Ordering::Acquire);
            if paused {
                output.pause()?;
                output.pump()?;
            } else {
                let Some(ticket) = c.play_ticket() else {
                    continue;
                };
                if !output.play_while(|| c.play_ready(ticket))? {
                    continue;
                }
                output.pump_while(|| c.play_ready(ticket))?;
                if !c.play_ready(ticket) {
                    c.publish(output.status());
                    continue;
                }
            }
            c.publish(output.status());
            if output.status().state == State::Finished {
                if c.has_seek() {
                    continue;
                }
                return Ok(());
            }
            c.wait(paused);
        }
    });
    // Never hide a failed reset as a normal cancellation.
    let cancelled = c.stop.load(Ordering::Acquire);
    confirm_cleanup(
        &c.cleanup_confirmed,
        || output.stop(),
        || thread::sleep(Duration::from_millis(250)),
    )?;
    if cancelled { Ok(()) } else { result }
}

fn run_test(route: &Route, c: &Control) -> Result<(), String> {
    let mut output = match test_signal::prepare(route, Arc::clone(&c.stop), Wasapi::open_endpoint) {
        Ok(output) => output,
        Err(_) if c.stop.load(Ordering::Acquire) => return Ok(()),
        Err(error) => return Err(error),
    };
    c.cleanup_confirmed.store(false, Ordering::Release);
    let result = guarded(|| {
        if !output.start()? {
            return Ok(());
        }
        let started = std::time::Instant::now();
        loop {
            if c.stop.load(Ordering::Acquire) {
                return Ok(());
            }
            output.pump()?;
            c.publish(output.status());
            if output.status().state == State::Finished {
                return Ok(());
            }
            if started.elapsed() >= Duration::from_secs(5) {
                return Err("Время теста истекло. Проверьте выбранный выход.".into());
            }
            thread::sleep(INTERVAL);
        }
    });
    confirm_cleanup(
        &c.cleanup_confirmed,
        || output.stop(),
        || thread::sleep(Duration::from_millis(250)),
    )?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_cancel_prevents_reopening_after_terminal_pause_and_seek() {
        let (job, ready, release) = terminal_stub(1000, true, Ok(()));
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        release.send(()).unwrap();
        let started = std::time::Instant::now();
        while !job.finished() {
            assert!(started.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(1));
        }
        assert!(job.control.stop.load(Ordering::Acquire));
        assert!(!job.stopping());
        assert!(!job.paused());
        assert!(job.control.play_ticket().is_none());
        assert!(
            !job.control
                .play_ready(job.control.command.load(Ordering::Acquire))
        );
        job.toggle_pause();
        job.seek_to(300);
        job.seek_by(75);
        assert!(job.paused());
        assert_eq!(job.position(), Some((375, 1000)));
        job.toggle_pause();
        assert!(!job.paused());
        assert!(job.control.play_ticket().is_none());
        assert!(
            !job.control
                .play_ready(job.control.command.load(Ordering::Acquire))
        );
        let completed = job.finish_with_cleanup();
        assert!(completed.cleaned);
        assert!(completed.result.is_ok());
        assert!(completed.selected);
        assert_eq!(completed.cue, 375);
    }

    #[test]
    fn preview_join_and_durable_marker_must_both_confirm_cleanup() {
        let flag = AtomicBool::new(true);
        let failure = finish_marker(&flag, Err("primary".into()), |clean| {
            assert!(clean);
            Err("marker")
        })
        .unwrap_err();
        assert!(failure.contains("primary") && failure.contains("marker"));
        assert!(!flag.load(Ordering::Acquire));
        assert!(!final_join(false, Ok(Ok(()))).0);
        assert!(final_join(false, Ok(Ok(()))).1.is_err());
        assert!(!final_join(true, Err(Box::new("panic"))).0);
        assert!(final_join(true, Ok(Err("clean failure".into()))).0);
        assert!(final_join(true, Ok(Ok(()))).0);
        flag.store(true, Ordering::Release);
        assert!(finish_marker(&flag, Ok(()), |_| Ok(())).is_ok());
        assert!(flag.load(Ordering::Acquire));
    }

    #[test]
    fn preview_outer_unwind_revokes_even_an_optimistic_clean_flag() {
        let flag = AtomicBool::new(true);
        assert!(owned_result(&flag, || Err("before opening".into())).is_err());
        assert!(flag.load(Ordering::Acquire));
        assert!(owned_result(&flag, || panic!("outside reset")).is_err());
        assert!(!flag.load(Ordering::Acquire));
        assert!(
            finish_marker(&flag, Ok(()), |clean| {
                assert!(!clean);
                Err("uncertain")
            })
            .is_err()
        );
    }

    #[test]
    fn verified_waveform_is_delivered_once_and_enables_seek_during_preparation() {
        use pianino_neon::acapella::binding::{Settings, SongIdentity};

        let stop = AtomicBool::new(false);
        let path = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/p09/synthetic.ogg"
        ));
        let (binding, reader) = pianino_neon::acapella::audio::analysis::PreparedVocal::attach(
            SongIdentity {
                id: 1,
                digest: [1; 32],
            },
            path,
            Settings::default(),
            &stop,
        )
        .unwrap();
        let report = reader.verified_report().unwrap();
        let mut p = Progress::default();
        assert!(p.position_and_duration().is_none());
        assert!(!p.observe().2);
        p.publish_report(report);
        assert_eq!(p.position_and_duration(), Some((0, 3528)));
        p.seek_to(1234);
        let (status, report, prepared) = p.observe();
        assert!(status.is_none());
        assert!(report.unwrap().matches(&binding));
        assert!(prepared);
        let (status, report, prepared) = p.observe();
        assert!(status.is_none());
        assert!(report.is_none());
        assert!(prepared);
        assert_eq!(p.take_seek(), Some(1234));
        assert_eq!(p.position_and_duration(), Some((1234, 3528)));
    }

    #[test]
    fn seek_commands_do_not_lose_deltas_during_in_flight_reset() {
        let status = |position| Status {
            state: State::Paused,
            position,
            duration: 1000,
            queued: 0,
        };
        let mut p = Progress {
            status: Some(status(100)),
            ..Progress::default()
        };
        p.seek_by(200);
        assert_eq!(p.take_seek(), Some(300));
        p.seek_by(50);
        p.seek_by(-10);
        p.acknowledge_seek(status(300));
        assert_eq!(p.take_seek(), Some(340));
        p.seek_by(9000);
        p.acknowledge_seek(status(340));
        assert_eq!(p.take_seek(), Some(1000));
        p.seek_by(-2000);
        p.acknowledge_seek(status(1000));
        assert_eq!(p.take_seek(), Some(0));
        p.acknowledge_seek(status(0));
        assert_eq!(p.take_seek(), None);
    }

    #[test]
    fn absolute_and_relative_seeks_coalesce_before_decoder_ready() {
        let mut p = Progress {
            initial: Some((200, 1000)),
            ..Progress::default()
        };
        p.seek_by(100);
        assert_eq!(p.take_seek(), Some(300));
        p.seek_to(800);
        p.seek_by(-50);
        let status = Status {
            state: State::Ready,
            position: 300,
            duration: 900,
            queued: 0,
        };
        p.acknowledge_seek(status);
        assert_eq!(p.take_seek(), Some(750));
        p.seek_to(u64::MAX);
        assert_eq!(p.take_seek(), Some(900));
    }

    #[test]
    #[ignore = "focused Windows thread CPU measurement; no physical audio or input"]
    fn measured_paused_preview_polling() {
        use std::hint::black_box;
        use std::time::Instant;

        #[repr(C)]
        #[derive(Default)]
        struct FileTime {
            low: u32,
            high: u32,
        }

        impl FileTime {
            fn ticks(&self) -> u64 {
                (u64::from(self.high) << 32) | u64::from(self.low)
            }
        }

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThread() -> isize;
            fn GetThreadTimes(
                thread: isize,
                created: *mut FileTime,
                exited: *mut FileTime,
                kernel: *mut FileTime,
                user: *mut FileTime,
            ) -> i32;
            fn QueryThreadCycleTime(thread: isize, cycles: *mut u64) -> i32;
        }

        fn counters() -> (u64, u64) {
            let mut created = FileTime::default();
            let mut exited = FileTime::default();
            let mut kernel = FileTime::default();
            let mut user = FileTime::default();
            let mut cycles = 0;
            // SAFETY: the current-thread pseudo-handle is valid for both
            // calls, and all five output objects are live and writable.
            unsafe {
                let thread = GetCurrentThread();
                assert_ne!(
                    GetThreadTimes(thread, &mut created, &mut exited, &mut kernel, &mut user),
                    0
                );
                assert_ne!(QueryThreadCycleTime(thread, &mut cycles), 0);
            }
            (kernel.ticks() + user.ticks(), cycles)
        }

        let mut before = Vec::new();
        let mut after = Vec::new();
        for trial in 0..3 {
            for legacy in if trial % 2 == 0 {
                [true, false]
            } else {
                [false, true]
            } {
                let result = thread::spawn(move || {
                    let c = Control {
                        stop: Arc::new(AtomicBool::new(false)),
                        stop_requested: AtomicBool::new(false),
                        paused: AtomicBool::new(true),
                        command: AtomicU64::new(0),
                        progress: Mutex::new(Progress::default()),
                        scan: ScanProgress::default(),
                        changed: Condvar::new(),
                        cleanup_confirmed: AtomicBool::new(true),
                    };
                    let status = Status {
                        state: State::Paused,
                        position: 1234,
                        duration: 44100,
                        queued: 0,
                    };
                    let a = counters();
                    let start = Instant::now();
                    let mut polls = 0u64;
                    while start.elapsed() < Duration::from_secs(4) {
                        assert!(c.paused.load(Ordering::Acquire));
                        assert!(c.take_seek().is_none());
                        c.publish(status);
                        black_box(c.status());
                        polls += 1;
                        if legacy {
                            thread::sleep(INTERVAL);
                        } else {
                            c.wait(true);
                        }
                    }
                    let b = counters();
                    (
                        start.elapsed().as_micros() as u64,
                        (b.0 - a.0) * 100,
                        b.1 - a.1,
                        polls,
                    )
                })
                .join()
                .unwrap();
                println!(
                    "P09_CPU_TRIAL trial={trial} legacy={legacy} wall_us={} thread_cpu_ns={} cycles={} polls={}",
                    result.0, result.1, result.2, result.3
                );
                if legacy {
                    before.push(result);
                } else {
                    after.push(result);
                }
            }
        }
        let summarize = |samples: &[(u64, u64, u64, u64)]| {
            let mut cpu: Vec<_> = samples.iter().map(|s| s.1).collect();
            let mut cycles: Vec<_> = samples.iter().map(|s| s.2).collect();
            let mut polls: Vec<_> = samples.iter().map(|s| s.3).collect();
            cpu.sort_unstable();
            cycles.sort_unstable();
            polls.sort_unstable();
            (cpu[1], cycles[1], polls[1])
        };
        let a = summarize(&before);
        let b = summarize(&after);
        assert!(a.2 > b.2 && b.2 > 0);
        println!(
            "P09_CPU_RESULT baseline_cpu_ns={} optimized_cpu_ns={} baseline_cycles={} optimized_cycles={} baseline_polls={} optimized_polls={} trials=3 scope=paused_control_only",
            a.0, b.0, a.1, b.1, a.2, b.2
        );
    }

    #[test]
    fn cleanup_retries_transient_error_and_unwind_without_inventing_success() {
        let flag = AtomicBool::new(false);
        let mut attempts = 0;
        let mut waits = 0;
        confirm_cleanup(
            &flag,
            || {
                attempts += 1;
                match attempts {
                    1 => Err("fixture error".into()),
                    2 => panic!("fixture unwind"),
                    _ => Ok(()),
                }
            },
            || {
                waits += 1;
                assert!(!flag.load(Ordering::Acquire));
            },
        )
        .unwrap();
        assert_eq!((attempts, waits), (3, 2));
        assert!(flag.load(Ordering::Acquire));

        flag.store(false, Ordering::Release);
        assert!(confirm_cleanup(&flag, || Err("persistent failure".into()), || {}).is_err());
        assert!(!flag.load(Ordering::Acquire));
    }
}
