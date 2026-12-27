//! F9 prepares a separate MIDI from an immutable project snapshot. This panel
//! has no game window, input sink or system-wide keyboard access.
use super::*;
pub(crate) mod acapella;
pub(crate) mod assist;
pub(crate) mod assist_setup;
use crate::changes::Changes;
pub const TAILS: usize = 0x80b;
pub const SUSTAIN: usize = 0x80c;
pub const INSPECT: usize = 0x809;
pub const SOURCE: usize = 0x80a;
pub const ROW: usize = 0x20000;
pub(crate) const ENTRY_FOCUS: usize = 14;
pub(crate) const SETUP_FOCUS: usize = 15;
pub(crate) const ASSIST_FOCUS: usize = 16;
use pianino_assist::majestic::{self, Review, Tempo};
use pianino_midi::Song;
use std::{
    borrow::Cow,
    sync::Arc,
    thread::{self, JoinHandle},
};
pub(super) const TIMER: usize = 5;
const ERROR: &str = "Не удалось подготовить партию";
pub(crate) const PREPARING_LABEL: &str = "Проверяем клавиши, темп и длинные ноты…";
type Work = JoinHandle<Result<(Review, Changes), &'static str>>;
static REVIEW_OWNER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_review_owner() -> u64 {
    REVIEW_OWNER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

pub struct Panel {
    pub open: bool,
    pub active: Option<Arc<Review>>,
    pub draft: Option<Arc<Review>>,
    pub slower: bool,
    pub reliable: bool,
    pub measured: bool,
    pub timing: majestic::TimingChoice,
    pub confirm: usize,
    pub steps_focus: bool,
    pub inspect_focus: bool,
    pub tail_focus: bool,
    pub acapella_focus: bool,
    pub(crate) review_focus: Option<usize>,
    ui_owner: u64,
    pub acapella: Option<acapella::Panel>,
    // A retained visit owns two complete training/player states. Keep that
    // exceptional owner off the ordinary Home/App startup stack even while
    // the option is empty; the native main thread has a 1 MiB reserve.
    pub(super) performance: Option<Box<workspace::performance::Visit>>,
    next_acapella: Option<workspace::Mode>,
    tails: Option<bool>,
    pub inspecting: bool,
    pub changes: Option<Changes>,
    pub side: usize,
    pub anchor: u64,
    pub phase: Phase,
    pub status: String,
    pub error: bool,
    pub target: PathBuf,
    pub(super) base: PathBuf,
    job: Option<Work>,
    obsolete: bool,
    restart_after_obsolete: bool,
    player: Option<Player>,
    saved: usize,
}
impl Panel {
    pub fn new(base: PathBuf) -> Self {
        Self {
            open: false,
            active: None,
            draft: None,
            slower: false,
            reliable: false,
            measured: true,
            timing: majestic::TimingChoice::Automatic,
            confirm: 0,
            steps_focus: false,
            inspect_focus: false,
            tail_focus: false,
            acapella_focus: false,
            review_focus: None,
            ui_owner: 0,
            acapella: None,
            performance: None,
            next_acapella: None,
            tails: None,
            inspecting: false,
            changes: None,
            side: 0,
            anchor: 0,
            phase: Phase::Ready,
            status: String::new(),
            error: false,
            target: base.clone(),
            base,
            job: None,
            obsolete: false,
            restart_after_obsolete: false,
            player: None,
            saved: 0,
        }
    }
    /// A temporary settings visit shares preparation choices, not the
    /// retained review's controls, player, worker or selected change.
    pub(in crate::win) fn fresh_setup(&mut self) -> Self {
        let job = self.job.take();
        Self {
            active: self.active.clone(),
            slower: self.slower,
            reliable: self.reliable,
            measured: self.measured,
            timing: self.timing,
            tails: self.tails,
            obsolete: job.is_some(),
            job,
            ..Self::new(self.base.clone())
        }
    }
    pub(in crate::win) fn restore_setup(&mut self, mut retained: Box<Self>) {
        debug_assert!(retained.job.is_none());
        retained.job = self.job.take();
        retained.obsolete = retained.job.is_some();
        // A cancelled temporary analysis may retire after Manual Back. Its
        // result is discarded without rebuilding the intact old review.
        retained.restart_after_obsolete = false;
        *self = *retained;
    }
    fn retire_obsolete(&mut self) -> bool {
        if !self.obsolete
            || self.restart_after_obsolete
            || !self.job.as_ref().is_some_and(JoinHandle::is_finished)
        {
            return false;
        }
        let _ = self.job.take().expect("finished obsolete worker").join();
        self.obsolete = false;
        true
    }
    fn stop(&mut self) {
        if let Some(mut p) = self.player.take() {
            p.action(2)
        }
        self.phase = Phase::Ready;
        self.side = 0;
    }
    fn error(&mut self, e: &str) {
        self.status = e.into();
        self.error = true;
    }
    pub fn loading(&self) -> bool {
        self.job.is_some()
    }
    fn reserve_name(&mut self) -> Result<(), &'static str> {
        for n in 1..=1000 {
            let ext = if n == 1 {
                "majestic.mid".into()
            } else {
                format!("majestic-{n}.mid")
            };
            let path = self.base.with_extension(ext);
            if !path
                .try_exists()
                .map_err(|_| "Проверьте доступ к папке исходника")?
            {
                self.target = path;
                return Ok(());
            }
        }
        Err("В этой папке слишком много копий")
    }
}

