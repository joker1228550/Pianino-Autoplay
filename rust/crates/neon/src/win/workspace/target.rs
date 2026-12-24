//! Session-only selection owner. Never stores an HWND in a profile, starts
//! playback, changes foreground or emits input.
use super::*;
use pianino_neon::acapella::input::windows::{Selection, selectable_windows};

const TIMER: usize = 0x57544754;

#[derive(Default)]
pub(crate) struct State {
    selected: Option<Selection>,
    label: Option<String>,
    armed: bool,
}

impl State {
    pub(crate) fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    pub(in crate::win) fn replace(
        &mut self,
        hwnd: Handle,
        next: Option<Selection>,
    ) -> Result<(), String> {
        drop(self.take(hwnd));
        if let Some(next) = next {
            if !next.available() {
                return Err("Выбранное окно больше недоступно.".into());
            }
            // SAFETY: unique owner timer, no callback; only active with a
            // remembered selection. Never polls inside rendering.
            self.armed = unsafe { SetTimer(hwnd, TIMER, 1000, 0) } != 0;
            if !self.armed {
                return Err("Не удалось включить проверку выбранного окна.".into());
            }
            self.label = Some(next.label());
            self.selected = Some(next);
        }
        Ok(())
    }

    pub(in crate::win) fn take(&mut self, hwnd: Handle) -> Option<Selection> {
        if self.armed {
            unsafe { KillTimer(hwnd, TIMER) };
            self.armed = false;
        }
        self.label = None;
        self.selected.take()
    }
}

pub(super) fn choose(hwnd: Handle, app: &mut App) -> Result<(), String> {
    if app.ci {
        return Err("Реальные окна не выбираются в автоматическом тесте.".into());
    }
    let rows = selectable_windows()?;
    let mut labels = vec!["Сбросить выбор".into()];
    labels.extend(rows.iter().map(Selection::label));
    let selected = app.workspace_target.selected.as_ref().and_then(|old| {
        rows.iter()
            .position(|row| row.same_window(old))
            .map(|index| index + 1)
    });
    // If nothing exists, clear the old selection without substituting a
    // different process.
    if rows.is_empty() {
        app.workspace_target.replace(hwnd, None)?;
        return Err("Не найдено видимое окно Majestic/GTA V/alt:V.".into());
    }
    let Some(index) = game::acapella::picker::choose(hwnd, &labels, selected)? else {
        return Ok(());
    };
    let next = index.checked_sub(1).and_then(|i| rows.get(i)).cloned();
    app.workspace_target.replace(hwnd, next)
}

pub(in crate::win) fn sync(hwnd: Handle, app: &mut App, msg: u32, wp: usize) -> bool {
    if !enabled(hwnd) || !(msg == 0x07 || (msg == 0x113 && wp == TIMER)) {
        return false;
    }
    if app
        .workspace_target
        .selected
        .as_ref()
        .is_some_and(|s| !s.available())
    {
        drop(app.workspace_target.take(hwnd));
        invalidate(hwnd);
        return true;
    }
    false
}
