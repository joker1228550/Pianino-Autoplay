//! A library queue is an independent listening session. The open Book, its
//! undo history, MIDI routing, playback cursor and input states stay in place.
#[cfg_attr(not(windows), path = "playlist/reader.rs")]
mod reader;
#[cfg(windows)]
use super::*;
use crate::{
    library::{Library, Song},
    queue::{Item, Queue, Repeat, Step, Store},
    runtime::{Phase, Player},
};
use pianino_neon::queue_work::{Lane, Task};
#[cfg(windows)]
use pianino_preview::RATE;
use pianino_preview::{Tone, bank::Bank, scaled_frame};
#[cfg(windows)]
use reader::Sources;
use reader::Track;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

pub(super) const TIMER: usize = 8;
const EMPTY: &str = "Очередь пуста. Выберите композиции в «Моей музыке».";
const MISSING: &str = "Нет доступных партий. Проверьте файлы, версии и черновики в «Моей музыке».";
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Back,
    Previous,
    Next,
    Play,
    Pause,
    Stop,
    Remove,
    Cycle,
    Shuffle,
    Slower,
    Faster,
    Row(usize),
}
use Action::*;
struct Active {
    player: Player,
    start: u64,
    speed: u8,
    frames: u64,
}
impl Active {
    fn read(&self) -> (Phase, u64) {
        let (state, elapsed) = self.player.read();
        let frame = self
            .start
            .saturating_add((elapsed.saturating_mul(u64::from(self.speed)) + 50) / 100);
        (state, frame.min(self.frames.saturating_sub(1)))
    }
}
pub struct Deck {
    pub queue: Queue,
    store: Result<Store, String>,
    pub open: bool,
    pub cursor: usize,
    pub focus: Action,
    pub phase: Phase,
    pub error: bool,
    pub message: String,
    pub times: Option<HashMap<u64, u64>>,
    pub total: u64,
    pub duration: u64,
    pub position: u64,
    pub playing_speed: u8,
    active: Option<Active>,
    loading: Option<Task<Option<Track>>>,
    info: Option<Task<HashMap<u64, u64>>>,
    play_lane: Lane<Option<Track>>,
    info_lane: Lane<HashMap<u64, u64>>,
    resume: Option<u64>,
    timer: bool,
    protected: bool,
    last_save: Instant,
}
impl Deck {
    pub(super) fn new(dir: Option<PathBuf>) -> Self {
        let (store, queue) = match dir
            .ok_or_else(|| "Папка очереди недоступна".to_owned())
            .and_then(Store::open)
        {
            Ok((s, q)) => (Ok(s), q),
            Err(e) => (Err(e), Queue::default()),
        };
        Self::with_store(queue, store)
    }
    pub(super) fn from_saved(queue: Queue, store: Store) -> Self {
        Self::with_store(queue, Ok(store))
    }
    fn with_store(queue: Queue, store: Result<Store, String>) -> Self {
        Self {
            store,
            queue,
            open: false,
            cursor: 0,
            focus: Row(0),
            phase: Phase::Ready,
            error: false,
            message: String::new(),
            times: None,
            total: 0,
            duration: 0,
            position: 0,
            playing_speed: 100,
            active: None,
            loading: None,
            info: None,
            play_lane: Lane::new("queue-play-reader"),
            info_lane: Lane::new("queue-duration-reader"),
            resume: None,
            timer: false,
            protected: false,
            last_save: Instant::now(),
        }
    }
    pub fn song<'a>(&self, lib: &'a Library, item: &Item) -> Option<&'a Song> {
        let songs = lib.songs();
        let i = songs.binary_search_by_key(&item.id, |s| s.id).ok()?;
        (songs[i].digest == item.digest).then_some(&songs[i])
    }
    pub fn selected(&self) -> Option<u64> {
        self.queue.items.get(self.cursor).map(|i| i.id)
    }
    pub fn speed(&self) -> u8 {
        self.queue.items.get(self.cursor).map_or(100, |i| i.speed)
    }
    pub fn measuring(&self) -> bool {
        self.info.is_some()
    }
    pub fn at(&self, id: u64) -> usize {
        self.queue
            .items
            .iter()
            .position(|v| v.id == id)
            .unwrap_or_default()
    }
    fn select(&mut self, index: usize) {
        self.cursor = index.min(self.queue.items.len().saturating_sub(1));
        self.focus = Row(self.cursor);
    }
    fn notice(&mut self, text: impl Into<String>, error: bool) {
        self.message = text.into();
        self.error = error;
    }
    fn save(&mut self, queue: Queue) -> Result<(), String> {
        self.store.as_mut().map_err(|e| e.clone())?.save(&queue)?;
        self.queue = queue;
        self.last_save = Instant::now();
        Ok(())
    }
    fn remember(&mut self) -> Result<(), String> {
        if self.queue.position != self.position {
            let mut q = self.queue.clone();
            q.position = self.position;
            self.save(q)?;
        }
        Ok(())
    }
    pub(super) fn add(&mut self, songs: &[&Song], next: bool) -> Result<usize, String> {
        let mut q = self.queue.clone();
        let n = q.add(songs, next)?;
        self.save(q)?;
        Ok(n)
    }
    #[cfg(windows)]
    fn watch(&mut self, hwnd: Handle) -> Result<(), String> {
        if !self.timer {
            // SAFETY: owned HWND, no callback or pointers.
            self.timer = unsafe { SetTimer(hwnd, TIMER, 45, 0) != 0 };
        }
        if self.timer {
            Ok(())
        } else {
            Err("Недоступен таймер очереди".into())
        }
    }
    #[cfg(windows)]
    fn idle(&mut self, hwnd: Handle) {
        if self.timer
            && self.info.is_none()
            && self.loading.is_none()
            && !self
                .active
                .as_ref()
                .is_some_and(|a| a.player.needs_poll(self.phase))
        {
            // SAFETY: only stop the timer belonging to this panel.
            unsafe {
                KillTimer(hwnd, TIMER);
            }
            self.timer = false;
        }
    }
    fn halt(&mut self) {
        self.loading = None;
        if let Some(mut a) = self.active.take() {
            self.position = a.read().1;
            a.player.action(2);
        }
        self.phase = Phase::Stopped;
    }
    fn fail(&mut self, reason: String) {
        self.halt();
        self.phase = Phase::Error;
        self.notice(reason, true);
    }
    fn start(
        &mut self,
        t: Track,
        bank: Arc<Bank>,
        ci: bool,
        tone: Tone,
        volume: u8,
    ) -> Result<(), String> {
        let first = if self.resume == Some(t.id) {
            self.position
        } else {
            0
        };
        let start =
            if first < t.frames && scaled_frame(first, t.speed) < scaled_frame(t.frames, t.speed) {
                first
            } else {
                0
            };
        let mut player = Player::new(t.song, bank, ci, t.frames, None)
            .map_err(|_| "Не удалось открыть проигрыватель очереди")?;
        player.set_sound(tone, 1., 0, t.frames);
        player.set_volume(volume);
        player.queue_start(t.speed, start)?;
        let mut q = self.queue.clone();
        q.current = Some(t.id);
        q.position = start;
        self.save(q)?;
        self.position = start;
        self.duration = t.length;
        self.playing_speed = t.speed;
        // The active identity is independent of the browsed row. Automatic
        // transitions and late preparation results must not move selection,
        // its visible page, or the user's focused keyboard control.
        self.phase = Phase::Opening;
        self.notice(
            if t.skipped > 0 {
                format!("Пропущено недоступных композиций  {}", t.skipped)
            } else {
                String::new()
            },
            false,
        );
        player.action(0);
        self.active = Some(Active {
            player,
            start,
            speed: t.speed,
            frames: t.frames,
        });
        Ok(())
    }
}
#[cfg(windows)]
pub(super) fn metric(app: &App, k: usize) -> isize {
    let Some(p) = &app.music else {
        return if k == 210 { 0 } else { -1 };
    };
    let d = &p.deck;
    match k {
        210 => d.open as isize,
        211 => d.queue.items.len() as isize,
        212 => d.queue.current.unwrap_or(0) as isize,
        213 => (d.position > 0) as isize,
        214 => d.selected().unwrap_or(0) as isize,
        215 => d.phase as isize,
        216 => d.queue.repeat as isize,
        217 => d.queue.shuffle as isize,
        218 => d.speed() as isize,
        219 => d.error as isize,
        220..=222 => d.queue.items.get(k - 220).map_or(0, |i| i.id as isize),
        223 => d.position as isize,
        224 => d.times.is_some() as isize,
        225 => d.times.as_ref().map_or(0, |t| t.len()) as isize,
        226 => (d.total * 1000 / u64::from(RATE)) as isize,
        227 => d.protected as isize,
        _ => -1,
    }
}
#[cfg(windows)]
fn measure(hwnd: Handle, app: &mut App) -> Result<(), String> {
    let p = app.music.as_mut().unwrap();
    p.deck.info = None;
    p.deck.times = None;
    p.deck.total = 0;
    if p.deck.queue.items.is_empty() {
        p.deck.times = Some(HashMap::new());
        return Ok(());
    }
    p.deck.watch(hwnd)?;
    let sources = Sources::new(p, app.bank.clone(), app.sound.applied);
    p.deck.info = Some(sources.lengths(&mut p.deck.info_lane)?);
    Ok(())
}
#[cfg(windows)]
pub(super) fn open(hwnd: Handle, app: &mut App) -> Result<(), String> {
    let d = &mut app.music.as_mut().unwrap().deck;
    let interrupted = d.store.as_ref().map_err(Clone::clone)?.interrupted_notice();
    d.open = true;
    d.select(d.queue.current.map_or(0, |id| d.at(id)));
    d.position = d.queue.position;
    d.playing_speed = d.speed();
    d.duration = 0;
    d.phase = Phase::Ready;
    d.notice(
        interrupted.unwrap_or(if d.position == 0 {
            ""
        } else {
            "Позиция восстановлена. Нажмите «Играть», чтобы продолжить."
        }),
        false,
    );
    if let Err(e) = measure(hwnd, app) {
        app.music.as_mut().unwrap().deck.notice(e, true)
    }
    Ok(())
}
#[cfg(windows)]
fn close(hwnd: Handle, app: &mut App) {
    let p = app.music.as_mut().unwrap();
    let d = &mut p.deck;
    d.halt();
    d.info = None;
    d.idle(hwnd);
    d.open = false;
    p.focus = music::Action::Queue;
    if let Err(err) = d.remember() {
        p.error = true;
        p.message = format!("Позиция не сохранена. {err}");
    }
}
#[cfg(windows)]
fn begin(hwnd: Handle, app: &mut App, step: Step) -> Result<(), String> {
    let p = app.music.as_ref().unwrap();
    if p.deck.queue.items.is_empty() {
        return Err(EMPTY.into());
    }
    if !p.deck.protected {
        // Keep the actual studio object and its undo history alive as well
        // as a durable, non-playing fallback for the user.
        versions::protect(app, crate::recovery::Reason::Switch)?;
        app.music.as_mut().unwrap().deck.protected = true;
    }
    let p = app.music.as_mut().unwrap();
    let d = &mut p.deck;
    let restart = step == Step::Play && d.active.is_some() && d.queue.current == d.selected();
    d.halt();
    if step == Step::Ended || restart {
        d.position = 0;
    }
    d.remember()?;
    let ids = d.queue.candidates(step, d.selected());
    if ids.is_empty() {
        d.phase = Phase::Finished;
        d.notice("Очередь завершена.", false);
        return Ok(());
    }
    d.watch(hwnd)?;
    d.resume = if step == Step::Play {
        d.queue.current.filter(|id| Some(*id) == d.selected())
    } else {
        None
    };
    d.phase = Phase::Opening;
    d.notice("Проверяем композицию…", false);
    let sources = Sources::new(p, app.bank.clone(), app.sound.applied);
    p.deck.loading = Some(sources.pick(ids, &mut p.deck.play_lane)?);
    Ok(())
}
#[cfg(windows)]
fn action(hwnd: Handle, app: &mut App, a: Action) -> Result<(), String> {
    let d = &mut app.music.as_mut().unwrap().deck;
    match a {
        Back => close(hwnd, app),
        Row(i) => d.select(i),
        Pause => {
            if let Some(active) = &mut d.active {
                active.player.action(1);
                d.watch(hwnd)?;
            }
        }
        Stop => {
            d.halt();
            d.position = 0;
            d.remember()?;
            d.notice("Остановлено. Позиция сброшена.", false);
        }
        Play | Next | Previous => {
            return begin(
                hwnd,
                app,
                match a {
                    Next => Step::Next,
                    Previous => Step::Previous,
                    _ => Step::Play,
                },
            );
        }
        Cycle | Shuffle | Slower | Faster | Remove => {
            if d.loading.is_some() {
                return Err("Дождитесь открытия или нажмите «Стоп».".into());
            }
            let selected = d.selected();
            let mut q = d.queue.clone();
            q.position = d.position;
            match a {
                Cycle => {
                    q.repeat = match q.repeat {
                        Repeat::Off => Repeat::One,
                        Repeat::One => Repeat::All,
                        Repeat::All => Repeat::Off,
                    }
                }
                Shuffle => {
                    if q.items.len() < 2 && !q.shuffle {
                        return Err("Для перемешивания добавьте ещё одну композицию.".into());
                    }
                    let seed = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos() as u64;
                    q.toggle_shuffle(seed);
                }
                Remove => q.remove(selected.ok_or(EMPTY)?),
                _ => {
                    let v = if a == Faster {
                        d.speed() + 5
                    } else {
                        d.speed() - 5
                    };
                    q.set_speed(selected.ok_or(EMPTY)?, v)?;
                }
            }
            let current = d.queue.current;
            d.save(q)?;
            if a == Remove && selected == current {
                d.halt();
                d.position = 0;
                d.duration = 0;
            }
            if a == Remove || a == Shuffle {
                let i = if a == Remove {
                    d.cursor
                } else {
                    selected.map_or(0, |id| d.at(id))
                };
                d.select(i);
            }
            let changed = matches!(a, Slower | Faster);
            let active = d.active.is_some() && selected == current;
            if changed && !active && selected == current {
                d.playing_speed = d.speed()
            }
            d.notice(
                if changed && active {
                    "Темп выбранной композиции изменится при следующем запуске."
                } else if a == Remove {
                    "Позиция убрана из очереди. Файл и запись в библиотеке сохранены."
                } else {
                    ""
                },
                false,
            );
            if changed || a == Remove {
                measure(hwnd, app)?;
            }
        }
    }
    Ok(())
}

