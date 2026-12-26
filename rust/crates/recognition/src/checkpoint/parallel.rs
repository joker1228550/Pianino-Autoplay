//! Ordered Basic Pitch execution with bounded speculative work. The owner
//! alone reads/writes the cache, validates results and publishes progress.
//! Workers share immutable model/PCM, never a file, cache or MIDI writer.
use super::{BAD, Windows, collect, validate};
use crate::{Activations, KEPT, SAMPLE_RATE, check, frames_for};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{atomic::AtomicBool, mpsc},
    thread,
};

const FAILED: &str = "Не удалось завершить вычисление окна Basic Pitch.";

type Task = (usize, usize);
type Answer = (usize, Result<Activations, String>);

struct Worker {
    send: mpsc::SyncSender<Task>,
    receive: mpsc::Receiver<Answer>,
}

pub(crate) fn collect_parallel<E>(
    samples: usize,
    stop: &AtomicBool,
    mut cache: Option<&mut dyn Windows>,
    threads: u8,
    make: impl Fn() -> E + Sync,
    mut progress: impl FnMut(usize, usize, bool),
) -> Result<Activations, String>
where
    E: FnMut(usize, usize) -> Result<Activations, String>,
{
    check(stop)?;
    if !(1..=8).contains(&threads) || !(1..=SAMPLE_RATE * 1800).contains(&samples) {
        return Err(BAD.into());
    }
    let prefix = match cache.as_ref() {
        Some(cache) => cache.reusable_prefix(),
        None => Some(0),
    };
    // Preserve the full legacy contract for stores that cannot guarantee
    // a contiguous prefix, and keep an independent single-thread oracle.
    if threads == 1 || prefix.is_none() {
        return collect(samples, stop, cache, make(), progress);
    }
    let n = frames_for(samples);
    let count = n.div_ceil(KEPT);
    let prefix = prefix.unwrap();
    if prefix > count {
        return Err(BAD.into());
    }
    let frames = |i| KEPT.min(n - i * KEPT);
    let mut all = Activations {
        notes: Vec::with_capacity(n),
        onsets: Vec::with_capacity(n),
    };
    let mut append = |map: Activations| {
        all.notes.extend(map.notes);
        all.onsets.extend(map.onsets);
    };
    for i in 0..prefix {
        check(stop)?;
        let restored = cache
            .as_mut()
            .ok_or(BAD)?
            .read_cancellable(i, stop)?
            .ok_or(BAD)?;
        validate(&restored, frames(i))?;
        check(stop)?;
        append(restored);
        progress(i + 1, count, true);
    }
    check(stop)?;
    if prefix == count {
        return Ok(all);
    }
    let width = usize::from(threads).min(count - prefix);
    thread::scope(|scope| -> Result<(), String> {
        let mut workers = Vec::with_capacity(width);
        for _ in 0..width {
            let (send, jobs) = mpsc::sync_channel::<Task>(1);
            let (results, receive) = mpsc::sync_channel::<Answer>(1);
            let make = &make;
            thread::Builder::new()
                .name("basic-pitch-window".into())
                .spawn_scoped(scope, move || {
                    let mut evaluate = make();
                    while let Ok((i, frames)) = jobs.recv() {
                        let answer = catch_unwind(AssertUnwindSafe(|| {
                            check(stop)?;
                            evaluate(i, frames)
                        }))
                        .unwrap_or_else(|_| Err(FAILED.into()));
                        if results.send((i, answer)).is_err() {
                            break;
                        }
                    }
                })
                .map_err(|_| "Не удалось создать потоки Basic Pitch.")?;
            workers.push(Worker { send, receive });
        }
        for start in (prefix..count).step_by(width) {
            check(stop)?;
            let end = (start + width).min(count);
            // One outstanding job per worker; one bounded result slot.
            // An early return drops all send/receive ends before the scope
            // joins. A worker never waits for a second result slot.
            for (i, worker) in (start..end).zip(&workers) {
                check(stop)?;
                worker.send.send((i, frames(i))).map_err(|_| FAILED)?;
            }
            for (i, worker) in (start..end).zip(&workers) {
                check(stop)?;
                let (actual, result) = worker.receive.recv().map_err(|_| FAILED)?;
                if i != actual {
                    return Err(FAILED.into());
                }
                let map = result?;
                check(stop)?;
                validate(&map, frames(i))?;
                if let Some(c) = cache.as_mut() {
                    // Production Store rejects reads ahead of its current
                    // prefix. Only inspect the next index at commit time.
                    if c.read_cancellable(i, stop)?.is_some() {
                        return Err(BAD.into());
                    }
                    check(stop)?;
                    c.save_cancellable(i, &map, stop)?;
                }
                check(stop)?;
                append(map);
                progress(i + 1, count, false);
            }
        }
        check(stop)
    })?;
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CANCELLED, HOP};
    use std::{
        collections::BTreeMap,
        sync::{
            Barrier, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    fn fake(i: usize, frames: usize) -> Activations {
        Activations {
            notes: vec![[((i + 1) % 100) as f32 / 100.; 88]; frames],
            onsets: vec![[0.25; 88]; frames],
        }
    }

    #[derive(Default)]
    struct Prefix {
        data: Vec<Activations>,
        fail_read: Option<usize>,
        fail_save: Option<usize>,
    }

    impl Windows for Prefix {
        fn reusable_prefix(&self) -> Option<usize> {
            Some(self.data.len())
        }

        fn read(&mut self, i: usize) -> Result<Option<Activations>, String> {
            if self.fail_read == Some(i) || i > self.data.len() {
                return Err("read".into());
            }
            Ok(self.data.get(i).map(|a| Activations {
                notes: a.notes.clone(),
                onsets: a.onsets.clone(),
            }))
        }

        fn save(&mut self, i: usize, map: &Activations) -> Result<(), String> {
            if self.fail_save == Some(i) || i != self.data.len() {
                return Err("save".into());
            }
            self.data.push(Activations {
                notes: map.notes.clone(),
                onsets: map.onsets.clone(),
            });
            Ok(())
        }
    }

    #[test]
    fn parallel_windows_are_bounded_and_published_in_original_order() {
        let stop = AtomicBool::new(false);
        let active = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let barrier = Barrier::new(4);
        let finished = Mutex::new(Vec::new());
        let mut progress = Vec::new();
        let mut cache = Prefix::default();
        let samples = 8 * HOP + 1;
        let out = collect_parallel(
            samples,
            &stop,
            Some(&mut cache),
            4,
            || {
                |i, frames| {
                    let n = active.fetch_add(1, Ordering::AcqRel) + 1;
                    peak.fetch_max(n, Ordering::AcqRel);
                    if i < 4 {
                        barrier.wait();
                        thread::sleep(Duration::from_millis((3 - i) as u64 * 5));
                    }
                    finished.lock().unwrap().push(i);
                    active.fetch_sub(1, Ordering::AcqRel);
                    Ok(fake(i, frames))
                }
            },
            |done, total, restored| progress.push((done, total, restored)),
        )
        .unwrap();
        assert_eq!(peak.load(Ordering::Acquire), 4);
        assert_eq!(active.load(Ordering::Acquire), 0);
        assert_eq!(cache.data.len(), 9);
        assert_eq!(progress, (1..=9).map(|i| (i, 9, false)).collect::<Vec<_>>());
        let serial = collect(samples, &stop, None, |i, n| Ok(fake(i, n)), |_, _, _| {}).unwrap();
        assert_eq!(out.notes, serial.notes);
        assert_eq!(out.onsets, serial.onsets);
        assert_eq!(finished.into_inner().unwrap().len(), 9);
    }

    #[test]
    fn cancel_resume_keeps_only_committed_prefix_and_never_recomputes_it() {
        let samples = 9 * HOP + 1;
        let stop = AtomicBool::new(false);
        for threads in [2, 4, 8] {
            let mut cache = Prefix::default();
            let mut committed = Vec::new();
            let stopped = collect_parallel(
                samples,
                &stop,
                Some(&mut cache),
                threads,
                || |i, n| Ok(fake(i, n)),
                |done, _, _| {
                    committed.push(done);
                    if done == 3 {
                        stop.store(true, Ordering::Release);
                    }
                },
            );
            assert_eq!(stopped.err().as_deref(), Some(CANCELLED));
            assert_eq!(committed, [1, 2, 3]);
            assert_eq!(cache.data.len(), 3);
            stop.store(false, Ordering::Release);
            let computed = Mutex::new(Vec::new());
            let mut progress = Vec::new();
            let result = collect_parallel(
                samples,
                &stop,
                Some(&mut cache),
                threads,
                || {
                    |i, n| {
                        computed.lock().unwrap().push(i);
                        Ok(fake(i, n))
                    }
                },
                |done, total, restored| progress.push((done, total, restored)),
            )
            .unwrap();
            let mut computed = computed.into_inner().unwrap();
            computed.sort_unstable();
            assert_eq!(computed, (3..10).collect::<Vec<_>>());
            assert_eq!(
                progress,
                (1..=10).map(|i| (i, 10, i <= 3)).collect::<Vec<_>>()
            );
            let reference =
                collect(samples, &stop, None, |i, n| Ok(fake(i, n)), |_, _, _| {}).unwrap();
            assert_eq!(result.notes, reference.notes);
            assert_eq!(result.onsets, reference.onsets);
            let all_restored = collect_parallel(
                samples,
                &stop,
                Some(&mut cache),
                threads,
                || |_, _| panic!("restored window evaluated"),
                |_, _, restored| assert!(restored),
            )
            .unwrap();
            assert_eq!(all_restored.notes, reference.notes);
        }
    }

    #[test]
    fn read_save_invalid_result_and_panic_refuse_later_publication() {
        let stop = AtomicBool::new(false);
        let samples = 6 * HOP + 1;
        for mode in 0..5 {
            let mut cache = Prefix {
                fail_read: (mode == 0).then_some(2),
                fail_save: (mode == 1).then_some(2),
                ..Prefix::default()
            };
            let result = collect_parallel(
                samples,
                &stop,
                Some(&mut cache),
                4,
                || {
                    move |i, n| {
                        if i == 2 {
                            match mode {
                                2 => return Err("evaluation".into()),
                                3 => return Ok(fake(i, n + 1)),
                                4 => panic!("injected evaluator panic"),
                                _ => {}
                            }
                        }
                        Ok(fake(i, n))
                    }
                },
                |_, _, _| {},
            );
            assert!(result.is_err());
            assert_eq!(cache.data.len(), 2);
        }
    }

    #[test]
    fn sparse_store_preserves_serial_contract_and_worker_count_bounds() {
        struct Sparse(BTreeMap<usize, Activations>);
        impl Windows for Sparse {
            fn read(&mut self, i: usize) -> Result<Option<Activations>, String> {
                Ok(self.0.remove(&i))
            }
            fn save(&mut self, _: usize, _: &Activations) -> Result<(), String> {
                Ok(())
            }
        }
        let stop = AtomicBool::new(false);
        let samples = 3 * HOP + 1;
        let mut sparse = Sparse(BTreeMap::from([(1, fake(1, KEPT))]));
        let observed = Mutex::new(Vec::new());
        let result = collect_parallel(
            samples,
            &stop,
            Some(&mut sparse),
            8,
            || {
                |i, n| {
                    observed.lock().unwrap().push(i);
                    Ok(fake(i, n))
                }
            },
            |_, _, _| {},
        )
        .unwrap();
        assert_eq!(observed.into_inner().unwrap(), [0, 2, 3]);
        assert_eq!(result.notes.len(), frames_for(samples));
        for threads in [0, 9, 255] {
            assert!(
                collect_parallel(
                    samples,
                    &stop,
                    None,
                    threads,
                    || |_, _| panic!("invalid cap evaluated"),
                    |_, _, _| {}
                )
                .is_err()
            );
        }
    }
}
