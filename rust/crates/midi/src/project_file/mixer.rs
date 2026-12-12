//! PNPROJ02 suffix. A little-endian occupancy mask distinguishes an empty
//! preset from an unassigned slot. The current mix is always first, followed
//! by the occupied slots in ascending index order. Track IDs refer to the
//! source stream, including PNTR01 IDs beyond the physical SMF track count.
use super::{INVALID, take};
use crate::mix::{Mix, Mixer, SLOTS};

const TRACKS: u16 = 10_016;
pub(super) const MAX_BYTES: usize = 2 + (1 + SLOTS) * (5 + (2 + 3) * TRACKS as usize);

pub(super) fn encode(mixer: &Mixer) -> Result<Vec<u8>, &'static str> {
    if mixer.is_empty() {
        return Ok(Vec::new());
    }
    let mut mask = 0u16;
    for (i, slot) in mixer.slots.iter().enumerate() {
        if slot.is_some() {
            mask |= 1 << i;
        }
    }
    let mut data = mask.to_le_bytes().to_vec();
    for mix in std::iter::once(&mixer.current).chain(mixer.slots.iter().flatten()) {
        if mix.muted.len() > TRACKS as usize || mix.octaves.len() > TRACKS as usize {
            return Err(INVALID);
        }
        data.push(u8::from(mix.light));
        data.extend((mix.muted.len() as u16).to_le_bytes());
        data.extend((mix.octaves.len() as u16).to_le_bytes());
        for &id in &mix.muted {
            if id >= TRACKS {
                return Err(INVALID);
            }
            data.extend(id.to_le_bytes());
        }
        for (&id, &shift) in &mix.octaves {
            if id >= TRACKS || !matches!(shift, -3..=-1 | 1..=3) {
                return Err(INVALID);
            }
            data.extend(id.to_le_bytes());
            data.push(shift as u8);
        }
    }
    Ok(data)
}

fn read_mix(data: &mut &[u8]) -> Result<Mix, &'static str> {
    let [light] = take(data)?;
    let muted = u16::from_le_bytes(take(data)?);
    let octaves = u16::from_le_bytes(take(data)?);
    if light > 1
        || muted > TRACKS
        || octaves > TRACKS
        || data.len() < 2 * usize::from(muted) + 3 * usize::from(octaves)
    {
        return Err(INVALID);
    }
    let mut mix = Mix {
        light: light != 0,
        ..Mix::default()
    };
    for _ in 0..muted {
        let id = u16::from_le_bytes(take(data)?);
        if id >= TRACKS || mix.muted.last().is_some_and(|&last| last >= id) {
            return Err(INVALID);
        }
        mix.muted.insert(id);
    }
    for _ in 0..octaves {
        let id = u16::from_le_bytes(take(data)?);
        let shift = i8::from_le_bytes(take(data)?);
        if id >= TRACKS
            || mix
                .octaves
                .last_key_value()
                .is_some_and(|(&last, _)| last >= id)
            || !matches!(shift, -3..=-1 | 1..=3)
        {
            return Err(INVALID);
        }
        mix.octaves.insert(id, shift);
    }
    Ok(mix)
}

pub(super) fn decode(mut data: &[u8]) -> Result<Mixer, &'static str> {
    if data.len() > MAX_BYTES {
        return Err(INVALID);
    }
    let mask = u16::from_le_bytes(take(&mut data)?);
    let mut mixer = Mixer {
        current: read_mix(&mut data)?,
        ..Mixer::default()
    };
    for (i, slot) in mixer.slots.iter_mut().enumerate() {
        if mask & (1 << i) != 0 {
            *slot = Some(read_mix(&mut data)?);
        }
    }
    if !data.is_empty() || mixer.is_empty() {
        return Err(INVALID);
    }
    Ok(mixer)
}
