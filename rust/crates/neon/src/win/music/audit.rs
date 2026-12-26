//! Read-only groups from one immutable scan. Leaving drops its reader task;
//! opening a group never reloads, selects, merges or plays a library entry.
use super::*;
use crate::audit::{Group, Report, compare};
use pianino_neon::queue_work::Task;
use std::sync::atomic::AtomicU64;

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Back,
    Previous,
    Next,
    Group(usize),
}

pub struct Audit {
    pub report: Option<Report>,
    pub offset: usize,
    pub error: String,
    pub focus: Access,
    pub selected: Option<usize>,
    group: Option<usize>,
    overview_offset: usize,
    owner: u64,
    generation: u64,
    job: Option<Task<Result<Report, String>>>,
}

impl Audit {
    fn new(job: Option<Task<Result<Report, String>>>) -> Self {
        Self {
            report: None,
            offset: 0,
            error: String::new(),
            focus: Access::Back,
            selected: None,
            group: None,
            overview_offset: 0,
            owner: NEXT_OWNER.fetch_add(1, Ordering::Relaxed),
            generation: 0,
            job,
        }
    }

    #[cfg(test)]
    pub(crate) fn ready(report: Report) -> Self {
        let mut a = Self::new(None);
        a.receive(report);
        a
    }

    fn receive(&mut self, report: Report) {
        if !report.details.is_empty() {
            self.selected = Some(0);
            self.focus = Access::Group(0);
        }
        self.report = Some(report);
        self.generation = self.generation.wrapping_add(1);
    }

    pub(super) fn tick(&mut self, hwnd: Handle) {
        let Some(result) = Task::take(&mut self.job) else {
            return;
        };
        stop_timer(hwnd);
        match result
            .map_err(|_| "Проверка прервалась.".into())
            .and_then(|value| value)
        {
            Ok(r) => self.receive(r),
            Err(e) => {
                self.error = e;
                self.generation = self.generation.wrapping_add(1);
            }
        }
        invalidate(hwnd);
    }

    pub fn group(&self) -> Option<(usize, &Group)> {
        let index = self.group?;
        Some((index, self.report.as_ref()?.details.get(index)?))
    }

    pub fn count(&self) -> usize {
        if let Some((_, group)) = self.group() {
            return group.members.len();
        }
        self.report.as_ref().map_or(0, |r| {
            if r.details.is_empty() {
                r.rows.len()
            } else {
                r.details.len() + r.rows.len().saturating_sub(r.members)
            }
        })
    }

    pub fn row_title(&self, index: usize) -> Option<String> {
        if let Some((_, group)) = self.group() {
            let s = group.members.get(index)?;
            let kind = s.path.extension().unwrap_or_default().to_string_lossy();
            return Some(format!("№{} · {} · {}", s.id, s.title, kind));
        }
        let r = self.report.as_ref()?;
        if let Some(group) = r.details.get(index) {
            return Some(group.title(index));
        }
        let row = if r.details.is_empty() {
            index
        } else {
            r.members + index.checked_sub(r.details.len())?
        };
        r.rows.get(row).cloned()
    }

    pub fn row_path(&self, index: usize) -> Option<&std::path::Path> {
        self.group()?.1.members.get(index).map(|s| s.path.as_path())
    }

    pub fn is_group_row(&self, index: usize) -> bool {
        self.group.is_none()
            && self
                .report
                .as_ref()
                .is_some_and(|r| index < r.details.len())
    }

    /// True means leave this report. Other changes stay within the snapshot.
    fn navigate(&mut self, action: Access, page: usize) -> bool {
        let page = page.max(1);
        match action {
            Access::Back if self.group.take().is_some() => {
                self.offset = self.overview_offset;
                self.focus = self.selected.map_or(Access::Back, Access::Group);
                self.generation = self.generation.wrapping_add(1);
            }
            Access::Back => return true,
            Access::Group(index) if self.is_group_row(index) => {
                self.selected = Some(index);
                self.overview_offset = self.offset;
                self.group = Some(index);
                self.offset = 0;
                self.focus = Access::Back;
                self.generation = self.generation.wrapping_add(1);
            }
            Access::Previous => self.offset = self.offset.saturating_sub(page),
            Access::Next if self.offset + page < self.count() => self.offset += page,
            _ => {}
        }
        if matches!(action, Access::Previous | Access::Next) {
            self.page_focus(page);
        }
        false
    }

