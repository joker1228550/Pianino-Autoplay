//! Inspect preserved legacy data on a reader thread. Only a second, explicit
//! confirmation starts a writer; while it commits, the pane cannot be closed.
use super::*;
use crate::{
    legacy_restore::{self as saved, LinkStatus, QueueMode, Snapshot, Status},
    notes::loading::Task,
    queue::{Queue as NativeQueue, Store},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Trash,
    Queue,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Loading,
    Ready,
    Planning,
    Confirm,
    Writing,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Back,
    Trash,
    Queue,
    Refresh,
    Prev,
    Next,
    Mode,
    Apply,
    Row(usize),
    Mark(usize),
}
pub struct Row {
    pub id: String,
    pub title: String,
    pub status: String,
    pub detail: String,
    pub eligible: bool,
    pub marked: bool,
    pub native_id: u64,
    pub state: usize,
    pub segment: usize,
}
enum Plan {
    Restore(saved::RestorePlan),
    Queue(saved::QueuePlan, bool),
}
enum Read {
    Loaded {
        snapshot: Arc<Snapshot>,
        library: Library,
        queue: NativeQueue,
        store: Store,
    },
    Prepared(Plan),
}
// Cancelling a view drops its receiver immediately. Keep one process-wide
// reader permit until that worker actually leaves bounded archive decoding,
// so repeated Back/Open cannot accumulate concurrent copies of a large ZIP.
static READING: AtomicBool = AtomicBool::new(false);
struct ReaderPermit;
impl Drop for ReaderPermit {
    fn drop(&mut self) {
        READING.store(false, Ordering::Release);
    }
}
fn spawn_reader(
    read: impl FnOnce(&AtomicBool) -> Result<Read, String> + Send + 'static,
) -> Result<Task<Read>, String> {
    READING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| "Предыдущая проверка завершается. Через мгновение нажмите «Обновить».")?;
    let permit = ReaderPermit;
    Task::spawn(move |cancel| {
        let _permit = permit;
        read(cancel)
    })
}
struct Written {
    library: Library,
    queue: Option<(NativeQueue, Store)>,
    snapshot: Result<Arc<Snapshot>, String>,
    message: String,
    warning: Option<String>,
    added: usize,
    restore: bool,
}
pub struct Pane {
    pub tab: Tab,
    pub phase: Phase,
    pub rows: Vec<Row>,
    pub current: usize,
    pub focus: Action,
    pub summary: String,
    pub message: String,
    pub error: bool,
    pub available_only: bool,
    pub can_apply: bool,
    snapshot: Option<Arc<Snapshot>>,
    plan: Option<Plan>,
    reader: Option<Task<Read>>,
    writer: Option<JoinHandle<Result<Written, String>>>,
    result_count: usize,
    restored: usize,
    queued: usize,
}
impl Pane {
    fn new() -> Self {
        Self {
            tab: Tab::Trash,
            phase: Phase::Ready,
            rows: Vec::new(),
            current: 0,
            focus: Action::Refresh,
            summary: String::new(),
            message: String::new(),
            error: false,
            available_only: false,
            can_apply: false,
            snapshot: None,
            plan: None,
            reader: None,
            writer: None,
            result_count: 0,
            restored: 0,
            queued: 0,
        }
    }
    #[cfg(test)]
    pub(crate) fn fixture(tab: Tab, phase: Phase) -> Self {
        let mut p = Self::new();
        p.tab = tab;
        p.phase = phase;
        p
    }
    pub fn busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::Loading | Phase::Planning | Phase::Writing
        )
    }
    pub fn confirming(&self) -> bool {
        self.phase == Phase::Confirm
    }
    fn notice(&mut self, text: impl Into<String>, error: bool) {
        self.message = text.into();
        self.error = error;
    }
    fn ready(&mut self) {
        self.phase = Phase::Ready;
        self.plan = None;
        self.can_apply = self.snapshot.as_ref().is_some_and(|s| s.writable)
            && match self.tab {
                Tab::Trash => self.rows.iter().any(|r| r.marked && r.eligible),
                Tab::Queue => !self.rows.is_empty(),
            };
    }
    fn rebuild(&mut self, queued: usize) {
        self.rows.clear();
        if let Some(s) = &self.snapshot {
            match self.tab {
                Tab::Trash => {
                    self.rows = s
                        .rows
                        .iter()
                        .map(|r| {
                            let (status, native_id, state, eligible) = match r.status {
                                Status::Archived => ("В старой корзине".to_owned(), 0, 1, true),
                                Status::Restored(id) => {
                                    (format!("В библиотеке · №{id}"), id, 2, true)
                                }
                                Status::Removed(id) => {
                                    (format!("В новой корзине · №{id}"), id, 3, true)
                                }
                                Status::Changed(id) => (format!("Изменена · №{id}"), id, 4, false),
                            };
                            Row {
                                id: r.id.clone(),
                                title: r.title.clone(),
                                status,
                                detail: format!("Место до удаления: {}", r.position + 1),
                                eligible,
                                marked: false,
                                native_id,
                                state,
                                segment: 0,
                            }
                        })
                        .collect();
                    self.summary = format!(
                        "Старая корзина: {} · В библиотеке: {} · Выбор по старому ID",
                        self.rows.len(),
                        self.rows.iter().filter(|r| r.state == 2).count()
                    );
                    self.notice(
                        "Восстановление добавит записи в «Мою музыку». Очередь меняется отдельно.",
                        false,
                    );
                }
                Tab::Queue => {
                    self.rows = s
                        .pending
                        .iter()
                        .enumerate()
                        .map(|(i, r)| {
                            let (status, native_id, state) = match r.status {
                                LinkStatus::Ready(id) => (format!("В библиотеке · №{id}"), id, 2),
                                LinkStatus::NeedsRestore => {
                                    ("Сначала восстановите".to_owned(), 0, 6)
                                }
                                LinkStatus::Unavailable => ("Нет файла".to_owned(), 0, 5),
                                LinkStatus::Changed(id) => (format!("Изменена · №{id}"), id, 4),
                            };
                            Row {
                                id: r.id.clone(),
                                title: r.title.clone(),
                                status,
                                detail: format!(
                                    "{} · {}",
                                    if r.at_end {
                                        "В конец"
                                    } else {
                                        "Далее"
                                    },
                                    i + 1
                                ),
                                eligible: state == 2,
                                marked: false,
                                native_id,
                                state,
                                segment: if r.at_end { 2 } else { 1 },
                            }
                        })
                        .collect();
                    self.summary = format!(
                        "Сохранено: {} · Доступно: {} · Текущая очередь: {queued} · Старый пропуск: {}",
                        self.rows.len(),
                        self.rows.iter().filter(|r| r.eligible).count(),
                        if s.skip_unavailable {
                            "вкл."
                        } else {
                            "выкл."
                        }
                    );
                    self.notice(
                        format!(
                            "Порядок: «Далее», затем «В конец». Повтор: {}; перемешивание: {}.",
                            match s.repeat.as_str() {
                                "None" => "выкл.",
                                "One" => "одна запись",
                                "All" => "все записи",
                                _ => s.repeat.as_str(),
                            },
                            if s.shuffle { "вкл." } else { "выкл." }
                        ),
                        false,
                    );
                }
            }
        }
        self.current = self.current.min(self.rows.len().saturating_sub(1));
        self.focus = if self.rows.is_empty() {
            Action::Refresh
        } else {
            Action::Row(self.current)
        };
        self.ready();
        if self.snapshot.as_ref().is_some_and(|s| !s.writable) {
            self.notice(
                "Открыта исходная ревизия переноса. Для восстановления откройте рабочую копию.",
                false,
            );
        }
    }
}

