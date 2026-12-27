//! Short-lived review and loop editor. All boundaries and identities belong
//! to the original song. Neither an edit nor a retry touches the source take.
use pianino_midi::{Project, ProjectSnapshot, Song};
use pianino_preview::{
    RATE,
    practice::{Grade, Problem, ReviewEvent, ReviewPlan, Session, TakeIdentity},
    scaled_frame,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

pub mod review;

pub const SPEEDS: [u8; 4] = [50, 70, 85, 100];
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Review,
    Setup,
    Playing,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Original,
    Right,
    Left,
}
impl Part {
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Как в партии",
            Self::Left => "Левая рука",
            Self::Right => "Правая рука",
        }
    }
}
pub fn time(frame: u64) -> String {
    let ms = frame * 1000 / u64::from(RATE);
    format!(
        "{:02}:{:02}.{:01}",
        ms / 60_000,
        ms / 1000 % 60,
        ms / 100 % 10
    )
}
pub fn pitch(n: u8) -> String {
    format!(
        "{}{}",
        [
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"
        ][n as usize % 12],
        i16::from(n / 12) - 1
    )
}
fn detect_right(song: &Song) -> Vec<bool> {
    // The means identify separate melodic voices even when they cross.
    // For a single stream use middle C. Edits are local to this exercise.
    let mut voices = BTreeMap::new();
    for n in &song.notes {
        let stat = voices
            .entry((n.port, n.track, n.channel))
            .or_insert((0u64, 0u64));
        stat.0 += u64::from(n.pitch);
        stat.1 += 1;
    }
    let mean = |&(total, n): &(u64, u64)| total as f64 / n as f64;
    let lo = voices.values().map(mean).fold(128., f64::min);
    let hi = voices.values().map(mean).fold(0., f64::max);
    song.notes
        .iter()
        .map(|n| {
            if hi - lo < 3. {
                n.pitch >= 60
            } else {
                mean(&voices[&(n.port, n.track, n.channel)]) >= (hi + lo) * 0.5
            }
        })
        .collect()
}
#[derive(Default)]
pub struct Ladder {
    pub passes: u32,
    pub streak: u8,
    pub message: String,
    pub next: Option<u8>,
    previous: BTreeSet<(u8, u64)>,
}
impl Ladder {
    pub fn finish(&mut self, session: &Session, target: Option<u8>) {
        self.passes += 1;
        self.next = None;
        let r = session.score().results;
        let speed = session.speed();
        let clean = r.miss == 0 && r.wrong == 0 && r.accuracy().is_some_and(|a| a >= 0.9);
        let errors = session
            .events()
            .iter()
            .filter_map(|e| match e.grade {
                Grade::Miss => Some((0, e.attack_id?)),
                Grade::Wrong => Some((1, e.actual_frame? / (u64::from(RATE) / 4))),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        let repeated = !self.previous.is_disjoint(&errors);
        self.previous = errors;
        self.streak = if clean { self.streak + 1 } else { 0 };
        let progress = format!(
            "Повтор {}    ·    {} из {}    ·    {}%",
            self.passes,
            r.hits(),
            r.expected(),
            speed
        );
        self.message = progress.clone();
        if repeated {
            if speed > 50 {
                self.message =
                    format!("{progress}    ·    Ошибка повторилась. Попробуйте медленнее")
            } else {
                self.message = format!("{progress}    ·    Попробуйте более короткий отрезок")
            }
            return;
        }
        if let Some(target) = target {
            if self.streak >= 2 {
                self.streak = 0;
                if let Some(next) = SPEEDS.into_iter().find(|&n| n > speed && n <= target) {
                    self.previous.clear();
                    self.next = Some(next);
                } else {
                    self.message = format!("{progress}    ·    Цель достигнута")
                }
            } else {
                self.next = Some(speed)
            }
        } else if clean {
            self.message = format!("{progress}    ·    Без пропусков и лишних нот");
            self.streak = 0;
        }
    }
}

pub struct Desk {
    pub page: Page,
    pub finished: bool,
    pub problems: Vec<Problem>,
    pub selected: usize,
    pub cursor: usize,
    pub review_cursor: usize,
    inline_review: Option<review::Scope>,
    parked_review: Option<review::Bookmark>,
    pub first: usize,
    pub span: usize,
    pub grid: Vec<u64>,
    pub bars: bool,
    pub first_bar: usize,
    /// A historical retry keeps the entire saved ownership map while the
    /// user adjusts its selected range. A fragment Session masks other notes.
    original_assigned: Option<Vec<bool>>,
    pub part: Part,
    pub right: Vec<bool>,
    pub speed: u8,
    pub target: Option<u8>,
    pub count: bool,
    pub old_count: bool,
    pub backup: Option<Session>,
    pub review_candidate: Option<Box<crate::session::attempt_review::Detail>>,
    pub review_binding: Option<crate::training::ReviewBinding>,
    pub attempt_binding: Option<crate::session::attempts::plan::Binding>,
    pub ladder: Ladder,
    pub error: Option<&'static str>,
}

/// A choice made in Learning may be reopened from Studio. It belongs to the
/// same document and original attempt, including while an exercise parks it.
/// Equal bytes in another document or a restarted attempt are not its owner.
pub struct FragmentSelection {
    project: ProjectSnapshot,
    take: TakeIdentity,
    range: Range<u64>,
}
impl FragmentSelection {
    pub fn from_range(project: &Project, session: &Session, range: Range<u64>) -> Self {
        Self {
            project: project.snapshot(),
            take: session.take_identity(),
            range,
        }
    }
    pub fn capture(project: &Project, session: &Session, desk: &Desk) -> Self {
        Self {
            project: project.snapshot(),
            take: desk.backup.as_ref().unwrap_or(session).take_identity(),
            range: desk.range(),
        }
    }
    pub fn range(&self, project: &Project, session: &Session) -> Option<Range<u64>> {
        (self.project.matches(project) && self.take == session.take_identity())
            .then(|| self.range.clone())
    }
}

impl Desk {
    pub fn new(song: &Song, session: &Session, finished: bool, count: bool) -> Self {
        let problems = if finished {
            session.review(song)
        } else {
            Vec::new()
        };
        let grid = song.bar_boundaries(RATE);
        let bars = grid.is_some();
        let grid = grid.unwrap_or_else(|| {
            let end = song
                .tempo_map
                .tick_to_frame(song.duration_ticks, RATE)
                .expect("preflight")
                .max(1);
            (0..end).step_by(4 * RATE as usize).chain([end]).collect()
        });
        let mut desk = Self {
            page: if finished { Page::Review } else { Page::Setup },
            finished,
            problems,
            selected: 0,
            cursor: 0,
            review_cursor: 0,
            inline_review: None,
            parked_review: None,
            first: 0,
            span: 1,
            grid,
            bars,
            first_bar: 1,
            original_assigned: None,
            part: Part::Original,
            right: detect_right(song),
            speed: session.speed(),
            target: None,
            count,
            old_count: count,
            backup: None,
            review_candidate: None,
            review_binding: None,
            attempt_binding: None,
            ladder: Ladder::default(),
            error: None,
        };
        desk.select(0);
        desk
    }
    /// The stored windows may start or end inside a measure. Preserve those
    /// exact original-frame boundaries instead of rounding to today's grid.
    pub fn from_saved(
        song: &Song,
        session: &Session,
        plan: &ReviewPlan,
        range: Range<u64>,
        count: bool,
    ) -> Result<Self, &'static str> {
        let mut desk = Self::new(song, session, false, count);
        let first = plan
            .windows
            .iter()
            .position(|window| window.start == range.start)
            .ok_or("Сохранённый участок недоступен")?;
        let last = plan
            .windows
            .iter()
            .position(|window| window.end == range.end)
            .filter(|&last| last >= first)
            .ok_or("Сохранённый участок недоступен")?;
        desk.grid = plan
            .windows
            .iter()
            .map(|window| window.start)
            .chain([plan.range.end])
            .collect();
        desk.bars = plan.windows[0].bar.is_some();
        desk.first_bar = plan.windows[0].bar.unwrap_or(1) as usize;
        desk.original_assigned = Some(plan.assigned());
        desk.first = first;
        desk.span = last - first + 1;
        Ok(desk)
    }
    pub fn select(&mut self, index: usize) {
        self.selected = index;
        self.cursor = 0;
        if let Some(p) = self.problems.get(index) {
            self.first = self
                .grid
                .partition_point(|&f| f <= p.start)
                .saturating_sub(1)
                .min(self.grid.len() - 2);
            self.span = 1;
        }
    }
    pub fn edit_selection(&mut self, session: &Session) {
        self.review_cursor = self.cursor;
        if let Some(e) = self.events(session).get(self.cursor) {
            let pos = e.expected_frame.or(e.actual_frame).unwrap_or(0);
            self.first = self
                .grid
                .partition_point(|&v| scaled_frame(v, session.speed()) <= pos)
                .saturating_sub(1)
                .min(self.grid.len() - 2);
            self.span = 1;
        }
        self.page = Page::Setup;
        self.cursor = 0;
    }
    pub fn range(&self) -> Range<u64> {
        self.grid[self.first]..self.grid[self.first + self.span]
    }
    /// Restore original-frame boundaries without expanding a selection to a
    /// whole measure. Keep the full source grid so Whole and range adjustment
    /// can still reach material outside the remembered fragment.
    pub fn select_fragment(&mut self, range: Range<u64>) -> Result<(), &'static str> {
        if self.backup.is_some() || self.page == Page::Playing {
            return Err("Вернитесь к исходной партии перед выбором фрагмента");
        }
        if self.grid.len() < 2
            || range.start >= range.end
            || range.start < self.grid[0]
            || range.end > *self.grid.last().unwrap()
        {
            return Err("Выбранный фрагмент не относится к текущей партии");
        }
        for boundary in [range.start, range.end] {
            if let Err(index) = self.grid.binary_search(&boundary) {
                self.grid.insert(index, boundary);
                self.bars = false;
            }
        }
        self.first = self.grid.binary_search(&range.start).unwrap();
        self.span = self.grid.binary_search(&range.end).unwrap() - self.first;
        self.page = Page::Setup;
        self.cursor = 0;
        self.error = None;
        self.ladder = Default::default();
        Ok(())
    }
    pub fn caption(&self) -> String {
        if !self.bars {
            return format!("Отрезок {}", self.first + 1);
        }
        if self.span == 1 {
            format!("Такт {}", self.first_bar + self.first)
        } else {
            format!(
                "Такты {}–{}",
                self.first_bar + self.first,
                self.first_bar + self.first + self.span - 1
            )
        }
    }
    pub fn indices(&self, original: &[(u64, u64)]) -> Range<usize> {
        let r = self.range();
        original.partition_point(|n| n.0 < r.start)..original.partition_point(|n| n.0 < r.end)
    }
    pub fn selected_note(&self, original: &[(u64, u64)]) -> Option<usize> {
        let notes = self.indices(original);
        notes
            .start
            .checked_add(self.cursor)
            .filter(|&index| index < notes.end)
    }
    /// Roving focus changes no assignment, range, scorer or speed ladder.
    pub fn move_note(&mut self, original: &[(u64, u64)], forward: bool) {
        let last = self.indices(original).len().saturating_sub(1);
        self.cursor = if forward {
            self.cursor.saturating_add(1).min(last)
        } else {
            self.cursor.saturating_sub(1).min(last)
        };
    }
    pub fn flip_selected_note(
        &mut self,
        song: &Song,
        original: &[(u64, u64)],
    ) -> Result<(), &'static str> {
        if self.page != Page::Setup || self.backup.is_some() {
            return Err("Вернитесь к настройке упражнения перед сменой руки");
        }
        if song.notes.len() != original.len() || self.right.len() != original.len() {
            return Err("Партия изменилась. Выберите упражнение снова");
        }
        let index = self
            .selected_note(original)
            .ok_or("В этом фрагменте нет выбранной ноты")?;
        self.flip(song, index);
        self.error = None;
        self.ladder = Default::default();
        Ok(())
    }
    pub fn adjust(&mut self, step: isize, extend: bool) {
        if extend {
            self.span = self
                .span
                .saturating_add_signed(step)
                .clamp(1, self.grid.len() - 1 - self.first)
        } else {
            self.first = self
                .first
                .saturating_add_signed(step)
                .min(self.grid.len() - 1 - self.span)
        }
        self.cursor = 0;
    }
    pub fn cycle_hand(&mut self) {
        self.part = match self.part {
            Part::Original => Part::Right,
            Part::Right => Part::Left,
            Part::Left => Part::Original,
        };
    }
    pub fn flip(&mut self, song: &Song, idx: usize) {
        let Some(n) = song.notes.get(idx) else { return };
        let right = !self.right[idx];
        let first = song.notes.partition_point(|e| e.start_us < n.start_us);
        for (i, other) in song
            .notes
            .iter()
            .enumerate()
            .skip(first)
            .take_while(|(_, x)| x.start_us == n.start_us)
        {
            if other.pitch == n.pitch {
                self.right[i] = right;
            }
        }
        if self.part == Part::Original {
            self.part = if right { Part::Right } else { Part::Left }
        }
    }
    pub fn human(&self, s: &Session, i: usize) -> bool {
        match self.part {
            Part::Original => self.original_assigned.as_deref().unwrap_or(s.assigned())[i],
            Part::Right => self.right[i],
            Part::Left => !self.right[i],
        }
    }
    pub fn change_speed(&mut self, up: bool) {
        let index = SPEEDS.iter().position(|&n| n == self.speed).unwrap_or(3);
        self.speed = SPEEDS[if up {
            (index + 1).min(3)
        } else {
            index.saturating_sub(1)
        }];
        if self.target.is_some_and(|v| v < self.speed) {
            self.target = Some(self.speed)
        }
    }
    pub fn cycle_target(&mut self) {
        self.target = match self.target {
            None => {
                if self.speed == 100 {
                    self.speed = 50;
                }
                Some(100)
            }
            Some(100) => SPEEDS.into_iter().find(|&v| v > self.speed && v < 100),
            Some(cur) => SPEEDS.into_iter().find(|&v| v > cur && v < 100),
        }
    }
    pub fn events<'a>(&'a self, session: &'a Session) -> &'a [ReviewEvent] {
        self.problems
            .get(self.selected)
            .map_or_else(|| session.events(), |p| &p.events)
    }
    pub fn interval(&self, session: &Session) -> Range<u64> {
        let r = self
            .problems
            .get(self.selected)
            .map_or_else(|| 0..*self.grid.last().unwrap(), |p| p.start..p.end);
        scaled_frame(r.start, session.speed())..scaled_frame(r.end, session.speed())
    }
    pub fn build(
        &self,
        song: &Song,
        session: &Session,
        original: &[(u64, u64)],
        speed: u8,
    ) -> Result<Session, &'static str> {
        let mut mask = vec![false; song.notes.len()];
        for i in self.indices(original) {
            mask[i] = self.human(session, i)
        }
        session.exercise_selected(song, &mask, self.range(), speed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn take() -> (Song, Session, Vec<(u64, u64)>) {
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x64MTrk\0\0\0\x4c".to_vec();
        bytes.extend([0, 255, 88, 4, 4, 2, 24, 8]);
        for _ in 0..4 {
            bytes.extend([
                100, 144, 48, 70, 0, 144, 60, 85, 20, 128, 48, 0, 0, 128, 60, 0,
            ])
        }
        bytes.extend([0, 255, 47, 0]);
        let song = pianino_midi::parse(&bytes).unwrap();
        let session = Session::new(&song, "easy", 100).unwrap();
        let frames = song
            .notes
            .iter()
            .map(|n| {
                (
                    song.tempo_map.tick_to_frame(n.start_tick, RATE).unwrap(),
                    song.tempo_map.tick_to_frame(n.end_tick, RATE).unwrap(),
                )
            })
            .collect();
        (song, session, frames)
    }
    #[test]
    fn ladder_requires_two_clean_repeats_at_each_speed_and_stops_at_the_goal() {
        let (song, source, original) = take();
        let mut d = Desk::new(&song, &source, false, false);
        d.cycle_target();
        d.adjust(1, true);
        assert_eq!(d.target, Some(100));
        let mut take = d.build(&song, &source, &original, d.speed).unwrap();
        for (index, speed) in [50, 50, 70, 70, 85, 85, 100, 100].into_iter().enumerate() {
            assert_eq!(take.speed(), speed);
            assert_eq!(take.assigned(), source.assigned());
            for (id, &(from, _)) in original.iter().enumerate() {
                if !source.assigned()[id] {
                    continue;
                }
                let when = scaled_frame(from, speed);
                take.advance(when, when).unwrap();
                take.press(song.notes[id].pitch, when).unwrap();
            }
            let end = scaled_frame(d.range().end, speed);
            take.advance(end, end).unwrap();
            take.finish().unwrap();
            d.ladder.finish(&take, d.target);
            if let Some(next) = d.ladder.next {
                assert!(index < 7);
                take.restart(next).unwrap();
            } else {
                assert_eq!(index, 7)
            }
        }
        assert_eq!(d.ladder.passes, 8);
        assert!(d.ladder.next.is_none());
        assert_eq!(source.score().points, 0);
    }
    #[test]
    fn repeated_miss_suggests_slowing_down_and_never_changes_the_mask() {
        let (song, source, original) = take();
        let mut d = Desk::new(&song, &source, false, false);
        d.change_speed(false);
        d.cycle_target();
        d.cycle_hand();
        d.flip(&song, 0);
        assert!(d.build(&song, &source, &original, d.speed).is_err());
        d.flip(&song, 0);
        let mut t = d.build(&song, &source, &original, d.speed).unwrap();
        let mask = t.assigned().to_vec();
        for pass in 1..=2 {
            t.restart(85).unwrap();
            let end = scaled_frame(d.range().end, 85);
            t.advance(end, end).unwrap();
            t.finish().unwrap();
            d.ladder.finish(&t, d.target);
            assert_eq!(d.ladder.next, if pass == 1 { Some(85) } else { None });
            assert_eq!(mask, t.assigned());
            assert_eq!(t.speed(), 85);
        }
        assert!(d.ladder.message.contains("медленнее"));
    }

    #[test]
    fn exercise_note_navigation_preserves_range_plan_and_ladder() {
        let (song, source, original) = take();
        let mut desk = Desk::new(&song, &source, false, false);
        let range = original[2].0..original[5].1;
        desk.select_fragment(range.clone()).unwrap();
        desk.speed = 70;
        desk.target = Some(100);
        desk.ladder.passes = 1;
        let right = desk.right.clone();
        let identity = source.take_identity();
        assert_eq!(desk.selected_note(&original), Some(2));
        desk.move_note(&original, false);
        assert_eq!(desk.selected_note(&original), Some(2));
        for _ in 0..20 {
            desk.move_note(&original, true);
        }
        assert_eq!(desk.selected_note(&original), Some(5));
        desk.move_note(&original, false);
        assert_eq!(desk.selected_note(&original), Some(4));
        assert_eq!(desk.range(), range);
        assert_eq!(desk.right, right);
        assert!(desk.part == Part::Original);
        assert_eq!(
            (desk.speed, desk.target, desk.ladder.passes),
            (70, Some(100), 1)
        );
        assert_eq!(source.take_identity(), identity);
        assert_eq!(source.score(), Default::default());
    }

    #[test]
    fn exercise_note_hand_change_is_local_and_empty_running_or_mismatched_notes_refuse() {
        let (song, source, original) = take();
        let mut desk = Desk::new(&song, &source, false, false);
        desk.select_fragment(original[2].0..original[5].1).unwrap();
        let before = desk.right.clone();
        let assigned = source.assigned().to_vec();
        let identity = source.take_identity();
        desk.move_note(&original, true);
        assert_eq!(desk.selected_note(&original), Some(3));
        desk.flip_selected_note(&song, &original).unwrap();
        for (index, (&now, &old)) in desk.right.iter().zip(&before).enumerate() {
            assert_eq!(now, if index == 3 { !old } else { old });
        }
        assert!(desk.part == Part::Left);
        assert_eq!(source.assigned(), assigned);
        assert_eq!(source.take_identity(), identity);
        let changed = desk.right.clone();
        assert!(
            desk.flip_selected_note(&song, &original[..original.len() - 1])
                .is_err()
        );
        desk.page = Page::Playing;
        assert!(desk.flip_selected_note(&song, &original).is_err());
        assert_eq!(desk.right, changed);
        desk.page = Page::Setup;
        desk.select_fragment(original[2].0 + 1..original[2].0 + 2)
            .unwrap();
        assert_eq!(desk.selected_note(&original), None);
        desk.move_note(&original, true);
        assert_eq!(desk.cursor, 0);
        assert!(desk.flip_selected_note(&song, &original).is_err());
        assert_eq!(desk.right, changed);
    }

    #[test]
    fn exercise_note_hand_moves_one_physical_unison_attack_together() {
        let (mut song, _, _) = take();
        let duplicate = song.notes[1].clone();
        song.notes.insert(2, duplicate);
        let source = Session::new(&song, "easy", 100).unwrap();
        let original = song
            .notes
            .iter()
            .map(|note| {
                (
                    song.tempo_map.tick_to_frame(note.start_tick, RATE).unwrap(),
                    song.tempo_map.tick_to_frame(note.end_tick, RATE).unwrap(),
                )
            })
            .collect::<Vec<_>>();
        let mut desk = Desk::new(&song, &source, false, false);
        desk.cursor = 1;
        let before = desk.right.clone();
        desk.flip_selected_note(&song, &original).unwrap();
        assert_eq!(desk.right[0], before[0]);
        assert_eq!(desk.right[1], !before[1]);
        assert_eq!(desk.right[2], !before[2]);
        assert_eq!(&desk.right[3..], &before[3..]);
    }

    #[test]
    fn fragment_restores_exact_inside_measure_bounds_and_keeps_the_full_source_grid() {
        let (song, source, original) = take();
        let mut desk = Desk::new(&song, &source, false, false);
        let full = desk.grid[0]..*desk.grid.last().unwrap();
        let original_grid = desk.grid.clone();
        let identity = source.take_identity();
        let range = original[2].0..original[5].1;
        assert!(range.start > 0 && range.end < full.end);
        desk.select_fragment(range.clone()).unwrap();
        assert_eq!(desk.range(), range);
        assert!(!desk.bars);
        assert!(original_grid.iter().all(|at| desk.grid.contains(at)));
        assert_eq!(desk.indices(&original), 2..6);
        let exercise = desk.build(&song, &source, &original, desk.speed).unwrap();
        assert_ne!(exercise.take_identity(), identity);
        for (index, &assigned) in exercise.assigned().iter().enumerate() {
            assert_eq!(
                assigned,
                (2..6).contains(&index) && source.assigned()[index]
            );
        }
        assert_eq!(source.take_identity(), identity);
        assert_eq!(source.score(), Default::default());
        desk.first = 0;
        desk.span = desk.grid.len() - 1;
        assert_eq!(desk.range(), full);
    }

    #[test]
    fn fragment_invalid_or_running_selection_keeps_the_existing_range_and_grid() {
        let (song, source, original) = take();
        let mut desk = Desk::new(&song, &source, false, true);
        let range = desk.range();
        let grid = desk.grid.clone();
        let end = *grid.last().unwrap();
        for (first, last) in [(10, 10), (20, 10), (end, end + 1), (0, end + 1)] {
            assert!(desk.select_fragment(first..last).is_err());
            assert_eq!(desk.range(), range);
            assert_eq!(desk.grid, grid);
        }
        desk.backup = Some(source);
        assert!(desk.select_fragment(original[2].0..original[5].1).is_err());
        assert_eq!(desk.range(), range);
        assert_eq!(desk.grid, grid);
        assert!(desk.count && desk.old_count);
    }

    #[test]
    fn fragment_choice_belongs_to_the_exact_document_and_original_take() {
        let bytes = include_bytes!("../../../fixtures/neon-etude.mid");
        let project = Project::new(bytes).unwrap();
        let source = Session::new(project.song(), "easy", 100).unwrap();
        let mut desk = Desk::new(project.song(), &source, false, false);
        desk.adjust(1, false);
        let selected = FragmentSelection::capture(&project, &source, &desk);
        let range = desk.range();
        assert_eq!(
            selected.range(&project.clone(), &source),
            Some(range.clone())
        );
        let reopened = Project::new(bytes).unwrap();
        assert_eq!(selected.range(&reopened, &source), None);
        let original = project
            .song()
            .notes
            .iter()
            .map(|note| {
                let clock = &project.song().tempo_map;
                (
                    clock.tick_to_frame(note.start_tick, RATE).unwrap(),
                    clock.tick_to_frame(note.end_tick, RATE).unwrap(),
                )
            })
            .collect::<Vec<_>>();
        let exercise = desk
            .build(project.song(), &source, &original, desk.speed)
            .unwrap();
        desk.backup = Some(source);
        let during = FragmentSelection::capture(&project, &exercise, &desk);
        assert_eq!(during.range(&project, &exercise), None);
        assert_eq!(
            during.range(&project, desk.backup.as_ref().unwrap()),
            Some(range)
        );
        let mut returned = desk.backup.take().unwrap();
        returned.restart(100).unwrap();
        assert_eq!(selected.range(&project, &returned), None);
        assert_eq!(during.range(&project, &returned), None);
    }
}
