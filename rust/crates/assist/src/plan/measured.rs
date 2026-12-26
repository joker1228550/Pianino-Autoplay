//! An explicitly chosen piano61 skill can constrain the general Assist
//! planner without changing the legacy fixed-score allocator or identity.
use super::{Error, Fingering, Level, LocalPlan, Owner, PartNote, PartProfile};

mod travel;
pub(super) use travel::TravelIndex;

/// Keys in the measured profile use uppercase Windows virtual-key legends.
/// The planner uses their physical white-key ordinal instead of ASCII gaps.
const WHITE: &[u8; 36] = b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM";

pub type RecordLayout = [Option<(i32, i32, i32)>; 128];

fn expected_layout() -> RecordLayout {
    let mut layout = [None; 128];
    let mut pitch = 36usize;
    for (position, &key) in WHITE.iter().enumerate() {
        let record = (i32::from(key), 0, position as i32);
        layout[pitch] = Some(record);
        pitch += 1;
        if pitch <= 96 && matches!(pitch % 12, 1 | 3 | 6 | 8 | 10) {
            layout[pitch] = Some((record.0, 1, record.2));
            pitch += 1;
        }
    }
    layout
}

/// Immutable translation of a verified skill for local fixed/adaptive
/// planning. Shifted combinations never authorize unshifted chords, or
/// vice versa. A different physical layout requires a different measurement.
#[derive(Clone, Debug)]
pub struct MeasuredProfile {
    base: PartProfile,
    pub(super) max_travel: u8,
    pub(super) shifted_chords: Vec<u128>,
    layout: [Option<Fingering>; 128],
}

impl MeasuredProfile {
    pub(crate) fn new(
        rate: f64,
        gap: f64,
        travel: i32,
        held: u32,
        verified: &[(i32, u128)],
        layout: &RecordLayout,
    ) -> Result<Self, Error> {
        if layout != &expected_layout() {
            return Err(Error::InvalidProfile);
        }
        let mut chords = [Vec::new(), Vec::new()];
        for &(mode, keys) in verified {
            let mut mask = 0u128;
            let mut recognized = 0u128;
            for &(key, modifier, position) in layout.iter().flatten() {
                let bit = 1u128 << key;
                if modifier == mode && keys & bit != 0 {
                    mask |= 1u128 << position;
                    recognized |= bit;
                }
            }
            // A Shift combination containing a key with no mapped pitch
            // cannot be applied to this keyboard as a different chord.
            if recognized != keys || !matches!(mode, 0 | 1) {
                return Err(Error::InvalidProfile);
            }
            chords[mode as usize].push(mask);
        }
        for mode in &mut chords {
            mode.sort_unstable();
            mode.dedup();
        }
        let [unshifted, shifted_chords] = chords;
        Ok(Self {
            base: PartProfile {
                notes_per_second: rate,
                held_keys: held,
                repeat_ms: gap,
                lowest: 36,
                highest: 96,
                // MaxTravel is a distance bound, never an invented delay.
                travel_us: 0,
                shift_us: 0,
                chords: unshifted,
            },
            max_travel: u8::try_from(travel).map_err(|_| Error::InvalidProfile)?,
            shifted_chords,
            layout: layout.map(|record| {
                record.map(|(_, shift, position)| Fingering {
                    key: position as u8,
                    shift: shift == 1,
                })
            }),
        })
    }

    pub(super) fn covers_mask(&self, shifted: bool, mask: u128) -> bool {
        let chords = if shifted {
            &self.shifted_chords
        } else {
            &self.base.chords
        };
        mask.count_ones() <= 1 || chords.iter().any(|keys| keys & mask == mask)
    }

    pub fn profile(&self) -> &PartProfile {
        &self.base
    }

    pub fn fingering(&self, pitch: u8) -> Option<Fingering> {
        self.layout.get(usize::from(pitch)).copied().flatten()
    }

    /// Check an exact exercise part at its already retimed microsecond clock.
    /// Every supplied attack must be playable; no rejected note is moved into
    /// accompaniment, and a solo fragment does not need an artificial duet.
    pub fn validate_part(&self, source: &[PartNote]) -> Result<(), Error> {
        let plan = LocalPlan::prepare_profile(
            source,
            &self.base,
            Some(self),
            100,
            Some(Level::Expert),
            false,
        )?;
        if plan.owners.iter().all(|&owner| owner == Owner::Human) {
            Ok(())
        } else {
            Err(Error::InvalidProfile)
        }
    }

    /// Check an exact mask over the full original, unscaled attack list.
    /// Accompaniment attacks retain their original 12ms group anchors but
    /// cannot become human. This also retains anchors before a clip's start.
    /// The caller bounds the selected playback range; a short late fragment
    /// need not render the full source duration at the requested speed.
    pub fn validate_assignment(
        &self,
        source: &[PartNote],
        assigned: &[bool],
        speed_percent: u16,
    ) -> Result<(), Error> {
        if assigned.len() != source.len() || !assigned.contains(&true) {
            return Err(Error::InvalidNote);
        }
        let notes = super::prepare_notes(source, Some(self), speed_percent, false)?;
        let selected: Vec<_> = assigned
            .iter()
            .map(|&human| if human { Owner::Human } else { Owner::Piano })
            .collect();
        let cap = Level::Expert.limits(
            self.base.notes_per_second,
            self.base.held_keys,
            self.base.repeat_ms,
        )?;
        let owners = super::variant(&notes, &self.base, Some(self), cap, Some(&selected), false);
        if assigned
            .iter()
            .zip(owners)
            .all(|(&human, owner)| human == (owner == Owner::Human))
        {
            Ok(())
        } else {
            Err(Error::InvalidProfile)
        }
    }
}

#[cfg(test)]
mod tests;
