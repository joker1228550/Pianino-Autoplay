//! Explicit local Assist choices. UI indices never become unvalidated levels.
//! Preparation changes no current take, score, saved review or source bytes.
use super::Training;
use crate::{keys, model::Chart};
use pianino_midi::{Project, Song};
use pianino_preview::practice::Level;

/// Owned preparation input shared by ordinary controls and explicit startup.
/// It contains no endpoint, window, profile writer or live scoring session.
pub(crate) struct Options {
    pub level: String,
    pub speed: u8,
    pub hints: bool,
    pub fixed: bool,
    pub personal: bool,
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
        if self.personal && self.keyboard != keys::Mapping::Virtual {
            return Err(
                "Этот измеренный профиль совместим только с раскладкой Virtual Piano. Выберите её в управлении.",
            );
        }
        let session = if self.personal {
            pianino_preview::practice::Session::with_skill(
                song,
                &self.level,
                self.speed,
                self.skill.clone().ok_or(
                    "Выберите измеренный профиль навыка. Базовый профиль не является измерением.",
                )?,
            )?
        } else {
            pianino_preview::practice::Session::new(song, &self.level, self.speed)?
        };
        let mut training = Training::with_session(song, chart, duration, session, self.hints)?;
        training.personal = self.personal;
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
            personal: false,
            keyboard,
            skill: None,
        }
        .prepare(song, &Chart::new(song), duration, project)
        .unwrap()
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

    fn measured_skill(rate: u8) -> pianino_assist::fixed::Skill {
        pianino_assist::fixed::Skill::decode(format!(r#"{{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-26T12:00:00.0000000Z","NotesPerSecond":{rate},"RepeatGapMs":200,"MaxTravel":8,"ChordKeys":1,"TimingOffsetMs":-12.3456789,"TimingSpreadMs":14,"Correct":72,"Total":72,"Wrong":0,"VerifiedChords":[]}}"#).as_bytes()).unwrap()
    }

    fn personal_options(fixed: bool) -> Options {
        Options {
            level: "expert".into(),
            speed: 100,
            hints: true,
            fixed,
            personal: true,
            keyboard: keys::Mapping::Virtual,
            skill: Some(measured_skill(3)),
        }
    }

    fn personal(project: &Project, fixed: bool) -> Training {
        let song = project.song();
        let duration = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
            .unwrap();
        let mut training = personal_options(fixed)
            .prepare(song, &Chart::new(song), duration, project)
            .unwrap();
        training.source = pianino_midi::project_file::sha256(project.bytes());
        training.title = "Measured local fixture".into();
        training
    }

    #[test]
    fn personal_preparation_requires_an_explicit_measured_compatible_profile() {
        let project = short_native_project();
        let song = project.song();
        let chart = Chart::new(song);
        let duration = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
            .unwrap();
        for bad in 0..3 {
            let mut options = personal_options(false);
            match bad {
                0 => options.skill = None,
                1 => options.skill = Some(pianino_assist::fixed::Skill::default()),
                _ => options.keyboard = keys::Mapping::Studio,
            }
            assert!(options.prepare(song, &chart, duration, &project).is_err());
        }
        for fixed in [false, true] {
            let training = personal(&project, fixed);
            assert!(training.personal && training.session.personal());
            assert_eq!(training.session.fixed_song(), fixed);
            assert_eq!(training.layout, keys::Mapping::Virtual);
            assert!(!training.active);
            assert!(training.session.events().is_empty());
            assert!(training.session.assigned().iter().any(|&h| h));
            assert!(training.session.assigned().iter().any(|&h| !h));
        }
    }

    #[test]
    fn personal_scoring_uses_frozen_fractional_measurement_and_never_legacy_ranking() {
        let project = short_native_project();
        for fixed in [false, true] {
            let mut training = personal(&project, fixed);
            training.calibrate(125_000, 17);
            let mut chart = Chart::new(project.song());
            let mut player = crate::runtime::training_player_fixture(
                training.length,
                training.session.assigned().to_vec(),
            );
            let duration = training.apply(&mut chart, &mut player).unwrap();
            training.active = true;
            training
                .sync(
                    &mut player,
                    &mut chart,
                    crate::runtime::Phase::Finished,
                    duration + u64::from(pianino_preview::RATE) * 600 / 1000,
                )
                .unwrap();
            assert_eq!(training.session.applied_timing(), Some((-12.3456789, 0)));
            assert!(
                training.ranked().is_err(),
                "personal fixed mode is not an historical fixed record"
            );
            let detail = training.review_candidate.as_ref().unwrap();
            detail.validate().unwrap();
            assert_eq!(detail.snapshot.plan.offset_ms, -12.3456789);
            assert_eq!(
                detail.snapshot.plan.mode,
                if fixed {
                    pianino_preview::practice::ReviewMode::Fixed
                } else {
                    pianino_preview::practice::ReviewMode::Adaptive
                }
            );
            assert_eq!(detail.context, training.review_context());
        }
    }

    #[test]
    fn personal_input_binding_is_distinct_and_stale_selection_preserves_scored_take() {
        let project = short_native_project();
        let mut training = personal(&project, true);
        let mut chart = Chart::new(project.song());
        let mut player = crate::runtime::training_player_fixture(
            training.length,
            training.session.assigned().to_vec(),
        );
        training.apply(&mut chart, &mut player).unwrap();
        training.session.stage_personal_timing().unwrap();
        training.session.advance(0, 2048).unwrap();
        training.session.press(84, 0).unwrap();
        let score = training.session.score();
        let events = training.session.events().to_vec();
        let mask = training.session.assigned().to_vec();
        let bound = training.review_context();
        training.personal = false;
        assert_ne!(
            training.review_context(),
            bound,
            "measured local masks are not legacy ranking identities"
        );
        training.personal = true;
        training.skill = Some(measured_skill(8));
        assert!(
            training
                .check_personal_selection(keys::Mapping::Virtual)
                .is_err()
        );
        assert!(training.fixed(keys::Mapping::Virtual, 70).is_err());
        assert!(
            training
                .check_personal_selection(keys::Mapping::Studio)
                .is_err()
        );
        assert_eq!(training.session.score(), score);
        assert_eq!(training.session.events(), events);
        assert_eq!(training.session.assigned(), mask);
        assert_eq!(training.session.speed(), 100);
        training.capture_review(false);
        assert_eq!(
            training.review_candidate.as_ref().unwrap().context,
            bound,
            "a new UI selection must not relabel the old take"
        );
    }

    #[test]
    fn personal_replay_reuses_profile_and_refuses_cross_layout_without_mutation() {
        let project = short_native_project();
        for fixed in [false, true] {
            let mut training = personal(&project, fixed);
            let mask = training.session.assigned().to_vec();
            training.session.stage_personal_timing().unwrap();
            training.session.advance(0, 2048).unwrap();
            training.session.press(84, 0).unwrap();
            training.fixed(keys::Mapping::Studio, 100).unwrap_err();
            assert_eq!(training.session.assigned(), mask);
            if fixed {
                training.fixed(keys::Mapping::Virtual, 100).unwrap();
            } else {
                training.session.restart(100).unwrap();
            }
            assert_eq!(training.session.assigned(), mask);
            assert!(training.session.personal());
            assert!(training.session.events().is_empty());
            assert_eq!(training.session.score(), Default::default());
            assert_eq!(training.session.personal_offset_ms(), Some(-12.3456789));
        }
    }

    #[test]
    fn personal_chord_review_exercise_and_return_keep_the_measured_part_and_original_result() {
        use super::super::reviews;
        use crate::session::attempt_review::Receipt;
        // The sustained accompaniment is below the measured 61-key range;
        // it stays with the piano while the verified T/Y chord is human.
        let mut track = vec![0, 255, 88, 4, 4, 2, 24, 8, 0, 144, 24, 60];
        for _ in 0..8 {
            track.extend([
                100, 144, 60, 85, 0, 144, 62, 85, 20, 128, 60, 0, 0, 128, 62, 0,
            ]);
        }
        track.extend([0, 128, 24, 0, 0, 255, 47, 0]);
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x64MTrk".to_vec();
        bytes.extend((track.len() as u32).to_be_bytes());
        bytes.extend(track);
        let project = Project::new(&bytes).unwrap();
        let skill = pianino_assist::fixed::Skill::decode(br#"{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-26T12:00:00.0000000Z","NotesPerSecond":12,"RepeatGapMs":70,"MaxTravel":8,"ChordKeys":2,"TimingOffsetMs":-12.3456789,"TimingSpreadMs":14,"Correct":72,"Total":72,"Wrong":0,"VerifiedChords":["0:84,89"]}"#).unwrap();
        let song = project.song();
        let duration = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
            .unwrap()
            + u64::from(pianino_preview::RATE) * 600 / 1000;
        let mut options = personal_options(false);
        options.skill = Some(skill);
        let mut training = options
            .prepare(song, &Chart::new(song), duration, &project)
            .unwrap();
        training.title = "Measured chord exercise".into();
        training.source = pianino_midi::project_file::sha256(project.bytes());
        let mut chart = Chart::new(song);
        let mut player =
            crate::runtime::training_player_fixture(duration, training.session.assigned().to_vec());
        training.apply(&mut chart, &mut player).unwrap();
        training.active = true;
        training
            .sync(
                &mut player,
                &mut chart,
                crate::runtime::Phase::Finished,
                duration,
            )
            .unwrap();
        let score = training.session.score();
        let events = training.session.events().to_vec();
        let assigned = training.session.assigned().to_vec();
        assert_eq!(assigned.iter().filter(|&&h| h).count(), 16);
        let detail = training.review_candidate.as_ref().unwrap().clone();
        let raw = detail.encode().unwrap();
        let receipt = Receipt {
            id: detail.id,
            bytes: raw.len() as u64,
            digest: pianino_midi::project_file::sha256(&raw),
        };
        training.reviews.problems = detail.snapshot.problems().unwrap();
        training.reviews.detail = Some((receipt, Box::new(detail)));
        training.reviews.view = reviews::View::Detail;
        let clip = training.prepare_saved_clip(&project, false).unwrap();
        let (visit, _) = training
            .commit_saved_clip(clip, &project, &mut chart)
            .unwrap();
        assert!(training.session.personal());
        assert!(!training.session.fixed_song());
        assert!(training.session.events().is_empty());
        assert_eq!(training.session.personal_offset_ms(), Some(-12.3456789));
        training.exit_saved_clip(visit, &project).unwrap();
        assert_eq!(training.session.score(), score);
        assert_eq!(training.session.events(), events);
        assert_eq!(training.session.assigned(), assigned);
        assert_eq!(
            training
                .reviews
                .detail
                .as_ref()
                .unwrap()
                .1
                .encode()
                .unwrap(),
            raw
        );
        assert!(training.personal && training.session.personal());
        assert_eq!(project.bytes(), bytes);
    }
}
