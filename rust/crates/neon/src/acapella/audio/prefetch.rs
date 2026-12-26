//! Bounded read-ahead for a single live performance.
//! The decoder is constructed and destroyed on its own thread (including
//! non-Send COM objects). The transport never performs decoder I/O and
//! never waits for new PCM. A genuine underrun is a terminal error, not
//! silence or a shifted MIDI clock.
use super::{
    BLOCK, MAX_PERFORMANCE_FRAMES, VocalRead,
    fault::{Fault, FaultLog, Faults},
};
use pianino_output::OperationError;
use std::{
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const CAPACITY: usize = 8 * BLOCK;
const WAIT: Duration = Duration::from_millis(25);
#[cfg(test)]
const CANCELLED: &str = "Буферизация вокала отменена.";
const UNDERRUN: &str = "Декодер не успел подготовить PCM. Выступление остановлено.";
const INVALID: &str = "Неверная последовательная позиция PCM.";

#[derive(Default)]
struct Queue {
    frames: Option<u64>,
    samples: VecDeque<i16>,
    error: Option<OperationError>,
    waiting_for: usize,
    fill_exact: bool,
    generation: u64,
    seek: Option<(u64, u64)>,
}

impl Queue {
    /// The caller checks availability before consuming. Copy at most two
    /// contiguous ranges, including when the ring wraps.
    fn pop_into(&mut self, dst: &mut [i16]) -> bool {
        let count = dst.len();
        let (first, second) = self.samples.as_slices();
        let split = first.len().min(count);
        dst[..split].copy_from_slice(&first[..split]);
        dst[split..].copy_from_slice(&second[..count - split]);
        drop(self.samples.drain(..count));
        // Wake a sleeping producer only when its complete next block
        // fits. Consumption cannot reduce free space before it wakes.
        if self.waiting_for != 0 && CAPACITY - self.samples.len() >= self.waiting_for {
            self.waiting_for = 0;
            true
        } else {
            false
        }
    }
}

struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
    stop: AtomicBool,
    producer_failed: AtomicBool,
    faults: FaultLog,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait<'a>(&self, queue: MutexGuard<'a, Queue>) -> MutexGuard<'a, Queue> {
        self.changed
            .wait_timeout(queue, WAIT)
            .unwrap_or_else(|e| e.into_inner())
            .0
    }

    fn cancel(&self) {
        self.stop.store(true, Ordering::Release);
        {
            let mut queue = self.lock();
            queue.samples.clear();
            queue.waiting_for = 0;
            queue.fill_exact = false;
            queue.seek = None;
        }
        self.changed.notify_all();
    }

    fn check_typed(&self) -> Result<(), OperationError> {
        OperationError::check_stop(&self.stop)
    }
}

fn produce<R: VocalRead>(
    shared: &Shared,
    open: impl FnOnce(&AtomicBool) -> Result<R, OperationError>,
) -> Result<(), OperationError> {
    shared.check_typed()?;
    let mut reader = open(&shared.stop)?;
    let frames = reader.frames();
    // A malformed or excessive duration cannot start allocating or
    // decoding PCM outside the same bound as the live transport.
    if !(1..=MAX_PERFORMANCE_FRAMES).contains(&frames) {
        shared.faults.record(Fault::SourceInvariant);
        return Err(INVALID.into());
    }
    shared.lock().frames = Some(frames);
    let mut at = 0;
    let mut generation = 0;
    let mut pcm = [0; BLOCK];
    loop {
        let count = {
            let mut queue = shared.lock();
            loop {
                shared.check_typed()?;
                if let Some((next_generation, position)) = queue.seek.take() {
                    generation = next_generation;
                    at = position;
                    // Exact-end seeks need no decoder read. A paused
                    // consumer still observes this acknowledgement.
                    shared.changed.notify_all();
                }
                let mut count = (frames - at).min(BLOCK as u64) as usize;
                let free = CAPACITY - queue.samples.len();
                // A retained forward-seek suffix can end off the normal
                // block grid. Fill its exact remaining gap once; otherwise
                // the old full-block rule could never reach prefill.
                if queue.fill_exact && free != 0 {
                    count = count.min(free);
                }
                if count != 0 && free >= count {
                    queue.waiting_for = 0;
                    break count;
                }
                queue.waiting_for = count;
                // A full queue or EOF sleeps until consumption, seek or
                // cancellation. Keep the same decoder alive for a seek.
                queue = shared
                    .changed
                    .wait(queue)
                    .unwrap_or_else(|e| e.into_inner());
            }
        };
        // No shared lock during file access, hash verification or codec I/O.
        shared.check_typed()?;
        let read = reader.read_at_typed(at, &mut pcm[..count], &shared.stop);
        shared.faults.extend(reader.faults());
        let read = read.inspect_err(|error| {
            if matches!(error, OperationError::Fault(_))
                && reader.faults().is_empty()
                && shared.faults.snapshot().is_empty()
            {
                shared.faults.record(Fault::Decoder);
            }
        })?;
        if read != count {
            shared.faults.record(Fault::SourceInvariant);
            return Err(INVALID.into());
        }
        shared.check_typed()?;
        {
            let mut queue = shared.lock();
            shared.check_typed()?;
            // A seek can overlap codec I/O. Its new queue must never
            // receive the already in-flight block from the old position.
            if queue.generation == generation {
                queue.samples.extend(&pcm[..count]);
                at += count as u64;
            }
        }
        shared.changed.notify_all();
    }
}

