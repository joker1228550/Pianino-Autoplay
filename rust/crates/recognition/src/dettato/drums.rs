//! Dettato 2.0.1 drum ensemble output and peak decoding.
//! KobiMusic 097b0bd, Apache-2.0, drums/infer.py. The callback boundary
//! consumes actual model logits; no placeholder logits or fake router.
use super::{INVALID, Track, check, nn::sigmoid};
use pianino_midi::legacy::JsonReader;
use std::sync::atomic::AtomicBool;

pub const KEYS: usize = 61;
pub const TIMPANI: usize = 13;
const MAX_FRAMES: usize = 1250;
const FPS: f64 = 50.;
const MAX_EXPERTS: usize = 8;
pub const CONFIDENCE_MARGINS: [f32; 3] = [0.05, 0.10, 0.15];

#[derive(Clone, Copy, Debug)]
pub struct Config {
    kit: f32,
    orchestra: f32,
    timpani: f32,
    router: f32,
    experts: usize,
}

impl Config {
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 16384 {
            return Err(INVALID.into());
        }
        let mut r = JsonReader::new(std::str::from_utf8(bytes).map_err(|_| INVALID)?);
        let mut c = Self {
            kit: 0.,
            orchestra: 0.,
            timpani: 0.,
            router: 0.,
            experts: 0,
        };
        let exact_keys = |r: &mut JsonReader<'_>, start: usize, count: usize| {
            let mut i = 0;
            r.array(|r| {
                let v: usize = r.number()?.parse().map_err(|_| INVALID)?;
                if i >= count || v != start + i {
                    return Err(INVALID);
                }
                i += 1;
                Ok(())
            })?;
            if i != count {
                return Err(INVALID);
            }
            Ok(())
        };
        r.object(
            &[
                "model_type",
                "keys",
                "timpani_keys",
                "sample_rate",
                "thresholds",
                "orchestral",
            ],
            |r, key| {
                match key {
                    "model_type" => {
                        if r.string()?.as_ref() != "dettato-drums" {
                            return Err(INVALID);
                        }
                    }
                    "keys" => exact_keys(r, 27, KEYS)?,
                    "timpani_keys" => exact_keys(r, 41, TIMPANI)?,
                    "sample_rate" => {
                        if r.number()?.parse::<usize>().map_err(|_| INVALID)? != super::RATE {
                            return Err(INVALID);
                        }
                    }
                    "thresholds" => r.object(
                        &["drum_kit", "orchestral_drum", "timpani", "router"],
                        |r, key| {
                            let v = r.real()?;
                            if !(0.0..=1.).contains(&v) {
                                return Err(INVALID);
                            }
                            match key {
                                "drum_kit" => c.kit = v as f32,
                                "orchestral_drum" => c.orchestra = v as f32,
                                "timpani" => c.timpani = v as f32,
                                "router" => c.router = v as f32,
                                _ => return Err(INVALID),
                            }
                            Ok(())
                        },
                    )?,
                    "orchestral" => r.object(&["n_models"], |r, key| {
                        if key == "n_models" {
                            c.experts = r.number()?.parse().map_err(|_| INVALID)?;
                        } else {
                            r.skip(0)?;
                        }
                        Ok(())
                    })?,
                    _ => r.skip(0)?,
                }
                Ok(())
            },
        )?;
        r.finish()?;
        if !(1..=MAX_EXPERTS).contains(&c.experts) {
            return Err(INVALID.into());
        }
        Ok(c)
    }

    pub fn experts(&self) -> usize {
        self.experts
    }
}

pub struct KitLogits {
    pub onset: Vec<[f32; KEYS]>,
    pub velocity: Vec<[f32; KEYS]>,
}

pub struct ExpertLogits {
    pub base: Vec<[f32; KEYS]>,
    /// Corrected logits (base + delta), as returned by the expert.
    pub drum: Vec<[f32; KEYS]>,
    pub timpani: Vec<[f32; TIMPANI]>,
    pub velocity: Vec<[f32; KEYS]>,
    pub router: f32,
}

fn finite<const N: usize>(
    rows: &[[f32; N]],
    count: usize,
    stop: &AtomicBool,
) -> Result<(), String> {
    if rows.len() != count {
        return Err(INVALID.into());
    }
    for row in rows {
        check(stop)?;
        if !row.iter().all(|v| v.is_finite()) {
            return Err(INVALID.into());
        }
    }
    Ok(())
}

