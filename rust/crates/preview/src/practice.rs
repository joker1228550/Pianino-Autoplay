//! Audition a fixed local practice split. There is no synthetic player input.
//! The guide is a reference stem only and never enters accompaniment playback.
use pianino_assist::{Fingering, Level, LocalPlan, Owner, PartNote, PartProfile};
use pianino_midi::Song;

pub struct Practice {
    pub guide: Song,
    pub backing: Song,
    pub level: Level,
    // One entry per original MIDI note, even when two tracks share an onset.
    pub assigned: Vec<bool>,
}

pub fn split(song: &Song, name: &str) -> Result<Practice, &'static str> {
    let level = match name {
        "beginner" => Level::Beginner,
        "easy" => Level::Easy,
        "medium" => Level::Medium,
        "hard" => Level::Hard,
        "expert" => Level::Expert,
        _ => return Err("Выберите beginner, easy, medium, hard или expert"),
    };
    // Transparent rehearsal preset for a single melodic line. No claims about
    // the player's hardware or abilities. No automatic chord privileges.
    let preset = PartProfile {
        notes_per_second: 5.0,
        held_keys: 1,
        repeat_ms: 140.0,
        lowest: 48,
        highest: 84,
        travel_us: 4_000,
        shift_us: 0,
        chords: Vec::new(),
    };
    let mut attacks: Vec<PartNote> = Vec::with_capacity(song.notes.len());
    let mut mapping = Vec::with_capacity(song.notes.len());
    let mut simultaneous = [None::<usize>; 128];
    for (index, n) in song.notes.iter().enumerate() {
        if n.pitch > 127 || n.channel == 9 {
            return Err("Для тренировки нужна фортепианная партия");
        }
        let slot = &mut simultaneous[usize::from(n.pitch)];
        if let Some(j) = *slot {
            if attacks[j].start_us == n.start_us {
                if n.end_us > attacks[j].end_us {
                    attacks[j].end_us = n.end_us;
                    attacks[j].id = index as u64;
                }
                mapping.push(j);
                continue;
            }
        }
        let i = attacks.len();
        *slot = Some(i);
        mapping.push(i);
        attacks.push(PartNote {
            id: index as u64,
            pitch: n.pitch,
            start_us: n.start_us,
            end_us: n.end_us,
            input: Some(Fingering {
                key: n.pitch,
                shift: false,
            }),
            melody: false,
            piano_supported: true,
        });
    }
    // Prioritise the highest playable voice of each 12 ms attack group.
    let mut first = 0;
    while first < attacks.len() {
        let mut end = first + 1;
        while end < attacks.len()
            && attacks[end].start_us <= attacks[first].start_us.saturating_add(12_000)
        {
            end += 1;
        }
        if let Some(n) = attacks[first..end]
            .iter_mut()
            .filter(|n| (preset.lowest..=preset.highest).contains(&n.pitch))
            .max_by_key(|n| n.pitch)
        {
            n.melody = true;
        }
        first = end;
    }
    let plan = LocalPlan::prepare(&attacks, &preset, 100, Some(level))
        .map_err(|_| "Не удалось подготовить партию по карте времени")?;
    if !plan.counts().playable() {
        return Err(
            "Нет двух доступных партий. Откройте обычный предпросмотр или выберите другую сложность.",
        );
    }
    let assigned: Vec<_> = mapping
        .iter()
        .map(|&i| plan.owners()[i] == Owner::Human)
        .collect();
    let mut guide = song.clone();
    let mut backing = song.clone();
    guide.notes.clear();
    backing.notes.clear();
    for (i, n) in song.notes.iter().enumerate() {
        if assigned[i] {
            if plan.notes()[mapping[i]].id == i as u64 {
                guide.notes.push(n.clone());
            }
        } else {
            backing.notes.push(n.clone());
        }
    }
    Ok(Practice {
        guide,
        backing,
        level,
        assigned,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn all_five_levels_preserve_the_etude_and_separate_every_attack() {
        let song = pianino_midi::parse(include_bytes!("../../../fixtures/neon-etude.mid")).unwrap();
        let original = song.clone();
        let mut last = BTreeSet::new();
        for level in ["beginner", "easy", "medium", "hard", "expert"] {
            let p = split(&song, level).unwrap();
            assert_eq!(p.guide.tempo_map, song.tempo_map);
            assert_eq!(p.backing.duration_ticks, song.duration_ticks);
            assert_eq!(p.assigned.len(), 83);
            let events = |s: &Song| {
                s.notes
                    .iter()
                    .map(|n| (n.start_tick, n.pitch, n.end_tick, n.velocity))
                    .collect::<BTreeSet<_>>()
            };
            let human = events(&p.guide);
            let auto = events(&p.backing);
            assert!(last.is_subset(&human));
            assert!(human.is_disjoint(&auto));
            assert_eq!(events(&song), &human | &auto);
            assert!(!human.is_empty() && !auto.is_empty());
            last = human;
        }
        assert_eq!(song, original);
        assert!(split(&song, "unknown").is_err());
    }

    #[test]
    fn duplicated_melody_never_leaks_into_the_backing_track() {
        let mut song =
            pianino_midi::parse(include_bytes!("../../../fixtures/neon-etude.mid")).unwrap();
        let guide = split(&song, "easy").unwrap().guide;
        let first = guide.notes[0].clone();
        let i = song.notes.iter().position(|n| *n == first).unwrap();
        song.notes.insert(i, first);
        let p = split(&song, "easy").unwrap();
        assert!(p.assigned[i] && p.assigned[i + 1]);
        assert_eq!(p.guide, guide);
        assert_eq!(p.backing.notes.len() + p.guide.notes.len(), 83);
    }
}