/// One persistent decoder serves the live transport, including paused
/// seeks. Repositioning and prefill are acknowledged without waiting on
/// the owner thread. Queue storage stays fixed at 64 KiB PCM.
pub struct PrefetchedVocal {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
    frames: u64,
    position: u64,
    failed: bool,
    seeking: bool,
}

impl PrefetchedVocal {
    pub fn prepare<R: VocalRead + 'static>(
        open: impl FnOnce(&AtomicBool) -> Result<R, String> + Send + 'static,
        cancel: &AtomicBool,
    ) -> Result<Self, String> {
        Self::prepare_with_faults(open, cancel, FaultLog::default())
    }

    pub fn prepare_with_faults<R: VocalRead + 'static>(
        open: impl FnOnce(&AtomicBool) -> Result<R, String> + Send + 'static,
        cancel: &AtomicBool,
        faults: FaultLog,
    ) -> Result<Self, String> {
        Self::prepare_alongside(open, cancel, faults, || Ok(())).map(|(source, ())| source)
    }

    /// Run an independent bounded preparation on the calling worker
    /// while the already-owned decode thread scans/fills the PCM ring.
    /// No additional thread or endpoint. Either failure drops the source,
    /// cancelling and joining its producer before returning.
    pub(crate) fn prepare_alongside<R: VocalRead + 'static, T>(
        open: impl FnOnce(&AtomicBool) -> Result<R, String> + Send + 'static,
        cancel: &AtomicBool,
        faults: FaultLog,
        task: impl FnOnce() -> Result<T, String>,
    ) -> Result<(Self, T), String> {
        Self::prepare_alongside_typed(
            move |stop| open(stop).map_err(Into::into),
            cancel,
            faults,
            || task().map_err(Into::into),
        )
        .map_err(Into::into)
    }

    pub(crate) fn prepare_alongside_typed<R: VocalRead + 'static, T>(
        open: impl FnOnce(&AtomicBool) -> Result<R, OperationError> + Send + 'static,
        cancel: &AtomicBool,
        faults: FaultLog,
        task: impl FnOnce() -> Result<T, OperationError>,
    ) -> Result<(Self, T), OperationError> {
        OperationError::check_stop(cancel)?;
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue {
                samples: VecDeque::with_capacity(CAPACITY),
                ..Queue::default()
            }),
            changed: Condvar::new(),
            stop: AtomicBool::new(false),
            producer_failed: AtomicBool::new(false),
            faults,
        });
        let owner = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("p09-decode".into())
            .spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(|| produce(&owner, open)))
                    .unwrap_or_else(|_| {
                        owner.faults.record(Fault::Decoder);
                        Err("Рабочий поток декодера прерван.".into())
                    });
                if let Err(error) = result {
                    let mut queue = owner.lock();
                    queue.samples.clear();
                    queue.waiting_for = 0;
                    if matches!(error, OperationError::Fault(_))
                        && owner.faults.snapshot().is_empty()
                    {
                        owner.faults.record(Fault::Decoder);
                    }
                    queue.error = Some(error);
                    owner.producer_failed.store(true, Ordering::Release);
                }
                owner.changed.notify_all();
            })
            .map_err(|_| {
                shared.faults.record(Fault::Decoder);
                "Не удалось создать рабочий поток декодера."
            })?;
        let mut source = Self {
            shared,
            worker: Some(worker),
            frames: 0,
            position: 0,
            failed: false,
            seeking: false,
        };
        // The decoder now owns its thread. This task needs neither its
        // result nor a queue lock. Failure unwinds through the source's
        // existing cancellation and join path.
        let prepared = (|| {
            let prepared = task()?;
            // Preparation may wait, but no voice, device or game key is active.
            let mut queue = source.shared.lock();
            loop {
                if let Some(error) = &queue.error {
                    return Err(error.clone());
                }
                OperationError::check_stop(cancel)?;
                if let Some(frames) = queue.frames
                    && queue.samples.len() >= frames.min(CAPACITY as u64) as usize
                {
                    break Ok((frames, prepared));
                }
                queue = source.shared.wait(queue);
            }
        })();
        let (frames, prepared) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return Err(source.close_preparation(error)),
        };
        source.frames = frames;
        Ok((source, prepared))
    }

    fn close_preparation(&mut self, error: OperationError) -> OperationError {
        // A producer may return its real read/open fault while the caller
        // is cancelling a separate preparation. Join before deciding that
        // cancellation was the only outcome. A prior caller fault wins.
        let finished = self.finish_pending();
        if error == OperationError::Cancelled
            && let Err(error) = finished
        {
            return OperationError::Fault(error);
        }
        error
    }
}

impl VocalRead for PrefetchedVocal {
    fn cancel_pending(&mut self) {
        self.shared.cancel();
    }

    fn finish_pending(&mut self) -> Result<(), String> {
        self.shared.cancel();
        let joined = self.worker.take().map(|worker| worker.join());
        if let Some(OperationError::Fault(error)) = &self.shared.lock().error {
            return Err(error.clone());
        }
        if joined.is_some_and(|result| result.is_err()) {
            self.shared.faults.record(Fault::Decoder);
            return Err("Рабочий поток декодера прерван.".into());
        }
        if self.failed {
            return Err(INVALID.into());
        }
        Ok(())
    }

    fn check_health(&self) -> Result<(), String> {
        self.check_health_typed().map_err(Into::into)
    }

