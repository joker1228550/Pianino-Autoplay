//! Preparation of the exact next game attempt, separate from the retained
//! local Training, its score and the user's saved local tempo preference.
use super::setup::Choice;
use crate::keys::Mapping;
use pianino_assist::{
    fixed::Skill,
    game::{Counts, Issue, PianoKey, Projection},
};
use pianino_midi::Project;
use pianino_preview::practice::{GameAttempt, GameError, Session};
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) const LOOKAHEAD_MS: u32 = 3000;
pub(crate) const LEAD_IN_MS: u16 = 3000;

#[derive(Clone)]
pub(crate) struct Input {
    project: Project,
    skill: Skill,
    hints: bool,
}

pub(crate) struct Prepared {
    pub attempt: GameAttempt,
    pub summary: Summary,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Summary {
    pub choice: Choice,
    pub counts: Counts,
    pub phrases: usize,
    pub checked_variants: usize,
    pub offset_ms: f64,
}

impl Summary {
    pub fn mode(&self) -> String {
        if self.choice.fixed {
            format!("Фиксированная помощь · {}", self.choice.level.label())
        } else {
            format!("Адаптивная помощь · предел «{}»", self.choice.level.label())
        }
    }

    pub fn counts_label(&self) -> String {
        let Counts { human, automatic } = self.counts;
        let total = human + automatic;
        format!(
            "На старте: ваша партия {human}/{total} атак ({:.1}%); сопровождение {automatic} ({:.1}%).",
            human as f64 * 100.0 / total.max(1) as f64,
            automatic as f64 * 100.0 / total.max(1) as f64,
        )
    }
}

impl Input {
    pub fn capture(
        project: &Project,
        mapping: Mapping,
        skill: Option<&Skill>,
        hints: bool,
    ) -> Result<Self, &'static str> {
        if mapping != Mapping::Virtual {
            return Err(
                "Для игрового Assist выберите Virtual Piano: измеренный профиль относится к этой раскладке.",
            );
        }
        let skill = skill.ok_or(
            "Сначала выберите измеренный профиль в «Профиль и помощь» или пройдите оценку уровня.",
        )?;
        if project.song().notes.len() > pianino_assist::game::MAX_NOTES {
            return Err(
                "В игровом Assist допустимо до 100 000 нот. Подготовьте отдельный меньший фрагмент.",
            );
        }
        Ok(Self {
            project: project.clone(),
            skill: skill.clone(),
            hints,
        })
    }

    pub fn profile_label(&self) -> String {
        let (rate, chord, verified) = self.skill.limits();
        format!(
            "Измеренный профиль · {rate:.1} нот/с · аккорд {chord} · подтверждено {verified} сочетаний"
        )
    }

    pub fn prepare(&self, choice: Choice, stop: &AtomicBool) -> Result<Prepared, String> {
        if stop.load(Ordering::Acquire) {
            return Err("Подготовка отменена.".into());
        }
        // 50/70/85% belongs to local learning. Game playback always keeps
        // the source tempo, without modifying the saved local preference.
        let choice = Choice {
            speed: 100,
            ..choice
        };
        let mut session = Session::with_skill(self.project.song(), choice.name(), 100, &self.skill)
            .map_err(str::to_owned)?;
        session.set_hints(self.hints);
        session
            .stage_skill(self.skill.offset_ms())
            .map_err(str::to_owned)?;
        let mut keys = [None; 128];
        for &key in b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM" {
            keys[usize::from(key)] = PianoKey::from_legacy_vk(key);
        }
        let projection = Projection::new(keys)
            .map_err(|_| "Не удалось сопоставить профиль физической раскладке.")?;
        let attempt = if choice.fixed {
            GameAttempt::prepare_fixed(session, &projection, LOOKAHEAD_MS, LEAD_IN_MS, stop)
        } else {
            GameAttempt::prepare(session, &projection, LOOKAHEAD_MS, LEAD_IN_MS, stop)
        }
        .map_err(explain)?;
        let proof = attempt.prepared();
        let counts = proof
            .phrases()
            .iter()
            .fold(Counts::default(), |mut counts, phrase| {
                let part = phrase.variant(choice.level).counts();
                counts.human += part.human;
                counts.automatic += part.automatic;
                counts
            });
        let summary = Summary {
            choice,
            counts,
            phrases: proof.phrases().len(),
            checked_variants: proof.checked_variants(),
            offset_ms: proof.offset_ms(),
        };
        Ok(Prepared { attempt, summary })
    }
}

