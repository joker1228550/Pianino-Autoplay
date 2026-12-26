//! Selected attempt details stay separate from the live scorer and rankings.
//! Disk operations run once on a bounded worker; a completion never plays or
//! restores a Session. Deletion owns the exact receipt shown for confirmation.
use crate::session::attempt_review::{Context, Detail, Receipt, Store, Summary};
use pianino_preview::practice::{Problem, ReviewEvent, ReviewOutcome};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread::{self, JoinHandle},
};

pub const SAVE: usize = 0x710;
pub const SAVED: usize = 0x711;
pub const PREVIOUS: usize = 0x712;
pub const NEXT: usize = 0x713;
pub const OPEN: usize = 0x714;
pub const DELETE: usize = 0x715;
pub const CONFIRM_DELETE: usize = 0x716;
pub const CANCEL_DELETE: usize = 0x717;
pub const CURRENT: usize = 0x718;
pub const EVENT_PREVIOUS: usize = 0x719;
pub const EVENT_NEXT: usize = 0x71a;
pub const REPEAT: usize = 0x71b;
pub const PROBLEM_PREVIOUS: usize = 0x71c;
pub const PROBLEM_NEXT: usize = 0x71d;
pub const RETURN_REVIEW: usize = 0x71e;
pub const ITEM: usize = 0x8000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Closed,
    List,
    Detail,
    ConfirmDelete,
    Exercise,
}

enum Update {
    Listed(Vec<Summary>),
    Saved(Receipt),
    Loaded(Receipt, Box<Detail>, Vec<Problem>),
    Deleted(Receipt, Result<Vec<Summary>, &'static str>),
}

type Completion = Result<Update, &'static str>;

struct Job {
    // The result is transferred before the wake. The worker still owns
    // its handle and is joined exactly once by the panel.
    result: Receiver<Completion>,
    thread: JoinHandle<()>,
    stop: Arc<AtomicBool>,
    read_only: bool,
}

impl Job {
    fn spawn(
        read_only: bool,
        wake: impl FnOnce() + Send + 'static,
        action: impl FnOnce(&AtomicBool) -> Completion + Send + 'static,
    ) -> std::io::Result<Self> {
        let (sender, result) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = stop.clone();
        let thread = thread::Builder::new()
            .name("Neon attempt review".into())
            .spawn(move || {
                let completion = action(&cancelled);
                let _ = sender.send(completion);
                wake();
            })?;
        Ok(Self {
            result,
            thread,
            stop,
            read_only,
        })
    }

    fn cancel_read(&self) {
        if self.read_only {
            self.stop.store(true, Ordering::Release);
        }
    }

    fn cancelled(&self) -> bool {
        self.read_only && self.stop.load(Ordering::Acquire)
    }
}

pub struct Panel {
    pub view: View,
    pub rows: Vec<Summary>,
    pub selected: usize,
    pub detail: Option<(Receipt, Box<Detail>)>,
    pub problems: Vec<Problem>,
    pub event: usize,
    pub selected_problem: usize,
    pub status: String,
    pub saved: Option<Receipt>,
    pub owner: u64,
    pub revision: u64,
    root: Option<PathBuf>,
    ci: bool,
    job: Option<Job>,
    delete: Option<Receipt>,
}

impl Default for Panel {
    fn default() -> Self {
        static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);
        Self {
            view: View::Closed,
            rows: Vec::new(),
            selected: 0,
            detail: None,
            problems: Vec::new(),
            event: 0,
            selected_problem: 0,
            status: String::new(),
            saved: None,
            owner: NEXT_OWNER.fetch_add(1, Ordering::Relaxed),
            revision: 1,
            root: None,
            ci: false,
            job: None,
            delete: None,
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        // Replacing a training owner must not detach an already authorized
        // publication or deletion that still owns its receipt and data.
        self.finish();
    }
}

impl Panel {
    pub fn attach(&mut self, root: Option<PathBuf>, ci: bool) {
        let root = root.map(|path| path.join("AttemptReviews"));
        if self.root != root || self.ci != ci {
            // A changed profile must never receive an earlier profile's
            // completion. Read work is cancellable; authorized writes
            // are joined, not detached or replayed on the new root.
            self.finish();
            self.close();
            self.rows.clear();
            self.selected = 0;
            self.saved = None;
            self.root = root;
            self.ci = ci;
        }
    }

    pub fn advance(&mut self) {
        self.revision = self.revision.wrapping_add(1).max(1);
    }