pub(super) fn piano(song: &Song) -> Cow<'_, Song> {
    if !song.notes.iter().any(|n| n.channel == 9) {
        return Cow::Borrowed(song);
    }
    let mut out = song.clone();
    out.notes.retain(|n| n.channel != 9);
    Cow::Owned(out)
}
pub(super) fn metric(app: &App, key: usize) -> isize {
    let p = &app.game;
    let r = p.draft.as_ref();
    match key {
        129..=149 | 152..=158 => p.acapella.as_ref().map_or(-1, |panel| panel.metric(key)),
        128 => r.map_or(-1, |r| {
            isize::from(r.report.clock == majestic::Clock::Tails)
        }),
        125 => p
            .player
            .as_ref()
            .and_then(Player::selection_start)
            .map_or(-1, |x| x as isize),
        126 => p.anchor as isize,
        127 => isize::from(app.keyboard == keys::Mapping::Virtual),
        119 => p.inspecting as isize,
        120 => p.changes.as_ref().map_or(-1, |c| c.source() as isize),
        121 => p
            .changes
            .as_ref()
            .and_then(Changes::output)
            .map_or(-1, |i| i as isize),
        122 => p.changes.as_ref().map_or(-1, |c| c.position().1 as isize),
        123 => p.changes.as_ref().map_or(-1, |c| c.group().1 as isize),
        124 => p
            .changes
            .as_ref()
            .and_then(Changes::output)
            .zip(r)
            .map_or(-1, |(i, r)| r.generated[i] as isize),
        100 => p.open as isize,
        101 => r.is_some() as isize,
        102 => r.map_or(-1, |x| x.report.speed as isize),
        103 => r.map_or(-1, |x| x.report.added as isize),
        104 => r.map_or(-1, |x| x.report.playable() as isize),
        105 => p.confirm as isize,
        106 => p.active.is_some() as isize,
        107 => p.side as isize,
        108 => p.phase as isize,
        109 => p.error as isize,
        110 => p.saved as isize,
        111 => app.chart.notes.len() as isize,
        112 => r.map_or(-1, |x| x.report.drums as isize),
        113 => r.map_or(-1, |x| x.report.restored as isize),
        114 => p.slower as isize,
        115 => p.reliable as isize,
        116 => r.map_or(-1, |v| v.report.after.hold_ms as isize),
        117 => r.map_or(-1, |v| v.report.after.dispatch_checked as isize),
        118 => r.map_or(-1, |v| v.report.after.worst_us() as isize),
        150 => r.or(p.active.as_ref()).map_or(-1, |v| {
            isize::from(v.report.after.mode == majestic::Profile::Reliable)
        }),
        350 => isize::from(p.timing.automatic()),
        351 => r.map_or(-1, |v| v.report.after.modifier_lead_ms as isize),
        352 => r.map_or(-1, |v| v.report.after.max_notes_per_burst as isize),
        353 => r.map_or(-1, |v| v.report.after.burst_gap_ms as isize),
        354 => r.map_or(-1, |v| v.report.after.key_gap_ms as isize),
        355 => r.map_or(-1, |v| v.report.after.headroom_ms() as isize),
        356 => r.map_or(-1, |v| v.report.after.jitter_ms as isize),
        357 => p
            .active
            .as_ref()
            .map_or(-1, |v| isize::from(v.report.after.choice.automatic())),
        358 => p
            .active
            .as_ref()
            .map_or(-1, |v| v.report.after.hold_ms as isize),
        359 => r.map_or(-1, |v| isize::from(v.report.after.choice.automatic())),
        360 => r.map_or(-1, |v| isize::from(v.report.acoustic.is_some())),
        361 => r
            .and_then(|v| v.report.acoustic)
            .map_or(-1, |v| v.uncovered_notes as isize),
        362 => r
            .and_then(|v| v.report.acoustic)
            .map_or(-1, |v| v.short_notes as isize),
        363 => r
            .and_then(|v| v.report.acoustic)
            .map_or(-1, |v| v.max_uncovered_us as isize),
        _ => -1,
    }
}
fn build(app: &mut App) -> Result<(), &'static str> {
    let p = &mut app.game;
    p.stop();
    p.ui_owner = next_review_owner();
    p.review_focus = None;
    p.draft = None;
    p.changes = None;
    p.inspecting = false;
    p.inspect_focus = false;
    p.steps_focus = false;
    p.status.clear();
    p.error = false;
    p.tail_focus = false;
    let tails = p.tails;
    let measured = p.measured;
    let timing = p.timing;
    let project = app.book.project.clone();
    let layout = app.keyboard.preparation();
    let policy = if p.reliable {
        majestic::Profile::Reliable
    } else {
        majestic::Profile::Preparation
    };
    let tempo = if p.slower {
        Tempo::AllowSlower
    } else {
        Tempo::Keep
    };
    // A cancelled analysis can finish offscreen. Never start unbounded
    // workers by opening and closing the panel on a very large song.
    if p.job.is_some() {
        p.obsolete = true;
        p.restart_after_obsolete = true;
        return Ok(());
    }
    p.job = Some(
        thread::Builder::new()
            .name("Majestic".into())
            .spawn(move || {
                let prepare = if measured {
                    majestic::prepare_measured_with_timing
                } else {
                    majestic::prepare_with_timing
                };
                let review = prepare(&project, &layout, tempo, policy, tails, timing)?;
                let changes = Changes::new(project.song(), &review)?;
                Ok((review, changes))
            })
            .map_err(|_| ERROR)?,
    );
    Ok(())
}
pub(crate) fn entry_available(app: &App) -> bool {
    source::external_available(app)
        && app.practice.is_none()
        && app.manual.is_none()
        && !app.state.busy()
        && !app.book.open
        && !app.placement.editing()
        && app.pressed.is_none()
        && !app.calibration.active()
        && !app.game.open
}

