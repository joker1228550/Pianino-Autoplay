//! One bounded off-thread job for the current page or editor. A new page
//! invalidates previous replies but never starts a second decoder concurrently.
pub(crate) mod accessibility;
pub(crate) mod online;
use super::{Panel, codec};
use crate::{
    bundle::covers::{self as store, Mode, Stored},
    canvas::Layout,
    library::{Id, Song},
    thumbnails::{CAPACITY, Change, Image, Key, Thumbnails, refresh_delay},
    win::{
        App, GetKeyState, Handle, InvalidateRect, KillTimer, SetTimer, clipboard, document,
        invalidate, read_file,
    },
};
use crate::{
    network::{self, Picture, Source},
    releases::{Search as Results, requests::Target},
};
pub(crate) use accessibility::{Access, enabled, focus, invoke, stamp, value};
use pianino_midi::project_file::sha256;
use pianino_neon::queue_work::{Lane, Task};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

pub(crate) const TIMER: usize = 9;
const MAX_INPUT: usize = 16 * 1024 * 1024;
const BAD: &str = "Не удалось загрузить обложку. Выберите другое изображение.";
const UNAVAILABLE: &str = "Не удалось запустить обработку обложки.";
static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

fn next_owner() -> u64 {
    NEXT_OWNER.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    File,
    Clipboard,
    Hide,
    Auto,
    Archive,
    Search,
    Link,
    Cancel,
    Apply,
}
use Button::*;

#[derive(Clone, Default)]
struct Candidate {
    mode: Mode,
    image: Option<Image>,
    key: Option<Key>,
    png: Option<Arc<[u8]>>,
    origin: Option<String>,
    decoded: bool,
}
impl Candidate {
    fn read(value: Stored, cached: &[(Key, Image)], keep: bool) -> Result<Self, String> {
        let key = value.bytes.as_deref().map(sha256);
        let hit = key.and_then(|key| cached.iter().find(|(k, _)| *k == key));
        let image = if let Some((_, image)) = hit {
            Some(image.clone())
        } else {
            value.bytes.as_deref().map(codec::thumbnail).transpose()?
        };
        Ok(Self {
            mode: value.mode,
            key,
            image,
            origin: None,
            decoded: key.is_some() && hit.is_none(),
            png: if keep {
                value.bytes.map(Arc::from)
            } else {
                None
            },
        })
    }
}

pub struct Editor {
    pub online: Option<online::Online>,
    song: Song,
    title: String,
    current: Candidate,
    draft: Candidate,
    owner: u64,
    stage: u64,
    origin_details: Option<(u64, u64)>,
    current_loading: bool,
    current_error: bool,
    pub focus: Button,
    pub dirty: bool,
    pub saving: bool,
    pub loading: bool,
}
impl Editor {
    pub fn origin(&self) -> Option<&str> {
        self.draft.origin.as_deref()
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn image(&self) -> Option<&Image> {
        self.draft.image.as_ref()
    }
    pub fn mode(&self) -> Mode {
        self.draft.mode
    }
    pub fn current_image(&self) -> Option<&Image> {
        self.current.image.as_ref()
    }
    pub fn current_description(&self) -> &'static str {
        if self.current_loading {
            "Читаем…"
        } else if self.current_error {
            "Не прочитана"
        } else {
            Self::mode_label(self.current.mode)
        }
    }
    pub fn draft_description(&self) -> &'static str {
        Self::mode_label(self.draft.mode)
    }
    fn mode_label(mode: Mode) -> &'static str {
        match mode {
            Mode::Manual => "Вручную",
            Mode::Hidden => "Скрыта",
            Mode::Auto => "Авто",
        }
    }
    pub fn return_to_details(&self) -> bool {
        self.origin_details.is_some()
    }
    pub fn source_path(&self) -> &Path {
        &self.song.path
    }
    pub fn can_apply(&self) -> bool {
        self.dirty && !self.saving && !self.loading
    }
}

struct Visible {
    song: Song,
    mode: Option<Mode>,
    due: Instant,
    failed: bool,
}
enum Work {
    Page(Vec<Song>, Vec<(Key, Image)>),
    Local(PathBuf),
    Paste(Handle),
    Dib(PathBuf),
    Lookup(Source, Target, [String; 3]),
    Fetch(Source, Picture),
    Current(Song),
    Automatic(Song),
    Original(Song),
    Save(Song, Candidate),
}
enum Answer {
    Page(Vec<(Id, Result<Candidate, String>)>),
    Preview(Candidate, bool),
    Found(Results),
    Download(Candidate),
    Saved(Candidate),
}

