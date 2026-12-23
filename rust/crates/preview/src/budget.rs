//! Bound the automatic piano part before rendering. The source note-off,
//! including an expressive pedal lift, remains the envelope reference.
#[cfg(test)]
use crate::RELEASE;
use crate::{Event, MAX_VOICES, RATE};
use std::collections::BTreeMap;

const FADE: u64 = RATE as u64 / 200; // up to 5 ms before the forced end
const OVERFULL: &str = "more than 96 simultaneous voices";

impl Event<'_> {
    #[inline]
    pub(super) fn envelope(&self, t: u64) -> f32 {
        let env = if self.release == 0 {
            1.
        } else {
            (self.release - t.saturating_sub(self.off).min(self.release)) as f32
                / self.release as f32
        };
        if self.end == self.natural_end || self.end - t >= FADE || t == self.start {
            return env;
        }
        // The existing mixer squares this factor. Both endpoints of the
        // extra taper have zero slope. Preserve even a one-frame attack.
        let span = FADE.min(self.end - self.start) - 1;
        let x = (self.end - t - 1) as f32 / span as f32;
        env * (x * x * (3. - 2. * x))
    }
}

/// Geometry shared by rendering and the read-only queue timing preflight.
#[derive(Clone, Copy)]
pub(super) struct Span {
    pub start: u64,
    pub off: u64,
    pub end: u64,
    pub pitch: u8,
    pub route: u16,
    pub pedalled: bool,
}

pub(super) trait BudgetVoice {
    fn span(&self) -> Span;
    fn cut(&mut self, end: u64);
}

impl BudgetVoice for Span {
    fn span(&self) -> Span {
        *self
    }

    fn cut(&mut self, end: u64) {
        self.end = end;
    }
}

impl BudgetVoice for Event<'_> {
    fn span(&self) -> Span {
        Span {
            start: self.start,
            off: self.off,
            end: self.end,
            pitch: self.pitch,
            route: self.route,
            pedalled: self.pedalled,
        }
    }

    fn cut(&mut self, end: u64) {
        self.end = end;
    }
}

/// Work on complete chords so an incoming re-strike can occur anywhere
/// within the chord. Equal-time unisons never displace each other.
pub(super) fn fit(
    plan: &mut [Event<'_>],
    held: &[usize],
    first: usize,
    until: u64,
) -> Result<(usize, usize), &'static str> {
    fit_with(plan, held, first, until, || Ok(()))
}

