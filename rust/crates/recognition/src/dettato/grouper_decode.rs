//! Whole-fragment instrument grouping, following Dettato 2.0.1
//! grouper/decode.py and core.py (KobiMusic 097b0bd, Apache-2.0).
//! Tracklets, overlap matching, weighted global merge, refinement,
//! small-track absorption, learned names, inverse tuning and tracks.
//! Original trained-weight and real-song parity remain separate gates.
use super::{
    INVALID, Track, check,
    grouper::Row,
    grouper_cluster::{compact, grouping_optimized, linkage, overlap},
    grouper_model::Model,
    grouper_predictions::{
        SongPredictions, WindowPrediction, blend_track_log, label_track, posterior_top_two, select,
        track_components, track_log,
    },
    half::unpack,
    instrument_study::{self, TrackObservation},
    instruments::{COUNT, TABLE},
};
use pianino_midi::legacy::JsonReader;
use std::sync::atomic::AtomicBool;

#[cfg(feature = "frontend-research")]
pub mod route_study;

const MAX_NOTES: usize = 200_000;
const MAX_WINDOW: usize = 4096;
const GLOBAL_CAP: usize = 600;
const CENTRE_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    tau: f64,
    tau2: f64,
    lam: f64,
    min_notes: usize,
    protect_distinct: bool,
    refine: usize,
    alpha: f64,
    expected_credit: bool,
    merge: bool,
    absorb: f64,
    absorb_fraction: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            tau: 0.1,
            tau2: 0.4,
            lam: 0.5,
            min_notes: 30,
            protect_distinct: false,
            refine: 2,
            alpha: 0.5,
            expected_credit: true,
            merge: true,
            absorb: 0.3,
            absorb_fraction: 0.25,
        }
    }
}

impl Config {
    pub(super) fn scope_receipt(self) -> String {
        format!(
            r#"{{"tau":{},"tau2":{},"lam":{},"min_notes":{},"refine":{},"alpha":{},"ec":{},"merge":{},"absorb":{},"absorb_frac":{},"protect_distinct":{}}}"#,
            self.tau,
            self.tau2,
            self.lam,
            self.min_notes,
            self.refine,
            self.alpha,
            self.expected_credit,
            self.merge,
            self.absorb,
            self.absorb_fraction,
            self.protect_distinct
        )
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 16384 {
            return Err(INVALID.into());
        }
        let mut r = JsonReader::new(std::str::from_utf8(bytes).map_err(|_| INVALID)?);
        let mut c = Self::default();
        r.object(&["decode"], |r, key| {
            if key != "decode" {
                return r.skip(0);
            }
            r.object(&[], |r, key| {
                match key {
                    "tau" => c.tau = r.real()?,
                    "tau2" => c.tau2 = r.real()?,
                    "lam" => c.lam = r.real()?,
                    "min_notes" => c.min_notes = r.number()?.parse().map_err(|_| INVALID)?,
                    "refine" => c.refine = r.number()?.parse().map_err(|_| INVALID)?,
                    "alpha" => c.alpha = r.real()?,
                    "ec" => c.expected_credit = r.boolean()?,
                    "merge" => c.merge = r.boolean()?,
                    "absorb" => c.absorb = r.real()?,
                    "absorb_frac" => c.absorb_fraction = r.real()?,
                    _ => return Err(INVALID),
                }
                Ok(())
            })
        })?;
        r.finish()?;
        c.validate()?;
        Ok(c)
    }

    pub(super) fn expected_credit(self) -> bool {
        self.expected_credit
    }

    fn validate(self) -> Result<(), String> {
        if !(0.0..=10.).contains(&self.tau)
            || !(0.0..=10.).contains(&self.tau2)
            || !(0.0..=4.).contains(&self.lam)
            || !(1..=MAX_NOTES).contains(&self.min_notes)
            || self.refine > 16
            || !(0.0..=1.).contains(&self.alpha)
            || !(0.0..=2.).contains(&self.absorb)
            || !(0.0..=1.).contains(&self.absorb_fraction)
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
}

fn norm(x: &[f64]) -> f64 {
    x.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-9)
}

fn unit(x: &mut [f64]) {
    let norm = norm(x);
    for v in x {
        *v /= norm;
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(&a, &b)| a * b).sum()
}

fn dot32(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(&a, &b)| a * b).sum()
}

