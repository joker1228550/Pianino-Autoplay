//! An exercise uses a local transport cursor while retaining source indices.
//! Rebuild from the original tempo map each time, including after a speed step.
use crate::{Bank, Preview, RATE, SONG_LIMIT, Song, live, scaled_frame};
use std::ops::Range;

pub(super) const SEEK_BLOCK: usize = 64;

#[derive(Default)]
pub(super) struct Window {
    pub limited: bool,
    pub origin: u64,
    pub first: usize,
    pub held: Vec<usize>,
    pub ends: Vec<u64>,
}

/// Both input boundaries are unscaled 44,100 Hz positions. The output is
/// the exact local end, with no added release tail or scoring delay.
pub fn range_duration(range: &Range<u64>, duration: u64, speed: u8) -> Result<u64, &'static str> {
    if range.is_empty() || range.end > duration || !matches!(speed, 50 | 70 | 85 | 100) {
        return Err("Проверьте границы и скорость фрагмента");
    }
    let length = scaled_frame(range.end - range.start, speed);
    if length > SONG_LIMIT {
        return Err("Длина упражнения превышает четыре часа");
    }
    Ok(length)
}

impl<'a> Preview<'a> {
    // Build once after retiming and final voice-budget cutoffs. Index from
    // the first local attack because pre-window holds are restored apart.
    pub(super) fn indexed(mut self) -> Self {
        self.window.ends = self.plan[self.window.first..]
            .chunks(SEEK_BLOCK)
            .map(|block| block.iter().map(|e| e.end).max().unwrap())
            .collect();
        self
    }

    pub fn prepare_range(
        song: &Song,
        bank: &'a Bank,
        speed: u8,
        receiver: Option<live::Receiver>,
        range: Range<u64>,
    ) -> Result<Self, &'static str> {
        Self::prepare_tone(
            song,
            bank,
            speed,
            receiver,
            Some(range),
            crate::Tone::Classic,
        )
    }

    pub(super) fn in_window(
        self,
        bank: &'a Bank,
        speed: u8,
        receiver: Option<live::Receiver>,
        range: Range<u64>,
    ) -> Result<Self, &'static str> {
        let mut out = self;
        out.duration = range_duration(&range, out.duration, speed)?;
        // Use an internal origin so the sustain starts at its true age,
        // preserving pitch, sample phase and the release envelope on seek.
        let origin = scaled_frame(range.start, speed);
        let map = |frame: u64| {
            let distance = scaled_frame(frame.abs_diff(range.start), speed);
            if frame < range.start {
                origin - distance
            } else {
                origin + distance
            }
        };
        let first = out.plan.partition_point(|n| n.start < range.start);
        let held: Vec<_> = (0..first)
            .filter(|&i| {
                (out.plan[i].off > range.start || out.plan[i].voice.percussion())
                    && out.plan[i].end > range.start
            })
            .collect();
        for event in &mut out.plan {
            event.start = map(event.start);
            event.off = map(event.off);
            event.end = event.voice.end(event.start, event.off);
            event.natural_end = event.end;
        }
        // At slower speeds there may be fewer overlapping tails. Discard
        // decisions caused by voices or attacks outside the exercise.
        out.shortened = crate::budget::fit(&mut out.plan, &held, first, origin + out.duration)?;
        for curve in &mut out.curves {
            curve.retime(map);
        }
        // Earlier releases stay outside the exercise. Only held tones enter
        // here and never require another note-on from the player.
        out.next = first;
        out.window = Window {
            limited: true,
            origin,
            first,
            held,
            ends: Vec::new(),
        };
        out.monitor = receiver
            .map(|rx| live::Monitor::new(rx, &out.plan, bank, origin))
            .transpose()?;
        Ok(out.indexed())
    }
}