fn work(dir: &Path, job: Work, cancelled: &AtomicBool) -> Result<Answer, String> {
    let manual = |bytes: Vec<u8>, origin: Option<String>| -> Result<Answer, String> {
        let bytes = Some(codec::normalize(&bytes)?);
        let mut c = Candidate::read(
            Stored {
                mode: Mode::Manual,
                bytes,
            },
            &[],
            true,
        )?;
        if let Some(label) = origin {
            c.origin = Some(label);
            Ok(Answer::Download(c))
        } else {
            Ok(Answer::Preview(c, true))
        }
    };
    match job {
        Work::Page(items, cached) => {
            let mut replies = Vec::new();
            for song in items {
                if cancelled.load(Ordering::Acquire) {
                    break;
                }
                let result = store::load(dir, &song)
                    .and_then(|value| Candidate::read(value, &cached, false));
                replies.push((song.id, result));
            }
            Ok(Answer::Page(replies))
        }
        Work::Local(path) => {
            if !path.is_absolute() || !std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
                return Err("Выберите доступный файл изображения.".into());
            }
            manual(
                read_file(&path, MAX_INPUT)
                    .map_err(|_| "Не удалось прочитать файл. Допускается до 16 МиБ.")?,
                None,
            )
        }
        Work::Paste(hwnd) => manual(clipboard::image(hwnd)?, None),
        Work::Dib(path) => {
            let bmp = read_file(&path, MAX_INPUT)?;
            let dib = bmp.get(14..).ok_or(BAD)?;
            manual(clipboard::bitmap(dib)?, None)
        }
        Work::Current(song) => {
            let (stored, origin) = store::load_with_origin(dir, &song)?;
            let mut c = Candidate::read(stored, &[], false)?;
            c.origin = origin;
            Ok(Answer::Preview(c, false))
        }
        Work::Lookup(source, target, fields) => {
            network::search(&source, target, &fields, cancelled).map(Answer::Found)
        }
        Work::Fetch(source, picture) => {
            let (bytes, label) = network::picture(&source, &picture, cancelled)?;
            if cancelled.load(Ordering::Acquire) {
                return Err(BAD.into());
            }
            manual(bytes, Some(label))
        }
        Work::Automatic(song) => Ok(Answer::Preview(
            Candidate::read(
                Stored {
                    mode: Mode::Auto,
                    bytes: store::automatic(dir, &song)?,
                },
                &[],
                false,
            )?,
            true,
        )),
        Work::Original(song) => {
            let (mut stored, origin) = store::archive_preview(dir, &song)?;
            let keep = stored.mode == Mode::Manual;
            if keep {
                stored.bytes = stored
                    .bytes
                    .map(|bytes| codec::normalize(&bytes))
                    .transpose()?;
            }
            let mut candidate = Candidate::read(stored, &[], keep)?;
            candidate.origin = origin;
            Ok(Answer::Preview(candidate, true))
        }
        Work::Save(song, candidate) => {
            if candidate.origin.is_some() {
                store::save_with_origin(
                    dir,
                    &song,
                    candidate.mode,
                    candidate.png.as_deref(),
                    candidate.origin.as_deref(),
                    cancelled,
                )?;
            } else {
                store::save_cancelable(
                    dir,
                    &song,
                    candidate.mode,
                    candidate.png.as_deref(),
                    cancelled,
                )?;
            }
            Ok(Answer::Saved(candidate))
        }
    }
}
/// Application-owned, not panel-owned. Closing or reopening the
/// library retires its reply, not the running decoder/writer. A later
/// panel cannot start a second cover operation until the owner is free.
pub(crate) struct CoverLane(Lane<Result<Answer, String>>);

impl Default for CoverLane {
    fn default() -> Self {
        Self(Lane::new("music-cover"))
    }
}

