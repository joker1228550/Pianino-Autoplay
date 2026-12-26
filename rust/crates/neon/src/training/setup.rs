//! Explicit local Assist choices. UI indices never become unvalidated levels.
//! Preparation changes no current take, score, saved review or source bytes.
use super::Training;
use crate::{keys, model::Chart};
use pianino_midi::{Project, Song};
use pianino_preview::practice::Level;

pub(crate) const SKILL_LAYOUT_ERROR: &str = "Профиль навыков Virtual Piano относится к раскладке piano61-v1. Выберите Virtual Piano или отключите этот профиль";

/// Owned preparation input shared by ordinary controls and explicit startup.
/// It contains no endpoint, window, profile writer or live scoring session.
pub(crate) struct Options {
    pub level: String,
    pub speed: u8,
    pub hints: bool,
    pub fixed: bool,
    pub keyboard: keys::Mapping,
    pub skill: Option<pianino_assist::fixed::Skill>,
}

impl Options {
    pub fn prepare(
        self,
        song: &Song,
        chart: &Chart,
        duration: u64,
        project: &Project,
    ) -> Result<Training, &'static str> {
        let mut training = match (self.keyboard, self.skill.as_ref()) {
            (keys::Mapping::Studio, Some(_)) => {
                return Err(SKILL_LAYOUT_ERROR);
            }
            (keys::Mapping::Virtual, Some(skill)) => Training::new_with_skill(
                song,
                chart,
                duration,
                &self.level,
                self.speed,
                self.hints,
                skill,
            )?,
            (_, None) => Training::new(song, chart, duration, &self.level, self.speed, self.hints)?,
        };
        training.sheet_clock = crate::virtual_score::sheet_clock(project);
        training.bind_review_project(project)?;
        training.layout = self.keyboard;
        training.skill = self.skill;
        if self.fixed {
            training.fixed(self.keyboard, self.speed)?;
        }
        Ok(training)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub level: Level,
    pub fixed: bool,
    pub speed: u8,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            level: Level::Medium,
            fixed: true,
            speed: 100,
        }
    }
}

impl Choice {
    pub fn current(training: &Training) -> Self {
        Self {
            level: training.session.ceiling(),
            fixed: training.session.fixed_song(),
            speed: training.session.speed(),
        }
    }

    pub fn selected(difficulty: usize, ceiling: usize, speed: usize) -> Option<Self> {
        let fixed = difficulty < Level::ALL.len();
        if difficulty > Level::ALL.len() {
            return None;
        }
        Some(Self {
            level: *Level::ALL.get(if fixed { difficulty } else { ceiling })?,
            fixed,
            speed: *crate::desk::SPEEDS.get(speed)?,
        })
    }

    pub fn difficulty(self) -> usize {
        if self.fixed { self.level as usize } else { 5 }
    }

    pub fn name(self) -> &'static str {
        ["beginner", "easy", "medium", "hard", "expert"][self.level as usize]
    }
}

