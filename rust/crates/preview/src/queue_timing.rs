//! Read-only dual-tempo duration preflight for the queue. Never generate
//! samples or waveform tables just to list song lengths. Source notes,
//! controller order, bank refusal and voice budget match the real renderer.
use crate::{
    Bank, MAX_TAIL, RATE, SONG_LIMIT, Song, Tone, budget, checked_scaled_frame, expression,
    instrument, scaled_frame, valid_queue_speed, validate_edges, validate_voice,
};
use std::sync::atomic::{AtomicBool, Ordering};

const CANCELLED: &str = "Расчёт длительности очереди отменён.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueTimingError {
    Cancelled,
    Fault(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueueTiming {
    pub source_frames: u64,
    pub playback_frames: u64,
}

pub fn queue_timing(
    song: &Song,
    bank: &Bank,
    speed: u8,
    tone: Tone,
    stop: &AtomicBool,
) -> Result<QueueTiming, &'static str> {
    queue_timing_typed(song, bank, speed, tone, stop).map_err(|error| match error {
        QueueTimingError::Cancelled => CANCELLED,
        QueueTimingError::Fault(error) => error,
    })
}

/// The exact existing timing calculation, with cancellation separated from
/// a real validation failure. A later token never replaces a returned fault.
pub fn queue_timing_typed(
    song: &Song,
    bank: &Bank,
    speed: u8,
    tone: Tone,
    stop: &AtomicBool,
) -> Result<QueueTiming, QueueTimingError> {
    timing_with(song, bank, speed, tone, || {
        if stop.load(Ordering::Acquire) {
            Err(CANCELLED)
        } else {
            Ok(())
        }
    })
    .map_err(|error| {
        if error == CANCELLED {
            QueueTimingError::Cancelled
        } else {
            QueueTimingError::Fault(error)
        }
    })
}