#[derive(Default)]
pub struct Art {
    cache: Thumbnails,
    visible: Vec<Visible>,
    pub editor: Option<Editor>,
    active: Option<Task<Result<Answer, String>>>,
    next: Option<Work>,
    changes: usize,
    batches: usize,
    cycles: usize,
    requested: usize,
    decoded: usize,
    scanning: bool,
    timer: u32,
}
impl Drop for Art {
    fn drop(&mut self) {
        self.cancel()
    }
}
impl Art {
    pub fn get(&self, id: Id) -> Option<&Image> {
        self.cache.get(id)
    }
    pub fn metric(&self, k: usize, id: Option<Id>) -> isize {
        let selected = self.visible.iter().find(|s| Some(s.song.id) == id);
        let e = self.editor.as_ref();
        match k {
            295 => e.is_some() as isize,
            296 => selected.and_then(|r| r.mode).map_or(-1, |m| m as isize),
            297 => id.is_some_and(|id| self.cache.get(id).is_some()) as isize,
            298 => {
                (self.active.is_some() || self.next.is_some() || (e.is_none() && self.scanning))
                    as isize
            }
            299 => self.changes as isize,
            300 => self.batches as isize,
            301 => e.map_or(-1, |e| e.mode() as isize),
            302 => e.and_then(Editor::image).is_some() as isize,
            303 => self.cycles as isize,
            304..=309 => online::metric(k, e),
            310 => self.visible.len() as isize,
            311 => self.cache.len() as isize,
            312 => self
                .visible
                .iter()
                .filter(|r| self.cache.get(r.song.id).is_some())
                .count() as isize,
            313 => self.requested as isize,
            314 => self.decoded as isize,
            _ => -1,
        }
    }
    fn cancel(&mut self) {
        if let Some(a) = &self.active {
            a.cancel();
        }
        self.next = None;
    }
    fn request(&mut self, job: Work) {
        self.cancel();
        self.next = Some(job);
        if let Some(editor) = &mut self.editor {
            editor.stage = editor.stage.wrapping_add(1);
            editor.loading = !editor.saving;
        }
    }
    fn set(&mut self, id: Id, candidate: Candidate) -> bool {
        let Some(row) = self.visible.iter_mut().find(|r| r.song.id == id) else {
            return false;
        };
        row.mode = Some(candidate.mode);
        row.failed = false;
        row.due =
            Instant::now() + Duration::from_secs(if candidate.key.is_some() { 1200 } else { 120 });
        let changed = self.cache.resolved(
            id,
            candidate.key,
            candidate.mode == Mode::Manual,
            candidate.image,
        ) == Change::Row(id);
        debug_assert!(self.cache.len() <= CAPACITY);
        if changed {
            self.changes += 1;
        }
        changed
    }

    fn schedule(&mut self, dir: &Path, lane: &mut CoverLane) -> Result<(), String> {
        if self.active.is_some() {
            return Ok(());
        }
        let job = if let Some(next) = self.next.take() {
            next
        } else if self.editor.is_none() {
            let now = Instant::now();
            let items: Vec<_> = self
                .visible
                .iter()
                .filter(|r| now >= r.due)
                .take(3)
                .map(|r| r.song.clone())
                .collect();
            if items.is_empty() {
                if self.scanning {
                    self.cycles += 1;
                    self.scanning = false;
                }
                return Ok(());
            }
            self.batches += 1;
            self.scanning = true;
            self.requested += items.len();
            Work::Page(items, self.cache.snapshot())
        } else {
            return Ok(());
        };
        let dir = dir.to_owned();
        self.active = Some(
            lane.0
                .submit(move |stop| work(&dir, job, stop))
                .map_err(|_| UNAVAILABLE)?,
        );
        Ok(())
    }
}

pub(crate) fn list(p: &Panel) -> bool {
    p.resume.is_none()
        && p.legacy.is_none()
        && p.audit.is_none()
        && p.transfer.is_none()
        && p.picker.is_none()
        && p.card.is_none()
        && !p.deck.open
        && p.name.is_none()
        && p.writer.is_none()
}
pub(crate) fn stop(hwnd: Handle) {
    // SAFETY: only this panel owns timer 9 on the UI thread.
    unsafe {
        KillTimer(hwnd, TIMER);
    }
}

fn arm(hwnd: Handle, p: &mut Panel, ms: u32) -> Result<(), String> {
    if p.art.timer == ms {
        return Ok(());
    }
    if ms == 0 {
        stop(hwnd);
    }
    // SAFETY: no pointer or callback leaves this thread.
    else if unsafe { SetTimer(hwnd, TIMER, ms, 0) } == 0 {
        return Err(UNAVAILABLE.into());
    }
    p.art.timer = ms;
    Ok(())
}

