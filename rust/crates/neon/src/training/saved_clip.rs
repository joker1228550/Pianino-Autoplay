//! An explicitly requested new exercise may borrow a saved plan only when
//! the currently opened project and input profile still match exactly.
//! The original live take is moved aside, never reconstructed from events.
use super::{Desk, Grade, ReviewContext, ReviewDetail, Session, Training, reviews};
use crate::{model::Chart, session::attempt_review::Receipt};
use pianino_midi::{Project, project_file};
use std::{
    ops::Range,
    sync::atomic::{AtomicU64, Ordering},
};

const STALE: &str = "Разбор или текущая партия изменились. Выберите участок ещё раз";
const CONTEXT: &str =
    "Другая версия партии или профиль ввода. Разбор доступен только для просмотра";
const ACTIVE: &str = "Остановите упражнение перед возвратом к разбору";

struct Guard {
    owner: u64,
    revision: u64,
    receipt: Receipt,
    problem: usize,
    event: usize,
    context: ReviewContext,
}

/// All fallible musical preflight completes before the UI swaps its Player.
/// A prepared value is not an authorization to start audio.
pub(crate) struct PreparedClip {
    guard: Guard,
    session: Session,
    desk: Desk,
    range: Range<u64>,
    hints: bool,
    offset_ms: f64,
    timing_identity: u64,
}

impl PreparedClip {
    pub fn assigned(&self) -> &[bool] {
        self.session.assigned()
    }
    pub fn speed(&self) -> u8 {
        self.session.speed()
    }
    pub fn range(&self) -> Range<u64> {
        self.range.clone()
    }
    pub fn duration(&self) -> u64 {
        pianino_preview::scaled_frame(self.range.end - self.range.start, self.speed())
    }
}

struct LiveTake {
    session: Session,
    desk: Option<Desk>,
    review_candidate: Option<ReviewDetail>,
    review_binding: Option<super::ReviewBinding>,
    attempt_binding: Option<super::attempt_plan::Binding>,
    hints: bool,
    piano: usize,
    last: Option<(u64, Grade, Option<f64>)>,
    restored: bool,
    next: usize,
    matched: [Option<u64>; 128],
    through: u64,
    notice: Option<&'static str>,
    history_status: Option<&'static str>,
    history_focus: Option<usize>,
}

pub(super) struct Visit {
    id: u64,
    owner: u64,
    receipt: Receipt,
    pub(super) context: ReviewContext,
    pub(super) offset_ms: f64,
    pub(super) timing_identity: u64,
    live: LiveTake,
}

impl Training {
    pub fn is_saved_clip_active(&self) -> bool {
        self.saved_clip.is_some()
    }

    pub fn saved_clip_id(&self) -> Option<u64> {
        self.saved_clip.as_ref().map(|visit| visit.id)
    }

    /// Cheap display eligibility. The command must still run both fresh
    /// project checks below; this boolean cannot authorize a later action.
    pub fn can_saved_clip(&self) -> bool {
        !self.active
            && self.saved_clip.is_none()
            && self.clear_token.is_none()
            && self.clear_requested.is_none()
            && self.reviews.view == reviews::View::Detail
            && self.reviews.enabled(reviews::REPEAT)
            && self.reviews.matches(&self.review_context())
    }

