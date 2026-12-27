//! Apply publishes a checked preview. Retry works from the last import
//! report and reopens the index, which may have changed since that import.
use super::*;
use crate::bundle::{self, Plan, Summary};
use std::sync::atomic::AtomicU64;

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Shown,
    Full,
    Import,
    Last,
    Leave,
    Prev,
    Next,
    Apply,
    Retry,
}
use Command::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Stage {
    Idle,
    Checking,
    Preview,
    Applying,
    Done,
    Error,
    Report,
    Cancelled,
}

enum Outcome {
    Prepared(Box<Plan>),
    Applied(Box<Library>, Summary),
    Retried(Box<Library>, Summary),
    Saved,
}
pub struct Transfer {
    pub stage: Stage,
    pub focus: Command,
    pub summary: Option<Summary>,
    pub offset: usize,
    pub message: String,
    pub saved: bool,
    pub retried: bool,
    pub last: bool,
    pub cancelling: bool,
    plan: Option<Plan>,
    job: Option<JoinHandle<Result<Outcome, String>>>,
    stop: Arc<AtomicBool>,
    close_requested: bool,
    owner: u64,
    generation: u64,
}
impl Transfer {
    pub(crate) fn new(last: bool) -> Self {
        Self {
            stage: Stage::Idle,
            focus: Shown,
            summary: None,
            offset: 0,
            message: String::new(),
            saved: false,
            retried: false,
            last,
            cancelling: false,
            plan: None,
            job: None,
            stop: Arc::new(AtomicBool::new(false)),
            close_requested: false,
            owner: NEXT_OWNER.fetch_add(1, Ordering::Relaxed),
            generation: 0,
        }
    }
    fn error(&mut self, message: String) {
        self.stage = Stage::Error;
        self.message = message;
        self.focus = Leave;
        self.plan = None;
        self.summary = None;
    }
    pub(crate) fn busy(&self) -> bool {
        self.job.is_some()
    }
    fn request_cancel(&mut self) {
        if self.busy() {
            self.stop.store(true, Ordering::Release);
            self.cancelling = true;
            self.focus = Leave;
        }
    }
    pub(crate) fn take_window_close(&mut self) -> bool {
        !self.busy() && std::mem::take(&mut self.close_requested)
    }
    fn cancelled(&mut self) {
        self.error(
            "Операция отменена до сохранения изменений. Предыдущие данные сохранены.".into(),
        );
        self.stage = Stage::Cancelled;
    }
}
impl Drop for Transfer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
impl Transfer {
    fn spawn(
        &mut self,
        hwnd: Handle,
        stage: Stage,
        work: impl FnOnce() -> Result<Outcome, String> + Send + 'static,
    ) -> Result<(), String> {
        // SAFETY: only this panel uses TIMER, without a callback.
        if unsafe { SetTimer(hwnd, TIMER, 50, 0) } == 0 {
            return Err("Не удалось запустить таймер проверки.".into());
        }
        match std::thread::Builder::new()
            .name("music-transfer".into())
            .spawn(work)
        {
            Ok(job) => {
                self.job = Some(job);
                self.stage = stage;
                self.generation = self.generation.wrapping_add(1);
                Ok(())
            }
            Err(_) => {
                stop_timer(hwnd);
                Err("Не удалось начать перенос.".into())
            }
        }
    }
}
pub(crate) fn stamp(panel: &Panel) -> Option<String> {
    if panel.context.is_some()
        || panel.card.is_some()
        || panel.art.editor.is_some()
        || panel.legacy.is_some()
        || panel.resume.is_some()
        || panel.writer.is_some()
        || panel.audit.is_some()
        || panel.deck.open
    {
        return None;
    }
    let t = panel.transfer.as_ref()?;
    Some(format!(
        "{}:{}:{:?}:{}:{}:{}:{:?}:{:?}",
        t.owner,
        t.generation,
        t.stage,
        t.offset,
        t.busy(),
        t.cancelling,
        panel.lib.view_stamp(),
        panel.view.visible_digest(&panel.lib),
    ))
}
pub(crate) fn enabled(app: &App, layout: &canvas::Layout, action: Command) -> bool {
    app.music.as_ref().is_some_and(|panel| {
        stamp(panel).is_some()
            && panel
                .transfer
                .as_ref()
                .is_some_and(|t| layout.transfer_actions(t).contains(&action))
    })
}
pub(crate) fn focus(app: &mut App, action: Command) {
    if let Some(t) = app.music.as_mut().and_then(|p| p.transfer.as_mut()) {
        t.focus = action;
        app.workspace.focus = None;
    }
}
pub(crate) fn invoke(hwnd: Handle, app: &mut App, action: Command) {
    let layout = app_layout(hwnd, app);
    if !enabled(app, &layout, action) {
        return;
    }
    focus(app, action);
    if let Err(error) = act(hwnd, app, action, layout.transfer_count())
        && let Some(t) = app.music.as_mut().and_then(|p| p.transfer.as_mut())
    {
        t.error(error);
    }
    invalidate(hwnd);
}
pub(super) fn metric(app: &App, p: &Panel, k: usize) -> isize {
    let Some(t) = &p.transfer else { return 0 };
    let s = t.summary.as_ref();
    match k {
        250 => 1,
        251 => t.stage as isize,
        252 => s.map_or(0, |s| s.count as isize),
        253 => s.map_or(0, |s| s.sets as isize),
        254 => s.map_or(0, |s| s.added as isize),
        255 => s.map_or(0, |s| s.existing as isize),
        256 => s.map_or(0, |s| s.conflicts as isize),
        257 => s.map_or(0, |s| s.new_sets as isize),
        258 => app.last_import.is_some() as isize,
        259 => t.saved as isize,
        260 => (t.stage == Stage::Error && !t.message.is_empty()) as isize,
        287 => s.is_some_and(Summary::incomplete) as isize,
        _ => -1,
    }
}
impl Transfer {
    fn complete(&mut self, result: Result<Outcome, String>) -> Option<(Box<Library>, Summary)> {
        let imported = match result {
            Err(e) if e == bundle::CANCELLED => {
                self.cancelled();
                None
            }
            Err(e) => {
                self.error(e);
                None
            }
            Ok(Outcome::Prepared(plan)) => {
                if self.cancelling {
                    self.cancelled();
                } else {
                    self.summary = Some(plan.summary.clone());
                    self.plan = Some(*plan);
                    self.stage = Stage::Preview;
                    self.focus = Apply;
                }
                None
            }
            Ok(Outcome::Applied(lib, s)) => {
                self.stage = Stage::Done;
                self.focus = Leave;
                self.summary = Some(s.clone());
                s.importing.then_some((lib, s))
            }
            Ok(Outcome::Retried(lib, s)) => {
                self.stage = Stage::Report;
                self.offset = 0;
                self.retried = true;
                self.focus = Apply;
                Some((lib, s))
            }
            Ok(Outcome::Saved) => {
                self.saved = true;
                self.stage = Stage::Report;
                self.focus = Leave;
                None
            }
        };
        self.cancelling = false;
        imported
    }
}
pub(super) fn tick(hwnd: Handle, app: &mut App) {
    let p = app.music.as_mut().unwrap();
    let t = p.transfer.as_mut().unwrap();
    if !t.job.as_ref().is_some_and(|j| j.is_finished()) {
        return;
    }
    stop_timer(hwnd);
    let result = t
        .job
        .take()
        .unwrap()
        .join()
        .unwrap_or_else(|_| Err("Проверка или запись прервалась.".into()));
    let imported = t.complete(result);
    if let Some((lib, s)) = imported {
        // An import can finish with fewer completed operations than its
        // preview. Both views must show the actual result, never the plan.
        t.summary = Some(s.clone());
        app.last_import = Some(s);
        t.last = true;
        let keep = p.view.selected(&p.lib);
        p.lib = *lib;
        p.rebuild(keep);
        p.focus = Archive;
    }
    invalidate(hwnd)
}
fn choose(hwnd: Handle, ci: bool, a: Command) -> Result<Option<PathBuf>, String> {
    if ci {
        let var = match a {
            Shown => "PIANINO_BUNDLE_SHOWN",
            Full => "PIANINO_BUNDLE_FULL",
            Import => "PIANINO_BUNDLE_IMPORT",
            _ => "PIANINO_BUNDLE_REPORT",
        };
        Ok(std::env::var_os(var).map(PathBuf::from))
    } else {
        document::pick_bundle(hwnd, a == Import, a == Apply)
    }
}
fn act(hwnd: Handle, app: &mut App, a: Command, n: usize) -> Result<(), String> {
    let p = app.music.as_mut().unwrap();
    let t = p.transfer.as_mut().unwrap();
    if t.busy() {
        if a == Leave {
            t.request_cancel();
        }
        return Ok(());
    }
    match a {
        Leave if !matches!(t.stage, Stage::Checking | Stage::Preview) => {
            p.transfer = None;
            p.focus = Archive;
            crate::win::data::return_from_library(hwnd, app);
        }
        Shown | Full | Import | Last | Leave => {
            stop_timer(hwnd);
            *t = Transfer::new(app.last_import.is_some());
            if a == Leave {
                return Ok(());
            }
            if a == Last {
                t.stage = Stage::Report;
                t.summary = app.last_import.clone();
                t.focus = Apply;
                return Ok(());
            }
            t.focus = a;
            let Some(path) = choose(hwnd, app.ci, a)? else {
                return Ok(());
            };
            let lib = p.lib.clone();
            let shown = (a == Shown).then(|| p.view.visible_ids(&lib));
            let stop = t.stop.clone();
            t.spawn(hwnd, Stage::Checking, move || {
                let plan = if a == Import {
                    bundle::import(&lib, path, &stop)?
                } else {
                    bundle::export(&lib, shown.as_deref(), path, &stop)?
                };
                Ok(Outcome::Prepared(Box::new(plan)))
            })?;
        }
        Prev => t.offset = t.offset.saturating_sub(n),
        Next => {
            if t.summary
                .as_ref()
                .is_some_and(|s| t.offset + n < s.rows.len())
            {
                t.offset += n
            }
        }
        Apply if t.stage == Stage::Report => {
            let Some(path) = choose(hwnd, app.ci, a)? else {
                return Ok(());
            };
            let s = t.summary.clone().unwrap();
            t.stop = Arc::new(AtomicBool::new(false));
            let stop = t.stop.clone();
            t.saved = false;
            t.spawn(hwnd, Stage::Applying, move || {
                s.save_report_cancellable(&path, &stop)?;
                Ok(Outcome::Saved)
            })?;
        }
        Apply => {
            if let Some(plan) = t.plan.take() {
                t.stop = Arc::new(AtomicBool::new(false));
                let stop = t.stop.clone();
                let mut lib = Box::new(p.lib.clone());
                let missing_info = app.ci
                    && std::env::var_os("PIANINO_CI_MISSING_INFO").as_deref()
                        == Some(std::ffi::OsStr::new("1"));
                t.spawn(hwnd, Stage::Applying, move || {
                    let s = if missing_info {
                        plan.apply_without_first_info(&mut lib, &stop)?
                    } else {
                        plan.apply_cancellable(&mut lib, &stop)?
                    };
                    Ok(Outcome::Applied(lib, s))
                })?;
            }
        }
        Retry => {
            let Some(report) = t.summary.as_ref().filter(|s| s.incomplete()) else {
                return Ok(());
            };
            let report = report.clone();
            let dir = p.lib.directory().to_path_buf();
            t.stop = Arc::new(AtomicBool::new(false));
            let stop = t.stop.clone();
            t.saved = false;
            t.spawn(hwnd, Stage::Applying, move || {
                let mut lib = Box::new(Library::open(dir)?);
                let updated = report.retry(&mut lib, &stop)?;
                Ok(Outcome::Retried(lib, updated))
            })?;
        }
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
    let t = app.music.as_mut().unwrap().transfer.as_mut().unwrap();
    let action = match msg {
        0x10 => {
            if t.busy() {
                t.close_requested = true;
                t.request_cancel();
                invalidate(hwnd);
                return true;
            }
            return false;
        }
        0x233 => {
            let _ = document::music_drop(wp);
            return true;
        }
        0x100 if lp & (1 << 30) == 0 || matches!(wp, 0x21 | 0x22 | 0x26 | 0x28) => {
            match wp {
                27 => Some(Leave),
                13 | 32 => Some(t.focus),
                0x21 | 0x26 => Some(Prev),
                0x22 | 0x28 => Some(Next),
                9 | 0x25 | 0x27 => {
                    let actions = l.transfer_actions(t);
                    if !actions.is_empty() {
                        let i = actions.iter().position(|a| *a == t.focus).unwrap_or(0);
                        // SAFETY: reads Shift on this window's input queue.
                        let back = wp == 0x25 || (wp == 9 && unsafe { GetKeyState(16) } < 0);
                        t.focus =
                            actions[(i + if back { actions.len() - 1 } else { 1 }) % actions.len()];
                    }
                    None
                }
                _ => None,
            }
        }
        0x201 => l.transfer_hit(t, lp as i16 as i32, (lp >> 16) as i16 as i32),
        0x20a => Some(if (wp >> 16) as i16 > 0 { Prev } else { Next }),
        0x100..=0x103 | 0x200..=0x20e | ime::CHARACTER => return true,
        0x104 if wp == 0x79 && lp & (1 << 29) == 0 => return true,
        _ => return false,
    };
    if let Some(a) = action
        && l.transfer_actions(t).contains(&a)
        && let Err(e) = act(hwnd, app, a, l.transfer_count())
    {
        app.music
            .as_mut()
            .unwrap()
            .transfer
            .as_mut()
            .unwrap()
            .error(e);
    }
    invalidate(hwnd);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn cancel_retains_worker_until_join_and_defers_an_ordinary_window_close_once() {
        let (release, wait) = mpsc::channel();
        let mut t = Transfer::new(false);
        let stop = t.stop.clone();
        t.stage = Stage::Applying;
        t.job = Some(std::thread::spawn(move || {
            wait.recv().unwrap();
            assert!(stop.load(Ordering::Acquire));
            Err(bundle::CANCELLED.into())
        }));
        t.close_requested = true;
        let layout = canvas::Layout::new(880, 520, 96);
        assert_eq!(layout.transfer_actions(&t), [Leave]);
        t.request_cancel();
        assert!(t.busy() && t.cancelling);
        assert!(layout.transfer_actions(&t).is_empty());
        assert!(!t.take_window_close());
        release.send(()).unwrap();
        let result = t.job.take().unwrap().join().unwrap();
        assert!(t.complete(result).is_none());
        assert_eq!(t.stage, Stage::Cancelled);
        assert!(!t.busy() && !t.cancelling);
        assert!(t.take_window_close());
        assert!(!t.take_window_close());
    }

    #[test]
    fn late_cancel_reports_completed_export_instead_of_claiming_it_was_undone() {
        let fixture = super::super::details::tests::Fixture::new();
        let path = fixture.directory.join("completed.zip");
        let mut lib = Box::new(fixture.panel.lib.clone());
        let mut t = Transfer::new(false);
        let stop = t.stop.clone();
        let plan = bundle::export(&lib, None, path.clone(), &stop).unwrap();
        let (completed, await_complete) = mpsc::channel();
        t.stage = Stage::Applying;
        t.job = Some(std::thread::spawn(move || {
            let summary = plan.apply_cancellable(&mut lib, &stop)?;
            completed.send(()).unwrap();
            Ok(Outcome::Applied(lib, summary))
        }));
        await_complete.recv().unwrap();
        let saved = fs::read(&path).unwrap();
        t.request_cancel();
        let result = t.job.take().unwrap().join().unwrap();
        assert!(t.complete(result).is_none());
        assert_eq!(t.stage, Stage::Done);
        assert!(
            t.summary
                .as_ref()
                .is_some_and(|s| !s.importing && !s.cancelled)
        );
        assert_eq!(fs::read(&path).unwrap(), saved);
    }

    #[test]
    fn completed_failure_is_not_relabelled_as_cancelled() {
        let mut t = Transfer::new(false);
        t.stage = Stage::Applying;
        t.job = Some(std::thread::spawn(|| Err("Actual write failure".into())));
        t.request_cancel();
        let result = t.job.take().unwrap().join().unwrap();
        assert!(t.complete(result).is_none());
        assert_eq!(t.stage, Stage::Error);
        assert_eq!(t.message, "Actual write failure");
    }
}
