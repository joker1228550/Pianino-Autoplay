//! SongDocument duplicate key from Pianino Studio 3.18.7, MethodDef 5959.
//! The keyboard stream deliberately omits archived MIDI messages, metadata
//! and source paths. It is not a file identity or an integrity check.
use super::{Attack, ExecutionProfile, Parsed};
use crate::project_file::sha256;

/// Read one legacy .autoplay document and hash its prepared keyboard part.
/// Uses the same limits and validation as [super::parse]. Normal playback
/// passes no output slot and never builds this additional byte stream.
pub fn keyboard_fingerprint(bytes: &[u8]) -> Result<[u8; 32], String> {
    let mut key = [0; 32];
    super::load(bytes, Some(&mut key))?;
    Ok(key)
}

pub(super) fn notation(parsed: &Parsed, settings: [u32; 4]) -> [u8; 32] {
    digest(
        &parsed.notes,
        parsed.duration_ms,
        1.,
        settings,
        parsed.profile.as_ref(),
    )
}

fn time(ms: f64, scale: f64) -> [u8; 8] {
    // Math.Round(double, 6) scales first and rounds half to even.
    ((ms * scale * 1e6).round_ties_even() / 1e6).to_le_bytes()
}

pub(super) fn digest(
    notes: &[Attack],
    duration: f64,
    scale: f64,
    settings: [u32; 4],
    profile: Option<&ExecutionProfile>,
) -> [u8; 32] {
    // BinaryWriter UTF-8. At most 250 000 BMP keys, 23 bytes per attack,
    // and a 41-byte header with an optional 64-byte lowercase hex string.
    let mut bytes = Vec::with_capacity(105 + 23 * notes.len());
    bytes.extend_from_slice(&1i32.to_le_bytes());
    bytes.extend_from_slice(&time(duration, scale));
    bytes.extend_from_slice(&(notes.len() as i32).to_le_bytes());
    for setting in settings {
        bytes.extend_from_slice(&setting.to_le_bytes());
    }
    // Both possible UTF-8 lengths fit in one 7-bit prefix byte.
    if let Some(profile) = profile {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        bytes.push(64);
        for b in threshold(profile) {
            bytes.push(HEX[usize::from(b >> 4)]);
            bytes.push(HEX[usize::from(b & 15)]);
        }
    } else {
        bytes.push(0);
    }
    bytes.extend_from_slice(
        &profile
            .map_or(0., |p| p.measured_timer_p99_ms)
            .to_le_bytes(),
    );
    for note in notes {
        // Write(char) has no byte count, unlike Write(string).
        bytes.extend_from_slice(note.character.encode_utf8(&mut [0; 4]).as_bytes());
        bytes.extend_from_slice(&time(note.start_ms, scale));
        bytes.extend_from_slice(&time(note.duration_ms, scale));
        bytes.extend_from_slice(&i32::from(note.velocity).to_le_bytes());
    }
    sha256(&bytes)
}

fn threshold(p: &ExecutionProfile) -> [u8; 32] {
    let mut text = format!(
        "{}/{}/{}/{}/{}/{}",
        p.minimum_hold_ms,
        p.minimum_key_gap_ms,
        p.minimum_modifier_lead_ms,
        p.maximum_chord_keys,
        p.minimum_burst_gap_ms,
        p.layout,
    );
    let instrument = p.instrument.trim();
    let process = p.process_name.trim();
    if !instrument.is_empty() || !process.is_empty() {
        let name = process.rsplit(['/', '\\']).next().unwrap_or_default();
        let name = match name.rsplit_once('.') {
            Some((stem, ext)) if ext.eq_ignore_ascii_case("exe") => stem,
            _ => name,
        };
        text.push('/');
        text.extend(instrument.chars().map(invariant_upper));
        text.push('/');
        text.extend(name.chars().map(invariant_upper));
    }
    sha256(text.as_bytes())
}

// .NET invariant casing uses simple, length-preserving Unicode mappings,
// not full expansions such as ß -> SS. Greek prosgegrammeni is special:
// the simple uppercase form is the one-code-point titlecase form.
fn invariant_upper(c: char) -> char {
    match c {
        'ı' => c,
        'ᾀ'..='ᾇ' | 'ᾐ'..='ᾗ' | 'ᾠ'..='ᾧ' => char::from_u32(c as u32 + 8).unwrap(),
        'ᾳ' => 'ᾼ',
        'ῃ' => 'ῌ',
        'ῳ' => 'ῼ',
        _ => {
            let mut upper = c.to_uppercase();
            match (upper.next(), upper.next()) {
                (Some(one), None) => one,
                _ => c,
            }
        }
    }
}

#[cfg(test)]
mod tests;
