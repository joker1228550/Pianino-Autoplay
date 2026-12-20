//! One global onset offset per complete take. Every heard/sent note is used
//! at most once, pitches must be identical, and a chord contributes one timing
//! group. This is an observation of the system mix, never game acceptance.
use super::Receipt;
use pianino_output::loopback::trace::Snapshot;

const LIMIT: usize = 4096;
const WINDOW: i64 = 50_000;
const SEARCH: i64 = 2_000_000;
const STEP: i64 = 5_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Onset {
    pub pitch: u8,
    pub us: i64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub sent: usize,
    pub heard: usize,
    pub matched: usize,
    pub independent: usize,
    pub total_groups: usize,
    pub offset_us: i64,
    pub spread_us: u64,
}

fn median(values: &mut [i64]) -> i64 {
    values.sort_unstable();
    values[values.len() / 2]
}

/// The fixed 50ms window is anchored at the first onset of each group, not
/// extended transitively by later notes. Grid search is bounded to ±2 seconds.
/// Timing groups vote equally; adding notes to a chord cannot multiply votes.
pub fn evaluate(sent: &[Onset], heard: &[Onset]) -> Result<Comparison, &'static str> {
    if sent.is_empty() || heard.is_empty() {
        return Err("Нет пар отправленных и распознанных нот");
    }
    if sent.len() > LIMIT || heard.len() > LIMIT {
        return Err("Превышен предел 4096 атак для сравнения");
    }
    if sent
        .iter()
        .chain(heard)
        .any(|n| n.pitch > 127 || n.us.unsigned_abs() > 60_000_000)
    {
        return Err("Временная шкала нот недостоверна");
    }
    let mut sent = sent.to_vec();
    sent.sort_by_key(|n| (n.us, n.pitch));
    let mut heard = heard.to_vec();
    heard.sort_by_key(|n| (n.us, n.pitch));
    let mut groups = Vec::with_capacity(sent.len());
    let mut anchor = sent[0].us;
    let mut total = 1;
    for n in &sent {
        if n.us - anchor > WINDOW {
            anchor = n.us;
            total += 1;
        }
        groups.push(total - 1);
    }
    if total < 3 {
        return Err("Нужно хотя бы три независимые группы атак; аккорд считается один раз");
    }
    let mut by_pitch: [Vec<usize>; 128] = std::array::from_fn(|_| Vec::new());
    let mut heard_pitch: [Vec<i64>; 128] = std::array::from_fn(|_| Vec::new());
    for (i, n) in sent.iter().enumerate() {
        by_pitch[n.pitch as usize].push(i);
    }
    for n in &heard {
        heard_pitch[n.pitch as usize].push(n.us);
    }
    let match_at = |offset: i64| {
        let mut delays = vec![Vec::new(); total];
        let mut count = 0;
        for pitch in 0..128 {
            let (a, b) = (&by_pitch[pitch], &heard_pitch[pitch]);
            let (mut i, mut j) = (0, 0);
            while i < a.len() && j < b.len() {
                let delay = b[j] - sent[a[i]].us;
                if delay < offset - WINDOW {
                    j += 1;
                } else if delay > offset + WINDOW {
                    i += 1;
                } else {
                    delays[groups[a[i]]].push(delay);
                    count += 1;
                    i += 1;
                    j += 1;
                }
            }
        }
        let mut centres: Vec<_> = delays
            .into_iter()
            .filter(|v| !v.is_empty())
            .map(|mut v| median(&mut v))
            .collect();
        let error = centres.iter().map(|&v| v.abs_diff(offset)).sum::<u64>();
        centres.sort_unstable();
        (count, centres, error)
    };
    let mut best = (0usize, Vec::new(), u64::MAX, 0i64);
    for offset in (-SEARCH..=SEARCH).step_by(STEP as usize) {
        let (count, centres, error) = match_at(offset);
        if centres.len() > best.1.len()
            || centres.len() == best.1.len()
                && (error < best.2 || error == best.2 && count > best.0)
        {
            best = (count, centres, error, offset);
        }
    }
    if best.1.len() < 3 {
        return Err("Менее трёх совпавших независимых групп при одном смещении");
    }
    // Refine the single offset once from equal-weight group medians. The
    // final one-to-one matching still applies the same offset to every note.
    let offset = median(&mut best.1);
    if offset.unsigned_abs() > SEARCH as u64 {
        return Err("Смещение вне согласованного окна ±2 секунды");
    }
    let (count, centres, _) = match_at(offset);
    if centres.len() < 3 {
        return Err("Недостаточно согласованных групп после общей оценки");
    }
    let spread = centres.last().unwrap().abs_diff(centres[0]);
    Ok(Comparison {
        sent: sent.len(),
        heard: heard.len(),
        matched: count,
        independent: centres.len(),
        total_groups: total,
        offset_us: offset,
        spread_us: spread,
    })
}