fn drive(hwnd: Handle, p: &mut Panel, lane: &mut CoverLane) -> Result<(), String> {
    // Install a completion pump before a task is allowed to publish a change.
    if p.art.next.is_some()
        || p.art.active.is_some()
        || p.art.editor.is_none() && p.art.visible.iter().any(|r| r.due <= Instant::now())
    {
        arm(hwnd, p, 25)?;
    }
    p.art.schedule(p.lib.directory(), lane)?;
    if p.art.active.is_none() {
        let now = Instant::now();
        let next_due = if p.art.editor.is_some() {
            None
        } else {
            p.art
                .visible
                .iter()
                .map(|row| row.due.saturating_duration_since(now))
                .min()
        };
        arm(hwnd, p, refresh_delay(false, next_due))?;
    }
    Ok(())
}

fn failed(hwnd: Handle, p: &mut Panel, e: String) {
    if let Some(editor) = &mut p.art.editor {
        if editor.current_loading {
            editor.current_loading = false;
            editor.current_error = true;
        }
        editor.stage = editor.stage.wrapping_add(1);
        editor.saving = false;
        editor.loading = false;
    }
    p.art.scanning = false;
    p.notice(e, true);
    invalidate(hwnd);
}
pub(crate) fn sync(hwnd: Handle, app: &mut App, l: &Layout) {
    let Some(p) = &mut app.music else {
        stop(hwnd);
        return;
    };
    if !list(p) && p.art.editor.is_none() {
        p.art.cancel();
        p.art.visible.clear();
        p.art.cache.retain(&BTreeSet::new());
        p.art.scanning = false;
        let _ = arm(hwnd, p, 0);
        return;
    }
    if p.art.editor.is_none() {
        let n = l.music_count();
        // Scrolling can move the viewport without moving the selected song.
        // Decode covers for the rows actually painted and exposed through UIA.
        let first = p.view.first_row(n);
        let count = p
            .view
            .rows()
            .len()
            .saturating_sub(first)
            .min(n)
            .min(CAPACITY);
        let songs = || (first..first + count).filter_map(|i| p.view.song(&p.lib, i));
        if count != p.art.visible.len()
            || !songs().zip(&p.art.visible).all(|(s, r)| {
                s.id == r.song.id && s.digest == r.song.digest && s.path == r.song.path
            })
        {
            p.art.cancel();
            let valid = songs()
                .filter(|s| {
                    p.art
                        .visible
                        .iter()
                        .any(|r| s.id == r.song.id && s.digest == r.song.digest)
                })
                .map(|s| s.id)
                .collect();
            p.art.cache.retain(&valid);
            let mut previous = std::mem::take(&mut p.art.visible);
            p.art.visible = songs()
                .map(|s| {
                    if let Some(i) = previous.iter().position(|r| {
                        s.id == r.song.id && s.digest == r.song.digest && s.path == r.song.path
                    }) {
                        previous.swap_remove(i)
                    } else {
                        Visible {
                            song: s.clone(),
                            mode: None,
                            due: Instant::now(),
                            failed: false,
                        }
                    }
                })
                .collect();
        }
    }
    if let Err(e) = drive(hwnd, p, &mut app.cover_lane) {
        failed(hwnd, p, e);
    }
}

pub(crate) fn force(hwnd: Handle, app: &mut App, l: &Layout) -> isize {
    let Some(p) = &mut app.music else {
        return 0;
    };
    if !list(p) || p.art.editor.is_some() || p.art.active.is_some() || p.art.visible.is_empty() {
        return 0;
    }
    for r in &mut p.art.visible {
        r.due = Instant::now();
    }
    sync(hwnd, app, l);
    1
}