fn timing_with(
    song: &Song,
    bank: &Bank,
    speed: u8,
    tone: Tone,
    check: impl Fn() -> Result<(), &'static str>,
) -> Result<QueueTiming, &'static str> {
    check()?;
    if !valid_queue_speed(speed) {
        return Err("invalid queue speed");
    }
    let dual = speed != 100;
    // Convert each absolute source tick once. Scale at the exact same
    // point as Preview::compile; never accumulate rounded durations.
    let frames = |tick| {
        let base = song
            .tempo_map
            .tick_to_frame(tick, RATE)
            .ok_or("preview exceeds four hours")?;
        Ok::<_, &'static str>([
            checked_scaled_frame(base, 100)?,
            checked_scaled_frame(base, speed)?,
        ])
    };
    let mut duration = frames(song.duration_ticks)?;
    if song.notes.is_empty() || song.notes.len() > pianino_midi::MAX_NOTES {
        return Err("invalid note count");
    }
    let instruments = instrument::Builder::new_checked(song, &check)?;
    let automation = (tone == Tone::Expressive)
        .then(|| {
            expression::Builder::prepare_timing(song, |tick| {
                check()?;
                Ok(frames(tick)?[0])
            })
        })
        .transpose()?;
    let mut plan = Vec::with_capacity(song.notes.len());
    let mut scaled = Vec::with_capacity(if dual { song.notes.len() } else { 0 });
    let mut previous = [0, 0];
    for n in &song.notes {
        check()?;
        validate_voice(n)?;
        let start = frames(n.start_tick)?;
        let key_up = frames(n.end_tick)?;
        for i in 0..=usize::from(dual) {
            validate_edges(n, start[i], key_up[i], previous[i], song.duration_ticks)?;
        }
        let release = automation.as_ref().map_or(n.end_tick, |a| a.resolve(n).1);
        let off = if release == n.end_tick || n.channel == 9 {
            key_up
        } else {
            frames(release)?
        };
        previous = start;
        let voice = instruments.timing(n, bank)?;
        for (i, out) in [&mut plan, &mut scaled]
            .into_iter()
            .enumerate()
            .take(1 + usize::from(dual))
        {
            let end = voice.end(start[i], off[i]);
            duration[i] = duration[i].max(end);
            out.push(budget::Span {
                start: start[i],
                off: off[i],
                end,
                pitch: n.pitch,
                route: u16::from(n.port) * 16 + u16::from(n.channel),
                pedalled: n.channel != 9 && off[i] > key_up[i],
            });
        }
    }
    // Do not infer playability from just the last timestamp. Use exactly
    // the real voice-budget policy at both speeds, including pedal holds.
    budget::fit_with(&mut plan, &[], 0, duration[0], &check)?;
    if dual {
        budget::fit_with(&mut scaled, &[], 0, duration[1], &check)?;
    } else {
        duration[1] = duration[0];
    }
    let padding = scaled_frame(duration[0], speed);
    if dual && padding > SONG_LIMIT + MAX_TAIL {
        return Err("invalid practice length");
    }
    check()?;
    Ok(QueueTiming {
        source_frames: duration[0],
        playback_frames: duration[1].max(padding),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Preview, bank::test_bank};
    use std::cell::Cell;

    fn old(song: &Song, bank: &Bank, speed: u8, tone: Tone) -> Result<QueueTiming, &'static str> {
        let source = Preview::prepare_queue(song, bank, 100, tone)?
            .status()
            .duration;
        let playback = if speed == 100 {
            source
        } else {
            let mut p = Preview::prepare_queue(song, bank, speed, tone)?;
            p.pad_to(scaled_frame(source, speed))?;
            p.status().duration
        };
        Ok(QueueTiming {
            source_frames: source,
            playback_frames: playback,
        })
    }

    fn score(events: &[(u32, &[u8])], end: u32) -> Song {
        let mut body = Vec::new();
        let mut previous = 0;
        for &(tick, data) in events.iter().chain([(end, &[255, 47, 0][..])].iter()) {
            let delta = tick - previous;
            for shift in [21, 14, 7] {
                if delta >= 1 << shift {
                    body.push(128 | ((delta >> shift) as u8 & 127));
                }
            }
            body.push(delta as u8 & 127);
            body.extend(data);
            previous = tick;
        }
        let mut out = b"MThd\0\0\0\x06\0\0\0\x01\x56\x22MTrk".to_vec();
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
        pianino_midi::parse(&out).unwrap()
    }

    fn family(program: u8, channel: u8, pitch: u8) -> Song {
        score(
            &[
                (0, &[0xc0 | channel, program]),
                (0, &[0x90 | channel, pitch, 100]),
                (11, &[0xb0 | channel, 64, 127]),
                (23, &[0xb0 | channel, 66, 127]),
                (45, &[0x80 | channel, pitch, 0]),
                (801, &[0xb0 | channel, 64, 0]),
                (915, &[0xb0 | channel, 66, 0]),
            ],
            915,
        )
    }

    #[test]
    fn exact_queue_timing_for_every_speed_tone_family_and_percussion() {
        let bank = test_bank();
        let stop = AtomicBool::new(false);
        let mut fixtures =
            vec![pianino_midi::parse(include_bytes!("../../../fixtures/dettato.mid")).unwrap()];
        for family_id in 0..16 {
            fixtures.push(family(family_id * 8, 0, 69));
        }
        for pitch in [35, 36, 38, 42, 44, 46, 49, 51, 57, 127] {
            fixtures.push(family(0, 9, pitch));
        }
        for song in &fixtures {
            for tone in [Tone::Classic, Tone::Expressive] {
                for speed in (50..=150).step_by(5) {
                    assert_eq!(
                        queue_timing(song, &bank, speed, tone, &stop),
                        old(song, &bank, speed, tone)
                    );
                }
            }
        }
    }

    #[test]
    fn queue_timing_distinguishes_explicit_cancellation_from_real_validation_fault() {
        let bank = test_bank();
        let song = family(0, 0, 60);
        assert_eq!(
            queue_timing_typed(&song, &bank, 100, Tone::Classic, &AtomicBool::new(true)),
            Err(QueueTimingError::Cancelled)
        );
        assert_eq!(
            queue_timing_typed(&song, &bank, 0, Tone::Classic, &AtomicBool::new(false)),
            Err(QueueTimingError::Fault("invalid queue speed"))
        );
        assert_eq!(
            queue_timing_typed(&song, &bank, 125, Tone::Classic, &AtomicBool::new(false)).unwrap(),
            old(&song, &bank, 125, Tone::Classic).unwrap()
        );
    }

    #[test]
    fn timing_refuses_missing_bank_subframe_overload_and_limits_like_renderer() {
        let bank = test_bank();
        let stop = AtomicBool::new(false);
        let unavailable = score(
            &[
                (0, &[176, 0, 1]),
                (0, &[192, 0]),
                (0, &[144, 60, 80]),
                (10, &[128, 60, 0]),
            ],
            10,
        );
        let mut dense = family(0, 0, 60);
        dense.notes = vec![dense.notes[0].clone(); crate::MAX_VOICES + 1];
        let mut short = family(0, 0, 60);
        short.notes[0].start_tick = 1;
        short.notes[0].end_tick = 2;
        let mut invalid = short.clone();
        invalid.duration_ticks = u64::MAX;
        for song in [&unavailable, &dense, &short, &invalid] {
            for tone in [Tone::Classic, Tone::Expressive] {
                for speed in (50..=150).step_by(5) {
                    assert_eq!(
                        queue_timing(song, &bank, speed, tone, &stop).is_ok(),
                        old(song, &bank, speed, tone).is_ok()
                    );
                }
            }
        }
        for speed in [0, 49, 51, 151, 255] {
            assert!(queue_timing(&short, &bank, speed, Tone::Classic, &stop).is_err());
        }
    }

    #[test]
    fn cancellation_checks_controls_notes_and_voice_budget_before_publication() {
        let bank = test_bank();
        let song = family(24, 0, 69);
        let calls = Cell::new(0usize);
        let expected = timing_with(&song, &bank, 125, Tone::Expressive, || {
            calls.set(calls.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(old(&song, &bank, 125, Tone::Expressive), Ok(expected));
        for limit in 1..=calls.get() {
            let count = Cell::new(0);
            let result = timing_with(&song, &bank, 125, Tone::Expressive, || {
                count.set(count.get() + 1);
                if count.get() == limit {
                    Err(CANCELLED)
                } else {
                    Ok(())
                }
            });
            assert_eq!(result, Err(CANCELLED));
        }
    }

    #[test]
    #[ignore = "paired 150k-note timing component measurement"]
    fn measured_queue_timing_150000_notes() {
        use std::time::Instant;
        let bank = test_bank();
        let stop = AtomicBool::new(false);
        // Many distinct synth voices, sparse enough to preserve the exact
        // fixed release-tail and voice-budget policy, plus real controllers.
        let mut song = family(40, 0, 60);
        let prototype = song.notes[0].clone();
        song.notes = (0..150_000u64)
            .map(|i| pianino_midi::Note {
                start_tick: i * 500,
                end_tick: i * 500 + 50,
                pitch: (21 + i % 88) as u8,
                ..prototype.clone()
            })
            .collect();
        song.duration_ticks = 75_000_000;
        let before = || {
            let start = Instant::now();
            let value = old(&song, &bank, 125, Tone::Expressive).unwrap();
            (value, start.elapsed().as_secs_f64() * 1000.)
        };
        let after = || {
            let start = Instant::now();
            let value = queue_timing(&song, &bank, 125, Tone::Expressive, &stop).unwrap();
            (value, start.elapsed().as_secs_f64() * 1000.)
        };
        let reference = before().0;
        assert_eq!(after().0, reference);
        let mut a = Vec::new();
        let mut b = Vec::new();
        for pair in 0..5 {
            let ((old, old_ms), (new, new_ms)) = if pair % 2 == 0 {
                let old = before();
                let new = after();
                (old, new)
            } else {
                let new = after();
                let old = before();
                (old, new)
            };
            assert_eq!(old, reference);
            assert_eq!(new, reference);
            a.push(old_ms);
            b.push(new_ms);
            println!(
                "PN_QUEUE_TIMING_PAIR pair={pair} render_ms={old_ms:.6} timing_ms={new_ms:.6}"
            );
        }
        a.sort_by(f64::total_cmp);
        b.sort_by(f64::total_cmp);
        println!(
            "PN_QUEUE_TIMING_RESULT pairs=5 notes=150000 render_median_ms={:.6} timing_median_ms={:.6} source_frames={} playback_frames={}",
            a[2], b[2], reference.source_frames, reference.playback_frames
        );
    }
}
