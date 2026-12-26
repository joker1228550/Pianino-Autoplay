//! Cancel an expensive historical event ordering without another full event
//! buffer. Live journals usually arrive sorted, so check that case first.
use super::{ReviewEvent, check_read, check_read_at};

struct Progress<'a, F> {
    cancelled: &'a F,
    steps: usize,
}

impl<F: Fn() -> bool> Progress<'_, F> {
    fn step(&mut self) -> Result<(), &'static str> {
        check_read_at(self.steps, self.cancelled)?;
        self.steps += 1;
        Ok(())
    }
}

fn key(event: &ReviewEvent) -> (u64, u64) {
    (event.position(), event.id)
}

fn sift(
    events: &mut [ReviewEvent],
    mut root: usize,
    end: usize,
    progress: &mut Progress<'_, impl Fn() -> bool>,
) -> Result<(), &'static str> {
    loop {
        progress.step()?;
        let mut child = 2 * root + 1;
        if child >= end {
            return Ok(());
        }
        if child + 1 < end && key(&events[child]) < key(&events[child + 1]) {
            child += 1;
        }
        if key(&events[root]) >= key(&events[child]) {
            return Ok(());
        }
        events.swap(root, child);
        root = child;
    }
}

fn heap(
    events: &mut [ReviewEvent],
    progress: &mut Progress<'_, impl Fn() -> bool>,
) -> Result<(), &'static str> {
    for root in (0..events.len() / 2).rev() {
        progress.step()?;
        sift(events, root, events.len(), progress)?;
    }
    for end in (1..events.len()).rev() {
        progress.step()?;
        events.swap(0, end);
        sift(events, 0, end, progress)?;
    }
    Ok(())
}

fn partition(
    events: &mut [ReviewEvent],
    progress: &mut Progress<'_, impl Fn() -> bool>,
) -> Result<usize, &'static str> {
    let mut sample = [
        key(&events[0]),
        key(&events[events.len() / 2]),
        key(events.last().unwrap()),
    ];
    sample.sort_unstable();
    let pivot = sample[1];
    let (mut left, mut right) = (0, events.len());
    while left < right {
        while left < right {
            progress.step()?;
            if key(&events[left]) >= pivot {
                break;
            }
            left += 1;
        }
        while left < right {
            progress.step()?;
            if key(&events[right - 1]) <= pivot {
                break;
            }
            right -= 1;
        }
        if left < right {
            progress.step()?;
            events.swap(left, right - 1);
            left += 1;
            right -= 1;
        }
    }
    Ok(left)
}

fn range(
    events: &mut [ReviewEvent],
    depth: usize,
    progress: &mut Progress<'_, impl Fn() -> bool>,
) -> Result<(), &'static str> {
    check_read(progress.cancelled)?;
    if events.len() <= 1024 {
        // A library sort never receives the full archive: at most one
        // bounded block lies between these two cancellation checks.
        events.sort_unstable_by_key(key);
    } else if depth == 0 {
        // Adversarial pivot shapes cannot produce quadratic work or an
        // unbounded recursion stack. The fallback is cancellable as well.
        heap(events, progress)?;
    } else {
        let split = partition(events, progress)?;
        if split == 0 || split == events.len() {
            heap(events, progress)?;
        } else {
            let (left, right) = events.split_at_mut(split);
            range(left, depth - 1, progress)?;
            range(right, depth - 1, progress)?;
        }
    }
    check_read(progress.cancelled)
}

