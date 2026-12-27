//! One window, one local series. The keyboard and the HUD share the audio
//! cursor. Only fresh note-on events reach the scorer. Only complete fixed songs can rank.
use crate::{
    desk::{Desk, Page},
    keys::{self, Held},
    model::Chart,
    runtime::{Phase, Player},
    session::attempts::{Preview, Update, plan as attempt_plan},
};
use pianino_midi::Song;
use pianino_preview::{
    practice::{Grade, Session},
    scaled_frame,
};
use std::{cell::Cell, time::Instant};

pub(crate) mod game;
pub(crate) mod game_setup;
mod learning_draft;
#[cfg(test)]
pub(crate) mod preferences;
pub(crate) mod profile;
mod review_binding;
pub(crate) mod reviews;
mod saved_clip;
pub(crate) mod setup;
use crate::session::attempt_review::{Context as ReviewContext, Detail as ReviewDetail};
use pianino_preview::practice::ReviewOutcome;
pub(crate) use review_binding::ReviewBinding;
#[cfg(all(test, windows))]
pub(crate) use saved_clip::tests::opened as saved_clip_fixture;

#[cfg(windows)]
use crate::win::history_waker;

// Portable tests exercise the real training/history state transitions by
// polling the worker. They do not create a Windows message loop or output.
#[cfg(all(test, not(windows)))]
fn history_waker(_ci: bool) -> impl Fn() + Send + 'static {
    || {}
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ComboEvent {
    Milestone,
    Reset,
}

impl ComboEvent {
    fn transition(previous: u64, current: u64) -> Option<Self> {
        if previous != 0 && current == 0 {
            Some(Self::Reset)
        } else if pianino_assist::multiplier(current) > pianino_assist::multiplier(previous) {
            Some(Self::Milestone)
        } else {
            None
        }
    }

    pub(crate) fn remaining(self, elapsed_frames: u64) -> u8 {
        let millis = match self {
            Self::Milestone => 620,
            Self::Reset => 400,
        };
        let frames = u64::from(pianino_preview::RATE) * millis / 1000;
        (255 * frames.saturating_sub(elapsed_frames) / frames) as u8
    }
}

pub(crate) fn score_feedback(previous: i64, current: i64) -> Option<i64> {
    (current > previous).then_some(current.saturating_sub(previous))
}

#[cfg(windows)]
pub(crate) fn score_flash_remaining(elapsed_frames: u64) -> u8 {
    let frames = u64::from(pianino_preview::RATE) * 280 / 1000;
    (255 * frames.saturating_sub(elapsed_frames) / frames) as u8
}

#[cfg(windows)]
pub(crate) fn combo_progress(combo: u64) -> (u64, u64) {
    match pianino_assist::multiplier(combo) {
        1 => (combo, 10),
        2 => (combo.saturating_sub(10), 15),
        3 => (combo.saturating_sub(25), 25),
        _ => (1, 1),
    }
}

pub struct Training {
    /// Ordinary Studio entry exposes explicit difficulty setup. Command-line
    /// fixtures retain their explicitly supplied preparation contract.
    pub normal_controls: bool,
    pub session: Session,
    pub layout: keys::Mapping,
    pub skill: Option<pianino_assist::fixed::Skill>,
    pub sheet_clock: Option<Vec<(f64, f64)>>,
    pub held: Held,
    pub focused: bool,
    pub hints: bool,
    pub notice: Option<&'static str>,
    pub piano: usize,
    pub last: Option<(u64, Grade, Option<f64>)>,
    pub(crate) combo_event: Option<(u64, ComboEvent)>,
    pub(crate) score_event: Option<(u64, i64)>,
    pub active: bool,
    preparation_generation: u64,
    offer_human_count: Cell<Option<(u64, usize)>>,
    #[cfg(test)]
    offer_count_passes: Cell<u64>,
    pub song: Song,
    pub desk: Option<Desk>,
    // A parked Desk includes a retained Session. Keeping its storage inline
    // in every Training also inflates the ordinary Windows App while no
    // lesson is open, exhausting startup's bounded main-thread stack.
    learning_draft: Option<Box<learning_draft::Draft>>,
    pub restored: bool,
    pub original: Vec<(u64, u64)>,
    pub(crate) length: u64,
    next: usize,
    // An early, already matched attack is never the next instruction.
    matched: [Option<u64>; 128],
    through: u64,
    timing: (i64, u64),
    journal: Option<crate::session::attempts::Journal>,
    title: String,
    source: [u8; 32],
    pub history_status: Option<&'static str>,
    pub clear_token: Option<Preview>,
    pub history_focus: Option<usize>,
    clear_requested: Option<Instant>,
    pub clear_times: [u64; 3],
    clear_paint: Option<Instant>,
    pub reviews: reviews::Panel,
    pub review_candidate: Option<ReviewDetail>,
    review_project: Option<[u8; 32]>,
    review_binding: Option<ReviewBinding>,
    attempt_binding: Option<attempt_plan::Binding>,
    saved_clip: Option<saved_clip::Visit>,
}