fn explain(error: GameError) -> String {
    match error {
        GameError::Cancelled => "Подготовка отменена.".into(),
        GameError::UnmeasuredProfile => "Выберите измеренный профиль для игрового Assist.".into(),
        GameError::Clock => "Не удалось подготовить шкалу времени. Игровой Assist использует исходный темп и отдельный отсчёт.".into(),
        GameError::State => "Нужна новая целая партия. Исходная локальная попытка сохранена.".into(),
        GameError::Session(reason) => reason.into(),
        GameError::Preparation(failure) => {
            let reason = match failure.issue {
                Issue::Cancelled => "подготовка отменена",
                Issue::TooManyNotes { .. } => "превышен предел 100 000 нот",
                Issue::InvalidPhrases => "нет подходящего деления на фразы или превышен предел 256 фраз",
                Issue::ShortAutomaticHold { .. } => "в сопровождении есть слишком короткое удержание",
                Issue::Conflict { .. } => "пересекаются физическая клавиша или Shift в двух партиях",
                Issue::UnsafeRest { .. } | Issue::UnsafeTransition { .. } => "между вариантами нет безопасной границы перехода",
                Issue::MissingOwners { .. } => "не во всех вариантах есть обе партии",
                Issue::UnmappedInput { .. } | Issue::UnsupportedAutomatic { .. } => "часть нот не помещается в игровую раскладку",
                Issue::InvalidOffset => "временная поправка профиля недопустима",
                Issue::InvalidHorizon { .. } => "недопустимое окно подсказки",
                Issue::Allocation => "не хватает памяти для подготовки",
                Issue::InvalidNote { .. } | Issue::UnavailableOwner { .. } => "не удалось однозначно распределить исходные ноты",
            };
            match failure.phrase {
                Some(index) => format!("Партия недоступна: {reason} (фраза {}). Вернитесь к адаптации или редактору.", index + 1),
                None => format!("Партия недоступна: {reason}. Вернитесь к адаптации или редактору."),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_preview::practice::Level;

    fn project() -> Project {
        // Two isolated original attacks; each physical hold is 100ms.
        let track = [
            0, 144, 60, 90, 20, 128, 60, 0, 0x82, 0x7c, 144, 62, 80, 20, 128, 62, 0, 0, 255, 47, 0,
        ];
        let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\0\x64MTrk".to_vec();
        midi.extend((track.len() as u32).to_be_bytes());
        midi.extend(track);
        Project::new(&midi).unwrap()
    }

    fn choice(fixed: bool) -> Choice {
        Choice {
            level: Level::Expert,
            fixed,
            speed: 50,
        }
    }

    #[test]
    fn game_input_requires_selected_measured_profile_and_compatible_keyboard() {
        let source = project();
        assert!(Input::capture(&source, Mapping::Virtual, None, true).is_err());
        assert!(Input::capture(&source, Mapping::Studio, Some(&Skill::default()), true).is_err());
        assert!(Input::capture(&source, Mapping::Virtual, Some(&Skill::default()), true).is_ok());
    }

    #[test]
    fn game_preparation_keeps_source_and_local_tempo_while_binding_exact_fresh_attempt() {
        let source = project();
        let before = source.bytes().to_vec();
        let selected = choice(false);
        let input =
            Input::capture(&source, Mapping::Virtual, Some(&Skill::default()), true).unwrap();
        for fixed in [false, true] {
            let ready = input
                .prepare(Choice { fixed, ..selected }, &AtomicBool::new(false))
                .unwrap();
            assert!(ready.attempt.is_fresh());
            assert_eq!(ready.summary.choice.speed, 100);
            assert_eq!(ready.summary.choice.fixed, fixed);
            assert_eq!(
                ready.summary.counts,
                Counts {
                    human: 1,
                    automatic: 1
                }
            );
            assert_eq!(ready.summary.checked_variants, ready.summary.phrases * 5);
            assert_eq!(ready.attempt.prepared().notes()[1].start_us, 2_000_000);
            assert_eq!(
                ready.attempt.origin_frame(),
                3 * u64::from(pianino_preview::RATE)
            );
        }
        assert_eq!(selected.speed, 50);
        assert_eq!(source.bytes(), before);
        assert!(input.prepare(selected, &AtomicBool::new(true)).is_err());
    }

    #[test]
    fn game_summary_names_initial_shares_without_claiming_results_or_changing_tempo() {
        let input =
            Input::capture(&project(), Mapping::Virtual, Some(&Skill::default()), true).unwrap();
        let ready = input
            .prepare(choice(false), &AtomicBool::new(false))
            .unwrap();
        assert!(ready.summary.mode().contains("предел «Эксперт»"));
        assert_eq!(
            ready.summary.counts_label(),
            "На старте: ваша партия 1/2 атак (50.0%); сопровождение 1 (50.0%)."
        );
    }

    #[test]
    fn all_game_choices_keep_fractional_measured_offset_and_source_tempo() {
        let skill = Skill::decode(
            br#"{
            "Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
            "TestedUtc":"2026-12-16T01:02:03.0000000Z","NotesPerSecond":3,
            "RepeatGapMs":200,"MaxTravel":8,"ChordKeys":1,
            "TimingOffsetMs":-12.3456789,"TimingSpreadMs":14,"Correct":20,
            "Total":24,"Wrong":2,"VerifiedChords":[]
        }"#,
        )
        .unwrap();
        let input = Input::capture(&project(), Mapping::Virtual, Some(&skill), false).unwrap();
        let identity = skill.identity_bytes();
        for fixed in [false, true] {
            for level in Level::ALL {
                for local_speed in [50, 70, 85, 100] {
                    let selected = Choice {
                        level,
                        fixed,
                        speed: local_speed,
                    };
                    let ready = input.prepare(selected, &AtomicBool::new(false)).unwrap();
                    assert_eq!(ready.summary.choice.speed, 100);
                    assert_eq!(ready.summary.choice.level, level);
                    assert_eq!(ready.summary.choice.fixed, fixed);
                    assert_eq!(
                        ready.summary.offset_ms.to_bits(),
                        skill.offset_ms().to_bits()
                    );
                    assert_eq!(
                        ready.attempt.prepared().offset_ms().to_bits(),
                        skill.offset_ms().to_bits()
                    );
                    assert!(ready.attempt.is_fresh());
                    assert!(ready.summary.counts.human > 0 && ready.summary.counts.automatic > 0);
                    assert_eq!(ready.attempt.prepared().notes()[1].start_us, 2_000_000);
                }
            }
        }
        assert_eq!(skill.identity_bytes(), identity);
    }

    #[test]
    fn ordinary_r2_original_fixture_has_safe_measured_game_shares() {
        let mut track = vec![0, 144, 36, 60];
        for _ in 0..8 {
            track.extend([100, 144, 60, 85, 20, 128, 60, 0]);
        }
        track.extend([0, 128, 36, 0, 0, 255, 47, 0]);
        let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\0\x64MTrk".to_vec();
        midi.extend((track.len() as u32).to_be_bytes());
        midi.extend(track);
        let source = Project::new(&midi).unwrap();
        let skill = Skill::decode(include_bytes!(
            "../../../../baseline/fixtures/unified-r2-skill.json"
        ))
        .unwrap();
        let input = Input::capture(&source, Mapping::Virtual, Some(&skill), true).unwrap();
        for fixed in [false, true] {
            for level in Level::ALL {
                let ready = input
                    .prepare(
                        Choice {
                            level,
                            fixed,
                            speed: 100,
                        },
                        &AtomicBool::new(false),
                    )
                    .unwrap();
                let human = if level < Level::Hard { 2 } else { 4 };
                assert_eq!(
                    ready.summary.counts,
                    Counts {
                        human,
                        automatic: 9 - human
                    }
                );
                assert_eq!(ready.summary.offset_ms, 20.125);
            }
        }
    }
}
