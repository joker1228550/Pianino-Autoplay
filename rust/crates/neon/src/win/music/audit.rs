//! Read-only report. The worker owns only a snapshot. Leaving the screen
//! drops the receiver and asks the reader to stop.
use super::*;
use crate::audit::{Report, compare};
use pianino_neon::queue_work::Task;

pub struct Audit {
    pub report: Option<Report>,
    pub offset: usize,
    pub error: String,
    job: Option<Task<Result<Report, String>>>,
}

pub(super) fn start_audit(hwnd: Handle, p: &mut Panel) -> Result<(), String> {
    let lib = p.lib.clone();
    // Repeated starts replace a single pending read-only audit. A
    // blocked OS read never makes a new worker on each click.
    let job = p
        .audit_lane
        .submit(move |stop| compare(&lib, stop))
        .map_err(|_| "Не удалось начать сравнение.")?;
    let state = Audit {
        report: None,
        offset: 0,
        error: String::new(),
        job: Some(job),
    };
    // SAFETY: music mode is exclusive with the scanner and ZIP panel.
    if unsafe { SetTimer(hwnd, TIMER, 50, 0) } == 0 {
        return Err("Таймер сравнения недоступен.".into());
    }
    p.audit = Some(state);
    p.focus = Duplicates;
    Ok(())
}
impl Audit {
    pub(super) fn tick(&mut self, hwnd: Handle) {
        let Some(result) = Task::take(&mut self.job) else {
            return;
        };
        stop_timer(hwnd);
        match result
            .map_err(|_| "Проверка прервалась.".into())
            .and_then(|value| value)
        {
            Ok(r) => self.report = Some(r),
            Err(e) => self.error = e,
        }
        invalidate(hwnd);
    }
    pub fn count(&self) -> usize {
        self.report.as_ref().map_or(0, |r| r.rows.len())
    }
}
pub(super) fn metric(p: &Panel, k: usize) -> isize {
    let Some(a) = p.audit.as_ref() else { return 0 };
    let r = a.report.as_ref();
    match k {
        270 => 1,
        271 => {
            if r.is_some() {
                2
            } else if !a.error.is_empty() {
                3
            } else {
                1
            }
        }
        272 => r.map_or(0, |r| r.checked as isize),
        273 => r.map_or(0, |r| r.groups as isize),
        274 => r.map_or(0, |r| r.members as isize),
        275 => r.map_or(0, |r| r.skipped as isize),
        276 => p.lib.songs().len() as isize,
        _ => -1,
    }
}
pub(super) fn route(
    hwnd: Handle,
    p: &mut Panel,
    l: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    use Command::{Leave, Next, Prev};
    let a = p.audit.as_mut().unwrap();
    let action = match msg {
        0x233 => {
            let _ = document::music_drop(wp);
            return true;
        }
        0x100 if lp & (1 << 30) == 0 || matches!(wp, 0x21..=0x28) => match wp {
            13 | 27 => Some(Leave),
            0x21 | 0x25 | 0x26 => Some(Prev),
            0x22 | 0x27 | 0x28 => Some(Next),
            0x24 => {
                a.offset = 0;
                None
            }
            0x23 => {
                let n = l.audit_count();
                a.offset = a.count().saturating_sub(1) / n * n;
                None
            }
            _ => None,
        },
        0x201 => l.audit_hit(a, lp as i16 as i32, (lp >> 16) as i16 as i32),
        0x20a => Some(if (wp >> 16) as i16 > 0 { Prev } else { Next }),
        0x100..=0x103 | 0x200..=0x20e | ime::CHARACTER => return true,
        0x104 if wp == 0x79 && lp & (1 << 29) == 0 => return true,
        _ => return false,
    };
    let n = l.audit_count();
    match action {
        Some(Leave) => {
            stop_timer(hwnd);
            p.audit = None;
            p.focus = Duplicates;
        }
        Some(Prev) => a.offset = a.offset.saturating_sub(n),
        Some(Next) if a.offset + n < a.count() => a.offset += n,
        _ => {}
    }
    invalidate(hwnd);
    true
}