fn receive(hwnd: Handle, p: &mut Panel, l: &Layout, result: Answer, ci: bool) {
    match result {
        Answer::Page(rows) => {
            for (id, result) in rows {
                let Some(i) = p.art.visible.iter().position(|r| r.song.id == id) else {
                    continue;
                };
                match result {
                    Ok(c) => {
                        p.art.decoded += usize::from(c.decoded);
                        if p.art.set(id, c) {
                            let rect = l.cover_region(i);
                            // SAFETY: InvalidateRect copies the rectangle synchronously.
                            unsafe {
                                InvalidateRect(hwnd, &rect, 0);
                            }
                        }
                    }
                    Err(_) => {
                        let row = &mut p.art.visible[i];
                        row.due = Instant::now() + Duration::from_secs(120);
                        row.failed = true;
                    }
                }
            }
        }
        Answer::Found(results) => online::found(hwnd, p, ci, results),
        Answer::Download(c) => online::downloaded(hwnd, p, c),
        Answer::Preview(candidate, dirty) => {
            if let Some(e) = &mut p.art.editor {
                if !dirty {
                    e.current = candidate.clone();
                    e.current_loading = false;
                    e.current_error = false;
                }
                e.draft = candidate;
                e.stage = e.stage.wrapping_add(1);
                e.loading = false;
                e.dirty = dirty;
                e.focus = if dirty { Apply } else { File };
                p.notice("", false);
                invalidate(hwnd);
            }
        }
        Answer::Saved(c) => {
            if let Some(e) = p.art.editor.take() {
                p.art.set(e.song.id, c);
                return_to_parent(p, e.origin_details, true);
                invalidate(hwnd);
            }
        }
    }
}

pub(crate) fn tick(hwnd: Handle, app: &mut App, l: &Layout) {
    let mut saved = false;
    let Some(p) = &mut app.music else {
        stop(hwnd);
        return;
    };
    let cancelled = p.art.active.as_ref().is_some_and(Task::cancelled);
    if let Some(result) = Task::take(&mut p.art.active) {
        let result = result.and_then(|answer| answer);
        if !cancelled {
            saved = matches!(&result, Ok(Answer::Saved(_))) && p.art.editor.is_some();
            match result {
                Ok(answer) => receive(hwnd, p, l, answer, app.ci),
                Err(e) => failed(hwnd, p, e),
            }
        }
    }
    if saved {
        crate::win::notice_bridge::emit(
            hwnd,
            app,
            pianino_neon::notifications::Event::new(
                pianino_neon::notifications::Category::CoversMetadata,
                "Моя музыка",
                "Обложка сохранена. Ноты и название не изменились.",
            ),
        );
    }
    sync(hwnd, app, l);
}

pub(super) fn open(p: &mut Panel, index: usize) -> Result<(), String> {
    let song = p
        .view
        .song(&p.lib, index)
        .ok_or("Выберите композицию.")?
        .clone();
    let row = p.art.visible.iter().find(|r| r.song.id == song.id);
    let current = row.and_then(|r| r.mode);
    let draft = Candidate {
        mode: current.unwrap_or_default(),
        image: p.art.get(song.id).cloned(),
        ..Candidate::default()
    };
    p.art.cancel();
    p.art.editor = Some(Editor {
        online: None,
        song: song.clone(),
        title: song.title.clone(),
        current: draft.clone(),
        draft,
        owner: next_owner(),
        stage: 0,
        origin_details: None,
        current_loading: true,
        current_error: false,
        dirty: false,
        loading: false,
        saving: false,
        focus: File,
    });
    p.art.request(Work::Current(song));
    Ok(())
}

pub(super) fn open_details(p: &mut Panel) -> Result<(), String> {
    let card = p.card.as_ref().ok_or("Сведения уже закрыты.")?;
    if card.ids.len() != 1 || card.editing.is_some() || !card.draft.current(&p.lib) {
        return Err("Выберите одну запись в текущих сведениях.".into());
    }
    let id = card.ids[0];
    let title = card.draft.title(id).unwrap_or_default().to_owned();
    let origin = card.scope();
    let index = p
        .view
        .rows()
        .iter()
        .position(|&i| p.lib.songs()[i].id == id)
        .ok_or("Выбранная запись больше не показана.")?;
    open(p, index)?;
    let editor = p.art.editor.as_mut().unwrap();
    editor.origin_details = Some(origin);
    editor.title = title;
    Ok(())
}

