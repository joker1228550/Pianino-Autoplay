//! The inline review is a cursor over the existing completed take. Ranking
//! comes from Session's retained snapshot; navigation never edits its events.
use super::*;
use pianino_preview::practice::{ReviewOutcome, ReviewWindow};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Navigation {
    All,
    Problem(usize),
    PreviousProblem,
    NextProblem,
    PreviousNote,
    NextNote,
    FirstNote,
    LastNote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exercise {
    Note,
    Problem,
    WholeTake,
}
impl Navigation {
    pub fn id(self) -> &'static str {
        match self {
            Self::All => "learning.review.all",
            Self::Problem(0) => "learning.review.problem.0",
            Self::Problem(1) => "learning.review.problem.1",
            Self::Problem(_) => "learning.review.problem.2",
            Self::PreviousProblem => "learning.review.problem.previous",
            Self::NextProblem => "learning.review.problem.next",
            Self::PreviousNote => "learning.review.note.previous",
            Self::NextNote => "learning.review.note.next",
            Self::FirstNote => "learning.review.note.first",
            Self::LastNote => "learning.review.note.last",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Все ноты",
            Self::Problem(0) => "Фрагмент 1",
            Self::Problem(1) => "Фрагмент 2",
            Self::Problem(_) => "Фрагмент 3",
            Self::PreviousProblem => "Предыдущий участок",
            Self::NextProblem => "Следующий участок",
            Self::PreviousNote => "Предыдущая нота разбора",
            Self::NextNote => "Следующая нота разбора",
            Self::FirstNote => "Первая нота разбора",
            Self::LastNote => "Последняя нота разбора",
        }
    }
}

pub(super) struct Scope {
    project: ProjectSnapshot,
    take: TakeIdentity,
    range: Range<u64>,
    windows: Vec<ReviewWindow>,
    attacks: (usize, usize),
}
impl Scope {
    fn matches(&self, project: &Project, session: &Session) -> bool {
        self.project.matches(project) && self.take == session.take_identity()
    }
}

/// One parked source review. The Session itself is already owned by `backup`;
/// only the validated scope and navigation belong here. Ranked event copies
/// are reconstructed from that same Session on return instead of duplicated.
pub(super) struct Bookmark {
    scope: Scope,
    selected: usize,
    cursor: usize,
}

pub fn position(event: &ReviewEvent) -> u64 {
    event.expected_frame.or(event.actual_frame).unwrap_or(0)
}

