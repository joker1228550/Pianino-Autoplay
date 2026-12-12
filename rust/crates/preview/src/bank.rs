//! Reader for the expanded mono PNPIANO1 asset shipped with Pianino 3.18.7.
//! Decode on a worker. Selection and absolute-position playback do not allocate.

const KEYS: usize = 88;
const REGIONS: usize = 66;
const UNMAPPED: usize = usize::MAX;
const MAX_BYTES: usize = 64 * 1024 * 1024;

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], &'static str> {
        let (field, rest) = self.0.split_first_chunk::<N>().ok_or("short bank header")?;
        self.0 = rest;
        Ok(*field)
    }

    fn integer(&mut self) -> Result<i32, &'static str> {
        Ok(i32::from_le_bytes(self.take()?))
    }

    fn number(&mut self) -> Result<f64, &'static str> {
        Ok(f64::from_le_bytes(self.take()?))
    }

    fn pcm(&mut self, frames: usize) -> Result<Vec<i16>, &'static str> {
        let count = frames.checked_mul(2).ok_or("PCM length overflow")?;
        let (bytes, rest) = self.0.split_at_checked(count).ok_or("truncated PCM")?;
        self.0 = rest;
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(frames)
            .map_err(|_| "PCM allocation failed")?;
        for pair in bytes.chunks_exact(2) {
            samples.push(i16::from_le_bytes([pair[0], pair[1]]));
        }
        Ok(samples)
    }
}

struct Region {
    root: u8,
    looping: Option<(usize, usize)>,
    pcm: Vec<i16>,
}

/// Immutable owned PCM and a complete, non-overlapping map of both layers.
pub struct Bank {
    regions: Vec<Region>,
    map: [[usize; KEYS]; 2],
}

impl Bank {
    /// Only the supplied 44.1 kHz, 600 ms release, zero-detune, unity-gain
    /// variant is supported. Reject other layouts instead of guessing units.
    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > MAX_BYTES {
            return Err("bank exceeds expanded size limit");
        }
        let mut input = Reader(bytes);
        if input.take::<8>()? != *b"PNPIANO1"
            || input.integer()? != 44_100
            || input.integer()? != REGIONS as i32
            || input.number()? != 0.6
        {
            return Err("unsupported piano bank header");
        }
        let mut regions = Vec::with_capacity(REGIONS);
        let mut map = [[UNMAPPED; KEYS]; 2];
        for id in 0..REGIONS {
            let low = input.integer()?;
            let high = input.integer()?;
            let root = input.integer()?;
            if low < 21 || high > 108 || !(low..=high).contains(&root) {
                return Err("invalid piano key range or root");
            }
            let layer = match (input.integer()?, input.integer()?) {
                (1, 80) => 0,
                (81, 127) => 1,
                _ => return Err("invalid piano velocity layer"),
            };
            for key in low..=high {
                let slot = &mut map[layer][(key - 21) as usize];
                if *slot != UNMAPPED {
                    return Err("overlapping key regions");
                }
                *slot = id;
            }

            let start = input.integer()?;
            let end = input.integer()?;
            let frames = input.integer()?;
            if !(1..=44_100 * 60).contains(&frames) {
                return Err("invalid piano region length");
            }
            let looping = match (start, end) {
                (-1, -1) => None,
                (a, b) if a >= 0 && b <= frames && b > a && b - a >= 2 => {
                    Some((a as usize, b as usize))
                }
                _ => return Err("invalid piano loop"),
            };
            if input.number()? != 0.0 || input.number()? != 1.0 {
                return Err("unsupported tuning or gain");
            }
            regions.push(Region {
                root: root as u8,
                looping,
                pcm: input.pcm(frames as usize)?,
            });
        }
        if !input.0.is_empty() {
            return Err("unexpected trailing data");
        }
        if map.iter().any(|layer| layer.contains(&UNMAPPED)) {
            return Err("incomplete piano keyboard");
        }
        Ok(Self { regions, map })
    }

    /// Velocity zero is a MIDI note-off. Outside the 88 recorded keys, select
    /// the nearest edge region but transpose to the actual requested pitch.
    pub fn voice(&self, pitch: u8, velocity: u8) -> Option<Voice<'_>> {
        if pitch > 127 || !(1..=127).contains(&velocity) {
            return None;
        }
        let layer = usize::from(velocity > 80);
        let key = pitch.clamp(21, 108);
        let region = &self.regions[self.map[layer][usize::from(key - 21)]];
        let semitones = f64::from(pitch) - f64::from(region.root);
        Some(Voice {
            pcm: &region.pcm,
            looping: region.looping,
            step: (semitones / 12.0).exp2(),
            gain: f32::from(velocity) / (127.0 * 32768.0),
        })
    }
}

#[derive(Clone, Copy)]
pub struct Voice<'a> {
    pcm: &'a [i16],
    looping: Option<(usize, usize)>,
    step: f64,
    gain: f32,
}

