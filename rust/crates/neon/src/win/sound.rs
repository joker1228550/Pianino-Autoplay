//! A/B settings are a draft. No edit is applied to the MIDI or to the
//! playing setup until Enter. Export uses a separate cancellable worker.
use super::*;
use pianino_midi::{Project, Song};
use pianino_preview::{
    RATE, Tone,
    compare::{self, Levels},
    scaled_frame, wav,
};
use std::{
    collections::hash_map::RandomState,
    hash::BuildHasher,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

const TIMER: usize = 4;
const AGAIN: &str = "Проверьте композицию и число одновременно звучащих нот";
const BUSY: &str = "Не удалось запустить обработку звука";

pub(crate) const OUTPUT: usize = 0x701;
pub(crate) const REMEMBER: usize = 0x702;

pub(crate) struct Picker {
    pub rows: Vec<(Option<String>, String)>,
    pub cursor: usize,
    pub remember: bool,
}

impl Picker {
    fn new(items: Vec<(String, String)>, selected: &Option<String>) -> Self {
        let mut rows = vec![(None, "По умолчанию в Windows".to_owned())];
        rows.extend(items.into_iter().map(|(id, label)| (Some(id), label)));
        let cursor = rows
            .iter()
            .position(|(id, _)| id == selected)
            .unwrap_or_else(|| {
                rows.push((selected.clone(), "Выбранный выход недоступен".into()));
                rows.len() - 1
            });
        Self {
            rows,
            cursor,
            remember: false,
        }
    }
}

enum Done {
    Outputs(Vec<(String, String)>),
    Measured(Levels),
    Saved,
}
struct Job {
    cancel: Arc<AtomicBool>,
    thread: JoinHandle<Result<Done, String>>,
}
impl Job {
    fn stop(&self) {
        self.cancel.store(true, Ordering::Release);
    }
}

pub struct Panel {
    pub open: bool,
    pub confirm: bool,
    pub exporting: bool,
    pub blind: bool,
    pub second: bool,
    pub matching: bool,
    pub status: String,
    pub error: bool,
    pub source: String,
    pub file: String,
    pub anchor: u64,
    pub duration: u64,
    pub frame: u64,
    pub phase: Phase,
    pub volume: u8,
    pub applied: Tone,
    pub(crate) picker: Option<Picker>,
    pub(crate) endpoint: Option<String>,
    pub(crate) remember: bool,
    settings_snapshot: Option<crate::desktop_settings::Snapshot>,
    pub(crate) play_version: bool,
    game: Option<Arc<pianino_assist::majestic::Review>>,
    pub(super) base: PathBuf,
    path: PathBuf,
    swapped: bool,
    edited: bool,
    levels: Option<Levels>,
    player: Option<Player>,
    job: Option<Job>,
    exports: u32,
}
impl Panel {
    pub(super) fn new(base: PathBuf) -> Self {
        Self {
            picker: None,
            endpoint: None,
            open: false,
            confirm: false,
            exporting: false,
            blind: false,
            second: false,
            matching: false,
            status: String::new(),
            error: false,
            source: String::new(),
            file: String::new(),
            anchor: 0,
            duration: 0,
            frame: 0,
            phase: Phase::Ready,
            volume: 65,
            remember: false,
            settings_snapshot: None,
            applied: Tone::Classic,
            play_version: true,
            game: None,
            base,
            path: PathBuf::new(),
            swapped: false,
            edited: true,
            levels: None,
            player: None,
            job: None,
            exports: 0,
        }
    }
    fn tone(&self) -> Tone {
        if self.second ^ self.swapped {
            Tone::Expressive
        } else {
            Tone::Classic
        }
    }
    fn song<'a>(&'a self, project: &'a Project) -> std::borrow::Cow<'a, Song> {
        game::piano(if self.edited {
            self.game
                .as_ref()
                .map_or_else(|| project.song(), |v| &v.song)
        } else {
            project.original()
        })
    }
    fn restore(&mut self, volume: u8) {
        self.open = true;
        self.picker = None;
        self.endpoint = crate::runtime::selected_output();
        self.error = false;
        self.blind = false;
        self.swapped = false;
        self.confirm = false;
        self.second = self.applied == Tone::Expressive;
        self.edited = self.play_version;
        self.volume = volume;
        self.remember = false;
        self.settings_snapshot = None;
        self.phase = Phase::Ready;
        self.anchor = 0;
        self.frame = 0;
        self.status.clear();
    }
    fn fail(&mut self, msg: String) {
        self.error = true;
        self.status = msg;
    }
    fn stop(&mut self) {
        if let Some(mut player) = self.player.take() {
            player.action(2);
        }
        self.phase = Phase::Stopped;
        self.frame = self.anchor;
    }
    pub fn last_anchor(&self) -> u64 {
        self.levels
            .map_or(0, |l| l.frames[0].min(l.frames[1]).saturating_sub(1))
    }
    fn length(&mut self) {
        if let Some(levels) = self.levels {
            self.duration = if self.blind {
                levels.longest()
            } else {
                levels.frames[usize::from(self.second)]
            };
            self.anchor = self.anchor.min(self.last_anchor());
            self.frame = self.anchor;
        }
    }
    fn choose(&mut self, project: &Project, bank: &Arc<Bank>) -> Result<(), String> {
        self.stop();
        self.source = if self.edited {
            "Для игры"
        } else {
            "Исходник"
        }
        .into();
        self.levels = None;
        self.duration = 0;
        let song = self.song(project).into_owned();
        let bank = bank.clone();
        self.start(move |cancel| {
            compare::analyze(&song, &bank, cancel)
                .map(Done::Measured)
                .map_err(|_| AGAIN.into())
        })?;
        self.matching = true;
        Ok(())
    }
    fn start(
        &mut self,
        task: impl FnOnce(&AtomicBool) -> Result<Done, String> + Send + 'static,
    ) -> Result<(), String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let thread = thread::Builder::new()
            .name("Neon WAV".into())
            .spawn(move || task(&flag))
            .map_err(|_| BUSY.to_string())?;
        self.job = Some(Job { cancel, thread });
        Ok(())
    }
    fn listen(&mut self, project: &Project, bank: &Arc<Bank>, ci: bool) -> Result<(), String> {
        let levels = self.levels.ok_or(AGAIN)?;
        let tone = self.tone();
        self.length();
        let song = self.song(project);
        let mut player = Player::new(
            song.clone().into_owned(),
            bank.clone(),
            ci,
            self.duration,
            None,
        )
        .map_err(|_| BUSY)?;
        player.audition_output = Some(self.endpoint.clone());
        player.set_sound(
            tone,
            levels.gains[usize::from(tone == Tone::Expressive)],
            self.anchor,
            self.duration,
        );
        player.set_volume(self.volume);
        player.action(0);
        self.phase = Phase::Opening;
        self.player = Some(player);
        Ok(())
    }
    fn target(&mut self) -> Result<(), String> {
        for n in 1..=999 {
            let p = if n == 1 {
                self.base.with_extension("wav")
            } else {
                let mut name = self
                    .base
                    .file_stem()
                    .ok_or("Нет имени исходного файла")?
                    .to_owned();
                name.push(format!("-{n}.wav"));
                self.base.with_file_name(name)
            };
            let mut partial = p.as_os_str().to_owned();
            partial.push(".partial");
            if Path::new(&partial)
                .try_exists()
                .map_err(|_| "Нет доступа к папке композиции")?
            {
                continue;
            }
            if !p
                .try_exists()
                .map_err(|_| "Нет доступа к папке композиции")?
            {
                self.file = p
                    .file_name()
                    .ok_or("Нет имени WAV")?
                    .to_string_lossy()
                    .into_owned();
                self.path = p;
                self.confirm = true;
                return Ok(());
            }
        }
        Err("Заняты все имена WAV рядом с композицией".into())
    }
    fn export(&mut self, project: &Project, bank: &Arc<Bank>) -> Result<(), String> {
        let levels = self.levels.ok_or(AGAIN)?;
        let tone = self.tone();
        let song = self.song(project).into_owned();
        let bank = bank.clone();
        let path = self.path.clone();
        self.start(move |cancel| {
            let preview = compare::plan(&song, &bank, levels, tone).map_err(|_| AGAIN)?;
            wav::export(&path, preview, cancel)?;
            Ok(Done::Saved)
        })?;
        self.confirm = false;
        self.exporting = true;
        Ok(())
    }
    fn flip(&mut self, swap: bool) {
        self.stop();
        if self.blind {
            self.second ^= self.swapped;
            self.status = if self.swapped {
                "A — выразительное, B — прежнее"
            } else {
                "A — прежнее, B — выразительное"
            }
            .into();
            self.swapped = false;
        } else {
            // Always start on A. Highlighting the previously named tone
            // would immediately give away the blind assignment.
            self.second = false;
            self.swapped = swap;
        }
        self.blind = !self.blind;
        self.length();
    }
    fn poll(&mut self) {
        if self.job.as_ref().is_some_and(|j| j.thread.is_finished()) {
            let job = self.job.take().unwrap();
            self.matching = false;
            self.exporting = false;
            self.status.clear();
            match job.thread.join().unwrap_or_else(|_| Err(BUSY.into())) {
                Ok(Done::Measured(l)) => {
                    self.levels = Some(l);
                    self.length();
                    self.phase = Phase::Ready;
                }
                Ok(Done::Outputs(items)) => {
                    let mut picker = Picker::new(items, &self.endpoint);
                    picker.remember = self.remember;
                    self.picker = Some(picker);
                }
                Ok(Done::Saved) => {
                    self.exports += 1;
                    self.status = format!("Сохранено рядом с композицией   ·   {}", self.file);
                }
                Err(e) if e == wav::CANCELLED => {
                    self.status = "Экспорт отменён. Существующие файлы сохранены".into()
                }
                Err(e) => self.fail(e),
            }
        }
        if let Some(player) = &self.player {
            let (phase, frame) = player.read();
            self.phase = phase;
            self.frame = (self.anchor + frame).min(self.duration);
            if !phase.busy() {
                self.player = None;
                if phase == Phase::Error {
                    self.fail("Проверьте устройство вывода Windows".into());
                }
            }
        }
    }
    pub(super) fn metric(&self, key: usize, master: u8) -> isize {
        match key {
            80 => self.open as isize,
            81 => self.matching as isize,
            82 => self.second as isize,
            83 => self.blind as isize,
            84 => self.anchor as isize,
            85 => self.phase as isize,
            86 => self.volume.into(),
            87 => self.confirm as isize,
            88 => self.exporting as isize,
            89 => self.error as isize,
            90 => self.exports as isize,
            91 => self.edited as isize,
            92 => (self.applied == Tone::Expressive) as isize,
            93 => master.into(),
            94 => self.duration as isize,
            95 => self.picker.as_ref().map_or(-1, |p| p.cursor as isize),
            96 => self.endpoint.is_some() as isize,
            97 => crate::runtime::selected_output().is_some() as isize,
            _ => -1,
        }
    }
}