impl Training {
    #[cfg(test)]
    pub fn new(
        song: &Song,
        chart: &Chart,
        length: u64,
        name: &str,
        speed: u8,
        hints: bool,
    ) -> Result<Self, &'static str> {
        let session = Session::new(song, name, speed)?;
        Ok(Self::from_session(song, chart, length, session, hints))
    }

    #[cfg(test)]
    fn new_with_skill(
        song: &Song,
        chart: &Chart,
        length: u64,
        name: &str,
        speed: u8,
        hints: bool,
        skill: &pianino_assist::fixed::Skill,
    ) -> Result<Self, &'static str> {
        let layout = keys::Mapping::Virtual;
        let session = Session::with_skill(song, name, speed, skill, &layout.record_keys())?;
        let mut training = Self::from_session(song, chart, length, session, hints);
        training.layout = layout;
        training.skill = Some(skill.clone());
        Ok(training)
    }

    pub(crate) fn from_session(
        song: &Song,
        chart: &Chart,
        length: u64,
        mut session: Session,
        hints: bool,
    ) -> Self {
        session.set_hints(hints);
        Self {
            normal_controls: false,
            session,
            layout: keys::Mapping::Studio,
            skill: None,
            sheet_clock: None,
            held: Held::default(),
            focused: false,
            hints,
            notice: None,
            piano: 0,
            last: None,
            combo_event: None,
            score_event: None,
            active: false,
            preparation_generation: 0,
            offer_human_count: Cell::new(None),
            #[cfg(test)]
            offer_count_passes: Cell::new(0),
            song: song.clone(),
            desk: None,
            learning_draft: None,
            restored: false,
            original: chart.notes.iter().map(|n| (n.start, n.end)).collect(),
            length,
            next: 0,
            matched: [None; 128],
            through: 0,
            timing: (0, 0),
            journal: None,
            title: String::new(),
            source: [0; 32],
            history_status: None,
            clear_token: None,
            history_focus: None,
            clear_requested: None,
            clear_times: [0; 3],
            clear_paint: None,
            reviews: reviews::Panel::default(),
            review_candidate: None,
            review_project: None,
            review_binding: None,
            attempt_binding: None,
            saved_clip: None,
        }
    }
    pub fn calibrate(&mut self, offset_us: i64, identity: u64) {
        let timing = (offset_us, identity);
        if self.timing != timing {
            if let Some(d) = self.desk.as_mut() {
                d.ladder = Default::default();
            }
            if let Some(draft) = &mut self.learning_draft {
                draft.clear_ladder();
            }
            self.timing = timing;
            // Endpoint validation may reject the selected calibration before
            // the first frame. Once scoring starts, this only stages the next
            // take; it cannot relabel retained events with a different input.
            if self.session.applied_timing().is_none()
                && let Some(binding) = &mut self.review_binding
            {
                binding.calibrate(timing);
            }
        }
    }
    pub fn panel(&self) -> Option<&Desk> {
        self.desk.as_ref().filter(|d| d.page != Page::Playing)
    }
    /// A measured take keeps the capacity, ownership and timing of one
    /// explicitly selected profile. Applying another selection requires a
    /// fresh full preparation before an exercise or first scoring frame.
    fn verify_selected_profile(&self) -> Result<(), &'static str> {
        let measured = self.session.has_measured_skill()
            || self.skill.as_ref().is_some_and(|skill| skill.is_measured());
        if measured
            && !self.skill.as_ref().is_some_and(|skill| {
                self.session
                    .matches_skill(skill, &self.layout.record_keys())
            })
        {
            return Err("Профиль навыков изменился. Заново подготовьте партию Assist.");
        }
        Ok(())
    }
    /// An explicit repeat of a played take retains that take's measurement,
    /// even when the next full preparation has a different selected profile.
    /// An unstarted take cannot acquire that privilege; neither can a changed
    /// physical layout or a saved review with a different input context.
    fn verify_clip_profile(&self) -> Result<(), &'static str> {
        let scored = self
            .desk
            .as_ref()
            .and_then(|desk| desk.backup.as_ref())
            .unwrap_or(&self.session);
        if self.saved_clip.is_none()
            && self.layout == keys::Mapping::Virtual
            && scored.applied_timing().is_some()
            && self
                .session
                .measured_skill()
                .is_some_and(|skill| scored.matches_skill(skill, &self.layout.record_keys()))
        {
            return Ok(());
        }
        self.verify_selected_profile()
    }

    pub fn start_clip(
        &mut self,
        chart: &mut Chart,
        player: &mut Player,
    ) -> Result<u64, &'static str> {
        if self.session.measured_skill().is_some() && self.layout != keys::Mapping::Virtual {
            return Err(setup::SKILL_LAYOUT_ERROR);
        }
        if self
            .saved_clip
            .as_ref()
            .is_some_and(|visit| !visit.context.matches(&self.review_context()))
        {
            return Err("Профиль ввода изменился. Вернитесь к сохранённому разбору");
        }
        self.verify_clip_profile()?;
        let d = self.desk.as_mut().ok_or("Сначала выберите отрезок")?;
        let range = d.range();
        if d.backup.is_none() {
            let mut clip = d.build(&self.song, &self.session, &self.original, d.speed)?;
            if let Some(target) = d.target {
                // Preflight all steps using the same immutable target set.
                for speed in crate::desk::SPEEDS
                    .into_iter()
                    .filter(|&n| n > d.speed && n <= target)
                {
                    clip.restart(speed)
                        .map_err(|_| "На высокой скорости партия недоступна. Снизьте цель")?;
                }
                clip.restart(d.speed)?;
            }
            player.configure_range(d.speed, clip.assigned().to_vec(), Some(range.clone()))?;
            d.park_review(&self.session);
            d.backup = Some(std::mem::replace(&mut self.session, clip));
            d.review_candidate = self.review_candidate.take().map(Box::new);
            d.review_binding = self.review_binding.take();
            d.attempt_binding = self.attempt_binding.take();
            d.ladder = Default::default();
        } else {
            self.session.restart_with(d.speed, |assigned| {
                player.configure_range(d.speed, assigned.to_vec(), Some(range.clone()))
            })?;
        }
        player.rehearse = d.count;
        d.page = Page::Playing;
        d.error = None;
        d.ladder.next = None;
        self.restored = false;
        let duration = self.reset_chart(chart, range);
        self.active = true;
        Ok(duration)
    }
    pub fn leave_clip(
        &mut self,
        chart: &mut Chart,
        player: &mut Player,
    ) -> Result<u64, &'static str> {
        let d = self.desk.as_mut().ok_or("Нет отрезка")?;
        let prior = d.backup.as_ref().ok_or("Нет предыдущего результата")?;
        player.configure(prior.speed(), prior.assigned().to_vec())?;
        player.rehearse = d.old_count;
        self.session = d.backup.take().unwrap();
        d.returned_review(&self.song, &self.session);
        self.review_candidate = d.review_candidate.take().map(|detail| *detail);
        let review_binding = d.review_binding.take();
        let attempt_binding = d.attempt_binding.take();
        self.restored = d.finished;
        d.page = if d.finished {
            Page::Review
        } else {
            Page::Setup
        };
        d.cursor = if d.finished { d.review_cursor } else { 0 };
        d.ladder = Default::default();
        let duration = self.reset_chart(chart, 0..self.length);
        // reset_chart prepares a future attempt, but this Session and its
        // captured detail still belong to the moved original take.
        self.review_binding = review_binding;
        self.attempt_binding = attempt_binding;
        // A direct Review -> Review return keeps the same tab and training
        // owner. Retire the clip's retained controls before publishing the
        // restored take, so they cannot navigate its different events.
        self.reviews.advance();
        Ok(duration)
    }
    /// A precomputed first take must bind the selected timing before apply
    /// freezes its identity. Endpoint validation can still reject the applied
    /// offset later without rewriting the user's selected calibration.
    pub(crate) fn apply_start(
        &mut self,
        chart: &mut Chart,
        player: &mut Player,
        selected_timing: (i64, u64),
    ) -> Result<u64, &'static str> {
        self.calibrate(selected_timing.0, selected_timing.1);
        self.apply(chart, player)
    }

    pub fn apply(&mut self, chart: &mut Chart, player: &mut Player) -> Result<u64, &'static str> {
        if self.is_saved_clip_active() {
            return Err("Сначала вернитесь к сохранённому разбору");
        }
        self.verify_selected_profile()?;
        player.configure(self.session.speed(), self.session.assigned().to_vec())?;
        self.restored = false;
        self.desk = None;
        self.review_candidate = None;
        self.reviews.close();
        Ok(self.reset_chart(chart, 0..self.length))
    }
    fn reset_chart(&mut self, chart: &mut Chart, range: std::ops::Range<u64>) -> u64 {
        self.learning_draft = None;
        self.preparation_generation = self.preparation_generation.wrapping_add(1);
        self.offer_human_count.set(None);
        let speed = self.session.speed();
        let duration = scaled_frame(range.end - range.start, speed);
        chart.channels = [false; 16];
        chart.channels[..2].fill(true);
        chart.retime(&self.original, speed, range.clone());
        self.assign(chart, 0);
        self.last = None;
        self.combo_event = None;
        self.score_event = None;
        self.next = 0;
        self.matched.fill(None);
        self.through = keys::horizon(0, duration, 0);
        self.notice = None;
        self.active = false;
        self.session.set_hints(self.hints);
        self.freeze_attempt(range);
        duration
    }

    /// The caller has already established a completed, earned offer. Its
    /// assignment is immutable until another preparation changes generation.
    /// Count original MIDI notes once, including folded unisons; Session's
    /// scoring total instead counts unique attacks and cannot replace this.
    fn raw_human_count_for_offer(&self) -> usize {
        if let Some((generation, count)) = self.offer_human_count.get()
            && generation == self.preparation_generation
        {
            return count;
        }
        let count = self
            .session
            .assigned()
            .iter()
            .filter(|&&human| human)
            .count();
        #[cfg(test)]
        self.offer_count_passes
            .set(self.offer_count_passes.get() + 1);
        self.offer_human_count
            .set(Some((self.preparation_generation, count)));
        count
    }

    fn freeze_attempt(&mut self, range: std::ops::Range<u64>) {
        self.review_binding = ReviewBinding::capture(self);
        self.attempt_binding =
            self.review_project
                .filter(|_| self.source != [0; 32])
                .map(|project| {
                    let (layout, skill) = self.take_input();
                    let skill = skill.map(|skill| skill.identity_bytes());
                    attempt_plan::Binding {
                        source: self.source,
                        project,
                        input: attempt_plan::input_identity(
                            match layout {
                                keys::Mapping::Studio => 0,
                                keys::Mapping::Virtual => 1,
                            },
                            &layout.record_keys(),
                            skill.as_deref(),
                        ),
                        calibration: (self.timing.1 != 0).then_some(self.timing),
                        range,
                        fragment: self.desk.as_ref().is_some_and(|d| d.page == Page::Playing),
                        hints: self.hints,
                    }
                });
    }
    fn assign(&mut self, chart: &mut Chart, first: usize) {
        let mask = self.session.assigned();
        for (note, &human) in chart.notes[first..].iter_mut().zip(&mask[first..]) {
            note.voice = u8::from(!human);
        }
        self.piano = chart
            .notes
            .iter()
            .filter(|n| n.start < n.end && n.voice != 0)
            .count();
    }
    pub fn release(&mut self, player: &mut Player) {
        self.held.clear();
        player.silence();
    }
    pub fn cancel(&mut self, player: &mut Player) {
        self.release(player);
        if self.active {
            self.record_attempt(false);
            self.session.cancel();
            self.active = false;
        }
        self.last = None;
        self.combo_event = None;
        self.score_event = None;
    }
    pub fn sync(
        &mut self,
        player: &mut Player,
        chart: &mut Chart,
        phase: Phase,
        frame: u64,
    ) -> Result<(), &'static str> {
        if !self.active {
            return Ok(());
        }
        // Opening the endpoint can invalidate calibration after Start's
        // preflight. Reject before staging an old offset or scoring a frame;
        // the caller cancels only this new exercise and keeps Return usable.
        if matches!(phase, Phase::Playing | Phase::Finished)
            && self
                .saved_clip
                .as_ref()
                .is_some_and(|visit| !visit.context.matches(&self.review_context()))
        {
            return Err("Профиль ввода изменился. Вернитесь к сохранённому разбору");
        }
        match phase {
            Phase::Playing if !player.accepts_input() => return Ok(()),
            Phase::Playing | Phase::Finished => {
                if self.session.applied_offset_us().is_none() {
                    if self.desk.as_ref().is_some_and(|desk| desk.backup.is_some()) {
                        self.verify_clip_profile()?;
                    } else {
                        self.verify_selected_profile()?;
                    }
                    if let Some(visit) = &self.saved_clip {
                        self.session
                            .stage_exercise_timing(visit.offset_ms, visit.timing_identity)?;
                    } else if let Some(offset) =
                        self.session.measured_skill().map(|skill| skill.offset_ms())
                    {
                        self.session.stage_skill(offset)?;
                    } else if self.layout == keys::Mapping::Virtual
                        && let Some(skill) = &self.skill
                        && (self.session.fixed_song()
                            || self.session.has_measured_skill()
                            || self
                                .desk
                                .as_ref()
                                .and_then(|desk| desk.backup.as_ref())
                                .is_some_and(|session| {
                                    session.fixed_song() || session.has_measured_skill()
                                }))
                    {
                        if self.session.fixed_song() || self.session.has_measured_skill() {
                            self.session.stage_skill(skill.offset_ms())?;
                        } else {
                            // A local fragment of a fixed Virtual Piano take
                            // uses the same fractional skill correction. It
                            // remains an exercise and never gains ranking.
                            self.session.stage_exercise_timing(skill.offset_ms(), 0)?;
                        }
                    } else {
                        self.session.stage_timing(self.timing.0, self.timing.1)?;
                    }
                }
                self.session.set_paused(false);
                self.through = self.through.max(keys::horizon(
                    frame,
                    scaled_frame(self.length, self.session.speed()),
                    player.committed(),
                ));
                let combo_before = self.session.score().combo;
                let changed = self.session.advance(frame, self.through)?;
                self.track_combo(combo_before, frame);
                if changed {
                    let first = self.session.changed_from();
                    if !player.reassign(first, &self.session.assigned()[first..]) {
                        return Err("Партия не совпала с очередью звука. Начните заново.");
                    }
                    self.assign(chart, first);
                }
                while self.next < chart.notes.len() && chart.notes[self.next].start < frame {
                    self.next += 1;
                }
                if phase == Phase::Finished {
                    self.release(player);
                    self.session.finish()?;
                    self.record_attempt(true);
                    if let Some(d) = &mut self.desk {
                        d.ladder.finish(&self.session, d.target);
                        if !self.focused {
                            d.ladder.next = None;
                        }
                    }
                    self.active = false;
                }
            }
            Phase::Paused | Phase::CountPaused => {
                self.session.set_paused(true);
                self.combo_event = None;
                self.score_event = None;
                self.release(player);
            }
            Phase::Stopping | Phase::Stopped | Phase::Error => self.cancel(player),
            _ => {}
        }
        Ok(())
    }
    pub fn press(&mut self, player: &mut Player, note: u8, frame: u64) -> Result<(), &'static str> {
        let before = self.session.score();
        if let Some(m) = self.session.press(note, frame)? {
            self.track_combo(before.combo, frame);
            if let Some(points) = score_feedback(before.points, self.session.score().points) {
                self.score_event = Some((frame, points));
            }
            if m.attack_id.is_some()
                && let Some(hit) = self.session.last_review_event()
            {
                self.matched[usize::from(note)] = hit.expected_frame;
            }
            self.last = Some((frame, m.grade, m.error_ms));
            player.note(note, true);
        }
        Ok(())
    }
    fn track_combo(&mut self, previous: u64, frame: u64) {
        if let Some(event) = ComboEvent::transition(previous, self.session.score().combo) {
            if event == ComboEvent::Reset {
                self.score_event = None;
            }
            self.combo_event = Some((frame, event));
        }
    }
    pub fn cue(&self, chart: &Chart, keyboard: keys::Mapping) -> Option<&'static str> {
        // Do not announce an uncommitted future note through a long rest.
        let end = chart.notes.partition_point(|n| n.start <= self.through);
        chart.notes[self.next.min(end)..end]
            .iter()
            .find(|n| {
                n.voice == 0
                    && n.start < n.end
                    && self.matched[usize::from(n.pitch)] != Some(n.start)
            })
            .and_then(|n| keyboard.label(n.pitch))
    }
    pub fn status(
        &self,
        chart: &Chart,
        keyboard: keys::Mapping,
        state: Phase,
        frame: u64,
        count: bool,
    ) -> String {
        if let Some(msg) = self.notice {
            return msg.into();
        }
        let s = &self.session;
        let level = s.level().label();
        let speed = s.speed();
        let score = s.score();
        if let Some(d) = self.desk.as_ref().filter(|d| d.page == Page::Playing) {
            if state == Phase::Finished {
                return d.ladder.message.clone();
            }
            if state == Phase::Playing && self.last.is_none() {
                return format!(
                    "{}    ·    Повтор {}    ·    {}%    ·    {} из {}",
                    d.caption(),
                    d.ladder.passes + 1,
                    speed,
                    score.results.hits(),
                    s.total()
                );
            }
        }
        let hits = score.results.hits();
        let total = s.total();
        let cue = self.cue(chart, keyboard).unwrap_or("—");
        match state {
            Phase::Playing | Phase::Paused => {
                let detail = if state == Phase::Paused {
                    "Пауза".to_owned()
                } else if let Some((_, grade, delta)) = self.last.filter(|(t, _, _)| {
                    frame.saturating_sub(*t) < u64::from(pianino_preview::RATE) / 2
                }) {
                    match (grade, delta) {
                        (Grade::Wrong, _) => "Лишняя нота".to_owned(),
                        (_, Some(ms)) => format!(
                            "{} {ms:+.0} мс",
                            if grade == Grade::Perfect {
                                "Точно"
                            } else {
                                "Попадание"
                            }
                        ),
                        _ => String::new(),
                    }
                } else {
                    format!("Серия {}", score.combo)
                };
                format!(
                    "{level} · {speed}%    /    {hits} из {total}    /    {} очк.    /    {detail}",
                    score.points
                )
            }
            Phase::Finished if s.fixed_song() => {
                format!(
                    "Фикс. · {level} · {speed}%   /   {hits} из {total}   /   {} очк.",
                    score.points
                )
            }
            Phase::Finished => {
                if self.hints {
                    if let Some(fact) = s.message() {
                        return fact.to_owned();
                    }
                }
                format!("{level} · {speed}%    /    Сыграно {hits} из {total}")
            }
            Phase::Stopped | Phase::Stopping => format!(
                "{}   /   {speed}%   /   Тренировка прервана",
                s.ceiling().label()
            ),
            _ => {
                let extra = if count {
                    "   ·   Отсчёт 3 с"
                } else {
                    ""
                };
                let mode = match (s.fixed_song(), self.layout, self.skill.is_some()) {
                    (true, keys::Mapping::Virtual, true) => "Фикс. · профиль навыка · ",
                    (false, keys::Mapping::Virtual, true) => "Адаптивно · профиль навыка · ",
                    (true, _, _) => "Фикс. · ",
                    _ => "",
                };
                format!("{mode}{level}   /   {speed}%   /   Первая клавиша  {cue}{extra}")
            }
        }
    }
}