/// Fade both parts together during the final 5 ms *inside* the selection.
/// The first sample past the boundary is always silent.
pub(super) fn fade(samples: &mut [f32], position: u64, duration: u64) {
    let frames = duration.min(u64::from(RATE / 200));
    let from = (duration - frames).saturating_sub(position);
    if from >= samples.len() as u64 {
        return;
    }
    let denominator = (frames - 1).max(1) as f32;
    for (i, sample) in samples.iter_mut().enumerate().skip(from as usize) {
        *sample *= (duration - position - i as u64 - 1) as f32 / denominator;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RELEASE, State, bank::test_bank};
    use std::fmt::Write;

    // 96 PPQ, 120 BPM until beat 8, then 80 BPM. Select two bars [4,12).
    // Held across beat 4: 47 and 48. Key 50 ends exactly there. Key 52
    // starts on the left and 64 on the excluded right. Keys 47 and 60
    // would continue into the next bar without an explicit cutoff.
    fn fixture() -> (Song, Range<u64>, [bool; 8]) {
        let mut track = Vec::new();
        for (beats, pitch, velocity) in [
            (0, 47, 40),
            (1, 48, 50),
            (2, 50, 80),
            (4, 50, 0),
            (4, 52, 54),
            (5, 52, 0),
            (5, 48, 0),
            (6, 57, 48),
            (7, 57, 0),
            (8, 59, 64),
            (9, 59, 0),
            (11, 60, 55),
            (12, 64, 72),
            (13, 47, 0),
            (13, 60, 0),
            (13, 64, 0),
        ] {
            let tick = beats * 96u32;
            track.push((tick, pitch, velocity));
        }
        let mut data = Vec::new();
        let mut last = 0u32;
        for (tick, pitch, velocity) in track {
            let mut delta = tick - last;
            if delta >= 128 {
                data.push(128 | (delta >> 7) as u8);
            }
            if tick == 8 * 96 {
                data.extend([delta as u8, 255, 81, 3, 11, 113, 176]);
                delta = 0;
            }
            data.extend([(delta & 127) as u8, 144, pitch, velocity]);
            last = tick;
        }
        data.extend([0, 255, 47, 0]);
        let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk".to_vec();
        midi.extend((data.len() as u32).to_be_bytes());
        midi.extend(data);
        let song = pianino_midi::parse(&midi).unwrap();
        let mask = [false, false, false, true, false, true, false, false];
        assert_eq!(song.notes.len(), mask.len());
        (song, 88_200..308_700, mask)
    }

    // Independently derived 44.1 kHz frame positions for the four audible
    // voices, relative to beat 4. No use of the mixer or MIDI tempo map.
    fn reference(bank: &Bank, speed: u8) -> Vec<i16> {
        let scale = |v: i64| (v as f64 * 100.0 / f64::from(speed)).round() as i64;
        let length = scale(220_500);
        let voices = [
            (47, 40, -88_200, 253_575),
            (48, 50, -66_150, 22_050),
            (57, 48, 44_100, 66_150),
            (60, 55, 187_425, 253_575),
        ]
        .map(|(key, v, on, off)| (bank.voice(key, v).unwrap(), scale(on), scale(off)));
        (0..length)
            .map(|frame| {
                let mut sum = 0.0_f32;
                for (tone, on, off) in voices {
                    if frame >= on && frame < off + RELEASE as i64 {
                        let rest = RELEASE as i64 - (frame - off).max(0);
                        let gain = rest as f32 / RELEASE as f32;
                        sum += tone.sample((frame - on) as u64) * gain * gain;
                    }
                }
                let fade = (length - 1 - frame).min(219) as f32 / 219.0;
                (sum * fade * 0.65 * 32767.0).round() as i16
            })
            .collect()
    }

    #[test]
    fn twenty_two_bar_takes_match_the_analytical_pcm_at_each_speed() {
        let (song, range, mask) = fixture();
        let original = song.clone();
        let external = std::env::var_os("PIANINO_LOOP_BANK");
        let name = if external.is_some() {
            "PNPIANO1"
        } else {
            "synthetic-PNPIANO1"
        };
        let bank = external.map_or_else(test_bank, |path| {
            Bank::decode(&std::fs::read(path).unwrap()).unwrap()
        });
        let speeds = [50, 70, 85, 100];
        let expected = speeds.map(|speed| reference(&bank, speed));
        let mut log = String::from(
            "take,bank,hz,bpm_before,bpm_after,source_from,source_until,speed_pct,local_start,frames,held_at_start,pause_frame,resume_frame,pcm_mismatches,clipped,last_sample,post_roll_nonzero\n",
        );
        for take in 0..20 {
            let index = take % speeds.len();
            let speed = speeds[index];
            let pcm = &expected[index];
            let (keys, rx) = live::channel(&mask);
            let mut p =
                Preview::prepare_range(&song, &bank, speed, Some(rx), range.clone()).unwrap();
            assert_eq!(p.status().active, 0);
            assert!(p.pad_to(p.status().duration + RELEASE).is_err());
            p.play();
            let initial = p.status();
            assert_eq!(initial.position, 0);
            assert_eq!(initial.active, 2);
            assert_eq!(initial.duration, pcm.len() as u64);
            assert_eq!(keys.committed(), 0);
            assert_eq!(p.window.held, [0, 1]);
            let mut got = vec![0; pcm.len()];
            let cut = 123 + (take * 71_389) % (pcm.len() - 256);
            assert_eq!(p.render(&mut got[..cut]), cut);
            p.pause();
            let paused = p.status();
            let mut quiet = [11; 333];
            assert_eq!(p.render(&mut quiet), 0);
            assert_eq!(quiet, [0; 333]);
            assert_eq!(p.status(), paused);
            // The transport rebuilds unheard backing at the played cursor.
            p.seek(cut as u64).unwrap();
            let resume = p.status().position;
            assert_eq!(paused.position, resume);
            p.play();
            for chunk in got[cut..].chunks_mut([97, 512, 997, 233][(take / 2) % 4]) {
                assert_eq!(p.render(chunk), chunk.len());
            }
            assert_eq!(p.status().state, State::Finished);
            assert_eq!(p.status().position, initial.duration);
            assert_eq!(keys.committed(), initial.duration);
            assert!(got.iter().any(|&s| s != 0));
            let mismatches = got.iter().zip(pcm).filter(|(a, b)| a != b).count();
            assert_eq!(mismatches, 0, "take {take}, speed {speed}");
            assert_eq!(p.clipped(), 0);
            let last = *got.last().unwrap();
            assert_eq!(last, 0);
            quiet.fill(9);
            assert_eq!(p.render(&mut quiet), 0);
            let leaked = quiet.iter().filter(|&&s| s != 0).count();
            assert_eq!(leaked, 0);
            writeln!(log,
                "{},{name},{RATE},120,80,{},{},{speed},{},{},{},{},{resume},{mismatches},{},{last},{leaked}",
                take+1,range.start,range.end,initial.position,initial.duration,initial.active,paused.position,p.clipped()
            ).unwrap();
            p.stop();
            assert_eq!(p.status().active, 0);
            p.play();
            p.render(&mut quiet);
            assert_eq!(quiet, &pcm[..quiet.len()]);
        }
        assert_eq!(song, original);
        if let Some(path) = std::env::var_os("PIANINO_LOOP_REPORT") {
            std::fs::write(path, log).unwrap();
        }
    }

    #[test]
    fn loop_keeps_original_indices_with_a_local_commit_horizon_and_mutes_live_at_end() {
        let (song, range, mask) = fixture();
        let bank = test_bank();
        let (mut keys, rx) = live::channel(&mask);
        let mut p = Preview::prepare_range(&song, &bank, 70, Some(rx), range).unwrap();
        p.play();
        assert!(!keys.reassign(0, &[true]));
        assert!(!keys.reassign(3, &[false]));
        assert!(keys.reassign(4, &[true]));
        p.render(&mut vec![0; 63_000]);
        assert_eq!(keys.committed(), 63_000);
        assert!(!keys.reassign(4, &[false]));
        assert!(keys.reassign(5, &[false]));
        let len = p.status().duration;
        p.seek(len - 257).unwrap();
        keys.note(64, true);
        let mut out = [3; 513];
        assert_eq!(p.render(&mut out), 257);
        assert!(out[..200].iter().any(|&s| s != 0));
        assert!(out[256..].iter().all(|&s| s == 0));
        assert_eq!(p.next, 7);
        assert!(p.active.is_empty());
        assert!(p.seek(len).is_err());
        p.play();
        assert_eq!(p.status().position, 0);
        assert_eq!(p.status().active, 2);
    }

    #[test]
    fn invalid_ranges_fail_before_playback() {
        for range in [0..0, 888..888, 0..1001, 1000..u64::MAX] {
            assert!(range_duration(&range, 1000, 100).is_err());
        }
        assert!(range_duration(&(0..SONG_LIMIT), SONG_LIMIT, 50).is_err());
        assert!(range_duration(&(0..100), SONG_LIMIT, 75).is_err());
        assert_eq!(range_duration(&(100..200), 200, 100), Ok(100));
    }
}
