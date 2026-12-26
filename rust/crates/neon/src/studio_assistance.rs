//! Read-only Studio descriptions. The active take and the next saved profile
//! are distinct owners; changing a preference cannot relabel a retained take.
use crate::{assist_preferences::Settings, training::Training, training::setup::Choice};

pub(crate) fn current(training: &Training) -> String {
    let choice = Choice::current(training);
    let mode = if training.is_saved_clip_active()
        || training
            .desk
            .as_ref()
            .is_some_and(|desk| desk.backup.is_some())
    {
        "учебный фрагмент · партия зафиксирована".into()
    } else if choice.fixed {
        format!("фиксированная сложность «{}»", choice.level.label())
    } else {
        format!("по моему уровню · предел «{}»", choice.level.label())
    };
    format!("Сейчас: {mode} · {}%", choice.speed)
}

pub(crate) fn next_profile(settings: &Settings) -> String {
    settings.profile.as_ref().map_or_else(
        || "Следующий профиль: базовый · без оценки".into(),
        |profile| {
            let (rate, chord, _) = profile.skill().limits();
            format!("Следующий профиль: измерен · {rate:.1} нот/с · аккорд {chord}")
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{desk::Desk, keys, model::Chart, training::setup::Options};
    use pianino_midi::Project;
    use pianino_preview::{RATE, practice::Level};

    fn training(fixed: bool, speed: u8) -> Training {
        // Four basic two-note attacks; no borrowed musical passage.
        let mut track = Vec::new();
        for _ in 0..4 {
            track.extend([
                100, 144, 48, 70, 0, 144, 60, 85, 20, 128, 48, 0, 0, 128, 60, 0,
            ]);
        }
        track.extend([0, 255, 47, 0]);
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x64MTrk".to_vec();
        bytes.extend((track.len() as u32).to_be_bytes());
        bytes.extend(track);
        let project = Project::new(&bytes).unwrap();
        let song = project.song();
        let duration = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, RATE)
            .unwrap();
        Options {
            level: "easy".into(),
            speed,
            fixed,
            hints: true,
            keyboard: keys::Mapping::Studio,
            skill: None,
        }
        .prepare(song, &Chart::new(song), duration, &project)
        .unwrap()
    }

    #[test]
    fn current_take_caption_is_independent_of_the_next_saved_choice_and_profile() {
        for fixed in [false, true] {
            for speed in [70, 100] {
                let training = training(fixed, speed);
                let before = (
                    training.session.score(),
                    training.session.events().to_vec(),
                    training.session.assigned().to_vec(),
                    training.session.applied_timing(),
                );
                let expected = if fixed {
                    format!("Сейчас: фиксированная сложность «Лёгкий» · {speed}%")
                } else {
                    format!("Сейчас: по моему уровню · предел «Лёгкий» · {speed}%")
                };
                let mut next = Settings::default();
                assert_eq!(current(&training), expected);
                assert_eq!(
                    next_profile(&next),
                    "Следующий профиль: базовый · без оценки"
                );
                next.choice = Choice {
                    level: Level::Expert,
                    fixed: !fixed,
                    speed: 50,
                };
                next.profile = Some(
                    crate::assist_preferences::Profile::read(
                        br#"{
                    "Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
                    "TestedUtc":"2026-12-16T01:00:00.1234567Z","NotesPerSecond":3,
                    "RepeatGapMs":200,"MaxTravel":8,"ChordKeys":1,
                    "TimingOffsetMs":-12.3456789,"TimingSpreadMs":14,"Correct":20,
                    "Total":24,"Wrong":2,"VerifiedChords":[]
                }"#
                        .to_vec(),
                    )
                    .unwrap(),
                );
                for _ in 0..3 {
                    assert_eq!(current(&training), expected);
                    assert_eq!(
                        next_profile(&next),
                        "Следующий профиль: измерен · 3.0 нот/с · аккорд 1"
                    );
                }
                assert_eq!(
                    (
                        training.session.score(),
                        training.session.events().to_vec(),
                        training.session.assigned().to_vec(),
                        training.session.applied_timing()
                    ),
                    before
                );
                assert!(!training.active);
            }
        }
    }

    #[test]
    fn prepared_fragment_is_not_mislabeled_as_adaptive_or_a_whole_fixed_song() {
        let mut training = training(false, 100);
        training.desk = Some(Desk::new(&training.song, &training.session, false, false));
        training.desk.as_mut().unwrap().speed = 70;
        let mut chart = Chart::new(&training.song);
        let mut player = crate::runtime::training_player_fixture(
            training.length,
            training.session.assigned().to_vec(),
        );
        training.start_clip(&mut chart, &mut player).unwrap();
        assert!(!training.session.fixed_song());
        assert_eq!(
            current(&training),
            "Сейчас: учебный фрагмент · партия зафиксирована · 70%"
        );
        assert_eq!(player.read().0, crate::runtime::Phase::Ready);
        assert!(training.session.events().is_empty());
    }
}
