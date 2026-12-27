//! Compact Studio controls for the same live library as «Моя музыка».
//! The background worker validates imports; the owner alone commits them.
use super::*;
pub(crate) use crate::quick_library::{Command, EditAction, EditKind, MENU, State};
use crate::quick_library::{Navigation, valid_edit};
use std::time::{Duration, Instant};

pub(crate) const FOCUS: usize = 12;
pub(in crate::win) const TIMER: usize = 60;

impl State {
    pub(in crate::win) fn new(ci: bool) -> Self {
        Self::from_directory(directory(ci))
    }

    pub(in crate::win) fn reload(&mut self, ci: bool) {
        self.reload_directory(directory(ci));
    }
}

pub(crate) fn visible(app: &App) -> bool {
    !app.book.is_home()
        && !app.book.open
        && app.book.text.is_none()
        && app.manual.is_none()
        && app.practice.as_ref().is_none_or(|t| t.panel().is_none())
        && !app.workspace.learning
        && app.settings_page.is_none()
        && !app.import_page
        && !app.game.open
        && !app.sound.open
        && app.midi.step == 0
        && !app.calibration.active()
        && !app.placement.editing()
        && app.catalog.is_none()
        && app.music.is_none()
        && app.data.is_none()
        && app.history.panel.is_none()
        && app.preferences.is_none()
        && app.appearance.panel.is_none()
        && app.piano_edit.is_none()
        && app.import.is_none()
}

pub(crate) fn enabled(app: &App, command: Command) -> bool {
    if !visible(app) {
        return false;
    }
    if command == Command::Dismiss {
        return true;
    }
    // The compact owner already defers ordinary Open through Stop and keeps
    // the selected ID/filter until publication. Playback does not forbid
    // browsing or that explicit switch; full-manager/game navigation does.
    if app.pending.is_some() {
        return false;
    }
    if matches!(command, Command::Library | Command::Performance)
        && (app.state.busy() || app.player.read().0.busy())
    {
        return false;
    }
    if command == Command::Open
        && (app.book.dirty() || app.practice.is_some() && !game::assist_available(app))
    {
        return false;
    }
    app.quick_music.enabled(command, app.loading.active())
}

pub(crate) fn help(app: &App, command: Command) -> &'static str {
    if matches!(command, Command::Library | Command::Performance)
        && (app.state.busy() || app.player.read().0.busy())
    {
        "Остановите исполнение перед переходом в библиотеку или игру."
    } else if app.loading.active() || !app.quick_music.can_open() || app.pending.is_some() {
        "Дождитесь текущей операции или отмените открытие клавишей Esc."
    } else if app.book.dirty() && command == Command::Open {
        "Сохраните правки текущей композиции перед открытием другой."
    } else if app.practice.is_some() && !game::assist_available(app) && command == Command::Open {
        "Завершите упражнение и дождитесь сохранения разбора перед сменой композиции."
    } else if app.practice.is_some() && command == Command::Library {
        "Открыть полную библиотеку. Точная локальная попытка сохранится для возврата."
    } else if app.practice.is_some() && command == Command::Performance {
        "Перейти к отдельной подготовке игрового исполнения без автоматического старта."
    } else if app.practice.is_some() {
        "Новая композиция сначала проверяется с текущими настройками и профилем. Ошибка сохраняет прежнюю попытку; успешное открытие не запускает её."
    } else if command == Command::Open && (app.state.busy() || app.player.read().0.busy()) {
        "Остановить текущую композицию и открыть выбранную без автоматического запуска. При ошибке прежняя композиция сохранится."
    } else {
        "Открыть без автоматического запуска; прежняя композиция сохранится при ошибке."
    }
}

fn run_watch(hwnd: Handle) -> Result<(), String> {
    // Owned HWND and independent timer, no callback pointers.
    (unsafe { SetTimer(hwnd, TIMER, 45, 0) } != 0)
        .then_some(())
        .ok_or_else(|| "Нет таймера списка".into())
}

