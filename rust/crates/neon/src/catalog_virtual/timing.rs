use super::Stats;

pub(super) struct Delays {
    pub normal: u32,
    pub fast: u32,
    pub bpm: u32,
    pub source: &'static str,
    pub applied: bool,
}

pub(super) fn suggest(
    difficulty: Option<&str>,
    recommended_time_ms: Option<u32>,
    page_tempo: Option<u32>,
    stats: Stats,
) -> Delays {
    if recommended_time_ms.is_none()
        && let Some(bpm) = page_tempo.filter(|&tempo| (1..2000).contains(&tempo))
    {
        let normal = (60_000 / bpm).clamp(30, 1500);
        return Delays {
            normal,
            fast: (normal / 2).clamp(15, 750),
            bpm,
            source: "оценка по TEMPO страницы; текст нот не содержит точной MIDI-шкалы",
            applied: true,
        };
    }
    if let Some(duration) = recommended_time_ms.filter(|&ms| ms > 0) {
        let weighted = f64::from(stats.normal_events)
            + f64::from(stats.fast_events) / 2.0
            + stats.pause_weight;
        if weighted > 0.0 {
            let normal =
                ((f64::from(duration) / weighted).round_ties_even() as u32).clamp(30, 1500);
            return Delays {
                normal,
                fast: (normal / 2).clamp(15, 750),
                bpm: ((60_000.0 / f64::from(normal)).round_ties_even() as u32).clamp(40, 999),
                source: "оценка по времени прохождения этой песни",
                applied: true,
            };
        }
    }
    let tier = match difficulty.map(str::trim) {
        Some(d) if d.eq_ignore_ascii_case("Super Easy") => {
            Some((72, "оценка по сложности (Super Easy)"))
        }
        Some(d) if d.eq_ignore_ascii_case("Easy") => Some((88, "оценка по сложности (Easy)")),
        Some(d) if d.eq_ignore_ascii_case("Intermediate") => {
            Some((104, "оценка по сложности (Intermediate)"))
        }
        Some(d) if d.eq_ignore_ascii_case("Expert") => Some((136, "оценка по сложности (Expert)")),
        _ => None,
    };
    if let Some((bpm, source)) = tier {
        let normal = 60_000 / bpm;
        return Delays {
            normal,
            fast: normal / 2,
            bpm,
            source,
            applied: true,
        };
    }
    Delays {
        normal: 200,
        fast: 100,
        bpm: 0,
        source: "стандартные задержки 200/100 мс",
        applied: false,
    }
}