    pub fn opened(&self) -> bool {
        !matches!(self.view, View::Closed | View::Exercise)
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn enabled(&self, key: usize) -> bool {
        if key == 27 || key == CURRENT {
            return self.opened();
        }
        if self.busy() {
            return false;
        }
        match (self.view, key) {
            (View::Closed, SAVE | SAVED) => self.root.is_some(),
            (View::List, PREVIOUS) => self.selected > 0,
            (View::List, NEXT) => self.selected + 1 < self.rows.len(),
            (View::List, OPEN) => self.rows.get(self.selected).is_some(),
            (View::Detail, DELETE) => self.detail.is_some(),
            (View::Detail, REPEAT) => self.problems.get(self.selected_problem).is_some(),
            (View::Detail, PROBLEM_PREVIOUS) => self.selected_problem > 0,
            (View::Detail, PROBLEM_NEXT) => self.selected_problem + 1 < self.problems.len(),
            (View::Detail, EVENT_PREVIOUS) => self.event > 0,
            (View::Detail, EVENT_NEXT) => self
                .detail
                .as_ref()
                .is_some_and(|(_, detail)| self.event + 1 < detail.snapshot.events.len()),
            (View::ConfirmDelete, CONFIRM_DELETE | CANCEL_DELETE) => self.delete.is_some(),
            (View::List, ITEM..) => key - ITEM < self.rows.len(),
            _ => false,
        }
    }

    fn request(
        &mut self,
        text: &'static str,
        read_only: bool,
        action: impl FnOnce(Store, &AtomicBool) -> Completion + Send + 'static,
    ) {
        if self.busy() {
            return;
        }
        let Some(root) = self.root.clone() else {
            self.status = "Папка подробных разборов недоступна".into();
            return;
        };
        let wake = super::history_waker(self.ci);
        match Job::spawn(read_only, wake, move |stop| {
            Store::open(root).and_then(|store| action(store, stop))
        }) {
            Ok(job) => {
                self.job = Some(job);
                self.status = text.into();
            }
            Err(_) => self.status = "Не удалось начать работу с разбором".into(),
        }
        self.advance();
    }

    pub fn list(&mut self) {
        if self.busy() || self.view != View::Closed {
            return;
        }
        self.view = View::List;
        self.detail = None;
        self.delete = None;
        self.rows.clear();
        self.selected = 0;
        self.request(
            "Читаем сохранённые разборы…",
            true,
            |store, stop| store.list_cancellable(stop).map(Update::Listed),
        );
    }

    pub fn save(&mut self, detail: Detail) {
        self.request(
            "Сохраняем выбранный разбор…",
            false,
            move |store, _| store.save(&detail).map(Update::Saved),
        );
    }

    pub fn action(&mut self, key: usize) {
        if !self.enabled(key) {
            return;
        }
        match key {
            27 if self.view == View::ConfirmDelete => {
                self.view = View::Detail;
                self.delete = None;
                self.status.clear();
            }
            27 if self.view == View::Detail => {
                self.view = View::List;
                self.detail = None;
                self.status.clear();
            }
            27 | CURRENT => self.close(),
            PREVIOUS => self.selected -= 1,
            NEXT => self.selected += 1,
            OPEN => {
                let receipt = self.rows[self.selected].receipt.clone();
                self.request(
                    "Открываем выбранный разбор…",
                    true,
                    move |store, stop| {
                        let detail = store.load_cancellable(&receipt, stop)?;
                        if stop.load(Ordering::Acquire) {
                            return Err("Чтение подробностей отменено.");
                        }
                        let problems = detail
                            .snapshot
                            .problems_cancellable(&|| stop.load(Ordering::Acquire))?;
                        Ok(Update::Loaded(receipt, Box::new(detail), problems))
                    },
                );
            }
            DELETE => {
                self.delete = self.detail.as_ref().map(|(receipt, _)| receipt.clone());
                self.view = View::ConfirmDelete;
                self.status =
                    "Удалить только события этой попытки? Сводка и рекорды сохранятся".into();
            }
            CANCEL_DELETE => {
                self.delete = None;
                self.view = View::Detail;
                self.status.clear();
            }
            CONFIRM_DELETE => {
                let receipt = self
                    .delete
                    .take()
                    .expect("enabled confirmation owns receipt");
                self.request(
                    "Удаляем подробности выбранной попытки…",
                    false,
                    move |store, _| {
                        store.delete(&receipt)?;
                        // A subsequent refresh failure cannot undo an
                        // already committed deletion or revive its authority.
                        Ok(Update::Deleted(receipt, store.list()))
                    },
                );
            }
            EVENT_PREVIOUS => self.event -= 1,
            EVENT_NEXT => self.event += 1,
            PROBLEM_PREVIOUS => self.selected_problem -= 1,
            PROBLEM_NEXT => self.selected_problem += 1,
            ITEM.. => self.selected = key - ITEM,
            _ => {}
        }
        self.advance();
    }

    pub fn close(&mut self) {
        if let Some(job) = &self.job {
            job.cancel_read();
        }
        self.view = View::Closed;
        self.detail = None;
        self.problems.clear();
        self.event = 0;
        self.selected_problem = 0;
        self.delete = None;
        self.status.clear();
        self.advance();
    }

    pub fn poll(&mut self) -> bool {
        let Some(job) = &self.job else {
            return false;
        };
        let result = match job.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("Работа с разбором прервана"),
        };
        let job = self.job.take().unwrap();
        let cancelled = job.cancelled();
        // The channel already contains the outcome. Only the nonblocking
        // owner notification and worker epilogue remain before the join.
        let joined = job.thread.join();
        if cancelled {
            self.advance();
        } else {
            self.complete(if joined.is_ok() {
                result
            } else {
                Err("Работа с разбором прервана")
            });
        }
        true
    }

