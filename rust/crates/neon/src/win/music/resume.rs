//! Freeze the displayed choice. Refresh is the only way to replace it
//! with a newer global position. Neither route calls a transport action.
use super::*;
use crate::{
    recovery::{Entry, Reason},
    session::{Choice, Pin, Request, Store},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResumeAction {
    Continue,
    Draft,
    Refresh,
    Leave,
}
use ResumeAction::*;

pub struct Pane {
    pub song: Option<Choice>,
    pub title: Option<String>,
    pub pin: Option<Pin>,
    pub entry: Option<Entry>,
    pub focus: ResumeAction,
}
pub(super) fn show(app: &mut App) -> Result<(), String> {
    let dir = app.music.as_ref().unwrap().lib.directory().to_owned();
    let lib = Library::open(dir.clone())?;
    let store = Store::open(dir)?;
    let song = Request::Latest.resolve(store.opened());
    let title = song
        .and_then(|s| {
            lib.songs()
                .iter()
                .find(|row| row.id == s.id && row.digest == s.digest)
        })
        .map(|s| s.title.clone());
    let pin = store.draft();
    let entry =
        if let Some(pin) = pin {
            app.history.store()?.list()?.into_iter().find(|e| {
                e.digest == pin.digest && matches!(e.reason, Reason::Switch | Reason::Close)
            })
        } else {
            None
        };
    let focus = if title.is_some() {
        Continue
    } else if entry.is_some() {
        Draft
    } else {
        Refresh
    };
    let p = app.music.as_mut().unwrap();
    p.resume = Some(Pane {
        song,
        title,
        pin,
        entry,
        focus,
    });
    p.notice("", false);
    // Viewing or refreshing explicitly adopts this revision for subsequent writes.
    if app.history.session.is_some() {
        app.history.session = Some(Ok(store));
    }
    Ok(())
}
fn act(hwnd: Handle, app: &mut App, cmd: ResumeAction) -> Result<(), String> {
    let p = app.music.as_mut().unwrap();
    p.notice("", false);
    let panel = p.resume.as_mut().unwrap();
    panel.focus = cmd;
    match cmd {
        Leave => {
            p.resume = None;
            p.focus = Session;
            return Ok(());
        }
        Refresh => return show(app),
        _ => {}
    }
    if app.book.dirty() {
        return Err("Сохраните текущие правки перед восстановлением.".into());
    }
    let lib = Library::open(p.lib.directory().to_owned())?;
    if cmd == Continue {
        let captured = panel.song.ok_or("В сеансе нет открытой партии.")?;
        let choice = Request::Displayed(captured).resolve(None).unwrap();
        let ready = choice.prepare(&lib, |path| {
            let (input, digest) = read(path)?;
            match input {
                Input::Score(book) => Ok((*book, digest)),
                Input::Draft(_) => Err("Сначала примените текст и создайте партию.".into()),
            }
        })?;
        let mut take = source::Take::for_document(app, &ready.book.project)?;
        take.cue(ready.frame)?;
        versions::protect(app, Reason::Restore)?;
        document::install(hwnd, app, ready.song.path, ready.book, take);
        app.title = ready.song.title;
        app.music_link = Some((choice.id, choice.digest));
    } else {
        let entry = panel
            .entry
            .clone()
            .ok_or("Копия недоступна. Проверьте список версий.")?;
        let pin = panel.pin.ok_or("Защитной копии пока нет.")?;
        if pin.digest != entry.digest {
            return Err("Защитная копия изменилась.".into());
        }
        // The copy can be opened even when its original has gone away.
        // Never associate the recovered book with a different revision.
        let linked = pin.link.and_then(|(id, digest)| {
            lib.songs()
                .iter()
                .find(|s| s.id == id && s.digest == digest && crate::library::source_matches(s))
        });
        if !versions::restore(hwnd, app, &entry)? {
            return Ok(());
        }
        app.title = linked.map_or_else(|| entry.title.clone(), |s| s.title.clone());
        app.music_link = linked.map(|s| (s.id, s.digest));
        if pin.link.is_some() && linked.is_none() {
            app.history.warning =
                Some("Открыта копия без связи с библиотекой. Проверьте исходный файл.".into());
        }
    }
    close(hwnd, app);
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
    let p = app.music.as_mut().unwrap();
    let pane = p.resume.as_mut().unwrap();
    let cmd = match msg {
        0x233 => {
            let _ = document::music_drop(wp);
            return true;
        }
        0x201 => l.resume_hit(lp as i16 as i32, (lp >> 16) as i16 as i32),
        0x100 if lp & (1 << 30) == 0 => match wp {
            27 => Some(Leave),
            13 | 32 => Some(pane.focus),
            9 | 0x25..=0x28 => {
                let order = [Continue, Draft, Leave, Refresh];
                let i = order.iter().position(|a| *a == pane.focus).unwrap_or(0);
                // SAFETY: Query the modifier on this window's UI thread only.
                let back = matches!(wp, 0x25 | 0x26) || wp == 9 && unsafe { GetKeyState(16) } < 0;
                pane.focus = order[(i + if back { 3 } else { 1 }) % 4];
                p.notice("", false);
                None
            }
            _ => None,
        },
        0x100..=0x103 | ime::CHARACTER | 0x200..=0x20e => return true,
        0x104 if wp == 0x79 && lp & (1 << 29) == 0 => return true,
        _ => return false,
    };
    if let Some(cmd) = cmd
        && let Err(e) = act(hwnd, app, cmd)
        && let Some(p) = &mut app.music
    {
        p.notice(e, true);
    }
    if msg == 0x100
        && wp == 13
        && app.music.is_none()
        && let Some(e) = &mut app.book.text
    {
        e.skip_enter = true;
    }
    invalidate(hwnd);
    true
}
