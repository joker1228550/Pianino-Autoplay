//! Selections of immutable archive rows. Playback order and projection
//! membership may change without changing the meaning of a bookmark.
use std::{collections::BTreeSet, sync::Arc};

#[derive(Debug, Eq, PartialEq)]
struct Selection {
    bits: Box<[u8]>,
    count: usize,
}

/// Up to sixteen selections, one bit per original row in Project::ids().
/// A snapshot shares all unchanged masks with the previous revision.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Bookmarks {
    slots: [Option<Arc<Selection>>; Self::SLOTS],
}

impl Bookmarks {
    pub const SLOTS: usize = 16;

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    pub fn len(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    /// Number of selected rows. Missing and out-of-range slots return zero.
    pub fn count(&self, slot: usize) -> usize {
        self.slots
            .get(slot)
            .and_then(Option::as_ref)
            .map_or(0, |s| s.count)
    }

    /// Original row indices in increasing order, including hidden notes.
    pub fn rows(&self, slot: usize) -> impl Iterator<Item = usize> + '_ {
        self.mask(slot)
            .unwrap_or_default()
            .iter()
            .enumerate()
            .flat_map(|(i, &byte)| {
                let mut remaining = byte;
                std::iter::from_fn(move || {
                    if remaining == 0 {
                        return None;
                    }
                    let bit = remaining.trailing_zeros() as usize;
                    remaining &= remaining - 1;
                    Some(i * 8 + bit)
                })
            })
    }

    pub(crate) fn mask(&self, slot: usize) -> Option<&[u8]> {
        self.slots.get(slot)?.as_ref().map(|s| &s.bits[..])
    }

    pub(crate) fn changed(
        &self,
        slot: usize,
        rows: Option<&BTreeSet<usize>>,
        total: usize,
    ) -> Result<Option<Self>, &'static str> {
        let old = self
            .slots
            .get(slot)
            .ok_or("Укажите ячейку закладки от 1 до 16")?;
        let replacement = if let Some(rows) = rows {
            let last = rows
                .last()
                .ok_or("Выберите хотя бы одну ноту для закладки")?;
            if *last >= total {
                return Err("В закладке есть нота вне исходной партии");
            }
            let mut bits = vec![0u8; total.div_ceil(8)];
            for &row in rows {
                bits[row / 8] |= 1 << (row % 8);
            }
            Some(Arc::new(Selection {
                bits: bits.into_boxed_slice(),
                count: rows.len(),
            }))
        } else {
            None
        };
        if *old == replacement {
            return Ok(None);
        }
        let mut next = self.clone();
        next.slots[slot] = replacement;
        Ok(Some(next))
    }

    /// On disk each occupied slot has the same width, even for sparse sets.
    /// Reject empty masks and high bits that could alias a later row.
    pub(crate) fn from_masks(
        total: usize,
        occupied: u16,
        mut data: &[u8],
    ) -> Result<Self, &'static str> {
        const INVALID: &str = "Повреждены закладки проекта";
        let width = total.div_ceil(8);
        if !(1..=crate::MAX_NOTES).contains(&total)
            || occupied == 0
            || data.len() != width * occupied.count_ones() as usize
        {
            return Err(INVALID);
        }
        let mut result = Self::default();
        for (i, slot) in result.slots.iter_mut().enumerate() {
            if occupied & (1 << i) == 0 {
                continue;
            }
            let (bits, rest) = data.split_at(width);
            data = rest;
            let count = bits.iter().map(|b| b.count_ones() as usize).sum();
            if count == 0 || (total % 8 != 0 && bits[width - 1] >> (total % 8) != 0) {
                return Err(INVALID);
            }
            *slot = Some(Arc::new(Selection {
                bits: bits.into(),
                count,
            }));
        }
        Ok(result)
    }
}
