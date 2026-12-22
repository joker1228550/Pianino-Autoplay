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
}

impl History {
    #[cfg(any(windows, test))]
    pub(super) fn new(frames: u64) -> Result<Self, String> {
        let limit = frames.min(MAX_FRAMES as u64) as usize;
        if limit == 0 {
            return Err(INVALID.into());
        }
        let mut samples = VecDeque::new();
        samples
            .try_reserve_exact(limit)
            .map_err(|_| "Недостаточно памяти для локальной перемотки вокала.")?;
        Ok(Self {
            first: 0,
            end: 0,
            limit,
            samples,
        })
    }

    pub(super) fn clear(&mut self) {
        self.first = 0;
        self.end = 0;
        self.samples.clear();
    }

    pub(super) fn append(&mut self, start: u64, pcm: &[i16]) -> Result<(), String> {
        if start != self.end {
            return Err(INVALID.into());
        }
        let end = start.checked_add(pcm.len() as u64).ok_or(INVALID)?;
        if pcm.len() >= self.limit {
            self.samples.clear();
            self.samples.extend(&pcm[pcm.len() - self.limit..]);
        } else {
            let evict = (self.samples.len() + pcm.len()).saturating_sub(self.limit);
            drop(self.samples.drain(..evict));
            self.samples.extend(pcm);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_eviction_and_split_copy_match_exact_contiguous_source() {
        let mut history = History::new(17).unwrap();
        for n in 0..100u64 {
            let at = n * 11;
            let block: Vec<_> = (at..at + 11).map(|i| i as i16).collect();
            history.append(at, &block).unwrap();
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
        assert!(history.append(1, &[1]).is_err());
        history.clear();
        history.append(0, &[1, 2, 3]).unwrap();
        let mut got = [0; 4];
        assert_eq!(history.copy(0, &mut got), 3);
        assert_eq!(got, [1, 2, 3, 0]);
    }
}