/// Manual keeps its own reversible take while the ordinary game settings
/// are visited. Adaptation and measured personal Assist keep their guards.
pub(crate) fn setup_available(app: &App) -> bool {
    entry_available(app)
        || app.manual.is_some()
            && !app.loading.active()
            && !app.state.busy()
            && !app.player.read().0.busy()
            && !app.book.is_home()
            && !app.book.open
            && !app.book.dirty()
            && !app.placement.editing()
            && app.pending.is_none()
            && app.pressed.is_none()
            && !app.audition_busy()
            && !app.calibration.active()
            && !app.game.open
}

pub(crate) fn assist_available(app: &App) -> bool {
    source::external_available(app)
        && !app.book.is_home()
        && !app.book.open
        && !app.book.dirty()
        && !app.game.open
        && app.game.active.is_none()
        && app.pending.is_none()
        && app.pressed.is_none()
        && !app.calibration.active()
        && app
            .practice
            .as_ref()
            .is_none_or(|t| !t.active && t.panel().is_none())
}

/// This is the local Assist route, not the P09 chord-synchronised mode.
/// Build the replacement fully before the old preview is replaced.
pub(super) fn toggle_assist(hwnd: Handle, app: &mut App) {
    if !assist_available(app) {
        app.hud_error = Some("Сначала остановите исполнение и сохраните исходную партию.".into());
        invalidate(hwnd);
        return;
    }
    // The original fixed Virtual Piano planner requires every melodic note
    // to have a physical key. Do not silently transpose or discard the source.
    if app.practice.is_none()
        && app.keyboard == keys::Mapping::Virtual
        && app
            .book
            .project
            .song()
            .notes
            .iter()
            .any(|n| n.channel != 9 && !(36..=96).contains(&n.pitch))
    {
        app.hud_error = Some("Assist: вне C2–C7. Сначала адаптируйте MIDI.".into());
        invalidate(hwnd);
        return;
    }
    if app.practice.is_none() {
        if let Err(error) = super::assist_settings::open(hwnd, app) {
            app.hud_error = Some(error);
            invalidate(hwnd);
        }
        return;
    }
    let result = source::Take::leave_assist(app);
    match result {
        Ok(take) => {
            if let Some(training) = &mut app.practice {
                training.close_history();
            }
            take.activate(app);
            app.focus = None;
            app.hover = None;
            app.hud_error = None;
            refresh(hwnd, app);
            sync_layer(hwnd, app);
        }
        Err("Для рекорда нужны партии игрока и сопровождения") =>
        {
            app.hud_error = Some(
                "Assist: не удалось выделить обе партии. Выберите или отредактируйте MIDI.".into(),
            );
        }
        Err(error) => app.hud_error = Some(error.into()),
    }
    invalidate(hwnd);
}

/// One explicit main Studio action reaches the actual settings page.
/// A loose file needs a stable library identity for a persistent MP3
/// attachment. Ask before creating a managed snapshot; MIDI-only remains
/// available without a write. No selection or game input is sent here.
pub(super) fn open_setup(hwnd: Handle, app: &mut App) {
    if !setup_available(app) || app.book.is_home() {
        return;
    }
    if app.book.dirty() {
        app.hud_error = Some("Сначала сохраните текущую редакцию композиции.".into());
        invalidate(hwnd);
        return;
    }
    if app.music_link.is_none() && !app.ci && app.manual.is_none() {
        let text = wide(
            "Для сохранения акапеллы вместе с композицией нужна запись в плейлисте.\n\nДа — добавить текущую партию и открыть настройки.\nНет — открыть настройки только для MIDI.\nОтмена — вернуться в студию.\n\nИсходный MIDI не изменяется.",
        );
        let title = wide("Игра в Majestic / MP3");
        // SAFETY: the owned window and UTF-16 strings live for this call.
        match unsafe { MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), 0x123) } {
            6 => {
                if let Err(error) = music::save_for_performance(hwnd, app) {
                    app.hud_error = Some(error);
                    invalidate(hwnd);
                }
                return;
            }
            7 => {}
            _ => return,
        }
    }
    // A loose Manual composition can use MIDI-only setup immediately. Vocal
    // attachment still requires an explicit library identity; do not abandon
    // the parked visit to create a library item as a navigation side effect.
    if app.manual.is_some()
        && let Err(error) = workspace::performance::begin(app)
    {
        app.hud_error = Some(error.into());
        invalidate(hwnd);
        return;
    }
    let requested = workspace::mode(app);
    open(hwnd, app);
    if app.game.open && !app.game.error && app.game.loading() {
        app.game.next_acapella = Some(requested);
        app.game.status = "Открываем настройки режима, окна игры и MP3…".into();
    } else if app.game.performance.is_some() {
        close(hwnd, app);
    }
    invalidate(hwnd);
}