pub(crate) fn preview_label(human: usize, accompaniment: usize) -> String {
    let total = human.saturating_add(accompaniment);
    if total == 0 {
        return "На старте: в этой партии нет музыкальных нот.".into();
    }
    format!(
        "На старте: ваша партия {human} из {total} нот ({:.1}%); сопровождение {accompaniment} ({:.1}%).",
        100. * human as f64 / total as f64,
        100. * accompaniment as f64 / total as f64,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_hex(encoded: &str) -> Project {
        let encoded = encoded.trim();
        let bytes: Vec<u8> = (0..encoded.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16).unwrap())
            .collect();
        Project::new(&bytes).unwrap()
    }

    fn short_native_project() -> Project {
        // Exact existing attempt_review_receipt.fixture_bytes(): one held
        // bass note and eight repeated attacks, with no borrowed song.
        from_hex(concat!(
            "4d546864000000060000000100644d54726b0000006800ff030e417474656d707420726576696577",
            "00ff510307a12000c0000090243c64903c5514803c0064903c5514803c0064903c5514803c00",
            "64903c5514803c0064903c5514803c0064903c5514803c0064903c5514803c0064903c551480240000803c0000ff2f00",
        ))
    }

    fn synthetic_skill(rate: u8, repeat: u16) -> pianino_assist::fixed::Skill {
        // Existing synthetic stable vector, with explicit rate/repeat limits
        // for regression contrasts. It is not a physical assessment result.
        pianino_assist::fixed::Skill::decode(format!(r#"{{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-16T01:02:03.0000000Z","NotesPerSecond":{rate},"RepeatGapMs":{repeat},"MaxTravel":8,"ChordKeys":3,"TimingOffsetMs":20.125,"TimingSpreadMs":0,"Correct":72,"Total":72,"Wrong":0,"VerifiedChords":["0:69,84","0:69,84,85","0:73,80,89","0:82,85"]}}"#).as_bytes()).unwrap()
    }

    fn prepared(project: &Project, choice: Choice, keyboard: keys::Mapping) -> Training {
        let song = project.song();
        let duration = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
            .unwrap();
        Options {
            level: choice.name().into(),
            speed: choice.speed,
            hints: true,
            fixed: choice.fixed,
            keyboard,
            skill: None,
        }
        .prepare(song, &Chart::new(song), duration, project)
        .unwrap()
    }

    #[test]
    fn measured_skill_uses_the_same_physical_keys_as_the_input_and_saved_records() {
        let actual = keys::Mapping::Virtual.record_keys();
        for pitch in 0..=127u8 {
            assert_eq!(
                pianino_assist::fixed::Skill::fingering(pitch)
                    .map(|key| (i32::from(key.key), i32::from(key.shift))),
                actual[usize::from(pitch)].map(|(key, shift, _)| (key, shift)),
            );
        }
    }

    #[test]
    fn measured_profile_selection_changes_the_next_start_without_reopening_options() {
        let project = short_native_project();
        let mut training = prepared(
            &project,
            Choice {
                level: Level::Medium,
                fixed: false,
                speed: 100,
            },
            keys::Mapping::Virtual,
        );
        let before = training.session.assigned().to_vec();
        let first = before.iter().position(|&human| human).unwrap();
        let at = training.original[first].0;
        training.session.advance(at, at + 2048).unwrap();
        training
            .session
            .press(training.song.notes[first].pitch, at)
            .unwrap();
        let events = training.session.events().to_vec();
        let score = training.session.score();
        assert!(score.results.hits() > 0);
        let skill = synthetic_skill(1, 1000);
        let identity = skill.identity_bytes();
        // This is the existing assessment Save/Select handoff. Selection
        // itself does not change the prepared mask or previously scored take.
        training.skill = Some(skill);
        assert_eq!(training.session.assigned(), before);
        assert_eq!(training.session.score(), score);
        assert_eq!(training.session.events(), events);
        assert!(training.session.measured_skill().is_none());
        assert_eq!(
            training.restart(keys::Mapping::Studio, 100),
            Err(SKILL_LAYOUT_ERROR)
        );
        assert_eq!(training.session.assigned(), before);
        assert_eq!(training.session.score(), score);
        assert_eq!(training.session.events(), events);
        // Ordinary Start now explicitly prepares this selected profile.
        training.restart(keys::Mapping::Virtual, 100).unwrap();
        assert_eq!(
            training.session.measured_skill().unwrap().identity_bytes(),
            identity
        );
        assert_ne!(training.session.assigned(), before);
        assert_eq!(training.session.score(), Default::default());
        assert!(training.session.events().is_empty());
        training.restart(keys::Mapping::Virtual, 70).unwrap();
        assert_eq!(
            training.session.measured_skill().unwrap().identity_bytes(),
            identity
        );
        assert_eq!(
            training.session.assigned(),
            [false, true, false, true, false, true, false, true, false]
        );
    }

    #[test]
    fn measured_fixed_route_preserves_legacy_allocation_and_declines_other_layout() {
        let project = short_native_project();
        let song = project.song();
        let duration = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
            .unwrap();
        let skill = pianino_assist::fixed::Skill::default();
        let make = |keyboard| {
            Options {
                level: "medium".into(),
                speed: 100,
                hints: true,
                fixed: true,
                keyboard,
                skill: Some(skill.clone()),
            }
            .prepare(song, &Chart::new(song), duration, &project)
        };
        assert_eq!(make(keys::Mapping::Studio).err(), Some(SKILL_LAYOUT_ERROR));
        let mut actual = make(keys::Mapping::Virtual).unwrap();
        let mut expected = crate::virtual_score::voices(song, None).unwrap();
        pianino_assist::fixed::with_skill(&mut expected, Level::Medium as i32, 100, &skill)
            .unwrap();
        assert_eq!(
            actual.session.assigned(),
            expected
                .iter()
                .map(|note| note.owner == 0)
                .collect::<Vec<_>>()
        );
        assert!(actual.session.fixed_song());
        let before = actual.session.assigned().to_vec();
        assert_eq!(
            actual.fixed(keys::Mapping::Studio, 100),
            Err(SKILL_LAYOUT_ERROR)
        );
        assert_eq!(actual.session.assigned(), before);
    }

    #[test]
    fn measured_stable_profile_keeps_the_leading_bass_under_the_playable_melody() {
        let project = short_native_project();
        let mut training = prepared(
            &project,
            Choice {
                level: Level::Easy,
                fixed: false,
                speed: 100,
            },
            keys::Mapping::Virtual,
        );
        training.skill = Some(synthetic_skill(8, 125));
        training.restart(keys::Mapping::Virtual, 100).unwrap();
        assert_eq!(
            training.session.assigned(),
            [false, true, true, true, true, true, true, true, true]
        );
        training.session.stage_skill(20.125).unwrap();
        training.session.advance(0, 2048).unwrap();
        assert_eq!(training.session.applied_timing(), Some((20.125, 0)));
    }

    #[test]
    fn measured_limited_profile_has_an_explicit_contrast_to_the_generic_plan_at_every_level() {
        let project = short_native_project();
        for (level, expected) in [
            (Level::Beginner, vec![1, 5]),
            (Level::Easy, vec![1, 5]),
            (Level::Medium, vec![1, 5]),
            (Level::Hard, vec![1, 3, 5, 7]),
            (Level::Expert, vec![1, 3, 5, 7]),
        ] {
            let mut training = prepared(
                &project,
                Choice {
                    level,
                    fixed: false,
                    speed: 100,
                },
                keys::Mapping::Virtual,
            );
            let generic = training.session.assigned().to_vec();
            training.skill = Some(synthetic_skill(1, 1000));
            training.restart(keys::Mapping::Virtual, 100).unwrap();
            assert_eq!(training.session.ceiling(), level);
            assert_eq!(training.session.level(), level);
            // The independent native receipt reader uses this exact digest
            // for Virtual Piano + the derived synthetic profile + no timing
            // calibration. Keep the existing PNREVIEW1 input recipe intact.
            assert_eq!(
                training
                    .review_context()
                    .input_digest
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>(),
                "4346133236e78577722e467a4af2d9b8fae45773a2a60df0d42ae54606b9d038"
            );
            assert_ne!(training.session.assigned(), generic);
            assert_eq!(
                training
                    .session
                    .assigned()
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &human)| human.then_some(i))
                    .collect::<Vec<_>>(),
                expected,
                "{level:?}"
            );
        }
    }

    #[test]
    fn actual_preparation_keeps_selected_fixed_level_or_adaptive_ceiling_and_original_notes() {
        let project = from_hex(include_str!("../../../../fixtures/owner-assist-chords.hex"));
        let song = project.song();
        let bytes = project.bytes().to_vec();
        for keyboard in [keys::Mapping::Studio, keys::Mapping::Virtual] {
            for level in Level::ALL {
                for speed in crate::desk::SPEEDS {
                    for fixed in [false, true] {
                        let choice = Choice {
                            level,
                            fixed,
                            speed,
                        };
                        let training = prepared(&project, choice, keyboard);
                        assert_eq!(Choice::current(&training), choice);
                        assert_eq!(training.session.assigned().len(), song.notes.len());
                        assert!(training.session.assigned().iter().any(|&human| human));
                        assert!(training.session.assigned().iter().any(|&human| !human));
                        assert_eq!(training.song, *song);
                        assert_eq!(project.bytes(), bytes);
                        assert_eq!(training.session.score(), Default::default());
                        assert!(training.session.events().is_empty());
                        assert!(!training.active);
                    }
                }
            }
        }
    }

    #[test]
    fn short_native_fixture_has_both_parts_and_the_exact_easy_adaptive_review_plan() {
        let project = short_native_project();
        assert_eq!(project.song().notes.len(), 9);
        for level in Level::ALL {
            for fixed in [false, true] {
                let choice = Choice {
                    level,
                    fixed,
                    speed: 100,
                };
                let training = prepared(&project, choice, keys::Mapping::Studio);
                assert_eq!(Choice::current(&training), choice);
                let assigned = training.session.assigned();
                assert_eq!(
                    assigned.iter().filter(|&&human| human).count(),
                    if level == Level::Beginner { 4 } else { 8 }
                );
                assert!(assigned.iter().any(|&human| !human));
                assert!(!assigned[0], "the bass remains accompaniment");
                if level == Level::Easy && !fixed {
                    assert_eq!(
                        assigned,
                        &[false, true, true, true, true, true, true, true, true]
                    );
                }
                assert_eq!(training.length, 211_680);
            }
        }
        for speed in crate::desk::SPEEDS {
            let training = prepared(
                &project,
                Choice {
                    level: Level::Easy,
                    fixed: false,
                    speed,
                },
                keys::Mapping::Studio,
            );
            assert_eq!(
                training.session.assigned(),
                &[false, true, true, true, true, true, true, true, true]
            );
        }
    }

    #[test]
    fn first_prepared_start_and_quick_repeat_bind_the_same_selected_calibration() {
        let project = short_native_project();
        let choice = Choice {
            level: Level::Easy,
            fixed: false,
            speed: 100,
        };
        let mut training = prepared(&project, choice, keys::Mapping::Studio);
        training.source = pianino_midi::project_file::sha256(project.bytes());
        let mut chart = Chart::new(project.song());
        let mut player = crate::runtime::training_player_fixture(
            training.length,
            training.session.assigned().to_vec(),
        );
        training
            .apply_start(&mut chart, &mut player, (125, 7))
            .unwrap();
        let first = training.attempt_binding.clone().unwrap();
        assert_eq!(first.calibration, Some((125, 7)));
        // A rejected endpoint changes applied timing only. The comparison
        // identity must still say which calibration the user chose at Start.
        training.calibrate(0, 0);
        assert_eq!(training.attempt_binding.as_ref().unwrap(), &first);
        training.session.restart(choice.speed).unwrap();
        training.calibrate(125, 7);
        training.apply(&mut chart, &mut player).unwrap();
        assert_eq!(training.attempt_binding.as_ref().unwrap(), &first);
        assert_eq!(Choice::current(&training), choice);
    }

    #[test]
    fn ordinary_choice_survives_stop_quick_restart_and_saved_exercise_return() {
        use super::super::reviews;
        use crate::session::attempt_review::Receipt;
        use pianino_midi::project_file::sha256;

        let project = short_native_project();
        for level in Level::ALL {
            for fixed in [false, true] {
                let choice = Choice {
                    level,
                    fixed,
                    speed: 85,
                };
                let mut training = prepared(&project, choice, keys::Mapping::Studio);
                training.normal_controls = true;
                training.title = "Assist fixture".into();
                training.source = sha256(project.bytes());
                training.calibrate(125, 7);
                let mut chart = Chart::new(project.song());
                let mut player = crate::runtime::training_player_fixture(
                    training.length,
                    training.session.assigned().to_vec(),
                );
                training.apply(&mut chart, &mut player).unwrap();
                assert_eq!(
                    training.attempt_binding.as_ref().unwrap().calibration,
                    Some((125, 7))
                );
                let original_mask = training.session.assigned().to_vec();
                training.active = true;
                training.session.stage_timing(125, 7).unwrap();
                training.session.advance(0, 2048).unwrap();
                training.session.press(84, 0).unwrap();
                training.cancel(&mut player);
                assert_eq!(Choice::current(&training), choice);
                assert!(!training.active);
                assert!(training.review_candidate.is_some());

                // The ordinary F2 path repeats the chosen mode and ceiling.
                // No new dialog and no accepted offer participate in restart.
                if fixed {
                    training.fixed(keys::Mapping::Studio, choice.speed).unwrap();
                } else {
                    training.session.restart(choice.speed).unwrap();
                }
                training.apply(&mut chart, &mut player).unwrap();
                assert_eq!(Choice::current(&training), choice);
                assert_eq!(training.session.assigned(), original_mask);
                assert!(training.session.events().is_empty());
                assert_eq!(
                    training.attempt_binding.as_ref().unwrap().calibration,
                    Some((125, 7))
                );

                training.session.stage_timing(125, 7).unwrap();
                training.session.advance(0, 2048).unwrap();
                training.session.press(84, 0).unwrap();
                training.capture_review(false);
                let detail = training.review_candidate.as_ref().unwrap().clone();
                let archive = detail.encode().unwrap();
                let receipt = Receipt {
                    id: detail.id,
                    bytes: archive.len() as u64,
                    digest: sha256(&archive),
                };
                training.reviews.problems = detail.snapshot.problems().unwrap();
                training.reviews.detail = Some((receipt, Box::new(detail)));
                training.reviews.view = reviews::View::Detail;
                let original_score = training.session.score();
                let original_events = training.session.events().to_vec();
                let clip = training.prepare_saved_clip(&project, false).unwrap();
                let mut clip_chart = Chart::new(project.song());
                let (id, _) = training
                    .commit_saved_clip(clip, &project, &mut clip_chart)
                    .unwrap();
                assert!(
                    !training.review_enabled(0x703),
                    "saved exercise cannot change the selected choice"
                );
                training.exit_saved_clip(id, &project).unwrap();
                assert!(training.normal_controls);
                assert_eq!(Choice::current(&training), choice);
                assert_eq!(training.session.assigned(), original_mask);
                assert_eq!(training.session.score(), original_score);
                assert_eq!(training.session.events(), original_events);
                assert_eq!(
                    training
                        .reviews
                        .detail
                        .as_ref()
                        .unwrap()
                        .1
                        .encode()
                        .unwrap(),
                    archive
                );
            }
        }
    }

    #[test]
    fn one_difficulty_list_distinguishes_every_fixed_level_from_each_adaptive_ceiling() {
        for (index, level) in Level::ALL.into_iter().enumerate() {
            for (speed_index, speed) in crate::desk::SPEEDS.into_iter().enumerate() {
                let fixed = Choice::selected(index, 4, speed_index).unwrap();
                assert_eq!(
                    (fixed.level, fixed.fixed, fixed.speed),
                    (level, true, speed)
                );
                let adaptive = Choice::selected(5, index, speed_index).unwrap();
                assert_eq!(
                    (adaptive.level, adaptive.fixed, adaptive.speed),
                    (level, false, speed)
                );
                assert_eq!(fixed.difficulty(), index);
                assert_eq!(adaptive.difficulty(), 5);
            }
        }
        assert!(Choice::selected(6, 2, 3).is_none());
        assert!(Choice::selected(5, 5, 3).is_none());
        assert!(Choice::selected(2, 2, 4).is_none());
    }

    #[test]
    fn preview_describes_initial_exact_ownership_without_claiming_an_adaptive_final_share() {
        assert_eq!(
            preview_label(2, 7),
            "На старте: ваша партия 2 из 9 нот (22.2%); сопровождение 7 (77.8%)."
        );
        assert_eq!(
            preview_label(0, 0),
            "На старте: в этой партии нет музыкальных нот."
        );
    }
}