    fn complete(&mut self, result: Result<Update, &'static str>) {
        match result {
            Ok(Update::Listed(rows)) => {
                self.rows = rows;
                self.selected = self.selected.min(self.rows.len().saturating_sub(1));
                self.status = if self.rows.is_empty() {
                    "Сохранённых разборов нет. В старой истории сохранена только сводка".into()
                } else {
                    "Выберите попытку. Подробности открываются только для просмотра".into()
                };
            }
            Ok(Update::Saved(receipt)) => {
                self.saved = Some(receipt);
                self.status = "Разбор сохранён. Он доступен после повторного открытия".into();
            }
            Ok(Update::Loaded(receipt, detail, problems)) => {
                // Escape during a read must not reopen a dismissed panel.
                if self.view == View::List {
                    self.detail = Some((receipt, detail));
                    self.problems = problems;
                    self.event = 0;
                    self.selected_problem = 0;
                    self.view = View::Detail;
                    self.status = "Сохранённая попытка · только просмотр".into();
                }
            }
            Ok(Update::Deleted(receipt, rows)) => {
                let refreshed = rows.is_ok();
                self.rows = rows.unwrap_or_default();
                self.selected = self.selected.min(self.rows.len().saturating_sub(1));
                self.detail = None;
                self.problems.clear();
                self.event = 0;
                self.selected_problem = 0;
                self.delete = None;
                if self.saved.as_ref() == Some(&receipt) {
                    self.saved = None;
                }
                if self.opened() {
                    self.view = View::List;
                }
                self.status = if refreshed {
                    "Подробности удалены. Сводка и фиксированные рекорды сохранены".into()
                } else {
                    "Подробности удалены. Не удалось обновить список; откройте его заново".into()
                };
            }
            Err(error) => {
                self.delete = None;
                if self.view == View::ConfirmDelete {
                    self.view = View::Detail;
                }
                self.status = error.into();
            }
        }
        self.advance();
    }

    pub fn matches(&self, context: &Context) -> bool {
        self.detail
            .as_ref()
            .is_some_and(|(_, detail)| detail.context.matches(context))
    }

    pub fn finish(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel_read();
            let _ = job.thread.join();
        }
    }

    pub fn summary(&self) -> String {
        let Some((_, detail)) = &self.detail else {
            return String::new();
        };
        let r = detail.snapshot.score.results;
        let result = format!(
            "{} · {}% · попадания {} из {} · пропуски {} · лишние {} · событий {}",
            outcome(detail.snapshot.outcome),
            detail.snapshot.plan.speed,
            r.hits(),
            r.expected(),
            r.miss,
            r.wrong,
            detail.snapshot.events.len()
        );
        if detail.snapshot.plan.mode.is_game() {
            format!("Игра · {result} · исходное время, отсчёт исключён")
        } else {
            result
        }
    }

    pub fn context_label(&self, context: &Context) -> &'static str {
        if self.matches(context) {
            "Версия партии и профиль ввода совпадают · сохранённая попытка только для просмотра"
        } else {
            "Другая версия партии или профиль ввода · только просмотр, без применения к текущей партии"
        }
    }

    pub fn metric(&self, key: usize, context: &Context) -> isize {
        match key {
            0 => self.view as isize,
            1 => self.busy() as isize,
            2 => self
                .detail
                .as_ref()
                .map_or(0, |(_, d)| d.snapshot.events.len() as isize),
            3 => self.matches(context) as isize,
            4 => self.rows.len() as isize,
            5 => self.event as isize,
            6..=9 => self.detail.as_ref().map_or(-1, |(receipt, _)| {
                let start = (key - 6) * 8;
                u64::from_le_bytes(receipt.digest[start..start + 8].try_into().unwrap()) as isize
            }),
            10..=11 => self.detail.as_ref().map_or(-1, |(receipt, _)| {
                (receipt.id >> (64 * (key - 10))) as u64 as isize
            }),
            12 => self.selected_problem as isize,
            13 => self.problems.len() as isize,
            14 => (self.view == View::Exercise) as isize,
            _ => -1,
        }
    }
}

