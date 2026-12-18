//! All mutations remain on the window owner and reuse the product handlers.
use super::*;
use scene::Command;

#[derive(Clone, Debug)]
pub(super) enum Operation {
    Invoke,
    Toggle,
    Focus,
    Value(String),
    Range(f64),
    Select(u8),
}
pub(super) fn allowed(node: &crate::accessibility::Node, op: &Operation) -> i32 {
    if !node.enabled {
        return ffi::NOT_ENABLED;
    }
    match op {
        Operation::Invoke if !node.invoke => ffi::NOT_SUPPORTED,
        Operation::Toggle if node.toggle.is_none() => ffi::NOT_SUPPORTED,
        Operation::Focus if !node.focusable || node.offscreen => ffi::NOT_SUPPORTED,
        Operation::Value(_) if node.value.is_none() || node.read_only => ffi::INVALID_OPERATION,
        Operation::Range(value) if !node.range.is_some_and(|r| r.accepts(*value)) => {
            ffi::INVALID_ARGUMENT
        }
        Operation::Select(_) if node.selected.is_none() => ffi::NOT_SUPPORTED,
        _ => ffi::OK,
    }
}
pub(super) fn execute(hwnd: Handle, app: &mut App, command: &Command, op: &Operation) -> i32 {
    if let Operation::Focus = op {
        return focus(app, command);
    }
    match (command, op) {
        (Command::Home(action), Operation::Invoke) => home::activate(hwnd, app, *action),
        (Command::Transport(index), Operation::Invoke) => action(hwnd, app, *index),
        (Command::Volume, Operation::Range(value)) => app.player.set_volume(*value as u8),
        (Command::Tool(key), Operation::Invoke | Operation::Toggle) => {
            if app.preferences.is_some() {
                shortcuts::quick_action(hwnd, app, *key)
            } else {
                shortcuts::tool(hwnd, app, *key)
            }
        }
        (Command::Entry(key), Operation::Invoke) => match key {
            0 => music::open(hwnd, app),
            1 => source::handle(hwnd, app, 0x45),
            2 => versions::open(hwnd, app),
            3 => document::create(hwnd, app),
            _ => return ffi::NOT_SUPPORTED,
        },
        (Command::Music(key), Operation::Invoke | Operation::Toggle) => {
            music::accessibility_action(hwnd, app, *key)
        }
        (Command::Resume(key), Operation::Invoke) => music::accessibility_resume(hwnd, app, *key),
        (Command::Song(id), Operation::Select(operation)) => {
            if !music::accessibility_select(app, *id, *operation) {
                return ffi::UNAVAILABLE;
            }
        }
        (Command::Song(id), Operation::Invoke) => {
            if !music::accessibility_select(app, *id, 0) {
                return ffi::UNAVAILABLE;
            }
            music::accessibility_action(hwnd, app, music::Action::Open);
        }
        (Command::MusicValue, Operation::Value(value)) => {
            if !music::accessibility_value(app, value) {
                return ffi::INVALID_ARGUMENT;
            }
        }
        (Command::Source(key), Operation::Invoke | Operation::Select(0)) => {
            source::handle(hwnd, app, *key)
        }
        (Command::Velocity, Operation::Range(value)) => {
            if !source::available(app) || app.book.draft.is_none() || app.book.batch.is_some() {
                return ffi::UNAVAILABLE;
            }
            let old = app
                .book
                .edit()
                .velocity
                .unwrap_or(app.book.original().velocity);
            let value = *value as u8;
            let key = crate::notes::FIELD + 4 + usize::from(value > old);
            for _ in 0..value.abs_diff(old) {
                app.book.adjust(key);
            }
        }
        (Command::Shortcut(key), Operation::Invoke) => shortcuts::select(hwnd, app, *key),
        (Command::ShortcutValue, Operation::Value(value)) => {
            if value.chars().count() > 64 || value.chars().any(char::is_control) {
                return ffi::INVALID_ARGUMENT;
            }
            let Some(p) = app.preferences.as_mut() else {
                return ffi::UNAVAILABLE;
            };
            p.find();
            for c in value.chars() {
                p.input(c);
            }
        }
        _ => return ffi::NOT_SUPPORTED,
    }
    invalidate(hwnd);
    ffi::OK
}
fn focus(app: &mut App, command: &Command) -> i32 {
    match command {
        Command::Home(index) => app.focus = Some(*index),
        Command::Transport(index) => app.focus = Some(*index),
        Command::Volume => app.focus = Some(3),
        Command::Tool(key) => {
            app.focus = match *key {
                0x48 => Some(6),
                0x804 => Some(4),
                sc::FILE => Some(5),
                _ => None,
            };
        }
        Command::Entry(key) => app.focus = Some([9, 11, 8, 7][*key]),
        Command::Music(key) => {
            let Some(p) = app.music.as_mut() else {
                return ffi::UNAVAILABLE;
            };
            p.focus = *key;
        }
        Command::Song(id) => {
            if !music::accessibility_select(app, *id, 3) {
                return ffi::UNAVAILABLE;
            }
        }
        Command::MusicValue => {
            let Some(p) = app.music.as_mut() else {
                return ffi::UNAVAILABLE;
            };
            if p.name.is_none() {
                p.focus = music::Action::Search;
            }
        }
        Command::Resume(key) => {
            let Some(p) = app.music.as_mut().and_then(|p| p.resume.as_mut()) else {
                return ffi::UNAVAILABLE;
            };
            p.focus = *key;
        }
        Command::Source(key) => {
            if *key >= crate::notes::SELECT {
                app.book.jump(*key);
            } else if (crate::notes::FIELD..crate::notes::FIELD + 16).contains(key) {
                app.book.field = (*key - crate::notes::FIELD) / 2;
            }
        }
        Command::Velocity => app.book.field = 2,
        Command::Shortcut(key) => {
            let Some(p) = app.preferences.as_mut() else {
                return ffi::UNAVAILABLE;
            };
            if *key == sc::Control::Find && p.focus != sc::Control::Find {
                p.find();
            } else {
                p.focus = *key;
            }
        }
        Command::ShortcutValue => {}
    }
    ffi::OK
}
