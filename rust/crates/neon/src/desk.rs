//! Short-lived review and loop editor. All boundaries and identities belong
//! to the original song. Neither an edit nor a retry touches the source take.
use pianino_midi::Song;
use pianino_preview::{
    RATE,
    practice::{Grade, Problem, ReviewEvent, ReviewPlan, Session},
    scaled_frame,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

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

/// The graph keeps the target's original position. A pre-source input gets
/// an explicit signed time in details instead of borrowing that zero frame.
pub fn review_event_time(event: &pianino_preview::practice::ReviewEvent) -> String {
    match event.actual_before_source {
        Some(before) => format!("Ввод −{:.2} мс", before as f64 * 1000.0 / f64::from(RATE)),
        None => time(event.expected_frame.or(event.actual_frame).unwrap_or(0)),
    }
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
                Grade::Wrong => {
                    let frame = e.actual_source_frame()?;
                    Some((
                        if frame < 0 { 2 } else { 1 },
                        frame.unsigned_abs() / (u64::from(RATE) / 4),
                    ))
                }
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
        let fact = session.message();
        self.message = fact.map_or_else(
            || progress.clone(),
            |fact| format!("{progress}    ·    {fact}"),
        );
        if repeated {
            // A remaining miss can coexist with a real 6/8 -> 7/8 gain.
            // Keep that confirmed fact, while still stopping this ladder.
            if fact.is_none() || r.hits() == 0 {
                if speed > 50 {
                    self.message =
                        format!("{progress}    ·    Ошибка повторилась. Попробуйте медленнее")
                } else {
                    self.message = format!("{progress}    ·    Попробуйте более короткий отрезок")
                }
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
            if fact.is_none() {
                self.message = format!("{progress}    ·    Без пропусков и лишних нот");
            }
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
    pub review_saved: Option<crate::session::attempt_review::Receipt>,
    pub review_status: Option<String>,
    pub review_binding: Option<crate::training::ReviewBinding>,
    pub attempt_binding: Option<crate::session::attempts::plan::Binding>,
    pub ladder: Ladder,
    pub error: Option<&'static str>,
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
            review_saved: None,
            review_status: None,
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
        session.exercise_like(song, &mask, self.range(), session.ceiling(), speed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_labels_show_signed_physical_input_instead_of_a_fabricated_zero() {
        let event = ReviewEvent {
            id: 1,
            attack_id: Some(0),
            expected_frame: Some(0),
            actual_frame: None,
            actual_before_source: Some(1764),
            expected_pitch: Some(36),
            actual_pitch: Some(36),
            error_ms: Some(-40.0),
            grade: Grade::Perfect,
        };
        assert_eq!(review_event_time(&event), "Ввод −40.00 мс");
        let label = crate::training::reviews::event_label(&event);
        assert!(label.starts_with("Ввод −40.00 мс"));
        assert!(label.contains("C2"));
        assert_eq!(event.expected_frame, Some(0));
    }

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
}