fn window_clusters(
    w: &WindowPrediction,
    e: usize,
    cfg: Config,
    stop: &AtomicBool,
) -> Result<Vec<usize>, String> {
    let n = w.rows.len();
    if !(1..=MAX_WINDOW).contains(&n)
        || w.probabilities.len() != n * COUNT
        || w.embeddings.len() != n * e
    {
        return Err(INVALID.into());
    }
    let embeddings: Vec<_> = w.embeddings.iter().map(|&v| unpack(v)).collect();
    let mut probs: Vec<_> = w.probabilities.iter().map(|&v| unpack(v)).collect();
    if !embeddings.iter().all(|v| v.is_finite()) || !probs.iter().all(|v| (0.0..=1.).contains(v)) {
        return Err(INVALID.into());
    }
    for row in probs.chunks_exact_mut(COUNT) {
        check(stop)?;
        let norm = dot32(row, row).sqrt().max(1e-9);
        for v in row {
            *v /= norm;
        }
    }
    // Upstream computes this distance in F32 on FP16 observations;
    // scipy's subsequent average-linkage arithmetic is F64.
    linkage(vec![1; n], cfg.tau, stop, |i, j| {
        let de = 1.
            - dot32(
                &embeddings[i * e..(i + 1) * e],
                &embeddings[j * e..(j + 1) * e],
            );
        let dp = 1.
            - dot32(
                &probs[i * COUNT..(i + 1) * COUNT],
                &probs[j * COUNT..(j + 1) * COUNT],
            );
        f64::from((de + cfg.lam as f32 * dp).max(0.))
    })
}

fn chain(
    rows: &[Row],
    pred: &SongPredictions,
    cfg: Config,
    window_seconds: Option<&[f64]>,
    stop: &AtomicBool,
) -> Result<Vec<usize>, String> {
    let (_, e) = pred.dimensions();
    let n = rows.len();
    let mut track = vec![None; n];
    let mut owner = vec![None; n];
    let mut best = vec![-1f64; n];
    let mut count = 0usize;
    if window_seconds.is_some_and(|values| {
        values.len() != pred.windows.len() || values.iter().any(|v| !(0.9..=24. * 1.1).contains(v))
    }) {
        return Err(INVALID.into());
    }
    let mut windows: Vec<_> = pred.windows.iter().enumerate().collect();
    if !windows.iter().all(|(_, w)| w.origin.is_finite()) {
        return Err(INVALID.into());
    }
    windows.sort_by(|a, b| a.1.origin.total_cmp(&b.1.origin));
    for (index, w) in windows {
        let seconds = window_seconds.map_or(pred.window_seconds, |values| values[index]);
        check(stop)?;
        if w.rows.start >= w.rows.end || w.rows.end > n {
            return Err(INVALID.into());
        }
        let local = window_clusters(w, e, cfg, stop)?;
        #[cfg(feature = "frontend-research")]
        route_study::window(w, &local)?;
        let local_count = local.iter().max().copied().ok_or(INVALID)? + 1;
        let mut global = overlap(local_count, &local, &owner[w.rows.clone()], stop)?;
        for value in &mut global {
            if value.is_none() {
                *value = Some(count);
                count = count.checked_add(1).ok_or(INVALID)?;
            }
        }
        for (i, a) in w.rows.clone().zip(local) {
            let g = global[a];
            owner[i] = g;
            let weight = (1.
                - ((f64::from(rows[i].meta[0]) - w.origin) / seconds - 0.5).abs() * 2.)
                .clamp(0.05, 1.);
            if weight > best[i] {
                best[i] = weight;
                track[i] = g;
            }
        }
    }
    let mut labels = track
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or("Grouper: отсутствует окно для ноты")?;
    compact(&mut labels);
    Ok(labels)
}

#[derive(Default)]
struct Centres {
    sizes: Vec<usize>,
    emb: Vec<f64>,
    prob: Vec<f64>,
    e: usize,
}

impl Centres {
    fn new(
        pred: &SongPredictions,
        labels: &[usize],
        normalize_prob: bool,
        normalize_emb: bool,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        let mut c = Self::default();
        c.rebuild(pred, labels, normalize_prob, normalize_emb, stop)?;
        Ok(c)
    }

    /// Reuse only allocation capacity. Every accumulator is reset to
    /// positive zero; note order, F64 summation and division are unchanged.
    fn rebuild(
        &mut self,
        pred: &SongPredictions,
        labels: &[usize],
        normalize_prob: bool,
        normalize_emb: bool,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        let (_, e) = pred.dimensions();
        let count = labels.iter().max().map_or(0, |v| v + 1);
        if !(1..=128).contains(&e)
            || count
                .checked_mul((e + COUNT) * 8 + 8)
                .is_none_or(|n| n > CENTRE_BYTES)
        {
            return Err("Превышен лимит центров дорожек Grouper".into());
        }
        self.sizes.clear();
        self.sizes.resize(count, 0);
        self.emb.clear();
        self.emb.resize(count * e, 0.);
        self.prob.clear();
        self.prob.resize(count * COUNT, 0.);
        self.e = e;
        let mut ev = [0.; 128];
        let ev = &mut ev[..e];
        for (i, &label) in labels.iter().enumerate() {
            check(stop)?;
            self.sizes[label] += 1;
            for (a, &b) in ev.iter_mut().zip(pred.embedding(i).ok_or(INVALID)?) {
                *a = f64::from(b);
            }
            if normalize_emb {
                unit(ev);
            }
            let mut pv = pred.probabilities[i].map(f64::from);
            if normalize_prob {
                unit(&mut pv);
            }
            for (a, &b) in self.emb[label * e..(label + 1) * e]
                .iter_mut()
                .zip(ev.iter())
            {
                *a += b;
            }
            for (a, b) in self.prob[label * COUNT..(label + 1) * COUNT]
                .iter_mut()
                .zip(pv)
            {
                *a += b;
            }
        }
        for (label, &size) in self.sizes.iter().enumerate() {
            check(stop)?;
            if size != 0 {
                for v in &mut self.emb[label * e..(label + 1) * e] {
                    *v /= size as f64;
                }
                for v in &mut self.prob[label * COUNT..(label + 1) * COUNT] {
                    *v /= size as f64;
                }
            }
        }
        Ok(())
    }

