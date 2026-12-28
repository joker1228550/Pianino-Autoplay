//! Pure preparation for ordinary Game Assist. Fixed and adaptive choices
//! retain the selected profile and are checked before any target or native
//! helper is opened. Game tempo remains an explicit 100% choice.
use super::{Choice, fixed_virtual_session};
use crate::keys;
use pianino_assist::fixed::Skill;
use pianino_midi::Project;
use pianino_neon::acapella::{
    game_performance::{Settings, payload::Payload},
    game_performance_live::guide::Guide,
};
use std::sync::atomic::AtomicBool;

pub(crate) struct Prepared {
    pub payload: Payload,
    pub guide: Guide,
}

impl Prepared {
    pub fn new(
        project: &Project,
        keyboard: keys::Mapping,
        choice: Choice,
        skill: Option<&Skill>,
        hints: bool,
        settings: Settings,
    ) -> Result<Self, String> {
        if keyboard != keys::Mapping::Virtual {
            return Err("Для игрового Assist выберите раскладку Virtual Piano.".into());
        }
        if choice.speed != 100 {
            return Err(
                "Игровой Assist исполняется при темпе 100%. Тренировочный темп выберите «На ПК»."
                    .into(),
            );
        }
        let mut song = project.song().clone();
        song.notes.retain(|note| note.channel != 9);
        let clock = crate::virtual_score::sheet_clock(project);
        let mut session = if choice.fixed {
            fixed_virtual_session(&song, clock.as_deref(), choice, skill)?
        } else {
            pianino_preview::practice::Session::new_virtual_adaptive(
                &song,
                choice.name(),
                choice.speed,
                skill,
            )?
        };
        session.set_hints(hints);
        let payload = Payload::capture(
            project,
            &session,
            &keyboard.preparation(),
            settings,
            hints,
            &AtomicBool::new(false),
        )?;
        let guide = Guide::prepare(payload.fixed_plan())?;
        Ok(Self { payload, guide })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_assist::Level;
    use pianino_neon::acapella::continuous_cue::CuePosition;

    fn source() -> Project {
        super::super::tests::short_native_project()
    }

    fn settings(skill: Option<&Skill>) -> Settings {
        Settings {
            document: 17,
            timing: (skill.map_or(0., Skill::offset_ms), 0),
            source_lead_ms: 1000,
            max_late_ms: 20,
        }
    }

    #[test]
    fn game_preserves_the_shared_fixed_mask_and_fractional_skill_without_starting() {
        let project = source();
        let source_bytes = project.bytes().to_vec();
        let measured = super::super::tests::measured_skill(3);
        for skill in [None, Some(&measured)] {
            for level in Level::ALL {
                let choice = Choice {
                    level,
                    ..Choice::default()
                };
                let fixed = fixed_virtual_session(project.song(), None, choice, skill).unwrap();
                let prepared = Prepared::new(
                    &project,
                    keys::Mapping::Virtual,
                    choice,
                    skill,
                    true,
                    settings(skill),
                )
                .unwrap();
                let restored = prepared.payload.fixed_plan();
                assert_eq!(restored.assigned(), fixed.assigned());
                assert_eq!(restored.timing(), settings(skill).timing);
                assert_eq!(prepared.guide.at(None), None);
                assert_eq!(
                    prepared.guide.at(Some(-1)).unwrap().position,
                    CuePosition::BeforeMidi
                );
                let summary = prepared.payload.summary();
                assert_eq!(summary.speed, 100);
                assert_eq!(
                    summary.human_notes + summary.accompaniment_notes,
                    project.song().notes.len()
                );
                assert_eq!(summary.level, level);
                if skill.is_none() {
                    // The default one-key hand starts the long bass. It
                    // remains held across all eight upper attacks, so each
                    // fixed level preserves one Human and eight Program notes.
                    assert_eq!((summary.human_notes, summary.accompaniment_notes), (1, 8));
                }
                assert!(fixed.events().is_empty());
                assert!(fixed.applied_timing().is_none());
            }
        }
        assert_eq!(project.bytes(), source_bytes);
        assert_eq!(project.revision(), 0);
    }

    #[test]
    fn unsupported_game_choices_fail_without_substitution() {
        let project = source();
        for (keyboard, choice) in [
            (keys::Mapping::Studio, Choice::default()),
            (
                keys::Mapping::Virtual,
                Choice {
                    speed: 85,
                    ..Choice::default()
                },
            ),
        ] {
            assert!(Prepared::new(&project, keyboard, choice, None, true, settings(None)).is_err());
        }
        let skill = super::super::tests::measured_skill(3);
        assert!(
            Prepared::new(
                &project,
                keys::Mapping::Virtual,
                Choice::default(),
                Some(&skill),
                true,
                settings(None)
            )
            .is_err()
        );
    }

    #[test]
    fn ordinary_adaptive_preparation_retains_ceiling_source_and_all_checked_phrases() {
        let project = Project::new(include_bytes!(
            "../../../../../fixtures/p09/assist-adaptive-exercise.mid"
        ))
        .unwrap();
        let original = project.bytes().to_vec();
        for level in Level::ALL {
            let choice = Choice {
                level,
                fixed: false,
                speed: 100,
            };
            let prepared = Prepared::new(
                &project,
                keys::Mapping::Virtual,
                choice,
                None,
                true,
                settings(None),
            )
            .unwrap();
            let summary = prepared.payload.summary();
            assert!(summary.adaptive);
            assert_eq!(summary.level, level);
            assert_eq!(summary.phrase_count, 6);
            assert_eq!(summary.original_notes, 144);
            assert_eq!(summary.human_notes + summary.accompaniment_notes, 144);
            assert!(summary.maximum_expected_attacks >= summary.expected_attacks);
            assert!(summary.maximum_program_edges >= summary.program_edges);
            assert!(prepared.payload.fixed_plan().is_adaptive());
            // A parent wall clock has no authority to display an adaptive
            // mask. Only a child's committed observation may reveal it.
            assert_eq!(prepared.guide.at(Some(0)), None);
        }
        assert_eq!(project.bytes(), original);
        assert_eq!(project.revision(), 0);
    }
}