/// Explicit navigation only. The reviewed party is prepared in the same
/// worker as F9; no output, input supervisor or game target is armed here.
pub(in crate::win) fn open_direct(hwnd: Handle, app: &mut App) -> Result<(), &'static str> {
    open_direct_mode(hwnd, app, workspace::mode(app))
}

/// The named library action selects only a preparation draft. The source
/// load owns this mode until it reaches this request, and no transport is
/// armed. Save and Start remain separate actions on the owned P09 panel.
pub(in crate::win) fn open_direct_mode(
    hwnd: Handle,
    app: &mut App,
    requested: workspace::Mode,
) -> Result<(), &'static str> {
    if requested == workspace::Mode::Semi {
        return Err("Полуавтомат открывается через подготовку игрового Assist.");
    }
    if !setup_available(app) {
        return Err("Остановите воспроизведение и вернитесь в Студию.");
    }
    if app.music_link.is_none() {
        return Err("Сначала откройте композицию из библиотеки.");
    }
    if app.book.dirty() {
        return Err("Сначала сохраните текущую редакцию композиции.");
    }
    if app.manual.is_some() {
        workspace::performance::begin(app)?;
    }
    open(hwnd, app);
    if !app.game.open || app.game.error || !app.game.loading() {
        if app.game.performance.is_some() {
            close(hwnd, app);
        }
        return Err("Не удалось начать подготовку партии.");
    }
    app.game.next_acapella = Some(requested);
    app.game.status = "Готовим партию и открываем настройки игры и вокала…".into();
    invalidate(hwnd);
    Ok(())
}

pub(super) fn open(hwnd: Handle, app: &mut App) {
    if !source::external_available(app)
        || app.practice.is_some()
        || app.book.open
        || app.pressed.is_some()
        || app.calibration.active()
    {
        return;
    }
    app.layer.hide();
    app.hover = None;
    app.shifts = 0;
    let p = &mut app.game;
    p.open = true;
    p.ui_owner = next_review_owner();
    p.review_focus = None;
    p.next_acapella = None;
    p.confirm = 0;
    p.anchor = 0;
    p.measured = p
        .active
        .as_ref()
        .is_none_or(|r| r.report.acoustic.is_some());
    p.tails = p
        .active
        .as_ref()
        .map(|r| r.report.clock == majestic::Clock::Tails);
    if let Some(active) = &p.active {
        p.slower = active.report.speed != 100;
        p.timing = active.report.after.choice;
    } else {
        // Explicit profile choices initialize only a new preparation. The
        // existing ready party and the source document are never rewritten.
        match preparation_settings::defaults(app.ci) {
            Ok(settings) => {
                p.reliable = settings.reliable;
                p.slower = settings.allow_slower;
            }
            Err(error) => {
                p.draft = None;
                p.changes = None;
                p.error(error);
                invalidate(hwnd);
                return;
            }
        }
        match keyboard_timing_settings::defaults(app.ci) {
            Ok(settings) => {
                p.timing = settings.choice();
                if !p.timing.automatic() {
                    p.slower = false;
                }
            }
            Err(error) => {
                p.draft = None;
                p.changes = None;
                p.error(error);
                invalidate(hwnd);
                return;
            }
        }
    }
    // SAFETY: this timer only polls the owned preparation and A/B players.
    if unsafe { SetTimer(hwnd, TIMER, 35, 0) } == 0 {
        p.error("Не удалось запустить таймер окна");
    } else if let Err(e) = build(app) {
        app.game.error(e)
    }
    invalidate(hwnd)
}
pub(in crate::win) fn discard_setup(hwnd: Handle, app: &mut App) {
    let p = &mut app.game;
    p.stop();
    p.open = false;
    p.review_focus = None;
    p.next_acapella = None;
    p.acapella = None;
    p.acapella_focus = false;
    p.confirm = 0;
    p.draft = None;
    p.changes = None;
    p.inspecting = false;
    p.inspect_focus = false;
    p.obsolete = p.job.is_some();
    p.restart_after_obsolete = false;
    if p.job.is_none() {
        // SAFETY: kill only the F9 timer for this window. A pending obsolete
        // worker retains this timer until its nonblocking retirement.
        unsafe {
            KillTimer(hwnd, TIMER);
        }
    }
}
fn close(hwnd: Handle, app: &mut App) {
    if !workspace::performance::finish(hwnd, app) {
        discard_setup(hwnd, app);
    }
    app.game.open = false;
    refresh(hwnd, app);
    sync_layer(hwnd, app);
}
pub(super) fn tick(hwnd: Handle, app: &mut App) {
    let p = &mut app.game;
    if p.retire_obsolete() {
        invalidate(hwnd);
    }
    if !p.open {
        if p.job.is_none() {
            // SAFETY: a closed panel has neither a player nor remaining
            // owned work to poll. Manual Back explicitly resumes the timer.
            unsafe {
                KillTimer(hwnd, TIMER);
            }
        }
        return;
    }
    if let Some(panel) = &mut p.acapella {
        if panel.poll() {
            invalidate(hwnd);
        }
        return;
    }
    if p.job.as_ref().is_some_and(|x| x.is_finished()) {
        let job = p.job.take().unwrap();
        if std::mem::take(&mut p.obsolete) {
            let _ = job.join();
            if std::mem::take(&mut p.restart_after_obsolete)
                && let Err(e) = build(app)
            {
                app.game.error(e);
            }
            invalidate(hwnd);
            return;
        }
        match job.join().unwrap_or(Err(ERROR)) {
            Ok((review, changes)) => {
                p.draft = Some(Arc::new(review));
                p.changes = Some(changes);
            }
            Err(e) => p.error(e),
        }
        let direct = p.next_acapella.take();
        if let Some(requested) = direct.filter(|_| p.draft.is_some() && !p.error) {
            if let Err(error) = open_acapella(hwnd, app, acapella::ENTRY, Some(requested)) {
                app.game.error(error);
            }
            invalidate(hwnd);
            return;
        }
        invalidate(hwnd);
    }
    if let Some(player) = &p.player {
        let phase = player.read().0;
        if phase != p.phase {
            p.phase = phase;
            if phase == Phase::Error {
                p.error("Проверьте устройство вывода Windows");
            }
            invalidate(hwnd)
        }
    }
}
pub(super) fn resume_review(hwnd: Handle, app: &mut App) {
    app.game.open = true;
    // SAFETY: restore the same owned review's timer after an idle Manual
    // visit; no analysis or playback is started by this navigation action.
    if unsafe { SetTimer(hwnd, TIMER, 35, 0) } == 0 {
        app.game.error("Не удалось запустить таймер окна");
    }
}
pub(super) fn interrupt(app: &mut App) {
    if let Some(panel) = &app.game.acapella {
        panel.interrupt_preview();
    }
    app.game.confirm = 0;
    app.game.review_focus = None;
    app.game.tail_focus = false;
    app.game.acapella_focus = false;
    app.game.inspect_focus = false;
    app.game.steps_focus = false;
    if let Some(p) = &mut app.game.player {
        p.pause_for_focus()
    }
}