pub fn outcome(value: ReviewOutcome) -> &'static str {
    match value {
        ReviewOutcome::Completed => "Завершено",
        ReviewOutcome::Interrupted => "Прервано",
    }
}

pub fn event_label_at(event: &ReviewEvent, origin: u64) -> String {
    use pianino_preview::practice::Grade;
    let kind = match event.grade {
        Grade::Miss => "Пропуск",
        Grade::Wrong => "Лишняя атака",
        Grade::Perfect => "Точно",
        _ if event.error_ms.is_some_and(|ms| ms < 0.) => "Раньше",
        _ => "Позже",
    };
    let pitch = |n: Option<u8>| n.map_or_else(|| "—".into(), crate::desk::pitch);
    let delta = event
        .error_ms
        .map_or_else(String::new, |ms| format!(" · {ms:+.2} мс"));
    let frame = event.expected_frame.or(event.actual_frame).unwrap_or(0);
    let time = if frame >= origin {
        crate::desk::time(frame - origin)
    } else {
        format!("−{}", crate::desk::time(origin - frame))
    };
    format!(
        "{} · {kind}{delta} · ожидалось {} · сыграно {}",
        time,
        pitch(event.expected_pitch),
        pitch(event.actual_pitch)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved() -> (Receipt, Box<Detail>) {
        let detail = super::super::tests::partial();
        let bytes = detail.encode().unwrap();
        let receipt = Receipt {
            id: detail.id,
            digest: pianino_midi::project_file::sha256(&bytes),
            bytes: bytes.len() as u64,
        };
        (receipt, Box::new(detail))
    }

    #[test]
    fn dismissed_read_completion_does_not_reopen_or_restore_a_live_take() {
        let mut panel = Panel::default();
        let (receipt, detail) = saved();
        panel.view = View::List;
        let before = panel.revision;
        panel.action(27);
        panel.complete(Ok(Update::Loaded(receipt, detail, Vec::new())));
        assert_eq!(panel.view, View::Closed);
        assert!(panel.detail.is_none());
        assert!(panel.problems.is_empty());
        assert!(panel.revision > before);
        assert!(!panel.enabled(OPEN));
        assert!(!panel.enabled(DELETE));
    }

    #[test]
    fn delete_confirmation_retains_exact_receipt_and_cancel_has_no_disk_work() {
        let mut panel = Panel::default();
        let (receipt, detail) = saved();
        panel.saved = Some(receipt.clone());
        panel.view = View::List;
        panel.complete(Ok(Update::Loaded(receipt.clone(), detail, Vec::new())));
        panel.action(DELETE);
        let revision = panel.revision;
        assert_eq!(panel.delete.as_ref(), Some(&receipt));
        assert_eq!(panel.view, View::ConfirmDelete);
        panel.action(CANCEL_DELETE);
        assert_eq!(panel.view, View::Detail);
        assert!(panel.delete.is_none());
        assert_eq!(panel.saved.as_ref(), Some(&receipt));
        assert!(!panel.enabled(CONFIRM_DELETE));
        assert!(!panel.busy());
        assert!(panel.revision > revision);
        panel.action(CONFIRM_DELETE);
        assert!(!panel.busy());
        assert_eq!(panel.detail.as_ref().unwrap().0, receipt);
    }

    #[test]
    fn historical_detail_is_read_only_for_matching_and_changed_contexts() {
        let mut panel = Panel::default();
        let (receipt, detail) = saved();
        let context = detail.context.clone();
        let snapshot = detail.snapshot.clone();
        panel.view = View::List;
        panel.complete(Ok(Update::Loaded(receipt.clone(), detail, Vec::new())));
        assert!(panel.matches(&context));
        let mut changed = context;
        changed.source_digest[0] ^= 1;
        assert!(!panel.matches(&changed));
        for key in [13, SAVE, SAVED, 0x703, 0x700, 0x701, CONFIRM_DELETE] {
            assert!(!panel.enabled(key));
            panel.action(key);
        }
        assert_eq!(panel.detail.as_ref().unwrap().1.snapshot, snapshot);
        assert!(panel.enabled(CURRENT));
        panel.action(CURRENT);
        assert_eq!(panel.view, View::Closed);
        assert!(panel.detail.is_none());
        assert!(!panel.busy());
        assert!(!panel.enabled(DELETE));
    }

    #[test]
    fn pending_work_disables_new_mutations_and_deleted_receipt_cannot_return() {
        let mut panel = Panel::default();
        let (receipt, detail) = saved();
        panel.view = View::List;
        panel.complete(Ok(Update::Loaded(receipt.clone(), detail, Vec::new())));
        panel.job =
            Some(Job::spawn(false, || {}, |_| Err("controlled worker completion")).unwrap());
        assert!(!panel.enabled(DELETE));
        assert!(!panel.enabled(EVENT_NEXT));
        assert!(!panel.enabled(SAVE));
        assert!(panel.enabled(CURRENT));
        panel.finish();
        panel.action(DELETE);
        panel.saved = Some(receipt.clone());
        panel.complete(Ok(Update::Deleted(receipt, Ok(Vec::new()))));
        assert_eq!(panel.view, View::List);
        assert!(panel.saved.is_none() && panel.detail.is_none() && panel.delete.is_none());
        assert!(!panel.enabled(OPEN) && !panel.enabled(CONFIRM_DELETE));
    }

    #[test]
    fn cancelled_pending_read_cannot_reopen_a_dismissed_panel() {
        let mut panel = Panel::default();
        let (receipt, detail) = saved();
        panel.view = View::List;
        let (release, wait) = mpsc::sync_channel(1);
        let job = Job::spawn(
            true,
            || {},
            move |_| {
                wait.recv().unwrap();
                Ok(Update::Loaded(receipt, detail, Vec::new()))
            },
        )
        .unwrap();
        panel.job = Some(job);
        panel.close();
        panel.list();
        assert_eq!(panel.view, View::Closed);
        assert!(panel.busy());
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !panel.poll() {
            assert!(std::time::Instant::now() < deadline);
            thread::yield_now();
        }
        assert!(panel.detail.is_none());
        assert!(panel.status.is_empty());
        assert_eq!(panel.view, View::Closed);
    }

    #[test]
    fn profile_rebind_discards_completed_old_read_and_clears_receipts() {
        let mut panel = Panel::default();
        let root = std::env::temp_dir();
        panel.attach(Some(root.join("review-owner-a")), true);
        let (receipt, detail) = saved();
        panel.saved = Some(receipt.clone());
        panel.view = View::List;
        let (notified, received) = mpsc::sync_channel(1);
        panel.job = Some(
            Job::spawn(
                true,
                move || notified.send(()).unwrap(),
                move |_| Ok(Update::Loaded(receipt, detail, Vec::new())),
            )
            .unwrap(),
        );
        received
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        panel.attach(Some(root.join("review-owner-b")), true);
        assert_eq!(panel.view, View::Closed);
        assert!(panel.detail.is_none() && panel.saved.is_none());
        assert!(panel.rows.is_empty() && panel.status.is_empty());
        assert!(!panel.busy() && !panel.poll());
        assert_eq!(
            panel.root,
            Some(root.join("review-owner-b").join("AttemptReviews"))
        );
    }

    #[test]
    fn completed_write_is_visible_even_if_refresh_fails_and_cannot_be_deleted_twice() {
        let mut panel = Panel::default();
        let (receipt, detail) = saved();
        panel.saved = Some(receipt.clone());
        panel.view = View::List;
        panel.complete(Ok(Update::Loaded(receipt.clone(), detail, Vec::new())));
        panel.action(DELETE);
        panel.complete(Ok(Update::Deleted(receipt, Err("refresh failure"))));
        assert!(panel.status.starts_with("Подробности удалены."));
        assert!(panel.detail.is_none() && panel.saved.is_none() && panel.delete.is_none());
        assert!(panel.rows.is_empty());
        assert_eq!(panel.view, View::List);
        assert!(!panel.enabled(DELETE) && !panel.enabled(OPEN));
    }

    #[test]
    fn worker_publishes_completion_before_the_owner_notification() {
        let (notified, received) = mpsc::sync_channel(1);
        let mut panel = Panel::default();
        let (receipt, _) = saved();
        let expected = receipt.clone();
        panel.job = Some(
            Job::spawn(
                false,
                move || notified.send(()).unwrap(),
                move |_| Ok(Update::Saved(receipt)),
            )
            .unwrap(),
        );
        received.recv().unwrap();
        assert!(panel.poll());
        assert_eq!(panel.saved, Some(expected));
        assert!(!panel.busy());
    }
}
