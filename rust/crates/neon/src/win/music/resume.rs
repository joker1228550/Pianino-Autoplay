//! Both visible entry points retain one displayed choice. Only Refresh reads
//! a newer global position; neither opening nor Back calls the transport.
use super::*;
use crate::session::Request;
pub use crate::session::view::{Access, Action as ResumeAction, Origin, Pane};
use ResumeAction::*;

pub(crate) fn pane(app: &App, origin: Origin) -> Option<&Pane> {
    match origin {
        Origin::Library => {
            let panel = app.music.as_ref()?;
            panel
                .resume
                .as_ref()
                .filter(|pane| pane.directory() == panel.lib.directory())
        }
        Origin::Versions => {
            if app.music.is_some() || app.history.panel.as_ref()?.name.is_some() {
                return None;
            }
            app.history.resume.as_deref()
        }
    }
    .filter(|pane| pane.origin == origin)
}

fn pane_mut(app: &mut App, origin: Origin) -> Option<&mut Pane> {
    match origin {
        Origin::Library => {
            let panel = app.music.as_mut()?;
            panel
                .resume
                .as_mut()
                .filter(|pane| pane.directory() == panel.lib.directory())
        }
        Origin::Versions => {
            if app.music.is_some() || app.history.panel.as_ref()?.name.is_some() {
                return None;
            }
            app.history.resume.as_deref_mut()
        }
    }
    .filter(|pane| pane.origin == origin)
}

pub(crate) fn current(app: &App) -> Option<&Pane> {
    pane(app, Origin::Library).or_else(|| pane(app, Origin::Versions))
}

pub(in crate::win) fn metric(app: &App, key: usize) -> isize {
    let view = current(app);
    match key {
        281 => isize::from(view.is_some()),
        282 => view
            .and_then(|pane| pane.song)
            .map_or(0, |song| song.id as isize),
        283 => view
            .and_then(|pane| pane.song)
            .map_or(0, |song| song.frame as isize),
        284 => isize::from(view.is_some_and(|pane| pane.pin.is_some())),
        285 => isize::from(view.map_or_else(
            || app.music.as_ref().is_some_and(|panel| panel.error),
            |pane| pane.error,
        )),
        1190 => view.map_or(0, |pane| match pane.origin {
            Origin::Library => 1,
            Origin::Versions => 2,
        }),
        1191 => view.map_or(0, |pane| pane.identity() as isize),
        1192 => isize::from(view.is_some_and(|pane| pane.blocked.is_some())),
        _ => -1,
    }
}

pub(super) fn show(app: &mut App) -> Result<(), String> {
    show_origin(app, Origin::Library)
}

pub(in crate::win) fn show_versions(app: &mut App) -> Result<(), String> {
    if app.music.is_some()
        || app
            .history
            .panel
            .as_ref()
            .is_none_or(|panel| panel.name.is_some())
    {
        return Err("Завершите ввод названия версии перед возвратом к работе.".into());
    }
    show_origin(app, Origin::Versions)
}

fn show_origin(app: &mut App, origin: Origin) -> Result<(), String> {
    let directory = match origin {
        Origin::Library => app
            .music
            .as_ref()
            .ok_or("Панель библиотеки закрыта.")?
            .lib
            .directory()
            .to_owned(),
        Origin::Versions => {
            directory(app.ci).ok_or("Папка музыки недоступна. Проверьте профиль Windows.")?
        }
    };
    let (view, store) = Pane::load(
        origin,
        directory,
        app.history.store(),
        document::ready_to_change(app).err(),
    )?;
    match origin {
        Origin::Library => {
            let panel = app.music.as_mut().ok_or("Панель библиотеки закрыта.")?;
            panel.notice(view.message.clone(), view.error);
            panel.resume = Some(view);
        }
        Origin::Versions => app.history.enter_resume(view)?,
    }
    // An explicit view/Refresh adopts this revision for later guarded writes.
    // It does not save either the session or a recovery image.
    if app.history.session.is_some() {
        app.history.session = Some(Ok(store));
    }
    app.hover = None;
    app.focus = None;
    app.workspace.focus = None;
    app.workspace.hover = None;
    accessibility::product_focus();
    Ok(())
}

pub(in crate::win) fn notice(app: &mut App, text: impl Into<String>, error: bool) {
    let text = text.into();
    if let Some(panel) = app.music.as_mut().filter(|panel| panel.resume.is_some()) {
        panel.resume.as_mut().unwrap().notice(text.clone(), error);
        panel.notice(text, error);
    } else if let Some(pane) = app.history.resume.as_mut() {
        pane.notice(text, error);
    }
}

pub(in crate::win) fn matches_session(
    app: &App,
    request: Access,
    directory: &Path,
    choice: crate::session::Choice,
) -> bool {
    pane(app, request.origin).is_some_and(|pane| pane.matches_session(request, directory, choice))
}

pub(in crate::win) fn complete(hwnd: Handle, app: &mut App, origin: Origin) {
    match origin {
        Origin::Library => close(hwnd, app),
        Origin::Versions => {
            app.history.resume = None;
            app.history.panel = None;
            app.hover = None;
            app.focus = None;
            app.shifts = 0;
            sync_layer(hwnd, app);
        }
    }
}