fn schedule(hwnd: Handle, s: &mut Panel) {
    // SAFETY: owned window timer. It never supplies an audio timestamp.
    unsafe {
        if s.job.is_some() || s.player.as_ref().is_some_and(|p| p.needs_poll(s.phase)) {
            if SetTimer(hwnd, TIMER, 16, 0) == 0 {
                s.stop();
                if let Some(j) = s.job.take() {
                    j.stop();
                    let _ = j.thread.join();
                }
                s.matching = false;
                s.exporting = false;
                s.fail("Не удалось запустить таймер окна".into());
            }
        } else {
            KillTimer(hwnd, TIMER);
        }
    }
}
pub(super) fn tick(hwnd: Handle, app: &mut App) {
    let s = &mut app.sound;
    if s.open {
        s.poll();
        schedule(hwnd, s);
        invalidate(hwnd);
    }
}
pub(super) fn open(hwnd: Handle, app: &mut App) {
    if !source::available(app) || app.book.open || app.pressed.is_some() || app.calibration.active()
    {
        return;
    }
    app.layer.hide();
    app.hover = None;
    app.shifts = 0;
    let settings = app.desktop.snapshot();
    let s = &mut app.sound;
    s.game = app.game.active.clone();
    s.restore(app.player.volume());
    if let Err(e) = s.choose(&app.book.project, &app.bank) {
        s.fail(e);
    }
    match settings {
        Ok(snapshot) => s.settings_snapshot = snapshot,
        Err(error) => s.fail(error),
    }
    schedule(hwnd, s);
    invalidate(hwnd);
}
pub(super) fn pause(hwnd: Handle, app: &mut App) {
    if let Some(p) = &mut app.sound.player {
        p.pause_for_focus();
        schedule(hwnd, &mut app.sound);
    }
}
pub(super) fn closing(hwnd: Handle, app: &mut App) -> bool {
    if app.sound.exporting {
        command(hwnd, app, 27);
        return true;
    }
    app.sound.stop();
    if let Some(job) = app.sound.job.as_ref() {
        job.stop();
    }
    false
}
fn close(hwnd: Handle, app: &mut App) {
    let s = &mut app.sound;
    if let Some(job) = s.job.take() {
        job.stop();
    }
    s.stop();
    s.levels = None;
    s.picker = None;
    s.open = false;
    s.game = None;
    s.matching = false;
    schedule(hwnd, s);
    sync_layer(hwnd, app);
}