    fn check_health_typed(&self) -> Result<(), OperationError> {
        if self.failed {
            return Err(INVALID.into());
        }
        // The producer publishes a terminal error exactly once. A normal
        // health poll never contends with the producer's PCM copy.
        if self.shared.producer_failed.load(Ordering::Acquire) {
            return match &self.shared.lock().error {
                Some(error) => Err(error.clone()),
                None => Err(INVALID.into()),
            };
        }
        self.shared.check_typed()
    }

    fn faults(&self) -> Faults {
        self.shared.faults.snapshot()
    }

    fn frames(&self) -> u64 {
        self.frames
    }

    fn begin_seek(&mut self, start: u64, stop: &AtomicBool) -> Result<(), String> {
        self.begin_seek_typed(start, stop).map_err(Into::into)
    }

    fn begin_seek_typed(&mut self, start: u64, stop: &AtomicBool) -> Result<(), OperationError> {
        self.check_health_typed()?;
        OperationError::check_stop(stop)?;
        if self.seeking || start > self.frames {
            self.shared.faults.record(Fault::SourceInvariant);
            return Err("Недопустимая или незавершённая перемотка PCM.".into());
        }
        {
            let mut queue = self.shared.lock();
            if let Some(error) = &queue.error {
                return Err(error.clone());
            }
            self.shared.check_typed()?;
            // The queued PCM is contiguous from self.position. A forward
            // seek within that exact interval needs only to discard its
            // prefix. The producer's in-flight block starts after the
            // retained suffix, so its generation and decoder cursor remain
            // valid. No decoder rewind, re-read or new sample is invented.
            let buffered = start
                .checked_sub(self.position)
                .and_then(|distance| usize::try_from(distance).ok())
                .filter(|&distance| queue.seek.is_none() && distance <= queue.samples.len());
            if let Some(distance) = buffered {
                drop(queue.samples.drain(..distance));
                queue.waiting_for = 0;
                queue.fill_exact = true;
            } else {
                queue.generation = queue.generation.checked_add(1).ok_or_else(|| {
                    self.shared.faults.record(Fault::SourceInvariant);
                    "Переполнение поколения перемотки PCM."
                })?;
                queue.samples.clear();
                queue.waiting_for = 0;
                queue.fill_exact = false;
                queue.seek = Some((queue.generation, start));
            }
        }
        self.position = start;
        self.seeking = true;
        self.shared.changed.notify_all();
        Ok(())
    }

    fn seek_ready(&mut self, stop: &AtomicBool) -> Result<bool, String> {
        self.seek_ready_typed(stop).map_err(Into::into)
    }

    fn seek_ready_typed(&mut self, stop: &AtomicBool) -> Result<bool, OperationError> {
        self.check_health_typed()?;
        OperationError::check_stop(stop)?;
        if !self.seeking {
            return Ok(true);
        }
        let ready = {
            let mut queue = self.shared.lock();
            if let Some(error) = &queue.error {
                return Err(error.clone());
            }
            let ready = queue.seek.is_none()
                && queue.samples.len()
                    >= (self.frames - self.position).min(CAPACITY as u64) as usize;
            if ready {
                queue.fill_exact = false;
            }
            ready
        };
        if ready {
            self.seeking = false;
        }
        Ok(ready)
    }

    fn read_at(&mut self, start: u64, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        self.read_at_typed(start, dst, stop).map_err(Into::into)
    }

    fn read_at_typed(
        &mut self,
        start: u64,
        dst: &mut [i16],
        stop: &AtomicBool,
    ) -> Result<usize, OperationError> {
        dst.fill(0);
        let result = (|| {
            self.check_health_typed()?;
            OperationError::check_stop(stop)?;
            if self.failed
                || self.seeking
                || start != self.position
                || start > self.frames
                || dst.len() > BLOCK
            {
                self.shared.faults.record(Fault::SourceInvariant);
                return Err(INVALID.into());
            }
            let count = (self.frames - start).min(dst.len() as u64) as usize;
            let wake = {
                let mut queue = self.shared.lock();
                if let Some(error) = &queue.error {
                    return Err(error.clone());
                }
                self.shared.check_typed()?;
                if queue.samples.len() < count {
                    self.shared.faults.record(Fault::Underrun);
                    return Err(UNDERRUN.into());
                }
                queue.pop_into(&mut dst[..count])
            };
            if wake {
                self.shared.changed.notify_all();
            }
            self.check_health_typed()?;
            OperationError::check_stop(stop)?;
            self.position += count as u64;
            Ok(count)
        })();
        if result.is_err() {
            self.failed = matches!(result, Err(OperationError::Fault(_)));
            // A terminal consumer failure must also stop the producer.
            // Keep its cancellation local; do not rewrite the caller's flag.
            self.shared.cancel();
            dst.fill(0);
        }
        result
    }
}