fn leave(hwnd: Handle, app: &mut App, request: Access) {
    match request.origin {
        Origin::Library => {
            let panel = app.music.as_mut().unwrap();
            panel.resume = None;
            panel.focus = Session;
        }
        Origin::Versions => {
            // Keep the original Panel itself: selection, independent viewport,
            // focused row, message and name state are not reconstructed.
            app.history.return_resume(request);
        }
    }
    app.hover = None;
    app.workspace.focus = None;
    app.workspace.hover = None;
    accessibility::product_focus();
    sync_layer(hwnd, app);
}

fn act(hwnd: Handle, app: &mut App, request: Access) -> Result<(), String> {
    let view = pane(app, request.origin)
        .filter(|pane| pane.accepts(request))
        .ok_or("Показанный сеанс изменился. Откройте его ещё раз.")?;
    let command = request.action;
    if command == Leave {
        leave(hwnd, app, request);
        return Ok(());
    }
    if command == Refresh {
        return show_origin(app, request.origin);
    }
    if !view.enabled(command) {
        return Err(view.blocked.clone().unwrap_or_else(|| {
            match command {
                Continue => "Сохранённая запись недоступна или изменилась.",
                _ => "Копия недоступна. Проверьте список версий.",
            }
            .into()
        }));
    }
    // Revalidate the live source as well as the displayed admission. A draft
    // retained underneath Versions is never discarded by this navigation.
    document::ready_to_change(app)?;
    let view = pane(app, request.origin).unwrap();
    let directory = view.directory().to_owned();
    if command == Continue {
        let captured = view.song.ok_or("В сеансе нет открытой партии.")?;
        let choice = Request::Displayed(captured).resolve(None).unwrap();
        return document::open_session(hwnd, app, directory, choice, request);
    }
    let library = Library::open(directory)?;
    let entry = view
        .entry
        .clone()
        .ok_or("Копия недоступна. Проверьте список версий.")?;
    let pin = view.pin.ok_or("Защитной копии пока нет.")?;
    if pin.digest != entry.digest {
        return Err("Защитная копия изменилась.".into());
    }
    // A verified independent copy can survive its original's disappearance.
    // A changed library revision never acquires the old recovery association.
    let linked = pin.link.and_then(|(id, digest)| {
        library.songs().iter().find(|song| {
            song.id == id && song.digest == digest && crate::library::source_matches(song)
        })
    });
    if !versions::restore(hwnd, app, &entry)? {
        return Ok(());
    }
    app.title = linked.map_or_else(|| entry.title.clone(), |song| song.title.clone());
    app.music_link = linked.map(|song| (song.id, song.digest));
    if pin.link.is_some() && linked.is_none() {
        app.history.warning =
            Some("Открыта копия без связи с библиотекой. Проверьте исходный файл.".into());
    }
    complete(hwnd, app, request.origin);
    Ok(())
}

pub(in crate::win) fn accessibility_action(hwnd: Handle, app: &mut App, request: Access) -> bool {
    if pane(app, request.origin).is_none_or(|view| !view.accepts(request)) {
        return false;
    }
    if let Some(view) = pane_mut(app, request.origin) {
        view.focus = request.action;
    }
    accessibility::product_focus();
    if let Err(error) = act(hwnd, app, request) {
        notice(app, error, true);
    }
    invalidate(hwnd);
    true
}

pub(in crate::win) fn accessibility_focus(app: &mut App, request: Access) -> bool {
    let Some(view) = pane_mut(app, request.origin).filter(|view| view.accepts(request)) else {
        return false;
    };
    view.focus = request.action;
    true
}

pub(in crate::win) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    let Some(view) = current(app) else {
        return false;
    };
    let origin = view.origin;
    let command = match msg {
        0x233 => {
            let _ = document::music_drop(wp);
            return true;
        }
        0x201 => layout.resume_hit(lp as i16 as i32, (lp >> 16) as i16 as i32),
        0x100 if lp & (1 << 30) == 0 => match wp {
            27 => Some(Leave),
            13 | 32 => Some(view.focus),
            9 | 0x25..=0x28 => {
                // SAFETY: Query only this UI thread's transient modifier state.
                let back = matches!(wp, 0x25 | 0x26) || wp == 9 && unsafe { GetKeyState(16) } < 0;
                pane_mut(app, origin).unwrap().move_focus(back);
                None
            }
            _ => None,
        },
        0x100..=0x103 | ime::CHARACTER | 0x200..=0x20e => return true,
        0x104 if wp == 0x79 && lp & (1 << 29) == 0 => return true,
        _ => return false,
    };
    if let Some(command) = command {
        let request = pane(app, origin).unwrap().access(command);
        accessibility_action(hwnd, app, request);
    }
    if msg == 0x100
        && wp == 13
        && current(app).is_none()
        && let Some(editor) = &mut app.book.text
    {
        editor.skip_enter = true;
    }
    invalidate(hwnd);
    true
}
