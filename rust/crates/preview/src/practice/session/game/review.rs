//! Closed musical result and repeat continuity. Native cleanup authority is
//! checked by the owning host before it exposes a completed GameAttempt.
use super::super::{Previous, ReviewMode, ReviewOutcome, ReviewSnapshot, Series, Timing};
use super::{GameAttempt, GameError};
use pianino_midi::{Song, SongIdentity};

/// Opaque, in-memory comparison of one completed game performance. It is
/// neither an input recording nor a local ranking, and cannot start playback.
#[derive(Clone)]
pub struct GameContinuation {
    source: SongIdentity,
    skill: Vec<u8>,
    timing: Timing,
    ceiling: pianino_assist::Level,
    hints: bool,
    previous: Previous,
}

impl GameAttempt {
    /// Bind the returned musical result to the exact captured source and
    /// measured input, before a host attaches its persistent profile identity.
    pub fn matches_input(&self, song: &Song, skill: &pianino_assist::fixed::Skill) -> bool {
        self.session.source.matches_song(song)
            && self
                .session
                .measured_skill()
                .is_some_and(|used| used.identity_bytes() == skill.identity_bytes())
            && self.prepared.offset_ms() == skill.offset_ms()
    }

    /// Preserve the exact transport clock, including an early attack before
    /// the first source note. A game result has an explicit game mode and
    /// can never be encoded as a fixed local record.
    pub fn review_snapshot(&self, song: &Song) -> Result<ReviewSnapshot, &'static str> {
        if !self.finished || self.cancelled {
            return Err("Подробный игровой разбор доступен только после завершения попытки.");
        }
        let mode = if self.fixed {
            ReviewMode::GameFixed {
                origin_frame: self.origin,
            }
        } else {
            ReviewMode::GameAdaptive {
                origin_frame: self.origin,
            }
        };
        self.session
            .snapshot_for_mode(song, ReviewOutcome::Completed, Some(mode))
    }

    /// Retain only the previous closed attempt needed by the two-complete-
    /// performance rule for a short piece. Fixed/aborted attempts never count.
    pub fn continuation(&self) -> Option<GameContinuation> {
        if !self.finished || self.cancelled || self.fixed {
            return None;
        }
        Some(GameContinuation {
            source: self.session.source.identity.clone(),
            skill: self.session.measured_skill()?.identity_bytes(),
            timing: self.session.take.timing?,
            ceiling: self.ceiling(),
            hints: self.session.hints,
            previous: self.session.series.previous.as_ref()?.clone(),
        })
    }

    /// Apply comparison data only to the same fresh game chart and measured
    /// profile. A different level, source, tempo map or calibration starts a
    /// new series; no prior score or input event enters the new take.
    pub fn continue_series(&mut self, previous: &GameContinuation) -> Result<(), GameError> {
        if !self.is_fresh() || self.fixed {
            return Err(GameError::State);
        }
        if self.session.source.identity != previous.source
            || self.session.pending != previous.timing
            || self.ceiling() != previous.ceiling
            || self.session.hints != previous.hints
            || self
                .session
                .measured_skill()
                .is_none_or(|skill| skill.identity_bytes() != previous.skill)
        {
            return Err(GameError::State);
        }
        self.session.series = Series {
            timing: previous.timing,
            previous: Some(previous.previous.clone()),
            ..Series::default()
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    fn measured_fixture() -> Skill {
        Skill::decode(br#"{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-26T01:00:00.0000000Z","NotesPerSecond":3,"RepeatGapMs":200,"MaxTravel":8,"ChordKeys":1,"TimingOffsetMs":0,"TimingSpreadMs":1,"Correct":12,"Total":12,"Wrong":0,"VerifiedChords":[]}"#).unwrap()
    }

    use super::*;
    use crate::practice::session::tests::song;
    use crate::{
        RATE,
        practice::{Grade, Session},
    };
    use pianino_assist::{
        Level,
        fixed::Skill,
        game::{PianoKey, Projection},
    };
    use std::sync::atomic::AtomicBool;

    fn projection() -> Projection {
        let mut keys = [None; 128];
        for (position, &key) in b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM".iter().enumerate() {
            keys[position] = PianoKey::from_legacy_vk(key);
        }
        Projection::new(keys).unwrap()
    }

    fn prepare(source: &Song, name: &str, offset: f64, fixed: bool) -> GameAttempt {
        let mut session = Session::with_skill(
            source,
            name,
            100,
            &measured_fixture(),
            &pianino_assist::fixed::Skill::record_layout(),
        )
        .unwrap();
        session.stage_skill(offset).unwrap();
        if fixed {
            GameAttempt::prepare_fixed(session, &projection(), 0, 3000, &AtomicBool::new(false))
        } else {
            GameAttempt::prepare(session, &projection(), 0, 3000, &AtomicBool::new(false))
        }
        .unwrap()
    }

    fn play(game: &mut GameAttempt) {
        let notes: Vec<_> = game
            .session
            .source
            .attacks
            .iter()
            .enumerate()
            .filter(|(_, note)| game.session.take.assigned[note.id as usize])
            .map(|(index, note)| (game.session.source.frames[index] + game.origin, note.pitch))
            .collect();
        for (frame, pitch) in notes {
            game.advance(frame, frame).unwrap();
            assert_eq!(
                game.press(pitch, frame).unwrap().unwrap().grade,
                Grade::Perfect
            );
        }
        game.advance(game.duration_frame(), game.duration_frame())
            .unwrap();
        game.finish().unwrap();
    }

    #[test]
    fn game_review_retains_early_first_attack_and_source_clock_without_local_ranking() {
        let source = song([(0, 60), (2000, 62)]);
        for fixed in [false, true] {
            let mut game = prepare(&source, "expert", 0.0, fixed);
            assert!(game.review_snapshot(&source).is_err());
            let frame = game.origin - u64::from(RATE) / 50;
            game.advance(frame, frame).unwrap();
            game.press(60, frame).unwrap();
            game.advance(game.duration_frame(), game.duration_frame())
                .unwrap();
            game.finish().unwrap();
            let review = game.review_snapshot(&source).unwrap();
            assert!(review.plan.mode.is_game());
            assert_eq!(review.plan.mode.origin_frame(), game.origin);
            assert_eq!(review.events[0].expected_frame, Some(game.origin));
            assert_eq!(review.events[0].actual_frame, Some(frame));
            assert_eq!(review.events[0].error_ms, Some(-20.0));
            assert!(!review.plan.virtual_keys);
            assert!(review.problems().unwrap().is_empty());
            assert!(
                game.session
                    .review_snapshot(&source, ReviewOutcome::Completed)
                    .is_err()
            );
            let mut changed = source.clone();
            changed.notes[1].velocity ^= 1;
            assert!(game.review_snapshot(&changed).is_err());
            let mut forged = review.clone();
            forged.plan.mode = ReviewMode::Fixed;
            assert!(forged.validate().is_err());
            let mut interrupted = review;
            interrupted.outcome = ReviewOutcome::Interrupted;
            assert!(interrupted.validate().is_err());
            game.cancel();
            assert!(game.review_snapshot(&source).is_err());
            assert!(game.continuation().is_none());
        }
    }

    #[test]
    fn two_completed_game_repeats_earn_offer_without_importing_prior_score() {
        let source = song((0..20).map(|i| (i * 250, 60 + ((i % 3) * 2) as u8)));
        let mut first = prepare(&source, "easy", 0.0, false);
        play(&mut first);
        assert_eq!(first.offer(), None);
        let prior = first.continuation().unwrap();
        let mut next = prepare(&source, "easy", 0.0, false);
        next.continue_series(&prior).unwrap();
        assert_eq!(next.score().results.hits(), 0);
        assert!(next.session.events().is_empty());
        assert_eq!(next.offer(), None);
        play(&mut next);
        assert_eq!(next.offer(), Some(Level::Medium));
        assert_eq!(next.ceiling(), Level::Easy);
        assert_eq!(
            next.session.take.plan.as_ref().unwrap().levels(),
            &[Level::Easy]
        );
        let mut stopped = prepare(&source, "easy", 0.0, false);
        stopped.continue_series(&prior).unwrap();
        stopped.cancel();
        assert!(stopped.continuation().is_none());
        assert!(stopped.review_snapshot(&source).is_err());
    }

    #[test]
    fn game_repeat_refuses_different_source_level_profile_timing_or_used_take() {
        let source = song((0..20).map(|i| (i * 250, 60 + ((i % 3) * 2) as u8)));
        let mut first = prepare(&source, "easy", 0.0, false);
        play(&mut first);
        let prior = first.continuation().unwrap();
        let mut foreign = source.clone();
        foreign.notes[0].velocity ^= 1;
        assert!(
            prepare(&foreign, "easy", 0.0, false)
                .continue_series(&prior)
                .is_err()
        );
        assert!(
            prepare(&source, "medium", 0.0, false)
                .continue_series(&prior)
                .is_err()
        );
        assert!(
            prepare(&source, "easy", 1.0, false)
                .continue_series(&prior)
                .is_err()
        );
        assert!(
            prepare(&source, "easy", 0.0, true)
                .continue_series(&prior)
                .is_err()
        );
        let mut used = prepare(&source, "easy", 0.0, false);
        used.advance(1, 1).unwrap();
        assert!(used.continue_series(&prior).is_err());
    }

    #[test]
    fn completed_game_review_keeps_ceil_terminal_sample_after_fractional_source_frame() {
        let source = song([(0, 60), (2001, 62)]);
        for fixed in [false, true] {
            let mut game = prepare(&source, "expert", 0.0, fixed);
            play(&mut game);
            let review = game.review_snapshot(&source).unwrap();
            assert_eq!(
                review.reached_frame,
                review.plan.source_duration + crate::RELEASE + game.origin_frame() + 1
            );
            let mut extra = review;
            extra.reached_frame += 1;
            assert!(extra.validate().is_err());
        }
    }
}
