use super::{Channels, DAY, LIMIT, MAX_BYTES, OVERLAP, STEP, TICK, TOO_LONG, round_time};
use crate::{Project, legacy::text::pitch};
use std::fmt::Write;

/// An editable projection of the current piano part, including manual edits,
/// note lengths, dynamics, initial silence and the end of the recording.
pub fn project_text(project: &Project) -> Result<String, String> {
    render(project, false)
}

/// Shorter alternative. Preserve group onsets and rests, but simplify holds
/// and velocities. The first line spells out this change in the draft.
pub fn compact_text(project: &Project) -> Result<String, String> {
    render(project, true)
}

struct Hit {
    start: u64,
    pitch: u8,
    hold: u64,
    velocity: u8,
}

fn keys() -> [char; 128] {
    let mut result = ['\0'; 128];
    // Prefer a white key over a shifted key for the same pitch.
    for c in "1234567890qwertyuiopasdfghjklzxcvbnm!@#$%^/*)=QWERTYUIOPASDFGHJKLZXCVBNM".chars() {
        let index = usize::from(pitch(c).unwrap());
        if result[index] == '\0' {
            result[index] = c;
        }
    }
    result
}

fn key(out: &mut String, keys: &[char; 128], mut note: u8) {
    while note < 36 {
        out.push('~');
        note += 12;
    }
    while note > 96 {
        out.push('+');
        note -= 12;
    }
    out.push(keys[note as usize]);
}

fn ms(out: &mut String, us: u64) {
    write!(out, "{}", us / 1000).unwrap();
    if us % 1000 != 0 {
        write!(out, ".{:03}", us % 1000).unwrap();
        while out.ends_with('0') {
            out.pop();
        }
    }
}

fn timing(out: &mut String, step: u64, chord: &[Hit], compact: bool) {
    let default = compact
        || chord
            .iter()
            .all(|n| n.hold == (step * 4 / 5).max(TICK) && n.velocity == 100);
    if default && step == STEP {
        return;
    }
    out.push('<');
    ms(out, step);
    if !default {
        let same = chord
            .iter()
            .all(|n| n.hold == chord[0].hold && n.velocity == chord[0].velocity);
        for (i, n) in chord.iter().enumerate() {
            out.push(if i == 0 { ',' } else { ';' });
            ms(out, n.hold);
            if n.velocity != 100 {
                write!(out, ",{}", n.velocity).unwrap();
            }
            if same {
                break;
            }
        }
    }
    out.push('>');
}

fn render(project: &Project, compact: bool) -> Result<String, String> {
    let song = project.song();
    if song.duration_us > DAY {
        return Err(TOO_LONG.into());
    }
    let mut hits = Vec::with_capacity(song.notes.len());
    let (mut drums, mut short, mut rounded, mut extended) = (0, 0, false, false);
    let mut duration = round_time(song.duration_us);
    for n in &song.notes {
        if n.channel == 9 {
            drums += 1;
            continue;
        }
        if n.end_us > DAY || n.start_us > DAY {
            return Err(TOO_LONG.into());
        }
        let start = round_time(n.start_us);
        let end = round_time(n.end_us);
        rounded |= start != n.start_us || end != n.end_us;
        if end == start {
            short += 1;
        }
        let hold = (end - start).max(TICK);
        duration = duration.max(start + hold);
        extended |= !(36..=96).contains(&n.pitch);
        hits.push(Hit {
            start,
            pitch: n.pitch,
            hold,
            velocity: n.velocity,
        });
    }
    let Some(first) = hits.first() else {
        return Err("В партии нет фортепианных нот. Проверьте выбранные дорожки.".into());
    };
    if duration > DAY {
        return Err(TOO_LONG.into());
    }
    let mut out = String::new();
    if compact {
        out.push_str("; Упрощённая запись. Сила 100, удержание 80% шага.\n");
    }
    if song.track_count > 1
        || !song.controls().is_empty()
        || song.notes.iter().any(|n| n.channel != 0)
    {
        out.push_str(
            "; Фортепианная версия. Дорожки, педаль и инструменты остаются в исходнике.\n",
        );
    }
    if drums != 0 {
        writeln!(
            out,
            "; Ударные остались в исходнике. Пропущено нот — {drums}."
        )
        .unwrap();
    }
    if extended {
        out.push_str("; Знак + перед клавишей поднимает её на октаву, ~ опускает.\n");
    }
    if rounded {
        out.push_str("; Начала и отпускания округлены до 0.02 мс.\n");
    }
    if short != 0 {
        writeln!(
            out,
            "; Очень короткие ноты продлены до 0.02 мс. Всего — {short}."
        )
        .unwrap();
    }
    if first.start != 0 {
        out.push('-');
        timing(&mut out, first.start, &[], true);
        out.push(' ');
    }
    let mut channels = Channels::new();
    let keys = keys();
    let mut groups = hits.chunk_by(|a, b| a.start == b.start).peekable();
    let mut count = 0;
    while let Some(group) = groups.next() {
        let start = group[0].start;
        let step = groups.peek().map_or(duration, |next| next[0].start) - start;
        if count > 0 {
            out.push(if count % 12 == 0 { '\n' } else { ' ' });
        }
        if group.len() > 1 {
            out.push('[');
        }
        for n in group {
            let hold = if compact {
                round_time((step * 4 / 5).max(TICK))
            } else {
                n.hold
            };
            channels
                .assign(n.pitch, start, start + hold)
                .ok_or(OVERLAP)?;
            key(&mut out, &keys, n.pitch);
        }
        if group.len() > 1 {
            out.push(']');
        }
        timing(&mut out, step, group, compact);
        if out.len() > MAX_BYTES {
            return Err(LIMIT.into());
        }
        count += 1;
    }
    Ok(out)
}