pub(super) fn make(app: &App, song: &Song, from: u64) -> Result<(Player, u64), &'static str> {
    let song = piano(song);
    let tone = app.sound.applied;
    let duration = Preview::prepare_tone(&song, &app.bank, 100, None, None, tone)
        .map_err(|_| "Слишком много голосов или недопустимая длительность")?
        .status()
        .duration;
    let start = song
        .tempo_map
        .tick_to_frame(from, pianino_preview::RATE)
        .ok_or(ERROR)?;
    if start >= duration {
        return Err("Выберите более раннюю позицию");
    }
    let mut player = Player::new(song.into_owned(), app.bank.clone(), app.ci, duration, None)
        .map_err(|_| "Не удалось запустить прослушивание")?;
    player.set_sound(tone, 1., start, duration);
    player.set_volume(app.player.volume());
    Ok((player, duration))
}
fn activate(app: &mut App, selection: Option<Arc<Review>>) -> Result<(), &'static str> {
    if selection.is_none() && app.practice.is_none() {
        let take = source::Take::for_document(app, &app.book.project)?;
        take.activate(app);
        app.game.active = None;
        app.sound.play_version = true;
        return Ok(());
    }
    let song = selection
        .as_ref()
        .map_or_else(|| app.book.project.song(), |r| &r.song);
    let (mut player, duration) = make(app, song, 0)?;
    player.rehearse = app.player.rehearse;
    app.chart = Chart::new(&piano(song));
    app.duration = duration;
    app.frame = 0;
    app.player = player;
    app.game.active = selection;
    app.sound.play_version = true;
    app.overlay = canvas::overlay::Storage::default();
    Ok(())
}
pub(super) fn reset(app: &mut App) -> Result<(), &'static str> {
    activate(app, None)
}
fn transport(p: &mut Panel, k: usize) {
    if k == sc::STOP {
        p.stop();
    } else if let Some(player) = &mut p.player
        && matches!(p.phase, Phase::Playing | Phase::Paused)
    {
        player.action(1)
    }
}
// Stay on the same immutable draft while browsing groups. The editor
// resolves a stable event ID before this temporary review is discarded.
fn inspect(hwnd: Handle, app: &mut App, k: usize) -> Result<(), &'static str> {
    if matches!(k, 0x20 | sc::PAUSE | sc::STOP) {
        transport(&mut app.game, k);
        return Ok(());
    }
    if !matches!(k,27 | 9 | 13 | SOURCE | 0x21..=0x28 | 0x41 | 0x42 | ROW..) {
        return Ok(());
    }
    app.game.stop();
    app.game.error = false;
    app.game.status.clear();
    let project = &app.book.project;
    if matches!(k, 0x41 | 0x42) {
        let r = app.game.draft.as_ref().ok_or(ERROR)?;
        let c = app.game.changes.as_ref().ok_or(ERROR)?;
        if c.output().is_none() {
            return Ok(());
        }
        let after = k == 0x42;
        let song = if after { &r.song } else { project.song() };
        let (mut player, duration) = make(app, song, 0)?;
        player.audition(c.excerpt(project.song(), r, after, duration)?)?;
        player.action(0);
        app.game.player = Some(player);
        app.game.side = k - 0x40;
        app.game.phase = Phase::Opening;
        return Ok(());
    }
    let p = &mut app.game;
    let c = p.changes.as_mut().ok_or(ERROR)?;
    let last = project.song().notes.len() - 1;
    match k {
        27 => p.inspecting = false,
        0x24 => c.choose(0),
        0x23 => c.choose(last),
        0x26 => c.choose(c.source().saturating_sub(1)),
        0x28 => c.choose((c.source() + 1).min(last)),
        0x21 => c.changed(-1),
        0x22 => c.changed(1),
        0x25 => c.attack(-1),
        0x27 => c.attack(1),
        9 => c.relative(1),
        13 | SOURCE => {
            let original = project
                .id_at(c.source())
                .and_then(|id| project.info(id))
                .ok_or(ERROR)?
                .original;
            close(hwnd, app);
            source::handle(hwnd, app, crate::notes::SELECT + original);
        }
        ROW.. => c.choose((k - ROW).min(last)),
        _ => {}
    }
    Ok(())
}
fn key(hwnd: Handle, app: &mut App, k: usize) -> Result<(), &'static str> {
    if app.game.inspecting {
        return inspect(hwnd, app, k);
    }
    let p = &mut app.game;
    if k == 27 {
        if p.confirm != 0 {
            p.confirm = 0;
            p.status.clear()
        } else {
            close(hwnd, app)
        }
        return Ok(());
    }
    if p.loading() {
        return Ok(());
    }
    if k == 9 && p.confirm == 0 && p.draft.is_some() {
        let show = p.draft.as_ref().is_some_and(|r| {
            r.report.acoustic.is_none() && r.report.clock != majestic::Clock::Beats
        });
        let next = if p.steps_focus {
            2
        } else if p.inspect_focus && show {
            3
        } else if p.inspect_focus || p.tail_focus {
            4
        } else {
            1
        };
        p.steps_focus = next == 1;
        p.inspect_focus = next == 2;
        p.tail_focus = next == 3;
        p.acapella_focus = next == 4;
        return Ok(());
    }
    if p.confirm == 0
        && p.draft.is_some()
        && (acapella::Page::from_command(k).is_some() || (k == 13 && p.acapella_focus))
    {
        return open_acapella(hwnd, app, k, None);
    }
    p.acapella_focus = false;
    if p.confirm == 0 && k == SUSTAIN && p.draft.is_some() {
        p.measured = !p.measured;
        return build(app);
    }
    let tails = k == TAILS || (k == 13 && p.tail_focus);
    p.tail_focus = false;
    if p.confirm == 0
        && tails
        && let Some(r) = p.draft.as_ref()
        && r.report.acoustic.is_none()
        && r.report.clock != majestic::Clock::Beats
    {
        p.tails = Some(r.report.clock != majestic::Clock::Tails);
        return build(app);
    }
    if p.confirm == 0 && p.changes.is_some() && (k == INSPECT || (p.inspect_focus && k == 13)) {
        p.stop();
        p.steps_focus = false;
        p.inspect_focus = false;
        p.inspecting = true;
        p.error = false;
        p.status.clear();
        return Ok(());
    }
    p.inspect_focus = false;
    if p.confirm == 0 && (k == manual::ENTRY || (k == 13 && p.steps_focus)) {
        p.steps_focus = false;
        p.stop();
        return manual::enter(hwnd, app);
    }
    p.steps_focus = false;
    let confirmed = p.confirm != 0;
    let k = if confirmed {
        if k != 13 {
            return Ok(());
        }
        std::mem::take(&mut p.confirm)
    } else {
        k
    };
    p.error = false;
    p.status.clear();
    if k == sc::POLICY {
        p.reliable = !p.reliable;
        return build(app);
    }
    if k == 0x54 {
        if !p.timing.automatic() {
            return Err(
                "Ручные интервалы проверяются при исходном темпе. Автоматический режим можно выбрать для следующей подготовки в «Данные → Тайминги клавиш».",
            );
        }
        p.slower = !p.slower;
        return build(app);
    }
    if k == 0x52 && p.active.is_some() {
        reset(app)?;
        close(hwnd, app);
        return Ok(());
    }
    let Some(review) = p.draft.clone() else {
        return Err(ERROR);
    };
    let base = app.book.project.song();
    match k {
        0x41 | 0x42 => {
            p.stop();
            let song = if k == 0x41 { base } else { &review.song };
            let (mut player, _) = make(app, song, app.game.anchor)?;
            player.action(0);
            app.game.player = Some(player);
            app.game.side = k - 0x40;
            app.game.phase = Phase::Opening;
        }
        0x25 | 0x27 | 0x24 => {
            p.stop();
            let step = u64::from(base.ppq) * 4;
            p.anchor = match k {
                0x25 => p.anchor.saturating_sub(step),
                0x27 if p.anchor + step < base.duration_ticks => p.anchor + step,
                0x27 => p.anchor,
                _ => 0,
            };
        }
        0x20 | sc::PAUSE | sc::STOP => transport(p, k),
        13 | 0x53 => {
            p.stop();
            if !review.report.playable() {
                return Err("Партия перегружена. Проверьте темп и повторные ноты");
            }
            if k == 0x53 && !confirmed {
                p.reserve_name()?;
            }
            if !confirmed && (review.report.speed != 100 || k == 0x53) {
                p.confirm = k;
                return Ok(());
            }
            if k == 0x53 {
                review.save(&p.target)?;
                p.saved += 1;
                p.status = format!(
                    "Сохранено рядом с исходником  ·  {}",
                    p.target.file_name().unwrap_or_default().to_string_lossy()
                );
            } else {
                activate(app, Some(review))?;
                close(hwnd, app);
            }
        }
        _ => {}
    }
    Ok(())
}