    fn e(&self, i: usize) -> &[f64] {
        &self.emb[i * self.e..(i + 1) * self.e]
    }

    fn p(&self, i: usize) -> &[f64] {
        &self.prob[i * COUNT..(i + 1) * COUNT]
    }

    fn normalize(&mut self) {
        for row in self.emb.chunks_exact_mut(self.e) {
            unit(row);
        }
        for row in self.prob.chunks_exact_mut(COUNT) {
            unit(row);
        }
    }
}

fn largest_tracklets(sizes: &[usize], candidate: bool) -> Vec<usize> {
    let mut selected: Vec<_> = (0..sizes.len()).collect();
    let order = |&a: &usize, &b: &usize| sizes[b].cmp(&sizes[a]).then(a.cmp(&b));
    if candidate && selected.len() > GLOBAL_CAP {
        selected.select_nth_unstable_by(GLOBAL_CAP, order);
    } else {
        selected.sort_by(order);
    }
    selected.truncate(GLOBAL_CAP);
    selected.sort_unstable();
    selected
}

fn global_merge(
    pred: &SongPredictions,
    labels: &mut [usize],
    cfg: Config,
    stop: &AtomicBool,
) -> Result<(), String> {
    let centres = Centres::new(pred, labels, true, false, stop)?;
    // Match reference's cap: only the largest 600 tracklets merge
    // freely. The remaining ones are retained for the refinement step.
    let selected = largest_tracklets(&centres.sizes, grouping_optimized());
    let weights = selected.iter().map(|&i| centres.sizes[i]).collect();
    let lab = linkage(weights, cfg.tau2, stop, |i, j| {
        let (i, j) = (selected[i], selected[j]);
        1. - dot(centres.e(i), centres.e(j)) + cfg.lam * (1. - dot(centres.p(i), centres.p(j)))
    })?;
    let mut map: Vec<_> = (0..centres.sizes.len()).collect();
    let mut representative = vec![usize::MAX; selected.len()];
    for (&id, &l) in selected.iter().zip(&lab) {
        representative[l] = representative[l].min(id);
    }
    for (&id, &l) in selected.iter().zip(&lab) {
        map[id] = representative[l];
    }
    for l in labels.iter_mut() {
        *l = map[*l];
    }
    compact(labels);
    Ok(())
}

fn best_of(ids: &[usize], mut score: impl FnMut(usize) -> f64) -> usize {
    let mut best = ids[0];
    let mut high = score(best);
    for &id in &ids[1..] {
        let s = score(id);
        if s > high {
            best = id;
            high = s;
        }
    }
    best
}

// Diagnostic only: a small group may seed refinement if its learned
// note posterior is strong and different from every already kept seed.
// These uncalibrated scores are not proof of an instrument's identity.
fn refinement_seeds(centres: &Centres, cfg: Config, fallback: bool) -> Vec<usize> {
    let mut seeds: Vec<_> = centres
        .sizes
        .iter()
        .enumerate()
        .filter_map(|(i, &s)| (s >= cfg.min_notes).then_some(i))
        .collect();
    if seeds.is_empty() && (fallback || cfg.protect_distinct) {
        let all: Vec<_> = (0..centres.sizes.len()).collect();
        seeds.push(best_of(&all, |i| centres.sizes[i] as f64));
    }
    if !cfg.protect_distinct {
        return seeds;
    }
    let top = |i: usize| {
        let p = centres.p(i);
        let mut first = 0;
        for j in 1..COUNT {
            if p[j] > p[first] {
                first = j;
            }
        }
        let second = p
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != first)
            .map(|(_, &v)| v)
            .fold(0., f64::max);
        (first, p[first], p[first] - second)
    };
    let mut used = [false; COUNT];
    for &i in &seeds {
        used[top(i).0] = true;
    }
    let mut candidates: Vec<_> = (0..centres.sizes.len())
        .filter(|&i| centres.sizes[i] >= 8 && centres.sizes[i] < cfg.min_notes)
        .collect();
    candidates.sort_by(|&a, &b| centres.sizes[b].cmp(&centres.sizes[a]).then(a.cmp(&b)));
    for i in candidates {
        let (label, mass, margin) = top(i);
        if !used[label] && mass >= 0.8 && margin >= 0.4 {
            seeds.push(i);
            used[label] = true;
        }
    }
    seeds.sort_unstable();
    seeds
}