pub struct Ensemble {
    config: Config,
    kit: KitLogits,
    drum: Vec<[f32; KEYS]>,
    timpani: Vec<[f32; TIMPANI]>,
    velocity: Vec<[f32; KEYS]>,
    router: f64,
    count: usize,
    poisoned: bool,
}

impl Ensemble {
    /// Consumes kit logits; expert predictions can subsequently be
    /// supplied one by one and dropped, instead of retaining all graphs'
    /// full output arrays. All experts must cover the same frame count.
    pub fn new(config: Config, mut kit: KitLogits, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        let n = kit.onset.len();
        if !(1..=MAX_FRAMES).contains(&n) || !(1..=MAX_EXPERTS).contains(&config.experts) {
            return Err(INVALID.into());
        }
        finite(&kit.onset, n, stop)?;
        finite(&kit.velocity, n, stop)?;
        for row in kit.onset.iter_mut().chain(&mut kit.velocity) {
            check(stop)?;
            for x in row {
                *x = sigmoid(*x);
            }
        }
        Ok(Self {
            config,
            kit,
            drum: vec![[0.; KEYS]; n],
            timpani: vec![[0.; TIMPANI]; n],
            velocity: vec![[0.; KEYS]; n],
            router: 0.,
            count: 0,
            poisoned: false,
        })
    }

    pub fn add(&mut self, expert: ExpertLogits, stop: &AtomicBool) -> Result<(), String> {
        check(stop)?;
        let n = self.drum.len();
        if self.poisoned || self.count == self.config.experts || !expert.router.is_finite() {
            return Err(INVALID.into());
        }
        finite(&expert.base, n, stop)?;
        finite(&expert.drum, n, stop)?;
        finite(&expert.velocity, n, stop)?;
        finite(&expert.timpani, n, stop)?;
        // Prevalidate the upstream base + (corrected - base) operation
        // before mutating the accumulator, including f32 overflow.
        for (base, drum) in expert.base.iter().zip(&expert.drum) {
            check(stop)?;
            if !base
                .iter()
                .zip(drum)
                .all(|(&b, &d)| (b + (d - b)).is_finite())
            {
                return Err(INVALID.into());
            }
        }
        // Cancellation after the first write invalidates this accumulator,
        // even if an external caller later clears its cancellation flag.
        self.poisoned = true;
        for (dst, (base, drum)) in self
            .drum
            .iter_mut()
            .zip(expert.base.into_iter().zip(expert.drum))
        {
            check(stop)?;
            for ((v, b), d) in dst.iter_mut().zip(base).zip(drum) {
                *v += sigmoid(b + (d - b));
            }
        }
        for (dst, row) in self.timpani.iter_mut().zip(expert.timpani) {
            check(stop)?;
            for (v, x) in dst.iter_mut().zip(row) {
                *v += sigmoid(x);
            }
        }
        for (dst, row) in self.velocity.iter_mut().zip(expert.velocity) {
            check(stop)?;
            for (v, x) in dst.iter_mut().zip(row) {
                *v += sigmoid(x);
            }
        }
        self.router += f64::from(sigmoid(expert.router));
        self.count += 1;
        check(stop)?;
        self.poisoned = false;
        Ok(())
    }

    pub fn finish(self, stop: &AtomicBool) -> Result<Decoded, String> {
        self.finish_mode(false, stop)
    }

    pub(super) fn finish_studied(self, stop: &AtomicBool) -> Result<Decoded, String> {
        self.finish_mode(true, stop)
    }

