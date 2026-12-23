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

/// Split only complete logical units. Each worker receives an exclusive
/// contiguous block and the absolute index of its first unit. Preserve the
/// serial arithmetic order inside a unit and join all workers on any error.
pub(super) fn blocks<T: Send>(
    data: &mut [T],
    stride: usize,
    count: usize,
    work: impl Fn(usize, &mut [T]) -> Result<(), String> + Sync,
) -> Result<(), String> {
    if stride == 0
        || data.is_empty()
        || data.len() % stride != 0
        || !(1..=MAX_WORKERS).contains(&count)
    {
        return Err(super::INVALID.into());
    }
    // Explicit internal callers must not bypass a smaller job budget.
    // Keep the existing requested geometry when no scope was imposed.
    let count = count.min(LIMIT.get().unwrap_or(MAX_WORKERS));
    let units = data.len() / stride;
    if count == 1 || units == 1 {
        return work(0, data);
    }
    let chunk = units.div_ceil(count);
    thread::scope(|scope| {
        let mut jobs = Vec::with_capacity(count);
        let mut result = Ok(());
        for (index, block) in data.chunks_mut(chunk * stride).enumerate() {
            let work = &work;
            match thread::Builder::new().spawn_scoped(scope, move || {
                // A thread-local job limit is not inherited by a new OS
                // thread. This worker already owns one slot from the
                // parent partition. Any nested operation must reuse it.
                limited(1, || work(index * chunk, block))
            }) {
                Ok(job) => jobs.push(job),
                Err(_) => {
                    result = Err("Не удалось создать поток Dettato".into());
                    break;
                }
            }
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
    fn nested_partitions_cannot_escape_an_explicit_task_worker_budget() {
        let original = worker_cap();
        let mut values = [0usize; 24];
        let outer = AtomicUsize::new(0);
        let inner = AtomicUsize::new(0);
        limited(2, || {
            blocks(&mut values, 1, 4, |first, rows| {
                outer.fetch_add(1, Ordering::AcqRel);
                assert_eq!(worker_cap(), 1);
                let owner = thread::current().id();
                blocks(rows, 1, 4, |offset, rows| {
                    inner.fetch_add(1, Ordering::AcqRel);
                    assert_eq!(thread::current().id(), owner);
                    assert_eq!(offset, 0);
                    for (i, row) in rows.iter_mut().enumerate() {
                        *row = first + i;
                    }
                    Ok(())
                })
            })
        })
        .unwrap();
        assert_eq!(outer.load(Ordering::Acquire), 2);
        assert_eq!(inner.load(Ordering::Acquire), 2);
        assert_eq!(values, std::array::from_fn(|i| i));
        assert_eq!(worker_cap(), original);
        let owner = thread::current().id();
        limited(1, || {
            blocks(&mut values, 1, 4, |first, rows| {
                assert_eq!(thread::current().id(), owner);
                assert_eq!(first, 0);
                assert_eq!(rows.len(), 24);
                assert_eq!(worker_cap(), 1);
                Ok(())
            })
        })
        .unwrap();
        assert_eq!(worker_cap(), original);
    }

    #[test]
    fn scoped_nested_failures_join_all_started_partitions_and_restore_owner_limit() {
        let original = worker_cap();
        let mut values = [0; 12];
        let visited = AtomicUsize::new(0);
        let error = limited(3, || {
            blocks(&mut values, 1, 4, |first, rows| {
                visited.fetch_add(1, Ordering::AcqRel);
                blocks(rows, 1, 4, |_, _| {
                    assert_eq!(worker_cap(), 1);
                    if first == 0 {
                        return Err("nested failure".into());
                    }
                    Ok(())
                })
            })
        })
        .unwrap_err();
        assert_eq!(visited.load(Ordering::Acquire), 3);
        assert_eq!(error, "nested failure");
        assert_eq!(worker_cap(), original);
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