pub(super) fn fit_with<T: BudgetVoice>(
    plan: &mut [T],
    held: &[usize],
    mut first: usize,
    until: u64,
    check: impl Fn() -> Result<(), &'static str>,
) -> Result<(usize, usize), &'static str> {
    let mut counts = (0, 0);
    let mut active = Vec::with_capacity(MAX_VOICES);
    active.extend_from_slice(held);
    while first < plan.len() && plan[first].span().start < until {
        check()?;
        let at = plan[first].span().start;
        let mut next = first + 1;
        while next < plan.len() && plan[next].span().start == at {
            next += 1;
            if next - first > MAX_VOICES {
                return Err(OVERFULL);
            }
        }
        let incoming = next - first;
        if incoming > MAX_VOICES {
            return Err(OVERFULL);
        }
        active.retain(|&i| plan[i].span().end > at);
        let excess = (active.len() + incoming).saturating_sub(MAX_VOICES);
        if excess > 0 {
            let mut latest = BTreeMap::<_, u64>::new();
            for i in active.iter().copied().chain(first..next) {
                let e = plan[i].span();
                let last = latest.entry((e.route, e.pitch)).or_default();
                *last = e.start.max(*last);
            }
            // Preserve the renderer's exact released/overlap ordering.
            active.sort_unstable_by_key(|&i| {
                let e = plan[i].span();
                if e.off <= at {
                    (0, e.off, i)
                } else if !e.pedalled && e.start < latest[&(e.route, e.pitch)] {
                    (1, e.start, i)
                } else {
                    (2, 0, i)
                }
            });
            for &i in &active[..excess] {
                let e = plan[i].span();
                if e.off <= at {
                    counts.0 += 1;
                } else if !e.pedalled && e.start < latest[&(e.route, e.pitch)] {
                    counts.1 += 1;
                } else {
                    return Err(OVERFULL);
                }
                plan[i].cut(at);
            }
            active.drain(..excess);
        }
        active.extend(first..next);
        first = next;
    }
    check()?;
    Ok(counts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Preview, Tone, bank::test_bank};
    use pianino_midi::Song;

    // PPQ 22,050 at 120 BPM puts each tick on an exact audio frame.
    fn fixture(rows: &[(u64, u64, u8)]) -> Song {
        let bytes=b"MThd\0\0\0\x06\0\0\0\x01\x56\x22MTrk\0\0\0\x0c\0\x90\x3c\x40\x01\x80\x3c\0\0\xff\x2f\0";
        let mut song = pianino_midi::parse(bytes).unwrap();
        let note = song.notes[0].clone();
        song.duration_ticks = rows.iter().map(|r| r.1).max().unwrap();
        song.notes = rows
            .iter()
            .map(|&(start_tick, end_tick, pitch)| pianino_midi::Note {
                start_tick,
                end_tick,
                pitch,
                velocity: 1,
                ..note.clone()
            })
            .collect();
        song
    }

    #[test]
    fn indexed_seek_preserves_long_holds_release_edges_and_retimed_ranges() {
        let bank = test_bank();
        let mut rows = vec![(0, 300_000, 48)];
        for i in 1..=272 {
            rows.push((i * 1024, i * 1024 + 199, 60));
        }
        let song = fixture(&rows);
        for range in [None, Some(10_500..280_000)] {
            let mut p =
                Preview::prepare_tone(&song, &bank, 70, None, range, Tone::Classic).unwrap();
            assert_eq!(p.window.ends.len(), 5);
            let mut pcm = vec![0; p.duration as usize];
            p.play();
            p.render(&mut pcm);
            let first = p.window.first;
            let origin = p.window.origin;
            let attack = p.plan[first + 128].start - origin;
            let tail = p.window.ends[1] - origin;
            for at in [tail, attack, tail - 1, attack - 1, p.duration - 257, 0] {
                p.seek(at).unwrap();
                let expected: Vec<_> = p
                    .window
                    .held
                    .iter()
                    .copied()
                    .chain(first..p.plan.len())
                    .filter(|&i| p.plan[i].start < origin + at && p.plan[i].end > origin + at)
                    .collect();
                assert_eq!(p.active, expected);
                assert_eq!(p.active.capacity(), MAX_VOICES);
                p.play();
                let mut block = [0; 257];
                assert_eq!(p.render(&mut block), block.len());
                assert_eq!(block, pcm[at as usize..at as usize + block.len()]);
            }
        }
    }

    #[test]
    fn release_first_then_superseded_layer_and_never_a_unique_held_note() {
        let bank = test_bank();
        let mut rows: Vec<_> = (0..96).map(|k| (0, 3000, k)).collect();
        rows[7].1 = 100;
        rows[13].1 = 400;
        rows.push((500, 2500, 21));
        let mut p = Preview::prepare(&fixture(&rows), &bank).unwrap();
        assert_eq!(p.shortened(), (1, 0));
        assert_eq!(p.plan[7].end, 500);
        assert_eq!(p.plan[13].end, 400 + RELEASE);
        rows.extend([(1000, 2500, 96), (1000, 2500, 97)]);
        let song = fixture(&rows);
        let copy = song.clone();
        p = Preview::prepare(&song, &bank).unwrap();
        assert_eq!(song, copy);
        assert_eq!(p.shortened(), (2, 1));
        assert_eq!(p.plan.len(), song.notes.len());
        assert_eq!(p.plan[21].end, 1000);
        assert_eq!(p.plan[21].off, 3000);
        for (i, n) in song.notes.iter().enumerate() {
            assert_eq!(p.plan[i].start, n.start_tick);
            assert_eq!(p.plan[i].off, n.end_tick);
        }
        rows[96].2 = 98;
        assert!(Preview::prepare(&fixture(&rows), &bank).is_err());
    }

    #[test]
    fn an_equal_pitch_on_another_midi_route_cannot_steal_a_held_voice() {
        let bank = test_bank();
        let mut rows: Vec<_> = (0..96).map(|pitch| (0, 3000, pitch)).collect();
        rows.push((500, 2500, 60));
        let original = fixture(&rows);
        assert_eq!(
            Preview::prepare(&original, &bank).unwrap().shortened(),
            (0, 1)
        );
        for (port, channel) in [(1, 0), (0, 1)] {
            let mut distinct = original.clone();
            distinct.notes[96].port = port;
            distinct.notes[96].channel = channel;
            assert!(Preview::prepare(&distinct, &bank).is_err());
        }
    }

    #[test]
    fn whole_chord_is_considered_and_window_cannot_resurrect_an_ended_layer() {
        let bank = test_bank();
        let mut rows: Vec<_> = (0..95).map(|k| (0, 4000, k)).collect();
        // Re-strike is last, yet the extra pitch arrives at the same frame.
        rows.extend([(1000, 4000, 95), (1000, 4000, 37)]);
        let song = fixture(&rows);
        let p = Preview::prepare(&song, &bank).unwrap();
        assert_eq!(p.shortened(), (0, 1));
        assert_eq!(p.plan[37].end, 1000);
        assert_eq!(p.plan[37].envelope(999), 0.);
        for speed in [50, 70, 85, 100] {
            let mut w = Preview::prepare_range(&song, &bank, speed, None, 1001..3000).unwrap();
            assert!(!w.window.held.contains(&37));
            w.play();
            assert_eq!(w.status().active, MAX_VOICES);
            w.seek(10).unwrap();
            assert_eq!(w.status().active, MAX_VOICES);
            assert_eq!(w.active.capacity(), MAX_VOICES);
        }
        rows[96] = (0, 4000, 37);
        rows[95].0 = 0;
        assert!(Preview::prepare(&fixture(&rows), &bank).is_err());
    }

    #[test]
    fn fade_is_continuous_with_exact_seeks_both_tones_and_retimed_windows() {
        let bank = test_bank();
        let mut rows = vec![(0, 1000, 63); 96];
        rows.push((21000, 21200, 38));
        let song = fixture(&rows);
        for tone in [Tone::Classic, Tone::Expressive] {
            for speed in [50, 70, 85, 100] {
                for window in [None, Some(200..24000)] {
                    let mut p =
                        Preview::prepare_tone(&song, &bank, speed, None, window, tone).unwrap();
                    // At 70% or slower the natural release already fits.
                    assert_eq!(p.shortened(), (usize::from(speed >= 85), 0));
                    let cutoff = p.plan[96].start;
                    if speed >= 85 {
                        let e = &p.plan[0];
                        assert_eq!(e.end, cutoff);
                        assert_eq!(e.envelope(cutoff - 1), 0.);
                        assert_eq!(e.envelope(cutoff - FADE), p.plan[1].envelope(cutoff - FADE));
                        for t in cutoff - FADE + 1..cutoff {
                            assert!(e.envelope(t) <= e.envelope(t - 1));
                        }
                    }
                    let mut full = vec![0; p.duration as usize];
                    p.play();
                    for block in full.chunks_mut(197) {
                        p.render(block);
                        assert!(p.status().active <= MAX_VOICES);
                    }
                    let at = cutoff - p.window.origin;
                    for start in [at - FADE, at - 1, at, at + 1] {
                        p.seek(start).unwrap();
                        p.play();
                        let mut part = [0; 329];
                        p.render(&mut part);
                        assert_eq!(part, full[start as usize..][..part.len()]);
                    }
                    assert_eq!(p.active.capacity(), MAX_VOICES);
                }
            }
        }
        // A future attack outside this exercise must not shorten its tails.
        let p = Preview::prepare_range(&song, &bank, 100, None, 0..21000).unwrap();
        assert_eq!(p.shortened(), (0, 0));
    }
}