impl Training {
    pub(crate) fn set_title(&mut self, title: &str) {
        self.title = title.to_owned();
    }

    pub fn attach_history(&mut self, title: &str, ci: bool, bytes: &[u8]) {
        self.attach_history_digest(title, ci, pianino_midi::project_file::sha256(bytes));
    }

    pub(crate) fn attach_history_digest(&mut self, title: &str, ci: bool, digest: [u8; 32]) {
        let dir = if ci {
            std::env::var_os("PIANINO_PRACTICE_DIR").map(std::path::PathBuf::from)
        } else {
            crate::shortcuts::location().map(|p| p.with_file_name("Practice"))
        };
        self.reviews.attach(dir.clone(), ci);
        self.set_title(title);
        self.source = digest;
        let notify = history_waker(ci);
        self.journal = dir.and_then(|path| crate::session::attempts::Journal::open(path, notify));
    }

    pub(crate) fn bind_review_project(
        &mut self,
        project: &pianino_midi::Project,
    ) -> Result<(), &'static str> {
        if self.is_saved_clip_active() {
            return Err("Сначала вернитесь к сохранённому разбору");
        }
        let bytes = pianino_midi::project_file::encode_layers(project, [None, None], 0, "review")?;
        self.review_project = Some(pianino_midi::project_file::sha256(&bytes));
        if self.review_binding.is_none() && self.session.applied_timing().is_none() {
            self.review_binding = ReviewBinding::capture(self);
        }
        Ok(())
    }

    pub fn review_context(&self) -> ReviewContext {
        ReviewBinding::current(self).context()
    }

    fn capture_review(&mut self, complete: bool) {
        self.review_candidate = None;
        let Some(binding) = &self.review_binding else {
            self.reviews.status = "Для разбора недоступна точная версия партии".into();
            return;
        };
        let context = binding.context();
        let outcome = if complete {
            ReviewOutcome::Completed
        } else {
            ReviewOutcome::Interrupted
        };
        match self.session.review_snapshot(&self.song, outcome) {
            Ok(snapshot) if !snapshot.events.is_empty() => {
                let now = crate::session::attempts::clock();
                self.review_candidate = Some(ReviewDetail {
                    id: now,
                    created_ms: (now / 1_000_000).min(u128::from(u64::MAX)) as u64,
                    title: self.title.clone(),
                    context,
                    snapshot,
                });
                self.reviews.saved = None;
                self.reviews.status.clear();
            }
            Ok(_) => self.reviews.status = "В этой попытке ещё нет музыкальных событий".into(),
            Err(error) => self.reviews.status = error.into(),
        }
        self.reviews.advance();
    }

    pub fn save_review(&mut self) {
        if let Some(detail) = self.review_candidate.clone() {
            self.reviews.save(detail);
        }
    }

    pub fn review_enabled(&self, key: usize) -> bool {
        if self.is_saved_clip_active() {
            return match key {
                reviews::RETURN_REVIEW | 27 => !self.active,
                reviews::SAVE..=reviews::RETURN_REVIEW | 0x700..=0x703 | 0x42 => false,
                _ => true,
            };
        }
        if key == reviews::RETURN_REVIEW {
            return false;
        }
        if key == reviews::REPEAT {
            return self.can_saved_clip();
        }
        if self.reviews.opened() {
            return self.reviews.enabled(key);
        }
        match key {
            reviews::SAVE => {
                self.reviews.enabled(key)
                    && self.review_candidate.as_ref().is_some_and(|detail| {
                        self.reviews
                            .saved
                            .as_ref()
                            .is_none_or(|receipt| receipt.id != detail.id)
                    })
            }
            reviews::SAVED => self.reviews.enabled(key),
            _ => true,
        }
    }

    fn skill_changed(&self) -> bool {
        self.session
            .measured_skill()
            .map(|skill| skill.identity_bytes())
            != self.skill.as_ref().map(|skill| skill.identity_bytes())
    }

    fn take_input(&self) -> (keys::Mapping, Option<&pianino_assist::fixed::Skill>) {
        self.session.measured_skill().map_or_else(
            || (self.layout, self.skill.as_ref()),
            |skill| (keys::Mapping::Virtual, Some(skill)),
        )
    }

    #[cfg(test)]
    pub fn restart(&mut self, layout: keys::Mapping, speed: u8) -> Result<(), &'static str> {
        self.adaptive(layout, speed)
    }

    fn selected_session(
        &self,
        layout: keys::Mapping,
        speed: u8,
    ) -> Result<Option<Session>, &'static str> {
        if self.skill.is_some() && layout != keys::Mapping::Virtual {
            return Err(setup::SKILL_LAYOUT_ERROR);
        }
        let name =
            ["beginner", "easy", "medium", "hard", "expert"][self.session.ceiling() as usize];
        let mut next = match &self.skill {
            Some(skill) if !self.session.matches_skill(skill, &layout.record_keys()) => Some(
                Session::with_skill(&self.song, name, speed, skill, &layout.record_keys())?,
            ),
            None if self.session.has_measured_skill() => {
                Some(Session::new(&self.song, name, speed)?)
            }
            _ => None,
        };
        if let Some(session) = &mut next {
            session.set_hints(self.hints);
        }
        Ok(next)
    }

    /// An explicitly changed skill starts a new comparison series. Repeating
    /// the same skill keeps the series and the immutable ownership constraints.
    pub fn adaptive(&mut self, layout: keys::Mapping, speed: u8) -> Result<(), &'static str> {
        if self.is_saved_clip_active() {
            return Err("Сначала вернитесь к сохранённому разбору");
        }
        if let Some(next) = self.selected_session(layout, speed)? {
            self.session = next;
        } else {
            self.session.restart(speed)?;
        }
        self.layout = layout;
        Ok(())
    }

    pub fn fixed(&mut self, layout: keys::Mapping, speed: u8) -> Result<(), &'static str> {
        if self.is_saved_clip_active() {
            return Err("Сначала вернитесь к сохранённому разбору");
        }
        let mut next = self.selected_session(layout, speed)?;
        let session = next.as_mut().unwrap_or(&mut self.session);
        if layout == keys::Mapping::Virtual {
            let mut notes = crate::virtual_score::voices(&self.song, self.sheet_clock.as_deref())?;
            let base = pianino_assist::fixed::Skill::default();
            pianino_assist::fixed::with_skill(
                &mut notes,
                session.ceiling() as i32,
                speed,
                self.skill.as_ref().unwrap_or(&base),
            )
            .map_err(|_| "Не удалось распределить партию Virtual Piano")?;
            session.restart_virtual(speed, &notes)?;
        } else {
            session.restart_fixed(speed)?;
        }
        if let Some(next) = next {
            self.session = next;
        }
        self.layout = layout;
        Ok(())
    }

    fn studio_voices(&self) -> Result<Vec<pianino_assist::fixed::Assignment>, &'static str> {
        let s = &self.session;
        let layout = self.layout.record_keys();
        let mut notes = Vec::with_capacity(self.original.len());
        for (i, &(start, end)) in self.original.iter().enumerate() {
            let pitch = self.song.notes[i].pitch;
            let key = layout[usize::from(pitch)];
            let human = s.assigned()[i];
            if key.is_none() && human {
                return Err("Нет клавиши для партии");
            }
            let (key, modifier, key_position) = key.unwrap_or((0, 0, -1));
            let start_ms = s.chart_ms(start);
            notes.push(pianino_assist::fixed::Assignment {
                id: i as i64,
                pitch: i32::from(pitch),
                key,
                modifier,
                key_position,
                start_ms,
                duration_ms: s.chart_ms(end) - start_ms,
                owner: i32::from(!human),
                auto_supported: true,
            });
        }
        Ok(notes)
    }

    fn ranked(&self) -> Result<crate::session::attempts::ResultRow, &'static str> {
        let s = &self.session;
        let notes = if self.layout == keys::Mapping::Virtual {
            let mut notes = crate::virtual_score::voices(&self.song, self.sheet_clock.as_deref())?;
            let multiplier = 100.0 / f64::from(s.speed());
            for (note, &human) in notes.iter_mut().zip(s.assigned()) {
                note.start_ms *= multiplier;
                note.duration_ms *= multiplier;
                note.owner = i32::from(!human);
            }
            notes
        } else {
            self.studio_voices()?
        };
        Ok(crate::session::attempts::ResultRow {
            notes,
            level: s.ceiling() as i32,
            offset: s.applied_offset_ms().ok_or("Нет времени исполнения")?,
            song: self.title.clone(),
            score: s.score(),
        })
    }

    fn record_attempt(&mut self, complete: bool) {
        // cancel() clears the live journal. Capture selected detail data first;
        // only the later explicit Save command writes those events to disk.
        if !self.is_saved_clip_active() {
            self.capture_review(complete);
        }
        if self.session.fixed_song() {
            if complete {
                let result = self
                    .ranked()
                    .and_then(|row| self.journal.as_mut().ok_or("Нет папки истории")?.fixed(row));
                self.history_status = Some(result.err().unwrap_or("Сохраняем результат…"));
            }
            return;
        }
        let Some(log) = &mut self.journal else {
            return;
        };
        let Some(binding) = &self.attempt_binding else {
            self.history_status = Some("Для истории недоступна точная версия партии");
            return;
        };
        let session = &self.session;
        let score = session.score();
        let results = score.results;
        let range = &binding.range;
        let offset = session.applied_offset_us();
        let plan = binding.encode(
            session.speed(),
            session.ceiling() as u8,
            session.level() as u8,
            session.applied_timing(),
            session.assigned(),
        );
        let mode = if binding.fragment {
            "Отрезок"
        } else {
            "Пьеса"
        };
        let status = if complete {
            "Завершено"
        } else {
            "Прервано"
        };
        let rank = if complete {
            results.rank().map(|x| format!("{x:?}")).unwrap_or_default()
        } else {
            String::new()
        };
        let accuracy = results
            .accuracy()
            .map(|v| format!("{:.2}", v * 100.0))
            .unwrap_or_default();
        let fields = vec![
            self.title.clone(),
            mode.into(),
            status.into(),
            session.speed().to_string(),
            session.ceiling().label().to_string(),
            session.level().label().to_string(),
            range.start.to_string(),
            range.end.to_string(),
            offset.map(|v| v.to_string()).unwrap_or_default(),
            u8::from(binding.hints).to_string(),
            session.total().to_string(),
            results.perfect.to_string(),
            results.great.to_string(),
            results.good.to_string(),
            results.miss.to_string(),
            results.wrong.to_string(),
            score.points.to_string(),
            score.best_combo.to_string(),
            accuracy,
            rank,
            session.message().unwrap_or_default().to_owned(),
        ];
        if let Err(e) = log.append(fields, plan) {
            self.history_status = Some(e);
        }
    }

    pub fn cancel_clear(&mut self) {
        self.clear_requested = None;
        self.clear_token = None;
        self.clear_paint = None;
    }

    pub fn confirm_painted(&mut self) {
        if let Some(start) = self.clear_paint.take() {
            self.clear_times[2] = start.elapsed().as_nanos() as u64;
        }
    }

    pub fn clear_history(&mut self) {
        if self.is_saved_clip_active() || self.clear_requested.is_some() {
            return;
        }
        let token = self.clear_token.take();
        self.clear_paint = None;
        self.clear_times = [0; 3];
        let start = Instant::now();
        let result = self
            .journal
            .as_mut()
            .ok_or("История недоступна")
            .and_then(|log| log.request_clear(token));
        self.history_status = Some(match result {
            Ok(()) if token.is_none() => {
                self.clear_requested = Some(start);
                "Проверяем историю…"
            }
            Ok(()) => "Очищаем историю…",
            Err(reason) => reason,
        });
    }

    pub fn export_history(&mut self) {
        if self.is_saved_clip_active() {
            return;
        }
        self.history_status = Some(match &mut self.journal {
            Some(log) => match if self.session.fixed_song() {
                log.export_ranked()
            } else {
                log.export()
            } {
                Ok(()) => "Сохраняем CSV…",
                Err(e) => e,
            },
            None => "История недоступна",
        });
    }

    pub fn history_busy(&self) -> bool {
        self.journal.as_ref().is_some_and(|journal| journal.busy()) || self.reviews.busy()
    }

    pub fn poll_history(&mut self) -> bool {
        let Some(log) = &mut self.journal else {
            return false;
        };
        let (pending, outcome) = log.poll();
        match outcome {
            Some(Ok(Update::Ranked(improved))) => {
                self.history_status = Some(if improved {
                    "Личный рекорд"
                } else {
                    "Результат сохранён"
                });
            }
            Some(Ok(Update::RankedCsv)) => self.history_status = Some("CSV в Practice/Records"),
            Some(Ok(Update::Exported)) => self.history_status = Some("CSV в папке Practice"),
            Some(Ok(Update::Confirm(_, result, ready))) => {
                let Some(start) = self.clear_requested.take() else {
                    return pending;
                };
                let token = match result {
                    Ok(token) => token,
                    Err(reason) => {
                        self.history_status = Some(reason);
                        return pending;
                    }
                };
                self.clear_times[0] = ready.duration_since(start).as_nanos() as u64;
                self.clear_times[1] = start.elapsed().as_nanos() as u64;
                self.clear_paint = Some(start);
                self.clear_token = Some(token);
                self.history_focus = Some(27);
                self.history_status = Some("Удалить историю всех занятий и её резерв?");
            }
            Some(Ok(Update::Cleared)) => self.history_status = Some("История очищена"),
            Some(Err(e)) => {
                self.cancel_clear();
                self.history_status = Some(e);
            }
            _ => {}
        }
        pending
    }

    pub fn close_history(&mut self) {
        if self.active {
            self.record_attempt(false);
            self.active = false;
        }
        if let Some(log) = self.journal.take() {
            log.close();
        }
        self.reviews.finish();
    }
}

