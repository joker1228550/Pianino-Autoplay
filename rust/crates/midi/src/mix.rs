//! A non-destructive track layer over the original MIDI and the manual edits.
//! Zero octaves and enabled tracks are implicit. Slots never capture edits.
use crate::tracks::Catalog;
use std::collections::{BTreeMap, BTreeSet};

pub const SLOTS: usize = 16;
#[derive(Clone, Debug, Eq, PartialEq, Default)]
pub struct Mix {
    pub muted: BTreeSet<u16>,
    pub octaves: BTreeMap<u16, i8>,
    pub light: bool,
}
#[derive(Clone, Debug, Eq, PartialEq, Default)]
pub struct Mixer {
    pub current: Mix,
    pub slots: [Option<Mix>; SLOTS],
}
impl Mix {
    pub fn octave(&self, id: u16) -> i8 {
        self.octaves.get(&id).copied().unwrap_or(0)
    }
    pub fn enabled(&self, id: u16) -> bool {
        !self.muted.contains(&id)
    }
    pub fn set_octave(&mut self, id: u16, value: i8) -> Result<(), &'static str> {
        if !(-3..=3).contains(&value) {
            return Err("Допустимый перенос от −3 до +3 октав");
        }
        if value == 0 {
            self.octaves.remove(&id);
        } else {
            self.octaves.insert(id, value);
        }
        Ok(())
    }
    pub fn active(&self) -> bool {
        self.light || !self.muted.is_empty() || !self.octaves.is_empty()
    }
    /// Convert a complete legacy source selection. IDs are from the
    /// archived stream, not from the current keyboard or MidiEvents.
    pub fn from_workspace(
        catalog: &Catalog,
        rows: &[crate::legacy::WorkspaceTrack],
    ) -> Result<Self, &'static str> {
        let mut available = catalog
            .voices
            .iter()
            .map(|v| (v.id, v.drums))
            .collect::<BTreeMap<_, _>>();
        let mut mix = Self::default();
        let mut active = false;
        for row in rows {
            let drums = available
                .remove(&row.id)
                .ok_or("Дорожки варианта не совпадают с архивом")?;
            if drums {
                continue;
            }
            mix.set_octave(row.id, row.octave_offset)?;
            if row.enabled {
                active = true;
            } else {
                mix.muted.insert(row.id);
            }
        }
        if available.values().any(|&drums| !drums) {
            return Err("В варианте указаны не все мелодические дорожки архива");
        }
        if !active {
            return Err("В этом варианте выключены все мелодические дорожки");
        }
        Ok(mix)
    }
    pub fn melody(&mut self, catalog: &Catalog) {
        let chosen = crate::tracks::recommend(&catalog.voices);
        self.muted = catalog
            .voices
            .iter()
            .filter(|v| !v.drums && !chosen.contains(&v.id))
            .map(|v| v.id)
            .collect();
        self.light = false;
    }
}
impl Mixer {
    pub fn is_empty(&self) -> bool {
        !self.current.active() && self.slots.iter().all(Option::is_none)
    }
    pub(crate) fn weight(&self) -> usize {
        std::iter::once(&self.current)
            .chain(self.slots.iter().flatten())
            .map(|m| 1 + m.muted.len() + m.octaves.len())
            .sum()
    }
    pub(crate) fn check(&self, catalog: &Catalog) -> Result<(), &'static str> {
        let allowed = catalog
            .voices
            .iter()
            .filter(|v| !v.drums)
            .map(|v| v.id)
            .collect::<BTreeSet<_>>();
        for mix in std::iter::once(&self.current).chain(self.slots.iter().flatten()) {
            if !mix.muted.is_subset(&allowed)
                || mix
                    .octaves
                    .iter()
                    .any(|(id, n)| !allowed.contains(id) || !matches!(*n,-3..=-1|1..=3))
            {
                return Err("Проверьте номера дорожек и диапазон октав");
            }
            if mix.muted.len() == allowed.len() {
                return Err("Оставьте хотя бы одну мелодическую дорожку");
            }
        }
        Ok(())
    }
}