    fn finish_mode(mut self, study: bool, stop: &AtomicBool) -> Result<Decoded, String> {
        check(stop)?;
        if self.poisoned || self.count != self.config.experts {
            return Err(INVALID.into());
        }
        let count = self.count as f32;
        for row in self.drum.iter_mut().chain(&mut self.velocity) {
            check(stop)?;
            for x in row {
                *x /= count;
            }
        }
        for row in &mut self.timpani {
            check(stop)?;
            for x in row {
                *x /= count;
            }
        }
        let router = self.router / self.count as f64;
        let which = if router < f64::from(self.config.router) {
            ModelKind::Kit
        } else {
            ModelKind::Orchestral
        };
        let mut filtered: [Vec<[f64; 4]>; 3] = std::array::from_fn(|_| Vec::new());
        let hits = self.decode_branch(which, study.then_some(&mut filtered), stop)?;
        let branches = if study {
            let other = match which {
                ModelKind::Kit => ModelKind::Orchestral,
                ModelKind::Orchestral => ModelKind::Kit,
            };
            let alternate = self.decode_branch(other, None, stop)?;
            if hits.len() > 4096 || alternate.len() > 4096 {
                return Err("Диагностика ударных: превышен лимит событий".into());
            }
            let (kit, orchestral) = match which {
                ModelKind::Kit => (hits.clone(), alternate),
                ModelKind::Orchestral => (alternate, hits.clone()),
            };
            Some(BranchStudy {
                selected: which,
                kit,
                orchestral,
                filtered,
            })
        } else {
            None
        };
        check(stop)?;
        Ok(Decoded {
            router,
            which,
            track: (!hits.is_empty()).then_some(Track {
                program: 0,
                drum: true,
                name: Some("Drums".into()),
                notes: hits,
            }),
            branches,
        })
    }

    // Same frozen probabilities and thresholds, only peak decoding is
    // repeated in explicit diagnostics. No extra model inference.
    fn decode_branch(
        &self,
        which: ModelKind,
        mut filtered: Option<&mut [Vec<[f64; 4]>; 3]>,
        stop: &AtomicBool,
    ) -> Result<Vec<[f64; 4]>, String> {
        let (onset, velocity, threshold) = match which {
            ModelKind::Kit => (&self.kit.onset, &self.kit.velocity, self.config.kit),
            ModelKind::Orchestral => (&self.drum, &self.velocity, self.config.orchestra),
        };
        let mut hits = Vec::new();
        let mut seen: [Vec<usize>; KEYS] = std::array::from_fn(|_| Vec::new());
        for (frame, lane) in peaks(onset, threshold, stop)? {
            seen[lane].push(frame);
            let row = hit(frame, lane + 27, velocity[frame][lane]);
            if let Some(candidates) = filtered.as_deref_mut() {
                retain_peak(candidates, row, onset[frame][lane], threshold);
            }
            hits.push(row);
        }
        if which == ModelKind::Orchestral {
            for (frame, lane) in peaks(&self.timpani, self.config.timpani, stop)? {
                check(stop)?;
                let drum = &seen[lane + 41 - 27];
                let i = drum.partition_point(|&v| v < frame);
                // 40 ms is exactly two 50 Hz frames. Integer distance
                // avoids binary floating-point disagreement at the edge.
                if drum.get(i).is_some_and(|&t| t.abs_diff(frame) <= 2)
                    || i.checked_sub(1)
                        .and_then(|i| drum.get(i))
                        .is_some_and(|&t| t.abs_diff(frame) <= 2)
                {
                    continue;
                }
                let row = hit(frame, lane + 41, self.timpani[frame][lane].clamp(0.3, 1.));
                if let Some(candidates) = filtered.as_deref_mut() {
                    retain_peak(
                        candidates,
                        row,
                        self.timpani[frame][lane],
                        self.config.timpani,
                    );
                }
                hits.push(row);
            }
        }
        hits.sort_by(|a, b| a[0].total_cmp(&b[0]));
        if let Some(candidates) = filtered {
            for rows in candidates {
                rows.sort_by(|a, b| a[0].total_cmp(&b[0]));
            }
        }
        check(stop)?;
        Ok(hits)
    }
}

// A diagnostic confidence sweep can only remove already accepted peaks.
// Never re-run NMS or replace a suppressed hit with a new attack.
fn retain_peak(
    candidates: &mut [Vec<[f64; 4]>; 3],
    row: [f64; 4],
    probability: f32,
    threshold: f32,
) {
    for (out, margin) in candidates.iter_mut().zip(CONFIDENCE_MARGINS) {
        if probability - threshold >= margin {
            out.push(row);
        }
    }
}

