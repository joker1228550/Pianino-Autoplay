//! A library queue is an independent listening session. The open Book, its
//! undo history, MIDI routing, playback cursor and input states stay in place.
#[cfg_attr(not(windows), path = "playlist/ownership.rs")]
mod ownership;
#[cfg_attr(not(windows), path = "playlist/reader.rs")]
mod reader;
#[cfg(windows)]
use super::*;
use crate::{
    collection::View,
    library::{Library, Song},
    queue::{Item, Queue, Repeat, Step, Store},
    runtime::{Phase, Player},
};
#[cfg(windows)]
use ownership::Next as PendingRead;
use ownership::{Failure, FailureKind, Ownership};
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
use std::sync::atomic::{AtomicU64, Ordering};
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
    Insert,
    Append,
    Slower,
    Faster,
    Row(usize),
}
use Action::*;

impl Action {
    pub fn id(self) -> &'static str {
        match self {
            Back => "playlist.back",
            Previous => "playlist.previous",
            Next => "playlist.next",
            Play => "playlist.play",
            Pause => "playlist.pause",
            Stop => "playlist.stop",
            Remove => "playlist.remove",
            Cycle => "playlist.repeat",
            Shuffle => "playlist.shuffle",
            Insert => "playlist.insert",
            Append => "playlist.append",
            Slower => "playlist.slower",
            Faster => "playlist.faster",
            Row(_) => "playlist.row",
        }
    }
    pub fn label(self, deck: &Deck) -> &'static str {
        match self {
            Back => "К музыке",
            Previous => "Предыдущая",
            Next => "Далее",
            Play if matches!(deck.phase, Phase::Paused | Phase::Playing)
                && deck.queue.current == deck.selected() =>
            {
                "С начала"
            }
            Play => "Играть",
            Pause if deck.phase == Phase::Paused => "Продолжить",
            Pause => "Пауза",
            Stop => "Стоп",
            Remove => "Убрать из очереди",
            Cycle => match deck.queue.repeat {
                Repeat::Off => "Без повтора",
                Repeat::One => "Повтор одной",
                Repeat::All => "Повтор всех",
            },
            Shuffle if deck.queue.shuffle => "Вернуть порядок",
            Shuffle => "Перемешать",
            Insert => "Играть следующими",
            Append => "Добавить в конец",
            Slower => "−",
            Faster => "+",
            Row(_) => "Композиция",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SongIdentity {
    id: u64,
    digest: [u8; 32],
}
impl From<&Item> for SongIdentity {
    fn from(item: &Item) -> Self {
        Self {
            id: item.id,
            digest: item.digest,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AccessTarget {
    Button(Action),
    Song(SongIdentity),
}

/// A request identifies its visible queue visit and source, never a retained
/// row number. Browsing, automatic transitions and reorder are independent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    owner: u64,
    target: AccessTarget,
    selected: Option<SongIdentity>,
    current: Option<SongIdentity>,
    paused: Option<bool>,
    pause_generation: Option<u64>,
}
impl Access {
    pub fn id(self) -> String {
        match self.target {
            AccessTarget::Button(action) => action.id().into(),
            AccessTarget::Song(song) => format!("playlist.song.{}", song.id),
        }
    }
    pub fn is_row(self) -> bool {
        matches!(self.target, AccessTarget::Song(_))
    }
    pub fn button(self) -> Option<Action> {
        match self.target {
            AccessTarget::Button(action) => Some(action),
            AccessTarget::Song(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessError {
    Unavailable,
    Disabled,
    InvalidSelection,
    Unsupported,
}

fn next_owner() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

struct Active {
    generation: u64,
    player: Player,
    start: u64,
    speed: u8,
    frames: u64,
}

/// The L05 buttons refer to the library selection which opened this visit,
/// independently of the row currently browsed or played in the queue.
struct LibrarySelection {
    library: (PathBuf, Option<[u8; 32]>),
    selected: [u8; 32],
    visible: [u8; 32],
    songs: Vec<Song>,
}
impl LibrarySelection {
    fn capture(library: &Library, view: &View) -> Option<Self> {
        let visible = view.visible_digest(library)?;
        let songs: Vec<_> = view.marked_songs(library).into_iter().cloned().collect();
        if songs.is_empty() {
            return None;
        }
        let (path, revision) = library.view_stamp();
        Some(Self {
            library: (path.to_owned(), revision),
            selected: view.selected_digest(),
            visible,
            songs,
        })
    }
    fn matches_library(&self, library: &Library) -> bool {
        let (path, revision) = library.view_stamp();
        self.library.0 == path
            && self.library.1 == revision
            && self
                .songs
                .iter()
                .all(|song| library.live_song(song.id) == Some(song))
    }
    fn current(&self, library: &Library, view: &View) -> bool {
        self.matches_library(library)
            && view.snapshot_current(library)
            && view.selected_digest() == self.selected
            && view.visible_digest(library) == Some(self.visible)
    }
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
    owner: u64,
    visited: bool,
    hidden_selection: Option<SongIdentity>,
    library_selection: Option<LibrarySelection>,
    library_notice: Option<(Phase, String)>,
    viewport: Option<usize>,
    pause_generation: u64,
    pause_pending: Option<bool>,
    active: Option<Active>,
    loading: Option<Task<Option<Track>>>,
    info: Option<Task<HashMap<u64, u64>>>,
    play_lane: Lane<Option<Track>>,
    info_lane: Lane<HashMap<u64, u64>>,
    ownership: Ownership,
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
    /// A read-only legacy refresh cannot replace an owned listening session.
    /// An explicitly committed queue replacement cancels the old work without
    /// writing its old cursor over the newly saved queue. Carry the timer's
    /// ownership into the new Deck until the window caller releases it.
    fn adopt_saved(&mut self, queue: Queue, store: Store, replace: bool) -> bool {
        if self.closing() || !replace && (self.visited || self.busy()) {
            return false;
        }
        self.halt();
        self.info = None;
        let timer = self.timer;
        let mut next = Self::from_saved(queue, store);
        // The durable replacement retires its view, never its still-running
        // readers or output. Keep the same serial lanes and late-fault owner.
        std::mem::swap(&mut next.play_lane, &mut self.play_lane);
        std::mem::swap(&mut next.info_lane, &mut self.info_lane);
        std::mem::swap(&mut next.ownership, &mut self.ownership);
        let _ = next.ownership.advance();
        *self = next;
        self.timer = timer;
        true
    }
    #[cfg(windows)]
    pub(super) fn reload_saved(&mut self, hwnd: Handle, queue: Queue, store: Store, replace: bool) {
        if self.adopt_saved(queue, store, replace) {
            self.idle(hwnd);
        }
    }
    fn with_store(queue: Queue, store: Result<Store, String>) -> Self {
        let position = queue.position;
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
            position,
            playing_speed: 100,
            owner: next_owner(),
            visited: false,
            hidden_selection: None,
            library_selection: None,
            library_notice: None,
            viewport: None,
            pause_generation: 0,
            pause_pending: None,
            active: None,
            loading: None,
            info: None,
            play_lane: Lane::new("queue-play-reader"),
            info_lane: Lane::new("queue-duration-reader"),
            ownership: Ownership::default(),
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
    pub fn library_selection_count(&self) -> usize {
        self.library_selection
            .as_ref()
            .map_or(0, |selection| selection.songs.len())
    }
    pub fn enabled_in_library(&self, library: &Library, action: Action) -> bool {
        self.enabled(action)
            && (!matches!(action, Insert | Append)
                || self
                    .library_selection
                    .as_ref()
                    .is_some_and(|selection| selection.matches_library(library)))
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
        self.viewport = None;
    }
    pub fn first(&self, visible: usize) -> usize {
        let visible = visible.max(1);
        self.viewport.map_or_else(
            || {
                (self.cursor / visible * visible)
                    .min(self.queue.items.len().saturating_sub(visible))
            },
            |first| first.min(self.queue.items.len().saturating_sub(visible)),
        )
    }
    pub fn scroll(&self, visible: usize) -> crate::accessibility::Scroll {
        crate::accessibility::Scroll::new(self.first(visible), visible, self.queue.items.len())
    }
    pub fn scroll_to(&mut self, first: usize, visible: usize) {
        self.viewport = Some(first.min(self.queue.items.len().saturating_sub(visible.max(1))));
    }
    fn select_visible(&mut self, index: usize, visible: usize) {
        let viewport = self.scroll(visible);
        self.select(index);
        self.scroll_to(viewport.reveal(self.cursor), visible);
    }
    pub fn accessibility_owner(&self) -> u64 {
        self.owner
    }
    fn enter(&mut self) {
        self.owner = next_owner();
        self.open = true;
        if !self.visited {
            self.select(self.queue.current.map_or(0, |id| self.at(id)));
            self.position = self.queue.position;
            self.playing_speed = self.speed();
            self.visited = true;
        } else if let Some(index) = self.hidden_selection.and_then(|selected| {
            self.queue
                .items
                .iter()
                .position(|item| SongIdentity::from(item) == selected)
        }) {
            self.cursor = index;
            if matches!(self.focus, Row(_)) {
                self.focus = Row(index);
            }
        } else {
            self.cursor = self.cursor.min(self.queue.items.len().saturating_sub(1));
            if matches!(self.focus, Row(_)) {
                self.focus = Row(self.cursor);
            }
        }
        if self.queue.items.is_empty() {
            self.focus = Back;
        }
    }
    /// Leaving L05 retires the visit, not the independent listening session.
    /// The library keeps this Deck and its timer until its own window closes.
    fn leave(&mut self) -> Result<(), String> {
        self.hidden_selection = self.selected_source();
        self.open = false;
        if let Some(active) = &self.active {
            let (phase, position) = active.read();
            self.position = position;
            self.observed_phase(phase);
        }
        self.remember()
    }
    fn selected_source(&self) -> Option<SongIdentity> {
        self.queue.items.get(self.cursor).map(SongIdentity::from)
    }
    fn current_source(&self) -> Option<SongIdentity> {
        let id = self.queue.current?;
        self.queue
            .items
            .iter()
            .find(|item| item.id == id)
            .map(SongIdentity::from)
    }
    pub fn access(&self, action: Action) -> Option<Access> {
        if !self.open {
            return None;
        }
        let target = if let Row(index) = action {
            AccessTarget::Song(self.queue.items.get(index)?.into())
        } else {
            AccessTarget::Button(action)
        };
        Some(Access {
            owner: self.owner,
            target,
            selected: matches!(action, Play | Remove | Slower | Faster)
                .then(|| self.selected_source())
                .flatten(),
            current: matches!(action, Play | Pause | Next | Previous | Insert)
                .then(|| self.current_source())
                .flatten(),
            paused: (action == Pause).then_some(self.phase == Phase::Paused),
            pause_generation: (action == Pause).then_some(self.pause_generation),
        })
    }
    pub fn resolve(&self, request: &Access) -> Result<Action, AccessError> {
        if !self.open || self.owner != request.owner {
            return Err(AccessError::Unavailable);
        }
        match request.target {
            AccessTarget::Song(source) => self
                .queue
                .items
                .iter()
                .position(|item| SongIdentity::from(item) == source)
                .map(Row)
                .ok_or(AccessError::Unavailable),
            AccessTarget::Button(action) => {
                if matches!(action, Play | Remove | Slower | Faster)
                    && request.selected != self.selected_source()
                    || matches!(action, Play | Pause | Next | Previous | Insert)
                        && request.current != self.current_source()
                    || action == Pause && request.paused != Some(self.phase == Phase::Paused)
                    || action == Pause && request.pause_generation != Some(self.pause_generation)
                {
                    return Err(AccessError::Unavailable);
                }
                Ok(action)
            }
        }
    }
    pub fn enabled(&self, action: Action) -> bool {
        if self.closing() {
            return false;
        }
        match action {
            Back => true,
            Row(_) | Play | Next | Previous => !self.queue.items.is_empty(),
            Pause => {
                self.pause_pending.is_none()
                    && matches!(self.phase, Phase::Playing | Phase::Paused)
                    && self
                        .active
                        .as_ref()
                        .is_some_and(|active| active.player.read().0 == self.phase)
            }
            Stop => {
                self.outputs_owned()
                    || self.pending_play()
                    || self.play_lane.busy()
                    || self.position > 0
            }
            Cycle => !self.pending_play(),
            Shuffle => !self.pending_play() && (self.queue.shuffle || self.queue.items.len() > 1),
            Insert | Append => !self.pending_play() && self.library_selection.is_some(),
            Remove => !self.pending_play() && self.selected().is_some(),
            Slower => !self.pending_play() && self.selected().is_some() && self.speed() > 50,
            Faster => !self.pending_play() && self.selected().is_some() && self.speed() < 150,
        }
    }
    pub fn select_accessible(
        &mut self,
        request: &Access,
        mode: u8,
        visible: usize,
    ) -> Result<(), AccessError> {
        let Row(index) = self.resolve(request)? else {
            return Err(AccessError::Unsupported);
        };
        if mode > 2 {
            return Err(AccessError::Unsupported);
        }
        if mode == 2 || mode == 1 && self.cursor != index {
            return Err(AccessError::InvalidSelection);
        }
        self.select_visible(index, visible);
        Ok(())
    }
    pub fn state_label(&self) -> &'static str {
        match self.phase {
            Phase::Paused => "Пауза",
            Phase::Playing => "Звучит",
            Phase::Opening => "Открытие",
            Phase::Stopping => "Завершение",
            Phase::Finished => "Завершено",
            Phase::Error => "Ошибка",
            Phase::Stopped => "Остановлено",
            _ if self.position > 0 => "Сохранено",
            _ => "Готово",
        }
    }
    fn claim_library_notice(&mut self) -> String {
        let notice = format!(
            "Очередь: {}. Управление прослушиванием — в «Очереди».",
            self.state_label()
        );
        self.library_notice = Some((self.phase, notice.clone()));
        notice
    }
    /// Only update the status line which this listening session supplied.
    /// A library edit, confirmation or error immediately takes precedence.
    /// Steady playback does not allocate another status string every tick.
    fn follow_library_notice(&mut self, current: &str, error: bool) -> Option<String> {
        let (phase, previous) = self.library_notice.as_ref()?;
        if error || previous != current {
            self.library_notice = None;
            return None;
        }
        if self.open || *phase == self.phase {
            return None;
        }
        Some(self.claim_library_notice())
    }
    pub fn duration_known(&self) -> bool {
        self.duration > 0
            || self.queue.current.is_some_and(|id| {
                self.times
                    .as_ref()
                    .is_some_and(|times| times.contains_key(&id))
            })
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
    fn add_library_selection(
        &mut self,
        library: &Library,
        view: &View,
        next: bool,
        visible: usize,
    ) -> Result<usize, String> {
        let action = if next { Insert } else { Append };
        if !self.enabled(action) {
            return Err("Выберите композиции в библиотеке; дождитесь открытия очереди.".into());
        }
        let selection = self.library_selection.as_ref().ok_or(EMPTY)?;
        if !selection.current(library, view) {
            return Err(
                "Выбор или библиотека изменились. Вернитесь к музыке и откройте очередь заново."
                    .into(),
            );
        }
        library.verify_current()?;
        let mut queue = self.queue.clone();
        let count = queue.add(&selection.songs.iter().collect::<Vec<_>>(), next)?;
        if count == 0 {
            return Ok(0);
        }
        queue.position = self.position;
        let selected = self.selected_source();
        let first = self
            .queue
            .items
            .get(self.first(visible))
            .map(SongIdentity::from);
        self.save(queue)?;
        if let Some(index) = selected.and_then(|selected| {
            self.queue
                .items
                .iter()
                .position(|item| SongIdentity::from(item) == selected)
        }) {
            self.cursor = index;
            if matches!(self.focus, Row(_)) {
                self.focus = Row(index);
            }
        }
        if let Some(index) = first.and_then(|first| {
            self.queue
                .items
                .iter()
                .position(|item| SongIdentity::from(item) == first)
        }) {
            self.scroll_to(index, visible);
        }
        Ok(count)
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
            && !self.pending_play()
            && self.ownership.retired.is_none()
            && !self.play_lane.busy()
            && !self.info_lane.busy()
            && (!self.closing() || self.stopped_owners())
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
        self.ownership.loading_generation = None;
        self.ownership.next = None;
        self.ownership.ready = None;
        self.pause_pending = None;
        self.pause_generation = self.pause_generation.wrapping_add(1);
        if let Some(a) = self.active.take() {
            self.position = a.read().1;
            self.ownership.retire(a.generation, a.player);
        }
        self.phase = Phase::Stopped;
    }
    // Player acknowledges a toggle asynchronously. Retire the old request
    // immediately and disable another toggle until its actual phase arrives;
    // never publish a guessed Paused/Playing state to the canvas or UIA.
    fn request_pause(&mut self) -> bool {
        if !self.enabled(Pause) {
            return false;
        }
        let active = self.active.as_mut().expect("enabled queue pause");
        self.pause_pending = Some(self.phase != Phase::Paused);
        self.pause_generation = self.pause_generation.wrapping_add(1);
        active.player.action(1);
        true
    }
    fn pause_for_focus(&mut self) -> bool {
        let Some(active) = &mut self.active else {
            return false;
        };
        self.pause_generation = self.pause_generation.wrapping_add(1);
        self.pause_pending = matches!(
            active.player.read().0,
            Phase::Opening | Phase::Playing | Phase::Paused
        )
        .then_some(true);
        active.player.pause_for_focus();
        true
    }
    fn observed_phase(&mut self, phase: Phase) {
        if self.pause_pending.is_some_and(|paused| {
            let desired = if paused {
                Phase::Paused
            } else {
                Phase::Playing
            };
            phase == desired
                && (!paused
                    || self
                        .active
                        .as_ref()
                        .is_some_and(|active| !active.player.needs_poll(Phase::Paused)))
        }) || !matches!(phase, Phase::Opening | Phase::Playing | Phase::Paused)
        {
            self.pause_pending = None;
        }
        self.phase = phase;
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
        if self.closing() || self.outputs_owned() {
            return Err("Дождитесь завершения предыдущего прослушивания.".into());
        }
        if !Arc::ptr_eq(&t.bank, &bank) || t.tone != tone {
            return Err(
                "Звучание изменилось после подготовки очереди. Выберите композицию ещё раз.".into(),
            );
        }
        if !self
            .queue
            .items
            .iter()
            .any(|item| item.id == t.id && item.digest == t.digest && item.speed == t.speed)
        {
            return Err("Подготовленная запись очереди изменилась. Выберите её ещё раз.".into());
        }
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
        let mut player = Player::new(t.song, bank, ci, t.frames, None).map_err(|_| {
            let message = "Не удалось открыть проигрыватель очереди".to_owned();
            self.ownership.failures.push(Failure {
                generation: self.ownership.generation,
                kind: FailureKind::Output,
                message: message.clone(),
            });
            message
        })?;
        player.set_sound(tone, 1., 0, t.frames);
        player.set_volume(volume);
        if let Err(message) = player.queue_start(t.speed, start) {
            let message = message.to_owned();
            self.ownership.retire(self.ownership.generation, player);
            self.ownership.failures.push(Failure {
                generation: self.ownership.generation,
                kind: FailureKind::Preparation,
                message: message.clone(),
            });
            return Err(message);
        }
        let mut q = self.queue.clone();
        q.current = Some(t.id);
        q.position = start;
        if let Err(message) = self.save(q) {
            self.ownership.retire(self.ownership.generation, player);
            self.ownership.failures.push(Failure {
                generation: self.ownership.generation,
                kind: FailureKind::Publication,
                message: message.clone(),
            });
            return Err(message);
        }
        self.position = start;
        self.duration = t.length;
        self.playing_speed = t.speed;
        self.pause_pending = None;
        self.pause_generation = self.pause_generation.wrapping_add(1);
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
        self.ownership.starts = self.ownership.starts.saturating_add(1);
        self.active = Some(Active {
            generation: self.ownership.generation,
            player,
            start,
            speed: t.speed,
            frames: t.frames,
        });
        Ok(())
    }
}

#[cfg(windows)]
pub(super) fn accessibility_visible(app: &App) -> bool {
    app.data.is_none()
        && app.catalog.is_none()
        && app.music.as_ref().is_some_and(|panel| {
            panel.deck.open
                && !panel.accessibility_writing()
                && panel.legacy.is_none()
                && panel.art.editor.is_none()
                && panel.resume.is_none()
                && panel.audit.is_none()
                && panel.transfer.is_none()
                && panel.picker.is_none()
                && panel.card.is_none()
        })
}

#[cfg(windows)]
fn accessibility_owner(hwnd: Handle, app: &App, owner: u64) -> Result<(), AccessError> {
    if !accessibility_visible(app)
        || app_layout(hwnd, app).workspace_drawer_open(app)
        || app
            .music
            .as_ref()
            .is_none_or(|p| p.deck.accessibility_owner() != owner)
    {
        return Err(AccessError::Unavailable);
    }
    if app.loading.active() {
        return Err(AccessError::Disabled);
    }
    Ok(())
}

#[cfg(windows)]
fn accessibility_resolve(hwnd: Handle, app: &App, request: &Access) -> Result<Action, AccessError> {
    accessibility_owner(hwnd, app, request.owner)?;
    let panel = app.music.as_ref().ok_or(AccessError::Unavailable)?;
    let deck = &panel.deck;
    let action = deck.resolve(request)?;
    if matches!(action, Insert | Append)
        && !deck
            .library_selection
            .as_ref()
            .is_some_and(|selection| selection.current(&panel.lib, &panel.view))
    {
        return Err(AccessError::Unavailable);
    }
    if !deck.enabled_in_library(&panel.lib, action) {
        return Err(AccessError::Disabled);
    }
    Ok(action)
}

#[cfg(windows)]
pub(super) fn accessibility_invoke(
    hwnd: Handle,
    app: &mut App,
    request: &Access,
) -> Result<(), AccessError> {
    let mut command = accessibility_resolve(hwnd, app, request)?;
    if let Row(index) = command {
        let visible = app_layout(hwnd, app).queue_count();
        app.music
            .as_mut()
            .unwrap()
            .deck
            .select_visible(index, visible);
        command = Play;
    }
    app.workspace.focus = None;
    app.focus = None;
    dispatch(hwnd, app, command);
    Ok(())
}

#[cfg(windows)]
pub(super) fn accessibility_select(
    hwnd: Handle,
    app: &mut App,
    request: &Access,
    mode: u8,
) -> Result<(), AccessError> {
    accessibility_resolve(hwnd, app, request)?;
    let visible = app_layout(hwnd, app).queue_count();
    app.music
        .as_mut()
        .unwrap()
        .deck
        .select_accessible(request, mode, visible)?;
    app.workspace.focus = None;
    app.focus = None;
    Ok(())
}

#[cfg(windows)]
pub(super) fn accessibility_focus(
    hwnd: Handle,
    app: &mut App,
    request: &Access,
) -> Result<(), AccessError> {
    let action = accessibility_resolve(hwnd, app, request)?;
    if matches!(action, Row(_)) {
        return accessibility_select(hwnd, app, request, 0);
    }
    app.music.as_mut().unwrap().deck.focus = action;
    app.workspace.focus = None;
    app.focus = None;
    Ok(())
}

#[cfg(windows)]
pub(super) fn accessibility_scroll(
    hwnd: Handle,
    app: &App,
    owner: u64,
) -> Result<crate::accessibility::Scroll, AccessError> {
    accessibility_owner(hwnd, app, owner)?;
    Ok(app
        .music
        .as_ref()
        .unwrap()
        .deck
        .scroll(app_layout(hwnd, app).queue_count()))
}

#[cfg(windows)]
pub(super) fn accessibility_scroll_to(
    hwnd: Handle,
    app: &mut App,
    owner: u64,
    first: usize,
) -> Result<(), AccessError> {
    accessibility_owner(hwnd, app, owner)?;
    let visible = app_layout(hwnd, app).queue_count();
    app.music.as_mut().unwrap().deck.scroll_to(first, visible);
    Ok(())
}

#[cfg(windows)]
pub(super) fn accessibility_reveal(
    hwnd: Handle,
    app: &mut App,
    request: &Access,
) -> Result<(), AccessError> {
    let Row(index) = accessibility_resolve(hwnd, app, request)? else {
        return Err(AccessError::Unsupported);
    };
    let visible = app_layout(hwnd, app).queue_count();
    let deck = &mut app.music.as_mut().unwrap().deck;
    let viewport = deck.scroll(visible);
    deck.scroll_to(viewport.reveal(index), visible);
    Ok(())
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
        228 => d.busy() as isize,
        229 => (d.ownership.retired.is_some() || d.closing()) as isize,
        _ => -1,
    }
}
#[cfg(windows)]
fn measure(hwnd: Handle, app: &mut App) -> Result<(), String> {
    let p = app.music.as_mut().unwrap();
    if p.deck.closing() {
        return Ok(());
    }
    p.deck.info = None;
    p.deck.times = None;
    p.deck.total = 0;
    if p.deck.queue.items.is_empty() {
        p.deck.times = Some(HashMap::new());
        return Ok(());
    }
    p.deck.watch(hwnd)?;
    let sources = Sources::new(p, app.bank.clone(), app.sound.applied).tracked(
        p.deck.ownership.generation,
        p.deck.ownership.reader_failures.clone(),
    );
    p.deck.info = Some(sources.lengths(&mut p.deck.info_lane)?);
    Ok(())
}
#[cfg(windows)]
pub(super) fn open(hwnd: Handle, app: &mut App) -> Result<(), String> {
    let panel = app.music.as_mut().unwrap();
    let selection = LibrarySelection::capture(&panel.lib, &panel.view);
    let d = &mut panel.deck;
    if d.closing() {
        return Err("Дождитесь завершения закрытия библиотеки.".into());
    }
    let interrupted = d.store.as_ref().map_err(Clone::clone)?.interrupted_notice();
    let first_visit = !d.visited;
    d.enter();
    d.library_selection = selection;
    if first_visit {
        d.notice(
            interrupted.unwrap_or(if d.position == 0 {
                ""
            } else {
                "Позиция текущей композиции сохранена. «Играть» запускает выбранную."
            }),
            false,
        );
    }
    app.workspace.focus = None;
    app.focus = None;
    if let Err(e) = measure(hwnd, app) {
        app.music.as_mut().unwrap().deck.notice(e, true)
    }
    Ok(())
}
/// L02 explicitly asks to listen or remove this exact library ID. Keep all
/// source, persistent queue and transport behavior in the existing actions.
#[cfg(windows)]
pub(super) fn from_library(
    hwnd: Handle,
    app: &mut App,
    id: u64,
    listen: bool,
) -> Result<(), String> {
    let p = app.music.as_mut().ok_or(EMPTY)?;
    let song = p.lib.live_song(id).ok_or(MISSING)?.clone();
    p.lib.verify_current()?;
    if listen {
        p.deck.add(&[&song], false)?;
    }
    let index = p
        .deck
        .queue
        .items
        .iter()
        .position(|item| item.id == id && (!listen || item.digest == song.digest))
        .ok_or(MISSING)?;
    open(hwnd, app)?;
    let visible = app_layout(hwnd, app).queue_count();
    let deck = &mut app.music.as_mut().unwrap().deck;
    deck.select_visible(index, visible);
    let command = if listen { Play } else { Remove };
    deck.focus = command;
    dispatch(hwnd, app, command);
    Ok(())
}
#[cfg(windows)]
fn close(hwnd: Handle, app: &mut App) {
    let p = app.music.as_mut().unwrap();
    let d = &mut p.deck;
    let saved = d.leave();
    d.idle(hwnd);
    p.focus = music::Action::Queue;
    if let Err(err) = saved {
        p.error = true;
        p.message = format!("Позиция не сохранена. {err}");
    } else if d.active.is_some() || d.loading.is_some() {
        p.error = false;
        p.message = d.claim_library_notice();
    } else if let Some(notice) = d.follow_library_notice(&p.message, p.error) {
        p.message = notice;
    }
}

#[cfg(windows)]
fn refresh_library_notice(hwnd: Handle, app: &mut App) {
    if let Some(panel) = &mut app.music
        && let Some(notice) = panel
            .deck
            .follow_library_notice(&panel.message, panel.error)
    {
        panel.message = notice;
        invalidate(hwnd);
    }
}
/// Leaving the owning library ends its listening session and releases the
/// timer even when L05 is hidden. The exact cursor is saved before Deck drops.
#[cfg(windows)]
pub(super) fn shutdown_library(hwnd: Handle, app: &mut App) -> bool {
    let Some(panel) = &mut app.music else {
        return true;
    };
    let deck = &mut panel.deck;
    deck.request_shutdown();
    let saved = deck.remember();
    deck.reap(false);
    let ready = deck.stopped_owners();
    if !ready {
        let _ = deck.watch(hwnd);
    }
    deck.idle(hwnd);
    if let Err(reason) = saved {
        app.hud_error = Some(format!("Позиция очереди не сохранена. {reason}"));
    }
    report_faults(app);
    ready
}

#[cfg(windows)]
pub(super) fn busy(app: &App) -> bool {
    app.music.as_ref().is_some_and(|panel| panel.deck.busy())
}

#[cfg(windows)]
pub(super) fn request_library_close(hwnd: Handle, app: &mut App) -> bool {
    if let Some(panel) = &mut app.music {
        panel.deck.ownership.library_close = true;
    }
    shutdown_library(hwnd, app)
}

#[cfg(windows)]
pub(super) fn shutdown_window(hwnd: Handle, app: &mut App) {
    if let Some(panel) = &mut app.music {
        panel.deck.ownership.library_close = false;
        panel.deck.ownership.performance_after_close = None;
    }
    shutdown_library(hwnd, app);
}

#[cfg(windows)]
pub(super) fn cancel_for_window_close(hwnd: Handle, app: &mut App) {
    if let Some(panel) = &mut app.music {
        let deck = &mut panel.deck;
        deck.halt();
        deck.ownership.performance_after_close = None;
        if let Err(message) = deck.watch(hwnd).and_then(|()| deck.remember()) {
            deck.notice(message, true);
        }
    }
}

#[cfg(windows)]
pub(super) fn defer_performance_close(
    app: &mut App,
    identity: (u64, [u8; 32]),
    mode: workspace::Mode,
) -> bool {
    if let Some(panel) = &mut app.music
        && panel.deck.closing()
    {
        panel.deck.ownership.performance_after_close =
            Some(ownership::Performance { identity, mode });
        true
    } else {
        false
    }
}

#[cfg(windows)]
fn report_faults(app: &mut App) {
    use crate::diagnostics::faults::{Fault, Operation, Reason};
    let Some(panel) = &mut app.music else { return };
    for failure in std::mem::take(&mut panel.deck.ownership.failures) {
        let (operation, reason) = match failure.kind {
            FailureKind::Read => (Operation::QueuePreparation, Reason::ReadOrDecode),
            FailureKind::Preparation => (Operation::QueuePreparation, Reason::Preparation),
            FailureKind::Verification => (Operation::QueuePreparation, Reason::SourceVerification),
            FailureKind::Publication => (Operation::QueuePreparation, Reason::Publication),
            FailureKind::ReaderPanic => (Operation::QueuePreparation, Reason::WorkerPanic),
            FailureKind::Output => (Operation::QueueAudition, Reason::OutputStream),
            FailureKind::OutputPanic => (Operation::QueueAudition, Reason::WorkerPanic),
        };
        if let Some(logger) = &mut app.diagnostic {
            logger.record_failure(Fault { operation, reason });
        }
    }
}

#[cfg(windows)]
pub(super) fn drain_on_shutdown(app: &mut App) {
    if let Some(panel) = &mut app.music {
        panel.deck.drain();
    }
    report_faults(app);
}
#[cfg(windows)]
fn begin(hwnd: Handle, app: &mut App, step: Step) -> Result<(), String> {
    let p = app.music.as_ref().unwrap();
    if p.deck.closing() {
        return Err("Дождитесь завершения закрытия библиотеки.".into());
    }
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
    let generation = d.ownership.advance()?;
    let sources = Sources::new(p, app.bank.clone(), app.sound.applied)
        .tracked(generation, p.deck.ownership.reader_failures.clone());
    p.deck.ownership.next = Some(PendingRead {
        generation,
        automatic: step == Step::Ended,
        sources,
        ids,
    });
    p.deck.prepare_next()?;
    Ok(())
}
#[cfg(windows)]
fn action(hwnd: Handle, app: &mut App, a: Action) -> Result<(), String> {
    let visible = app_layout(hwnd, app).queue_count();
    if matches!(a, Insert | Append) {
        let panel = app.music.as_mut().unwrap();
        let count =
            panel
                .deck
                .add_library_selection(&panel.lib, &panel.view, a == Insert, visible)?;
        panel.deck.notice(
            if count == 0 {
                "Выбранные композиции уже в очереди. Повторные записи не добавлены.".into()
            } else if a == Insert {
                format!("Следующими поставлено: {count}. Текущее прослушивание сохранено; новый запуск не выполнялся.")
            } else {
                format!("В конец добавлено: {count}. Текущее прослушивание сохранено; новый запуск не выполнялся.")
            },
            false,
        );
        if count > 0 {
            measure(hwnd, app)?;
        }
        return Ok(());
    }
    let d = &mut app.music.as_mut().unwrap().deck;
    match a {
        Back => close(hwnd, app),
        Row(i) => d.select_visible(i, visible),
        Pause => {
            if d.request_pause() {
                d.watch(hwnd)?;
            }
        }
        Stop => {
            d.halt();
            d.watch(hwnd)?;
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
        Insert | Append => unreachable!("library selection handled above"),
        Cycle | Shuffle | Slower | Faster | Remove => {
            if d.pending_play() {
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

#[cfg(windows)]
fn dispatch(hwnd: Handle, app: &mut App, action_requested: Action) {
    if !app
        .music
        .as_ref()
        .is_some_and(|panel| panel.deck.enabled_in_library(&panel.lib, action_requested))
    {
        return;
    }
    if let Err(reason) = action(hwnd, app, action_requested) {
        let deck = &mut app.music.as_mut().unwrap().deck;
        if matches!(action_requested, Play | Next | Previous | Stop | Pause) {
            deck.fail(reason);
        } else {
            deck.notice(reason, true);
        }
    }
    refresh_library_notice(hwnd, app);
    invalidate(hwnd);
}

/// The focused notification window can relay only the user's current Stop
/// command. It has no authority to start, resume or advance the queue.
#[cfg(windows)]
pub(super) fn stop_from_notifications(hwnd: Handle, app: &mut App) {
    let Some(panel) = app.music.as_ref() else {
        return;
    };
    if !panel.deck.enabled(Stop) {
        return;
    }
    if let Err(reason) = action(hwnd, app, Action::Stop)
        && let Some(panel) = &mut app.music
    {
        panel.deck.notice(reason, true);
    }
    refresh_library_notice(hwnd, app);
    invalidate(hwnd);
}
#[cfg(windows)]
fn poll(hwnd: Handle, app: &mut App) -> Result<bool, String> {
    let d = &mut app.music.as_mut().unwrap().deck;
    d.reap(false);
    if d.closing() {
        return Ok(false);
    }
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
        let generation = d.ownership.loading_generation.take();
        if generation != Some(d.ownership.generation) {
            return Ok(changed);
        }
        let Some(track) = result? else {
            measure(hwnd, app)?;
            return Err(MISSING.into());
        };
        // Completion has no authority to start audio. The post-message
        // boundary first observes this message's Stop/focus/close intent.
        d.ownership.ready = Some((d.ownership.generation, track));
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
    d.observed_phase(phase);
    if (transitioned && phase == Phase::Paused) || d.last_save.elapsed().as_secs() >= 15 {
        d.remember()?;
    }
    Ok(changed)
}
#[cfg(windows)]
pub(super) fn tick(hwnd: Handle, app: &mut App) {
    if app.music.is_none() {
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
    report_faults(app);
    refresh_library_notice(hwnd, app);
}

/// Called before dispatch: reap exited owners only. Never publish a prepared
/// player or replay navigation ahead of the user's current message.
#[cfg(windows)]
pub(super) fn poll_completed(app: &mut App) {
    if let Some(panel) = &mut app.music {
        panel.deck.reap(false);
    }
    report_faults(app);
}

/// At most one retained reader and one private output may be admitted here,
/// after the native message has revoked any obsolete playback authority.
#[cfg(windows)]
pub(super) fn after_message(hwnd: Handle, app: &mut App) {
    let Some(panel) = &mut app.music else { return };
    let deck = &mut panel.deck;
    deck.reap(false);
    if deck.closing() {
        let ready = deck.stopped_owners();
        let close = ready && deck.ownership.library_close;
        let performance = if close {
            deck.ownership.performance_after_close.take()
        } else {
            None
        };
        deck.idle(hwnd);
        report_faults(app);
        if close {
            music::close(hwnd, app);
            if let Some(performance) = performance {
                if app.music.is_some()
                    || app.music_link != Some(performance.identity)
                    || !game::entry_available(app)
                {
                    app.quick_music
                        .notice("Партия не готова к игровому исполнению.", true);
                } else if let Err(error) = game::open_direct_mode(hwnd, app, performance.mode) {
                    app.quick_music.notice(error, true);
                }
            }
            invalidate(hwnd);
        }
        return;
    }
    if !app.focused && deck.pending_play() {
        deck.halt();
        deck.notice("Запуск отменён при потере фокуса.", false);
    }
    let mut refresh_times = false;
    let result = deck.prepare_next().and_then(|()| {
        if deck.outputs_owned() || deck.play_lane.busy() {
            return Ok(());
        }
        let Some((generation, track)) = deck.ownership.ready.take() else {
            return Ok(());
        };
        if generation != deck.ownership.generation {
            return Ok(());
        }
        refresh_times = track.skipped > 0
            || deck
                .times
                .as_ref()
                .is_some_and(|ts| !ts.contains_key(&track.id));
        deck.start(
            track,
            app.bank.clone(),
            app.ci,
            app.sound.applied,
            app.player.volume(),
        )
    });
    if let Err(message) = result {
        deck.fail(message);
        invalidate(hwnd);
    }
    if deck.pending_play()
        || deck.ownership.retired.is_some()
        || deck.play_lane.busy()
        || deck.info_lane.busy()
    {
        if let Err(message) = deck.watch(hwnd) {
            deck.fail(message);
        }
    }
    deck.idle(hwnd);
    report_faults(app);
    if refresh_times && let Err(message) = measure(hwnd, app) {
        app.music.as_mut().unwrap().deck.notice(message, true);
    }
    refresh_library_notice(hwnd, app);
}

/// The hidden queue still observes loss of focus and explicit Pause/Stop.
/// Other library keys keep their normal editing/navigation meaning.
#[cfg(windows)]
pub(super) fn background_route(
    hwnd: Handle,
    app: &mut App,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    let Some(panel) = &app.music else {
        return false;
    };
    if panel.deck.open || !panel.deck.busy() {
        return false;
    }
    if msg == 0x08 || msg == 0x05 && wp == 1 || msg == 0x218 && wp == 4 {
        let d = &mut app.music.as_mut().unwrap().deck;
        if d.pending_play() {
            d.halt();
            d.notice("Запуск отменён при потере фокуса.", false);
        }
        if d.pause_for_focus()
            && let Err(reason) = d.watch(hwnd)
        {
            d.fail(reason);
        }
        refresh_library_notice(hwnd, app);
        invalidate(hwnd);
        return false;
    }
    let keydown = msg == 0x100 || msg == 0x104 && wp == 0x79 && lp & (1 << 29) == 0;
    if !keydown || lp & (1 << 30) != 0 || wp > 255 {
        return false;
    }
    let panel = app.music.as_ref().unwrap();
    if panel.focus == music::Action::Search
        || panel.name.is_some()
        || panel.card.is_some()
        || panel.picker.is_some()
        || panel.context.is_some()
        || panel.art.editor.is_some()
        || panel.legacy.is_some()
        || panel.resume.is_some()
        || panel.audit.is_some()
        || panel.transfer.is_some()
        || panel.accessibility_writing()
        || panel.busy()
    {
        return false;
    }
    // SAFETY: these reads inspect the owned window's current keyboard queue.
    let down = |key| unsafe { GetKeyState(key) < 0 };
    if down(16) || down(18) || down(91) || down(92) {
        return false;
    }
    let code = wp as u16 | if down(17) { sc::CTRL } else { 0 };
    let command = match app.keys.resolve(sc::STUDIO, code) {
        Some(sc::PAUSE) => Pause,
        Some(sc::STOP) => Stop,
        _ => return false,
    };
    dispatch(hwnd, app, command);
    true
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
                Insert,
                Append,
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
            if d.pending_play() {
                d.halt();
                d.notice("Запуск отменён при потере фокуса.", false);
            }
            if d.pause_for_focus() {
                if let Err(e) = d.watch(hwnd) {
                    d.fail(e)
                }
            }
            invalidate(hwnd);
            return false;
        }
        _ => return false,
    };
    if let Some(action) = command {
        dispatch(hwnd, app, action);
    } else {
        invalidate(hwnd);
    }
    true
}

#[cfg(test)]
#[cfg_attr(not(windows), path = "playlist/tests.rs")]
mod tests;

#[cfg(test)]
#[cfg_attr(not(windows), path = "playlist/ownership_tests.rs")]
mod ownership_tests;

#[cfg(all(test, windows))]
#[cfg_attr(not(windows), path = "playlist/native_tests.rs")]
mod native_tests;