impl Voice<'_> {
    /// Age is an absolute 44,100 Hz output frame relative to note-on.
    /// No envelope is applied here; the transport controls key release.
    pub fn sample(&self, age_frames: u64) -> f32 {
        self.sample_at(age_frames as f64)
    }

    /// Multiply the stock linear response by a gentle taper, preserving
    /// the recorded velocity split and the full-scale attack at 127.
    pub(super) fn shape_velocity(&mut self, velocity: u8) {
        self.gain *= 0.5 + 0.5 * f32::from(velocity) / 127.0;
    }

    pub(super) fn sample_at(&self, age_frames: f64) -> f32 {
        let mut phase = age_frames * self.step;
        let (limit, wrap) = if let Some((start, end)) = self.looping {
            if phase >= end as f64 {
                phase = start as f64 + (phase - end as f64) % (end - start) as f64;
                // Guard the edge case of addition rounding back to end.
                if phase >= end as f64 {
                    phase = start as f64;
                }
            }
            (end, Some(start))
        } else {
            if phase >= self.pcm.len() as f64 {
                return 0.0;
            }
            (self.pcm.len(), None)
        };
        let index = phase as usize;
        let fraction = (phase - index as f64) as f32;
        let left = f32::from(self.pcm[index]);
        let right = if index + 1 < limit {
            f32::from(self.pcm[index + 1])
        } else {
            wrap.map_or(0.0, |i| f32::from(self.pcm[i]))
        };
        (left + (right - left) * fraction) * self.gain
    }
}

#[cfg(test)]
fn fixture() -> Vec<u8> {
    // 33 regions per layer span 88 keys. The last key decays without a loop.
    let mut bytes = b"PNPIANO1".to_vec();
    bytes.extend(44_100_i32.to_le_bytes());
    bytes.extend(66_i32.to_le_bytes());
    bytes.extend(0.6_f64.to_le_bytes());
    for (lo, hi, polarity) in [(1, 80, 1_i16), (81, 127, -1_i16)] {
        for region in 0..33_i32 {
            let first = 21 + region * 88 / 33;
            let last = 20 + (region + 1) * 88 / 33;
            let (start, end) = if last == 108 { (-1, -1) } else { (1, 5) };
            for n in [first, last, first, lo, hi, start, end, 6] {
                bytes.extend(n.to_le_bytes());
            }
            bytes.extend(0.0_f64.to_le_bytes());
            bytes.extend(1.0_f64.to_le_bytes());
            for value in [4096_i16, 8192, 16384, -8192, -16384, 24576] {
                bytes.extend((value * polarity).to_le_bytes());
            }
        }
    }
    bytes
}

#[cfg(test)]
pub(crate) fn test_bank() -> Bank {
    Bank::decode(&fixture()).expect("valid synthetic PNPIANO1")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_two_complete_layers_and_validates_note_on() {
        let bank = test_bank();
        for key in 0..=127 {
            let soft = bank.voice(key, 80).unwrap();
            let hard = bank.voice(key, 81).unwrap();
            assert!(soft.sample(0) > 0.0 && hard.sample(0) < 0.0);
            assert!(hard.sample(u64::MAX).abs() <= 1.0);
        }
        assert_eq!(bank.voice(21, 127).unwrap().sample(0), -0.125);
        assert!(bank.voice(60, 1).unwrap().sample(0) < bank.voice(60, 80).unwrap().sample(0));
        for (pitch, velocity) in [(128, 1), (255, 127), (21, 0), (60, 128), (255, 255)] {
            assert!(bank.voice(pitch, velocity).is_none());
        }
    }

    #[test]
    fn midi_edges_select_nearest_sample_and_preserve_pitch() {
        let bank = test_bank();
        for velocity in [1, 80, 81, 127] {
            let low = bank.voice(21, velocity).unwrap();
            let high = bank.voice(108, velocity).unwrap();
            let below = bank.voice(9, velocity).unwrap();
            let above = bank.voice(120, velocity).unwrap();
            assert_eq!(below.sample(2), low.sample(1));
            assert_eq!(above.sample(1), high.sample(2));
            assert!(bank.voice(0, velocity).unwrap().step < low.step);
            assert!(bank.voice(127, velocity).unwrap().step > high.step);
            assert!(bank.voice(20, velocity).unwrap().step < low.step);
            assert!(bank.voice(109, velocity).unwrap().step > high.step);
        }
    }

    #[test]
    fn pitch_step_and_exclusive_loop_seam_use_original_recording() {
        let bank = test_bank();
        let voice = bank.voice(21, 127).unwrap();
        assert_eq!(voice.sample(5), voice.sample(1));
        assert_eq!(voice.sample(4_000_001), voice.sample(1));
        let raised = bank.voice(22, 127).unwrap();
        let phase = 4.0 * 2.0_f64.powf(1.0 / 12.0);
        let expected = 0.5 - 0.75 * (phase - 4.0);
        assert!((f64::from(raised.sample(4)) - expected).abs() < 1e-6);
        let natural = bank.voice(106, 127).unwrap();
        assert_eq!(natural.sample(5), -0.75);
        assert_eq!(natural.sample(6), 0.0);
    }

    #[test]
    fn rejects_malformed_or_ambiguous_assets() {
        let exact = fixture();
        for cut in [0, 7, 23, 24, 41, 70, 73, exact.len() - 1] {
            assert!(Bank::decode(&exact[..cut]).is_err());
        }
        let mut extra = exact.clone();
        extra.push(0);
        assert!(Bank::decode(&extra).is_err());
        // Region one spans keys 21..22; the next begins at byte 84.
        for (offset, value) in [
            (0, 0),
            (8, 48_000),
            (12, 65),
            (24, 20),
            (28, 21),
            (28, 23),
            (32, 90),
            (36, 2),
            (40, 81),
            (44, -1),
            (48, 7),
            (48, 1),
            (52, 0),
            (52, i32::MAX),
            (84, 22),
        ] {
            let mut broken = exact.clone();
            broken[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            assert!(Bank::decode(&broken).is_err(), "offset {offset}");
        }
        for offset in [16, 56, 64] {
            let mut broken = exact.clone();
            broken[offset..offset + 8].copy_from_slice(&f64::NAN.to_le_bytes());
            assert!(Bank::decode(&broken).is_err());
        }
    }
}
