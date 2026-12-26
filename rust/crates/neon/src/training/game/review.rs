use super::Input;
use crate::session::attempt_review::{Context, Detail};
use pianino_midi::project_file::{encode_layers, sha256};
use pianino_preview::practice::{GameAttempt, GameContinuation, Level};

pub(crate) struct Completed {
    pub detail: Result<Detail, String>,
    pub continuation: Option<GameContinuation>,
    pub offer: Option<Level>,
    pub ceiling: Level,
}

impl Input {
    /// Run after the coordinator joined a naturally completed and cleaned
    /// game attempt. This only builds data; saving still requires Save.
    pub(crate) fn completed(&self, attempt: GameAttempt, title: &str, target: &str) -> Completed {
        if !attempt.matches_input(self.song(), &self.skill) || !attempt.is_finished() {
            return Completed {
                detail: Err(
                    "Завершённая игровая попытка не соответствует выбранной партии и профилю."
                        .into(),
                ),
                continuation: None,
                offer: None,
                ceiling: attempt.ceiling(),
            };
        }
        let detail = (|| {
            let snapshot = attempt
                .review_snapshot(self.song())
                .map_err(str::to_owned)?;
            let project =
                encode_layers(&self.project, [None, None], 0, "review").map_err(str::to_owned)?;
            let mut input = b"Pianino.GameAttemptInput.v1\0".to_vec();
            input.extend(self.skill.identity_bytes());
            if let Some(accepted) = &self.accepted_input {
                let identity = accepted.identity();
                input.extend(identity.reviewed_midi);
                if let Some(profile) = identity.profile_file {
                    input.extend(profile);
                }
            }
            input.extend((target.len() as u64).to_le_bytes());
            input.extend(target.as_bytes());
            let now = crate::session::attempts::clock();
            let title: String = title
                .chars()
                .filter(|c| !c.is_control())
                .take(512)
                .collect();
            let detail = Detail {
                id: now,
                created_ms: (now / 1_000_000).min(u128::from(u64::MAX)) as u64,
                title: format!("Игровой Assist · {title}"),
                context: Context {
                    source_digest: sha256(self.project.bytes()),
                    project_digest: sha256(&project),
                    input_digest: sha256(&input),
                },
                snapshot,
            };
            detail.validate().map_err(str::to_owned)?;
            Ok(detail)
        })();
        Completed {
            detail,
            continuation: attempt.continuation(),
            offer: attempt.offer(),
            ceiling: attempt.ceiling(),
        }
    }
}

#[cfg(test)]
mod tests {
    fn measured_fixture() -> Skill {
        Skill::decode(br#"{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-26T01:00:00.0000000Z","NotesPerSecond":3,"RepeatGapMs":200,"MaxTravel":8,"ChordKeys":1,"TimingOffsetMs":0,"TimingSpreadMs":1,"Correct":12,"Total":12,"Wrong":0,"VerifiedChords":[]}"#).unwrap()
    }

    use super::super::tests::{choice, project};
    use super::*;
    use crate::keys::Mapping;
    use pianino_assist::fixed::Skill;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn completed_game_detail_binds_original_project_profile_and_target_without_local_record() {
        let project = project();
        let input =
            Input::capture(&project, Mapping::Virtual, Some(&measured_fixture()), true).unwrap();
        let mut ready = input
            .prepare(choice(false), &AtomicBool::new(false))
            .unwrap();
        let origin = ready.attempt.origin_frame();
        ready.attempt.advance(origin, origin).unwrap();
        ready.attempt.press(60, origin).unwrap();
        let end = ready.attempt.duration_frame();
        ready.attempt.advance(end, end).unwrap();
        ready.attempt.finish().unwrap();
        let result = input.completed(ready.attempt, "Моя композиция", "Owned target · PID 123");
        let detail = result.detail.unwrap();
        assert!(detail.snapshot.plan.mode.is_game());
        assert_eq!(detail.context.source_digest, sha256(project.bytes()));
        assert_eq!(detail.snapshot.score.results.hits(), 1);
        assert_eq!(detail.title, "Игровой Assist · Моя композиция");
        assert_eq!(Detail::decode(&detail.encode().unwrap()).unwrap(), detail);
        assert!(result.continuation.is_some());
        assert!(result.offer.is_none());
    }
}