/// The focused notification window can relay only the user's current Stop
/// command. It has no authority to start, resume or advance the queue.
#[cfg(windows)]
pub(super) fn stop_from_notifications(hwnd: Handle, app: &mut App) {
    let Some(panel) = app.music.as_ref() else {
        return;
    };
    if panel.deck.active.is_none() && panel.deck.loading.is_none() && !panel.deck.phase.busy() {
        return;
    }
    if let Err(reason) = action(hwnd, app, Action::Stop)
        && let Some(panel) = &mut app.music
    {
        panel.deck.notice(reason, true);
    }
    invalidate(hwnd);
}
#[cfg(windows)]
fn poll(hwnd: Handle, app: &mut App) -> Result<bool, String> {
    let d = &mut app.music.as_mut().unwrap().deck;
    let mut changed = false;
    if let Some(info) = Task::take(&mut d.info) {
        let times = info?;
        d.total = times.values().sum();
        if d.active.is_none() {
            d.duration = d
                .queue
                .current
                .and_then(|id| times.get(&id))
                .copied()
                .unwrap_or(0);
        }
        d.times = Some(times);
        changed = true;
    }
    if let Some(result) = Task::take(&mut d.loading) {
        let Some(track) = result? else {
            measure(hwnd, app)?;
            return Err(MISSING.into());
        };
        let refresh_times = track.skipped > 0
            || d.times
                .as_ref()
                .is_some_and(|ts| !ts.contains_key(&track.id));
        // The candidate was prepared in isolation. Only the current request
        // may acquire the output and publish its ID and position.
        let mut panel = app.music.take().unwrap();
        let started = panel.deck.start(
            track,
            app.bank.clone(),
            app.ci,
            app.sound.applied,
            app.player.volume(),
        );
        app.music = Some(panel);
        started?;
        if refresh_times {
            measure(hwnd, app)?;
        }
        return Ok(true);
    }
    let Some(active) = &d.active else {
        return Ok(changed);
    };
    let (phase, frame) = active.read();
    if phase == Phase::Error {
        return Err("Звук недоступен. Проверьте устройство вывода.".into());
    }
    if phase == Phase::Finished {
        if !app.focused {
            d.halt();
            d.position = 0;
            d.remember()?;
            d.notice("Переход остановлен при потере фокуса.", false);
            return Ok(true);
        }
        begin(hwnd, app, Step::Ended)?;
        return Ok(true);
    }
    let transitioned = phase != d.phase;
    changed |= transitioned || frame != d.position;
    d.position = frame;
    d.phase = phase;
    if (transitioned && phase == Phase::Paused) || d.last_save.elapsed().as_secs() >= 15 {
        d.remember()?;
    }
    Ok(changed)
}
#[cfg(windows)]
pub(super) fn tick(hwnd: Handle, app: &mut App) {
    if !app.music.as_ref().is_some_and(|p| p.deck.open) {
        return;
    }
    let result = poll(hwnd, app);
    let d = &mut app.music.as_mut().unwrap().deck;
    match result {
        Err(e) => {
            d.fail(e);
            invalidate(hwnd)
        }
        Ok(true) => invalidate(hwnd),
        Ok(false) => {}
    }
    d.idle(hwnd);
}
#[cfg(windows)]
fn key(d: &mut Deck, bindings: &sc::Bindings, wp: usize, lp: isize, n: usize) -> Option<Action> {
    // SAFETY: keyboard state belongs to the current input queue.
    let down = |k| unsafe { GetKeyState(k) < 0 };
    if down(18) || down(91) || down(92) || wp > 255 {
        return None;
    }
    let ctrl = down(17);
    let shift = down(16);
    let repeat = lp & (1 << 30) != 0;
    if !shift && !repeat {
        let code = wp as u16 | if ctrl { sc::CTRL } else { 0 };
        match bindings.resolve(sc::STUDIO, code) {
            Some(sc::START) => return Some(Play),
            Some(sc::PAUSE) => return Some(Pause),
            Some(sc::STOP) => return Some(Stop),
            _ => {}
        }
    }
    if ctrl || repeat && !matches!(wp, 0x26 | 0x28) {
        return None;
    }
    let i = d.cursor;
    Some(match wp {
        9 => {
            let order = [
                Cycle,
                Shuffle,
                Slower,
                Faster,
                Remove,
                Row(i),
                Back,
                Previous,
                Next,
                Stop,
                Pause,
                Play,
            ];
            let k = order.iter().position(|a| *a == d.focus).unwrap_or(0);
            d.focus = order[(k + if shift { order.len() - 1 } else { 1 }) % order.len()];
            return None;
        }
        13 | 32 if matches!(d.focus, Row(_)) => Play,
        13 | 32 => d.focus,
        27 => Back,
        0x24 => Row(0),
        0x23 => Row(usize::MAX),
        0x26 => Row(i.saturating_sub(1)),
        0x28 => Row(i + 1),
        0x21 => Row(i.saturating_sub(n)),
        0x22 => Row(i + n),
        _ => return None,
    })
}
#[cfg(windows)]
pub(super) fn route(
    hwnd: Handle,
    app: &mut App,
    l: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    let d = &mut app.music.as_mut().unwrap().deck;
    let command = match msg {
        0x100 => key(d, &app.keys, wp, lp, l.queue_count()),
        0x104 if wp == 0x79 && lp & (1 << 29) == 0 => key(d, &app.keys, wp, lp, l.queue_count()),
        0x102 | ime::CHARACTER => return true,
        0x201 => l.queue_hit(d, lp as i16 as i32, (lp >> 16) as i16 as i32),
        0x20a => Some(Row(if (wp >> 16) as i16 > 0 {
            d.cursor.saturating_sub(1)
        } else {
            d.cursor + 1
        })),
        0x200 | 0x202..=0x20e => return true,
        0x233 => {
            let _ = document::music_drop(wp);
            return true;
        }
        0x10 => {
            close(hwnd, app);
            return false;
        }
        0x08 | 0x05 | 0x218 if msg == 0x08 || msg == 0x05 && wp == 1 || msg == 0x218 && wp == 4 => {
            if d.loading.is_some() {
                d.halt();
                d.notice("Запуск отменён при потере фокуса.", false);
            }
            if let Some(a) = &mut d.active {
                a.player.pause_for_focus();
                if let Err(e) = d.watch(hwnd) {
                    d.fail(e)
                }
            }
            invalidate(hwnd);
            return false;
        }
        _ => return false,
    };
    if let Some(a) = command
        && let Err(e) = action(hwnd, app, a)
    {
        let d = &mut app.music.as_mut().unwrap().deck;
        if matches!(a, Play | Next | Previous | Stop | Pause) {
            d.fail(e)
        } else {
            d.notice(e, true)
        }
    }
    invalidate(hwnd);
    true
}

#[cfg(test)]
#[cfg_attr(not(windows), path = "playlist/tests.rs")]
mod tests;