impl Drop for PrefetchedVocal {
    fn drop(&mut self) {
        // Decoder cancellation is local: a decoder failure must not be
        // mistaken for a user-cancelled performance. This join occurs on
        // the session owner after its audio and key cleanup, never on GUI.
        let _ = self.finish_pending();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_parallel_plan_waits_for_a_real_open_fault_before_returning() {
        let cancel = AtomicBool::new(false);
        let faults = FaultLog::default();
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let opened = Arc::clone(&barrier);
        let result = PrefetchedVocal::prepare_alongside_typed::<Reader, ()>(
            move |_| {
                opened.wait();
                Err(OperationError::Fault(
                    "open failed before cancellation cleanup".into(),
                ))
            },
            &cancel,
            faults.clone(),
            || {
                barrier.wait();
                cancel.store(true, Ordering::Release);
                Err(OperationError::Cancelled)
            },
        );
        assert_eq!(
            result.err(),
            Some(OperationError::Fault(
                "open failed before cancellation cleanup".into()
            ))
        );
        assert!(faults.snapshot().contains(Fault::Decoder));
    }

    #[test]
    fn exact_producer_cancellation_is_not_a_decoder_fault() {
        let faults = FaultLog::default();
        let result = PrefetchedVocal::prepare_alongside_typed::<Reader, ()>(
            |_| Err(OperationError::Cancelled),
            &AtomicBool::new(false),
            faults.clone(),
            || Ok(()),
        );
        assert_eq!(result.err(), Some(OperationError::Cancelled));
        assert!(faults.snapshot().is_empty());
    }

    #[test]
    fn parallel_plan_fault_is_not_replaced_by_its_later_stop_or_producer_error() {
        let cancel = AtomicBool::new(false);
        let result = PrefetchedVocal::prepare_alongside_typed::<Reader, ()>(
            |_| Err(OperationError::Fault("independent open fault".into())),
            &cancel,
            FaultLog::default(),
            || {
                cancel.store(true, Ordering::Release);
                Err(OperationError::Fault("first returned plan fault".into()))
            },
        );
        assert_eq!(
            result.err(),
            Some(OperationError::Fault("first returned plan fault".into()))
        );
    }

    #[test]
    fn producer_read_fault_remains_visible_after_local_cancel_and_actual_join() {
        struct FailingReader {
            entered: std::sync::mpsc::Sender<()>,
            release: std::sync::mpsc::Receiver<()>,
        }
        impl VocalRead for FailingReader {
            fn frames(&self) -> u64 {
                CAPACITY as u64 + BLOCK as u64
            }
            fn read_at(
                &mut self,
                start: u64,
                dst: &mut [i16],
                _: &AtomicBool,
            ) -> Result<usize, String> {
                if start >= CAPACITY as u64 {
                    self.entered.send(()).unwrap();
                    self.release.recv_timeout(Duration::from_secs(3)).unwrap();
                    return Err("read fault returned after local cancel".into());
                }
                dst.fill(17);
                Ok(dst.len())
            }
        }
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let stop = AtomicBool::new(false);
        let mut source = PrefetchedVocal::prepare(
            move |_| {
                Ok(FailingReader {
                    entered: entered_tx,
                    release: release_rx,
                })
            },
            &stop,
        )
        .unwrap();
        let mut block = [0; BLOCK];
        source.read_at_typed(0, &mut block, &stop).unwrap();
        entered_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        source.shared.cancel();
        stop.store(true, Ordering::Release);
        release_tx.send(()).unwrap();
        assert_eq!(
            source.finish_pending(),
            Err("read fault returned after local cancel".into())
        );
        assert!(source.worker.is_none());
        assert_eq!(
            source.finish_pending(),
            Err("read fault returned after local cancel".into())
        );
        assert_eq!(
            source.check_health_typed(),
            Err(OperationError::Fault(
                "read fault returned after local cancel".into()
            ))
        );
        assert!(source.faults().contains(Fault::Decoder));
        block.fill(99);
        assert_eq!(
            source.read_at_typed(BLOCK as u64, &mut block, &stop),
            Err(OperationError::Fault(
                "read fault returned after local cancel".into()
            ))
        );
        assert_eq!(block, [0; BLOCK]);
    }

    struct Reader {
        frames: u64,
        stall: bool,
        fail: bool,
    }

    impl VocalRead for Reader {
        fn frames(&self) -> u64 {
            self.frames
        }

        fn read_at(
            &mut self,
            start: u64,
            dst: &mut [i16],
            stop: &AtomicBool,
        ) -> Result<usize, String> {
            if start >= CAPACITY as u64 {
                if self.fail {
                    return Err("fixture decoder failed".into());
                }
                if self.stall {
                    while !stop.load(Ordering::Acquire) {
                        thread::sleep(Duration::from_millis(1));
                    }
                    return Err(CANCELLED.into());
                }
            }
            for (i, out) in dst.iter_mut().enumerate() {
                *out = (start + i as u64) as i16;
            }
            Ok(dst.len())
        }
    }

    fn fixture(frames: u64, stall: bool, fail: bool) -> PrefetchedVocal {
        PrefetchedVocal::prepare(
            move |_| {
                Ok(Reader {
                    frames,
                    stall,
                    fail,
                })
            },
            &AtomicBool::new(false),
        )
        .unwrap()
    }

    #[test]
    fn invalid_decoder_duration_is_refused_before_any_pcm_read() {
        struct InvalidLength(u64);
        impl VocalRead for InvalidLength {
            fn frames(&self) -> u64 {
                self.0
            }
            fn read_at(&mut self, _: u64, _: &mut [i16], _: &AtomicBool) -> Result<usize, String> {
                panic!("invalid duration must never decode PCM")
            }
        }
        for frames in [0, MAX_PERFORMANCE_FRAMES + 1, u64::MAX] {
            let faults = FaultLog::default();
            let result = PrefetchedVocal::prepare_with_faults(
                move |_| Ok(InvalidLength(frames)),
                &AtomicBool::new(false),
                faults.clone(),
            );
            assert!(result.is_err());
            assert!(faults.snapshot().contains(Fault::SourceInvariant));
            assert!(!faults.snapshot().contains(Fault::Decoder));
        }
    }

    #[test]
    fn independent_plan_and_decoder_overlap_without_publishing_partial_resources() {
        use std::sync::mpsc::sync_channel;
        let (started, opening) = sync_channel(1);
        let (release, resume) = sync_channel(1);
        let stop = AtomicBool::new(false);
        let (mut source, plan) = PrefetchedVocal::prepare_alongside(
            move |_| {
                started.send(()).map_err(|e| e.to_string())?;
                resume
                    .recv_timeout(Duration::from_secs(2))
                    .map_err(|e| e.to_string())?;
                Ok(Reader {
                    frames: 17,
                    stall: false,
                    fail: false,
                })
            },
            &stop,
            FaultLog::default(),
            || {
                opening
                    .recv_timeout(Duration::from_secs(2))
                    .map_err(|e| e.to_string())?;
                release.send(()).map_err(|e| e.to_string())?;
                Ok([31, 44, 60])
            },
        )
        .unwrap();
        assert_eq!(plan, [31, 44, 60]);
        let mut pcm = [0; 17];
        assert_eq!(source.read_at(0, &mut pcm, &stop).unwrap(), 17);
        assert_eq!(pcm[16], 16);
    }

    #[test]
    fn failed_independent_plan_joins_decoder_and_failed_decoder_discards_plan() {
        use std::sync::mpsc::sync_channel;
        let (started, opening) = sync_channel(1);
        let stopped = Arc::new(AtomicBool::new(false));
        let observed = Arc::clone(&stopped);
        let stop = AtomicBool::new(false);
        let result = PrefetchedVocal::prepare_alongside::<Reader, ()>(
            move |cancel| {
                started.send(()).map_err(|e| e.to_string())?;
                while !cancel.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(1));
                }
                observed.store(true, Ordering::Release);
                Err(CANCELLED.into())
            },
            &stop,
            FaultLog::default(),
            || {
                opening
                    .recv_timeout(Duration::from_secs(2))
                    .map_err(|e| e.to_string())?;
                Err("fixture plan refused".into())
            },
        );
        assert!(matches!(result, Err(ref error) if error == "fixture plan refused"));
        assert!(stopped.load(Ordering::Acquire));
        let faults = FaultLog::default();
        let result = PrefetchedVocal::prepare_alongside::<Reader, _>(
            |_| Err("fixture decoder refused".into()),
            &stop,
            faults.clone(),
            || Ok(vec![1, 2, 3]),
        );
        assert!(matches!(result, Err(ref error) if error == "fixture decoder refused"));
        assert_eq!(
            faults.snapshot().iter().collect::<Vec<_>>(),
            [Fault::Decoder]
        );
    }

    #[test]
    fn failed_decoder_open_keeps_typed_observation_without_a_source() {
        let faults = FaultLog::default();
        let result = PrefetchedVocal::prepare_with_faults::<Reader>(
            |_| Err("fixture private source path".into()),
            &AtomicBool::new(false),
            faults.clone(),
        );
        assert!(result.is_err());
        assert_eq!(
            faults.snapshot().iter().collect::<Vec<_>>(),
            [Fault::Decoder]
        );
    }

    #[test]
    fn ring_copy_preserves_pcm_order_across_wrap_and_partial_reads() {
        let mut queue = Queue {
            samples: VecDeque::with_capacity(8),
            ..Queue::default()
        };
        let capacity = queue.samples.capacity();
        queue.samples.extend((0..capacity).map(|n| n as i16));
        let mut first = [0; 3];
        queue.pop_into(&mut first);
        assert_eq!(first, [0, 1, 2]);
        queue
            .samples
            .extend((capacity..capacity + 3).map(|n| n as i16));
        let mut wrapped = vec![0; capacity];
        queue.pop_into(&mut wrapped);
        assert_eq!(
            wrapped,
            (3..capacity + 3).map(|n| n as i16).collect::<Vec<_>>()
        );
        assert!(queue.samples.is_empty());
        queue.pop_into(&mut []);
        assert_eq!(queue.samples.capacity(), capacity);
    }

    #[test]
    fn producer_wakeup_requires_space_for_its_actual_next_block() {
        for needed in [BLOCK, 13] {
            let mut queue = Queue {
                samples: VecDeque::from(vec![7; CAPACITY]),
                waiting_for: needed,
                ..Queue::default()
            };
            let mut pcm = [0; BLOCK];
            assert!(!queue.pop_into(&mut pcm[..needed - 1]));
            assert_eq!(queue.waiting_for, needed);
            assert!(queue.pop_into(&mut pcm[..1]));
            assert_eq!(queue.waiting_for, 0);
            assert!(!queue.pop_into(&mut pcm[..1]));
            assert_eq!(queue.samples.len(), CAPACITY - needed - 1);
        }
    }

    #[test]
    fn invalid_consumer_request_cancels_a_full_producer() {
        let stop = AtomicBool::new(false);
        let mut source = fixture(10 * CAPACITY as u64, false, false);
        let mut pcm = [99; BLOCK];
        assert_eq!(source.read_at(1, &mut pcm, &stop).unwrap_err(), INVALID);
        assert_eq!(pcm, [0; BLOCK]);
        assert!(source.shared.stop.load(Ordering::Acquire));
        assert!(!stop.load(Ordering::Acquire));
        source.worker.take().unwrap().join().unwrap();
        assert!(source.shared.lock().samples.is_empty());
        assert!(source.check_health().is_err());
        assert_eq!(
            source.faults().iter().collect::<Vec<_>>(),
            [Fault::SourceInvariant]
        );
    }

    #[test]
    fn short_track_prefill_is_exact_across_partial_reads_and_eof() {
        let stop = AtomicBool::new(false);
        let mut source = fixture(BLOCK as u64 + 3, false, false);
        let mut pcm = [0; BLOCK];
        assert_eq!(source.read_at(0, &mut pcm[..7], &stop).unwrap(), 7);
        assert_eq!(&pcm[..7], &[0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(source.read_at(7, &mut pcm, &stop).unwrap(), BLOCK - 4);
        assert_eq!(pcm[BLOCK - 5], (BLOCK + 2) as i16);
        assert_eq!(&pcm[BLOCK - 4..], &[0; 4]);
        assert_eq!(
            source.read_at(BLOCK as u64 + 3, &mut pcm, &stop).unwrap(),
            0
        );
        assert!(source.check_health().is_ok());
    }

    #[test]
    fn blocked_decoder_never_blocks_consumer_and_underrun_clears_block() {
        let stop = AtomicBool::new(false);
        let mut source = fixture(CAPACITY as u64 + BLOCK as u64, true, false);
        assert_eq!(source.shared.lock().samples.len(), CAPACITY);
        let mut pcm = [0; BLOCK];
        for at in (0..CAPACITY).step_by(BLOCK) {
            assert_eq!(source.read_at(at as u64, &mut pcm, &stop).unwrap(), BLOCK);
            assert_eq!(pcm[0], at as i16);
        }
        assert_eq!(
            source
                .read_at(CAPACITY as u64, &mut pcm, &stop)
                .unwrap_err(),
            UNDERRUN
        );
        assert!(pcm.iter().all(|&sample| sample == 0));
        assert!(source.check_health().is_err());
        assert!(source.shared.stop.load(Ordering::Acquire));
        assert!(!stop.load(Ordering::Acquire));
        source.worker.take().unwrap().join().unwrap();
        assert!(source.shared.lock().samples.is_empty());
        assert_eq!(
            source.faults().iter().collect::<Vec<_>>(),
            [Fault::Underrun]
        );
    }

    #[test]
    fn healthy_poll_does_not_wait_for_queue_mutex() {
        let source = fixture(BLOCK as u64, false, false);
        let shared = Arc::clone(&source.shared);
        let guard = shared.lock();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = thread::spawn(move || {
            tx.send(source.check_health()).unwrap();
            source
        });
        let result = rx.recv_timeout(Duration::from_secs(3));
        // Always release the guard before joining, including on failure.
        drop(guard);
        let source = worker.join().unwrap();
        assert!(result.unwrap().is_ok());
        assert!(source.check_health().is_ok());
    }

    #[test]
    fn producer_failure_is_visible_without_waiting_for_another_read() {
        struct DelayedFailure(std::sync::mpsc::Receiver<()>);
        impl VocalRead for DelayedFailure {
            fn frames(&self) -> u64 {
                CAPACITY as u64 + BLOCK as u64
            }
            fn read_at(
                &mut self,
                start: u64,
                dst: &mut [i16],
                _: &AtomicBool,
            ) -> Result<usize, String> {
                if start >= CAPACITY as u64 {
                    self.0.recv_timeout(Duration::from_secs(3)).unwrap();
                    return Err("fixture decoder failed".into());
                }
                dst.fill(17);
                Ok(dst.len())
            }
        }
        let stop = AtomicBool::new(false);
        let (release, waiting) = std::sync::mpsc::channel();
        let mut source =
            PrefetchedVocal::prepare(move |_| Ok(DelayedFailure(waiting)), &stop).unwrap();
        let mut pcm = [0; BLOCK];
        source.read_at(0, &mut pcm, &stop).unwrap();
        // Keep the failure after this successful read; the consumer may
        // otherwise correctly observe it during its post-read guard.
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        {
            let mut queue = source.shared.lock();
            while queue.error.is_none() {
                assert!(std::time::Instant::now() < deadline);
                queue = source.shared.wait(queue);
            }
            assert!(queue.samples.is_empty());
        }
        assert!(source.shared.producer_failed.load(Ordering::Acquire));
        assert_eq!(source.check_health().unwrap_err(), "fixture decoder failed");
        assert!(!stop.load(Ordering::Acquire));
        source.cancel_pending();
        assert_eq!(source.faults().iter().collect::<Vec<_>>(), [Fault::Decoder]);
    }

    #[test]
    fn cancel_pending_clears_queue_and_stops_a_full_producer_before_drop() {
        let stop = AtomicBool::new(false);
        let mut source = fixture(10 * CAPACITY as u64, false, false);
        assert_eq!(source.shared.lock().samples.len(), CAPACITY);
        source.cancel_pending();
        assert!(source.shared.stop.load(Ordering::Acquire));
        assert!(source.shared.lock().samples.is_empty());
        let mut pcm = [99; BLOCK];
        assert!(source.read_at(0, &mut pcm, &stop).is_err());
        assert_eq!(pcm, [0; BLOCK]);
        // The user cancellation flag belongs to the transport, not this
        // source. Stopping the source must not rewrite its stop reason.
        assert!(!stop.load(Ordering::Acquire));
        source.cancel_pending();
        let worker = source.worker.take().unwrap();
        worker.join().unwrap();
        assert!(source.shared.lock().samples.is_empty());
        assert!(source.faults().is_empty());
    }

    #[test]
    fn sequential_read_ahead_stays_bounded_across_many_refills() {
        let frames = 64 * BLOCK as u64 + 13;
        let stop = AtomicBool::new(false);
        let mut source = fixture(frames, false, false);
        let mut pcm = [0; BLOCK];
        let mut at = 0;
        while at < frames {
            let count = (frames - at).min(BLOCK as u64) as usize;
            // Only this deterministic test waits for the fixture producer.
            // The real transport still never waits for codec I/O.
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            {
                let mut queue = source.shared.lock();
                while queue.samples.len() < count {
                    assert!(queue.error.is_none());
                    assert!(std::time::Instant::now() < deadline);
                    queue = source.shared.wait(queue);
                }
                assert!(queue.samples.len() <= CAPACITY);
            }
            assert_eq!(source.read_at(at, &mut pcm, &stop).unwrap(), count);
            for (i, &sample) in pcm[..count].iter().enumerate() {
                assert_eq!(sample, (at + i as u64) as i16);
            }
            assert!(pcm[count..].iter().all(|&sample| sample == 0));
            at += count as u64;
        }
        assert_eq!(source.read_at(at, &mut pcm, &stop).unwrap(), 0);
        assert_eq!(pcm, [0; BLOCK]);
        assert!(source.shared.lock().samples.is_empty());
        assert!(source.check_health().is_ok());
    }

    #[test]
    fn cancelled_preparation_does_not_open_decoder() {
        let stop = AtomicBool::new(true);
        let result = PrefetchedVocal::prepare::<Reader>(|_| panic!("unexpected open"), &stop);
        assert!(result.is_err());
    }

    fn wait_seek(source: &mut PrefetchedVocal, stop: &AtomicBool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while !source.seek_ready(stop).unwrap() {
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn seek_reuses_decoder_after_eof_and_preserves_exact_pcm_in_both_directions() {
        let frames = CAPACITY as u64 + 13;
        let stop = AtomicBool::new(false);
        let opens = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed = Arc::clone(&opens);
        let mut source = PrefetchedVocal::prepare(
            move |_| {
                observed.fetch_add(1, Ordering::SeqCst);
                Ok(Reader {
                    frames,
                    stall: false,
                    fail: false,
                })
            },
            &stop,
        )
        .unwrap();
        let capacity = source.shared.lock().samples.capacity();
        let mut pcm = [0; BLOCK];
        for start in [frames - 3, 0, frames, 7, frames - 13] {
            source.begin_seek(start, &stop).unwrap();
            wait_seek(&mut source, &stop);
            let expected = (frames - start).min(BLOCK as u64) as usize;
            assert_eq!(source.read_at(start, &mut pcm, &stop).unwrap(), expected);
            for (i, sample) in pcm[..expected].iter().enumerate() {
                assert_eq!(*sample, (start + i as u64) as i16);
            }
            assert!(pcm[expected..].iter().all(|&sample| sample == 0));
            assert_eq!(source.shared.lock().samples.capacity(), capacity);
        }
        assert_eq!(opens.load(Ordering::SeqCst), 1);
        assert!(!stop.load(Ordering::Acquire));
        source.cancel_pending();
        source.worker.take().unwrap().join().unwrap();
    }

    #[test]
    fn buffered_forward_and_equal_seek_never_repeat_decoder_work() {
        use std::sync::atomic::AtomicUsize;

        struct Counted {
            frames: u64,
            decoded: Arc<AtomicUsize>,
        }
        impl VocalRead for Counted {
            fn frames(&self) -> u64 {
                self.frames
            }

            fn read_at(
                &mut self,
                start: u64,
                dst: &mut [i16],
                stop: &AtomicBool,
            ) -> Result<usize, String> {
                if stop.load(Ordering::Acquire) {
                    return Err(CANCELLED.into());
                }
                self.decoded.fetch_add(dst.len(), Ordering::SeqCst);
                for (i, value) in dst.iter_mut().enumerate() {
                    *value = (start + i as u64) as i16;
                }
                Ok(dst.len())
            }
        }
        // A whole short vocal is already in the ring; seeking forward or
        // to the same position needs exactly zero new decoder frames.
        let frames = (CAPACITY - 3) as u64;
        let decoded = Arc::new(AtomicUsize::new(0));
        let count = decoded.clone();
        let stop = AtomicBool::new(false);
        let mut source = PrefetchedVocal::prepare(
            move |_| {
                Ok(Counted {
                    frames,
                    decoded: count,
                })
            },
            &stop,
        )
        .unwrap();
        let mut pcm = [0; BLOCK];
        for start in [0, 17, BLOCK as u64 + 37, frames - 13, frames] {
            source.begin_seek(start, &stop).unwrap();
            assert!(source.seek_ready(&stop).unwrap());
            {
                let queue = source.shared.lock();
                assert_eq!(queue.generation, 0);
                assert!(queue.seek.is_none());
            }
            assert_eq!(decoded.load(Ordering::SeqCst), frames as usize);
            // Only consume at the final two targets; earlier seeks are
            // intentionally repeated while paused.
            if start >= frames - 13 {
                let count = source.read_at(start, &mut pcm, &stop).unwrap();
                assert_eq!(count, (frames - start) as usize);
                for (i, sample) in pcm[..count].iter().enumerate() {
                    assert_eq!(*sample, (start + i as u64) as i16);
                }
                assert!(pcm[count..].iter().all(|&sample| sample == 0));
            }
        }
        assert_eq!(decoded.load(Ordering::SeqCst), frames as usize);
        // Backward seek remains the original generation-changing path.
        source.begin_seek(0, &stop).unwrap();
        wait_seek(&mut source, &stop);
        assert_eq!(source.shared.lock().generation, 1);
        assert_eq!(decoded.load(Ordering::SeqCst), 2 * frames as usize);
        assert_eq!(source.read_at(0, &mut pcm, &stop).unwrap(), BLOCK);
        assert_eq!(pcm[0], 0);
        assert_eq!(pcm[BLOCK - 1], (BLOCK - 1) as i16);
    }

    #[test]
    fn forward_seek_inside_ring_keeps_the_inflight_contiguous_block() {
        struct Blocked {
            entered: std::sync::mpsc::Sender<()>,
            release: Arc<AtomicBool>,
        }
        impl VocalRead for Blocked {
            fn frames(&self) -> u64 {
                3 * CAPACITY as u64
            }

            fn read_at(
                &mut self,
                start: u64,
                dst: &mut [i16],
                stop: &AtomicBool,
            ) -> Result<usize, String> {
                if start == CAPACITY as u64 && !self.release.load(Ordering::Acquire) {
                    self.entered.send(()).unwrap();
                    while !self.release.load(Ordering::Acquire) && !stop.load(Ordering::Acquire) {
                        thread::sleep(Duration::from_millis(1));
                    }
                }
                if stop.load(Ordering::Acquire) {
                    return Err(CANCELLED.into());
                }
                for (i, value) in dst.iter_mut().enumerate() {
                    *value = (start + i as u64) as i16;
                }
                Ok(dst.len())
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let release = Arc::new(AtomicBool::new(false));
        let producer_release = release.clone();
        let stop = AtomicBool::new(false);
        let mut source = PrefetchedVocal::prepare(
            move |_| {
                Ok(Blocked {
                    entered: tx,
                    release: producer_release,
                })
            },
            &stop,
        )
        .unwrap();
        let mut pcm = [0; BLOCK];
        source.read_at(0, &mut pcm, &stop).unwrap();
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let target = (BLOCK + 17) as u64;
        source.begin_seek(target, &stop).unwrap();
        assert!(!source.seek_ready(&stop).unwrap());
        {
            let queue = source.shared.lock();
            assert_eq!(queue.generation, 0);
            assert!(queue.seek.is_none());
            assert_eq!(queue.samples.len(), CAPACITY - BLOCK - 17);
        }
        release.store(true, Ordering::Release);
        wait_seek(&mut source, &stop);
        for block in 0..8 {
            let at = target + block * BLOCK as u64;
            assert_eq!(source.read_at(at, &mut pcm, &stop).unwrap(), BLOCK);
            for (i, &sample) in pcm.iter().enumerate() {
                assert_eq!(sample, (at + i as u64) as i16);
            }
        }
        assert_eq!(source.shared.lock().generation, 0);
        assert!(source.faults().is_empty());
        source.cancel_pending();
        source.worker.take().unwrap().join().unwrap();
    }

    #[test]
    fn seek_discards_old_inflight_pcm_and_stop_interrupts_pending_rebuffer() {
        struct Blocked {
            entered: std::sync::mpsc::Sender<()>,
            release: Arc<AtomicBool>,
        }
        impl VocalRead for Blocked {
            fn frames(&self) -> u64 {
                3 * CAPACITY as u64
            }

            fn read_at(
                &mut self,
                start: u64,
                dst: &mut [i16],
                stop: &AtomicBool,
            ) -> Result<usize, String> {
                if start == CAPACITY as u64 && !self.release.load(Ordering::Acquire) {
                    self.entered.send(()).unwrap();
                    while !self.release.load(Ordering::Acquire) && !stop.load(Ordering::Acquire) {
                        thread::sleep(Duration::from_millis(1));
                    }
                }
                if stop.load(Ordering::Acquire) {
                    return Err(CANCELLED.into());
                }
                for (i, value) in dst.iter_mut().enumerate() {
                    *value = (start + i as u64) as i16;
                }
                Ok(dst.len())
            }
        }
        for cancel in [false, true] {
            let (tx, rx) = std::sync::mpsc::channel();
            let release = Arc::new(AtomicBool::new(false));
            let producer_release = Arc::clone(&release);
            let stop = AtomicBool::new(false);
            let mut source = PrefetchedVocal::prepare(
                move |_| {
                    Ok(Blocked {
                        entered: tx,
                        release: producer_release,
                    })
                },
                &stop,
            )
            .unwrap();
            let mut pcm = [0; BLOCK];
            source.read_at(0, &mut pcm, &stop).unwrap();
            rx.recv_timeout(Duration::from_secs(3)).unwrap();
            source.begin_seek(0, &stop).unwrap();
            assert!(!source.seek_ready(&stop).unwrap());
            assert!(source.shared.lock().samples.is_empty());
            if cancel {
                source.cancel_pending();
                assert!(source.seek_ready(&stop).is_err());
            } else {
                release.store(true, Ordering::Release);
                wait_seek(&mut source, &stop);
                source.read_at(0, &mut pcm, &stop).unwrap();
                assert_eq!(pcm[0], 0);
                assert_eq!(pcm[BLOCK - 1], (BLOCK - 1) as i16);
                source.cancel_pending();
            }
            source.worker.take().unwrap().join().unwrap();
            assert!(source.shared.lock().samples.is_empty());
            assert!(!stop.load(Ordering::Acquire));
        }
    }
}
