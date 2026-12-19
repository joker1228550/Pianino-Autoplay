//! Canonical, bounded rule image inside PNPROJ07/08. All semantic fields,
//! including a manual-only edit, are covered by the enclosing revision hash.
use super::{Pause, Rules};

const MAGIC: &[u8; 4] = b"LRT1";
const HEADER: usize = 24;
pub(crate) const MAX_BYTES: usize = HEADER + 65_536 * 7 + 512 * 4;
const INVALID: &str = "Некорректная таблица правил старой текстовой партии";

pub(crate) fn encode(rules: &Rules) -> Result<Vec<u8>, &'static str> {
    rules.validate().map_err(|_| INVALID)?;
    let mut out = Vec::with_capacity(HEADER + rules.delays.len() * 7 + rules.mappings.len() * 4);
    out.extend(MAGIC);
    for n in [
        rules.normal_ms,
        rules.fast_ms,
        rules.hold_ms,
        rules.delays.len() as u32,
        rules.mappings.len() as u32,
    ] {
        out.extend(n.to_le_bytes());
    }
    for pause in &rules.delays {
        out.extend((pause.character as u16).to_le_bytes());
        out.extend(pause.milliseconds.to_le_bytes());
        out.push(u8::from(pause.manual));
    }
    for &(from, to) in &rules.mappings {
        out.extend((from as u16).to_le_bytes());
        out.extend((to as u16).to_le_bytes());
    }
    Ok(out)
}

fn take<const N: usize>(data: &mut &[u8]) -> Result<[u8; N], &'static str> {
    let (value, rest) = data.split_first_chunk::<N>().ok_or(INVALID)?;
    *data = rest;
    Ok(*value)
}

fn character(data: &mut &[u8]) -> Result<char, &'static str> {
    char::from_u32(u32::from(u16::from_le_bytes(take(data)?))).ok_or(INVALID)
}

pub(crate) fn decode(mut data: &[u8]) -> Result<Rules, &'static str> {
    if !(HEADER..=MAX_BYTES).contains(&data.len()) || &take::<4>(&mut data)? != MAGIC {
        return Err(INVALID);
    }
    let normal_ms = u32::from_le_bytes(take(&mut data)?);
    let fast_ms = u32::from_le_bytes(take(&mut data)?);
    let hold_ms = u32::from_le_bytes(take(&mut data)?);
    let count = u32::from_le_bytes(take(&mut data)?) as usize;
    let replacements = u32::from_le_bytes(take(&mut data)?) as usize;
    if count > 65_536 || replacements > 512 || count * 7 + replacements * 4 != data.len() {
        return Err(INVALID);
    }
    let mut delays = Vec::with_capacity(count);
    for _ in 0..count {
        let character = character(&mut data)?;
        let milliseconds = u32::from_le_bytes(take(&mut data)?);
        let manual = match take::<1>(&mut data)? {
            [0] => false,
            [1] => true,
            _ => return Err(INVALID),
        };
        delays.push(Pause {
            character,
            milliseconds,
            manual,
        });
    }
    let mut mappings = Vec::with_capacity(replacements);
    for _ in 0..replacements {
        mappings.push((character(&mut data)?, character(&mut data)?));
    }
    let rules = Rules {
        normal_ms,
        fast_ms,
        hold_ms,
        delays,
        mappings,
    };
    rules.validate().map_err(|_| INVALID)?;
    Ok(rules)
}