    fn checked_project_context(&self, project: &Project) -> Result<ReviewContext, &'static str> {
        let bound = self.review_context();
        let bytes = project_file::encode_layers(project, [None, None], 0, "review")?;
        let fresh = ReviewContext {
            source_digest: project_file::sha256(project.bytes()),
            project_digest: project_file::sha256(&bytes),
            input_digest: bound.input_digest,
        };
        if !fresh.matches(&bound) {
            return Err(CONTEXT);
        }
        Ok(fresh)
    }

    pub fn prepare_saved_clip(
        &self,
        project: &Project,
        count: bool,
    ) -> Result<PreparedClip, &'static str> {
        if !self.can_saved_clip() {
            return Err(CONTEXT);
        }
        let context = self.checked_project_context(project)?;
        let (receipt, detail) = self.reviews.detail.as_ref().ok_or(STALE)?;
        if !detail.context.matches(&context) || receipt.id != detail.id {
            return Err(CONTEXT);
        }
        // Recompute the chosen problem from the immutable, validated events.
        // Never trust an arbitrary range supplied by a UI command.
        let problems = detail.snapshot.problems()?;
        let problem = problems.get(self.reviews.selected_problem).ok_or(STALE)?;
        if self.reviews.problems.get(self.reviews.selected_problem) != Some(problem) {
            return Err(STALE);
        }
        let range = problem.start..problem.end;
        let plan = &detail.snapshot.plan;
        // The complete input digest above binds layout, calibration and the
        // exact selected Skill. PNREVIEW1's virtual_keys is only the legacy
        // fixed-ranking flag; adaptive takes and lessons keep it false.
        let session = plan.exercise_with_skill(
            &self.song,
            range.clone(),
            (self.layout == crate::keys::Mapping::Virtual)
                .then_some(self.skill.as_ref())
                .flatten(),
        )?;
        let desk = Desk::from_saved(&self.song, &session, plan, range.clone(), count)?;
        Ok(PreparedClip {
            guard: Guard {
                owner: self.reviews.owner,
                revision: self.reviews.revision,
                receipt: receipt.clone(),
                problem: self.reviews.selected_problem,
                event: self.reviews.event,
                context,
            },
            session,
            desk,
            range,
            hints: plan.hints,
            offset_ms: plan.offset_ms,
            timing_identity: plan.timing_identity,
        })
    }

    /// The UI creates an idle Player and Chart first. Only after this returns
    /// successfully may it move aside the original Player and publish the
    /// prepared ones. Audio still requires the ordinary explicit Start.
    pub fn commit_saved_clip(
        &mut self,
        prepared: PreparedClip,
        project: &Project,
        chart: &mut Chart,
    ) -> Result<(u64, u64), &'static str> {
        let guard = &prepared.guard;
        if !self.can_saved_clip()
            || self.reviews.owner != guard.owner
            || self.reviews.revision != guard.revision
            || self.reviews.selected_problem != guard.problem
            || self.reviews.event != guard.event
        {
            return Err(STALE);
        }
        let context = self.checked_project_context(project)?;
        let (receipt, detail) = self.reviews.detail.as_ref().ok_or(STALE)?;
        if receipt != &guard.receipt
            || !context.matches(&guard.context)
            || !context.matches(&detail.context)
        {
            return Err(CONTEXT);
        }
        detail.validate()?;
        detail.snapshot.plan.validate_song(&self.song)?;
        if chart.notes.len() != self.song.notes.len()
            || self.original.len() != self.song.notes.len()
            || chart
                .notes
                .iter()
                .zip(&self.song.notes)
                .zip(&self.original)
                .any(|((shown, note), &(start, end))| {
                    shown.pitch != note.pitch
                        || shown.velocity != note.velocity
                        || shown.start != start
                        || shown.end != end
                        || self
                            .song
                            .tempo_map
                            .tick_to_frame(note.start_tick, pianino_preview::RATE)
                            != Some(start)
                        || self
                            .song
                            .tempo_map
                            .tick_to_frame(note.end_tick, pianino_preview::RATE)
                            != Some(end)
                })
        {
            return Err(STALE);
        }
        static NEXT_VISIT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT_VISIT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                value.checked_add(1)
            })
            .map_err(|_| STALE)?;
        let PreparedClip {
            guard,
            session,
            desk,
            range,
            hints,
            offset_ms,
            timing_identity,
        } = prepared;
        let live = LiveTake {
            session: std::mem::replace(&mut self.session, session),
            desk: self.desk.replace(desk),
            review_candidate: self.review_candidate.take(),
            review_binding: self.review_binding.take(),
            attempt_binding: self.attempt_binding.take(),
            hints: std::mem::replace(&mut self.hints, hints),
            piano: self.piano,
            last: self.last,
            restored: self.restored,
            next: self.next,
            matched: self.matched,
            through: self.through,
            notice: self.notice.take(),
            history_status: self.history_status.take(),
            history_focus: self.history_focus.take(),
        };
        self.saved_clip = Some(Visit {
            id,
            owner: guard.owner,
            receipt: guard.receipt,
            context,
            offset_ms,
            timing_identity,
            live,
        });
        self.held.clear();
        self.restored = false;
        self.reviews.view = reviews::View::Exercise;
        self.reviews.advance();
        let duration = self.reset_chart(chart, range);
        Ok((id, duration))
    }

    /// Restore only the moved live take. The UI restores its moved Player,
    /// Chart and view after this succeeds, without configuring either one.
    pub fn exit_saved_clip(&mut self, id: u64, project: &Project) -> Result<(), &'static str> {
        if self.active {
            return Err(ACTIVE);
        }
        let visit = self.saved_clip.as_ref().ok_or(STALE)?;
        if visit.id != id
            || visit.owner != self.reviews.owner
            || self.reviews.view != reviews::View::Exercise
            || self.reviews.detail.as_ref().map(|(receipt, _)| receipt) != Some(&visit.receipt)
        {
            return Err(STALE);
        }
        // A changed input profile must not trap the user in an exercise. A
        // different project, however, must never receive this moved state.
        let current = self.checked_project_context(project)?;
        if current.source_digest != visit.context.source_digest
            || current.project_digest != visit.context.project_digest
        {
            return Err(CONTEXT);
        }
        let Visit { live, .. } = self.saved_clip.take().ok_or(STALE)?;
        self.held.clear();
        self.session = live.session;
        self.desk = live.desk;
        self.review_candidate = live.review_candidate;
        self.review_binding = live.review_binding;
        self.attempt_binding = live.attempt_binding;
        self.hints = live.hints;
        self.piano = live.piano;
        self.last = live.last;
        self.restored = live.restored;
        self.next = live.next;
        self.matched = live.matched;
        self.through = live.through;
        self.notice = live.notice;
        self.history_status = live.history_status;
        self.history_focus = live.history_focus;
        self.reviews.view = reviews::View::Detail;
        self.reviews.advance();
        Ok(())
    }

    pub fn review_metric(&self, key: usize) -> isize {
        match key {
            15 => self.saved_clip_id().map_or(0, |id| id as isize),
            16 => self.can_saved_clip() as isize,
            17 => self.active as isize,
            _ => self.reviews.metric(key, &self.review_context()),
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::desk::Page;

    pub(crate) fn opened() -> (Training, Project) {
        opened_with_timing((0, 0))
    }

    fn opened_with_timing(timing: (i64, u64)) -> (Training, Project) {
        let project = super::super::tests::fixture_project();
        let mut training = super::super::tests::fixture();
        training.calibrate(timing.0, timing.1);
        training.session.stage_timing(timing.0, timing.1).unwrap();
        training.session.advance(0, 2048).unwrap();
        training.session.press(84, 0).unwrap();
        training.capture_review(false);
        let detail = training.review_candidate.as_ref().unwrap().clone();
        let raw = detail.encode().unwrap();
        let receipt = Receipt {
            id: detail.id,
            bytes: raw.len() as u64,
            digest: project_file::sha256(&raw),
        };
        training.reviews.problems = detail.snapshot.problems().unwrap();
        assert!(!training.reviews.problems.is_empty());
        training.reviews.detail = Some((receipt, Box::new(detail)));
        training.reviews.view = reviews::View::Detail;
        training.desk = Some(Desk::new(&training.song, &training.session, false, false));
        (training, project)
    }

    fn opened_measured() -> (Training, Project) {
        let project = super::super::tests::fixture_project();
        let song = project.song();
        let chart = Chart::new(song);
        let length = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
            .unwrap();
        let skill = pianino_assist::fixed::Skill::decode(br#"{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-26T01:00:00.0000000Z","NotesPerSecond":8,"RepeatGapMs":100,"MaxTravel":60,"ChordKeys":1,"TimingOffsetMs":-0.125,"TimingSpreadMs":1,"Correct":12,"Total":12,"Wrong":0,"VerifiedChords":[]}"#).unwrap();
        let mut training =
            Training::new_with_skill(song, &chart, length, "expert", 100, true, &skill).unwrap();
        training.title = "Measured basic exercise".into();
        training.source = project_file::sha256(project.bytes());
        training.bind_review_project(&project).unwrap();
        training.session.stage_skill(skill.offset_ms()).unwrap();
        training.session.advance(0, 2048).unwrap();
        training.session.press(84, 0).unwrap();
        training.capture_review(false);
        let raw = training
            .review_candidate
            .as_ref()
            .unwrap()
            .encode()
            .unwrap();
        let detail = ReviewDetail::decode(&raw).unwrap();
        assert_eq!(detail.encode().unwrap(), raw);
        training.reviews.problems = detail.snapshot.problems().unwrap();
        assert!(!training.reviews.problems.is_empty());
        training.reviews.detail = Some((
            Receipt {
                id: detail.id,
                bytes: raw.len() as u64,
                digest: project_file::sha256(&raw),
            },
            Box::new(detail),
        ));
        training.reviews.view = reviews::View::Detail;
        (training, project)
    }

    #[test]
    fn measured_adaptive_and_lesson_round_trip_keeps_profile_without_reinterpreting_wire_flag() {
        use pianino_preview::practice::ReviewMode;
        let (mut training, project) = opened_measured();
        let identity = training.skill.as_ref().unwrap().identity_bytes();
        let old_score = training.session.score();
        let old_events = training.session.events().to_vec();
        let archived = training
            .reviews
            .detail
            .as_ref()
            .unwrap()
            .1
            .encode()
            .unwrap();
        let detail = &training.reviews.detail.as_ref().unwrap().1;
        assert_eq!(detail.snapshot.plan.mode, ReviewMode::Adaptive);
        assert!(!detail.snapshot.plan.virtual_keys);
        assert_eq!(detail.snapshot.plan.offset_ms, -0.125);
        let prepared = training.prepare_saved_clip(&project, false).unwrap();
        assert_eq!(
            prepared.session.measured_skill().unwrap().identity_bytes(),
            identity
        );
        let mut chart = Chart::new(&training.song);
        let (visit, _) = training
            .commit_saved_clip(prepared, &project, &mut chart)
            .unwrap();
        training.session.advance(0, 2048).unwrap();
        training.session.press(84, 0).unwrap();
        training.capture_review(false);
        let raw = training
            .review_candidate
            .as_ref()
            .unwrap()
            .encode()
            .unwrap();
        let lesson = ReviewDetail::decode(&raw).unwrap();
        assert_eq!(lesson.encode().unwrap(), raw);
        assert_eq!(lesson.snapshot.plan.mode, ReviewMode::Fragment);
        assert!(!lesson.snapshot.plan.virtual_keys);
        assert_eq!(lesson.snapshot.plan.offset_ms, -0.125);
        assert_eq!(
            training.session.measured_skill().unwrap().identity_bytes(),
            identity
        );
        let mut invalid = lesson.clone();
        invalid.snapshot.plan.virtual_keys = true;
        assert!(
            invalid.encode().is_err(),
            "PNREVIEW1 still refuses the false flag combination"
        );
        training.exit_saved_clip(visit, &project).unwrap();
        assert_eq!(training.session.score(), old_score);
        assert_eq!(training.session.events(), old_events);
        assert_eq!(
            training
                .reviews
                .detail
                .as_ref()
                .unwrap()
                .1
                .encode()
                .unwrap(),
            archived
        );

        // Load the serialized lesson as a fresh historical detail. Its false
        // legacy flag must not strip the context-matched measured profile.
        training.reviews.problems = lesson.snapshot.problems().unwrap();
        training.reviews.detail = Some((
            Receipt {
                id: lesson.id,
                bytes: raw.len() as u64,
                digest: project_file::sha256(&raw),
            },
            Box::new(lesson),
        ));
        let repeated = training.prepare_saved_clip(&project, false).unwrap();
        assert_eq!(
            repeated.session.measured_skill().unwrap().identity_bytes(),
            identity
        );
        assert_eq!(repeated.offset_ms, -0.125);
        assert!(repeated.session.events().is_empty());
    }

    #[test]
    fn measured_saved_lesson_refuses_changed_skill_layout_or_input_context_before_commit() {
        for change in 0..3 {
            let (mut training, project) = opened_measured();
            let prepared = training.prepare_saved_clip(&project, false).unwrap();
            let score = training.session.score();
            let events = training.session.events().to_vec();
            let mask = training.session.assigned().to_vec();
            match change {
                0 => training.skill = Some(pianino_assist::fixed::Skill::default()),
                1 => training.layout = crate::keys::Mapping::Studio,
                _ => {
                    // Even a well-formed, re-encoded detail with a fresh
                    // receipt cannot authorize a different input context.
                    let (receipt, detail) = training.reviews.detail.as_mut().unwrap();
                    detail.context.input_digest[0] ^= 1;
                    let raw = detail.encode().unwrap();
                    receipt.bytes = raw.len() as u64;
                    receipt.digest = project_file::sha256(&raw);
                }
            }
            assert!(!training.can_saved_clip());
            assert!(training.prepare_saved_clip(&project, false).is_err());
            let mut chart = Chart::new(&training.song);
            assert!(
                training
                    .commit_saved_clip(prepared, &project, &mut chart)
                    .is_err()
            );
            assert!(!training.is_saved_clip_active());
            assert_eq!(training.session.score(), score);
            assert_eq!(training.session.events(), events);
            assert_eq!(training.session.assigned(), mask);
        }
    }

    #[test]
    fn saved_clip_prepare_commit_return_moves_the_live_take_without_changing_the_archive() {
        let (mut training, project) = opened();
        let archived = training
            .reviews
            .detail
            .as_ref()
            .unwrap()
            .1
            .encode()
            .unwrap();
        let candidate = training
            .review_candidate
            .as_ref()
            .unwrap()
            .encode()
            .unwrap();
        training.freeze_attempt(0..training.length);
        let original_binding = training.attempt_binding.clone();
        training.session.restart(50).unwrap();
        training.session.advance(0, 2048).unwrap();
        training.session.press(83, 0).unwrap();
        let old_score = training.session.score();
        let old_events = training.session.events().to_vec();
        training.desk.as_mut().unwrap().cursor = 3;
        training.history_focus = Some(27);
        training.restored = true;
        let prepared = training.prepare_saved_clip(&project, true).unwrap();
        assert_eq!(prepared.speed(), 100, "saved speed, not today's 50 percent");
        assert_eq!(
            training.session.score(),
            old_score,
            "prepare must not mutate the live take"
        );
        let range = prepared.range();
        let mut chart = Chart::new(&training.song);
        let (id, duration) = training
            .commit_saved_clip(prepared, &project, &mut chart)
            .unwrap();
        assert_eq!(duration, range.end - range.start);
        assert_eq!(training.session.score(), Default::default());
        assert!(training.session.events().is_empty());
        assert!(training.session.applied_offset_ms().is_none());
        assert!(!training.active);
        assert_eq!(training.desk.as_ref().unwrap().range(), range);
        assert!(training.desk.as_ref().unwrap().page == Page::Setup);
        assert_eq!(training.reviews.view, reviews::View::Exercise);
        assert!(!training.reviews.opened());
        assert_eq!(
            training
                .reviews
                .detail
                .as_ref()
                .unwrap()
                .1
                .encode()
                .unwrap(),
            archived
        );
        for command in [reviews::SAVE, reviews::SAVED, 0x700, 0x701, 0x703, 0x42] {
            assert!(!training.review_enabled(command));
        }
        assert!(training.review_enabled(reviews::RETURN_REVIEW));
        training.exit_saved_clip(id, &project).unwrap();
        assert!(!training.is_saved_clip_active());
        assert_eq!(training.session.speed(), 50);
        assert_eq!(training.session.score(), old_score);
        assert_eq!(training.session.events(), old_events);
        assert_eq!(training.desk.as_ref().unwrap().cursor, 3);
        assert_eq!(training.history_focus, Some(27));
        assert_eq!(training.attempt_binding, original_binding);
        assert!(training.restored);
        assert_eq!(training.reviews.view, reviews::View::Detail);
        assert_eq!(
            training
                .reviews
                .detail
                .as_ref()
                .unwrap()
                .1
                .encode()
                .unwrap(),
            archived
        );
        assert_eq!(
            training
                .review_candidate
                .as_ref()
                .unwrap()
                .encode()
                .unwrap(),
            candidate
        );
        assert!(training.exit_saved_clip(id, &project).is_err());
    }

    #[test]
    fn saved_clip_stale_owner_revision_receipt_and_input_fail_before_any_commit() {
        let (mut training, project) = opened();
        let before = training.session.score();
        let prepared = training.prepare_saved_clip(&project, false).unwrap();
        training.reviews.advance();
        let mut chart = Chart::new(&training.song);
        assert!(
            training
                .commit_saved_clip(prepared, &project, &mut chart)
                .is_err()
        );
        assert!(!training.is_saved_clip_active());
        assert_eq!(training.session.score(), before);

        let prepared = training.prepare_saved_clip(&project, false).unwrap();
        training.calibrate(125, 7);
        assert!(
            training
                .commit_saved_clip(prepared, &project, &mut chart)
                .is_err()
        );
        assert!(!training.can_saved_clip());
        training.calibrate(0, 0);

        let prepared = training.prepare_saved_clip(&project, false).unwrap();
        let (mut other, other_project) = opened();
        let mut other_chart = Chart::new(&other.song);
        assert!(
            other
                .commit_saved_clip(prepared, &other_project, &mut other_chart)
                .is_err()
        );
        assert!(!other.is_saved_clip_active());

        let prepared = training.prepare_saved_clip(&project, false).unwrap();
        training.reviews.detail.as_mut().unwrap().0.digest[0] ^= 1;
        assert!(
            training
                .commit_saved_clip(prepared, &project, &mut chart)
                .is_err()
        );
        assert!(!training.is_saved_clip_active());
    }

    #[test]
    fn saved_clip_return_allows_a_changed_input_but_rejects_active_or_foreign_visit() {
        let (mut training, project) = opened();
        let old_score = training.session.score();
        let prepared = training.prepare_saved_clip(&project, false).unwrap();
        let mut chart = Chart::new(&training.song);
        let (id, _) = training
            .commit_saved_clip(prepared, &project, &mut chart)
            .unwrap();
        assert!(training.exit_saved_clip(id + 1, &project).is_err());
        training.active = true;
        assert!(training.exit_saved_clip(id, &project).is_err());
        training.active = false;
        training.calibrate(125, 7);
        training.exit_saved_clip(id, &project).unwrap();
        assert_eq!(training.session.score(), old_score);
        assert!(
            !training.can_saved_clip(),
            "changed input leaves the archive read-only"
        );
    }

    #[test]
    fn saved_clip_fresh_project_and_exact_chart_checks_reject_without_state_changes() {
        let (mut training, project) = opened();
        let prepared = training.prepare_saved_clip(&project, false).unwrap();
        let mut chart = Chart::new(&training.song);
        chart.notes[0].pitch += 1;
        assert!(
            training
                .commit_saved_clip(prepared, &project, &mut chart)
                .is_err()
        );
        assert!(!training.is_saved_clip_active());
        let prepared = training.prepare_saved_clip(&project, false).unwrap();
        let mut raw = project.bytes().to_vec();
        let at = raw.windows(3).position(|w| w == [144, 48, 70]).unwrap();
        raw[at + 2] = 71;
        let changed = Project::new(&raw).unwrap();
        let mut chart = Chart::new(&training.song);
        assert!(
            training
                .commit_saved_clip(prepared, &changed, &mut chart)
                .is_err()
        );
        assert!(!training.is_saved_clip_active());
        assert!(training.prepare_saved_clip(&changed, false).is_err());
        training.reviews.close();
        assert!(!training.can_saved_clip());
    }

    #[test]
    fn saved_clip_range_expansion_keeps_saved_assignments_outside_its_initial_clip() {
        let (mut training, project) = opened();
        let all_human = training
            .reviews
            .detail
            .as_ref()
            .unwrap()
            .1
            .snapshot
            .plan
            .assigned();
        let prepared = training.prepare_saved_clip(&project, false).unwrap();
        let initial_total = prepared.assigned().iter().filter(|&&human| human).count();
        assert!(all_human.iter().filter(|&&human| human).count() > initial_total);
        let mut chart = Chart::new(&training.song);
        let (id, _) = training
            .commit_saved_clip(prepared, &project, &mut chart)
            .unwrap();
        let desk = training.desk.as_mut().unwrap();
        desk.adjust(1, true);
        let expanded = desk
            .build(
                &training.song,
                &training.session,
                &training.original,
                desk.speed,
            )
            .unwrap();
        assert_eq!(expanded.assigned(), all_human);
        assert!(expanded.total() > initial_total);
        training.exit_saved_clip(id, &project).unwrap();
    }

    #[test]
    fn saved_clip_endpoint_revalidation_cancels_only_new_take_and_keeps_return() {
        let (mut training, project) = opened_with_timing((125_000, 7));
        let old_score = training.session.score();
        let old_events = training.session.events().to_vec();
        let archive = training
            .reviews
            .detail
            .as_ref()
            .unwrap()
            .1
            .encode()
            .unwrap();
        let prepared = training.prepare_saved_clip(&project, false).unwrap();
        let mut chart = Chart::new(&training.song);
        let (visit, _) = training
            .commit_saved_clip(prepared, &project, &mut chart)
            .unwrap();
        // Start has armed the fresh take, but the endpoint's first Playing
        // observation retires its old calibration before scoring can begin.
        training.active = true;
        training.calibrate(0, 0);
        let mut player = crate::runtime::idle_player_fixture();
        assert!(
            training
                .sync(&mut player, &mut chart, crate::runtime::Phase::Playing, 0)
                .is_err()
        );
        assert!(training.session.applied_offset_ms().is_none());
        assert!(training.session.events().is_empty());
        assert_eq!(training.session.score(), Default::default());
        training.cancel(&mut player);
        player.action(2);
        assert!(!training.active);
        assert!(training.review_enabled(reviews::RETURN_REVIEW));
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
        training.exit_saved_clip(visit, &project).unwrap();
        assert_eq!(training.session.score(), old_score);
        assert_eq!(training.session.events(), old_events);
        assert_eq!(training.session.applied_offset_ms(), Some(125.0));
        assert!(
            !training.can_saved_clip(),
            "the changed current profile stays visible"
        );
    }
}