fn open_selected(hwnd: Handle, app: &mut App, id: Id) -> Result<(), String> {
    let p = &app.quick_music;
    let song = p
        .library()
        .and_then(|library| library.live_song(id))
        .ok_or("Композиция больше не в списке")?
        .clone();
    let accepted = p
        .changed
        .filter(|(row, _)| *row == id)
        .map(|(_, digest)| digest);
    // Move the navigation request into the exact asynchronous load. A
    // loading notice, cancellation or later same-song retry cannot replay it.
    let performance = app.quick_music.performance_after_load.take() == Some(id);
    // Ordinary selection keeps the current Assist parameters until the exact
    // asynchronous replacement succeeds. A performance request explicitly
    // leaves the local take before opening its distinct game owner.
    if performance && !workspace::leave_for_navigation(hwnd, app) {
        return Err("Завершите текущую попытку перед сменой композиции".into());
    }
    document::open_library(
        hwnd,
        app,
        song,
        accepted,
        performance.then_some(workspace::Mode::Automatic),
    )
}

fn open(hwnd: Handle, app: &mut App) -> Result<(), String> {
    let id = app.quick_music.selected.ok_or("Выберите композицию")?;
    if app.music_link.is_some_and(|(current, _)| current == id) && !app.quick_music.needs_update() {
        return Ok(());
    }
    if app.book.dirty() {
        return Err("Сначала сохраните правки текущей композиции".into());
    }
    if app.loading.active() || app.quick_music.import.is_some() {
        return Err("Дождитесь текущей операции".into());
    }
    if app.player.read().0.busy() || app.state.busy() {
        run_watch(hwnd)?;
        app.quick_music.pending = Some((id, Instant::now()));
        super::super::action(hwnd, app, 2);
        app.quick_music.notice("Переключаем композицию…", false);
        return Ok(());
    }
    open_selected(hwnd, app, id)
}

fn start_import(hwnd: Handle, app: &mut App) -> Result<(), String> {
    if app.quick_music.library.is_none() {
        return Err("Библиотека недоступна".into());
    }
    let paths = document::pick_music(hwnd, app.ci)?;
    if paths.is_empty() {
        return Ok(());
    }
    run_watch(hwnd)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let child = cancel.clone();
    let task = std::thread::Builder::new()
        .name("quick-music-import".into())
        .spawn(move || prepare(paths, &child, |_, _| {}))
        .map_err(|_| "Не удалось запустить проверку файлов")?;
    app.quick_music.import = Some((cancel, task));
    app.quick_music
        .notice("Проверяем файлы…  Esc — отменить", false);
    Ok(())
}

