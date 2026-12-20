//! Fixed, batch-one CPU evaluator for Spotify Basic Pitch 0.4.0, ICASSP 2022.
//! The only accepted graph is pinned in its entirety, before any offset is used.
//! No arbitrary ONNX program execution. Layouts below refer to the little-endian
//! TensorProto.raw_data fields of the exact file. New weights require a new plan.
//! Copyright 2022 Spotify AB, Apache-2.0. Adaptation: Rust evaluation with
//! collapsed layout changes, directly indexed harmonics and blocked convolution.
use super::{ROWS, WINDOW, check};
use pianino_midi::project_file::sha256;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::AtomicBool;

pub const BYTES: usize = 230_444;
pub const PIN: &str = "2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec";
const BAD: &str = "Нужна проверенная модель Basic Pitch ICASSP 2022 из версии 3.18.7";
const INVALID: &str = "Некорректный численный результат Basic Pitch";
const BINS: usize = 309;
const CQT: usize = 264;

/// The source model is a separate resource. Never load guessed alternatives.
pub struct Model {
    down: Vec<f32>,
    real: Vec<f32>,
    imag: Vec<f32>,
    scale: Vec<f32>,
    gain: f32,
    shift: f32,
    epsilon: f32,
    log10_e: f32,
    contour_in: Layer,
    contour_out: Layer,
    note_in: Layer,
    note_out: Layer,
    onset_in: Layer,
    onset_out: Layer,
}

pub(crate) struct Maps {
    pub notes: Vec<f32>,
    pub onsets: Vec<f32>,
}

impl Model {
    pub fn open(path: &Path) -> Result<Self, String> {
        let f = std::fs::File::open(path).map_err(|_| BAD)?;
        if !f
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() == BYTES as u64)
        {
            return Err(BAD.into());
        }
        let mut data = Vec::with_capacity(BYTES);
        f.take((BYTES + 1) as u64)
            .read_to_end(&mut data)
            .map_err(|_| BAD)?;
        Self::load(&data)
    }

    pub fn load(data: &[u8]) -> Result<Self, String> {
        if data.len() != BYTES
            || sha256(data)
                .iter()
                .map(|x| format!("{x:02x}"))
                .collect::<String>()
                != PIN
        {
            return Err(BAD.into());
        }
        let read = |offset: usize, count: usize| -> Vec<f32> {
            data[offset..offset + 4 * count]
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .collect()
        };
        let scalar = |offset| read(offset, 1)[0];
        let layer = |[cout, cin, h, w]: [usize; 4], weights, bias| Layer {
            cin,
            h,
            w,
            weights: read(weights, cout * cin * h * w),
            bias: read(bias, cout),
        };
        Ok(Self {
            down: read(94028, 256),
            real: read(192573, 36 * 256),
            imag: read(155636, 36 * 256),
            scale: read(85141, BINS),
            gain: scalar(87155),
            shift: scalar(87052),
            epsilon: scalar(84779),
            log10_e: scalar(84623),
            contour_in: layer([8, 8, 3, 39], 95091, 84455),
            contour_out: layer([1, 8, 5, 5], 125117, 86948),
            note_in: layer([32, 1, 7, 7], 87718, 86715),
            note_out: layer([1, 32, 7, 3], 151630, 86620),
            onset_in: layer([32, 8, 5, 5], 125993, 84002),
            onset_out: layer([1, 33, 3, 3], 154408, 86527),
        })
    }

    // Graph nodes 0..189. Each octave is evaluated before decimation.
    // Reflection for the complex filters, *zero* padding for downsampling.
    fn spectrum(&self, input: &[f32], cancel: &AtomicBool) -> Result<Vec<f32>, String> {
        debug_assert_eq!(input.len(), WINDOW);
        let mut bins = vec![0.0; ROWS * BINS];
        let mut signal = input.to_vec();
        for octave in 0..9 {
            check(cancel)?;
            let n = signal.len();
            let mut padded = vec![0.0; n + 256];
            padded[128..128 + n].copy_from_slice(&signal);
            for i in 0..128 {
                padded[127 - i] = signal[i + 1];
                padded[128 + n + i] = signal[n - 2 - i];
            }
            let stride = 256 >> octave;
            let base = (8 - octave) * 36;
            for t in 0..ROWS {
                let row = &padded[stride * t..stride * t + 256];
                for k in 15usize.saturating_sub(base)..36 {
                    let bin = base + k - 15;
                    let a = dot(row, &self.real[k * 256..][..256]) * self.scale[bin];
                    let b = dot(row, &self.imag[k * 256..][..256]) * self.scale[bin];
                    bins[t * BINS + bin] = (a * a + b * b).sqrt();
                }
            }
            if octave < 8 {
                padded[..128].fill(0.);
                padded[128 + n..].fill(0.);
                signal = (0..n / 2)
                    .map(|j| dot(&padded[j * 2 + 1..][..256], &self.down))
                    .collect();
            }
        }
        Ok(bins)
    }

    // Nodes 190..229. Normalize across the whole window before taking the
    // eight shifted harmonic views. A constant input uses the Where branch.
    fn harmonics(&self, mut bins: Vec<f32>) -> Result<Vec<f32>, String> {
        let mut low = f32::INFINITY;
        let mut high = f32::NEG_INFINITY;
        for x in &mut bins {
            *x = (*x * *x + self.epsilon).ln() * self.log10_e * 10.;
            if !x.is_finite() {
                return Err(INVALID.into());
            }
            low = low.min(*x);
            high = high.max(*x);
        }
        for v in &mut bins {
            let unit = if high > low {
                (*v - low) / (high - low)
            } else {
                0.0
            };
            *v = unit * self.gain + self.shift;
        }
        let mut planes = vec![0.; 8 * ROWS * CQT];
        for (i, offset) in [-36i32, 0, 36, 57, 72, 84, 93, 101].into_iter().enumerate() {
            let left = (-offset).max(0) as usize;
            let start = offset.max(0) as usize;
            let count = (BINS - start).min(CQT - left);
            for t in 0..ROWS {
                let at = (i * ROWS + t) * CQT + left;
                let src = t * BINS + start;
                planes[at..at + count].copy_from_slice(&bins[src..src + count]);
            }
        }
        Ok(planes)
    }

    pub(crate) fn window(&self, pcm: &[f32], cancel: &AtomicBool) -> Result<Maps, String> {
        let x = self.harmonics(self.spectrum(pcm, cancel)?)?;
        // Nodes 230..247. The onset head sees the post-sigmoid note map
        // followed by 32 features. The published output list is not sorted.
        let features = self.contour_in.run::<264, 1>(&x, cancel)?;
        let contour = self.contour_out.run::<264, 1>(&features, cancel)?;
        let hidden = self.note_in.run::<88, 3>(&contour, cancel)?;
        let notes = self.note_out.run::<88, 1>(&hidden, cancel)?;
        let mut combined = Vec::with_capacity(33 * 88 * ROWS);
        combined.extend_from_slice(&notes);
        combined.extend(self.onset_in.run::<88, 3>(&x, cancel)?);
        let onsets = self.onset_out.run::<88, 1>(&combined, cancel)?;
        if !notes.iter().chain(&onsets).all(|v| v.is_finite()) {
            return Err(INVALID.into());
        }
        Ok(Maps { notes, onsets })
    }
}

