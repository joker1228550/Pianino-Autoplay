//! Static MIDI stems and the interactive, local-only practice session.
//! Both use the same unison folding, melodic priority and physical preset.
mod session;
use pianino_assist::{Fingering, LocalPlan, Owner, PartNote, PartProfile};
pub use pianino_assist::{Grade, Level, Match, Results, Score};
use pianino_midi::Song;
pub use session::{
    MAX_REVIEW_EVENTS, MAX_REVIEW_FRAMES, MAX_REVIEW_NOTES, MAX_REVIEW_PREROLL_FRAMES,
    MAX_REVIEW_WINDOWS, PreparedGameAdaptive, PreparedGameFixed, Problem, ReviewEvent, ReviewMode,
    ReviewOutcome, ReviewPhrase, ReviewPlan, ReviewSnapshot, ReviewTarget, ReviewWindow, Session,
};

pub struct Practice {
    pub guide: Song,
    pub backing: Song,
    pub level: Level,
    // One entry per original MIDI note, even when two tracks share an onset.
    pub assigned: Vec<bool>,
}

fn level(name: &str) -> Result<Level, &'static str> {
    Ok(match name {
        "beginner" => Level::Beginner,
        "easy" => Level::Easy,
        "medium" => Level::Medium,
        "hard" => Level::Hard,
        "expert" => Level::Expert,
        _ => return Err("Выберите beginner, easy, medium, hard или expert"),
    })
}

fn preset() -> PartProfile {
    // A single melodic line. Chord privileges require a measured profile.
    PartProfile {
        notes_per_second: 5.0,
        held_keys: 1,
        repeat_ms: 140.0,
        lowest: 48,
        highest: 84,
        travel_us: 4_000,
        shift_us: 0,
        chords: Vec::new(),
    }
}

struct Source {
    profile: PartProfile,
    virtual_skill: Option<pianino_assist::fixed::Skill>,
    // A selected piano61-v1 keyboard without a measured skill record. Keep
    // its conservative capacity across exercise restarts without inventing
    // a measured profile identity for the saved review.
    virtual_baseline: bool,
    attacks: Vec<PartNote>,
    mapping: Vec<usize>,
    frames: Vec<u64>,
    ends: Vec<u64>,
    duration_us: u64,
    identity: [u8; 32],
    tempo: pianino_midi::TempoMap,
    fixed: Option<session::Fragment>,
}

// Bind every original event, not just the folded longest attack. The
// tempo map (including meter and channel controls) is compared separately.
// A single fixed-size digest avoids retaining a second full Song.
fn note_identity(song: &Song) -> Result<[u8; 32], &'static str> {
    use pianino_midi::project_file::Sha256;
    const BAD: &str = "Не удалось сверить исходную версию тренировки";
    if song.notes.len() > pianino_midi::MAX_NOTES {
        return Err(BAD);
    }
    let mut digest = Sha256::new();
    let mut append = |bytes: &[u8]| digest.update(bytes).map_err(|_| BAD);
    append(b"PN-PRACTICE-SOURCE-1")?;
    for field in [song.format, song.track_count, song.ppq] {
        append(&field.to_le_bytes())?;
    }
    for field in [
        song.duration_ticks,
        song.duration_us,
        song.notes.len() as u64,
    ] {
        append(&field.to_le_bytes())?;
    }
    for n in &song.notes {
        let mut row = [0u8; 55];
        row[..5].copy_from_slice(&[n.pitch, n.velocity, n.release_velocity, n.channel, n.port]);
        row[5..7].copy_from_slice(&n.track.to_le_bytes());
        for (slot, value) in row[7..23].chunks_exact_mut(4).zip([
            n.attack_order,
            n.attack_event_order,
            n.release_order,
            n.release_event_order,
        ]) {
            slot.copy_from_slice(&value.to_le_bytes());
        }
        for (slot, value) in
            row[23..]
                .chunks_exact_mut(8)
                .zip([n.start_tick, n.end_tick, n.start_us, n.end_us])
        {
            slot.copy_from_slice(&value.to_le_bytes());
        }
        append(&row)?;
    }
    Ok(digest.finish())
}

