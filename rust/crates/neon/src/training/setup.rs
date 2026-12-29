//! Explicit local Assist choices. UI indices never become unvalidated levels.
//! Preparation changes no current take, score, saved review or source bytes.
use super::Training;
use crate::{keys, model::Chart};
use pianino_midi::{Project, Song};
use pianino_preview::practice::{Level, Session};

pub(crate) mod game;
pub(crate) mod preferences;
#[cfg(test)]
mod transition_tests;

/// An explicit whole-song setup request. Preparing it never starts output.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Transition {
    Play,
    SwitchMode,
    Speed(u8),
    Accept,
}

/// Shared immutable fixed Virtual Piano allocation. Local and game owners
/// use exactly this plan; neither rebuilds it after explicit acceptance.
pub(super) fn fixed_virtual_session(
    song: &Song,
    clock: Option<&[(f64, f64)]>,
    choice: Choice,
    skill: Option<&pianino_assist::fixed::Skill>,
) -> Result<Session, &'static str> {
    let mut session = adaptive_session(
        song,
        choice.name(),
        choice.speed,
        keys::Mapping::Virtual,
        skill,
    )?;
    let mut notes = crate::virtual_score::voices(song, clock)?;
    let base = pianino_assist::fixed::Skill::default();
    pianino_assist::fixed::with_skill(
        &mut notes,
        choice.level as i32,
        choice.speed,
        skill.unwrap_or(&base),
    )
    .map_err(|_| "Не удалось распределить партию Virtual Piano")?;
    session.restart_virtual(choice.speed, &notes)?;
    Ok(session)
}

pub(super) fn compatible_skill(
    keyboard: keys::Mapping,
    skill: Option<&pianino_assist::fixed::Skill>,
) -> Result<(), &'static str> {
    if skill.is_some() && keyboard != keys::Mapping::Virtual {
        return Err(
            "Измеренный профиль требует раскладку Virtual Piano. Выберите её или базовые настройки.",
        );
    }
    Ok(())
}

