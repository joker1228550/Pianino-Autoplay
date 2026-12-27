//! U05 links retain its scope and the underlying editor. Entering another
//! operation revokes cache consent; each destination keeps its own review.
use super::*;
use crate::win::{browser_window, import, music, sync_layer};
use crate::{canvas::Layout, catalog::SourceId};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Menu {
    #[default]
    None,
    Related,
    Browser,
}

impl Menu {
    pub fn actions(self) -> &'static [Hit] {
        match self {
            Self::None => &[],
            Self::Related => &[Hit::Backup, Hit::Migrate, Hit::Browser],
            Self::Browser => &[Hit::BrowserOnline, Hit::BrowserVirtual],
        }
    }

    pub fn contains(self, hit: Hit) -> bool {
        hit == Hit::Back || self.actions().contains(&hit)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Child {
    Backup,
    Migration,
}

pub(crate) fn child_context(app: &App) -> Option<&'static str> {
    match app.data.as_ref()?.child? {
        Child::Backup => app.music.as_ref().map(|_| "music"),
        Child::Migration => app.import.as_ref().map(|_| "import"),
    }
}

pub(super) fn handles(hit: Hit) -> bool {
    matches!(
        hit,
        Hit::Related
            | Hit::Backup
            | Hit::Migrate
            | Hit::Browser
            | Hit::BrowserOnline
            | Hit::BrowserVirtual
    )
}

pub(super) fn activate(hwnd: Handle, app: &mut App, hit: Hit) {
    let Some(panel) = &mut app.data else {
        return;
    };
    if panel.busy() || panel.child.is_some() {
        return;
    }
    panel.focus = hit;
    let result = match hit {
        Hit::Related => panel.invalidate_plan().map(|()| {
            panel.menu = Menu::Related;
            panel.focus = Hit::Backup;
            panel.note = "Каждая операция имеет собственный план. Для очистки после возврата потребуется новый расчёт.".into();
        }),
        Hit::Browser => {
            panel.menu = Menu::Browser;
            panel.focus = Hit::BrowserOnline;
            panel.note = "Выберите уже открытое окно сайта. Переход не загружает страницу и не запускает очистку.".into();
            Ok(())
        }
        Hit::Back => {
            panel.focus = match panel.menu {
                Menu::Browser => { panel.menu = Menu::Related; Hit::Browser }
                Menu::Related => { panel.menu = Menu::None; Hit::Related }
                Menu::None => return,
            };
            Ok(())
        }
        Hit::Backup => {
            if music::open_data_archive(hwnd, app) {
                app.data.as_mut().unwrap().child = Some(Child::Backup);
                sync_layer(hwnd, app);
                invalidate(hwnd);
                return;
            }
            Err("Операции библиотеки сейчас недоступны. Завершите текущую задачу или репетицию и закройте уже открытую библиотеку.".into())
        }
        Hit::Migrate => {
            if app.import.is_some() {
                Err("Предыдущий перенос уже открыт. Завершите его перед созданием нового плана.".into())
            } else {
                import::open(app);
                app.data.as_mut().unwrap().child = Some(Child::Migration);
                sync_layer(hwnd, app);
                invalidate(hwnd);
                return;
            }
        }
        Hit::BrowserOnline | Hit::BrowserVirtual => browser_window::focus_cache(
            hwnd,
            if hit == Hit::BrowserOnline { SourceId::OnlineSequencer } else { SourceId::VirtualPiano },
        ),
        _ => return,
    };
    let panel = app.data.as_mut().unwrap();
    if let Err(error) = result {
        // A destination refusal leaves the captured storage scope available;
        // it is not a failed deletion and must not erase its accounting.
        panel.note = error;
    }
    invalidate(hwnd);
}

fn returned(hwnd: Handle, app: &mut App, child: Child, focus: Hit) {
    let Some(panel) = &mut app.data else {
        return;
    };
    if panel.child != Some(child) {
        return;
    }
    panel.child = None;
    if let Err(error) = panel.invalidate_plan() {
        panel.fail(error);
    }
    panel.menu = Menu::Related;
    panel.focus = focus;
    panel.note =
        "Область, категории и поиск сохранены. Перед очисткой снова рассчитайте состав плана."
            .into();
    app.hover = None;
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

pub(crate) fn return_from_library(hwnd: Handle, app: &mut App) {
    if !app
        .data
        .as_ref()
        .is_some_and(|p| p.child == Some(Child::Backup))
    {
        return;
    }
    music::close(hwnd, app);
    if app.music.is_none() {
        returned(hwnd, app, Child::Backup, Hit::Backup);
    }
}

pub(crate) fn return_from_migration(hwnd: Handle, app: &mut App) {
    if app.import.is_none() {
        returned(hwnd, app, Child::Migration, Hit::Migrate);
    }
}

pub(super) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &Layout,
    message: u32,
    wp: usize,
    lp: isize,
) -> Option<isize> {
    let child = app.data.as_ref()?.child?;
    let handled = match child {
        Child::Backup => music::route(hwnd, app, layout, message, wp, lp).then_some(0),
        Child::Migration => import::route(hwnd, app, layout, message, wp, lp),
    };
    // Hidden panels never receive an unconsumed key, drop or pointer event.
    // Their independent completion timers still use the ordinary owner path.
    handled.or_else(|| {
        matches!(message, 0x100..=0x109 | 0x10d..=0x10f | 0x200..=0x20e | 0x233).then_some(0)
    })
}