// The training chart and played score stay attached to the edited notes.
// Switching sound must not erase a review or silently accept a pending edit.
fn apply(app: &mut App) -> Result<(), String> {
    let s = &app.sound;
    let levels = s.levels.ok_or(AGAIN)?;
    let tone = s.tone();
    let i = usize::from(tone == Tone::Expressive);
    // Complete every fallible preparation before committing settings or
    // mutating the active score/player. A refused save retains both drafts.
    enum Prepared {
        Training {
            frames: u64,
            pending_frames: Option<u64>,
            gain: f32,
        },
        Ordinary {
            next: Box<Player>,
            chart: Chart,
            frames: u64,
        },
    }
    let prepared = if let Some(t) = &app.practice {
        let length = |song: &Song| {
            Preview::prepare_tone(song, &app.bank, 100, None, None, tone)
                .map(|p| p.status().duration)
                .map_err(|_| AGAIN)
        };
        let frames = length(&t.song)?;
        let pending_frames = app
            .pending
            .as_ref()
            .map(|_| length(app.book.project.song()))
            .transpose()?;
        let gain = if s.edited && app.pending.is_none() {
            levels.gains[i]
        } else {
            1.
        };
        Prepared::Training {
            frames,
            pending_frames,
            gain,
        }
    } else {
        let frames = levels.frames[i];
        let song = s.song(&app.book.project);
        let mut next = Player::new(
            song.clone().into_owned(),
            app.bank.clone(),
            app.ci,
            frames,
            None,
        )
        .map_err(|_| BUSY)?;
        next.rehearse = app.player.rehearse;
        next.set_sound(tone, levels.gains[i], 0, frames);
        Prepared::Ordinary {
            next: Box::new(next),
            chart: Chart::new(&song),
            frames,
        }
    };
    if s.remember {
        app.desktop.save_preview(
            crate::desktop_settings::Preview {
                endpoint: s.endpoint.clone(),
                volume: s.volume,
            },
            s.settings_snapshot.as_ref(),
        )?;
    }
    match prepared {
        Prepared::Training {
            frames,
            pending_frames,
            gain,
        } => {
            if let Some(frames) = pending_frames
                && let Some(take) = &mut app.pending
            {
                take.retone(tone, frames);
            }
            let t = app
                .practice
                .as_mut()
                .expect("prepared training remains owned by this thread");
            t.length = frames;
            app.player.set_sound(tone, gain, 0, frames);
            app.duration = scaled_frame(frames, t.session.speed());
        }
        Prepared::Ordinary {
            next,
            chart,
            frames,
        } => {
            app.chart = chart;
            app.player = *next;
            app.duration = frames;
            app.frame = 0;
            app.state = Phase::Ready;
            app.overlay = canvas::overlay::Storage::default();
        }
    }
    let s = &mut app.sound;
    crate::runtime::select_output(s.endpoint.clone());
    app.player.set_volume(s.volume);
    s.applied = tone;
    s.play_version = s.edited;
    if !s.edited {
        app.game.active = None;
    }
    Ok(())
}
fn key(hwnd: Handle, app: &mut App, key: usize) -> Result<(), String> {
    let s = &mut app.sound;
    if let Some(p) = &mut s.picker {
        match key {
            27 => s.picker = None,
            REMEMBER | 0x52 => p.remember = !p.remember,
            0x25 | 0x26 => p.cursor = p.cursor.saturating_sub(1),
            0x27 | 0x28 => p.cursor = (p.cursor + 1).min(p.rows.len() - 1),
            13 => {
                let (id, label) = &p.rows[p.cursor];
                s.endpoint = id.clone();
                s.remember = p.remember;
                s.status = if s.remember {
                    format!("Черновик · {label} · «Применить» сохранит выход и громкость")
                } else {
                    format!("Черновик · {label} · «Применить» для этого сеанса")
                };
                s.picker = None;
            }
            _ => {}
        }
        return Ok(());
    }
    if s.exporting {
        if key == 27
            && let Some(j) = &s.job
        {
            j.stop();
            s.status = "Отменяем экспорт…".into();
        }
        return Ok(());
    }
    if s.confirm {
        match key {
            27 => {
                s.confirm = false;
                s.status.clear();
            }
            13 => s.export(&app.book.project, &app.bank)?,
            _ => {}
        }
        return Ok(());
    }
    if key == 27 {
        close(hwnd, app);
        return Ok(());
    }
    if s.matching {
        return Ok(());
    }
    if s.levels.is_none() && key != 0x53 {
        return Ok(());
    }
    s.error = false;
    s.status.clear();
    match key {
        OUTPUT if !s.phase.busy() => {
            let ci = app.ci;
            s.start(move |_| {
                if ci {
                    return Ok(Done::Outputs(vec![
                        ("fixture-a".into(), "Наушники · USB".into()),
                        ("fixture-b".into(), "Мониторы · USB".into()),
                    ]));
                }
                pianino_output::wasapi::Wasapi::active_endpoints().map(Done::Outputs)
            })?;
            s.matching = true;
            s.status = "Ищем доступные выходы Windows…".into();
        }
        0x41 | 0x42 => {
            s.stop();
            s.second = key == 0x42;
            s.listen(&app.book.project, &app.bank, app.ci)?;
        }
        0x53 => {
            s.edited = !s.edited;
            s.choose(&app.book.project, &app.bank)?;
        }
        0x48 => s.flip(RandomState::new().hash_one(s.anchor) & 1 != 0),
        0x25 | 0x27 | 0x24 | 0x23 => {
            s.stop();
            let step = u64::from(RATE) * 5;
            let last = s.last_anchor();
            s.anchor = match key {
                0x25 => s.anchor.saturating_sub(step),
                0x27 => (s.anchor + step).min(last),
                0x24 => 0,
                _ => last.saturating_sub(step),
            };
            s.frame = s.anchor;
        }
        0x26 | 0x28 => {
            s.volume = if key == 0x26 {
                s.volume.saturating_add(5).min(100)
            } else {
                s.volume.saturating_sub(5)
            };
            if let Some(p) = &s.player {
                p.set_volume(s.volume);
            }
        }
        0x72 => {
            if let Some(p) = &mut s.player {
                p.action(1);
            }
        }
        0x73 => s.stop(),
        0x57 if !s.blind => {
            s.stop();
            s.target()?;
        }
        13 if !s.blind => {
            apply(app)?;
            close(hwnd, app);
            refresh(hwnd, app);
            caption(hwnd, app);
        }
        _ => {}
    }
    Ok(())
}
pub(super) fn command(hwnd: Handle, app: &mut App, k: usize) {
    if let Err(e) = key(hwnd, app, k) {
        app.sound.fail(e);
    }
    schedule(hwnd, &mut app.sound);
    invalidate(hwnd);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_output_is_kept_until_explicit_replacement() {
        let selected = Some("absent".to_owned());
        let p = Picker::new(vec![("other".into(), "USB".into())], &selected);
        assert_eq!(p.cursor, 2);
        assert_eq!(p.rows[p.cursor].0, selected);
        assert!(p.rows[0].0.is_none());
    }

    #[test]
    fn blind_shuffle_never_gives_away_the_previous_choice_or_tail() {
        for swap in [false, true] {
            for previous in [false, true] {
                let mut s = Panel::new("dusk.mid".into());
                s.second = previous;
                s.levels = Some(Levels {
                    gains: [1., 0.81],
                    frames: [100, 200],
                });
                s.flip(swap);
                assert!(s.blind && !s.second);
                assert_eq!(s.duration, 200);
                let a = s.tone();
                s.second = true;
                let b = s.tone();
                assert_ne!(a, b);
                s.flip(false);
                assert!(!s.blind);
                assert_eq!(s.tone(), b);
                assert_eq!(s.duration, if b == Tone::Classic { 100 } else { 200 });
            }
        }
    }
}