// Independent lanes allow the compiler to vectorize without fast-math.
#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0.0f32; 8];
    for (x, y) in a.chunks_exact(8).zip(b.chunks_exact(8)) {
        for k in 0..8 {
            lanes[k] += x[k] * y[k];
        }
    }
    lanes.into_iter().sum()
}

struct Layer {
    cin: usize,
    h: usize,
    w: usize,
    weights: Vec<f32>,
    bias: Vec<f32>,
}
impl Layer {
    // NCHW. Split every third frequency into contiguous runs once so that
    // each inner loop visits a full frequency row with unit stride.
    fn run<const WIDTH: usize, const STRIDE: usize>(
        &self,
        input: &[f32],
        cancel: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        let mut out = vec![0.0; self.bias.len() * WIDTH * ROWS];
        let padx = self.w.saturating_sub(STRIDE) / 2;
        let pitch = WIDTH + self.w.div_ceil(STRIDE);
        let span = pitch * ROWS;
        debug_assert_eq!(input.len(), self.cin * ROWS * WIDTH * STRIDE);
        let mut planes = vec![0.; self.cin * STRIDE * span];
        for (row, src) in input.chunks_exact(WIDTH * STRIDE).enumerate() {
            let channel = row / ROWS;
            for (x, &v) in src.iter().enumerate() {
                let p = x + padx;
                let dst =
                    (channel * STRIDE + p % STRIDE) * span + (row % ROWS) * pitch + p / STRIDE;
                planes[dst] = v;
            }
        }
        for (oc, dst) in out.chunks_exact_mut(ROWS * WIDTH).enumerate() {
            check(cancel)?;
            for (t, row) in dst.chunks_exact_mut(WIDTH).enumerate() {
                let mut acc = [0.0; WIDTH];
                let start = (self.h / 2).saturating_sub(t);
                let end = self.h.min(ROWS + self.h / 2 - t);
                for ch in 0..self.cin {
                    let base = (oc * self.cin + ch) * self.h;
                    for ky in start..end {
                        let y = t + ky - self.h / 2;
                        let coeff = (base + ky) * self.w;
                        for (kx, &gain) in self.weights[coeff..coeff + self.w].iter().enumerate() {
                            let at = (ch * STRIDE + kx % STRIDE) * span + y * pitch + kx / STRIDE;
                            let src = &planes[at..at + WIDTH];
                            for k in 0..WIDTH {
                                acc[k] += gain * src[k];
                            }
                        }
                    }
                }
                for (x, v) in row.iter_mut().zip(acc) {
                    let v = v + self.bias[oc];
                    *x = if self.bias.len() == 1 {
                        1.0 / (1.0 + (-v).exp())
                    } else {
                        v.max(0.)
                    };
                }
            }
        }
        Ok(out)
    }
}
