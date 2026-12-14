//! Explicit, bounded single-context diagnostics, never enabled by the
//! normal queue. All times are converted back to the original source clock.
//! Confidence and the upstream velocity proxy are not acoustic loudness.
use super::{
    INVALID, check, grouper::Row, grouper_decode::velocity_proxy, repair::Repaired,
    transcriber::Candidate,
};
use std::sync::atomic::AtomicBool;

const LIMIT: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Transcriber,
    Evidence,
    GrouperInput,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Transcriber => "transcriber",
            Self::Evidence => "evidence",
            Self::GrouperInput => "grouper_input",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TraceRow {
    pub source: Option<usize>,
    pub on: f64,
    pub off: f64,
    pub pitch: u8,
    pub confidence: f32,
    pub slot: Option<u8>,
    pub velocity_proxy: Option<u8>,
}

#[derive(Debug, PartialEq)]
pub struct Batch {
    pub phase: Phase,
    pub rows: Vec<TraceRow>,
}

fn capture(
    phase: Phase,
    count: usize,
    ratio: f64,
    stop: &AtomicBool,
    rows: impl Iterator<Item = TraceRow>,
) -> Result<Batch, String> {
    check(stop)?;
    if count > LIMIT || !(0.9..=1.1).contains(&ratio) {
        return Err("Диагностика Dettato: слишком много нот или неверный масштаб времени".into());
    }
    let mut result = Vec::with_capacity(count);
    for row in rows {
        check(stop)?;
        if result.len() == count
            || !row.on.is_finite()
            || !row.off.is_finite()
            || row.off <= row.on
            || row.pitch > 127
            || !(0.0..=1.).contains(&row.confidence)
            || row.slot.is_some_and(|s| !matches!(s, 1 | 2))
            || row.velocity_proxy.is_some_and(|v| !(1..=127).contains(&v))
        {
            return Err(INVALID.into());
        }
        result.push(row);
    }
    if result.len() != count {
        return Err(INVALID.into());
    }
    check(stop)?;
    Ok(Batch {
        phase,
        rows: result,
    })
}

pub(super) fn candidates(
    notes: &[Candidate],
    ratio: f64,
    stop: &AtomicBool,
) -> Result<Batch, String> {
    capture(
        Phase::Transcriber,
        notes.len(),
        ratio,
        stop,
        notes.iter().map(|n| TraceRow {
            source: None,
            on: n.start * ratio,
            off: n.end * ratio,
            pitch: n.pitch,
            confidence: n.confidence,
            slot: Some(n.slot),
            velocity_proxy: None,
        }),
    )
}

pub(super) fn repaired(notes: &[Repaired], ratio: f64, stop: &AtomicBool) -> Result<Batch, String> {
    capture(
        Phase::Evidence,
        notes.len(),
        ratio,
        stop,
        notes.iter().map(|n| TraceRow {
            source: n.source,
            on: n.on * ratio,
            off: n.off * ratio,
            pitch: n.pitch,
            confidence: n.score,
            slot: None,
            velocity_proxy: None,
        }),
    )
}

pub(super) fn grouper(notes: &[Row], ratio: f64, stop: &AtomicBool) -> Result<Batch, String> {
    check(stop)?;
    if notes.len() > LIMIT {
        return Err("Диагностика Dettato: слишком много нот".into());
    }
    for row in notes {
        check(stop)?;
        let m = &row.meta;
        if !m.iter().all(|v| v.is_finite())
            || m[1] <= m[0]
            || !(0.0..=127.).contains(&m[2])
            || m[2].fract() != 0.
            || !matches!(m[3], 0. | 1.)
            || !m[4..6].iter().all(|v| (0.0..=1.).contains(v))
        {
            return Err(INVALID.into());
        }
    }
    capture(
        Phase::GrouperInput,
        notes.len(),
        ratio,
        stop,
        notes.iter().map(|row| {
            let m = &row.meta;
            let on = f64::from(m[0]) * ratio;
            let off = (f64::from(m[1]) * ratio).max(on + 0.02);
            let confidence = if m[3] > 0.5 { m[5] } else { m[4] };
            TraceRow {
                source: Some(row.source),
                on,
                off,
                pitch: m[2] as u8,
                confidence,
                slot: Some(1 + m[3] as u8),
                velocity_proxy: Some(velocity_proxy(confidence)),
            }
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn source_clock_lineage_and_confidence_proxy_are_preserved() {
        let stop = AtomicBool::new(false);
        let original = candidates(
            &[Candidate {
                start: -0.01,
                end: 0.4,
                pitch: 60,
                confidence: 0.75,
                slot: 2,
            }],
            1.02,
            &stop,
        )
        .unwrap();
        assert_eq!(original.phase, Phase::Transcriber);
        assert_eq!(original.rows[0].on, -0.01 * 1.02);
        assert_eq!(original.rows[0].slot, Some(2));
        assert_eq!(original.rows[0].velocity_proxy, None);
        let repaired = repaired(
            &[Repaired {
                on: 0.1,
                off: 0.5,
                pitch: 60,
                score: 0.9,
                source: Some(0),
            }],
            1.02,
            &stop,
        )
        .unwrap();
        assert_eq!(repaired.rows[0].source, Some(0));
        assert_eq!(repaired.rows[0].off, 0.5 * 1.02);
        let mut meta = [0.; 12];
        meta[..6].copy_from_slice(&[0.1, 0.5, 60., 1., 0.1, 0.75]);
        let row = Row {
            source: 0,
            meta,
            quantized: [[0; 368]; 3],
            scales: [0; 3],
        };
        let grouped = grouper(&[row], 1.02, &stop).unwrap();
        assert_eq!(grouped.rows[0].velocity_proxy, Some(velocity_proxy(0.75)));
        assert_eq!(grouped.rows[0].source, Some(0));
        assert_eq!(grouped.rows[0].slot, Some(2));
        assert!(candidates(&[], f64::NAN, &stop).is_err());
        assert!(capture(Phase::Evidence, LIMIT + 1, 1., &stop, std::iter::empty()).is_err());
        stop.store(true, Ordering::Release);
        assert_eq!(candidates(&[], 1., &stop).unwrap_err(), crate::CANCELLED);
    }
}
