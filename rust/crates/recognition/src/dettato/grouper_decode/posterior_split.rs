//! Explicit research-only split of already grouped note observations.
//! A supported anchor needs eight confident notes (the previous distinct
//! seed hypothesis's mass/margin cutoffs). Also require separation in
//! the independent learned embedding space and a unique combined score
//! for every row. If any note is ambiguous, keep the entire old group.
use super::{COUNT, Config, INVALID, SongPredictions, check, dot, unit};
use std::sync::atomic::AtomicBool;

const MIN_SUPPORT: usize = 8;
const MASS: f64 = 0.8;
const MARGIN: f64 = 0.4;
const ASSIGN_MARGIN: f64 = 0.05;

fn confident(prob: &[f32; COUNT]) -> Option<usize> {
    let mut best = 0;
    for i in 1..COUNT {
        if prob[i] > prob[best] {
            best = i;
        }
    }
    let second = prob
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != best)
        .map(|(_, &p)| f64::from(p))
        .fold(0., f64::max);
    let mass = f64::from(prob[best]);
    (mass >= MASS && mass - second >= MARGIN).then_some(best)
}

struct Anchor {
    class: usize,
    embedding: Vec<f64>,
    posterior: [f64; COUNT],
    count: usize,
}

fn try_split(
    ids: &[usize],
    pred: &SongPredictions,
    cfg: Config,
    stop: &AtomicBool,
) -> Result<Option<Vec<Vec<usize>>>, String> {
    check(stop)?;
    if ids.len() < MIN_SUPPORT * 2 {
        return Ok(None);
    }
    let (_, width) = pred.dimensions();
    let mut support = [0usize; COUNT];
    for &id in ids {
        check(stop)?;
        let p = pred.probabilities.get(id).ok_or(INVALID)?;
        if let Some(class) = confident(p) {
            support[class] += 1;
        }
    }
    let mut anchors: Vec<_> = support
        .iter()
        .enumerate()
        .filter(|(_, count)| **count >= MIN_SUPPORT)
        .map(|(class, _)| Anchor {
            class,
            embedding: vec![0.; width],
            posterior: [0.; COUNT],
            count: 0,
        })
        .collect();
    if anchors.len() < 2 {
        return Ok(None);
    }
    for &id in ids {
        check(stop)?;
        let p = pred.probabilities.get(id).ok_or(INVALID)?;
        if let Some(class) = confident(p)
            && let Some(a) = anchors.iter_mut().find(|a| a.class == class)
        {
            for (dst, &v) in a
                .embedding
                .iter_mut()
                .zip(pred.embedding(id).ok_or(INVALID)?)
            {
                *dst += f64::from(v);
            }
            for (dst, &v) in a.posterior.iter_mut().zip(p) {
                *dst += f64::from(v);
            }
            a.count += 1;
        }
    }
    for a in &mut anchors {
        check(stop)?;
        // A zero/near-zero learned embedding is not separation evidence.
        if a.count < MIN_SUPPORT || dot(&a.embedding, &a.embedding) < 1e-12 {
            return Ok(None);
        }
        unit(&mut a.embedding);
        unit(&mut a.posterior);
    }
    for i in 0..anchors.len() {
        for j in 0..i {
            check(stop)?;
            // Use the existing local distance cut as an independent
            // minimum embedding separation, without re-tuning it.
            if 1. - dot(&anchors[i].embedding, &anchors[j].embedding) <= cfg.tau {
                return Ok(None);
            }
        }
    }
    let mut groups = vec![Vec::new(); anchors.len()];
    let mut embedding = vec![0.; width];
    for &id in ids {
        check(stop)?;
        let p = pred.probabilities.get(id).ok_or(INVALID)?;
        let mut posterior = p.map(f64::from);
        unit(&mut posterior);
        for (dst, &v) in embedding.iter_mut().zip(pred.embedding(id).ok_or(INVALID)?) {
            *dst = f64::from(v);
        }
        if dot(&embedding, &embedding) < 1e-12 {
            return Ok(None);
        }
        unit(&mut embedding);
        let score =
            |a: &Anchor| dot(&embedding, &a.embedding) + cfg.lam * dot(&posterior, &a.posterior);
        let (mut best, mut high, mut second) = (0usize, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for (i, a) in anchors.iter().enumerate() {
            let value = score(a);
            if value > high {
                second = high;
                high = value;
                best = i;
            } else if value > second {
                second = value;
            }
        }
        if !high.is_finite()
            || high - second < ASSIGN_MARGIN
            || confident(p).is_some_and(|class| class != anchors[best].class)
        {
            return Ok(None);
        }
        groups[best].push(id);
    }
    if groups.iter().any(|g| g.len() < MIN_SUPPORT) {
        return Ok(None);
    }
    groups.sort_by_key(|g| g[0]);
    Ok(Some(groups))
}

pub(super) fn apply(
    groups: Vec<Vec<usize>>,
    pred: &SongPredictions,
    cfg: Config,
    stop: &AtomicBool,
) -> Result<Vec<Vec<usize>>, String> {
    check(stop)?;
    if !cfg.split_distinct || pred.probabilities.len() > super::instrument_study::MAX_NOTES {
        return Err(INVALID.into());
    }
    let before = groups.len();
    let mut result = Vec::with_capacity(before);
    let mut examined = 0;
    let mut accepted = 0;
    let mut split_rows = 0;
    for ids in groups {
        check(stop)?;
        if ids.len() >= MIN_SUPPORT * 2 {
            examined += 1;
        }
        if let Some(parts) = try_split(&ids, pred, cfg, stop)? {
            accepted += 1;
            split_rows += ids.len();
            result.extend(parts);
        } else {
            result.push(ids);
        }
    }
    eprintln!(
        r#"{{"posterior_split":"v1","before":{before},"after":{},"examined":{examined},"accepted":{accepted},"split_rows":{split_rows},"rows":{}}}"#,
        result.len(),
        pred.probabilities.len()
    );
    Ok(result)
}