fn return_to_parent(p: &mut Panel, origin: Option<(u64, u64)>, saved: bool) {
    let details = origin.is_some() && p.card.as_ref().map(super::Card::scope) == origin;
    if details {
        p.focus = super::Action::CoverDetails;
        // A cover choice writes pn-covers, never music.pnlib. Keep the original
        // metadata revision; a concurrent index edit must still fail on Save.
        p.notice(if saved {
            "Обложка сохранена отдельно. Черновик сведений сохранён на экране; его отмена не отменит обложку."
        } else {
            "Выбор обложки отменён. Прежняя обложка и черновик сведений сохранены."
        }, false);
    } else {
        p.focus = super::Action::Row(p.view.current);
        p.notice(
            if saved {
                "Обложка сохранена. Ноты и название не изменились."
            } else {
                "Выбор обложки отменён. Прежняя обложка сохранена."
            },
            false,
        );
    }
}

fn act(hwnd: Handle, p: &mut Panel, ci: bool, b: Button) -> Result<(), String> {
    if !accessibility::base_enabled(p, b) {
        return Ok(());
    }
    let editor = p.art.editor.as_mut().unwrap();
    editor.stage = editor.stage.wrapping_add(1);
    editor.focus = b;
    p.message.clear();
    p.error = false;
    match b {
        Cancel => {
            let origin = editor.origin_details;
            p.art.cancel();
            p.art.editor = None;
            return_to_parent(p, origin, false);
        }
        Hide => {
            editor.draft = Candidate {
                mode: Mode::Hidden,
                ..Candidate::default()
            };
            editor.dirty = true;
            editor.loading = false;
            editor.focus = Apply;
            p.art.cancel();
        }
        Auto => {
            let song = editor.song.clone();
            p.art.request(Work::Automatic(song));
        }
        Archive => {
            let song = editor.song.clone();
            p.art.request(Work::Original(song));
        }
        Apply if editor.can_apply() => {
            let job = Work::Save(editor.song.clone(), editor.draft.clone());
            editor.saving = true;
            p.art.request(job);
        }
        Apply => {}
        File => {
            if let Some(path) = document::pick_cover(hwnd, ci)? {
                p.art.request(Work::Local(path));
            }
        }
        Search | Link => {
            let direct = b == Link;
            if !editor.loading {
                editor.online = Some(online::Online::new(direct, editor.title()));
            }
        }
        Clipboard
            if ci
                && !(std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
                    && std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted")
                    && std::env::var("PIANINO_COVER_SYSTEM_CLIPBOARD").as_deref() == Ok("1")) =>
        {
            let Source::Fixture(path) = Source::editor(ci)? else {
                return Err(BAD.into());
            };
            p.art.request(Work::Dib(path));
        }
        Clipboard => p.art.request(Work::Paste(hwnd)),
    }
    Ok(())
}

pub(super) fn route(
    hwnd: Handle,
    p: &mut Panel,
    ci: bool,
    l: &Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    let editor = p.art.editor.as_mut().unwrap();
    if editor.online.is_some() {
        return online::route(hwnd, p, ci, l, msg, wp, lp);
    }
    let action = match msg {
        0x10 => return editor.saving,
        0x233 => {
            let _ = document::music_drop(wp);
            return true;
        }
        0x201 => l.cover_hit(lp as i16 as i32, (lp >> 16) as i16 as i32),
        0x100 if lp & (1 << 30) == 0 => match wp {
            27 => Some(Cancel),
            13 | 32 => Some(editor.focus),
            9 | 0x25..=0x28 => {
                let order = [
                    File, Clipboard, Hide, Auto, Archive, Search, Link, Cancel, Apply,
                ];
                let i = order
                    .iter()
                    .position(|&a| a == editor.focus)
                    .unwrap_or_default();
                // SAFETY: query a modifier on the current keyboard thread.
                let back = matches!(wp, 0x25 | 0x26) || wp == 9 && unsafe { GetKeyState(16) } < 0;
                let step = if back { order.len() - 1 } else { 1 };
                let next = (1..=order.len())
                    .map(|offset| order[(i + step * offset) % order.len()])
                    .find(|&button| accessibility::base_enabled(p, button));
                if let Some(button) = next {
                    p.art.editor.as_mut().unwrap().focus = button;
                }
                invalidate(hwnd);
                None
            }
            _ => None,
        },
        0x100..=0x105 | 0x200..=0x20e | super::ime::CHARACTER => return true,
        _ => return false,
    };
    if let Some(b) = action {
        if let Err(e) = act(hwnd, p, ci, b) {
            p.notice(e, true);
        }
        invalidate(hwnd);
    }
    true
}
