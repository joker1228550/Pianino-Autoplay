//! Explicit Learning entries prepare a view, never a scoring run. The last
//! completed result is available while its exact Session is still retained;
//! a new or interrupted attempt cannot masquerade as that result.
use super::{Desk, Page, ReviewOutcome, Training};
use std::ops::Range;

impl Training {
    pub(crate) fn selected_fragment_range(
        project: &pianino_midi::Project,
        ids: &[pianino_midi::NoteId],
    ) -> Result<Option<Range<u64>>, &'static str> {
        let mut range: Option<Range<u64>> = None;
        let clock = &project.song().tempo_map;
        for &id in ids {
            let note = &project
                .info(id)
                .ok_or("Выделенная нота больше не принадлежит открытой композиции")?
                .edited;
            // Use the same rational tick clock as Desk and the original
            // score. Truncate only once, without an intermediate whole-us
            // value or an upward-rounded end beyond the final frame.
            let first = clock
                .tick_to_frame(note.start_tick, pianino_preview::RATE)
                .ok_or("Выделенный участок слишком длинный")?;
            let end = clock
                .tick_to_frame(note.end_tick, pianino_preview::RATE)
                .ok_or("Выделенный участок слишком длинный")?;
            if end <= first {
                return Err("Выделенная нота короче одного звукового кадра");
            }
            range = Some(match range {
                Some(range) => range.start.min(first)..range.end.max(end),
                None => first..end,
            });
        }
        Ok(range)
    }

    pub(crate) fn completed_review_available(&self) -> bool {
        // A bounded display hint. The command below independently compares
        // the complete immutable snapshot once; never rebuild the whole
        // event journal on every canvas paint or accessibility publication.
        !self.active
            && !self.is_saved_clip_active()
            && self.review_candidate.as_ref().is_some_and(|detail| {
                detail.snapshot.outcome == ReviewOutcome::Completed
                    && self.session.events().len() == detail.snapshot.events.len()
                    && self.session.events().last() == detail.snapshot.events.last()
                    && self.session.score() == detail.snapshot.score
            })
    }

    pub(crate) fn open_learning_fragment(
        &mut self,
        count: bool,
        selected: Option<Range<u64>>,
    ) -> Result<(), &'static str> {
        if self.active
            || self.is_saved_clip_active()
            || self.reviews.busy()
            || self.reviews.opened()
            || self.desk.as_ref().is_some_and(|d| d.backup.is_some())
        {
            return Err("Завершите текущее упражнение перед выбором нового фрагмента");
        }
        let finished = self.completed_review_available();
        let mut desk = Desk::new(&self.song, &self.session, finished, count);
        desk.page = Page::Setup;
        if let Some(range) = selected {
            if range.start >= range.end || range.end > *desk.grid.last().unwrap_or(&0) {
                return Err("Выделенный участок больше не принадлежит открытой композиции");
            }
            // The setup always displays its actual bar/time boundaries. Do
            // not claim an arbitrary sub-bar selection remained sample exact.
            desk.first = desk
                .grid
                .partition_point(|&at| at <= range.start)
                .saturating_sub(1)
                .min(desk.grid.len() - 2);
            let end = desk
                .grid
                .partition_point(|&at| at < range.end)
                .clamp(desk.first + 1, desk.grid.len() - 1);
            desk.span = end - desk.first;
        }
        self.cancel_clear();
        self.desk = Some(desk);
        self.history_focus = None;
        self.notice = None;
        Ok(())
    }

    pub(crate) fn open_completed_review(&mut self, count: bool) -> Result<(), &'static str> {
        if !self.completed_review_available()
            || self.reviews.busy()
            || self.reviews.opened()
            || self.desk.as_ref().is_some_and(|d| d.backup.is_some())
        {
            return Err(
                "Завершённого разбора текущей попытки пока нет. Откройте сохранённые разборы",
            );
        }
        let current = self
            .session
            .review_snapshot(&self.song, ReviewOutcome::Completed)?;
        if self
            .review_candidate
            .as_ref()
            .is_none_or(|detail| detail.snapshot != current)
        {
            return Err("Разбор относится к другой попытке. Откройте сохранённые разборы");
        }
        self.cancel_clear();
        self.desk = Some(Desk::new(&self.song, &self.session, true, count));
        self.history_focus = None;
        self.notice = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::Chart, runtime::Phase};

    fn fractional_project() -> pianino_midi::Project {
        // One held bass and two upper attacks. Nonintegral tick/frame times,
        // a tempo change, and pedal release after the last key release.
        let events = [
            (0u32, vec![0xff, 0x51, 3, 0x07, 0xa1, 0x21]), // 500001 us/QN
            (0, vec![0xb0, 64, 127]),
            (0, vec![0x90, 48, 70]),
            (1, vec![0x90, 60, 80]),
            (499, vec![0x80, 60, 0]),
            (0, vec![0xff, 0x51, 3, 0x06, 0x1a, 0x81]), // 400001 us/QN
            (1, vec![0x90, 64, 80]),
            (499, vec![0x80, 64, 0]),
            (1, vec![0x80, 48, 0]),
            (0, vec![0xb0, 64, 0]),
            (0, vec![0xff, 0x2f, 0]),
        ];
        let mut body = Vec::new();
        for (mut delta, event) in events {
            let mut vlq = vec![(delta & 127) as u8];
            while {
                delta >>= 7;
                delta != 0
            } {
                vlq.push((delta & 127) as u8 | 128);
            }
            body.extend(vlq.into_iter().rev());
            body.extend(event);
        }
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x03\xc0MTrk".to_vec();
        bytes.extend((body.len() as u32).to_be_bytes());
        bytes.extend(body);
        pianino_midi::Project::new(&bytes).unwrap()
    }

    #[test]
    fn final_selected_note_uses_rational_ticks_and_keeps_the_held_end() {
        let project = fractional_project();
        let original = project.bytes().to_vec();
        let source = project.song().clone();
        let ids = project.ids();
        let expected = source
            .tempo_map
            .tick_to_frame(source.duration_ticks, pianino_preview::RATE)
            .unwrap();
        let old_end = source
            .notes
            .iter()
            .map(|n| n.end_us)
            .max()
            .unwrap()
            .checked_mul(u64::from(pianino_preview::RATE))
            .unwrap()
            .div_ceil(1_000_000);
        assert!(
            old_end > expected,
            "fixture must reproduce the former terminal-frame overflow"
        );
        let range = Training::selected_fragment_range(&project, ids)
            .unwrap()
            .unwrap();
        assert_eq!(range, 0..expected);
        let chart = Chart::new(&source);
        let mut training = Training::new(&source, &chart, expected, "medium", 100, true).unwrap();
        assert!(
            training
                .open_learning_fragment(false, Some(0..old_end))
                .is_err()
        );
        training.open_learning_fragment(false, Some(range)).unwrap();
        assert_eq!(training.desk.as_ref().unwrap().range(), 0..expected);
        assert_eq!(
            source
                .notes
                .iter()
                .max_by_key(|n| n.end_tick)
                .unwrap()
                .pitch,
            48
        );
        assert_eq!(project.bytes(), original);
        assert_eq!(project.song(), &source);
        assert!(
            source
                .controls()
                .iter()
                .any(|event| matches!(event.message, pianino_midi::ControlMessage::Change(64, _)))
        );
        assert_eq!(training.song, source);
        assert!(!training.active);
    }

    #[test]
    fn selected_note_ids_keep_tempo_changes_and_refuse_stale_rows() {
        let project = fractional_project();
        let source = project.song().clone();
        let last = *project.ids().last().unwrap();
        let note = &project.info(last).unwrap().edited;
        let range = Training::selected_fragment_range(&project, &[last])
            .unwrap()
            .unwrap();
        assert_eq!(
            range.start,
            source
                .tempo_map
                .tick_to_frame(note.start_tick, pianino_preview::RATE)
                .unwrap()
        );
        assert_eq!(
            range.end,
            source
                .tempo_map
                .tick_to_frame(note.end_tick, pianino_preview::RATE)
                .unwrap()
        );
        assert!(range.start > 0);
        assert_eq!(
            Training::selected_fragment_range(&project, &[]).unwrap(),
            None
        );
        assert!(
            Training::selected_fragment_range(
                &project,
                &[pianino_midi::NoteId {
                    track: u16::MAX,
                    ordinal: u32::MAX
                }]
            )
            .is_err()
        );
        assert_eq!(project.song(), &source);
    }

    #[test]
    fn direct_fragment_entry_keeps_idle_player_score_source_and_explicit_range() {
        let mut training = super::super::tests::fixture();
        let source = training.song.clone();
        let assigned = training.session.assigned().to_vec();
        let events = training.session.events().to_vec();
        let mut player = crate::runtime::idle_player_fixture();
        player.cue(1234).unwrap();
        let state = player.read();
        let selected = training.original[2].0..training.original[5].1;
        training
            .open_learning_fragment(true, Some(selected.clone()))
            .unwrap();
        let desk = training.desk.as_ref().unwrap();
        assert!(desk.page == Page::Setup);
        assert!(!desk.finished && desk.backup.is_none());
        assert!(desk.range().start <= selected.start && desk.range().end >= selected.end);
        assert!(desk.count);
        assert_eq!(training.song, source);
        assert_eq!(training.session.assigned(), assigned);
        assert_eq!(training.session.events(), events);
        assert_eq!(training.session.score(), Default::default());
        assert!(!training.active);
        assert_eq!(player.read(), state);
        assert_eq!(player.read().0, Phase::Ready);
        assert_eq!(player.repeat_snapshot().run_id, 0);
    }

    #[test]
    fn stale_fragment_selection_preserves_the_existing_setup() {
        let mut training = super::super::tests::fixture();
        training.open_learning_fragment(false, None).unwrap();
        training.desk.as_mut().unwrap().speed = 70;
        let range = training.desk.as_ref().unwrap().range();
        let owner = training.reviews.owner;
        assert!(training.open_learning_fragment(true, Some(9..9)).is_err());
        assert!(
            training
                .open_learning_fragment(true, Some(0..u64::MAX))
                .is_err()
        );
        assert_eq!(training.desk.as_ref().unwrap().speed, 70);
        assert_eq!(training.desk.as_ref().unwrap().range(), range);
        assert_eq!(training.reviews.owner, owner);
        assert!(!training.active);
    }

    #[test]
    fn completed_review_entry_requires_the_exact_retained_completed_session() {
        let mut training = super::super::tests::fixture();
        assert!(!training.completed_review_available());
        assert!(training.open_completed_review(false).is_err());
        let mut chart = Chart::new(&training.song);
        let mut player = crate::runtime::training_player_fixture(
            training.length,
            training.session.assigned().to_vec(),
        );
        training.apply(&mut chart, &mut player).unwrap();
        training.session.stage_timing(0, 0).unwrap();
        let terminal = training.length + u64::from(pianino_preview::RATE) * 3 / 5;
        training.session.advance(terminal, terminal + 2048).unwrap();
        training.session.finish().unwrap();
        training.capture_review(true);
        assert!(training.completed_review_available());
        let detail = training.review_candidate.clone();
        let score = training.session.score();
        let events = training.session.events().to_vec();
        training.open_completed_review(false).unwrap();
        assert!(training.desk.as_ref().unwrap().page == Page::Review);
        assert_eq!(training.review_candidate, detail);
        assert_eq!(training.session.score(), score);
        assert_eq!(training.session.events(), events);
        assert_eq!(player.read().0, Phase::Ready);
        training.desk = None;
        training.session.restart(70).unwrap();
        assert!(!training.completed_review_available());
        assert!(training.open_completed_review(false).is_err());
        assert_eq!(training.review_candidate, detail);
    }

    #[test]
    fn interrupted_result_and_active_exercise_cannot_be_opened_as_completed() {
        let mut training = super::super::tests::fixture();
        training.review_candidate = Some(super::super::tests::partial());
        assert!(!training.completed_review_available());
        assert!(training.open_completed_review(false).is_err());
        training.active = true;
        assert!(training.open_learning_fragment(false, None).is_err());
        assert!(training.desk.is_none());
    }
}
