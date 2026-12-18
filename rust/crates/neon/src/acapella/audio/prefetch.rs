//! Bounded sequential read-ahead for a single live performance.
//! The decoder is constructed and destroyed on its own thread (including
//! non-Send COM objects). The transport never performs decoder I/O and
//! never waits for new PCM. A genuine underrun is a terminal error, not
//! silence or a shifted MIDI clock.
use super::{BLOCK, VocalRead};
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
const CANCELLED: &str = "Буферизация вокала отменена.";
const UNDERRUN: &str = "Декодер не успел подготовить PCM. Выступление остановлено.";
const INVALID: &str = "Неверная последовательная позиция PCM.";

#[derive(Default)]
struct Queue {
    frames: Option<u64>,
    samples: VecDeque<i16>,
    error: Option<String>,
    waiting_for: usize,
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
        }
        self.changed.notify_all();
    }

    fn check(&self) -> Result<(), String> {
        if self.stop.load(Ordering::Acquire) {
            Err(CANCELLED.into())
        } else {
            Ok(())
        }
    }
}

fn produce<R: VocalRead>(
    shared: &Shared,
    open: impl FnOnce(&AtomicBool) -> Result<R, String>,
) -> Result<(), String> {
    shared.check()?;
    let mut reader = open(&shared.stop)?;
    let frames = reader.frames();
    if frames == 0 {
        return Err(INVALID.into());
    }
    shared.lock().frames = Some(frames);
    let mut at = 0;
    let mut pcm = [0; BLOCK];
    while at < frames {
        let count = (frames - at).min(BLOCK as u64) as usize;
        {
            let mut queue = shared.lock();
            while CAPACITY - queue.samples.len() < count {
                shared.check()?;
                queue.waiting_for = count;
                // Consumer and cancel both notify after changing the
                // predicate under this mutex. No periodic wake while full.
                queue = shared
                    .changed
                    .wait(queue)
                    .unwrap_or_else(|e| e.into_inner());
            }
            queue.waiting_for = 0;
        }
        // No shared lock during file access, hash verification or codec I/O.
        shared.check()?;
        if reader.read_at(at, &mut pcm[..count], &shared.stop)? != count {
            return Err(INVALID.into());
        }
        shared.check()?;
        {
            let mut queue = shared.lock();
            shared.check()?;
            queue.samples.extend(&pcm[..count]);
        }
        at += count as u64;
        shared.changed.notify_all();
    }
    Ok(())
}

/// Only used by a one-shot forward live transport. Local audition retains
/// its original seekable reader. Queue storage is fixed at 64 KiB PCM.
pub struct PrefetchedVocal {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
    frames: u64,
    position: u64,
    failed: bool,
}

impl PrefetchedVocal {
    pub fn prepare<R: VocalRead + 'static>(
        open: impl FnOnce(&AtomicBool) -> Result<R, String> + Send + 'static,
        cancel: &AtomicBool,
    ) -> Result<Self, String> {
        if cancel.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue {
                samples: VecDeque::with_capacity(CAPACITY),
                ..Queue::default()
            }),
            changed: Condvar::new(),
            stop: AtomicBool::new(false),
            producer_failed: AtomicBool::new(false),
        });
        let owner = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("p09-decode".into())
            .spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(|| produce(&owner, open)))
                    .unwrap_or_else(|_| Err("Рабочий поток декодера прерван.".into()));
                if let Err(error) = result {
                    let mut queue = owner.lock();
                    queue.samples.clear();
                    queue.waiting_for = 0;
                    if !owner.stop.load(Ordering::Acquire) {
                        queue.error = Some(error);
                        owner.producer_failed.store(true, Ordering::Release);
                    }
                }
                owner.changed.notify_all();
            })
            .map_err(|_| "Не удалось создать рабочий поток декодера.")?;
        let mut source = Self {
            shared,
            worker: Some(worker),
            frames: 0,
            position: 0,
            failed: false,
        };
        // Preparation may wait, but no voice, device or game key is active.
        let frames = {
            let mut queue = source.shared.lock();
            loop {
                if cancel.load(Ordering::Acquire) {
                    return Err(CANCELLED.into());
                }
                if let Some(error) = &queue.error {
                    return Err(error.clone());
                }
                if let Some(frames) = queue.frames
                    && queue.samples.len() >= frames.min(CAPACITY as u64) as usize
                {
                    break frames;
                }
                queue = source.shared.wait(queue);
            }
        };
        source.frames = frames;
        Ok(source)
    }
}

impl VocalRead for PrefetchedVocal {
    fn cancel_pending(&mut self) {
        self.shared.cancel();
    }

    fn check_health(&self) -> Result<(), String> {
        if self.failed {
            return Err(INVALID.into());
        }
        self.shared.check()?;
        // The producer publishes a terminal error exactly once. A normal
        // health poll never contends with the producer's PCM copy.
        if !self.shared.producer_failed.load(Ordering::Acquire) {
            return Ok(());
        }
        match &self.shared.lock().error {
            Some(error) => Err(error.clone()),
            None => Err(INVALID.into()),
        }
    }

    fn frames(&self) -> u64 {
        self.frames
    }

    fn read_at(&mut self, start: u64, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        dst.fill(0);
        let result = (|| {
            if stop.load(Ordering::Acquire) {
                return Err(CANCELLED.into());
            }
            self.shared.check()?;
            if self.failed || start != self.position || start > self.frames || dst.len() > BLOCK {
                return Err(INVALID.into());
            }
            let count = (self.frames - start).min(dst.len() as u64) as usize;
            let wake = {
                let mut queue = self.shared.lock();
                self.shared.check()?;
                if let Some(error) = &queue.error {
                    return Err(error.clone());
                }
                if queue.samples.len() < count {
                    return Err(UNDERRUN.into());
                }
                queue.pop_into(&mut dst[..count])
            };
            if wake {
                self.shared.changed.notify_all();
            }
            self.shared.check()?;
            if stop.load(Ordering::Acquire) {
                return Err(CANCELLED.into());
            }
            self.position += count as u64;
            Ok(count)
        })();
        if result.is_err() {
            self.failed = true;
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
        self.shared.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let stop = AtomicBool::new(false);
        let mut source = fixture(CAPACITY as u64 + BLOCK as u64, false, true);
        let mut pcm = [0; BLOCK];
        source.read_at(0, &mut pcm, &stop).unwrap();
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
}