fn command(hwnd: Handle, app: &mut App, cmd: Command, page: usize) -> Result<(), String> {
    use self::Command::*;
    if !enabled(app, cmd) {
        return Err(help(app, cmd).into());
    }
    if matches!(cmd, More | Dismiss) {
        let show = cmd == More && !app.quick_music.more;
        app.quick_music.dismiss_menu();
        app.quick_music.more = show;
        return Ok(());
    }
    if let Row(index) = cmd {
        if !app
            .quick_music
            .navigate(Navigation::Row(index), page, app.loading.active())
        {
            return Err("Действие сейчас недоступно".into());
        }
        app.quick_music.dismiss_menu();
        return Ok(());
    }
    if !app.quick_music.enabled(cmd, app.loading.active()) {
        return Err("Действие сейчас недоступно".into());
    }
    if cmd == Search {
        let p = &mut app.quick_music;
        p.open_editor();
        p.search_before = Some((p.query.clone(), p.selected, p.first));
        p.searching = true;
        return Ok(());
    }
    if cmd == Performance {
        app.quick_music.dismiss_menu();
        let id = app.quick_music.selected.ok_or("Выберите композицию")?;
        if app.music_link.is_some_and(|(current, _)| current == id)
            && !app.quick_music.needs_update()
        {
            if !workspace::leave_for_navigation(hwnd, app) {
                return Err("Завершите текущую попытку".into());
            }
            return game::open_direct(hwnd, app).map_err(str::to_owned);
        }
        // Hold this intent until the selected load is actually submitted.
        // Its Pending destination owns publication; never arm input here.
        app.quick_music.performance_after_load = Some(id);
        if let Err(error) = open(hwnd, app) {
            app.quick_music.performance_after_load = None;
            return Err(error);
        }
        return Ok(());
    }
    if cmd == Library {
        // Reuse the full manager for batches, folders, sets and export.
        app.quick_music.dismiss_menu();
        if !workspace::leave_for_navigation(hwnd, app) {
            return Err("Завершите текущую попытку".into());
        }
        super::open(hwnd, app);
        return if app.music.is_some() {
            Ok(())
        } else {
            Err("Остановите воспроизведение, чтобы открыть библиотеку".into())
        };
    }
    if app.quick_music.pending.is_some() || app.quick_music.import.is_some() || app.loading.active()
    {
        return Err("Дождитесь текущей операции".into());
    }
    if cmd != Remove {
        app.quick_music.remove = None;
    }
    match cmd {
        Open => {
            app.quick_music.performance_after_load = None;
            open(hwnd, app)
        }
        Import => start_import(hwnd, app),
        Favorite | Remove | Rename => {
            let p = &mut app.quick_music;
            let id = p.selected.ok_or("Выберите композицию")?;
            match cmd {
                Favorite => {
                    let yes = !p.selected_song().ok_or("Композиция не найдена")?.favorite;
                    p.library_mut()?.favorite(&[id], yes)?;
                    p.notice(
                        if yes {
                            "В избранном"
                        } else {
                            "Убрано из избранного"
                        },
                        false,
                    );
                }
                Remove if p.remove == Some(id) => {
                    p.library_mut()?.remove(&[id])?;
                    p.remove = None;
                    p.more = false;
                    p.rebuild();
                    p.notice("Убрано из списка; файл сохранён", false);
                }
                Remove => {
                    p.remove = Some(id);
                    p.menu_cursor = 2;
                    p.notice("Подтвердите удаление; файл сохранится", false);
                }
                Rename => {
                    let song = p.selected_song().ok_or("Композиция не найдена")?;
                    let pin = (song.id, song.digest, song.title.clone());
                    p.open_editor();
                    p.rename = Some(pin.2.clone());
                    p.rename_pin = Some(pin);
                }
                _ => unreachable!(),
            }
            Ok(())
        }
        Undo => {
            let p = &mut app.quick_music;
            p.library_mut()?.undo()?;
            p.rebuild();
            p.more = false;
            p.notice("Последнее удаление отменено", false);
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(in crate::win) fn tick(hwnd: Handle, app: &mut App) {
    app.quick_music.poll_import();
    if let Some((_, started)) = app.quick_music.pending {
        if !visible(app) || started.elapsed() > Duration::from_secs(10) {
            app.quick_music.finish_pending(true);
            app.quick_music.notice("Переключение отменено", true);
        } else if !app.player.read().0.busy() {
            let id = app.quick_music.finish_pending(false).expect("pending open");
            refresh(hwnd, app);
            if let Err(error) = open_selected(hwnd, app, id) {
                app.quick_music.performance_after_load = None;
                app.quick_music.notice(error, true);
            }
        }
    }
    if !update_owner::closing() && app.quick_music.take_import_close() {
        // Record a real late reader fault while its owner still exists.
        // The posted close runs all ordinary guards after this App borrow.
        notice_bridge::observe(hwnd, app);
        unsafe {
            PostMessageW(hwnd, 0x10, 0, 0);
        }
    }
    // The updater can temporarily own the synchronous close route. Keep
    // this timer and a prior ordinary intent until it can be replayed once.
    if app.quick_music.pending.is_none()
        && app.quick_music.import.is_none()
        && !app.quick_music.has_pending_import_close()
    {
        unsafe {
            KillTimer(hwnd, TIMER);
        }
    }
    invalidate(hwnd);
}

fn complete_edit(hwnd: Handle, app: &mut App) -> Result<(), String> {
    let p = &mut app.quick_music;
    match p.edit_kind().ok_or("Редактор закрыт")? {
        EditKind::Search => {
            p.finish_editor();
            p.notice(format!("Найдено: {}", p.len()), false);
        }
        EditKind::Rename => {
            let (id, digest, original) = p.rename_pin.clone().ok_or("Композиция изменилась")?;
            let text = p.rename.as_deref().unwrap_or("").trim().to_owned();
            if !valid_edit(EditKind::Rename, &text) || text.is_empty() {
                return Err("Введите название композиции.".into());
            }
            if p.selected != Some(id)
                || p.selected_song()
                    .is_none_or(|s| s.digest != digest || s.title != original)
            {
                return Err("Композиция изменилась. Отмените и откройте редактор снова.".into());
            }
            if text != original {
                p.library_mut()?.rename(id, &text)?;
                if app.music_link.is_some_and(|(current, _)| current == id) {
                    app.title = text;
                    caption(hwnd, app);
                }
            } else {
                p.library()
                    .ok_or("Библиотека недоступна")?
                    .verify_current()?;
            }
            app.quick_music.finish_editor();
            app.quick_music.rebuild();
            app.quick_music
                .notice("Название сохранено; файл не переименован", false);
        }
    }
    Ok(())
}

fn run_edit(hwnd: Handle, app: &mut App, action: EditAction) -> Result<(), String> {
    let result = match action {
        EditAction::Value => {
            app.quick_music.edit_focus = EditAction::Value;
            Ok(())
        }
        EditAction::Accept => complete_edit(hwnd, app),
        EditAction::Cancel => {
            app.quick_music.cancel_edit();
            Ok(())
        }
    };
    if let Err(error) = &result {
        app.quick_music.notice(error.clone(), true);
    }
    invalidate(hwnd);
    result
}

fn current_editor(app: &App, kind: EditKind, revision: u64) -> bool {
    visible(app)
        && !app.loading.active()
        && app.quick_music.can_open()
        && app.quick_music.edit_kind() == Some(kind)
        && app.quick_music.edit_revision() == revision
}

pub(in crate::win) fn accessibility_edit_focus(
    app: &mut App,
    kind: EditKind,
    revision: u64,
    action: EditAction,
) -> bool {
    if !current_editor(app, kind, revision) {
        return false;
    }
    app.focus = Some(FOCUS);
    app.quick_music.edit_focus = action;
    true
}

pub(in crate::win) fn accessibility_edit_value(
    app: &mut App,
    kind: EditKind,
    revision: u64,
    value: &str,
) -> bool {
    current_editor(app, kind, revision) && app.quick_music.set_edit_value(kind, value)
}

pub(in crate::win) fn accessibility_edit_action(
    hwnd: Handle,
    app: &mut App,
    kind: EditKind,
    revision: u64,
    action: EditAction,
) -> Result<(), String> {
    if !current_editor(app, kind, revision) {
        return Err("Редактор уже закрыт".into());
    }
    app.focus = Some(FOCUS);
    run_edit(hwnd, app, action)
}

pub(in crate::win) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    if msg == 0x202 && std::mem::take(&mut app.quick_music.block_release) {
        return true;
    }
    if !visible(app) {
        app.quick_music.cancel_edit();
        app.quick_music.dismiss_menu();
        return false;
    }
    let page = layout.quick_count(app);
    if page == 0 {
        return false;
    }
    let focused = app.focus == Some(FOCUS);
    let p = &mut app.quick_music;
    if p.edit_kind().is_some() {
        match msg {
            0x100 if wp == 27 => {
                let _ = run_edit(hwnd, app, EditAction::Cancel);
            }
            0x100 if wp == 9 => {
                p.edit_focus = p.edit_focus.next(unsafe { GetKeyState(16) < 0 });
                invalidate(hwnd);
            }
            0x100 if matches!(wp, 13 | 32) && (wp == 13 || p.edit_focus != EditAction::Value) => {
                if lp & (1 << 30) == 0 {
                    let action = if p.edit_focus == EditAction::Value {
                        EditAction::Accept
                    } else {
                        p.edit_focus
                    };
                    let _ = run_edit(hwnd, app, action);
                }
            }
            0x100 | 0x104 | ime::START | ime::END | ime::UPDATE => {}
            0x102 | ime::CHARACTER => {
                if p.edit_focus == EditAction::Value {
                    p.edit_char(wp as u16);
                    invalidate(hwnd);
                }
            }
            0x08 => {
                p.cancel_edit();
                p.block_release = false;
                invalidate(hwnd);
                return false;
            }
            0x201 => {
                p.block_release = true;
                let point = (lp as i16 as i32, (lp >> 16) as i16 as i32);
                if let Some(action) = layout.compact_edit_hit(point.0, point.1) {
                    let _ = run_edit(hwnd, app, action);
                }
            }
            0x202..=0x20a => {}
            _ => return false,
        }
        return true;
    }
    // The menu is modal within the compact panel. No underlying transport
    // or row receives a click while the menu is being dismissed.
    if p.more && msg == 0x100 {
        let cmd = match wp {
            27 | 0x5d | 9 => Some(Command::Dismiss),
            0x26 => {
                p.menu_cursor = (p.menu_cursor + MENU.len() - 1) % MENU.len();
                None
            }
            0x28 => {
                p.menu_cursor = (p.menu_cursor + 1) % MENU.len();
                None
            }
            13 | 32 if lp & (1 << 30) == 0 => Some(MENU[p.menu_cursor]),
            _ => return true,
        };
        if let Some(cmd) = cmd
            && let Err(error) = command(hwnd, app, cmd, page)
        {
            app.quick_music.notice(error, true);
        }
        invalidate(hwnd);
        return true;
    }
    if p.more && msg == 0x08 {
        p.dismiss_menu();
        invalidate(hwnd);
        return false;
    }
    if p.more && matches!(msg, 0x202..=0x20a | 0x102 | 0x104) {
        return true;
    }
    let hit = || {
        let mut pt = [lp as i16 as i32, (lp >> 16) as i16 as i32];
        if msg == 0x20a {
            // WM_MOUSEWHEEL coordinates are screen-relative.
            unsafe {
                ScreenToClient(hwnd, pt.as_mut_ptr());
            }
        }
        layout.compact_music_hit(app, pt[0], pt[1])
    };
    let cmd = match msg {
        0x201 | 0x203 if app.scrub_frame.is_none() && app.pressed.is_none() => {
            let target = hit();
            if app.quick_music.more {
                app.quick_music.block_release = true;
            }
            let Some(hit) = target else {
                if app.quick_music.more {
                    app.quick_music.dismiss_menu();
                    invalidate(hwnd);
                    return true;
                }
                return false;
            };
            accessibility::product_focus();
            app.focus = Some(FOCUS);
            if msg == 0x203 {
                if let Command::Row(row) = hit {
                    if !enabled(app, Command::Row(row)) {
                        return true;
                    }
                    if !app
                        .quick_music
                        .navigate(Navigation::Row(row), page, app.loading.active())
                    {
                        return true;
                    }
                    Some(Command::Open)
                } else {
                    return true;
                }
            } else {
                Some(hit)
            }
        }
        0x20a if hit().is_some() => {
            if !enabled(app, Command::Scroll) {
                return true;
            }
            let delta = ((wp >> 16) as i16 / 120).clamp(-6, 6);
            app.quick_music.first = app
                .quick_music
                .page_start(page)
                .saturating_add_signed(-isize::from(delta) * 2)
                .min(app.quick_music.len().saturating_sub(page));
            None
        }
        0x100 if focused && matches!(wp, 0x26 | 0x28 | 0x21 | 0x22) => {
            if !enabled(app, Command::Scroll) {
                return true;
            }
            let distance = if matches!(wp, 0x21 | 0x22) {
                page as isize
            } else {
                1
            };
            app.quick_music.navigate(
                Navigation::Relative(if matches!(wp, 0x26 | 0x21) {
                    -distance
                } else {
                    distance
                }),
                page,
                app.loading.active(),
            );
            None
        }
        0x100 if focused && matches!(wp, 0x24 | 0x23) => {
            if !enabled(app, Command::Scroll) {
                return true;
            }
            let navigation = if wp == 0x24 {
                Navigation::First
            } else {
                Navigation::Last
            };
            app.quick_music
                .navigate(navigation, page, app.loading.active());
            None
        }
        0x100 if focused && wp == 0x5d => Some(Command::More),
        0x100 if focused && wp == 13 && lp & (1 << 30) == 0 => Some(Command::Open),
        0x100 if wp == 27 && app.quick_music.escape_operation_or_filter() => None,
        _ => return false,
    };
    if let Some(cmd) = cmd
        && let Err(error) = command(hwnd, app, cmd, page)
    {
        app.quick_music.notice(error, true);
    }
    invalidate(hwnd);
    true
}

pub(in crate::win) fn accessibility_action(
    hwnd: Handle,
    app: &mut App,
    cmd: Command,
) -> Result<(), String> {
    let page = app_layout(hwnd, app).quick_count(app);
    if page == 0 || app.quick_music.searching || app.quick_music.rename.is_some() {
        return Err("Список сейчас недоступен".into());
    }
    if app.quick_music.more != MENU.contains(&cmd) && cmd != Command::Dismiss {
        return Err("Действие больше не показано".into());
    }
    app.focus = Some(FOCUS);
    let result = command(hwnd, app, cmd, page);
    if let Err(error) = &result {
        app.quick_music.notice(error.clone(), true);
    }
    invalidate(hwnd);
    result
}

pub(in crate::win) fn accessibility_select(app: &mut App, id: Id, page: usize) -> bool {
    if page == 0
        || !visible(app)
        || app.quick_music.more
        || app.quick_music.searching
        || app.quick_music.rename.is_some()
    {
        return false;
    }
    let Some(row) = app.quick_music.row_index(id) else {
        return false;
    };
    if !enabled(app, Command::Row(row)) {
        return false;
    }
    if !app
        .quick_music
        .navigate(Navigation::Row(row), page, app.loading.active())
    {
        return false;
    }
    app.focus = Some(FOCUS);
    true
}

pub(in crate::win) fn metric(app: &App, key: usize, lp: isize) -> isize {
    let p = &app.quick_music;
    match key {
        790 => isize::from(visible(app)),
        791 => p.len() as isize,
        792 => p.selected.unwrap_or(0) as isize,
        793 => isize::from(p.pending.is_some() || p.import.is_some()),
        794 => usize::try_from(lp)
            .ok()
            .and_then(|i| p.item(i))
            .map_or(0, |s| s.id as isize),
        // Read-only native acceptance barriers. Invoke is asynchronous;
        // observe the completed owner transition, not just a posted wake.
        795 => match p.edit_kind() {
            None => 0,
            Some(EditKind::Search) => 1,
            Some(EditKind::Rename) => 2,
        },
        796 => isize::try_from(p.edit_revision()).unwrap_or(-1),
        797 => isize::from(p.more),
        _ => -1,
    }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn ScreenToClient(hwnd: Handle, pt: *mut i32) -> i32;
}
