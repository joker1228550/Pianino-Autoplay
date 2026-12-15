//! Absolute measure positions in the same frame domain as note attacks.
//! Keep only signature changes in the song, even across very long rests.

use super::{Song, TempoMap};

const MAX_BARS: u64 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bar {
    /// One-based measure number. The interval is [start_frame, end_frame).
    pub number: u64,
    pub start_frame: u64,
    pub end_frame: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Signature {
    beats: u8,
    power: u8,
    thirty_seconds: u8,
}

impl Signature {
    pub(super) fn read(bytes: &[u8]) -> Option<Self> {
        // FF 58 04 nn dd cc bb. The metronome click (cc) does not set
        // measure length. Unsupported exponents must never reach the shift.
        let &[beats, power, _, thirty_seconds] = bytes else {
            return None;
        };
        (beats != 0 && power <= 31 && thirty_seconds != 0).then_some(Self {
            beats,
            power,
            thirty_seconds,
        })
    }

    // bb is the number of notated 32nds in one MIDI quarter (usually 8).
    // Keep fractional ticks until conversion at the final tempo segment.
    fn ticks(self, ppq: u16) -> (u64, u64) {
        (
            u64::from(ppq) * u64::from(self.beats) * 32,
            u64::from(self.thirty_seconds) << self.power,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Meter {
    tick: u64,
    first: u64,
    signature: Signature,
}

impl Meter {
    fn next_index(&self, end: u64, ppq: u16) -> u64 {
        let (num, den) = self.signature.ticks(ppq);
        // A meter change or End of Track can cut a measure short. Count it
        // once, stopping at a sentinel before allocating any frame buffer.
        let span = u128::from(end - self.tick) * u128::from(den);
        let count = span.div_ceil(u128::from(num));
        (u128::from(self.first) + count).min(u128::from(MAX_BARS + 1)) as u64
    }
}

impl TempoMap {
    /// One-based measure and notated beat at a PPQ tick. Keep fractional
    /// measure starts exact. Tempo changes have no effect on metrical order.
    pub fn bar_beat(&self, tick: u64) -> Option<(u64, u64)> {
        if self.meters.first()?.tick != 0 {
            return None;
        }
        let index = self.meters.partition_point(|m| m.tick <= tick);
        let m = &self.meters[index - 1];
        let (num, den) = m.signature.ticks(self.ppq);
        let elapsed = u128::from(tick - m.tick) * u128::from(den);
        let span = u128::from(num);
        let bar = u128::from(m.first) + elapsed / span + 1;
        let beat = (elapsed % span) * u128::from(m.signature.beats) / span + 1;
        (bar <= u128::from(MAX_BARS)).then_some((bar as u64, beat as u64))
    }

    pub(super) fn change_meter(&mut self, tick: u64, signature: Signature) {
        let meters = std::sync::Arc::make_mut(&mut self.meters);
        // Same-tick changes follow file order, as do tempo changes.
        if meters.last().is_some_and(|m| m.tick == tick) {
            meters.pop();
        }
        let mut first = 0;
        if let Some(previous) = meters.last() {
            if previous.signature == signature {
                return; // Repeated metadata must not restart the measure.
            }
            first = previous.next_index(tick, self.ppq);
        }
        meters.push(Meter {
            tick,
            first,
            signature,
        });
    }

    fn measure_start(&self, index: u64, rate: u32) -> Option<u64> {
        let i = self.meters.partition_point(|m| m.first <= index);
        let m = &self.meters[i - 1];
        let (num, den) = m.signature.ticks(self.ppq);
        // index <= MAX_BARS, num <= 32767 * 255 * 32.
        let offset = (index - m.first) * num;
        let tick = m.tick.checked_add(offset / den)?;
        let fraction = u128::from(offset % den);
        let tempo = u128::from(self.us_per_quarter_at(tick));
        let time = self
            .numerator(tick)
            .checked_mul(u128::from(den))?
            .checked_add(fraction * tempo)?;
        let scaled = time.checked_mul(u128::from(rate))?;
        u64::try_from(scaled / (u128::from(den) * u128::from(self.ppq) * 1_000_000)).ok()
    }
}

impl Song {
    fn measure_count(&self) -> Option<u64> {
        let changes = &self.tempo_map.meters;
        let last = changes.last()?;
        if changes.first()?.tick != 0 || self.duration_ticks < last.tick {
            return None;
        }
        let count = last.next_index(self.duration_ticks, self.tempo_map.ppq);
        (1..=MAX_BARS).contains(&count).then_some(count)
    }

    /// Preflight for review. Original (100%) frame positions, including zero
    /// and the exclusive end of the last, possibly partial, measure. Returns
    /// None for missing/late/invalid meter, excessive or sub-frame grids.
    /// In that case callers should show time instead of inventing measures.
    pub fn bar_boundaries(&self, sample_rate: u32) -> Option<Vec<u64>> {
        let count = self.measure_count()?;
        let end = self
            .tempo_map
            .tick_to_frame(self.duration_ticks, sample_rate)?;
        if end < count {
            return None;
        }
        let mut result = Vec::with_capacity(count as usize + 1);
        for i in 0..count {
            let frame = self.tempo_map.measure_start(i, sample_rate)?;
            if result.last().is_some_and(|&prev| frame <= prev) {
                return None;
            }
            result.push(frame);
        }
        if end <= *result.last()? {
            return None;
        }
        result.push(end);
        Some(result)
    }

    /// Look up a single measure without materializing the grid. Both the
    /// query and returned edges are absolute playback frames at speed %.
    /// Floor each original frame before scaling, then round halves upwards.
    pub fn bar_at_frame(&self, frame: u64, sample_rate: u32, speed: u8) -> Option<Bar> {
        if speed == 0 {
            return None;
        }
        let speed = u128::from(speed);
        let scale = |f: u64| u64::try_from((u128::from(f) * 100 + speed / 2) / speed).ok();
        let mut hi = self.measure_count()?;
        let end = self
            .tempo_map
            .tick_to_frame(self.duration_ticks, sample_rate)?;
        let mut end_frame = scale(end)?;
        if end < hi || frame >= end_frame {
            return None;
        }
        let (mut lo, mut start_frame) = (0, 0);
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            let at = scale(self.tempo_map.measure_start(mid, sample_rate)?)?;
            if at <= frame {
                lo = mid;
                start_frame = at;
            } else {
                hi = mid;
                end_frame = at;
            }
        }
        Some(Bar {
            number: lo + 1,
            start_frame,
            end_frame,
        })
    }
}
