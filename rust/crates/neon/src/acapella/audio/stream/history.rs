//! Bounded exact PCM history for small backward/forward seeks on compressed
//! sources. No device, disk cache or decoder ownership. The retained interval
//! always ends at the current decoder cursor. Raw i16 is stored before gain.
use std::collections::VecDeque;

#[cfg(any(windows, test))]
const MAX_FRAMES: usize = 512 * 1024;
const INVALID: &str = "Нарушена последовательность кэша вокала.";

pub(super) struct History {
    first: u64,
    end: u64,
    limit: usize,
    samples: VecDeque<i16>,
    #[cfg(test)]
    copied: u64,
}

impl History {
    #[cfg(any(windows, test))]
    pub(super) fn new(frames: u64) -> Result<Self, String> {
        let limit = frames.min(MAX_FRAMES as u64) as usize;
        if limit == 0 {
            return Err(INVALID.into());
        }
        // Analysis-only readers never need a PCM cache allocation.
        Ok(Self {
            first: 0,
            end: 0,
            limit,
            samples: VecDeque::new(),
            #[cfg(test)]
            copied: 0,
        })
    }

    pub(super) fn clear(&mut self) {
        self.first = 0;
        self.end = 0;
        self.samples.clear();
    }

    /// Earliest useful frame once the seek reaches its target. No decoder
    /// reads are skipped; only PCM that would be evicted is not copied.
    pub(super) fn floor_for(&self, target: u64) -> u64 {
        target.saturating_sub(self.limit as u64)
    }

    pub(super) fn append(
        &mut self,
        start: u64,
        pcm: &[i16],
        retain_from: u64,
    ) -> Result<(), String> {
        if start != self.end {
            return Err(INVALID.into());
        }
        let end = start.checked_add(pcm.len() as u64).ok_or(INVALID)?;
        let ignored = retain_from.saturating_sub(start).min(pcm.len() as u64) as usize;
        let pcm = &pcm[ignored..];
        if ignored != 0 {
            self.samples.clear();
        }
        // Lazily allocate the same bounded storage when an actual read
        // needs it. A preparation-only or distant skipped prefix stays empty.
        if !pcm.is_empty() && self.samples.capacity() < self.limit {
            self.samples
                .try_reserve_exact(self.limit - self.samples.len())
                .map_err(|_| "Недостаточно памяти для локальной перемотки вокала.")?;
        }
        let pcm = if pcm.len() >= self.limit {
            self.samples.clear();
            &pcm[pcm.len() - self.limit..]
        } else {
            let evict = (self.samples.len() + pcm.len()).saturating_sub(self.limit);
            drop(self.samples.drain(..evict));
            pcm
        };
        self.samples.extend(pcm);
        #[cfg(test)]
        {
            self.copied += pcm.len() as u64;
        }
        self.end = end;
        self.first = end - self.samples.len() as u64;
        Ok(())
    }

    /// A miss changes neither cursor nor data. A hit may stop exactly at
    /// the decoder cursor, allowing the caller to decode only the suffix.
    pub(super) fn copy(&self, start: u64, dst: &mut [i16]) -> usize {
        if start < self.first || start >= self.end {
            return 0;
        }
        let offset = (start - self.first) as usize;
        let count = dst.len().min(self.samples.len() - offset);
        let (a, b) = self.samples.as_slices();
        if offset >= a.len() {
            let at = offset - a.len();
            dst[..count].copy_from_slice(&b[at..at + count]);
        } else {
            let n = count.min(a.len() - offset);
            dst[..n].copy_from_slice(&a[offset..offset + n]);
            dst[n..count].copy_from_slice(&b[..count - n]);
        }
        count
    }

    #[cfg(test)]
    pub(super) fn retained(&self) -> usize {
        self.samples.len()
    }

    #[cfg(test)]
    pub(super) fn copied(&self) -> u64 {
        self.copied
    }

