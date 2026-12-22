//! Note-level continuous features from Dettato 2.0.1 evidence/model.py.
//! KobiMusic 097b0bd, Apache-2.0. Repair windows contain only inst=0,
//! no padding tokens. Pairwise context uses bounded storage (not N*N).
use super::{
    INVALID, check, parallel,
    repair::{Input, MAX_WINDOW_NOTES},
};
use std::{f32::consts::TAU, sync::atomic::AtomicBool};

pub(super) const CONT: usize = 110;

#[derive(Clone, Copy)]
pub(super) struct Local {
    pub on: f32,
    pub dur: f32,
    pub pitch: u8,
    pub velocity: u8,
}

pub(super) fn local(origin: f64, input: &[Input], stop: &AtomicBool) -> Result<Vec<Local>, String> {
    check(stop)?;
    if !(1..=MAX_WINDOW_NOTES).contains(&input.len()) || ![0., 8., 16., 24.].contains(&origin) {
        return Err(INVALID.into());
    }
    let mut result = Vec::with_capacity(input.len());
    for r in input {
        check(stop)?;
        let on = (f64::from(r.on) - origin) as f32;
        let dur = r.off - r.on;
        if !(0.0..8.).contains(&on)
            || !(0.0..=25.05).contains(&dur)
            || dur == 0.
            || !(21..=108).contains(&r.pitch)
            || !(1..=127).contains(&r.velocity)
            || result.last().is_some_and(|p: &Local| p.on > on)
        {
            return Err(INVALID.into());
        }
        result.push(Local {
            on,
            dur,
            pitch: r.pitch,
            velocity: r.velocity,
        });
    }
    Ok(result)
}

// Geometric wavelengths. Endpoints are represented in f32, as in
// torch.exp(torch.linspace(log(lo), log(hi), n)).
pub(super) fn periods<const N: usize>(lo: f32, hi: f32) -> [f32; N] {
    let a = lo.ln();
    let b = hi.ln();
    std::array::from_fn(|i| (a + (b - a) * (i as f32 / (N - 1) as f32)).exp())
}

fn fourier(x: f32, wavelengths: &[f32; 12], out: &mut [f32]) {
    for (i, &p) in wavelengths.iter().enumerate() {
        let (s, c) = (TAU * x / p).sin_cos();
        out[i] = s;
        out[12 + i] = c;
    }
}

fn signed_log(x: f32) -> f32 {
    x.signum() * (x.abs() * 20.).ln_1p()
}

#[cfg(test)]
fn context_scan(notes: &[Local], i: usize) -> [f32; 8] {
    let note = notes[i];
    let mut prev = 10.;
    let mut prev_off = 10.;
    let mut next = 10.;
    let mut chord = 0u32;
    let mut density = 0u32;
    let mut same = 0u32;
    for (j, &other) in notes.iter().enumerate() {
        let dt = other.on - note.on;
        let a = dt.abs();
        chord += u32::from(a < 0.035);
        density += u32::from(a < 0.5);
        if i != j && note.pitch == other.pitch {
            same += u32::from(a < 0.25);
            if dt <= 0. && -dt < prev {
                prev = -dt;
                prev_off = note.on - (other.on + other.dur);
            }
            if dt > 0. && dt < next {
                next = dt;
            }
        }
    }
    let overlap = if next < 10. {
        note.on + note.dur - (note.on + next)
    } else {
        -10.
    };
    [
        signed_log(prev),
        signed_log(prev_off),
        signed_log(next),
        signed_log(overlap),
        (chord as f32).ln_1p(),
        (density as f32).ln_1p(),
        (density as f32).ln_1p(),
        (same as f32).ln_1p(),
    ]
}

// Local input is onset-ordered. Search the original f32 subtraction
// predicates rather than rounded absolute-time bounds. This retains
// strict boundaries and the legacy first-row tie break for prev_off.
struct ContextIndex<'a> {
    notes: &'a [Local],
    by_pitch: [Vec<usize>; 128],
}

