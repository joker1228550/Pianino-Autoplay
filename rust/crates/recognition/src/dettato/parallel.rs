//! Independent CPU work partitions. No parallel reduction, work stealing,
//! shared mutable tensor, nested graph execution or external dependency.
use std::{cell::Cell, sync::OnceLock, thread};

const MAX_WORKERS: usize = 4;
const MIN_OPERATIONS: usize = 2_000_000;

thread_local! {
    static LIMIT: Cell<Option<usize>> = const { Cell::new(None) };
}

pub(super) fn limited<T>(
    limit: usize,
    work: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if !(1..=8).contains(&limit) {
        return Err(super::INVALID.into());
    }
    struct Restore(Option<usize>);
    impl Drop for Restore {
        fn drop(&mut self) {
            LIMIT.set(self.0);
        }
    }
    let inherited = LIMIT.get().map_or(limit, |outer| outer.min(limit));
    let _restore = Restore(LIMIT.replace(Some(inherited)));
    work()
}

pub(super) fn worker_cap() -> usize {
    static AVAILABLE: OnceLock<usize> = OnceLock::new();
    let available = *AVAILABLE.get_or_init(|| {
        let available = thread::available_parallelism().map_or(1, |n| n.get().min(MAX_WORKERS));
        // Explicit diagnostic/process limit only; never increase beyond
        // available CPUs or the hard memory/worker cap.
        let requested = std::env::var("PIANINO_DETTATO_CPU_LIMIT")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|n| (1..=MAX_WORKERS).contains(n))
            .unwrap_or(MAX_WORKERS);
        available.min(requested)
    });
    available.min(LIMIT.get().unwrap_or(MAX_WORKERS))
}

pub(super) fn workers(groups: usize, operations: usize) -> usize {
    let available = worker_cap();
    if operations < MIN_OPERATIONS {
        1
    } else {
        available.min(groups).max(1)
    }
}

/// Explicit research route, never an automatic change to the accepted
/// inference path. It reuses the same CPU budget and introduces no nested
/// workers, model weights or changed arithmetic.
pub(super) fn postprocess_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_POSTPROCESS").as_deref() == Ok("1"))
}

pub(super) fn postprocess_workers(stage: &str, groups: usize, operations: usize) -> usize {
    let candidate = postprocess_enabled();
    let count = if candidate && operations >= 100_000 {
        worker_cap().min(groups).max(1)
    } else {
        1
    };
    static REPORT: OnceLock<bool> = OnceLock::new();
    if *REPORT
        .get_or_init(|| std::env::var("PIANINO_DETTATO_POSTPROCESS_REPORT").as_deref() == Ok("1"))
    {
        eprintln!(
            r#"{{"postprocess_stage":"{stage}","candidate":{candidate},"workers":{count},"units":{groups},"worker_cap":{}}}"#,
            worker_cap()
        );
    }
    count
}

/// Independent spectral frames and complete PCEN channels may share the
/// existing task worker cap. No new thread pool or nested parallel graph.
/// Until integrated admission, missing or unknown settings retain serial.
/// Explicit PIANINO_DETTATO_SPECTRAL_SERIAL=0 enables this research route.
pub(super) fn spectral_workers(stage: &str, groups: usize, operations: usize) -> usize {
    static SERIAL: OnceLock<bool> = OnceLock::new();
    static REPORT: OnceLock<bool> = OnceLock::new();
    let count = if *SERIAL
        .get_or_init(|| std::env::var("PIANINO_DETTATO_SPECTRAL_SERIAL").as_deref() != Ok("0"))
    {
        1
    } else {
        workers(groups, operations)
    };
    if *REPORT
        .get_or_init(|| std::env::var("PIANINO_DETTATO_SPECTRAL_REPORT").as_deref() == Ok("1"))
    {
        eprintln!(
            r#"{{"spectral_stage":"{stage}","workers":{count},"units":{groups},"worker_cap":{}}}"#,
            worker_cap()
        );
    }
    count
}

/// Explicit comparison route. The caller owns one exclusive partition
/// instead of waiting while every partition creates a new OS thread.
pub(super) fn owner_partition() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_OWNER_PARTITION").as_deref() == Ok("1"))
}

/// Split only complete logical units. Each worker receives an exclusive
/// contiguous block and the absolute index of its first unit. Preserve the
/// serial arithmetic order inside a unit and join all workers on any error.
pub(super) fn blocks<T: Send>(
    data: &mut [T],
    stride: usize,
    count: usize,
    work: impl Fn(usize, &mut [T]) -> Result<(), String> + Sync,
) -> Result<(), String> {
    blocks_mode(data, stride, count, owner_partition(), work)
}