#[cfg(test)]
#[path = "training/review_binding_tests.rs"]
mod review_binding_tests;

#[cfg(test)]
#[path = "training/clip_tests.rs"]
mod clip_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_preview::RATE;

    pub(super) fn fixture_project() -> pianino_midi::Project {
        let mut track = vec![0, 255, 88, 4, 4, 2, 24, 8];
        for _ in 0..4 {
            track.extend([
                100, 144, 48, 70, 0, 144, 60, 85, 20, 128, 48, 0, 0, 128, 60, 0,
            ]);
        }
        track.extend([0, 255, 47, 0]);
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x64MTrk".to_vec();
        bytes.extend((track.len() as u32).to_be_bytes());
        bytes.extend(track);
        pianino_midi::Project::new(&bytes).unwrap()
    }

    pub(super) fn fixture() -> Training {
        let project = fixture_project();
        let song = project.song();
        let chart = Chart::new(song);
        let length = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, RATE)
            .unwrap();
        let mut training = Training::new(song, &chart, length, "easy", 100, true).unwrap();
        training.title = "Подробный разбор".into();
        training.source = pianino_midi::project_file::sha256(project.bytes());
        training.bind_review_project(&project).unwrap();
        training
    }

    pub(super) fn partial() -> ReviewDetail {
        let mut training = fixture();
        let index = training
            .session
            .assigned()
            .iter()
            .position(|&human| human)
            .unwrap();
        let start = training.original[index].0;
        let pitch = training.song.notes[index].pitch;
        training.session.advance(start, start + 2048).unwrap();
        training.session.press(pitch, start).unwrap();
        training.capture_review(false);
        training.review_candidate.unwrap()
    }

    #[test]
    fn interrupted_review_is_captured_before_cancel_and_waits_for_explicit_save() {
        let mut training = fixture();
        let root = std::env::temp_dir().join(format!(
            "pianino-review-unsaved-{}",
            crate::session::attempts::clock()
        ));
        training.reviews.attach(Some(root.clone()), true);
        let index = training
            .session
            .assigned()
            .iter()
            .position(|&human| human)
            .unwrap();
        let start = training.original[index].0;
        training.session.advance(start, start + 2048).unwrap();
        training
            .session
            .press(training.song.notes[index].pitch, start)
            .unwrap();
        let expected = training.session.events().to_vec();
        training.record_attempt(false);
        training.session.cancel();
        let captured = training.review_candidate.as_ref().unwrap();
        assert_eq!(captured.snapshot.events, expected);
        assert_eq!(captured.snapshot.outcome, ReviewOutcome::Interrupted);
        assert!(training.session.events().is_empty());
        assert!(training.review_enabled(reviews::SAVE));
        assert!(!training.reviews.opened());
        assert!(!training.reviews.busy());
        assert!(!root.exists(), "ending a take must not publish detail data");
    }

    #[test]
    fn saved_context_binds_project_mapping_timing_and_skill_but_not_title() {
        let mut training = fixture();
        let original = training.review_context();
        training.title = "Перенесённая композиция".into();
        assert!(original.matches(&training.review_context()));
        training.layout = keys::Mapping::Virtual;
        assert_ne!(
            original.input_digest,
            training.review_context().input_digest
        );
        training.layout = keys::Mapping::Studio;
        training.calibrate(-125, 7);
        assert_ne!(
            original.input_digest,
            training.review_context().input_digest
        );
        training.calibrate(0, 0);
        training.skill = Some(pianino_assist::fixed::Skill::default());
        assert_ne!(
            original.input_digest,
            training.review_context().input_digest
        );
        training.skill = None;
        assert_eq!(original, training.review_context());
        training.review_project.as_mut().unwrap()[0] ^= 1;
        let changed = training.review_context();
        assert_eq!(changed.source_digest, original.source_digest);
        assert_eq!(changed.input_digest, original.input_digest);
        assert!(!original.matches(&changed));
    }

    #[test]
    fn summary_uses_start_binding_after_live_project_profile_and_hint_edits() {
        let mut training = fixture();
        training.calibrate(-125, 7);
        let mut chart = Chart::new(&training.song);
        let length = training.length;
        training.reset_chart(&mut chart, 0..length);
        training.session.stage_timing(-125, 7).unwrap();
        training.session.advance(0, 2048).unwrap();
        let binding = training.attempt_binding.clone().unwrap();
        let plan = binding.encode(
            training.session.speed(),
            training.session.ceiling() as u8,
            training.session.level() as u8,
            training.session.applied_timing(),
            training.session.assigned(),
        );
        let identity: String = pianino_midi::project_file::sha256(&plan)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        training.source[0] ^= 1;
        training.review_project.as_mut().unwrap()[0] ^= 1;
        training.layout = keys::Mapping::Virtual;
        training.skill = Some(pianino_assist::fixed::Skill::default());
        training.calibrate(48_000, 8);
        training.hints = false;
        training.length += 1;
        assert_eq!(training.attempt_binding.as_ref(), Some(&binding));
        let dir = std::env::temp_dir().join(format!(
            "pianino-summary-binding-{}",
            crate::session::attempts::clock()
        ));
        training.journal = crate::session::attempts::Journal::open(dir.clone(), || {});
        training.record_attempt(false);
        let mut journal = training.journal.take().unwrap();
        journal.export().unwrap();
        journal.close();
        let path = std::fs::read_dir(&dir)
            .unwrap()
            .map(Result::unwrap)
            .find(|entry| entry.path().extension().is_some_and(|ext| ext == "csv"))
            .unwrap()
            .path();
        let csv = std::fs::read_to_string(path).unwrap();
        let fields: Vec<_> = csv.lines().nth(1).unwrap().split(';').collect();
        assert_eq!(fields[8], format!("\"{identity}\""));
        assert_eq!(fields[9], "\"0\"");
        assert_eq!(fields[10], format!("\"{length}\""));
        assert_eq!(fields[11], "\"'-125\"");
        assert_eq!(fields[12], "\"1\"");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn summary_distinguishes_selected_calibration_from_endpoint_rejection() {
        let mut training = fixture();
        training.calibrate(125, 7);
        let mut chart = Chart::new(&training.song);
        training.reset_chart(&mut chart, 0..training.length);
        let binding = training.attempt_binding.as_ref().unwrap().clone();
        assert_eq!(binding.calibration, Some((125, 7)));
        assert_eq!(training.session.applied_timing(), None);
        // This is the real first-frame invalidation path's input, not a
        // measured loopback or a synthetic calibration profile.
        training.calibrate(0, 0);
        training.session.stage_timing(0, 0).unwrap();
        training.session.advance(0, 2048).unwrap();
        assert_eq!(training.session.applied_timing(), Some((0.0, 0)));
        assert_eq!(training.attempt_binding.as_ref(), Some(&binding));
        training.calibrate(48_000, 8);
        assert_eq!(training.session.applied_timing(), Some((0.0, 0)));
        assert_eq!(training.attempt_binding.as_ref(), Some(&binding));
    }

    #[test]
    fn summary_does_not_invent_a_missing_project_binding() {
        let mut training = fixture();
        training.review_project = None;
        let mut chart = Chart::new(&training.song);
        training.reset_chart(&mut chart, 0..training.length);
        assert!(training.attempt_binding.is_none());
        let dir = std::env::temp_dir().join(format!(
            "pianino-summary-unbound-{}",
            crate::session::attempts::clock()
        ));
        training.journal = crate::session::attempts::Journal::open(dir.clone(), || {});
        training.record_attempt(false);
        training.journal.take().unwrap().close();
        assert_eq!(
            training.history_status,
            Some("Для истории недоступна точная версия партии")
        );
        assert!(!dir.exists());
    }
}