fn open_acapella(
    hwnd: Handle,
    app: &mut App,
    command: usize,
    requested: Option<workspace::Mode>,
) -> Result<(), &'static str> {
    if app.book.dirty() {
        return Err("Сохраните текущую редакцию композиции перед настройкой исполнения.");
    }
    let review = app
        .game
        .draft
        .as_ref()
        .ok_or("Сначала дождитесь подготовки выбранной композиции.")?
        .clone();
    workspace::performance::begin(app)?;
    let requested = requested
        .unwrap_or_else(|| workspace::performance::selected(app).expect("owned setup visit"));
    let opened = acapella::Panel::open(
        app.music_link,
        app.title.clone(),
        app.ci,
        review,
        app.keyboard,
        [app.keys.0[0], app.keys.0[1], app.keys.0[2]],
        requested,
    );
    let mut panel = match opened {
        Ok(panel) => panel,
        Err(error) => {
            if workspace::performance::finish(hwnd, app) {
                app.hud_error = Some(error.into());
                return Ok(());
            }
            return Err(error);
        }
    };
    if acapella::Page::from_command(command).is_some() {
        panel.command(hwnd, app.ci, command);
    }
    let p = &mut app.game;
    p.stop();
    p.acapella_focus = false;
    p.steps_focus = false;
    p.inspect_focus = false;
    p.tail_focus = false;
    p.acapella = Some(panel);
    Ok(())
}
pub(super) fn seek_vocal(hwnd: Handle, app: &mut App, frame: u64) {
    if let Some(panel) = &mut app.game.acapella {
        panel.seek_vocal(frame);
        invalidate(hwnd);
    }
}