impl Source {
    fn with_virtual_baseline(song: &Song) -> Result<Self, &'static str> {
        let mut profile = preset();
        profile.lowest = 36;
        profile.highest = 96;
        let mut source = Self::read(song, profile)?;
        source.virtual_baseline = true;
        Ok(source)
    }

    fn with_virtual_skill(
        song: &Song,
        skill: &pianino_assist::fixed::Skill,
    ) -> Result<Self, &'static str> {
        // This profile selects the melodic range only. All measured planning
        // limits and physical key identities are supplied by LocalPlan below.
        let mut profile = preset();
        profile.lowest = 36;
        profile.highest = 96;
        let mut source = Self::read(song, profile)?;
        source.virtual_skill = Some(skill.clone());
        Ok(source)
    }

    fn matches_song(&self, song: &Song) -> bool {
        song.notes.len() == self.mapping.len()
            && song.duration_us == self.duration_us
            && song.tempo_map == self.tempo
            && note_identity(song).is_ok_and(|digest| digest == self.identity)
    }

    fn read(song: &Song, profile: PartProfile) -> Result<Self, &'static str> {
        if song.notes.len() > pianino_midi::MAX_NOTES {
            return Err("В локальной тренировке допустимо до 250 000 нот");
        }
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
                .filter(|n| (profile.lowest..=profile.highest).contains(&n.pitch))
                .max_by_key(|n| n.pitch)
            {
                n.melody = true;
            }
            first = end;
        }

        let frames = attacks
            .iter()
            .map(|n| {
                song.tempo_map
                    .tick_to_frame(song.notes[n.id as usize].start_tick, crate::RATE)
                    .ok_or("Слишком длинная партия")
            })
            .collect::<Result<_, _>>()?;
        let ends = attacks
            .iter()
            .map(|n| {
                song.tempo_map
                    .tick_to_frame(song.notes[n.id as usize].end_tick, crate::RATE)
                    .ok_or("Слишком длинная партия")
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            profile,
            virtual_skill: None,
            virtual_baseline: false,
            attacks,
            mapping,
            frames,
            ends,
            duration_us: song.duration_us,
            identity: note_identity(song)?,
            tempo: song.tempo_map.clone(),
            fixed: None,
        })
    }

    fn plan(&self, level: Level, speed: u8) -> Result<LocalPlan, &'static str> {
        if self.duration_us.saturating_mul(100) > 14_400_000_000 * u64::from(speed) {
            return Err("Тренировка на этой скорости превышает четыре часа");
        }
        let baseline = pianino_assist::fixed::Skill::default();
        let physical = self
            .virtual_skill
            .as_ref()
            .or_else(|| self.virtual_baseline.then_some(&baseline));
        let plan = if let Some(skill) = physical {
            LocalPlan::prepare_with_virtual_skill(
                &self.attacks,
                skill,
                u16::from(speed),
                Some(level),
            )
        } else {
            LocalPlan::prepare(&self.attacks, &self.profile, u16::from(speed), Some(level))
        }
        .map_err(|_| "Не удалось подготовить партию по карте времени")?;
        if !plan.counts().playable() {
            return Err(
                "Нет двух доступных партий. Откройте обычный предпросмотр или выберите другую сложность.",
            );
        }
        Ok(plan)
    }

    fn assigned(&self, plan: &LocalPlan) -> Vec<bool> {
        self.mapping
            .iter()
            .map(|&i| plan.owners()[i] == Owner::Human)
            .collect()
    }
}

pub fn split(song: &Song, name: &str) -> Result<Practice, &'static str> {
    let level = level(name)?;
    let source = Source::read(song, preset())?;
    let plan = source.plan(level, 100)?;
    let assigned = source.assigned(&plan);
    let mut guide = song.clone();
    let mut backing = song.clone();
    guide.notes.clear();
    backing.notes.clear();
    for (i, n) in song.notes.iter().enumerate() {
        if assigned[i] {
            if plan.notes()[source.mapping[i]].id == i as u64 {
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
