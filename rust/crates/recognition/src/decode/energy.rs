//! Exact mutable view of immutable Basic Pitch frame energies. Clearing
//! a cell never changes the source used to compute MIDI note velocity.
//! The original dense working copy is retained only as a test oracle.
use super::{BLOCK, Row, check};
use std::{ops::Range, sync::atomic::AtomicBool};

pub(super) trait Energy {
    fn len(&self) -> usize;
    fn value(&self, row: usize, pitch: usize) -> f32;
    fn erase(&mut self, row: usize, pitch: usize, neighbors: bool);

    fn erase_span(
        &mut self,
        rows: Range<usize>,
        pitch: usize,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        for (i, row) in rows.enumerate() {
            if i % 4096 == 0 {
                check(cancel)?;
            }
            self.erase(row, pitch, true);
        }
        Ok(())
    }

    fn column_max(&self, start: usize, pitch: usize) -> (f32, usize) {
        let mut best = (0., start);
        for row in start..(start + BLOCK).min(self.len()) {
            let value = self.value(row, pitch);
            if value > best.0 {
                best = (value, row);
            }
        }
        best
    }

    fn block_maxima(&self, start: usize) -> [(f32, usize); 88] {
        std::array::from_fn(|pitch| self.column_max(start, pitch))
    }
}

pub(super) struct MaskedEnergy<'a> {
    source: &'a [Row],
    erased: Vec<u128>,
}

impl<'a> MaskedEnergy<'a> {
    pub(super) fn new(source: &'a [Row]) -> Self {
        Self {
            source,
            erased: vec![0; source.len()],
        }
    }
}

fn erase_bits(pitch: usize, neighbors: bool) -> u128 {
    let bit = 1u128 << pitch;
    if neighbors {
        bit | (bit >> 1) | (bit << 1)
    } else {
        bit
    }
}

impl Energy for MaskedEnergy<'_> {
    fn len(&self) -> usize {
        self.source.len()
    }

    fn value(&self, row: usize, pitch: usize) -> f32 {
        if self.erased[row] & (1u128 << pitch) == 0 {
            self.source[row][pitch]
        } else {
            0.
        }
    }

    fn erase(&mut self, row: usize, pitch: usize, neighbors: bool) {
        self.erased[row] |= erase_bits(pitch, neighbors);
    }

    fn erase_span(
        &mut self,
        rows: Range<usize>,
        pitch: usize,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let bits = erase_bits(pitch, true);
        for block in self.erased[rows].chunks_mut(4096) {
            check(cancel)?;
            for mask in block {
                *mask |= bits;
            }
        }
        Ok(())
    }

    fn block_maxima(&self, start: usize) -> [(f32, usize); 88] {
        // Seed all 88 columns in one row-major pass. Strict > preserves
        // the original earliest-row tie; a cleared or negative value
        // cannot replace the initial zero. Later lazy refresh remains
        // per-column and uses the exact same numerical comparison.
        let mut best = [(0., start); 88];
        let end = (start + BLOCK).min(self.len());
        for (offset, (row, &erased)) in self.source[start..end]
            .iter()
            .zip(&self.erased[start..end])
            .enumerate()
        {
            let at = start + offset;
            if erased == 0 {
                for (entry, &value) in best.iter_mut().zip(row) {
                    if value > entry.0 {
                        *entry = (value, at);
                    }
                }
            } else {
                for (pitch, (entry, &value)) in best.iter_mut().zip(row).enumerate() {
                    if value > entry.0 && erased & (1u128 << pitch) == 0 {
                        *entry = (value, at);
                    }
                }
            }
        }
        best
    }
}

#[cfg(test)]
pub(super) struct DenseEnergy(pub(super) Vec<Row>);

#[cfg(test)]
impl Energy for DenseEnergy {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn value(&self, row: usize, pitch: usize) -> f32 {
        self.0[row][pitch]
    }

    fn erase(&mut self, row: usize, pitch: usize, neighbors: bool) {
        if neighbors {
            self.0[row][pitch.saturating_sub(1)..=(pitch + 1).min(87)].fill(0.);
        } else {
            self.0[row][pitch] = 0.;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erased_view_matches_dense_bits_and_column_winners() {
        let mut source = vec![[0.; 88]; BLOCK * 2 + 7];
        for (i, row) in source.iter_mut().enumerate() {
            for (p, value) in row.iter_mut().enumerate() {
                *value = ((i * 17 + p * 31) % 41) as f32 / 20. - 1.;
            }
        }
        source[0][0] = -0.;
        source[BLOCK - 1][87] = 1.;
        source[BLOCK][87] = 1.;
        let mut dense = DenseEnergy(source.clone());
        let mut masked = MaskedEnergy::new(&source);
        let cancel = AtomicBool::new(false);
        for i in 0..source.len() {
            let p = i * 19 % 88;
            let neighbors = i % 3 != 0;
            dense.erase(i, p, neighbors);
            masked.erase(i, p, neighbors);
        }
        dense.erase_span(100..BLOCK + 3, 0, &cancel).unwrap();
        masked.erase_span(100..BLOCK + 3, 0, &cancel).unwrap();
        dense.erase_span(1..source.len(), 87, &cancel).unwrap();
        masked.erase_span(1..source.len(), 87, &cancel).unwrap();
        for i in 0..source.len() {
            for p in 0..88 {
                assert_eq!(dense.value(i, p).to_bits(), masked.value(i, p).to_bits());
            }
        }
        for start in (0..source.len()).step_by(BLOCK) {
            assert_eq!(dense.block_maxima(start), masked.block_maxima(start));
            for p in 0..88 {
                assert_eq!(dense.column_max(start, p), masked.column_max(start, p));
            }
        }
        assert_eq!(masked.erased.len() * size_of::<u128>(), source.len() * 16);
        assert_eq!(source.len() * size_of::<Row>(), source.len() * 352);
    }

    #[test]
    fn erase_span_is_cancellable_before_mutating_a_block() {
        let source = vec![[0.7; 88]; 8200];
        let mut masked = MaskedEnergy::new(&source);
        let stop = AtomicBool::new(true);
        assert!(masked.erase_span(0..8200, 44, &stop).is_err());
        assert!(masked.erased.iter().all(|&mask| mask == 0));
    }
}