pub fn report(receipt: &Receipt, sender: &Snapshot, midi: &[u8]) -> String {
    let result = (|| -> Result<Comparison, &'static str> {
        if receipt.partial() || sender.lost != 0 {
            return Err("Разрывы записи или журнала не позволяют оценить задержку");
        }
        let first = receipt.facts.first_qpc;
        if first == 0
            || receipt.started == 0
            || receipt.ended < receipt.started
            || first < receipt.started
            || first > receipt.ended
        {
            return Err("Нет согласованной временной шкалы QPC");
        }
        let duration_us = receipt.facts.frames * 1_000_000 / 44_100;
        let mut session = None;
        let mut sent = Vec::new();
        for note in sender.notes.iter().filter(|n| n.down) {
            if session.is_some_and(|s| s != note.session) {
                return Err("Запись содержит несколько выступлений; выберите один отрезок");
            }
            session = Some(note.session);
            let us = (i128::from(note.qpc) - i128::from(first)) / 10;
            if us < 0 || us > i128::from(duration_us) {
                continue;
            }
            sent.push(Onset {
                pitch: note.pitch,
                us: us as i64,
            });
        }
        let song = pianino_midi::parse(midi).map_err(|_| "Распознанный MIDI повреждён")?;
        let heard: Vec<_> = song
            .notes
            .iter()
            .map(|n| Onset {
                pitch: n.pitch,
                us: n.start_us as i64,
            })
            .collect();
        evaluate(&sent, &heard)
    })();
    match result {
        Ok(v) => format!(
            "Одно смещение: {:.1} мс; независимых групп {}/{}; размах групп {:.1} мс; точных пар {}/{} отправленных и {} распознанных. Допуск атаки 50 мс; окно ±2 с.",
            v.offset_us as f64 / 1000.,
            v.independent,
            v.total_groups,
            v.spread_us as f64 / 1000.,
            v.matched,
            v.sent,
            v.heard
        ),
        Err(reason) => format!("Задержка не оценена: {reason}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(pitch: u8, us: i64) -> Onset {
        Onset { pitch, us }
    }
    #[test]
    fn chord_is_one_timing_observation_and_each_note_matches_once() {
        let mut sent: Vec<_> = (60..70).map(|p| n(p, 100_000)).collect();
        let mut heard: Vec<_> = sent
            .iter()
            .map(|n| super::Onset {
                pitch: n.pitch,
                us: n.us + 125_000,
            })
            .collect();
        assert!(evaluate(&sent, &heard).is_err());
        sent.extend([n(70, 500_000), n(71, 900_000)]);
        heard.extend([
            n(70, 625_000),
            n(71, 1_025_000),
            n(71, 1_025_000),
            n(72, 625_000),
        ]);
        let result = evaluate(&sent, &heard).unwrap();
        assert_eq!(
            (
                result.independent,
                result.total_groups,
                result.matched,
                result.offset_us
            ),
            (3, 3, 12, 125_000)
        );
        assert_eq!(result.heard - result.matched, 2);
    }
    #[test]
    fn offsets_cannot_be_fitted_per_note_or_octave() {
        let sent = [n(60, 100_000), n(62, 500_000), n(64, 900_000)];
        assert!(evaluate(&sent, &[n(60, 200_000), n(62, 1_000_000), n(64, 1_800_000)]).is_err());
        assert!(evaluate(&sent, &[n(72, 225_000), n(74, 625_000), n(76, 1_025_000)]).is_err());
        assert!(evaluate(&sent, &vec![n(60, 0); LIMIT + 1]).is_err());
    }
    #[test]
    fn fast_runs_do_not_transitively_join_into_one_chord() {
        let sent = [
            n(60, 100_000),
            n(62, 140_000),
            n(64, 180_000),
            n(65, 220_000),
            n(67, 260_000),
        ];
        let heard: Vec<_> = sent
            .iter()
            .map(|n| super::Onset {
                pitch: n.pitch,
                us: n.us + 80_000,
            })
            .collect();
        assert_eq!(evaluate(&sent, &heard).unwrap().independent, 3);
    }
}