impl<'a> ContextIndex<'a> {
    fn new(notes: &'a [Local], stop: &AtomicBool) -> Result<Self, String> {
        let mut by_pitch: [Vec<usize>; 128] = std::array::from_fn(|_| Vec::new());
        for (i, n) in notes.iter().enumerate() {
            check(stop)?;
            if !(0.0..8.).contains(&n.on) || n.pitch > 127 || (i > 0 && notes[i - 1].on > n.on) {
                return Err(INVALID.into());
            }
            by_pitch[usize::from(n.pitch)].push(i);
        }
        Ok(Self { notes, by_pitch })
    }

    fn count(&self, on: f32, radius: f32) -> usize {
        let lo = self.notes.partition_point(|n| n.on - on <= -radius);
        let hi = self.notes.partition_point(|n| n.on - on < radius);
        hi - lo
    }

    fn context(&self, i: usize) -> [f32; 8] {
        let note = self.notes[i];
        let bucket = &self.by_pitch[usize::from(note.pitch)];
        let delta = |j: usize| self.notes[j].on - note.on;
        let end = bucket.partition_point(|&j| delta(j) <= 0.);
        let mut prev = 10.;
        let mut prev_off = 10.;
        let mut next = 10.;
        if let Some(&j) = bucket.get(end) {
            next = delta(j);
        }
        // The last eligible candidate gives the best delta, but the
        // old scan kept the FIRST row with that delta (even if several
        // different times round to the same f32 difference).
        let last = end.checked_sub(1).and_then(|k| {
            if bucket[k] == i {
                k.checked_sub(1)
            } else {
                Some(k)
            }
        });
        if let Some(k) = last {
            let best = delta(bucket[k]);
            let mut first = bucket[..end].partition_point(|&j| delta(j) < best);
            if bucket[first] == i {
                first += 1;
            }
            let other = self.notes[bucket[first]];
            prev = -(other.on - note.on);
            prev_off = note.on - (other.on + other.dur);
        }
        let lo = bucket.partition_point(|&j| delta(j) <= -0.25);
        let hi = bucket.partition_point(|&j| delta(j) < 0.25);
        let same = hi - lo - 1;
        let overlap = if next < 10. {
            note.on + note.dur - (note.on + next)
        } else {
            -10.
        };
        let chord = (self.count(note.on, 0.035) as f32).ln_1p();
        let density = (self.count(note.on, 0.5) as f32).ln_1p();
        [
            signed_log(prev),
            signed_log(prev_off),
            signed_log(next),
            signed_log(overlap),
            chord,
            density,
            density,
            (same as f32).ln_1p(),
        ]
    }
}

#[derive(Clone, Copy)]
struct Beat {
    period: f32,
    phase: f32,
    strength: f32,
}

fn beats(notes: &[Local], workers: usize, stop: &AtomicBool) -> Result<[Beat; 2], String> {
    let periods = periods::<72>(0.18, 1.5);
    let mut correlations = [[0f32; 2]; 72];
    // Whole frequency hypotheses are independent. Each retains exactly
    // the previous f32 chronological reduction and tie behavior.
    parallel::blocks(&mut correlations, 1, workers, |first, rows| {
        for (i, pair) in rows.iter_mut().enumerate() {
            check(stop)?;
            let p = periods[first + i];
            let (mut re, mut im) = (0., 0.);
            for chunk in notes.chunks(256) {
                check(stop)?;
                for n in chunk {
                    let (s, c) = (TAU * n.on / p).sin_cos();
                    re += c;
                    im += s;
                }
            }
            *pair = [
                (re * re + im * im).sqrt() / notes.len() as f32,
                im.atan2(re),
            ];
        }
        Ok(())
    })?;
    let mut r = correlations.map(|pair| pair[0]);
    let phase = correlations.map(|pair| pair[1]);
    let mut out = [Beat {
        period: 0.,
        phase: 0.,
        strength: 0.,
    }; 2];
    for b in &mut out {
        let mut k = 0;
        for i in 1..r.len() {
            if r[i] > r[k] {
                k = i;
            }
        }
        *b = Beat {
            period: periods[k],
            phase: phase[k],
            strength: r[k],
        };
        r[k.saturating_sub(3)..=(k + 3).min(71)].fill(-1.);
    }
    Ok(out)
}