    #[cfg(test)]
    pub(super) fn allocated(&self) -> usize {
        self.samples.capacity()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy_history_and_skipped_prefix_keep_exact_final_ring() {
        let mut old = History::new(17).unwrap();
        let mut new = History::new(17).unwrap();
        let target = 1003;
        let floor = new.floor_for(target);
        assert_eq!(new.allocated(), 0);
        for at in (0..target).step_by(11) {
            let end = (at + 11).min(target);
            let pcm = (at..end).map(|i| i as i16).collect::<Vec<_>>();
            old.append(at, &pcm, 0).unwrap();
            new.append(at, &pcm, floor).unwrap();
            if end <= floor {
                assert_eq!(new.retained(), 0);
                assert_eq!(new.allocated(), 0);
            }
        }
        assert_eq!(new.copied(), 17);
        assert_eq!(old.copied(), target);
        assert_eq!(new.retained(), old.retained());
        for at in floor - 1..=target {
            let mut a = [-1; 20];
            let mut b = a;
            assert_eq!(new.copy(at, &mut a), old.copy(at, &mut b));
            assert_eq!(a, b);
        }
        old.append(target, &[1, 2, 3], 0).unwrap();
        new.append(target, &[1, 2, 3], 0).unwrap();
        for at in floor..target + 3 {
            let mut a = [-1; 20];
            let mut b = a;
            assert_eq!(new.copy(at, &mut a), old.copy(at, &mut b));
            assert_eq!(a, b);
        }
    }

    #[test]
    #[ignore = "paired rolling PCM cache work, not whole decoder CPU"]
    fn measured_discarded_pcm_history() {
        use std::{hint::black_box, time::Instant};

        let target = 79_380_000u64;
        let mut timings = [Vec::new(), Vec::new()];
        let pcm: [i16; 4096] = std::array::from_fn(|i| (i * 73) as i16);
        for pair in 0..5 {
            let mut results = [None, None];
            for arm in [pair % 2, 1 - pair % 2] {
                let mut history = History::new(target).unwrap();
                let floor = if arm == 0 {
                    0
                } else {
                    history.floor_for(target)
                };
                let begin = Instant::now();
                let mut at = 0;
                while at < target {
                    let n = (target - at).min(pcm.len() as u64) as usize;
                    history.append(at, black_box(&pcm[..n]), floor).unwrap();
                    at += n as u64;
                }
                let elapsed = begin.elapsed().as_nanos();
                let mut retained = vec![0; history.retained()];
                assert_eq!(
                    history.copy(target - retained.len() as u64, &mut retained),
                    retained.len()
                );
                results[arm] = Some(retained);
                timings[arm].push(elapsed);
                assert_eq!(history.copied(), if arm == 0 { target } else { 524_288 });
                println!(
                    "PN_P09_COLD_HISTORY pair={pair} arm={arm} decoded={target} copied={} elapsed_ns={elapsed}",
                    history.copied()
                );
            }
            assert_eq!(results[0], results[1]);
        }
        for values in &mut timings {
            values.sort_unstable();
        }
        println!(
            "PN_P09_COLD_HISTORY_RESULT pairs=5 decoded={target} old_copied={target} new_copied=524288 old_ns={} new_ns={} pcm_exact=true",
            timings[0][2], timings[1][2]
        );
    }

    #[test]
    fn ring_eviction_and_split_copy_match_exact_contiguous_source() {
        let mut history = History::new(17).unwrap();
        for n in 0..100u64 {
            let at = n * 11;
            let block: Vec<_> = (at..at + 11).map(|i| i as i16).collect();
            history.append(at, &block, 0).unwrap();
            let end = at + 11;
            let first = end.saturating_sub(17);
            assert_eq!(history.retained(), (end - first) as usize);
            for start in first..end {
                let mut output = [-1; 19];
                let count = history.copy(start, &mut output);
                assert_eq!(count as u64, end - start);
                assert!(
                    output[..count]
                        .iter()
                        .enumerate()
                        .all(|(i, &v)| v == (start + i as u64) as i16)
                );
                assert!(output[count..].iter().all(|&v| v == -1));
            }
            if first != 0 {
                assert_eq!(history.copy(first - 1, &mut [0; 4]), 0);
            }
        }
        assert!(history.append(1, &[1], 0).is_err());
        history.clear();
        history.append(0, &[1, 2, 3], 0).unwrap();
        let mut got = [0; 4];
        assert_eq!(history.copy(0, &mut got), 3);
        assert_eq!(got, [1, 2, 3, 0]);
    }
}