fn refine(
    pred: &SongPredictions,
    labels: &mut [usize],
    cfg: Config,
    stop: &AtomicBool,
) -> Result<(), String> {
    super::network::timed("grouper_refine_exact", || {
        refine_mode(pred, labels, cfg, stop, grouping_optimized()).map(|_| ())
    })
}

fn refresh_centres(
    centres: &mut Centres,
    pred: &SongPredictions,
    labels: &[usize],
    normalize_emb: bool,
    stop: &AtomicBool,
    candidate: bool,
) -> Result<(), String> {
    if candidate {
        centres.rebuild(pred, labels, false, normalize_emb, stop)
    } else {
        *centres = Centres::new(pred, labels, false, normalize_emb, stop)?;
        Ok(())
    }
}

fn refine_mode(
    pred: &SongPredictions,
    labels: &mut [usize],
    cfg: Config,
    stop: &AtomicBool,
    candidate: bool,
) -> Result<usize, String> {
    let (_, e) = pred.dimensions();
    let mut ev = vec![0.; e];
    let mut centres = Centres::default();
    let mut norms = Vec::<f64>::new();
    let mut rounds = 0;
    for _ in 0..cfg.refine {
        check(stop)?;
        refresh_centres(&mut centres, pred, labels, false, stop, candidate)?;
        let big = refinement_seeds(&centres, cfg, false);
        if big.len() < 2 {
            break;
        }
        centres.normalize();
        if candidate && norms.is_empty() {
            norms.try_reserve_exact(labels.len()).map_err(|_| INVALID)?;
        }
        let mut changed = false;
        for (i, label) in labels.iter_mut().enumerate() {
            check(stop)?;
            for (a, &b) in ev.iter_mut().zip(pred.embedding(i).ok_or(INVALID)?) {
                *a = f64::from(b);
            }
            let mut pv = pred.probabilities[i].map(f64::from);
            if candidate {
                // The immutable per-note posterior is the same in every
                // refinement round. Cache only its exact F64 denominator,
                // not rounded values or a reciprocal multiplication.
                let divisor = match norms.get(i) {
                    Some(&value) => value,
                    None => {
                        let value = norm(&pv);
                        norms.push(value);
                        value
                    }
                };
                for v in &mut pv {
                    *v /= divisor;
                }
            } else {
                unit(&mut pv);
            }
            let next = best_of(&big, |j| {
                dot(&ev, centres.e(j)) + cfg.lam * dot(&pv, centres.p(j))
            });
            changed |= *label != next;
            *label = next;
        }
        let count = compact(labels);
        rounds += 1;
        // Exact fixed point only: same labels and already compact IDs
        // imply identical centres, seed order and scores next round.
        // Never use convergence tolerances or drop the final small-group pass.
        if candidate && !changed && count == centres.sizes.len() {
            break;
        }
    }
    drop(norms);
    refresh_centres(&mut centres, pred, labels, false, stop, candidate)?;
    let big = refinement_seeds(&centres, cfg, true);
    centres.normalize();
    let mut map: Vec<_> = (0..centres.sizes.len()).collect();
    for (i, target) in map.iter_mut().enumerate() {
        check(stop)?;
        let kept = if candidate {
            big.binary_search(&i).is_ok()
        } else {
            big.contains(&i)
        };
        if centres.sizes[i] < cfg.min_notes && !kept {
            *target = best_of(&big, |j| dot(centres.p(i), centres.p(j)));
        }
    }
    for label in labels.iter_mut() {
        *label = map[*label];
    }
    compact(labels);
    check(stop)?;
    Ok(rounds)
}

fn absorb(
    pred: &SongPredictions,
    labels: &mut [usize],
    cfg: Config,
    stop: &AtomicBool,
) -> Result<(), String> {
    if cfg.absorb <= 0. || cfg.absorb_fraction <= 0. {
        return Ok(());
    }
    let (_, e) = pred.dimensions();
    let mut ev = vec![0.; e];
    let mut centres = Centres::default();
    let candidate = grouping_optimized();
    loop {
        check(stop)?;
        refresh_centres(&mut centres, pred, labels, true, stop, candidate)?;
        if centres.sizes.len() < 2 {
            break;
        }
        let mut order: Vec<_> = (0..centres.sizes.len()).collect();
        order.sort_by_key(|&i| (centres.sizes[i], i));
        let mut target = None;
        for i in order {
            check(stop)?;
            let share = centres.sizes[i] as f64 / labels.len() as f64;
            if share >= cfg.absorb_fraction {
                break;
            }
            let limit = cfg.absorb * (1. - share / cfg.absorb_fraction);
            let eligible = |&j: &usize| centres.sizes[j] > centres.sizes[i];
            if candidate {
                if (0..centres.sizes.len())
                    .filter(eligible)
                    .any(|j| 1. - dot(centres.e(i), centres.e(j)) < limit)
                {
                    target = Some((i, (0..centres.sizes.len()).filter(eligible).collect()));
                    break;
                }
            } else {
                let larger: Vec<_> = (0..centres.sizes.len()).filter(eligible).collect();
                if larger
                    .iter()
                    .any(|&j| 1. - dot(centres.e(i), centres.e(j)) < limit)
                {
                    target = Some((i, larger));
                    break;
                }
            }
        }
        let Some((small, larger)) = target else { break };
        centres.normalize();
        for (i, label) in labels.iter_mut().enumerate() {
            check(stop)?;
            if *label == small {
                for (a, &b) in ev.iter_mut().zip(pred.embedding(i).ok_or(INVALID)?) {
                    *a = f64::from(b);
                }
                unit(&mut ev);
                *label = best_of(&larger, |j| dot(&ev, centres.e(j)));
            }
        }
        compact(labels);
    }
    Ok(())
}