impl Desk {
    /// Explicit tab entry validates the completed detail once. A new take or
    /// document cannot inherit the previous review's events or selected row.
    pub fn prepare_review(
        &mut self,
        project: &Project,
        song: &Song,
        session: &Session,
    ) -> Result<(), &'static str> {
        if self.review_matches(project, session) {
            return Ok(());
        }
        let snapshot = session.review_snapshot(song, ReviewOutcome::Completed)?;
        let problems = snapshot.problems()?;
        let mut attacks = (0, 0);
        for target in &snapshot.plan.targets {
            if snapshot.plan.range.contains(&target.start) {
                if target.human {
                    attacks.0 += 1;
                } else {
                    attacks.1 += 1;
                }
            }
        }
        self.inline_review = Some(Scope {
            project: project.snapshot(),
            take: session.take_identity(),
            range: snapshot.plan.range,
            windows: snapshot.plan.windows,
            attacks,
        });
        self.problems = problems;
        self.selected = self.problems.len();
        self.review_cursor = 0;
        if self.backup.is_none() {
            self.finished = true;
        }
        Ok(())
    }

    pub fn park_review(&mut self, session: &Session) {
        self.parked_review = self
            .inline_review
            .take()
            .filter(|scope| scope.take == session.take_identity())
            .map(|scope| Bookmark {
                scope,
                selected: self.selected,
                cursor: self.review_cursor,
            });
    }

    /// The Return action belongs to the exact original document and take,
    /// including while the repeat has its own review and navigation.
    pub fn has_parent_review(&self, project: &Project) -> bool {
        self.backup.as_ref().is_some_and(|session| {
            self.parked_review
                .as_ref()
                .is_some_and(|bookmark| bookmark.scope.matches(project, session))
        })
    }

    pub fn review_matches(&self, project: &Project, session: &Session) -> bool {
        self.inline_review
            .as_ref()
            .is_some_and(|scope| scope.matches(project, session))
    }

    pub fn review_events<'a>(
        &'a self,
        project: &Project,
        session: &'a Session,
    ) -> &'a [ReviewEvent] {
        if self.review_matches(project, session) {
            self.events(session)
        } else {
            &[]
        }
    }

    pub fn review_range(&self, project: &Project, session: &Session) -> Option<Range<u64>> {
        let scope = self.inline_review.as_ref()?;
        if !scope.matches(project, session) {
            return None;
        }
        Some(
            self.problems
                .get(self.selected)
                .map_or_else(|| scope.range.clone(), |problem| problem.start..problem.end),
        )
    }

    /// Count the actual attack targets of the reviewed take once, excluding
    /// attacks outside a fragment and avoiding double-counted folded unisons.
    pub fn review_attacks(&self, project: &Project, session: &Session) -> Option<(usize, usize)> {
        let scope = self.inline_review.as_ref()?;
        scope.matches(project, session).then_some(scope.attacks)
    }

    /// Events are on the take's tempo-adjusted clock. The fragment's source
    /// origin must be removed before scaling its displayed interval.
    pub fn review_clock(&self, project: &Project, session: &Session) -> Option<Range<u64>> {
        let range = self.review_range(project, session)?;
        let origin = self.inline_review.as_ref()?.range.start;
        Some(
            scaled_frame(range.start - origin, session.speed())
                ..scaled_frame(range.end - origin, session.speed()),
        )
    }

    pub fn review_selected(
        &self,
        project: &Project,
        session: &Session,
        action: Navigation,
    ) -> bool {
        self.review_matches(project, session)
            && match action {
                Navigation::All => self.selected == self.problems.len(),
                Navigation::Problem(index) => index < self.problems.len() && index == self.selected,
                _ => false,
            }
    }

    pub fn review_enabled(&self, project: &Project, session: &Session, action: Navigation) -> bool {
        let events = self.review_events(project, session);
        if events.is_empty() {
            return false;
        }
        match action {
            Navigation::All => true,
            Navigation::Problem(index) => index < self.problems.len(),
            Navigation::PreviousProblem => !self.problems.is_empty() && self.selected > 0,
            Navigation::NextProblem => {
                !self.problems.is_empty()
                    && (self.selected >= self.problems.len()
                        || self.selected + 1 < self.problems.len())
            }
            Navigation::PreviousNote | Navigation::FirstNote => self.review_cursor > 0,
            Navigation::NextNote | Navigation::LastNote => self.review_cursor + 1 < events.len(),
        }
    }

    pub fn navigate_review(
        &mut self,
        project: &Project,
        session: &Session,
        action: Navigation,
    ) -> bool {
        if !self.review_enabled(project, session, action) {
            return false;
        }
        match action {
            Navigation::All => {
                self.selected = self.problems.len();
                self.review_cursor = 0;
            }
            Navigation::Problem(index) => {
                self.selected = index;
                self.review_cursor = 0;
            }
            Navigation::PreviousProblem | Navigation::NextProblem => {
                self.selected = if self.selected >= self.problems.len() {
                    0
                } else if action == Navigation::PreviousProblem {
                    self.selected - 1
                } else {
                    self.selected + 1
                };
                self.review_cursor = 0;
            }
            Navigation::PreviousNote => self.review_cursor -= 1,
            Navigation::NextNote => self.review_cursor += 1,
            Navigation::FirstNote => self.review_cursor = 0,
            Navigation::LastNote => self.review_cursor = self.events(session).len() - 1,
        }
        true
    }

    pub fn pick_review(&mut self, project: &Project, session: &Session, frame: u64) -> bool {
        let Some(index) = self
            .review_events(project, session)
            .iter()
            .enumerate()
            .min_by_key(|(_, event)| position(event).abs_diff(frame))
            .map(|(index, _)| index)
        else {
            return false;
        };
        self.review_cursor = index;
        true
    }

    /// Only the explicit exercise action adopts a review range. A selected
    /// problem keeps its exact original-frame bounds; an individual event
    /// uses the containing retained measure/window, including fragment edges.
    pub fn review_exercise(
        &self,
        project: &Project,
        session: &Session,
        exercise: Exercise,
    ) -> Option<Range<u64>> {
        let range = self.review_range(project, session)?;
        let scope = self.inline_review.as_ref()?;
        if exercise == Exercise::WholeTake {
            return Some(scope.range.clone());
        }
        if exercise == Exercise::Problem {
            return self.problems.get(self.selected).map(|p| p.start..p.end);
        }
        let event = self
            .review_events(project, session)
            .get(self.review_cursor)?;
        let clock = position(event);
        scope
            .windows
            .iter()
            .find(|window| {
                scaled_frame(window.start - scope.range.start, session.speed()) <= clock
                    && clock < scaled_frame(window.end - scope.range.start, session.speed())
            })
            .or_else(|| scope.windows.last())
            .map(|window| window.start.max(range.start)..window.end.min(range.end))
            .filter(|r| r.start < r.end)
    }

    /// The displayed take can be a hand-edited fragment. Restoring its
    /// parent Session must not replace the ownership that the user chose
    /// to repeat with the parent's earlier assignment.
    pub fn select_review_fragment(
        &mut self,
        range: Range<u64>,
        assigned: Vec<bool>,
        speed: u8,
        count: bool,
    ) -> Result<(), &'static str> {
        if assigned.len() != self.right.len() {
            return Err("Разбор относится к другой партии");
        }
        self.select_fragment(range)?;
        self.original_assigned = Some(assigned);
        self.part = Part::Original;
        self.speed = speed;
        self.count = count;
        self.target = None;
        Ok(())
    }

    /// Returning from an owned clip restores the source Session first. Its
    /// earlier legacy review must never retain a clip's ranked event copies.
    pub fn returned_review(&mut self, song: &Song, session: &Session) {
        if let Some(bookmark) = self.parked_review.take()
            && bookmark.scope.take == session.take_identity()
        {
            self.problems = session.review(song);
            self.selected = bookmark.selected.min(self.problems.len());
            self.review_cursor = bookmark
                .cursor
                .min(self.events(session).len().saturating_sub(1));
            self.inline_review = Some(bookmark.scope);
            self.finished = true;
            return;
        }
        if self
            .inline_review
            .as_ref()
            .is_some_and(|scope| scope.take != session.take_identity())
        {
            self.problems = session.review(song);
            self.selected = self.selected.min(self.problems.len());
            self.review_cursor = 0;
            self.inline_review = None;
        }
    }
}