#[cfg(test)]
mod combo_feedback_tests {
    use super::ComboEvent::{Milestone, Reset};
    use super::*;

    #[test]
    fn combo_feedback_uses_existing_score_thresholds_and_rearms_after_a_reset() {
        for (before, after) in [(9, 10), (24, 25), (49, 50)] {
            assert_eq!(ComboEvent::transition(before, after), Some(Milestone));
            assert_eq!(ComboEvent::transition(after, after + 1), None);
            assert_eq!(ComboEvent::transition(after, 0), Some(Reset));
        }
        assert_eq!(ComboEvent::transition(0, 1), None);
        assert_eq!(ComboEvent::transition(0, 0), None);
        let rate = u64::from(pianino_preview::RATE);
        assert_eq!(Milestone.remaining(0), 255);
        assert!(Milestone.remaining(rate * 400 / 1000) > 0);
        assert_eq!(Milestone.remaining(rate * 620 / 1000), 0);
        assert_eq!(Reset.remaining(rate * 400 / 1000), 0);
    }

    #[test]
    fn points_feedback_is_the_exact_awarded_delta_not_a_second_score() {
        assert_eq!(score_feedback(900, 1100), Some(200));
        assert_eq!(score_feedback(1100, 1100), None);
        assert_eq!(score_feedback(1100, 0), None);
    }

    #[cfg(windows)]
    #[test]
    fn progress_meter_follows_the_tier_boundaries() {
        assert_eq!(combo_progress(9), (9, 10));
        assert_eq!(combo_progress(10), (0, 15));
        assert_eq!(combo_progress(24), (14, 15));
        assert_eq!(combo_progress(25), (0, 25));
        assert_eq!(combo_progress(49), (24, 25));
        assert_eq!(combo_progress(50), (1, 1));
        assert_eq!(combo_progress(u64::MAX), (1, 1));
        assert_eq!(
            score_flash_remaining(u64::from(pianino_preview::RATE) * 280 / 1000),
            0
        );
    }
}