fn validate(rows: &[Row], pred: &SongPredictions, stop: &AtomicBool) -> Result<(), String> {
    check(stop)?;
    let (d, e) = pred.dimensions();
    let n = rows.len();
    if n > MAX_NOTES
        || !(1..=384).contains(&d)
        || !(1..=128).contains(&e)
        || pred.probabilities.len() != n
        || pred.embeddings.len() != n * e
        || pred.hidden.len() != n * d
        || !(1.0..=24.).contains(&pred.window_seconds)
    {
        return Err(INVALID.into());
    }
    let mut previous = f32::NEG_INFINITY;
    for (i, row) in rows.iter().enumerate() {
        check(stop)?;
        let p = &pred.probabilities[i];
        if !row.meta.iter().all(|v| v.is_finite())
            || row.meta[0] < previous
            || row.meta[1] <= row.meta[0]
            || !(0.0..=127.).contains(&row.meta[2])
            || row.meta[2].fract() != 0.
            || !matches!(row.meta[3], 0. | 1.)
            || !row.meta[4..].iter().all(|v| (0.0..=1.).contains(v))
            || !p.iter().all(|v| (0.0..=1.).contains(v))
            || (p.iter().sum::<f32>() - 1.).abs() > 1e-3
            || !pred
                .embedding(i)
                .ok_or(INVALID)?
                .iter()
                .all(|v| v.is_finite())
        {
            return Err(INVALID.into());
        }
        previous = row.meta[0];
    }
    Ok(())
}

/// Return a partition of every note (no unowned, dropped or duplicated
/// row IDs). Instrument naming is performed on the resulting groups.
pub fn groups(
    rows: &[Row],
    pred: &SongPredictions,
    cfg: Config,
    stop: &AtomicBool,
) -> Result<Vec<Vec<usize>>, String> {
    groups_with_stages(rows, pred, cfg, stop).map(|(groups, _)| groups)
}

fn groups_with_stages(
    rows: &[Row],
    pred: &SongPredictions,
    cfg: Config,
    stop: &AtomicBool,
) -> Result<(Vec<Vec<usize>>, [usize; 4]), String> {
    groups_with_stages_mode(rows, pred, cfg, false, stop)
}

fn groups_with_stages_mode(
    rows: &[Row],
    pred: &SongPredictions,
    cfg: Config,
    skip_global: bool,
    stop: &AtomicBool,
) -> Result<(Vec<Vec<usize>>, [usize; 4]), String> {
    groups_with_stages_clock(rows, pred, cfg, skip_global, None, stop)
}

fn groups_with_stages_clock(
    rows: &[Row],
    pred: &SongPredictions,
    cfg: Config,
    skip_global: bool,
    window_seconds: Option<&[f64]>,
    stop: &AtomicBool,
) -> Result<(Vec<Vec<usize>>, [usize; 4]), String> {
    cfg.validate()?;
    validate(rows, pred, stop)?;
    if window_seconds.is_some_and(|values| values.len() != pred.windows.len()) {
        return Err(INVALID.into());
    }
    if rows.is_empty() {
        if !pred.windows.is_empty() {
            return Err(INVALID.into());
        }
        return Ok((Vec::new(), [0; 4]));
    }
    let count = |labels: &[usize]| labels.iter().copied().max().map_or(0, |v| v + 1);
    let mut labels = chain(rows, pred, cfg, window_seconds, stop)?;
    let chained = count(&labels);
    #[cfg(feature = "frontend-research")]
    route_study::stage(&labels)?;
    if !skip_global {
        global_merge(pred, &mut labels, cfg, stop)?;
    }
    let merged = count(&labels);
    #[cfg(feature = "frontend-research")]
    route_study::stage(&labels)?;
    // A single compacted group cannot be split by refine or absorb.
    // The full input has already passed validate and the chain stage.
    if merged > 1 {
        refine(pred, &mut labels, cfg, stop)?;
    }
    let refined = count(&labels);
    #[cfg(feature = "frontend-research")]
    route_study::stage(&labels)?;
    if refined > 1 {
        absorb(pred, &mut labels, cfg, stop)?;
    }
    let absorbed = compact(&mut labels);
    #[cfg(feature = "frontend-research")]
    route_study::stage(&labels)?;
    let mut result = vec![Vec::new(); absorbed];
    for (id, label) in labels.into_iter().enumerate() {
        check(stop)?;
        result[label].push(id);
    }
    Ok((result, [chained, merged, refined, absorbed]))
}

