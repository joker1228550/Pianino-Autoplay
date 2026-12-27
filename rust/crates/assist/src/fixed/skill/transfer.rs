//! Exact capabilities of an already selected Skill, for an owned helper.
//! This is not a measured-test record: no date, attempts or successful
//! physical chords are invented when moving an immutable profile.
use super::Skill;

const MAGIC: &[u8; 8] = b"PNSKX001";
const HEADER: usize = 44;
const ROW: usize = 20;
const BAD: &str = "Повреждён снимок выбранного профиля навыков";

impl Skill {
    pub const MAX_TRANSFER_BYTES: usize = HEADER + ROW * 256;

    /// Canonical chord order, with every numeric bit preserved. In
    /// particular a fractional timing offset never passes through integer
    /// milliseconds or through formatted JSON.
    pub fn encode_transfer(&self) -> Vec<u8> {
        let mut verified = self.verified.clone();
        verified.sort_unstable();
        verified.dedup();
        let mut bytes = Vec::with_capacity(HEADER + verified.len() * ROW);
        bytes.extend(MAGIC);
        for value in [self.rate, self.gap, self.offset] {
            bytes.extend(value.to_bits().to_le_bytes());
        }
        bytes.extend(self.travel.to_le_bytes());
        bytes.extend(self.chord.to_le_bytes());
        bytes.extend((verified.len() as u32).to_le_bytes());
        for (mode, keys) in verified {
            bytes.extend(mode.to_le_bytes());
            bytes.extend(keys.to_le_bytes());
        }
        bytes
    }

    /// Decode only this bounded helper format. Callers retain the selected
    /// profile's identity and provenance; these bytes cannot be imported as
    /// a new skill measurement or written as a successful physical test.
    pub fn decode_transfer(bytes: &[u8]) -> Result<Self, &'static str> {
        if !(HEADER..=Self::MAX_TRANSFER_BYTES).contains(&bytes.len()) || &bytes[..8] != MAGIC {
            return Err(BAD);
        }
        let word = |at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let real = |at| f64::from_bits(u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()));
        let count = word(40) as usize;
        if count > 256 || bytes.len() != HEADER + count * ROW {
            return Err(BAD);
        }
        let allowed = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"
            .iter()
            .fold(0u128, |mask, &key| mask | (1u128 << key));
        let mut verified = Vec::with_capacity(count);
        for row in bytes[HEADER..].chunks_exact(ROW) {
            let mode = i32::from_le_bytes(row[..4].try_into().unwrap());
            let mask = u128::from_le_bytes(row[4..].try_into().unwrap());
            if !matches!(mode, 0 | 1)
                || mask & !allowed != 0
                || !(2..=5).contains(&mask.count_ones())
                || verified.last().is_some_and(|&prior| prior >= (mode, mask))
            {
                return Err(BAD);
            }
            verified.push((mode, mask));
        }
        let result = Self {
            rate: real(8),
            gap: real(16),
            offset: real(24),
            travel: i32::from_le_bytes(bytes[32..36].try_into().unwrap()),
            chord: word(36),
            verified,
        };
        let largest = result
            .verified
            .iter()
            .map(|(_, mask)| mask.count_ones())
            .max()
            .unwrap_or(1);
        if !(1.0..=12.0).contains(&result.rate)
            || !(70.0..=1000.0).contains(&result.gap)
            || !(1..=60).contains(&result.travel)
            || !(-250.0..=250.0).contains(&result.offset)
            || result.chord != largest
        {
            return Err(BAD);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measured() -> Skill {
        Skill::decode(
            br#"{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
            "TestedUtc":"2026-12-27T09:00:00.0000000Z","NotesPerSecond":4.25,
            "RepeatGapMs":177.123456789,"MaxTravel":8,"ChordKeys":2,
            "TimingOffsetMs":-12.345678901,"TimingSpreadMs":14,"Correct":20,
            "Total":24,"Wrong":2,"VerifiedChords":["1:65,83","0:49,50","1:65,83"]}"#,
        )
        .unwrap()
    }

    #[test]
    fn helper_snapshot_preserves_capabilities_and_fractional_offset_without_a_fake_record() {
        for source in [Skill::default(), measured()] {
            let bytes = source.encode_transfer();
            let decoded = Skill::decode_transfer(&bytes).unwrap();
            assert_eq!(decoded.identity_bytes(), source.identity_bytes());
            assert_eq!(decoded.offset_ms().to_bits(), source.offset_ms().to_bits());
            assert_eq!(decoded.encode_transfer(), bytes);
            assert!(Skill::decode(&bytes).is_err());
            assert!(bytes.len() <= Skill::MAX_TRANSFER_BYTES);
        }
        // The offset is signed floating point in the exact prepared timing.
        let zero = Skill {
            offset: -0.0,
            ..Skill::default()
        };
        let decoded = Skill::decode_transfer(&zero.encode_transfer()).unwrap();
        assert_eq!(decoded.offset_ms().to_bits(), (-0.0f64).to_bits());
    }

    #[test]
    fn helper_snapshot_rejects_forged_limits_chords_and_ambiguous_lengths() {
        let good = measured().encode_transfer();
        for mutate in [
            (|bytes: &mut Vec<u8>| bytes[0] = 0) as fn(&mut Vec<u8>),
            |bytes| bytes[8..16].copy_from_slice(&f64::NAN.to_bits().to_le_bytes()),
            |bytes| bytes[16..24].copy_from_slice(&69.0f64.to_bits().to_le_bytes()),
            |bytes| bytes[24..32].copy_from_slice(&251.0f64.to_bits().to_le_bytes()),
            |bytes| bytes[32..36].copy_from_slice(&0i32.to_le_bytes()),
            |bytes| bytes[36..40].copy_from_slice(&3u32.to_le_bytes()),
            |bytes| bytes[40..44].copy_from_slice(&257u32.to_le_bytes()),
            |bytes| bytes[44..48].copy_from_slice(&2i32.to_le_bytes()),
            |bytes| bytes[48..64].copy_from_slice(&(1u128 << 127).to_le_bytes()),
            |bytes| {
                let duplicate = bytes[44..64].to_vec();
                bytes[64..84].copy_from_slice(&duplicate);
            },
            |bytes| bytes.push(0),
            |bytes| {
                bytes.pop();
            },
        ] {
            let mut bytes = good.clone();
            mutate(&mut bytes);
            assert!(Skill::decode_transfer(&bytes).is_err());
        }
        for end in 0..good.len() {
            assert!(Skill::decode_transfer(&good[..end]).is_err());
        }
    }
}