pub(super) fn events(
    events: &mut [ReviewEvent],
    cancelled: &impl Fn() -> bool,
) -> Result<(), &'static str> {
    check_read(cancelled)?;
    let mut progress = Progress {
        cancelled,
        steps: 0,
    };
    let (mut ascending, mut descending) = (true, true);
    for pair in events.windows(2) {
        progress.step()?;
        let order = key(&pair[0]).cmp(&key(&pair[1]));
        ascending &= order.is_le();
        descending &= order.is_ge();
        if !ascending && !descending {
            break;
        }
    }
    if !ascending {
        if descending {
            for left in 0..events.len() / 2 {
                progress.step()?;
                events.swap(left, events.len() - left - 1);
            }
        } else {
            let depth = 2 * events.len().ilog2() as usize;
            range(events, depth, &mut progress)?;
        }
    }
    check_read(cancelled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::practice::Grade;
    use std::cell::Cell;

    fn fixture(count: usize) -> Vec<ReviewEvent> {
        let mut state = 1_u64;
        (0..count)
            .map(|i| {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                ReviewEvent {
                    id: i as u64 + 1,
                    attack_id: None,
                    expected_frame: None,
                    actual_frame: Some(state % 31),
                    expected_pitch: None,
                    actual_pitch: Some(60),
                    error_ms: None,
                    grade: Grade::Wrong,
                }
            })
            .collect()
    }

    #[test]
    fn cooperative_order_matches_full_sort_for_empty_short_reverse_and_tied_events() {
        for count in [0, 1, 2, 3, 255, 256, 257, 4097] {
            let original = fixture(count);
            let mut expected = original.clone();
            expected.sort_unstable_by_key(key);
            for mut candidate in [
                original,
                expected.clone(),
                expected.iter().rev().copied().collect(),
            ] {
                events(&mut candidate, &|| false).unwrap();
                assert_eq!(candidate, expected);
            }
        }
    }

    #[test]
    fn exhausted_partition_depth_uses_bounded_in_place_fallback() {
        let mut input = fixture(4097);
        let mut expected = input.clone();
        expected.sort_unstable_by_key(key);
        range(
            &mut input,
            0,
            &mut Progress {
                cancelled: &|| false,
                steps: 0,
            },
        )
        .unwrap();
        assert_eq!(input, expected);
        let calls = Cell::new(0);
        let cancelled = || {
            calls.set(calls.get() + 1);
            calls.get() == 3
        };
        assert_eq!(
            range(
                &mut input,
                0,
                &mut Progress {
                    cancelled: &cancelled,
                    steps: 0
                }
            ),
            Err("Чтение подробностей отменено."),
        );
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn every_sort_checkpoint_can_cancel_including_sorted_scan_and_final_return() {
        for shape in ["mixed", "sorted", "reverse"] {
            let mut original = fixture(2049);
            if shape != "mixed" {
                original.sort_unstable_by_key(key);
            }
            if shape == "reverse" {
                original.reverse();
            }
            let calls = Cell::new(0);
            events(&mut original.clone(), &|| {
                calls.set(calls.get() + 1);
                false
            })
            .unwrap();
            for stop_at in 1..=calls.get() {
                let seen = Cell::new(0);
                let mut candidate = original.clone();
                let result = events(&mut candidate, &|| {
                    seen.set(seen.get() + 1);
                    seen.get() == stop_at
                });
                assert_eq!(result, Err("Чтение подробностей отменено."));
                assert_eq!(seen.get(), stop_at);
            }
        }
    }

    #[test]
    #[ignore = "explicit release comparison of the maximum retained event ordering"]
    fn measured_full_bound_event_ordering() {
        use std::time::Instant;
        let source = fixture(super::super::super::MAX_REVIEW_EVENTS);
        for shape in ["mixed", "sorted", "reverse"] {
            let mut input = source.clone();
            if shape != "mixed" {
                input.sort_unstable_by_key(key);
            }
            if shape == "reverse" {
                input.reverse();
            }
            let mut reference = input.clone();
            let start = Instant::now();
            reference.sort_unstable_by_key(key);
            let reference_ms = start.elapsed().as_secs_f64() * 1000.;
            let start = Instant::now();
            events(&mut input, &|| false).unwrap();
            let cancellable_ms = start.elapsed().as_secs_f64() * 1000.;
            assert_eq!(input, reference);
            eprintln!(
                "review_sort shape={shape} events={} reference_ms={reference_ms:.3} cancellable_ms={cancellable_ms:.3}",
                input.len()
            );
        }
    }
}