    fn page_focus(&mut self, page: usize) {
        if self.group.is_some() {
            return;
        }
        let end = (self.offset + page.max(1)).min(self.count());
        let selected = self
            .selected
            .filter(|index| (self.offset..end).contains(index));
        if let Some(index) = selected.or_else(|| (self.offset..end).find(|i| self.is_group_row(*i)))
        {
            self.selected = Some(index);
            self.focus = Access::Group(index);
        } else {
            self.focus = Access::Back;
        }
    }

    fn move_group(&mut self, forward: bool, page: usize) {
        let Some(r) = self.report.as_ref().filter(|r| !r.details.is_empty()) else {
            return;
        };
        if self.group.is_some() {
            return;
        }
        let current = self.selected.unwrap_or(0);
        let next = if forward {
            (current + 1).min(r.details.len() - 1)
        } else {
            current.saturating_sub(1)
        };
        self.selected = Some(next);
        self.focus = Access::Group(next);
        if !(self.offset..self.offset + page.max(1)).contains(&next) {
            self.offset = next / page.max(1) * page.max(1);
        }
    }
}

pub(super) fn start_audit(hwnd: Handle, p: &mut Panel) -> Result<(), String> {
    let lib = p.lib.clone();
    let job = p
        .audit_lane
        .submit(move |stop| compare(&lib, stop))
        .map_err(|_| "Не удалось начать сравнение.")?;
    // SAFETY: music mode is exclusive with the scanner and ZIP panel.
    if unsafe { SetTimer(hwnd, TIMER, 50, 0) } == 0 {
        return Err("Таймер сравнения недоступен.".into());
    }
    p.audit = Some(Audit::new(Some(job)));
    p.focus = Duplicates;
    Ok(())
}

pub(crate) fn stamp(p: &Panel) -> Option<String> {
    if p.context.is_some()
        || p.card.is_some()
        || p.art.editor.is_some()
        || p.picker.is_some()
        || p.transfer.is_some()
        || p.legacy.is_some()
        || p.resume.is_some()
        || p.deck.open
    {
        return None;
    }
    let a = p.audit.as_ref()?;
    Some(format!(
        "{}:{}:{:?}:{}",
        a.owner, a.generation, a.group, a.offset
    ))
}

pub(crate) fn enabled(p: &Panel, l: &canvas::Layout, action: Access) -> bool {
    stamp(p).is_some()
        && p.audit
            .as_ref()
            .is_some_and(|a| l.audit_actions(a).contains(&action))
}

pub(crate) fn invoke(hwnd: Handle, p: &mut Panel, l: &canvas::Layout, action: Access) {
    if !enabled(p, l, action) {
        return;
    }
    let a = p.audit.as_mut().unwrap();
    if a.navigate(action, l.audit_count(a)) {
        stop_timer(hwnd);
        p.audit = None;
        p.focus = Duplicates;
    }
    invalidate(hwnd);
}

