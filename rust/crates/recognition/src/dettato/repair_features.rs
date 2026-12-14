//! Note-level continuous features from Dettato 2.0.1 evidence/model.py.
//! KobiMusic 097b0bd, Apache-2.0. Repair windows contain only inst=0,
//! no padding tokens. Pairwise context uses bounded storage (not N*N).
use super::{
    INVALID, check,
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

fn context(notes: &[Local], i: usize) -> [f32; 8] {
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

#[derive(Clone, Copy)]
struct Beat {
    period: f32,
    phase: f32,
    strength: f32,
}

fn beats(notes: &[Local], stop: &AtomicBool) -> Result<[Beat; 2], String> {
    let periods = periods::<72>(0.18, 1.5);
    let mut r = [0.; 72];
    let mut phase = [0.; 72];
    for (i, &p) in periods.iter().enumerate() {
        check(stop)?;
        let (mut re, mut im) = (0., 0.);
        for n in notes {
            let (s, c) = (TAU * n.on / p).sin_cos();
            re += c;
            im += s;
        }
        r[i] = (re * re + im * im).sqrt() / notes.len() as f32;
        phase[i] = im.atan2(re);
    }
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
    check(stop)?;
    if notes.is_empty() || notes.len() > MAX_WINDOW_NOTES {
        return Err(INVALID.into());
    }
    let time = periods::<12>(0.01, 32.);
    let duration = periods::<12>(0.04, 40.);
    let beats = beats(notes, stop)?;
    let mut result = Vec::with_capacity(notes.len());
    for (i, n) in notes.iter().enumerate() {
        check(stop)?;
        let ld = n.dur.max(1e-4).ln();
        let mut row = [0.; CONT];
        fourier(n.on, &time, &mut row[..24]);
        fourier(ld, &duration, &mut row[24..48]);
        fourier(n.on + n.dur, &time, &mut row[48..72]);
        row[72] = (ld + 3.) / 3.;
        row[73] = n.dur.min(8.) / 2.;
        row[74..82].copy_from_slice(&context(notes, i));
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
        result.push(row);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::LN_2;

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