fn blocks_mode<T: Send>(
    data: &mut [T],
    stride: usize,
    count: usize,
    owner: bool,
    work: impl Fn(usize, &mut [T]) -> Result<(), String> + Sync,
) -> Result<(), String> {
    if stride == 0
        || data.is_empty()
        || data.len() % stride != 0
        || !(1..=MAX_WORKERS).contains(&count)
    {
        return Err(super::INVALID.into());
    }
    let units = data.len() / stride;
    if count == 1 || units == 1 {
        return work(0, data);
    }
    let chunk = units.div_ceil(count);
    thread::scope(|scope| {
        let mut jobs = Vec::with_capacity(count);
        let mut result = Ok(());
        let mut parts = data.chunks_mut(chunk * stride).enumerate();
        let local = if owner { parts.next() } else { None };
        for (index, block) in parts {
            let work = &work;
            match thread::Builder::new().spawn_scoped(scope, move || work(index * chunk, block)) {
                Ok(job) => jobs.push(job),
                Err(_) => {
                    result = Err("Не удалось создать поток Dettato".into());
                    break;
                }
            }
        }
        if result.is_ok()
            && let Some((index, block)) = local
        {
            // Match the spawned-worker panic boundary. No task returns
            // until all already-started exclusive partitions have joined.
            result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                work(index * chunk, block)
            }))
            .unwrap_or_else(|_| {
                Err("Вычислительный поток Dettato завершился с ошибкой".into())
            });
        }
        for job in jobs {
            let done = job.join().unwrap_or_else(|_| {
                Err("Вычислительный поток Dettato завершился с ошибкой".into())
            });
            if result.is_ok() {
                result = done;
            }
        }
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn explicit_job_limit_restores_after_nested_work_and_failure() {
        let previous = worker_cap();
        limited(1, || {
            assert_eq!(worker_cap(), 1);
            limited(8, || {
                assert_eq!(worker_cap(), 1);
                Ok(())
            })?;
            assert_eq!(worker_cap(), 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(worker_cap(), previous);
        assert!(limited::<()>(1, || Err("cancelled".into())).is_err());
        assert_eq!(worker_cap(), previous);
        for invalid in [0, 9] {
            assert!(limited(invalid, || Ok(())).is_err());
        }
    }

    #[test]
    fn owner_partition_preserves_exact_geometry_and_joins_on_failure() {
        let caller = thread::current().id();
        for units in 1..=17 {
            for count in 1..=4 {
                let mut reference = vec![0usize; units * 3];
                let mut candidate = reference.clone();
                let calculate = |first: usize, rows: &mut [usize]| {
                    for (i, row) in rows.chunks_exact_mut(3).enumerate() {
                        row.copy_from_slice(&[first + i, (first + i) * 7, 19]);
                    }
                    Ok(())
                };
                blocks_mode(&mut reference, 3, count, false, calculate).unwrap();
                blocks_mode(&mut candidate, 3, count, true, |first, rows| {
                    if first == 0 {
                        assert_eq!(thread::current().id(), caller);
                    } else {
                        assert_ne!(thread::current().id(), caller);
                    }
                    calculate(first, rows)
                })
                .unwrap();
                assert_eq!(candidate, reference);
            }
        }
        let mut values = [0; 12];
        let visited = AtomicUsize::new(0);
        let failure = blocks_mode(&mut values, 1, 4, true, |first, _| {
            visited.fetch_add(1, Ordering::AcqRel);
            if first == 0 {
                panic!("owned partition panic");
            }
            Err("secondary failure".into())
        });
        assert!(failure.unwrap_err().contains("Вычислительный поток"));
        assert_eq!(visited.load(Ordering::Acquire), 4);
    }

    #[test]
    fn exclusive_partitions_keep_absolute_indices_and_join_failures() {
        let mut values = vec![0; 7 * 3];
        blocks(&mut values, 3, 4, |first, rows| {
            for (i, row) in rows.chunks_exact_mut(3).enumerate() {
                row.fill(first + i);
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(values, (0..7).flat_map(|i| [i; 3]).collect::<Vec<_>>());
        let visited = AtomicUsize::new(0);
        assert!(
            blocks(&mut values, 3, 3, |first, _| {
                visited.fetch_add(1, Ordering::Relaxed);
                if first == 0 {
                    Err("test".into())
                } else {
                    Ok(())
                }
            })
            .is_err()
        );
        assert_eq!(visited.load(Ordering::Relaxed), 3);
        assert!(blocks(&mut values, 4, 2, |_, _| unreachable!()).is_err());
        assert_eq!(workers(20, 1), 1);
        assert!((1..=4).contains(&workers(20, usize::MAX)));
    }
}
