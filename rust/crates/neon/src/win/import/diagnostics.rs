//! A rejected plan remains rejected. Its bounded, typed report is a separate
//! outcome, displayed read-only without exposing arbitrary worker stdout.
use super::*;
use pianino_neon::migration_diagnostics::{OUTPUT_LIMIT, PAGE_LINES, Report};
use std::{os::windows::process::CommandExt, process::Command, thread::JoinHandle};

pub(super) enum Outcome {
    Preview(String),
    Blocked(Report),
}
pub(super) type Job = JoinHandle<Result<Outcome, String>>;

pub(super) fn spawn(exe: PathBuf, args: Vec<OsString>) -> Result<Job, String> {
    if !args.iter().any(|s| s == "--plan")
        || args.iter().any(|s| s == "--stage" || s == "--stage-once")
    {
        return Err(BAD.into());
    }
    std::thread::Builder::new()
        .name("profile-plan-check".into())
        .spawn(move || {
            let out = Command::new(exe)
                .args(args)
                .creation_flags(0x08000000)
                .output()
                .map_err(|_| BAD)?;
            if out.stdout.len() > OUTPUT_LIMIT || out.stderr.len() > 64 * 1024 {
                return Err(BAD.into());
            }
            let text = String::from_utf8(out.stdout).map_err(|_| BAD)?;
            if out.status.success() {
                return Ok(Outcome::Preview(text));
            }
            if !out.stderr.is_empty() {
                return Err(BAD.into());
            }
            Report::from_blocked_output(out.status.code(), &text)
                .map(Outcome::Blocked)
                .map_err(Into::into)
        })
        .map_err(|_| BAD.into())
}

pub(super) struct View {
    report: Report,
    lines: Vec<String>,
    page: usize,
    open: bool,
}
impl View {
    fn pages(&self) -> usize {
        self.lines.len().div_ceil(PAGE_LINES).max(1)
    }
    fn visible(&self) -> &[String] {
        let start = self.page * PAGE_LINES;
        &self.lines[start.min(self.lines.len())..(start + PAGE_LINES).min(self.lines.len())]
    }
}

impl Panel {
    pub(super) fn rejected_plan(&mut self, report: Report) {
        self.reset();
        let lines = report.display_lines();
        self.diagnostics = Some(View {
            report,
            lines,
            page: 0,
            open: false,
        });
        self.failed = true;
        self.show_report_summary();
        self.focus = 11;
    }
    fn show_report_summary(&mut self) {
        let Some(view) = &self.diagnostics else {
            return;
        };
        self.note = "Копия не создана. Откройте причины отказа.".into();
        self.detail = view.report.summary();
    }
    pub fn has_diagnostics(&self) -> bool {
        self.diagnostics.is_some() && self.tab == 0 && !self.draft
    }
    pub fn diagnostics_open(&self) -> bool {
        self.has_diagnostics() && self.diagnostics.as_ref().is_some_and(|v| v.open)
    }
    pub fn diagnostic_lines(&self) -> &[String] {
        self.diagnostics.as_ref().map_or(&[], View::visible)
    }
    pub(super) fn diagnostic_enabled(&self, key: usize) -> bool {
        self.diagnostics.as_ref().is_some_and(|v| match key {
            9 => true,
            22 => v.page > 0,
            23 => v.page + 1 < v.pages(),
            _ => false,
        })
    }
    pub(super) fn report_action(&mut self, key: usize) {
        let Some(view) = &mut self.diagnostics else {
            return;
        };
        match key {
            11 => view.open = true,
            22 if view.page > 0 => view.page -= 1,
            23 if view.page + 1 < view.pages() => view.page += 1,
            9 => view.open = false,
            _ => return,
        }
        self.epoch = self.epoch.wrapping_add(1);
        if view.open {
            self.note = format!(
                "Причины отказа · страница {} из {}",
                view.page + 1,
                view.pages()
            );
            self.detail = view.visible().join("\n");
            if key == 11
                || key == 22 && view.page == 0
                || key == 23 && view.page + 1 == view.pages()
            {
                self.focus = 9;
            }
        } else {
            self.show_report_summary();
            self.focus = 11;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_neon::migration_diagnostics::{Component, Index, Record, Source};

    #[test]
    fn rejected_report_navigation_never_authorizes_copy_and_preserves_all_details() {
        let report = Report {
            index: Index::Ready,
            notes: Vec::new(),
            records: (1..=3).map(|n| Record {
                id: format!("{n:032x}"),
                source: Some(Source { bytes: 90 + n, sha256: "a".repeat(64), notes: 3 }),
                problems: if n == 3 { vec![] } else {
                    vec![(Component::Original, "Не найден точный исходный MIDI; встроенный поток не заменяет оригинальный файл.".into()),
                         (Component::Metadata, "Сведения или обложка отсутствуют.".into())]
                },
            }).collect(),
        };
        let expected = report.display_lines();
        let mut panel = Panel {
            plan: Some("f".repeat(64)),
            ..Panel::default()
        };
        panel.rejected_plan(report);
        assert!(!panel.ready() && !panel.has_copy() && panel.failed);
        assert_eq!(panel.id(11), "import.diagnostics.open");
        panel.report_action(11);
        let mut seen = Vec::new();
        loop {
            assert!(!panel.ready() && !panel.visible(10) && !panel.enabled(10));
            assert_eq!(
                (0..43).filter(|k| panel.visible(*k)).collect::<Vec<_>>(),
                [9, 22, 23]
            );
            assert!(panel.detail.contains(&panel.diagnostic_lines()[0]));
            seen.extend_from_slice(panel.diagnostic_lines());
            if !panel.enabled(23) {
                break;
            }
            panel.report_action(23);
        }
        assert_eq!(seen, expected);
        assert_eq!(panel.focus, 9);
        while panel.enabled(22) {
            panel.report_action(22);
        }
        assert_eq!(panel.diagnostic_lines(), &expected[..PAGE_LINES]);
        panel.report_action(9);
        assert!(!panel.diagnostics_open() && !panel.ready());
        assert!(panel.detail.contains("готовы: 1"));
        assert_eq!(panel.focus, 11);
    }
}
