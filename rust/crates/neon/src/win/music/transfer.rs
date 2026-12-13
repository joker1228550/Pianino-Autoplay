//! Apply publishes a checked preview. Retry works from the last import
//! report and reopens the index, which may have changed since that import.
use super::*;
use crate::bundle::{self, Plan, Summary};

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
    plan: Option<Plan>,
    job: Option<JoinHandle<Result<Outcome, String>>>,
    stop: Arc<AtomicBool>,
}
impl Transfer {
    pub(super) fn new(last: bool) -> Self {
        Self {
            stage: Stage::Idle,
            focus: Shown,
            summary: None,
            offset: 0,
            message: String::new(),
            saved: false,
            retried: false,
            last,
            plan: None,
            job: None,
            stop: Arc::new(AtomicBool::new(false)),
        }
    }
    fn error(&mut self, message: String) {
        self.stage = Stage::Error;
        self.message = message;
        self.focus = Leave;
        self.plan = None;
        self.summary = None;
    }
}
impl Drop for Transfer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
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
                Ok(())
            }
            Err(_) => {
                stop_timer(hwnd);
                Err("Не удалось начать перенос.".into())
            }
        }
    }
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
    let imported = match result {
        Err(e) => {
            t.error(e);
            None
        }
        Ok(Outcome::Prepared(plan)) => {
            t.summary = Some(plan.summary.clone());
            t.plan = Some(*plan);
            t.stage = Stage::Preview;
            t.focus = Apply;
            None
        }
        Ok(Outcome::Applied(lib, s)) => {
            t.stage = Stage::Done;
            t.focus = Leave;
            s.importing.then_some((lib, s))
        }
        Ok(Outcome::Retried(lib, s)) => {
            t.stage = Stage::Report;
            t.offset = 0;
            t.retried = true;
            t.focus = Apply;
            Some((lib, s))
        }
        Ok(Outcome::Saved) => {
            t.saved = true;
            t.stage = Stage::Report;
            t.focus = Leave;
            None
        }
    };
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
    if t.stage == Stage::Applying {
        return Ok(());
    }
    match a {
        Leave if !matches!(t.stage, Stage::Checking | Stage::Preview) => {
            p.transfer = None;
            p.focus = Archive;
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
            t.saved = false;
            t.spawn(hwnd, Stage::Applying, move || {
                s.save_report(&path)?;
                Ok(Outcome::Saved)
            })?;
        }
        Apply => {
            if let Some(plan) = t.plan.take() {
                let mut lib = Box::new(p.lib.clone());
                let missing_info = app.ci
                    && std::env::var_os("PIANINO_CI_MISSING_INFO").as_deref()
                        == Some(std::ffi::OsStr::new("1"));
                t.spawn(hwnd, Stage::Applying, move || {
                    let s = if missing_info {
                        plan.apply_without_first_info(&mut lib)?
                    } else {
                        plan.apply(&mut lib)?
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
        0x10 => return t.stage == Stage::Applying,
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