pub(super) fn adaptive_session(
    song: &Song,
    level: &str,
    speed: u8,
    keyboard: keys::Mapping,
    skill: Option<&pianino_assist::fixed::Skill>,
) -> Result<Session, &'static str> {
    compatible_skill(keyboard, skill)?;
    match skill {
        Some(skill) => Session::with_virtual_skill(song, level, speed, skill),
        None => Session::new(song, level, speed),
    }
}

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
        compatible_skill(self.keyboard, self.skill.as_ref())?;
        let session = adaptive_session(
            song,
            &self.level,
            self.speed,
            self.keyboard,
            self.skill.as_ref(),
        )?;
        let mut training = Training::from_session(song, chart, duration, session, self.hints);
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

    pub(super) fn short_native_project() -> Project {
        // Exact existing attempt_review_receipt.fixture_bytes(): one held
        // bass note and eight repeated attacks, with no borrowed song.
        from_hex(concat!(
            "4d546864000000060000000100644d54726b0000006800ff030e417474656d707420726576696577",
            "00ff510307a12000c0000090243c64903c5514803c0064903c5514803c0064903c5514803c00",
            "64903c5514803c0064903c5514803c0064903c5514803c0064903c5514803c0064903c551480240000803c0000ff2f00",
        ))
    }

    pub(super) fn measured_skill(rate: u8) -> pianino_assist::fixed::Skill {
        let json = format!(
            r#"{{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
            "TestedUtc":"2026-12-27T09:00:00.0000000Z","NotesPerSecond":{rate},
            "RepeatGapMs":700,"MaxTravel":8,"ChordKeys":1,
            "TimingOffsetMs":-12.3456789,"TimingSpreadMs":14,"Correct":20,
            "Total":24,"Wrong":2,"VerifiedChords":[]}}"#
        );
        pianino_assist::fixed::Skill::decode(json.as_bytes()).unwrap()
    }

    fn measured(project: &Project, fixed: bool) -> Training {
        let song = project.song();
        let duration = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
            .unwrap()
            + u64::from(pianino_preview::RATE) * 3 / 5;
        Options {
            level: "expert".into(),
            speed: 100,
            hints: true,
            fixed,
            keyboard: keys::Mapping::Virtual,
            skill: Some(measured_skill(1)),
        }
        .prepare(song, &Chart::new(song), duration, project)
        .unwrap()
    }

    #[test]
    fn measured_adaptive_preparation_changes_the_real_part_and_preserves_the_original() {
        let project = short_native_project();
        let original = project.bytes().to_vec();
        let baseline = prepared(
            &project,
            Choice {
                level: Level::Expert,
                fixed: false,
                speed: 100,
            },
            keys::Mapping::Virtual,
        );
        let training = measured(&project, false);
        let mask = training.session.assigned();
        assert_ne!(mask, baseline.session.assigned());
        assert!(mask.iter().any(|&human| human));
        assert!(mask.iter().any(|&human| !human));
        let human: Vec<_> = project
            .song()
            .notes
            .iter()
            .zip(mask)
            .filter_map(|(note, &human)| human.then_some(note))
            .collect();
        for pair in human.windows(2) {
            assert!(pair[1].start_us - pair[0].start_us >= 700_000);
        }
        assert_eq!(
            training.session.virtual_skill_identity(),
            Some(measured_skill(1).identity_bytes())
        );
        assert!(!training.session.fixed_song());
        assert_eq!(project.bytes(), original);
        assert_eq!(training.session.score(), Default::default());
        assert!(!training.active);
    }

    #[test]
    fn measured_fixed_and_adaptive_accept_the_full_virtual_piano_range() {
        // An isolated C2/D2 dyad has separate human/accompaniment ownership;
        // both pitches are below Studio's C3 limit but inside piano61-v1.
        let project = from_hex(
            "4d546864000000060000000100604d54726b000000140090244000902640608024000080260000ff2f00",
        );
        assert_eq!(project.song().notes[0].pitch, 36);
        for fixed in [false, true] {
            let training = measured(&project, fixed);
            assert_eq!(
                training
                    .session
                    .assigned()
                    .iter()
                    .filter(|&&human| human)
                    .count(),
                1
            );
            assert_eq!(training.session.fixed_song(), fixed);
            assert!(training.session.virtual_skill().is_some());
        }
    }

    #[test]
    fn incompatible_selected_profile_is_refused_before_replacing_a_take() {
        let project = short_native_project();
        for fixed in [false, true] {
            let mut training = measured(&project, fixed);
            let mask = training.session.assigned().to_vec();
            let selected = training.session.virtual_skill_identity();
            let result = if fixed {
                training.fixed(keys::Mapping::Studio, 70)
            } else {
                training.adaptive(keys::Mapping::Studio, 70)
            };
            assert!(result.is_err());
            assert_eq!(training.layout, keys::Mapping::Virtual);
            assert_eq!(training.session.speed(), 100);
            assert_eq!(training.session.assigned(), mask);
            assert_eq!(training.session.virtual_skill_identity(), selected);
            let invalid = Options {
                level: "expert".into(),
                speed: 100,
                hints: true,
                fixed,
                keyboard: keys::Mapping::Studio,
                skill: Some(measured_skill(1)),
            }
            .prepare(
                project.song(),
                &Chart::new(project.song()),
                training.length,
                &project,
            );
            assert!(invalid.is_err());
        }
    }

    #[test]
    fn measured_timing_and_scoring_use_the_admitted_profile_until_explicit_restart() {
        let project = short_native_project();
        let mut training = measured(&project, false);
        training.source = pianino_midi::project_file::sha256(project.bytes());
        training.set_title("Measured Assist fixture");
        let mut chart = Chart::new(project.song());
        let mut player = crate::runtime::training_player_fixture(
            training.length,
            training.session.assigned().to_vec(),
        );
        let duration = training
            .apply_start(&mut chart, &mut player, (125_000, 7))
            .unwrap();
        let admitted = training.review_context();
        // This pending choice must not replace the already prepared source,
        // including its exact fractional timing and saved review identity.
        training.skill = None;
        training.active = true;
        training
            .sync(
                &mut player,
                &mut chart,
                crate::runtime::Phase::Finished,
                duration,
            )
            .unwrap();
        assert_eq!(training.session.applied_timing(), Some((-12.3456789, 0)));
        assert_eq!(
            training.session.score().results.miss as usize,
            training.session.total()
        );
        let detail = training.review_candidate.as_ref().unwrap();
        assert_eq!(detail.context, admitted);
        assert_eq!(detail.snapshot.plan.offset_ms, -12.3456789);
        let saved = detail.encode().unwrap();
        let events = training.session.events().to_vec();
        assert!(
            training
                .accept_offer_with(keys::Mapping::Virtual, |_, _| Ok(()))
                .is_err()
        );
        assert_eq!(training.session.events(), events);
        training.adaptive(keys::Mapping::Virtual, 100).unwrap();
        assert_eq!(training.session.virtual_skill_identity(), None);
        assert!(training.session.events().is_empty());
        assert_eq!(
            training
                .review_candidate
                .as_ref()
                .unwrap()
                .encode()
                .unwrap(),
            saved
        );
    }

    #[test]
    fn measured_profile_survives_mode_switch_repeat_and_local_fragment_return() {
        let project = short_native_project();
        let mut training = measured(&project, false);
        let identity = training.session.virtual_skill_identity();
        let adaptive = training.session.assigned().to_vec();
        training.fixed(keys::Mapping::Virtual, 100).unwrap();
        assert!(training.session.fixed_song());
        assert_eq!(training.session.virtual_skill_identity(), identity);
        training.adaptive(keys::Mapping::Virtual, 100).unwrap();
        assert!(!training.session.fixed_song());
        assert_eq!(training.session.assigned(), adaptive);
        training.adaptive(keys::Mapping::Virtual, 70).unwrap();
        assert_eq!(training.session.virtual_skill_identity(), identity);
        let original = training.session.assigned().to_vec();
        training.desk = Some(crate::desk::Desk::new(
            &training.song,
            &training.session,
            false,
            false,
        ));
        let mut chart = Chart::new(project.song());
        let mut player = crate::runtime::training_player_fixture(training.length, original.clone());
        training.start_clip(&mut chart, &mut player).unwrap();
        assert_eq!(training.session.virtual_skill_identity(), identity);
        assert!(!training.session.fixed_song());
        training.cancel(&mut player);
        training.leave_clip(&mut chart, &mut player).unwrap();
        assert_eq!(training.session.virtual_skill_identity(), identity);
        assert_eq!(training.session.assigned(), original);
        assert_eq!(training.session.speed(), 70);
    }

    #[test]
    fn pending_profile_cannot_relabel_an_existing_take_as_a_local_exercise() {
        let project = short_native_project();
        let mut training = measured(&project, false);
        training.source = pianino_midi::project_file::sha256(project.bytes());
        training.set_title("Measured fragment fixture");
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
                duration,
            )
            .unwrap();
        let original = training
            .review_candidate
            .as_ref()
            .unwrap()
            .encode()
            .unwrap();
        let score = training.session.score();
        let events = training.session.events().to_vec();
        let mask = training.session.assigned().to_vec();
        let admitted = training.session.virtual_skill_identity();
        training.desk = Some(crate::desk::Desk::new(
            &training.song,
            &training.session,
            false,
            true,
        ));
        training.skill = Some(measured_skill(2));
        assert!(training.start_clip(&mut chart, &mut player).is_err());
        assert!(training.desk.as_ref().unwrap().backup.is_none());
        assert_eq!(training.session.score(), score);
        assert_eq!(training.session.events(), events);
        assert_eq!(training.session.assigned(), mask);
        assert_eq!(training.session.virtual_skill_identity(), admitted);
        assert_eq!(
            training
                .review_candidate
                .as_ref()
                .unwrap()
                .encode()
                .unwrap(),
            original
        );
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