fn watch(hwnd: Handle) -> Result<(), String> {
    // SAFETY: this pane shares its owner's timer and retains no callback.
    if unsafe { SetTimer(hwnd, TIMER, 50, 0) } == 0 {
        Err("Не удалось запустить проверку сохранённых записей.".into())
    } else {
        Ok(())
    }
}
fn refresh(hwnd: Handle, p: &mut Panel) -> Result<(), String> {
    let dir = p.lib.directory().to_owned();
    watch(hwnd)?;
    let task = spawn_reader(move |cancel| {
        let library = Library::open(dir.clone())?;
        let snapshot = Arc::new(Snapshot::read(library.clone(), cancel)?);
        let (store, queue) = Store::open(dir)?;
        Ok(Read::Loaded {
            snapshot,
            library,
            queue,
            store,
        })
    });
    let pane = p.legacy.as_mut().unwrap();
    match task {
        Ok(task) => {
            pane.reader = Some(task);
            pane.snapshot = None;
            pane.plan = None;
            pane.rows.clear();
            pane.phase = Phase::Loading;
            pane.can_apply = false;
            pane.focus = Action::Back;
            pane.summary.clear();
            pane.notice("Читаем сохранённую корзину и очередь…", false);
            Ok(())
        }
        Err(e) => {
            stop_timer(hwnd);
            Err(e)
        }
    }
}
pub(super) fn show(hwnd: Handle, p: &mut Panel) -> Result<(), String> {
    p.legacy = Some(Pane::new());
    let result = refresh(hwnd, p);
    if let Err(why) = &result {
        p.legacy.as_mut().unwrap().notice(why.clone(), true);
    }
    result
}
pub(crate) fn drain_on_shutdown(app: &mut App) {
    if let Some(pane) = app.music.as_mut().and_then(|p| p.legacy.as_mut()) {
        // This boundary runs after the window callback and pump have unwound.
        // Readers cannot publish. An explicitly confirmed writer owns its
        // transaction and must finish before the process leaves main.
        pane.reader = None;
        if let Some(writer) = pane.writer.take() {
            let _ = writer.join();
        }
    }
}
fn prepare(hwnd: Handle, p: &mut Panel) -> Result<(), String> {
    let pane = p.legacy.as_mut().unwrap();
    let snapshot = pane
        .snapshot
        .clone()
        .ok_or("Обновите сохранённые записи.")?;
    let tab = pane.tab;
    let ids: Vec<_> = pane
        .rows
        .iter()
        .filter(|r| r.marked && r.eligible)
        .map(|r| r.id.clone())
        .collect();
    let shown = p.deck.queue.clone();
    let available = pane.available_only;
    watch(hwnd)?;
    let task = spawn_reader(move |cancel| {
        let plan = match tab {
            Tab::Trash => Plan::Restore(snapshot.restore(&ids, cancel)?),
            Tab::Queue => Plan::Queue(
                snapshot.queue_plan(
                    &shown,
                    if available {
                        QueueMode::AvailableOnly
                    } else {
                        QueueMode::All
                    },
                    cancel,
                )?,
                available,
            ),
        };
        Ok(Read::Prepared(plan))
    });
    match task {
        Ok(task) => {
            pane.reader = Some(task);
            pane.phase = Phase::Planning;
            pane.can_apply = false;
            pane.notice("Проверяем выбранные записи перед подтверждением…", false);
            Ok(())
        }
        Err(e) => {
            stop_timer(hwnd);
            Err(e)
        }
    }
}
fn write(hwnd: Handle, p: &mut Panel) -> Result<(), String> {
    watch(hwnd)?;
    let pane = p.legacy.as_mut().unwrap();
    let plan = pane.plan.take().ok_or("Сначала подготовьте изменение.")?;
    let old_library = p.lib.clone();
    let job = std::thread::Builder::new().name("legacy-write".into()).spawn(move || {
        // After explicit confirmation this writer cannot be cancelled. Every
        // durable operation still checks the captured files and revisions.
        let cancel = AtomicBool::new(false);
        let (library, queue, message, warning, added, restore) = match plan {
            Plan::Restore(plan) => {
                let out = plan.apply(&cancel)?;
                let message = if out.warning.is_some() {
                    format!("Восстановлено: {}. Уже были: {}. Журнал не завершён.\nОбновите список и повторите те же записи; новые копии не появятся.",out.added,out.existing)
                } else {
                    format!("Восстановлено: {}. Уже были в библиотеке: {}.", out.added, out.existing)
                };
                (out.library, None, message, out.warning, out.added, true)
            }
            Plan::Queue(plan, _) => {
                let out = plan.apply(&cancel)?;
                let count = out.queue.items.len();
                let message = format!("Очередь сохранена: {count}. Пропущено: {}.\nПозиция сброшена. Воспроизведение запускается вручную.",out.omitted.len());
                (old_library, Some((out.queue,out.store)),message,None,count,false)
            }
        };
        let snapshot = Snapshot::read(library.clone(), &cancel).map(Arc::new);
        Ok(Written { library,queue,snapshot,message,warning,added,restore })
    });
    match job {
        Ok(job) => {
            pane.writer = Some(job);
            pane.phase = Phase::Writing;
            pane.can_apply = false;
            pane.notice("Сохраняем подтверждённое изменение…", false);
            Ok(())
        }
        Err(_) => {
            stop_timer(hwnd);
            pane.ready();
            Err("Не удалось начать сохранение. Подготовьте действие ещё раз.".into())
        }
    }
}
pub(super) fn tick(hwnd: Handle, app: &mut App) {
    let p = app.music.as_mut().unwrap();
    let pane = p.legacy.as_mut().unwrap();
    if pane.writer.as_ref().is_some_and(|w| w.is_finished()) {
        let result = pane.writer.take().unwrap().join().unwrap_or_else(|_| {
            Err("Восстановление прервалось. Обновите список для проверки результата.".into())
        });
        stop_timer(hwnd);
        match result {
            Err(e) => {
                pane.ready();
                pane.notice(e, true);
            }
            Ok(out) => {
                let keep = p.view.selected(&p.lib);
                p.lib = out.library;
                if let Some((queue, store)) = out.queue {
                    p.deck = playlist::Deck::from_saved(queue, store);
                }
                p.rebuild(keep);
                p.notice(
                    out.warning.clone().unwrap_or_default(),
                    out.warning.is_some(),
                );
                let pane = p.legacy.as_mut().unwrap();
                pane.result_count = out.added;
                if out.restore {
                    pane.restored += 1;
                } else {
                    pane.queued += 1;
                }
                match out.snapshot {
                    Ok(snapshot) => {
                        pane.snapshot = Some(snapshot);
                        pane.rebuild(p.deck.queue.items.len());
                        pane.notice(out.message, out.warning.is_some());
                    }
                    Err(why) => {
                        pane.snapshot = None;
                        pane.rows.clear();
                        pane.ready();
                        let first = out.message.lines().next().unwrap_or("Изменение сохранено.");
                        pane.notice(
                            format!("{first}\nДля проверки результата обновите список: {why}"),
                            true,
                        );
                    }
                }
            }
        }
        invalidate(hwnd);
        return;
    }
    let result = pane.reader.as_mut().and_then(Task::poll);
    let Some(result) = result else {
        return;
    };
    pane.reader = None;
    stop_timer(hwnd);
    match result {
        Err(e) => {
            pane.ready();
            pane.notice(e, true);
        }
        Ok(Read::Loaded {
            snapshot,
            library,
            queue,
            store,
        }) => {
            let keep = p.view.selected(&p.lib);
            p.lib = library;
            p.deck = playlist::Deck::from_saved(queue, store);
            p.rebuild(keep);
            let pane = p.legacy.as_mut().unwrap();
            pane.snapshot = Some(snapshot);
            pane.rebuild(p.deck.queue.items.len());
        }
        Ok(Read::Prepared(plan)) => {
            let message = match &plan {
                Plan::Restore(plan) => format!(
                    "Восстановить выбранные записи: {}?\nСтарые ID останутся раздельными. Открытый проект и очередь сохранятся.",
                    plan.selected
                ),
                Plan::Queue(plan, _) => format!(
                    "Заменить текущую очередь ({}): записей {}, пропусков {}?\nПорядок: «Далее», затем «В конец». Позиция 0; запуск вручную.",
                    plan.replacing,
                    plan.count,
                    plan.omitted.len()
                ),
            };
            pane.plan = Some(plan);
            pane.phase = Phase::Confirm;
            pane.can_apply = true;
            pane.focus = Action::Apply;
            pane.notice(message, false);
        }
    }
    invalidate(hwnd)
}
fn act(hwnd: Handle, p: &mut Panel, action: Action, page: usize) -> Result<(), String> {
    let pane = p.legacy.as_mut().unwrap();
    if pane.phase == Phase::Writing {
        return Ok(());
    }
    if action == Action::Back {
        if pane.confirming() {
            pane.ready();
            pane.notice("Подтверждение отменено. Изменения не записаны.", false);
        } else {
            p.legacy = None;
            p.focus = super::Action::Preserved;
            stop_timer(hwnd);
        }
        return Ok(());
    }
    if pane.busy() {
        return Ok(());
    }
    if pane.confirming() {
        return if action == Action::Apply {
            write(hwnd, p)
        } else {
            Ok(())
        };
    }
    pane.focus = action;
    match action {
        Action::Trash | Action::Queue => {
            pane.tab = if action == Action::Trash {
                Tab::Trash
            } else {
                Tab::Queue
            };
            pane.current = 0;
            pane.rebuild(p.deck.queue.items.len());
        }
        Action::Refresh => refresh(hwnd, p)?,
        Action::Prev | Action::Next | Action::Row(_) | Action::Mark(_) => {
            let i = match action {
                Action::Prev => pane.current.saturating_sub(page),
                Action::Next => pane.current.saturating_add(page),
                Action::Row(i) | Action::Mark(i) => i,
                _ => unreachable!(),
            }
            .min(pane.rows.len().saturating_sub(1));
            pane.current = i;
            pane.focus = Action::Row(i);
            if matches!(action, Action::Mark(_))
                && pane.tab == Tab::Trash
                && let Some(row) = pane.rows.get_mut(i).filter(|r| r.eligible)
            {
                row.marked = !row.marked;
            }
            pane.ready();
        }
        Action::Mode => {
            if pane.tab == Tab::Trash {
                let mark = pane.rows.iter().any(|r| r.eligible && !r.marked);
                for row in &mut pane.rows {
                    row.marked = mark && row.eligible;
                }
            } else {
                pane.available_only = !pane.available_only;
                pane.notice(if pane.available_only {
                    "Будут перенесены только доступные ссылки. Пропуски остаются в сохранённом архиве."
                } else { "Перенос всей очереди требует доступности каждой сохранённой ссылки." },false);
            }
            pane.ready();
        }
        Action::Apply if pane.can_apply => prepare(hwnd, p)?,
        _ => {}
    }
    Ok(())
}
pub(super) fn route(
    hwnd: Handle,
    app: &mut App,
    l: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    let p = app.music.as_mut().unwrap();
    let pane = p.legacy.as_mut().unwrap();
    if msg == 0x233 {
        let _ = document::music_drop(wp);
        return true;
    }
    if pane.phase == Phase::Writing {
        return matches!(msg,0x10|0x100..=0x105|0x200..=0x20e|ime::CHARACTER);
    }
    let action = match msg {
        0x100 if lp & (1 << 30) == 0 || matches!(wp, 0x26 | 0x28) => {
            let actions = l.legacy_actions(pane);
            match wp {
                27 => Some(Action::Back),
                9 if !actions.is_empty() => {
                    let i = actions.iter().position(|a| *a == pane.focus).unwrap_or(0);
                    // SAFETY: the modifier belongs to this UI-thread key event.
                    let step = if unsafe { GetKeyState(16) } < 0 {
                        actions.len() - 1
                    } else {
                        1
                    };
                    pane.focus = actions[(i + step) % actions.len()];
                    None
                }
                13 => actions.contains(&pane.focus).then_some(pane.focus),
                _ if pane.busy() || pane.confirming() => None,
                32 if pane.tab == Tab::Trash && matches!(pane.focus, Action::Row(_)) => {
                    Some(Action::Mark(pane.current))
                }
                0x24 => Some(Action::Row(0)),
                0x23 => Some(Action::Row(pane.rows.len().saturating_sub(1))),
                0x26 => Some(Action::Row(pane.current.saturating_sub(1))),
                0x28 => Some(Action::Row(pane.current.saturating_add(1))),
                0x21 => Some(Action::Prev),
                0x22 => Some(Action::Next),
                _ => None,
            }
        }
        0x201 => l.legacy_hit(pane, lp as i16 as i32, (lp >> 16) as i16 as i32),
        0x20a if !pane.busy() && !pane.confirming() => {
            Some(Action::Row(if (wp >> 16) as i16 > 0 {
                pane.current.saturating_sub(1)
            } else {
                pane.current.saturating_add(1)
            }))
        }
        0x100..=0x105 | 0x200..=0x20e | ime::CHARACTER => return true,
        _ => return false,
    };
    if let Some(action) = action
        && let Err(why) = act(hwnd, p, action, l.legacy_count())
    {
        p.legacy.as_mut().unwrap().notice(why, true);
    }
    invalidate(hwnd);
    true
}
pub(super) fn metric(p: Option<&Panel>, k: usize) -> isize {
    let Some(panel) = p else {
        return if k == 600 { 0 } else { -1 };
    };
    let Some(p) = &panel.legacy else {
        return if k == 600 { 0 } else { -1 };
    };
    let row = p.rows.get(p.current);
    match k {
        600 => 1,
        601 => isize::from(p.tab == Tab::Queue),
        602 => match p.phase {
            Phase::Loading => 1,
            Phase::Ready => 2,
            Phase::Planning => 3,
            Phase::Confirm => 4,
            Phase::Writing => 5,
        },
        603 => p.error as isize,
        604 => p.rows.len() as isize,
        605 => p.current as isize,
        606 => p.rows.iter().filter(|r| r.marked).count() as isize,
        607 => p.can_apply as isize,
        608 => p.available_only as isize,
        609 => p.result_count as isize,
        610..=613 => row
            .and_then(|r| u32::from_str_radix(r.id.get((k - 610) * 8..(k - 609) * 8)?, 16).ok())
            .map_or(0, |n| n as isize),
        614 => row.map_or(0, |r| r.state as isize),
        615 => row.map_or(0, |r| r.native_id as isize),
        616 => row.map_or(0, |r| r.segment as isize),
        617 => panel.deck.queue.items.len() as isize,
        618 => p.snapshot.is_some() as isize,
        619 => match &p.plan {
            None => 0,
            Some(Plan::Restore(_)) => 1,
            Some(Plan::Queue(_, false)) => 2,
            Some(Plan::Queue(_, true)) => 3,
        },
        620 => p.writer.is_some() as isize,
        621 => p.restored as isize,
        622 => p.queued as isize,
        _ => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    #[test]
    fn cancelling_a_view_cannot_accumulate_archive_readers() {
        let (entered, started) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let task = spawn_reader(move |_| {
            entered.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(3)).unwrap();
            Err("finished old reader".into())
        })
        .unwrap();
        started.recv_timeout(Duration::from_secs(3)).unwrap();
        task.cancel();
        drop(task); // Same ownership transition as Back or closing Music.
        assert!(spawn_reader(|_| panic!("second reader ran before cancellation drained")).is_err());
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while READING.load(Ordering::Acquire) {
            assert!(
                Instant::now() < deadline,
                "cancelled reader did not release its permit"
            );
            std::thread::yield_now();
        }
        let mut task = spawn_reader(|_| Err("fresh reader".into())).unwrap();
        loop {
            if let Some(result) = task.poll() {
                assert_eq!(result.err().as_deref(), Some("fresh reader"));
                break;
            }
            assert!(Instant::now() < deadline, "fresh reader did not finish");
            std::thread::yield_now();
        }
        assert!(!READING.load(Ordering::Acquire));
    }
}