pub(super) fn acapella_tab(hwnd: Handle, app: &mut App, reverse: bool) {
    if let Some(panel) = &mut app.game.acapella {
        panel.tab(reverse);
        invalidate(hwnd);
    }
}

/// Exact authority for controls on the current review. Absolute source
/// rows remain stable while contextual actions bind their selected event.
pub(super) fn review_stamp(app: &App, key: usize) -> Option<String> {
    let p = &app.game;
    if !p.open || p.acapella.is_some() {
        return None;
    }
    let position = if p.inspecting && key < ROW && key != 27 {
        p.changes.as_ref().map(|c| (c.source(), c.output()))
    } else {
        None
    };
    let anchor = (!p.inspecting && matches!(key, 0x25 | 0x27 | 0x41 | 0x42)).then_some(p.anchor);
    Some(format!(
        "{}:{}:{}:{}:{}:{position:?}:{anchor:?}",
        p.ui_owner,
        p.loading(),
        p.inspecting,
        p.confirm,
        p.draft.is_some()
    ))
}

fn clear_review_focus(p: &mut Panel) {
    p.review_focus = None;
    p.steps_focus = false;
    p.inspect_focus = false;
    p.tail_focus = false;
    p.acapella_focus = false;
}

pub(super) fn review_action_enabled(hwnd: Handle, app: &App, key: usize) -> bool {
    app_layout(hwnd, app)
        .accessible_game_review(app)
        .iter()
        .any(|a| a.key == key && a.enabled)
}

pub(super) fn focus_review(app: &mut App, key: usize) {
    clear_review_focus(&mut app.game);
    app.game.review_focus = Some(key);
}

/// Pointer and accessible actions name the actual control, not the Enter
/// key. In particular, a focused tails or steps control must not redirect a
/// click on Apply into a different operation.
pub(super) fn explicit_review_action(hwnd: Handle, app: &mut App, key: usize) {
    if app.game.acapella.is_none() {
        clear_review_focus(&mut app.game);
    }
    command(hwnd, app, key);
}

pub(super) fn keyboard(hwnd: Handle, app: &mut App, key: usize, reverse: bool) {
    if key == 13
        && let Some(focused) = app.game.review_focus
    {
        if review_action_enabled(hwnd, app, focused) {
            explicit_review_action(hwnd, app, focused);
        } else {
            clear_review_focus(&mut app.game);
            invalidate(hwnd);
        }
        return;
    }
    if key == 9 && !app.game.inspecting {
        // Preserve the established first four destinations and extend the
        // sequence to the other visible controls. The inspection page keeps
        // Tab as its existing "other source" command.
        let actions = app_layout(hwnd, app).accessible_game_review(app);
        let mut order = Vec::new();
        for key in [manual::ENTRY, INSPECT, TAILS, acapella::ENTRY, SUSTAIN] {
            if actions.iter().any(|a| a.key == key && a.enabled) {
                order.push(key);
            }
        }
        for action in actions {
            if action.enabled && !order.contains(&action.key) {
                order.push(action.key);
            }
        }
        if !order.is_empty() {
            let next = app
                .game
                .review_focus
                .and_then(|key| order.iter().position(|&v| v == key))
                .map_or(if reverse { order.len() - 1 } else { 0 }, |i| {
                    (i + if reverse { order.len() - 1 } else { 1 }) % order.len()
                });
            focus_review(app, order[next]);
            invalidate(hwnd);
        }
        return;
    }
    clear_review_focus(&mut app.game);
    command(hwnd, app, key);
}

