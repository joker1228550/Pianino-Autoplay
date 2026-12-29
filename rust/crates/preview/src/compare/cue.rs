//! A comparison cue belongs to musical time, not one render's wall clock.
//! Keep the fractional tick from the explicit seek so mapping A -> B -> A
//! never recaptures a rounded frame or accumulates drift at tempo changes.
use crate::RATE;
use pianino_midi::Song;

const INVALID: &str = "Не удалось сохранить музыкальную позицию. Выберите позицию заново";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MusicalCue {
    ppq: u16,
    tick: u64,
    fraction: u128,
    denominator: u128,
}

impl MusicalCue {
    /// Capture one explicitly selected absolute frame at the native rate.
    /// Source and prepared-game versions retain the same PPQ and tick axis.
    /// The last tempo continues through a release tail beyond the MIDI end.
    pub fn capture(song: &Song, frame: u64) -> Result<Self, &'static str> {
        if song.ppq == 0 {
            return Err(INVALID);
        }
        let target = u128::from(frame) * u128::from(song.ppq) * 1_000_000;
        let mut changes = song.tempo_map.changes();
        let (mut tick, mut tempo) = changes.next().ok_or(INVALID)?;
        if tick != 0 || tempo == 0 {
            return Err(INVALID);
        }
        let mut elapsed = 0u128;
        for (next, value) in changes {
            let length = next.checked_sub(tick).ok_or(INVALID)?;
            let boundary = elapsed + u128::from(length) * u128::from(tempo);
            if boundary * u128::from(RATE) > target {
                break;
            }
            if value == 0 {
                return Err(INVALID);
            }
            elapsed = boundary;
            tick = next;
            tempo = value;
        }
        let remaining = target - elapsed * u128::from(RATE);
        let denominator = u128::from(tempo) * u128::from(RATE);
        let whole = u64::try_from(remaining / denominator).map_err(|_| INVALID)?;
        Ok(Self {
            ppq: song.ppq,
            tick: tick.checked_add(whole).ok_or(INVALID)?,
            fraction: remaining % denominator,
            denominator,
        })
    }

    /// Project the retained cue through this version's complete tempo map.
    /// Frame rounding happens once, after integrating tempo and fractional
    /// tick. Callers keep this cue when another version's output is shorter.
    pub fn frame(self, song: &Song) -> Result<u64, &'static str> {
        if self.ppq != song.ppq || self.ppq == 0 {
            return Err(INVALID);
        }
        let mut changes = song.tempo_map.changes();
        let (mut tick, mut tempo) = changes.next().ok_or(INVALID)?;
        if tick != 0 || tempo == 0 {
            return Err(INVALID);
        }
        let mut elapsed = 0u128;
        for (next, value) in changes {
            if next > self.tick {
                break;
            }
            let length = next.checked_sub(tick).ok_or(INVALID)?;
            if value == 0 {
                return Err(INVALID);
            }
            elapsed += u128::from(length) * u128::from(tempo);
            tick = next;
            tempo = value;
        }
        elapsed += u128::from(self.tick.checked_sub(tick).ok_or(INVALID)?) * u128::from(tempo);
        let scaled = elapsed * u128::from(RATE);
        let divisor = u128::from(self.ppq) * 1_000_000;
        // Split integer frames first: no whole-score numerator is multiplied
        // by the retained fraction's denominator, including at u64 limits.
        let remainder = (scaled % divisor) * self.denominator
            + self.fraction * u128::from(tempo) * u128::from(RATE);
        let frames = scaled / divisor + remainder / (divisor * self.denominator);
        u64::try_from(frames).map_err(|_| INVALID)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(first: u32, second: u32, ppq: u16) -> Song {
        // Timing fixture only: one isolated note, a tempo change after one
        // quarter and a two-quarter End Of Track. No musical phrase.
        let mut body = vec![0, 255, 81, 3];
        body.extend(&first.to_be_bytes()[1..]);
        body.extend([0, 144, 60, 64, 96, 255, 81, 3]);
        body.extend(&second.to_be_bytes()[1..]);
        body.extend([96, 128, 60, 0, 0, 255, 47, 0]);
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01".to_vec();
        bytes.extend(ppq.to_be_bytes());
        bytes.extend(b"MTrk");
        bytes.extend((body.len() as u32).to_be_bytes());
        bytes.extend(body);
        pianino_midi::parse(&bytes).unwrap()
    }

    #[test]
    fn complete_tempo_maps_keep_the_same_quarter_and_fraction() {
        let source = song(500_000, 750_000, 96);
        let review = song(1_000_000, 1_500_000, 96);
        for frame in [0, 1, 10_000, 22_049, 22_050, 22_051, 44_100, 80_001] {
            let cue = MusicalCue::capture(&source, frame).unwrap();
            assert_eq!(cue.frame(&source), Ok(frame));
            assert_eq!(cue.frame(&review), Ok(frame * 2));
            let cue = MusicalCue::capture(&review, frame * 2).unwrap();
            assert_eq!(cue.frame(&source), Ok(frame));
        }
        // The second tempo differs independently: 1 s maps to 1.25 s,
        // not to either a global duration ratio or the initial tempo ratio.
        let mixed = song(250_000, 1_500_000, 96);
        assert_eq!(
            MusicalCue::capture(&source, 44_100).unwrap().frame(&mixed),
            Ok(55_125)
        );
    }

    #[test]
    fn repeated_switching_does_not_round_the_canonical_cue_again() {
        let source = song(500_001, 700_003, 96);
        let review = song(333_337, 850_009, 96);
        for frame in [1, 123, 22_050, 22_051, 35_005, 50_007, 100_001] {
            let cue = MusicalCue::capture(&source, frame).unwrap();
            let other = cue.frame(&review).unwrap();
            for _ in 0..1000 {
                assert_eq!(cue.frame(&review), Ok(other));
                assert_eq!(cue.frame(&source), Ok(frame));
            }
        }
    }

    #[test]
    fn fractional_ticks_survive_subframe_tempo_changes() {
        let source = song(1, 3, 32_767);
        let review = song(2, 6, 32_767);
        for frame in [0, 1, 2, 15, 1_001] {
            let cue = MusicalCue::capture(&source, frame).unwrap();
            assert_eq!(cue.frame(&source), Ok(frame));
            assert_eq!(cue.frame(&review), Ok(frame * 2));
        }
    }

    #[test]
    fn incompatible_ppq_and_unrepresentable_frames_are_refused() {
        let source = song(500_000, 500_000, 96);
        let incompatible = song(500_000, 500_000, 48);
        let twice = song(1_000_000, 1_000_000, 96);
        let cue = MusicalCue::capture(&source, u64::MAX).unwrap();
        assert_eq!(cue.frame(&source), Ok(u64::MAX));
        assert!(cue.frame(&twice).is_err());
        assert!(cue.frame(&incompatible).is_err());
        let mut invalid = source;
        invalid.ppq = 0;
        assert!(MusicalCue::capture(&invalid, 1).is_err());
    }
}