pub fn event_detail(event: &ReviewEvent) -> String {
    let note = |pitch: Option<u8>, frame: Option<u64>| match (pitch, frame) {
        (Some(pitch), Some(frame)) => format!(
            "{} · {:.3} с",
            super::pitch(pitch),
            frame as f64 / f64::from(RATE)
        ),
        _ => "—".into(),
    };
    format!(
        "Ожидалось: {} · сыграно: {}",
        note(event.expected_pitch, event.expected_frame),
        note(event.actual_pitch, event.actual_frame)
    )
}

pub fn event_timing(event: &ReviewEvent) -> String {
    let grade = match event.grade {
        Grade::Miss => "Пропуск",
        Grade::Wrong => "Лишняя атака",
        Grade::Perfect => "Точно",
        _ if event.error_ms.is_some_and(|ms| ms < 0.) => "Раньше",
        _ => "Позже",
    };
    event.error_ms.map_or_else(
        || format!("{grade} · отклонение: — (нет измеренной пары атак)"),
        |ms| format!("{grade} · отклонение: {ms:+.3} мс"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> (Project, Session, u64) {
        let project = Project::new(include_bytes!("../../../../fixtures/neon-etude.mid")).unwrap();
        let song = project.song();
        let session = Session::new(song, "easy", 70).unwrap();
        let end = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, RATE)
            .unwrap();
        (project, session, end)
    }
    fn finish(session: &mut Session, length: u64) {
        let end = scaled_frame(length, session.speed()) + pianino_preview::RELEASE;
        session.advance(end, end).unwrap();
        session.finish().unwrap();
    }

    #[test]
    fn review_navigation_uses_ranked_events_without_touching_exercise_or_take() {
        let (project, mut session, length) = source();
        finish(&mut session, length);
        let mut desk = Desk::new(project.song(), &session, true, true);
        desk.speed = 85;
        let range = desk.range();
        let old = (
            session.take_identity(),
            session.events().to_vec(),
            session.score(),
            session.assigned().to_vec(),
        );
        desk.prepare_review(&project, project.song(), &session)
            .unwrap();
        assert_eq!(desk.problems, session.review(project.song()));
        assert!(desk.problems.len() >= 2);
        assert!(desk.review_selected(&project, &session, Navigation::All));
        assert!(desk.navigate_review(&project, &session, Navigation::LastNote));
        assert_eq!(desk.review_cursor, session.events().len() - 1);
        assert!(!desk.navigate_review(&project, &session, Navigation::NextNote));
        assert!(desk.navigate_review(&project, &session, Navigation::Problem(1)));
        assert_eq!(desk.review_cursor, 0);
        assert_eq!(
            desk.review_range(&project, &session),
            Some(desk.problems[1].start..desk.problems[1].end)
        );
        assert_eq!(
            desk.review_exercise(&project, &session, Exercise::WholeTake),
            Some(0..length)
        );
        assert!(desk.navigate_review(&project, &session, Navigation::PreviousProblem));
        assert_eq!(desk.selected, 0);
        assert!(desk.navigate_review(&project, &session, Navigation::NextProblem));
        assert_eq!(desk.selected, 1);
        let events = desk.review_events(&project, &session);
        let frame = position(events.last().unwrap());
        assert!(desk.pick_review(&project, &session, frame));
        assert_eq!(
            desk.review_cursor,
            desk.review_events(&project, &session).len() - 1
        );
        assert_eq!(desk.range(), range);
        assert_eq!(desk.speed, 85);
        assert!(desk.count && desk.backup.is_none());
        assert_eq!(
            (
                session.take_identity(),
                session.events().to_vec(),
                session.score(),
                session.assigned().to_vec()
            ),
            old
        );
    }

    #[test]
    fn review_rejects_an_unfinished_reopened_or_restarted_take() {
        let (project, mut session, length) = source();
        let mut desk = Desk::new(project.song(), &session, false, false);
        assert!(
            desk.prepare_review(&project, project.song(), &session)
                .is_err()
        );
        finish(&mut session, length);
        desk.prepare_review(&project, project.song(), &session)
            .unwrap();
        assert!(desk.navigate_review(&project, &session, Navigation::LastNote));
        desk.prepare_review(&project.clone(), project.song(), &session)
            .unwrap();
        assert_eq!(desk.review_cursor, session.events().len() - 1);
        let reopened = Project::new(project.bytes()).unwrap();
        assert!(desk.review_events(&reopened, &session).is_empty());
        assert!(!desk.pick_review(&reopened, &session, 0));
        assert_eq!(
            desk.review_exercise(&reopened, &session, Exercise::Problem),
            None
        );
        session.restart(70).unwrap();
        assert!(desk.review_events(&project, &session).is_empty());
        assert!(!desk.navigate_review(&project, &session, Navigation::FirstNote));
        assert!(
            desk.prepare_review(&project, project.song(), &session)
                .is_err()
        );
        finish(&mut session, length);
        desk.prepare_review(&project, project.song(), &session)
            .unwrap();
        assert_eq!(desk.review_cursor, 0);
        assert!(desk.review_selected(&project, &session, Navigation::All));
    }

    #[test]
    fn clipped_review_keeps_original_problem_bounds_and_relative_event_clock() {
        let (project, session, length) = source();
        let range = u64::from(RATE)..length.min(u64::from(RATE) * 7);
        let mut clip = session
            .exercise_selected(project.song(), session.assigned(), range.clone(), 70)
            .unwrap();
        finish(&mut clip, range.end - range.start);
        let mut desk = Desk::new(project.song(), &session, false, false);
        desk.prepare_review(&project, project.song(), &clip)
            .unwrap();
        assert_eq!(desk.review_range(&project, &clip), Some(range.clone()));
        assert_eq!(
            desk.review_clock(&project, &clip),
            Some(0..scaled_frame(range.end - range.start, 70))
        );
        assert_eq!(
            desk.review_exercise(&project, &clip, Exercise::WholeTake),
            Some(range.clone())
        );
        assert!(desk.navigate_review(&project, &clip, Navigation::Problem(0)));
        let chosen = desk
            .review_exercise(&project, &clip, Exercise::Problem)
            .unwrap();
        assert!(chosen.start >= range.start && chosen.end <= range.end);
        assert_eq!(
            desk.review_clock(&project, &clip),
            Some(
                scaled_frame(chosen.start - range.start, 70)
                    ..scaled_frame(chosen.end - range.start, 70)
            )
        );
        let window = desk
            .review_exercise(&project, &clip, Exercise::Note)
            .unwrap();
        assert!(window.start >= chosen.start && window.end <= chosen.end);
        desk.returned_review(project.song(), &session);
        assert!(desk.review_events(&project, &clip).is_empty());
        assert_eq!(desk.problems, session.review(project.song()));
    }

    #[test]
    fn review_details_preserve_missing_measurements_and_signed_timing() {
        let base = ReviewEvent {
            id: 1,
            attack_id: Some(1),
            expected_frame: Some(44100),
            actual_frame: None,
            expected_pitch: Some(60),
            actual_pitch: None,
            error_ms: None,
            grade: Grade::Miss,
        };
        assert_eq!(event_detail(&base), "Ожидалось: C4 · 1.000 с · сыграно: —");
        assert_eq!(
            event_timing(&base),
            "Пропуск · отклонение: — (нет измеренной пары атак)"
        );
        for (ms, grade, label) in [
            (-54.25, Grade::Great, "Раньше"),
            (73.5, Grade::Good, "Позже"),
            (0., Grade::Perfect, "Точно"),
        ] {
            let event = ReviewEvent {
                actual_frame: Some(44100),
                actual_pitch: Some(60),
                error_ms: Some(ms),
                grade,
                ..base
            };
            assert_eq!(
                event_timing(&event),
                format!("{label} · отклонение: {ms:+.3} мс")
            );
        }
        let extra = ReviewEvent {
            expected_frame: None,
            expected_pitch: None,
            actual_frame: Some(88200),
            actual_pitch: Some(61),
            grade: Grade::Wrong,
            ..base
        };
        assert_eq!(
            event_detail(&extra),
            "Ожидалось: — · сыграно: C#4 · 2.000 с"
        );
        assert!(event_timing(&extra).starts_with("Лишняя атака · отклонение: —"));
    }

    #[test]
    fn a_clean_review_keeps_all_notes_without_inventing_problem_places() {
        let (project, mut session, length) = source();
        let targets = project
            .song()
            .notes
            .iter()
            .zip(session.assigned())
            .filter(|(_, human)| **human)
            .map(|(note, _)| {
                (
                    note.pitch,
                    scaled_frame(
                        project
                            .song()
                            .tempo_map
                            .tick_to_frame(note.start_tick, RATE)
                            .unwrap(),
                        70,
                    ),
                )
            })
            .collect::<Vec<_>>();
        for (pitch, frame) in targets {
            session.advance(frame, frame + 2048).unwrap();
            session.press(pitch, frame).unwrap();
        }
        finish(&mut session, length);
        assert_eq!(session.score().results.miss, 0);
        assert_eq!(session.score().results.wrong, 0);
        let mut desk = Desk::new(project.song(), &session, true, false);
        desk.prepare_review(&project, project.song(), &session)
            .unwrap();
        assert!(desk.problems.is_empty());
        assert_eq!(desk.review_events(&project, &session), session.events());
        for action in [
            Navigation::Problem(0),
            Navigation::PreviousProblem,
            Navigation::NextProblem,
        ] {
            assert!(!desk.review_enabled(&project, &session, action));
        }
        assert!(
            desk.review_exercise(&project, &session, Exercise::Problem)
                .is_none()
        );
        assert!(
            desk.review_exercise(&project, &session, Exercise::Note)
                .is_some()
        );
        assert_eq!(
            desk.review_exercise(&project, &session, Exercise::WholeTake),
            Some(0..length)
        );
    }
}