pub(super) fn command(hwnd: Handle, app: &mut App, k: usize) {
    if app.game.acapella.is_some() {
        let requested = app
            .game
            .acapella
            .as_ref()
            .and_then(|panel| panel.saving_mode(k));
        let prepared = match requested
            .map(|mode| workspace::performance::prepare(app, mode))
            .transpose()
        {
            Ok(prepared) => prepared,
            Err(error) => {
                app.game
                    .acapella
                    .as_mut()
                    .expect("current panel")
                    .preparation_error(error);
                invalidate(hwnd);
                return;
            }
        };
        let panel = app.game.acapella.as_mut().expect("current panel");
        let back = panel.command(hwnd, app.ci, k);
        let saved = panel.take_applied_mode();
        if saved.is_some()
            && let Some(prepared) = prepared
        {
            workspace::performance::commit(app, prepared);
        }
        if back {
            app.game.acapella = None;
            workspace::performance::finish(hwnd, app);
        }
        invalidate(hwnd);
        return;
    }
    if let Err(e) = key(hwnd, app, k) {
        app.game.error(e)
    }
    invalidate(hwnd)
}

// Enforce the same limits during ordinary native/cross compilation as well
// as in the executable regression below. C12's parked inline Desk let the
// Release build succeed but then exhausted the Windows main-thread stack
// when opening a score, before the corresponding native routes could run.
const _: () = {
    assert!(
        size_of::<Panel>() <= 4 * 1024,
        "ordinary game panel exceeds its native inline storage budget"
    );
    assert!(
        size_of::<App>() <= 160 * 1024,
        "ordinary App exceeds its native main-thread stack budget"
    );
};

#[cfg(test)]
#[path = "game/library_mode_tests.rs"]
mod library_mode_tests;

#[cfg(test)]
mod handoff_tests {
    use super::*;

    #[test]
    fn ordinary_startup_state_stays_within_native_main_stack_budget() {
        // App is moved through startup, TLS installation and shutdown. An
        // inline retained performance visit previously inflated every copy
        // enough to overflow the ordinary Release EXE before Home existed.
        // Keep the size gate alongside real native startup/return proofs;
        // raising the process stack is not the product repair.
        assert!(
            size_of::<Panel>() <= 4 * 1024,
            "ordinary game panel uses {} inline bytes",
            size_of::<Panel>()
        );
        assert!(
            size_of::<App>() <= 160 * 1024,
            "ordinary App uses {} inline bytes",
            size_of::<App>()
        );
    }

    #[test]
    fn nested_setup_retains_exact_review_and_one_worker_until_closed_retirement() {
        for pending_before_entry in [false, true] {
            let project =
                pianino_midi::Project::open(include_bytes!("../../../../fixtures/t10-chords.mid"))
                    .unwrap();
            let review = Arc::new(
                majestic::prepare(&project, &keys::Mapping::Virtual.preparation(), Tempo::Keep)
                    .unwrap(),
            );
            let mut retained = Panel::new(PathBuf::from("retained-source.mid"));
            retained.ui_owner = next_review_owner();
            let owner = retained.ui_owner;
            retained.draft = Some(review.clone());
            retained.changes = Some(Changes::new(project.song(), &review).unwrap());
            retained.changes.as_mut().unwrap().choose(3);
            retained.anchor = 480;
            retained.status = "Сохранённый разбор".into();
            retained.reliable = true;
            let (release, wait) = std::sync::mpsc::channel();
            let worker = thread::spawn(move || {
                let _ = wait.recv();
                Err("cancelled setup fixture")
            });
            let worker_id = worker.thread().id();
            let mut worker = Some(worker);
            if pending_before_entry {
                retained.job = worker.take();
                retained.obsolete = true;
            }
            let mut temporary = retained.fresh_setup();
            assert!(retained.job.is_none());
            if !pending_before_entry {
                temporary.job = worker.take();
            }
            temporary.ui_owner = next_review_owner();
            temporary.anchor = 0;
            temporary.status = "Временная подготовка".into();
            temporary.obsolete = true;
            temporary.restart_after_obsolete = true;
            assert_eq!(temporary.job.as_ref().unwrap().thread().id(), worker_id);
            temporary.restore_setup(Box::new(retained));
            assert!(!temporary.open && temporary.loading());
            assert_eq!(temporary.ui_owner, owner);
            assert!(Arc::ptr_eq(temporary.draft.as_ref().unwrap(), &review));
            assert_eq!(temporary.changes.as_ref().unwrap().source(), 3);
            assert_eq!(temporary.anchor, 480);
            assert_eq!(temporary.status, "Сохранённый разбор");
            assert!(temporary.reliable && temporary.obsolete && !temporary.restart_after_obsolete);
            assert_eq!(temporary.job.as_ref().unwrap().thread().id(), worker_id);
            assert!(!temporary.retire_obsolete());
            release.send(()).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !temporary.job.as_ref().unwrap().is_finished() {
                assert!(
                    std::time::Instant::now() < deadline,
                    "fixture worker did not finish"
                );
                thread::yield_now();
            }
            // This is the same retirement used while the panel is closed.
            // It must clear the updater's loading gate without reopening,
            // rebuilding or losing the original review selection.
            assert!(temporary.retire_obsolete());
            assert!(!temporary.loading() && !temporary.open && !temporary.obsolete);
            assert!(Arc::ptr_eq(temporary.draft.as_ref().unwrap(), &review));
            assert_eq!(temporary.changes.as_ref().unwrap().source(), 3);
            assert_eq!(temporary.ui_owner, owner);
            assert_eq!(temporary.anchor, 480);
            assert!(!temporary.retire_obsolete());
        }
    }
}