pub(super) fn continuous(notes: &[Local], stop: &AtomicBool) -> Result<Vec<[f32; CONT]>, String> {
    let beat_workers =
        parallel::postprocess_workers("repair-beats", 72, notes.len().saturating_mul(72));
    let row_workers =
        parallel::postprocess_workers("repair-rows", notes.len(), notes.len().saturating_mul(CONT));
    super::network::timed("repair_continuous_features", || {
        continuous_mode(notes, beat_workers, row_workers, stop)
    })
}

fn continuous_mode(
    notes: &[Local],
    beat_workers: usize,
    row_workers: usize,
    stop: &AtomicBool,
) -> Result<Vec<[f32; CONT]>, String> {
    check(stop)?;
    if notes.is_empty() || notes.len() > MAX_WINDOW_NOTES {
        return Err(INVALID.into());
    }
    let index = ContextIndex::new(notes, stop)?;
    let time = periods::<12>(0.01, 32.);
    let duration = periods::<12>(0.04, 40.);
    let beats = beats(notes, beat_workers, stop)?;
    let mut result = vec![[0.; CONT]; notes.len()];
    parallel::blocks(&mut result, 1, row_workers, |first, rows| {
        for (offset, row) in rows.iter_mut().enumerate() {
            check(stop)?;
            let i = first + offset;
            let n = &notes[i];
            let ld = n.dur.max(1e-4).ln();
            fourier(n.on, &time, &mut row[..24]);
            fourier(ld, &duration, &mut row[24..48]);
            fourier(n.on + n.dur, &time, &mut row[48..72]);
            row[72] = (ld + 3.) / 3.;
            row[73] = n.dur.min(8.) / 2.;
            row[74..82].copy_from_slice(&index.context(i));
            for (beat, dst) in beats.iter().zip(row[82..].chunks_exact_mut(14)) {
                let base = TAU * n.on / beat.period - beat.phase;
                for (j, m) in [1., 2., 3., 4., 6., 8.].into_iter().enumerate() {
                    let (s, c) = (m * base).sin_cos();
                    dst[2 * j] = s;
                    dst[2 * j + 1] = c;
                }
                dst[12] = beat.strength;
                dst[13] = beat.period.ln();
            }
            if !row.iter().all(|v| v.is_finite()) {
                return Err(INVALID.into());
            }
        }
        Ok(())
    })?;
    check(stop)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::LN_2;

    fn assert_index_exact(notes: &[Local]) {
        let stop = AtomicBool::new(false);
        let index = ContextIndex::new(notes, &stop).unwrap();
        for i in 0..notes.len() {
            assert_eq!(
                index.context(i).map(f32::to_bits),
                context_scan(notes, i).map(f32::to_bits),
                "context row {i}"
            );
        }
    }

    fn sample(on: f32, pitch: u8, dur: f32) -> Local {
        Local {
            on,
            dur,
            pitch,
            velocity: 80,
        }
    }

    #[test]
    fn indexed_context_matches_original_on_202_windows() {
        let mut state = 0x73a4_c151_u32;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for n in 1..=200 {
            let mut notes: Vec<_> = (0..n)
                .map(|_| {
                    let on = (random() % 8000) as f32 / 1000.;
                    let pitch = 21 + (random() % 88) as u8;
                    let dur = 0.001 + (random() % 2500) as f32 / 100.;
                    sample(on, pitch, dur)
                })
                .collect();
            notes.sort_by(|a, b| a.on.total_cmp(&b.on));
            assert_index_exact(&notes);
        }
        let dense: Vec<_> = (0..4096)
            .map(|i| sample(i as f32 / 512., 60 + (i % 4) as u8, 0.2))
            .collect();
        assert_index_exact(&dense);
        let simultaneous: Vec<_> = (0..4096)
            .map(|i| sample(1., 60, 0.01 + i as f32 / 512.))
            .collect();
        assert_index_exact(&simultaneous);
    }

    #[test]
    fn indexed_context_retains_boundaries_signed_zero_and_first_ties() {
        let mut notes = vec![
            sample(0., 60, 0.2),
            sample(-0., 60, 0.4),
            sample(f32::from_bits(1), 60, 0.8),
            sample(1., 60, 0.9),
            sample(7.999, 60, 0.1),
        ];
        for t in [0.035_f32, 0.25, 0.5, 1.035, 1.25, 1.5] {
            for bits in [t.to_bits() - 1, t.to_bits(), t.to_bits() + 1] {
                notes.push(sample(f32::from_bits(bits), 60, 0.15));
                notes.push(sample(f32::from_bits(bits), 61, 0.3));
            }
        }
        // Numeric sorting allows either order of signed-zero ties, just
        // like local(). Exercise both orders explicitly.
        notes.sort_by(|a, b| a.on.total_cmp(&b.on));
        assert_index_exact(&notes);
        notes.swap(0, 1);
        assert_index_exact(&notes);
        let stop = AtomicBool::new(false);
        assert!(ContextIndex::new(&[sample(2., 60, 1.), sample(1., 60, 1.)], &stop).is_err());
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(ContextIndex::new(&notes, &stop).is_err());
    }

    #[test]
    #[ignore = "component timing; not a whole-inference benchmark"]
    fn measured_repair_context_index() {
        use std::{hint::black_box, time::Instant};

        let stop = AtomicBool::new(false);
        for n in [128, 512, 4096] {
            let notes: Vec<_> = (0..n)
                .map(|i| sample(i as f32 / n as f32 * 7.9, 60 + (i % 12) as u8, 0.2))
                .collect();
            let mut serial = Vec::new();
            let mut indexed = Vec::new();
            for _ in 0..3 {
                let t = Instant::now();
                let old: Vec<_> = (0..n).map(|i| context_scan(black_box(&notes), i)).collect();
                serial.push(t.elapsed().as_nanos());
                let t = Instant::now();
                let index = ContextIndex::new(black_box(&notes), &stop).unwrap();
                let new: Vec<_> = (0..n).map(|i| index.context(i)).collect();
                indexed.push(t.elapsed().as_nanos());
                assert!(
                    old.iter()
                        .zip(&new)
                        .all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits))
                );
                black_box(new);
            }
            serial.sort_unstable();
            indexed.sort_unstable();
            println!(
                "M1_REPAIR_CONTEXT n={n} serial_ns={} indexed_ns={} exact=true",
                serial[1], indexed[1]
            );
        }
    }

    #[test]
    fn parallel_repair_features_keep_all_bits_and_cancel() {
        let stop = AtomicBool::new(false);
        for count in [1, 7, 128, 1023, 4096] {
            let notes = (0..count)
                .map(|i| {
                    sample(
                        (i / 3) as f32 / count as f32 * 7.9,
                        21 + (i * 13 % 88) as u8,
                        0.01 + (i * 29 % 220) as f32 / 100.,
                    )
                })
                .collect::<Vec<_>>();
            let expected = continuous_mode(&notes, 1, 1, &stop).unwrap();
            for workers in [2, 4] {
                let actual = continuous_mode(&notes, workers, workers, &stop).unwrap();
                assert_eq!(expected.len(), actual.len());
                assert!(
                    expected
                        .iter()
                        .zip(&actual)
                        .all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits))
                );
            }
        }
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(continuous_mode(&[sample(0., 60, 0.1)], 4, 4, &stop).is_err());
    }

    #[test]
    #[ignore = "isolated exact repair feature benchmark"]
    fn measured_parallel_repair_features() {
        use std::{hint::black_box, time::Instant};
        let stop = AtomicBool::new(false);
        let workers = parallel::worker_cap();
        for count in [128, 4096] {
            let notes = (0..count)
                .map(|i| {
                    sample(
                        i as f32 / count as f32 * 7.9,
                        21 + (i * 13 % 88) as u8,
                        0.01 + (i * 29 % 220) as f32 / 100.,
                    )
                })
                .collect::<Vec<_>>();
            let mut times = [Vec::new(), Vec::new()];
            for trial in 0..5 {
                let mut results = [Vec::new(), Vec::new()];
                for mode in if trial % 2 == 0 { [0, 1] } else { [1, 0] } {
                    let start = Instant::now();
                    let n = if mode == 0 { 1 } else { workers };
                    results[mode] = continuous_mode(black_box(&notes), n, n, &stop).unwrap();
                    times[mode].push(start.elapsed().as_nanos());
                }
                assert!(
                    results[0]
                        .iter()
                        .zip(&results[1])
                        .all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits))
                );
                black_box(results);
            }
            for values in &mut times {
                values.sort_unstable();
            }
            println!(
                "M1_REPAIR_POSTPROCESS notes={count} workers={workers} serial_ns={} candidate_ns={} exact=true",
                times[0][2], times[1][2]
            );
        }
    }

    #[test]
    fn context_and_beat_grid_match_torch_cpu_with_simultaneous_notes() {
        let stop = AtomicBool::new(false);
        let notes = [
            Input {
                source: 0,
                pitch: 60,
                velocity: 80,
                on: 0.1,
                off: 0.28,
            },
            Input {
                source: 1,
                pitch: 60,
                velocity: 96,
                on: 0.1,
                off: 0.4,
            },
            Input {
                source: 2,
                pitch: 60,
                velocity: 30,
                on: 0.3,
                off: 0.62,
            },
            Input {
                source: 3,
                pitch: 64,
                velocity: 127,
                on: 0.55,
                off: 0.9,
            },
        ];
        let loc = local(0., &notes, &stop).unwrap();
        let features = continuous(&loc, &stop).unwrap();
        let context_ref = [
            [
                0., -1.9459101, 1.6094381, -0.3364724, 1.0986123, 1.6094379, 1.6094379, 1.0986123,
            ],
            [
                0., -1.5260563, 1.6094381, 1.0986122, 1.0986123, 1.6094379, 1.6094379, 1.0986123,
            ],
            [
                1.6094381, 0.3364724, 5.3033047, -5.3033047, LN_2, 1.6094379, 1.6094379, 1.0986123,
            ],
            [
                5.3033047, 5.3033047, 5.3033047, -5.3033047, LN_2, 1.6094379, 1.6094379, 0.,
            ],
        ];
        let beat_ref = [
            [
                0.1053734, 0.9944327, 0.9549882, -1.5057584, 0.5877437, 0.8090472, 0.8090473,
                -1.3863069,
            ],
            [
                0.1053734, 0.9944327, 0.9549882, -1.5057584, 0.5877437, 0.8090472, 0.8090473,
                -1.3863069,
            ],
            [
                -0.4909975, 0.8711610, 0.9549882, -1.5057584, -0.5877753, 0.8090242, 0.8090473,
                -1.3863069,
            ],
            [
                0.2802515, 0.9599266, 0.9549882, -1.5057584, -0.5877119, 0.8090703, 0.8090473,
                -1.3863069,
            ],
        ];
        for (i, row) in features.iter().enumerate() {
            for (&a, &b) in row[74..82].iter().zip(&context_ref[i]) {
                assert!((f64::from(a) - b).abs() < 2e-5);
            }
            for (j, &b) in [0, 1, 12, 13, 14, 15, 26, 27].iter().zip(&beat_ref[i]) {
                assert!((f64::from(row[82 + *j]) - b).abs() < 2e-4);
            }
        }
        assert!(local(1., &notes, &stop).is_err());
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(continuous(&loc, &stop).is_err());
    }
}