pub struct Decoded {
    pub tracks: Vec<Track>,
    pub merged_duplicates: usize,
}

/// Final track building is also a separately testable pure stage.
/// Ratio restores retuned time to the actual input fragment timeline.
/// Upstream pitched MIDI velocity is a confidence proxy, not measured
/// amplitude. Share the exact expression with the diagnostic trace.
pub(super) fn velocity_proxy(conf: f32) -> u8 {
    (20. + 107. * conf).clamp(1., 127.) as u8
}

pub fn render_tracks(
    rows: &[Row],
    named: &[(usize, Vec<usize>)],
    ratio: f64,
    stop: &AtomicBool,
) -> Result<Decoded, String> {
    check(stop)?;
    if rows.len() > MAX_NOTES || !(0.9..=1.1).contains(&ratio) {
        return Err(INVALID.into());
    }
    let mut seen = vec![false; rows.len()];
    let mut order: Vec<_> = (0..named.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(named[i].1.len()));
    let mut result = Decoded {
        tracks: Vec::with_capacity(named.len()),
        merged_duplicates: 0,
    };
    for i in order {
        check(stop)?;
        let (instrument, ids) = &named[i];
        let &(name, program, _) = TABLE.get(*instrument).ok_or(INVALID)?;
        if ids.is_empty() {
            return Err(INVALID.into());
        }
        let mut notes = Vec::with_capacity(ids.len());
        for &id in ids {
            check(stop)?;
            let used = seen.get_mut(id).ok_or(INVALID)?;
            if *used {
                return Err(INVALID.into());
            }
            *used = true;
            let r = &rows[id].meta;
            if !r.iter().all(|v| v.is_finite())
                || r[1] <= r[0]
                || !(0.0..=127.).contains(&r[2])
                || r[2].fract() != 0.
                || !matches!(r[3], 0. | 1.)
                || !r[4..6].iter().all(|v| (0.0..=1.).contains(v))
            {
                return Err(INVALID.into());
            }
            let on = f64::from(r[0]) * ratio;
            let off = (f64::from(r[1]) * ratio).max(on + 0.02);
            let conf = if r[3] > 0.5 { r[5] } else { r[4] };
            let vel = velocity_proxy(conf);
            notes.push([on, off, f64::from(r[2]), f64::from(vel)]);
        }
        // Source dedup: keep the earlier note of a pitch within 30 ms
        // of the last retained onset, not an arbitrary higher score.
        notes.sort_by(|a, b| a[2].total_cmp(&b[2]).then(a[0].total_cmp(&b[0])));
        let mut last: Option<[f64; 4]> = None;
        notes.retain(|n| {
            if last.is_some_and(|p| p[2] == n[2] && n[0] - p[0] <= 0.03) {
                false
            } else {
                last = Some(*n);
                true
            }
        });
        result.merged_duplicates += ids.len() - notes.len();
        notes.sort_by(|a, b| a[0].total_cmp(&b[0]));
        result.tracks.push(Track {
            program,
            drum: false,
            name: Some(name.into()),
            notes,
        });
    }
    if seen.iter().any(|v| !v) {
        return Err(INVALID.into());
    }
    check(stop)?;
    Ok(result)
}

/// Explicit policy sweep over the same neural predictions. No source,
/// threshold or global-merge setting other than the minimum changes.
pub(super) fn replay_partitions(
    model: &Model,
    rows: &[Row],
    pred: &SongPredictions,
    cfg: Config,
    ratio: f64,
    stop: &AtomicBool,
) -> Result<[Vec<Track>; instrument_study::REPLAY_MIN_NOTES.len()], String> {
    check(stop)?;
    if cfg.min_notes != 30 || rows.len() > instrument_study::MAX_NOTES {
        return Err("Диагностика требует штатный порог 30 нот".into());
    }
    let mut result = std::array::from_fn(|_| Vec::new());
    for (tracks, min_notes) in result.iter_mut().zip(instrument_study::REPLAY_MIN_NOTES) {
        check(stop)?;
        let variant = Config {
            min_notes,
            protect_distinct: min_notes == 30,
            ..cfg
        };
        *tracks = decode(model, rows, pred, variant, ratio, stop)?.tracks;
    }
    Ok(result)
}

pub fn decode(
    model: &Model,
    rows: &[Row],
    pred: &SongPredictions,
    cfg: Config,
    ratio: f64,
    stop: &AtomicBool,
) -> Result<Decoded, String> {
    decode_observed(model, rows, pred, cfg, ratio, stop, None)
}

