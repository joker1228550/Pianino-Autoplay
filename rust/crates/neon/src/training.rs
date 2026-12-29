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
use std::time::Instant;

mod entry;
pub(crate) mod persistence;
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
    pub song: Song,
    pub desk: Option<Desk>,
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
    summary_failure: Option<&'static str>,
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

    fn from_session(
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
            song: song.clone(),
            desk: None,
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
            summary_failure: None,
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
    pub fn start_clip(
        &mut self,
        chart: &mut Chart,
        player: &mut Player,
    ) -> Result<u64, &'static str> {
        if self.reviews.busy() {
            return Err("Дождитесь завершения сохранения разбора перед началом упражнения");
        }
        if self.session.virtual_skill_identity()
            != self.skill.as_ref().map(|skill| skill.identity_bytes())
        {
            return Err("Профиль изменился. Начните новую попытку перед тренировкой фрагмента");
        }
        if self
            .saved_clip
            .as_ref()
            .is_some_and(|visit| !visit.context.matches(&self.review_context()))
        {
            return Err("Профиль ввода изменился. Вернитесь к сохранённому разбору");
        }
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
            d.backup = Some(std::mem::replace(&mut self.session, clip));
            d.review_candidate = self.review_candidate.take().map(Box::new);
            d.review_saved = self.reviews.saved.take();
            d.review_status = Some(std::mem::take(&mut self.reviews.status));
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
        self.review_candidate = d.review_candidate.take().map(|detail| *detail);
        self.reviews.saved = d.review_saved.take();
        self.reviews.status = d.review_status.take().unwrap_or_default();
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
        player.configure(self.session.speed(), self.session.assigned().to_vec())?;
        Ok(self.apply_admitted(chart))
    }

    fn apply_admitted(&mut self, chart: &mut Chart) -> u64 {
        self.restored = false;
        self.desk = None;
        self.review_candidate = None;
        self.reviews.close();
        self.reset_chart(chart, 0..self.length)
    }

    /// Publish the next whole-song take only after the actual Player accepts
    /// its complete mask and speed. A stale UI idle observation cannot erase
    /// the old score, review or level offer when output refuses the change.
    pub(crate) fn prepare_full(
        &mut self,
        layout: keys::Mapping,
        transition: setup::Transition,
        chart: &mut Chart,
        player: &mut Player,
    ) -> Result<u64, &'static str> {
        if self.is_saved_clip_active() {
            return Err("Сначала вернитесь к сохранённому разбору");
        }
        let speed = self.session.speed();
        let fixed = self.session.fixed_song();
        let admit = |speed, assigned: &[bool]| player.configure(speed, assigned.to_vec());
        match transition {
            setup::Transition::SwitchMode if fixed => self.adaptive_with(layout, speed, admit),
            setup::Transition::SwitchMode => self.fixed_with(layout, speed, admit),
            setup::Transition::Play if fixed => self.fixed_with(layout, speed, admit),
            setup::Transition::Speed(speed) if fixed => self.fixed_with(layout, speed, admit),
            setup::Transition::Play => self.adaptive_with(layout, speed, admit),
            setup::Transition::Speed(speed) => self.adaptive_with(layout, speed, admit),
            setup::Transition::Accept => self.accept_offer_with(layout, admit),
        }?;
        Ok(self.apply_admitted(chart))
    }
    fn reset_chart(&mut self, chart: &mut Chart, range: std::ops::Range<u64>) -> u64 {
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

    fn freeze_attempt(&mut self, range: std::ops::Range<u64>) {
        self.review_binding = ReviewBinding::capture(self);
        self.attempt_binding =
            self.review_project
                .filter(|_| self.source != [0; 32])
                .map(|project| {
                    let skill = self.skill.as_ref().map(|skill| skill.identity_bytes());
                    attempt_plan::Binding {
                        source: self.source,
                        project,
                        input: attempt_plan::input_identity(
                            match self.layout {
                                keys::Mapping::Studio => 0,
                                keys::Mapping::Virtual => 1,
                            },
                            &self.layout.record_keys(),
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
                    if let Some(visit) = &self.saved_clip {
                        self.session
                            .stage_exercise_timing(visit.offset_ms, visit.timing_identity)?;
                    } else if let Some(offset) =
                        self.session.virtual_skill().map(|skill| skill.offset_ms())
                    {
                        // Use the profile admitted for this take, even if a
                        // later selection is already waiting for the next one.
                        self.session.stage_skill(offset)?;
                    } else if self.layout == keys::Mapping::Virtual
                        && let Some(skill) = &self.skill
                        && (self.session.fixed_song()
                            || self
                                .desk
                                .as_ref()
                                .and_then(|desk| desk.backup.as_ref())
                                .is_some_and(Session::fixed_song))
                    {
                        if self.session.fixed_song() {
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
                    (true, keys::Mapping::Virtual, true) => "Фикс. · профиль 3.18.7 · ",
                    (true, _, _) => "Фикс. · ",
                    (false, keys::Mapping::Virtual, true) => "Адаптивно · профиль 3.18.7 · ",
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

    /// A newly selected profile belongs to the next explicitly started take.
    /// Prepare its complete plan before replacing any retained score or review.
    pub fn adaptive(&mut self, layout: keys::Mapping, speed: u8) -> Result<(), &'static str> {
        self.adaptive_with(layout, speed, |_, _| Ok(()))
    }

    fn adaptive_with(
        &mut self,
        layout: keys::Mapping,
        speed: u8,
        admit: impl FnOnce(u8, &[bool]) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        if self.is_saved_clip_active() {
            return Err("Сначала вернитесь к сохранённому разбору");
        }
        setup::compatible_skill(layout, self.skill.as_ref())?;
        if self.layout == layout
            && self.session.virtual_skill_identity()
                == self.skill.as_ref().map(|skill| skill.identity_bytes())
        {
            return self
                .session
                .restart_with(speed, |assigned| admit(speed, assigned));
        }
        let name = setup::Choice::current(self).name();
        let mut session =
            setup::adaptive_session(&self.song, name, speed, layout, self.skill.as_ref())?;
        session.set_hints(self.hints);
        admit(session.speed(), session.assigned())?;
        self.session = session;
        self.layout = layout;
        Ok(())
    }

    fn accept_offer_with(
        &mut self,
        layout: keys::Mapping,
        admit: impl FnOnce(u8, &[bool]) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        setup::compatible_skill(layout, self.skill.as_ref())?;
        if self.layout != layout
            || self.session.virtual_skill_identity()
                != self.skill.as_ref().map(|skill| skill.identity_bytes())
        {
            return Err("Профиль изменился. Начните новую попытку перед повышением уровня");
        }
        let speed = self.session.speed();
        self.session
            .accept_offer_with(|assigned| admit(speed, assigned))
    }

    pub fn fixed(&mut self, layout: keys::Mapping, speed: u8) -> Result<(), &'static str> {
        self.fixed_with(layout, speed, |_, _| Ok(()))
    }

    fn fixed_with(
        &mut self,
        layout: keys::Mapping,
        speed: u8,
        admit: impl FnOnce(u8, &[bool]) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        if self.is_saved_clip_active() {
            return Err("Сначала вернитесь к сохранённому разбору");
        }
        setup::compatible_skill(layout, self.skill.as_ref())?;
        let mut choice = setup::Choice::current(self);
        choice.speed = speed;
        let mut session = if layout == keys::Mapping::Virtual {
            setup::fixed_virtual_session(
                &self.song,
                self.sheet_clock.as_deref(),
                choice,
                self.skill.as_ref(),
            )?
        } else {
            let mut session = setup::adaptive_session(
                &self.song,
                choice.name(),
                speed,
                layout,
                self.skill.as_ref(),
            )?;
            session.restart_fixed(speed)?;
            session
        };
        session.set_hints(self.hints);
        admit(session.speed(), session.assigned())?;
        self.session = session;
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
        self.summary_failure = None;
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
                self.summary_failure = result.err();
                self.history_status = Some(self.summary_failure.unwrap_or("Сохраняем результат…"));
            }
            return;
        }
        let Some(log) = &mut self.journal else {
            self.summary_failure = Some("Нет папки истории");
            self.history_status = self.summary_failure;
            return;
        };
        let Some(binding) = &self.attempt_binding else {
            self.summary_failure = Some("Для истории недоступна точная версия партии");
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
            self.summary_failure = Some(e);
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

    /// Settle the actual transport before the application tests publication
    /// readiness. Cleanup runs after the window is gone and is too late to
    /// admit a new summary or report its first failure. Keep the Journal and
    /// captured detail usable if persistence refuses this close.
    pub(crate) fn prepare_close(
        &mut self,
        player: &mut Player,
        chart: &mut Chart,
    ) -> Result<(), &'static str> {
        if !self.active {
            return Ok(());
        }
        let (phase, frame) = player.read();
        // Read Finished before Stop revokes the transport generation. A late
        // UI timer must not turn a naturally completed take into Interrupted.
        let settled = self.sync(player, chart, phase, frame);
        self.cancel(player);
        player.action(2);
        if let Some(desk) = &mut self.desk {
            // Waiting for disk I/O must never start the next ladder step.
            desk.ladder.next = None;
        }
        settled.and_then(|()| self.summary_failure.take().map_or(Ok(()), Err))
    }

    pub fn close_history(&mut self) {
        if self.active {
            self.record_attempt(false);
            self.active = false;
        }
        // Accepted history operations retain their profile and queue owner.
        // A document/mode change must never join disk I/O on the UI thread.
        self.journal.take();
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
#[path = "training/history_owner_tests.rs"]
pub(crate) mod history_owner_tests;

#[cfg(test)]
#[path = "training/final_close_tests.rs"]
pub(crate) mod final_close_tests;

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
