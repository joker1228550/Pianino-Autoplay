//! Opt-in two-window CPU scheduling for the exact LaneNet graph.
//! Only two independent windows may coexist. The original owner still
//! accumulates probabilities and half taps strictly in chronological order.
//! Per-window work has a scoped sub-budget; no reduction is parallelized.
use super::{Frame, Maps, PAD, STEP, WINDOW, average, window_input};
use crate::{check, dettato::parallel};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::atomic::AtomicBool,
    thread,
};

const FAILED: &str = "Вычислительный поток окна Dettato завершился с ошибкой";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::dettato) struct Stats {
    pub windows: usize,
    pub pairs: usize,
    pub inner_cap: usize,
}

pub(in crate::dettato) fn run<T: Send>(
    pcm: &[f32],
    stop: &AtomicBool,
    cap: usize,
    evaluate: impl Fn(usize, &[f32], &AtomicBool) -> Result<T, String> + Sync,
    mut consume: impl FnMut(usize, T, &mut [Frame]) -> Result<(), String>,
) -> Result<(Maps, Stats), String> {
    if !(1..=4).contains(&cap) {
        return Err(super::INVALID.into());
    }
    let mut stats = Stats {
        inner_cap: (cap / 2).max(1),
        ..Stats::default()
    };
    let mut buffered = None;
    let maps = average(pcm, stop, |start, input, output| {
        check(stop)?;
        let value = if let Some((expected, value)) = buffered.take() {
            if expected != start {
                return Err(super::INVALID.into());
            }
            value
        } else {
            let next = start + STEP;
            if cap >= 2 && next < pcm.len() + PAD {
                let mut next_input = vec![0.; WINDOW];
                window_input(pcm, next, &mut next_input);
                let budget = stats.inner_cap as u8;
                let (first, second) = thread::scope(|scope| {
                    let evaluate = &evaluate;
                    let job = thread::Builder::new()
                        .name("dettato-window".into())
                        .spawn_scoped(scope, move || {
                            parallel::limited(usize::from(budget), || {
                                evaluate(next, &next_input, stop)
                            })
                        })
                        .map_err(|_| FAILED.to_owned())?;
                    let first = catch_unwind(AssertUnwindSafe(|| {
                        parallel::limited(usize::from(budget), || evaluate(start, input, stop))
                    }))
                    .unwrap_or_else(|_| Err(FAILED.into()));
                    let second = job.join().unwrap_or_else(|_| Err(FAILED.into()));
                    Ok::<_, String>((first?, second?))
                })?;
                check(stop)?;
                buffered = Some((next, second));
                stats.pairs += 1;
                first
            } else {
                parallel::limited(cap, || evaluate(start, input, stop))?
            }
        };
        check(stop)?;
        consume(start, value, output)?;
        stats.windows += 1;
        Ok(())
    })?;
    if buffered.is_some() {
        return Err(super::INVALID.into());
    }
    Ok((maps, stats))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn evaluate(start: usize, input: &[f32]) -> Vec<Frame> {
        // Depends on the actual padded source, including both endpoints.
        (0..super::super::FRAMES)
            .map(|frame| {
                let v = input[frame * 320] + input[frame * 320 + 319];
                std::array::from_fn(|head| {
                    std::array::from_fn(|key| {
                        ((v.to_bits() as usize + start + head * 3 + key * 5) % 127) as f32 / 127.
                    })
                })
            })
            .collect()
    }

    #[test]
    fn paired_windows_match_reference_padding_order_and_all_probability_bits() {
        let stop = AtomicBool::new(false);
        for len in [1, 32_000, 64_001, 101_000, 400_000] {
            let pcm: Vec<_> = (0..len).map(|i| (i % 177) as f32 / 177.).collect();
            let expected = average(&pcm, &stop, |start, x, out| {
                out.copy_from_slice(&evaluate(start, x));
                Ok(())
            })
            .unwrap();
            for cap in 1..=4 {
                let mut order = Vec::new();
                let calls = AtomicUsize::new(0);
                let (actual, stats) = run(
                    &pcm,
                    &stop,
                    cap,
                    |start, x, _| {
                        calls.fetch_add(1, Ordering::AcqRel);
                        assert!(parallel::worker_cap() <= cap);
                        Ok(evaluate(start, x))
                    },
                    |start, maps, out| {
                        order.push(start);
                        out.copy_from_slice(&maps);
                        Ok(())
                    },
                )
                .unwrap();
                let starts = super::super::starts(len).collect::<Vec<_>>();
                assert_eq!(order, starts);
                assert_eq!(calls.load(Ordering::Acquire), starts.len());
                assert_eq!(stats.windows, starts.len());
                assert_eq!(stats.pairs, if cap >= 2 { starts.len() / 2 } else { 0 });
                for (a, b) in [
                    (expected.all.as_slice(), actual.all.as_slice()),
                    (expected.alternate.as_slice(), actual.alternate.as_slice()),
                ] {
                    assert_eq!(a.len(), b.len());
                    assert!(
                        a.iter()
                            .flatten()
                            .flatten()
                            .zip(b.iter().flatten().flatten())
                            .all(|(a, b)| a.to_bits() == b.to_bits())
                    );
                }
            }
        }
    }

    #[test]
    fn failed_pair_joins_both_workers_without_publishing_a_partial_window() {
        let stop = AtomicBool::new(false);
        let completed = AtomicUsize::new(0);
        let pcm = vec![0.; 64_000];
        for fail in [0, STEP] {
            completed.store(0, Ordering::Release);
            let result = run(
                &pcm,
                &stop,
                2,
                |start, _, _| {
                    completed.fetch_add(1, Ordering::AcqRel);
                    if start == fail {
                        Err::<(), String>("exact failure".into())
                    } else {
                        Ok(())
                    }
                },
                |_, _, _| panic!("partial result reached owner"),
            );
            assert_eq!(result.err().as_deref(), Some("exact failure"));
            assert_eq!(completed.load(Ordering::Acquire), 2);
        }
        let result = run(
            &pcm,
            &stop,
            2,
            |_, _, flag| {
                flag.store(true, Ordering::Release);
                Ok(())
            },
            |_, _, _| panic!("cancelled result reached owner"),
        );
        assert_eq!(result.err().as_deref(), Some(crate::CANCELLED));
    }
}