/// Same unmodified partition and learned naming rules, with no final note
/// rendering. The scope caller applies only these labels to frozen events.
pub(super) fn source_decisions_with_clock(
    model: &Model,
    rows: &[Row],
    pred: &SongPredictions,
    cfg: Config,
    window_seconds: Option<&[f64]>,
    stop: &AtomicBool,
) -> Result<Vec<(usize, Vec<usize>)>, String> {
    if cfg.protect_distinct || cfg.min_notes != 30 {
        return Err(INVALID.into());
    }
    let mut named: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut existing = [None::<usize>; COUNT];
    for ids in groups_with_stages_clock(rows, pred, cfg, false, window_seconds, stop)?.0 {
        check(stop)?;
        let label = label_track(
            model,
            rows,
            pred,
            &ids,
            cfg.alpha,
            cfg.expected_credit,
            stop,
        )?;
        if cfg.merge
            && let Some(i) = existing[label.index]
        {
            named[i].1.extend(ids);
        } else {
            existing[label.index] = Some(named.len());
            named.push((label.index, ids));
        }
    }
    for (_, ids) in &mut named {
        ids.sort_unstable();
    }
    Ok(named)
}

pub(super) fn decode_scope(
    model: &Model,
    rows: &[Row],
    pred: &SongPredictions,
    cfg: Config,
    ratio: f64,
    stop: &AtomicBool,
    lineage: &mut Option<Vec<Vec<usize>>>,
) -> Result<Decoded, String> {
    decode_inner(model, rows, pred, cfg, ratio, stop, None, Some(lineage))
}

/// Derive exact source row IDs through the existing local render ordering
/// and dedup, then verify every resulting row bit-for-bit. Diagnostic only.
fn rendered_lineage(
    rows: &[Row],
    named: &[(usize, Vec<usize>)],
    ratio: f64,
    decoded: &Decoded,
    stop: &AtomicBool,
) -> Result<Vec<Vec<usize>>, String> {
    let mut order = Vec::new();
    order.try_reserve_exact(named.len()).map_err(|_| INVALID)?;
    order.extend(0..named.len());
    order.sort_by_key(|&i| std::cmp::Reverse(named[i].1.len()));
    if order.len() != decoded.tracks.len() {
        return Err(INVALID.into());
    }
    let mut result = Vec::new();
    result.try_reserve_exact(order.len()).map_err(|_| INVALID)?;
    for (i, track) in order.into_iter().zip(&decoded.tracks) {
        check(stop)?;
        let mut ids = Vec::new();
        ids.try_reserve_exact(named[i].1.len())
            .map_err(|_| INVALID)?;
        ids.extend_from_slice(&named[i].1);
        ids.sort_by(|&a, &b| {
            rows[a].meta[2].total_cmp(&rows[b].meta[2]).then(
                (f64::from(rows[a].meta[0]) * ratio)
                    .total_cmp(&(f64::from(rows[b].meta[0]) * ratio)),
            )
        });
        let mut last: Option<(f64, f32)> = None;
        ids.retain(|&id| {
            let on = f64::from(rows[id].meta[0]) * ratio;
            let pitch = rows[id].meta[2];
            if last.is_some_and(|(previous, p)| p == pitch && on - previous <= 0.03) {
                false
            } else {
                last = Some((on, pitch));
                true
            }
        });
        ids.sort_by(|&a, &b| {
            (f64::from(rows[a].meta[0]) * ratio).total_cmp(&(f64::from(rows[b].meta[0]) * ratio))
        });
        if ids.len() != track.notes.len() {
            return Err(INVALID.into());
        }
        for (&id, actual) in ids.iter().zip(&track.notes) {
            check(stop)?;
            let r = rows[id].meta;
            let on = f64::from(r[0]) * ratio;
            let expected = [
                on,
                (f64::from(r[1]) * ratio).max(on + 0.02),
                f64::from(r[2]),
                f64::from(velocity_proxy(if r[3] > 0.5 { r[5] } else { r[4] })),
            ];
            if expected.map(f64::to_bits) != actual.map(f64::to_bits) {
                return Err(INVALID.into());
            }
        }
        result.push(ids);
    }
    Ok(result)
}

/// Capture only the actual rendered local tracks, after the ordinary
/// decoder has finished grouping and deduplication. No model re-inference.
// Isolate the small-group hypothesis from normal recognition and the
// durable queue. It is reachable only through the explicit study path.
fn study_config(mut cfg: Config, observing: bool, probe: bool) -> Config {
    if observing && probe {
        cfg.min_notes = 1;
    }
    cfg
}

pub(super) fn decode_observed(
    model: &Model,
    rows: &[Row],
    pred: &SongPredictions,
    cfg: Config,
    ratio: f64,
    stop: &AtomicBool,
    observations: Option<&mut Vec<TrackObservation>>,
) -> Result<Decoded, String> {
    decode_inner(model, rows, pred, cfg, ratio, stop, observations, None)
}