fn hit(frame: usize, key: usize, velocity: f32) -> [f64; 4] {
    let on = frame as f64 / FPS;
    let round4 = |x: f64| (x * 10000.).round_ties_even() / 10000.;
    let v = (f64::from(velocity.clamp(0.05, 1.)) * 1000.).round_ties_even() / 1000.;
    [
        round4(on),
        round4(on + 0.1),
        key as f64,
        (v * 127.).round_ties_even().clamp(1., 127.),
    ]
}

fn peaks<const N: usize>(
    prob: &[[f32; N]],
    threshold: f32,
    stop: &AtomicBool,
) -> Result<Vec<(usize, usize)>, String> {
    check(stop)?;
    if prob.is_empty() || prob.len() > MAX_FRAMES || !(0.0..=1.).contains(&threshold) {
        return Err(INVALID.into());
    }
    let mut out = Vec::new();
    let mut last = [None::<usize>; N];
    for (t, row) in prob.iter().enumerate() {
        check(stop)?;
        let left = &prob[t.saturating_sub(1)];
        let right = &prob[(t + 1).min(prob.len() - 1)];
        for (lane, &p) in row.iter().enumerate() {
            if !(0.0..=1.).contains(&p) {
                return Err(INVALID.into());
            }
            if p >= threshold
                && p >= left[lane]
                && p >= right[lane]
                && last[lane].is_none_or(|v| t - v >= 3)
            {
                out.push((t, lane));
                last[lane] = Some(t);
            }
        }
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelKind {
    Kit,
    Orchestral,
}

pub struct BranchStudy {
    pub selected: ModelKind,
    pub kit: Vec<[f64; 4]>,
    pub orchestral: Vec<[f64; 4]>,
    pub filtered: [Vec<[f64; 4]>; 3],
}

pub struct Decoded {
    pub router: f64,
    pub which: ModelKind,
    pub track: Option<Track>,
    pub branches: Option<BranchStudy>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn config() -> Config {
        let keys: Vec<_> = (27..88).collect();
        let timpani: Vec<_> = (41..54).collect();
        Config::from_json(format!(r#"{{"model_type":"dettato-drums","keys":{keys:?},"timpani_keys":{timpani:?},"sample_rate":44100,"thresholds":{{"drum_kit":0.5,"orchestral_drum":0.5,"timpani":0.5,"router":0.5}},"orchestral":{{"n_models":2}}}}"#).as_bytes()).unwrap()
    }

    fn kit() -> KitLogits {
        let mut onset = vec![[-8.; KEYS]; 12];
        onset[0][0] = 2.;
        onset[1][0] = 2.;
        onset[3][0] = 1.;
        onset[11][60] = 2.;
        KitLogits {
            onset,
            velocity: vec![[0.; KEYS]; 12],
        }
    }

    fn expert(router: f32) -> ExpertLogits {
        let mut drum = vec![[-8.; KEYS]; 12];
        drum[2][41 - 27] = 4.;
        let mut timpani = vec![[-8.; TIMPANI]; 12];
        timpani[4][0] = 4.; // 40 ms from key 41 hit: suppressed
        timpani[7][0] = 4.; // separate hit
        timpani[1][12] = 4.;
        ExpertLogits {
            base: vec![[-1.; KEYS]; 12],
            drum,
            timpani,
            velocity: vec![[0.; KEYS]; 12],
            router,
        }
    }

    #[test]
    fn router_kit_orchestra_peaks_velocity_and_midi() {
        let stop = AtomicBool::new(false);
        let mut e = Ensemble::new(config(), kit(), &stop).unwrap();
        e.add(expert(-2.), &stop).unwrap();
        e.add(expert(-2.), &stop).unwrap();
        let result = e.finish(&stop).unwrap();
        assert_eq!(result.which, ModelKind::Kit);
        let track = result.track.unwrap();
        assert_eq!(
            track.notes,
            [
                [0., 0.1, 27., 64.],
                [0.06, 0.16, 27., 64.],
                [0.22, 0.32, 87., 64.]
            ]
        );
        let mut e = Ensemble::new(config(), kit(), &stop).unwrap();
        e.add(expert(0.), &stop).unwrap();
        e.add(expert(0.), &stop).unwrap();
        let result = e.finish(&stop).unwrap();
        assert_eq!(result.router, 0.5);
        assert_eq!(result.which, ModelKind::Orchestral);
        let track = result.track.unwrap();
        assert_eq!(
            track.notes,
            [
                [0.02, 0.12, 53., 125.],
                [0.04, 0.14, 41., 64.],
                [0.14, 0.24, 41., 125.]
            ]
        );
        assert!(track.drum);
        let mut tracks = Some(vec![track]);
        let midi =
            crate::dettato::stitch(crate::dettato::RATE, &stop, |_| Ok(tracks.take().unwrap()))
                .unwrap()
                .midi()
                .unwrap()
                .unwrap();
        assert_eq!(&midi.transcription[..4], b"MThd");
        assert!(midi.channel_masks.iter().any(|&m| m & (1 << 9) != 0));
    }

    #[test]
    fn diagnostic_branches_reuse_logits_and_keep_selected_output_exact() {
        let stop = AtomicBool::new(false);
        for logit in [-2., 0., 2.] {
            let make = || {
                let mut ensemble = Ensemble::new(config(), kit(), &stop).unwrap();
                ensemble.add(expert(logit), &stop).unwrap();
                ensemble.add(expert(logit), &stop).unwrap();
                ensemble
            };
            let ordinary = make().finish(&stop).unwrap();
            assert!(ordinary.branches.is_none());
            let studied = make().finish_studied(&stop).unwrap();
            assert_eq!(ordinary.which, studied.which);
            assert_eq!(ordinary.router.to_bits(), studied.router.to_bits());
            let selected = ordinary.track.unwrap().notes;
            assert_eq!(studied.track.unwrap().notes, selected);
            let branches = studied.branches.unwrap();
            assert_eq!(branches.selected, ordinary.which);
            assert_eq!(
                branches.kit,
                [
                    [0., 0.1, 27., 64.],
                    [0.06, 0.16, 27., 64.],
                    [0.22, 0.32, 87., 64.]
                ]
            );
            assert_eq!(
                branches.orchestral,
                [
                    [0.02, 0.12, 53., 125.],
                    [0.04, 0.14, 41., 64.],
                    [0.14, 0.24, 41., 125.]
                ]
            );
            assert_eq!(
                selected,
                if branches.selected == ModelKind::Kit {
                    branches.kit
                } else {
                    branches.orchestral
                }
            );
        }
    }

    #[test]
    fn confidence_sweep_is_nested_and_never_adds_or_moves_a_hit() {
        let stop = AtomicBool::new(false);
        let mut input = kit();
        input.onset[6][1] = 0.2; // passes .5, but not .55
        input.onset[8][2] = 0.4; // passes .55, but not .60
        input.onset[10][3] = 0.8; // passes .65
        let mut ensemble = Ensemble::new(config(), input, &stop).unwrap();
        ensemble.add(expert(-2.), &stop).unwrap();
        ensemble.add(expert(-2.), &stop).unwrap();
        let result = ensemble.finish_studied(&stop).unwrap();
        let baseline = result.track.unwrap().notes;
        let study = result.branches.unwrap();
        assert!(baseline.iter().any(|n| n[2] == 28.));
        assert!(!study.filtered[0].iter().any(|n| n[2] == 28.));
        assert!(study.filtered[0].iter().any(|n| n[2] == 29.));
        assert!(!study.filtered[1].iter().any(|n| n[2] == 29.));
        assert!(study.filtered[2].iter().any(|n| n[2] == 30.));
        assert!(study.filtered[0].iter().all(|n| baseline.contains(n)));
        assert!(
            study.filtered[1]
                .iter()
                .all(|n| study.filtered[0].contains(n))
        );
        assert!(
            study.filtered[2]
                .iter()
                .all(|n| study.filtered[1].contains(n))
        );
    }

    #[test]
    fn missing_expert_and_invalid_input_are_refused() {
        let stop = AtomicBool::new(false);
        assert_eq!(config().experts(), 2);
        assert!(Config::from_json(br#"{}"#).is_err());
        let mut e = Ensemble::new(config(), kit(), &stop).unwrap();
        let mut bad = expert(0.);
        bad.timpani.pop();
        assert!(e.add(bad, &stop).is_err());
        e.add(expert(0.), &stop).unwrap();
        assert!(e.finish(&stop).is_err());
        stop.store(true, Ordering::Release);
        assert!(Ensemble::new(config(), kit(), &stop).is_err());
    }
}