pub(crate) fn focus(p: &mut Panel, action: Access) {
    if let Some(a) = &mut p.audit {
        a.focus = action;
        if let Access::Group(index) = action {
            a.selected = Some(index);
        }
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
    let a = p.audit.as_mut().unwrap();
    let page = l.audit_count(a);
    let action = match msg {
        0x233 => {
            let _ = document::music_drop(wp);
            return true;
        }
        0x100 if lp & (1 << 30) == 0 || matches!(wp, 0x21..=0x28) => match wp {
            27 => Some(Access::Back),
            13 | 0x20 => Some(a.focus),
            0x21 | 0x25 => Some(Access::Previous),
            0x22 | 0x27 => Some(Access::Next),
            0x26 | 0x28 if a.group.is_none() => {
                a.move_group(wp == 0x28, page);
                None
            }
            0x26 => Some(Access::Previous),
            0x28 => Some(Access::Next),
            0x24 => {
                a.offset = 0;
                a.page_focus(page);
                None
            }
            0x23 => {
                a.offset = a.count().saturating_sub(1) / page * page;
                a.page_focus(page);
                None
            }
            9 => {
                let actions = l.audit_actions(a);
                let current = actions.iter().position(|x| *x == a.focus).unwrap_or(0);
                // SAFETY: reads the current thread's keyboard state only.
                let next = if unsafe { GetKeyState(16) } < 0 {
                    (current + actions.len() - 1) % actions.len()
                } else {
                    (current + 1) % actions.len()
                };
                a.focus = actions[next];
                if let Access::Group(index) = a.focus {
                    a.selected = Some(index);
                }
                None
            }
            _ => None,
        },
        0x201 => l.audit_hit(a, lp as i16 as i32, (lp >> 16) as i16 as i32),
        0x20a => Some(if (wp >> 16) as i16 > 0 {
            Access::Previous
        } else {
            Access::Next
        }),
        0x100..=0x103 | 0x200..=0x20e | ime::CHARACTER => return true,
        0x104 if wp == 0x79 && lp & (1 << 29) == 0 => return true,
        _ => return false,
    };
    if let Some(action) = action {
        invoke(hwnd, p, l, action);
    }
    invalidate(hwnd);
    true
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::audit::Member;

    pub(crate) fn report(groups: usize) -> Report {
        let mut r = Report::default();
        for index in 0..groups {
            r.details.push(Group {
                legacy: false,
                members: (0..3)
                    .map(|i| Member {
                        id: (index * 3 + i + 1) as Id,
                        title: format!("Original {index}-{i}"),
                        path: std::path::PathBuf::from(format!("original-{index}-{i}.mid")),
                        digest: [i as u8; 32],
                    })
                    .collect(),
            });
        }
        r.groups = groups;
        r.members = groups * 3;
        r.checked = r.members;
        r.rows = vec!["legacy flat row".into(); r.members];
        r
    }

    #[test]
    fn group_return_restores_overview_page_and_exact_selected_group() {
        let mut a = Audit::ready(report(10));
        for _ in 0..7 {
            a.move_group(true, 3);
        }
        assert_eq!((a.selected, a.offset), (Some(7), 6));
        assert!(!a.navigate(Access::Group(7), 3));
        assert_eq!((a.group().unwrap().0, a.offset, a.count()), (7, 0, 3));
        assert!(a.row_title(0).unwrap().contains("Original 7-0"));
        assert_eq!(
            a.row_path(0).unwrap(),
            std::path::Path::new("original-7-0.mid")
        );
        assert!(!a.navigate(Access::Back, 3));
        assert!(a.group().is_none());
        assert_eq!(
            (a.selected, a.offset, a.focus),
            (Some(7), 6, Access::Group(7))
        );
        assert!(a.navigate(Access::Back, 3));
    }

    #[test]
    fn missing_groups_and_skipped_rows_never_become_group_commands() {
        let mut r = report(1);
        r.skipped = 1;
        r.rows
            .extend(["Не удалось сравнить".into(), "missing source".into()]);
        let mut a = Audit::ready(r);
        assert_eq!(a.count(), 3);
        assert_eq!(a.row_title(2).as_deref(), Some("missing source"));
        assert!(!a.is_group_row(1));
        assert!(!a.navigate(Access::Group(1), 3));
        assert!(a.group().is_none());
        let a = Audit::ready(Report {
            rows: vec!["Нет совпадений".into()],
            ..Report::default()
        });
        assert_eq!(a.count(), 1);
        assert!(!a.is_group_row(0));
    }

    #[test]
    fn page_navigation_focuses_a_visible_group_and_arrow_continues_there() {
        let mut a = Audit::ready(report(10));
        assert!(!a.navigate(Access::Next, 3));
        assert_eq!(
            (a.offset, a.selected, a.focus),
            (3, Some(3), Access::Group(3))
        );
        a.move_group(true, 3);
        assert_eq!((a.offset, a.selected), (3, Some(4)));
        a.navigate(Access::Group(4), 3);
        a.navigate(Access::Back, 3);
        assert_eq!((a.offset, a.selected), (3, Some(4)));
    }
}
