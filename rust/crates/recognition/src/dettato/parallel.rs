//! Independent CPU work partitions. No parallel reduction, work stealing,
//! shared mutable tensor, nested graph execution or external dependency.
use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

const MAX_WORKERS: usize = 4;
const MIN_OPERATIONS: usize = 2_000_000;

// Experimental only: absent means the historical implementation and no
// counter updates. Both forced arms pay the same per-block receipt cost.
fn study_mode() -> Option<bool> {
    static MODE: OnceLock<Option<bool>> = OnceLock::new();
    *MODE.get_or_init(
        || match std::env::var("PIANINO_DETTATO_CALLER_BLOCKS").as_deref() {
            Ok("0") => Some(false),
            Ok("1") => Some(true),
            _ => None,
        },
    )
}

static BLOCK_COUNTS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];

pub(super) fn study_receipt() -> Option<(bool, usize, usize, usize, usize)> {
    let caller = study_mode()?;
    let [calls, partitions, spawned, inline] =
        BLOCK_COUNTS.each_ref().map(|v| v.load(Ordering::Relaxed));
    Some((caller, calls, partitions, spawned, inline))
}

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

/// Split only complete logical units. Each worker receives an exclusive
/// contiguous block and the absolute index of its first unit. Preserve the
/// serial arithmetic order inside a unit and join all workers on any error.
pub(super) fn blocks<T: Send>(
    data: &mut [T],
    stride: usize,
    count: usize,
    work: impl Fn(usize, &mut [T]) -> Result<(), String> + Sync,
) -> Result<(), String> {
    let mode = study_mode();
    let (partitions, spawned, inline) = blocks_mode(data, stride, count, mode == Some(true), work)?;
    if mode.is_some() && partitions != 0 {
        for (counter, value) in BLOCK_COUNTS.iter().zip([1, partitions, spawned, inline]) {
            counter.fetch_add(value, Ordering::Relaxed);
        }
    }
    Ok(())
}

fn blocks_mode<T: Send>(
    data: &mut [T],
    stride: usize,
    count: usize,
    caller: bool,
    work: impl Fn(usize, &mut [T]) -> Result<(), String> + Sync,
) -> Result<(usize, usize, usize), String> {
    if stride == 0
        || data.is_empty()
        || data.len() % stride != 0
        || !(1..=MAX_WORKERS).contains(&count)
    {
        return Err(super::INVALID.into());
    }
    let units = data.len() / stride;
    if count == 1 || units == 1 {
        work(0, data)?;
        return Ok((0, 0, 0));
    }
    let chunk = units.div_ceil(count);
    let partitions = units.div_ceil(chunk);
    let failed = || "Вычислительный поток Dettato завершился с ошибкой".to_owned();
    thread::scope(|scope| {
        let (first, rest) = if caller {
            let (first, rest) = data.split_at_mut(chunk * stride);
            (Some(first), rest)
        } else {
            (None, data)
        };
        let inline = usize::from(first.is_some());
        let mut jobs = Vec::with_capacity(partitions - inline);
        let mut result = Ok(());
        for (index, block) in rest.chunks_mut(chunk * stride).enumerate() {
            let work = &work;
            match thread::Builder::new()
                .spawn_scoped(scope, move || work((index + inline) * chunk, block))
            {
                Ok(job) => jobs.push(job),
                Err(_) => {
                    result = Err("Не удалось создать поток Dettato".into());
                    break;
                }
            }
        }
        let spawned = jobs.len();
        if let Some(first) = first {
            // Match the former fresh worker's thread-local limit. Its
            // independent work cannot see the caller's scoped JOB limit.
            let previous = LIMIT.replace(None);
            let done = catch_unwind(AssertUnwindSafe(|| work(0, first)));
            LIMIT.set(previous);
            if result.is_ok() {
                result = done.unwrap_or_else(|_| Err(failed()));
            }
        }
        // First logical partition's error still wins over later ones;
        // join all successfully started workers, even after cancellation.
        for job in jobs {
            let done = job.join().unwrap_or_else(|_| Err(failed()));
            if result.is_ok() {
                result = done;
            }
        }
        result.map(|()| (partitions, spawned, inline))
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

    #[test]
    fn caller_block_partitioning_preserves_indices_and_reduces_thread_launches() {
        let caller = thread::current().id();
        for units in 1..=19 {
            for count in 1..=4 {
                let mut baseline = vec![0; units * 3];
                let mut candidate = baseline.clone();
                let base = blocks_mode(&mut baseline, 3, count, false, |first, rows| {
                    for (i, row) in rows.chunks_exact_mut(3).enumerate() {
                        row.fill(first + i);
                    }
                    if units > 1 && count > 1 {
                        assert_ne!(thread::current().id(), caller);
                    }
                    Ok(())
                })
                .unwrap();
                let next = blocks_mode(&mut candidate, 3, count, true, |first, rows| {
                    for (i, row) in rows.chunks_exact_mut(3).enumerate() {
                        row.fill(first + i);
                    }
                    assert_eq!(thread::current().id() == caller, first == 0);
                    Ok(())
                })
                .unwrap();
                assert_eq!(candidate, baseline);
                if count == 1 || units == 1 {
                    assert_eq!(base, (0, 0, 0));
                    assert_eq!(next, base);
                } else {
                    assert_eq!(base.0, units.div_ceil(units.div_ceil(count)));
                    assert_eq!(base, (base.0, base.0, 0));
                    assert_eq!(next, (base.0, base.0 - 1, 1));
                }
            }
        }
    }

    #[test]
    fn caller_block_preserves_error_order_joins_and_thread_local_limit() {
        for caller in [false, true] {
            let visited = AtomicUsize::new(0);
            let mut data = [0; 12];
            let err = blocks_mode(&mut data, 1, 3, caller, |first, rows| {
                visited.fetch_add(1, Ordering::Relaxed);
                rows.fill(first);
                Err(format!("failure-{first}"))
            })
            .unwrap_err();
            assert_eq!(err, "failure-0");
            assert_eq!(visited.load(Ordering::Relaxed), 3);
            limited(1, || {
                let err = blocks_mode(&mut data, 1, 3, caller, |first, rows| {
                    assert_eq!(LIMIT.get(), None);
                    rows.fill(first);
                    if first == 0 {
                        panic!("fixture worker panic");
                    }
                    Ok(())
                })
                .unwrap_err();
                assert_eq!(LIMIT.get(), Some(1));
                assert!(err.contains("Вычислительный поток"));
                Ok(())
            })
            .unwrap();
        }
    }
}