#[allow(clippy::too_many_arguments)]
fn decode_inner(
    model: &Model,
    rows: &[Row],
    pred: &SongPredictions,
    cfg: Config,
    ratio: f64,
    stop: &AtomicBool,
    observations: Option<&mut Vec<TrackObservation>>,
    lineage: Option<&mut Option<Vec<Vec<usize>>>>,
) -> Result<Decoded, String> {
    if observations.is_some() && rows.len() > instrument_study::MAX_NOTES {
        return Err("Диагностика инструментов: слишком много нот в контексте".into());
    }
    let observing = observations.is_some();
    let probe = observing && std::env::var("PIANINO_DETTATO_PARTITION_PROBE").as_deref() == Ok("1");
    let global_probe = probe && std::env::var("PIANINO_DETTATO_GLOBAL_PROBE").as_deref() == Ok("1");
    let cfg = study_config(cfg, observing, probe);
    let (groups, stages) = if observing {
        groups_with_stages_mode(rows, pred, cfg, global_probe, stop)?
    } else {
        (groups(rows, pred, cfg, stop)?, [0; 4])
    };
    let mut named: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut existing = [None::<usize>; COUNT];
    let mut naming = Vec::new();
    let mut components = Vec::new();
    let context_trace = observing && instrument_study::context_trace_enabled();
    let mut context_members = Vec::new();
    #[cfg(feature = "frontend-research")]
    let detailed = observing || route_study::active();
    #[cfg(not(feature = "frontend-research"))]
    let detailed = observing;
    for ids in groups {
        check(stop)?;
        if context_trace {
            context_members.push(ids.clone());
        }
        let label = if detailed {
            let (note, head) = track_components(model, rows, pred, &ids, true, stop)?;
            let log = blend_track_log(note, head.as_ref(), cfg.alpha, stop)?;
            let head = head.ok_or(INVALID)?;
            let a = posterior_top_two(&note)?;
            let b = posterior_top_two(&head)?;
            let c = posterior_top_two(&log)?;
            let format_top = |top: [(u8, f64); 2]| {
                format!("[[{},{}],[{},{}]]", top[0].0, top[0].1, top[1].0, top[1].1)
            };
            components.push(format!(
                r#"{{"notes":{},"note":{},"head":{},"blended":{}}}"#,
                ids.len(),
                format_top(a),
                format_top(b),
                format_top(c)
            ));
            let chosen = select(&log, cfg.expected_credit)?;
            let raw = select(&log, false)?;
            let family = select(&log, true)?;
            #[cfg(feature = "frontend-research")]
            route_study::group(&ids, chosen.program, raw.program, a[0].0, b[0].0);
            naming.push(format!(
                r#"{{"notes":{},"chosen":{},"argmax":{},"expected_credit":{}}}"#,
                ids.len(),
                chosen.program,
                raw.program,
                family.program
            ));
            chosen
        } else {
            label_track(
                model,
                rows,
                pred,
                &ids,
                cfg.alpha,
                cfg.expected_credit,
                stop,
            )?
        };
        if cfg.merge
            && let Some(i) = existing[label.index]
        {
            named[i].1.extend(ids);
        } else {
            existing[label.index] = Some(named.len());
            named.push((label.index, ids));
        }
    }
    for (_, ids) in &mut named {
        ids.sort_unstable();
    }
    if context_trace {
        instrument_study::trace_decoder_context(rows, pred, ratio, &context_members, stop)?;
    }
    let decoded = render_tracks(rows, &named, ratio, stop)?;
    if let Some(lineage) = lineage {
        *lineage = rendered_lineage(rows, &named, ratio, &decoded, stop).ok();
        check(stop)?;
    }
    #[cfg(feature = "frontend-research")]
    route_study::rendered(&decoded)?;
    if let Some(out) = observations {
        eprintln!(
            r#"{{"instrument_partition":"stage-counts-v3","probe":{},"global_probe":{},"min_notes":{},"rows":{},"chain":{},"global":{},"refine":{},"absorb":{},"named":{},"tracks":{}}}"#,
            probe,
            global_probe,
            cfg.min_notes,
            rows.len(),
            stages[0],
            stages[1],
            stages[2],
            stages[3],
            named.len(),
            decoded.tracks.len()
        );
        eprintln!(
            r#"{{"instrument_naming":"pre-merge-v1","rows":{},"merge":{},"groups":[{}]}}"#,
            rows.len(),
            cfg.merge,
            naming.join(",")
        );
        eprintln!(
            r#"{{"instrument_components":"posterior-top2-v1","rows":{},"alpha":{},"groups":[{}]}}"#,
            rows.len(),
            cfg.alpha,
            components.join(",")
        );
        let mut order: Vec<_> = (0..named.len()).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(named[i].1.len()));
        if order.len() != decoded.tracks.len() {
            return Err(INVALID.into());
        }
        for (i, track) in order.into_iter().zip(&decoded.tracks) {
            check(stop)?;
            if track.drum || TABLE[named[i].0].1 != track.program {
                return Err(INVALID.into());
            }
            // Use the original classifier over this final local track's
            // note group, even if several clusters shared its GM label.
            let log = track_log(model, rows, pred, &named[i].1, cfg.alpha, stop)?;
            out.push(TrackObservation {
                program: track.program,
                log,
                notes: track.notes.clone(),
            });
        }
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests;
