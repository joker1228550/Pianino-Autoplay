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
    ScrollAmount(i32, i32),
    ScrollPercent(f64, f64),
    ScrollIntoView,
    TextSelect(
        Arc<crate::accessibility::text::Text>,
        crate::accessibility::text::Span,
    ),
    TextScroll(
        Arc<crate::accessibility::text::Text>,
        crate::accessibility::text::Span,
        bool,
    ),
}
pub(super) fn scroll_target(
    scroll: crate::accessibility::Scroll,
    op: &Operation,
) -> Result<usize, i32> {
    let result = match op {
        Operation::ScrollAmount(horizontal, vertical) => scroll.by_amount(*horizontal, *vertical),
        Operation::ScrollPercent(horizontal, vertical) => scroll.by_percent(*horizontal, *vertical),
        _ => return Err(ffi::NOT_SUPPORTED),
    };
    result.map_err(|error| match error {
        crate::accessibility::ScrollError::Argument => ffi::INVALID_ARGUMENT,
        crate::accessibility::ScrollError::Axis => ffi::INVALID_OPERATION,
    })
}
fn playlist_error(error: playlist::AccessError) -> i32 {
    match error {
        playlist::AccessError::Unavailable => ffi::UNAVAILABLE,
        playlist::AccessError::Disabled => ffi::NOT_ENABLED,
        playlist::AccessError::InvalidSelection => ffi::INVALID_OPERATION,
        playlist::AccessError::Unsupported => ffi::NOT_SUPPORTED,
    }
}
fn preserved_error(error: crate::legacy_access::Error) -> i32 {
    use crate::legacy_access::Error;
    match error {
        Error::Unavailable => ffi::UNAVAILABLE,
        Error::Disabled => ffi::NOT_ENABLED,
        Error::InvalidSelection => ffi::INVALID_OPERATION,
        Error::Unsupported => ffi::NOT_SUPPORTED,
    }
}
fn import_permission(
    panel: Option<&import::Panel>,
    key: usize,
    revision: u64,
    operation: &Operation,
) -> i32 {
    let Some(panel) = panel else {
        return ffi::UNAVAILABLE;
    };
    if panel.accessibility_revision() != revision || !panel.visible(key) {
        return ffi::UNAVAILABLE;
    }
    if !panel.enabled(key) {
        return ffi::NOT_ENABLED;
    }
    let selection = panel.draft && matches!(key, 6..=8 | 13..=15)
        || panel.history_mode() && (17..=21).contains(&key)
        || panel.batch_mode() && (36..=38).contains(&key);
    let toggle = matches!(key, 12 | 16 | 25 | 26)
        || panel.batch_mode() && (28..=33).contains(&key)
        || panel.tab == 0 && !panel.draft && !panel.batch_mode() && (6..=8).contains(&key);
    match operation {
        Operation::Focus => ffi::OK,
        Operation::Invoke if !toggle => ffi::OK,
        Operation::Toggle if toggle => ffi::OK,
        Operation::Select(mode) if selection => match mode {
            0 => ffi::OK,
            1 if panel.chosen(key) => ffi::OK,
            1 | 2 => ffi::INVALID_OPERATION,
            _ => ffi::NOT_SUPPORTED,
        },
        _ => ffi::NOT_SUPPORTED,
    }
}

fn sound_permission(panel: &sound::Panel, key: usize, revision: u64, operation: &Operation) -> i32 {
    if !panel.open || panel.accessibility_revision() != revision {
        return ffi::UNAVAILABLE;
    }
    if !panel.enabled(key) {
        return ffi::NOT_ENABLED;
    }
    let toggle = if panel.picker.is_some() {
        matches!(key, sound::REMEMBER | sound::BUFFER_PROFILE)
            || (sound::midi::CHANNEL..sound::midi::CHANNEL + 16).contains(&key)
    } else {
        matches!(key, 0x48 | sound::BUILTIN_BANK)
    };
    match operation {
        Operation::Focus => ffi::OK,
        Operation::Toggle if toggle => ffi::OK,
        Operation::Invoke if !toggle => ffi::OK,
        _ => ffi::NOT_SUPPORTED,
    }
}
fn lesson_owner_permission(
    panel: Option<&crate::training::reviews::Panel>,
    owner: u64,
    revision: u64,
    operation: &Operation,
) -> i32 {
    let Some(panel) = panel else {
        return ffi::UNAVAILABLE;
    };
    if panel.owner != owner || panel.revision != revision {
        return ffi::UNAVAILABLE;
    }
    match operation {
        Operation::Focus | Operation::Invoke => ffi::OK,
        _ => ffi::NOT_SUPPORTED,
    }
}
fn lesson_permission(
    app: &App,
    key: usize,
    owner: u64,
    revision: u64,
    operation: &Operation,
) -> i32 {
    let permitted = lesson_owner_permission(
        app.practice.as_ref().map(|t| &t.reviews),
        owner,
        revision,
        operation,
    );
    if permitted != ffi::OK {
        return permitted;
    }
    if !lesson::enabled(app, key) {
        return ffi::NOT_ENABLED;
    }
    ffi::OK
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
        Operation::Range(value)
            if !node.range.is_some_and(|r| {
                if node.range_continuous {
                    r.contains(*value)
                } else {
                    r.accepts(*value)
                }
            }) =>
        {
            ffi::INVALID_ARGUMENT
        }
        Operation::Select(_) if node.selected.is_none() => ffi::NOT_SUPPORTED,
        Operation::ScrollAmount(..) | Operation::ScrollPercent(..) => {
            node.scroll.map_or(ffi::NOT_SUPPORTED, |scroll| {
                scroll_target(scroll, op).map_or_else(|error| error, |_| ffi::OK)
            })
        }
        Operation::ScrollIntoView if !node.scroll_item => ffi::NOT_SUPPORTED,
        Operation::TextSelect(text, span) | Operation::TextScroll(text, span, _) => {
            match &node.text {
                Some(document) if Arc::ptr_eq(text, &document.text) => {
                    if document.valid(*span) {
                        ffi::OK
                    } else {
                        ffi::INVALID_ARGUMENT
                    }
                }
                _ => ffi::UNAVAILABLE,
            }
        }
        _ => ffi::OK,
    }
}
pub(super) fn execute(hwnd: Handle, app: &mut App, command: &Command, op: &Operation) -> i32 {
    if let Operation::Focus = op {
        if let Command::CompactSong(id) = command {
            let count = app_layout(hwnd, app).quick_count(app);
            return if music::quick::accessibility_select(app, *id, count) {
                ffi::OK
            } else {
                ffi::UNAVAILABLE
            };
        }
        return focus(hwnd, app, command);
    }
    // Product invocations use the same checkpoint boundary as keyboard/mouse
    // input. Read-only tree queries, focus and viewport scrolling never enter
    // this hook and cannot create a new recovery generation or disk work.
    let recovery_input = !matches!(
        op,
        Operation::ScrollAmount(..)
            | Operation::ScrollPercent(..)
            | Operation::ScrollIntoView
            | Operation::TextScroll(..)
    ) && !matches!(
        command,
        Command::CompactEdit { .. }
            | Command::Assessment(_)
            | Command::Shortcut(
                sc::Control::OpenRehearsal
                    | sc::Control::OpenDestination(_)
                    | sc::Control::ClearSearch
                    | sc::Control::CloseSearch
            )
            | Command::RehearsalBack { .. }
    ) && app.history.panel.is_none()
        && app.music.is_none()
        && app.catalog.is_none()
        && app.data.is_none()
        && app.import.is_none()
        && app.appearance.panel.is_none();
    match (command, op) {
        (Command::Data(access), op) => return scene::data_scene::execute(hwnd, app, access, op),
        (Command::Navigation(action), Operation::Invoke) => {
            if !navigation::enabled(app, *action) {
                return ffi::NOT_ENABLED;
            }
            navigation::activate(hwnd, app, *action);
        }
        (Command::Assessment(action), Operation::Invoke) => {
            if !calibrate::exercise::accessibility_action(hwnd, app, *action) {
                return ffi::NOT_ENABLED;
            }
        }
        (Command::Piano { action, revision }, operation) => {
            let Some(panel) = app.piano_edit.as_ref().filter(|p| p.revision == *revision) else {
                return ffi::UNAVAILABLE;
            };
            if !panel.enabled(*action) {
                return ffi::NOT_ENABLED;
            }
            match operation {
                Operation::Invoke if *action != piano_edit::Action::Surface => {}
                Operation::Select(mode)
                    if matches!(
                        action,
                        piano_edit::Action::Move
                            | piano_edit::Action::Start
                            | piano_edit::Action::End
                            | piano_edit::Action::Strength(_)
                    ) =>
                {
                    if *mode > 2 {
                        return ffi::NOT_SUPPORTED;
                    }
                    if *mode == 2 || *mode == 1 && !panel.selected(*action) {
                        return ffi::INVALID_OPERATION;
                    }
                }
                _ => return ffi::NOT_SUPPORTED,
            }
            piano_edit::select(hwnd, app, *action);
        }
        (Command::Appearance { action, revision }, operation) => {
            let Some(panel) = app
                .appearance
                .panel
                .as_ref()
                .filter(|p| p.revision == *revision)
            else {
                return ffi::UNAVAILABLE;
            };
            match operation {
                Operation::Invoke => {}
                Operation::Select(mode) if action.selected(panel.editor.draft).is_some() => {
                    if *mode > 2 {
                        return ffi::NOT_SUPPORTED;
                    }
                    if *mode == 2
                        || *mode == 1 && action.selected(panel.editor.draft) == Some(false)
                    {
                        return ffi::INVALID_OPERATION;
                    }
                }
                _ => return ffi::NOT_SUPPORTED,
            }
            appearance::select(hwnd, app, *action);
        }
        (Command::SoundOpen, Operation::Invoke) => {
            if !sound::review_allows_sound(app.practice.as_ref()) {
                return ffi::NOT_ENABLED;
            }
            sound::open(hwnd, app);
        }
        (
            Command::Lesson {
                key,
                owner,
                revision,
            },
            operation,
        ) => {
            let guard = lesson_permission(app, *key, *owner, *revision, operation);
            if guard != ffi::OK {
                return guard;
            }
            lesson::click(hwnd, app, *key);
        }
        (Command::Sound { key, revision }, operation) => {
            let guard = sound_permission(&app.sound, *key, *revision, operation);
            if guard != ffi::OK {
                return guard;
            }
            sound::command(hwnd, app, *key);
        }
        (Command::Editor(command), operation) => {
            let result = scene::selection_tracks::execute(hwnd, app, command, operation);
            if result != ffi::OK {
                return result;
            }
        }
        (Command::Import { key, revision }, operation) => {
            let guard = import_permission(app.import.as_ref(), *key, *revision, operation);
            if guard != ffi::OK {
                return guard;
            }
            if app.loading.active() {
                return ffi::NOT_ENABLED;
            }
            if import::accessibility_action(hwnd, app, *key).is_err() {
                return ffi::UNAVAILABLE;
            }
        }
        (
            Command::Text,
            Operation::TextSelect(text, span) | Operation::TextScroll(text, span, _),
        ) => {
            let text_rows = app_layout(hwnd, app).text_grid().5;
            let Some(editor) = &mut app.book.text else {
                return ffi::UNAVAILABLE;
            };
            if !Arc::ptr_eq(text, &editor.pad.accessible_text()) {
                return ffi::UNAVAILABLE;
            }
            match op {
                Operation::TextSelect(..) => {
                    editor.pad.select(
                        editor.pad.from_utf16(span.start),
                        editor.pad.from_utf16(span.end),
                    );
                    editor.find = false;
                    editor.focused = 0;
                    editor.confirm = 0;
                }
                Operation::TextScroll(_, _, align_top) => {
                    let rows = text_rows;
                    let at = if *align_top { span.start } else { span.end };
                    let row = editor.pad.position(editor.pad.from_utf16(at)).0;
                    editor.pad.restore_top(if *align_top {
                        row
                    } else {
                        row.saturating_sub(rows - 1)
                    });
                    editor.restored_top = None;
                }
                _ => unreachable!(),
            }
        }
        (Command::TextControl(key), Operation::Invoke) => {
            writing::accessibility_action(hwnd, app, *key)
        }
        (Command::Catalog(hit), Operation::Invoke | Operation::Select(0)) => {
            catalog::accessibility_action(hwnd, app, *hit)
        }
        (Command::CatalogValue, Operation::Value(value)) => {
            if !catalog::accessibility_value(hwnd, app, value) {
                return ffi::INVALID_ARGUMENT;
            }
        }
        (Command::TextSearch, Operation::Value(value)) => {
            if value.chars().count() > 1120 || value.chars().any(char::is_control) {
                return ffi::INVALID_ARGUMENT;
            }
            let Some(editor) = &mut app.book.text else {
                return ffi::UNAVAILABLE;
            };
            editor.pad.set_query(value);
            editor.find = true;
            editor.focused = 0;
        }
        (Command::Workspace(action), Operation::Invoke | Operation::Select(0)) => {
            if !workspace::enabled(app, *action) {
                return ffi::NOT_ENABLED;
            }
            workspace::activate(hwnd, app, *action);
        }
        (Command::Workspace(action @ workspace::Action::ScorePart(_)), Operation::Toggle) => {
            if !workspace::enabled(app, *action) {
                return ffi::NOT_ENABLED;
            }
            workspace::activate(hwnd, app, *action);
        }
        (Command::Manual(key), Operation::Invoke) => {
            if app.manual.is_none() || !matches!(*key, 4 | 5) {
                return ffi::UNAVAILABLE;
            }
            manual::button(hwnd, app, *key);
        }
        (Command::Calibration(key), Operation::Invoke) => {
            if !app.calibration.active() {
                return ffi::UNAVAILABLE;
            }
            calibrate::command(hwnd, app, *key);
        }
        (Command::Home(action), Operation::Invoke) => home::activate(hwnd, app, *action),
        (Command::Transport(index), Operation::Invoke) => action(hwnd, app, *index),
        (Command::Volume, Operation::Range(value)) => app.player.set_volume(*value as u8),
        (Command::GameEntry, Operation::Invoke) => {
            if !game::entry_available(app) {
                return ffi::NOT_ENABLED;
            }
            game::open(hwnd, app);
        }
        (Command::PerformanceEntry, Operation::Invoke) => {
            if !game::entry_available(app) {
                return ffi::NOT_ENABLED;
            }
            game::open_setup(hwnd, app);
        }
        (Command::AssistEntry, Operation::Invoke) => {
            if !game::assist_available(app) {
                return ffi::NOT_ENABLED;
            }
            game::toggle_assist(hwnd, app);
        }
        (Command::GameReview { key, stamp }, Operation::Invoke) => {
            if game::review_stamp(app, *key).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !game::review_action_enabled(hwnd, app, *key) {
                return ffi::NOT_ENABLED;
            }
            game::explicit_review_action(hwnd, app, *key);
        }
        (
            Command::P09 {
                owner,
                page,
                key,
                picker,
            },
            Operation::Value(value),
        ) if *key == game::acapella::TRACK_SEARCH => {
            let Some(panel) = app.game.acapella.as_mut().filter(|panel| {
                panel.ui_owner == *owner && panel.page == *page && panel.picker_stamp() == *picker
            }) else {
                return ffi::UNAVAILABLE;
            };
            if !panel.button_enabled(*key) {
                return ffi::NOT_ENABLED;
            }
            if panel.set_track_query(value).is_err() {
                return ffi::INVALID_ARGUMENT;
            }
        }
        (
            Command::P09 {
                owner,
                page,
                key,
                picker,
            },
            Operation::Invoke,
        ) => {
            let Some(p) =
                app.game.acapella.as_ref().filter(|p| {
                    p.ui_owner == *owner && p.page == *page && p.picker_stamp() == *picker
                })
            else {
                return ffi::UNAVAILABLE;
            };
            if !p.button_enabled(*key) {
                return ffi::NOT_ENABLED;
            }
            // Uses the same explicit selection, confirmation, and CI guards
            // as pointer/keyboard input; no game input is issued by UIA.
            game::command(hwnd, app, *key);
        }
        (Command::Seek, Operation::Range(value)) => {
            if !playback::seek_visible(app) {
                return ffi::UNAVAILABLE;
            }
            let rate = f64::from(pianino_preview::RATE);
            let frame = ((*value * rate).round() as u64).min(app.duration.saturating_sub(1));
            if !playback::seek_to(hwnd, app, frame) {
                return ffi::INVALID_OPERATION;
            }
        }
        (
            Command::CompactEdit {
                kind,
                revision,
                action: music::quick::EditAction::Value,
            },
            Operation::Value(value),
        ) => {
            if !music::quick::accessibility_edit_value(app, *kind, *revision, value) {
                return ffi::INVALID_ARGUMENT;
            }
        }
        (
            Command::CompactEdit {
                kind,
                revision,
                action,
            },
            Operation::Invoke,
        ) => {
            if music::quick::accessibility_edit_action(hwnd, app, *kind, *revision, *action)
                .is_err()
            {
                return ffi::INVALID_OPERATION;
            }
        }
        (Command::Compact(cmd), Operation::Invoke) => {
            if music::quick::accessibility_action(hwnd, app, *cmd).is_err() {
                return ffi::INVALID_OPERATION;
            }
        }
        (Command::CompactSong(id), Operation::Select(mode)) => {
            if *mode != 0 && !(*mode == 1 && app.quick_music.selected == Some(*id)) {
                return ffi::INVALID_OPERATION;
            }
            let count = app_layout(hwnd, app).quick_count(app);
            if !music::quick::accessibility_select(app, *id, count) {
                return ffi::UNAVAILABLE;
            }
        }
        (Command::CompactSong(id), Operation::Invoke) => {
            let count = app_layout(hwnd, app).quick_count(app);
            if !music::quick::accessibility_select(app, *id, count) {
                return ffi::UNAVAILABLE;
            }
            if music::quick::accessibility_action(hwnd, app, music::quick::Command::Open).is_err() {
                return ffi::INVALID_OPERATION;
            }
        }
        (Command::CompactScroll, Operation::ScrollAmount(..) | Operation::ScrollPercent(..)) => {
            let count = app_layout(hwnd, app).quick_count(app);
            if count == 0
                || app.quick_music.more
                || !music::quick::enabled(app, music::quick::Command::Scroll)
            {
                return ffi::UNAVAILABLE;
            }
            let p = &mut app.quick_music;
            let scroll = crate::accessibility::Scroll::new(p.page_start(count), count, p.len());
            p.first = match scroll_target(scroll, op) {
                Ok(first) => first,
                Err(error) => return error,
            };
        }
        (Command::CompactSong(id), Operation::ScrollIntoView) => {
            let count = app_layout(hwnd, app).quick_count(app);
            if count == 0
                || app.quick_music.more
                || !music::quick::enabled(app, music::quick::Command::Scroll)
            {
                return ffi::UNAVAILABLE;
            }
            let p = &mut app.quick_music;
            let Some(index) = p.row_index(*id) else {
                return ffi::UNAVAILABLE;
            };
            let scroll = crate::accessibility::Scroll::new(p.page_start(count), count, p.len());
            p.first = scroll.reveal(index);
        }
        (Command::Hud { key, revision }, Operation::Invoke | Operation::Toggle) => {
            if !desktop_settings::hud_allowed(app, *key, *revision) {
                return ffi::UNAVAILABLE;
            }
            shortcuts::tool(hwnd, app, *key);
        }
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
        (Command::MusicAudit { action, stamp }, Operation::Invoke) => {
            let layout = app_layout(hwnd, app);
            let Some(panel) = app.music.as_mut() else {
                return ffi::UNAVAILABLE;
            };
            if music::audit::stamp(panel).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !music::audit::enabled(panel, &layout, *action) {
                return ffi::NOT_ENABLED;
            }
            music::audit::invoke(hwnd, panel, &layout, *action);
        }
        (Command::Music(key), Operation::Invoke | Operation::Toggle) => {
            if !music::accessibility_snapshot(app) {
                return ffi::UNAVAILABLE;
            }
            music::accessibility_action(hwnd, app, *key)
        }
        (Command::Resume(request), Operation::Invoke) => {
            if !music::accessibility_resume(hwnd, app, *request) {
                return ffi::UNAVAILABLE;
            }
        }
        (Command::Version(action), Operation::Invoke) => {
            versions::accessibility_action(hwnd, app, *action);
        }
        (Command::VersionItem(entry), Operation::Select(mode)) => {
            let Some(panel) = app.history.panel.as_ref() else {
                return ffi::UNAVAILABLE;
            };
            let Some(index) = panel.index_of(entry) else {
                return ffi::UNAVAILABLE;
            };
            if *mode == 2 || *mode == 1 && panel.selected != index {
                return ffi::INVALID_OPERATION;
            }
            if *mode > 2 {
                return ffi::NOT_SUPPORTED;
            }
            if !versions::accessibility_select(app, entry) {
                return ffi::UNAVAILABLE;
            }
        }
        (Command::VersionItem(entry), Operation::Invoke) => {
            if !versions::accessibility_select(app, entry) {
                return ffi::UNAVAILABLE;
            }
            versions::accessibility_action(hwnd, app, versions::Action::Restore);
        }
        (Command::VersionName, Operation::Value(value)) => {
            if !versions::accessibility_name(app, value) {
                return ffi::INVALID_ARGUMENT;
            }
        }
        (Command::VersionScroll, Operation::ScrollAmount(..) | Operation::ScrollPercent(..)) => {
            if app.history.resume.is_some() {
                return ffi::UNAVAILABLE;
            }
            let count = app_layout(hwnd, app).version_count();
            let Some(panel) = app
                .history
                .panel
                .as_mut()
                .filter(|panel| panel.name.is_none())
            else {
                return ffi::UNAVAILABLE;
            };
            let scroll =
                crate::accessibility::Scroll::new(panel.first(count), count, panel.rows.len());
            let first = match scroll_target(scroll, op) {
                Ok(first) => first,
                Err(error) => return error,
            };
            panel.scroll_to(first, count);
        }
        (Command::VersionItem(entry), Operation::ScrollIntoView) => {
            if app.history.resume.is_some() {
                return ffi::UNAVAILABLE;
            }
            let count = app_layout(hwnd, app).version_count();
            let Some(panel) = app
                .history
                .panel
                .as_mut()
                .filter(|panel| panel.name.is_none())
            else {
                return ffi::UNAVAILABLE;
            };
            let Some(index) = panel.index_of(entry) else {
                return ffi::UNAVAILABLE;
            };
            let scroll =
                crate::accessibility::Scroll::new(panel.first(count), count, panel.rows.len());
            panel.scroll_to(scroll.reveal(index), count);
        }
        (Command::Song(id), Operation::Select(operation)) => {
            if !music::accessibility_select(app, *id, *operation) {
                return ffi::UNAVAILABLE;
            }
        }
        (Command::Preserved(request), Operation::Invoke | Operation::Toggle) => {
            if matches!(op, Operation::Toggle) != request.toggles() {
                return ffi::NOT_SUPPORTED;
            }
            if let Err(error) = music::legacy::accessibility_invoke(hwnd, app, request) {
                return preserved_error(error);
            }
        }
        (Command::Preserved(request), Operation::Select(mode)) => {
            if let Err(error) = music::legacy::accessibility_select(hwnd, app, request, *mode) {
                return preserved_error(error);
            }
        }
        (Command::Playlist(request), Operation::Invoke | Operation::Toggle) => {
            if matches!(op, Operation::Toggle)
                && request.button() != Some(playlist::Action::Shuffle)
            {
                return ffi::NOT_SUPPORTED;
            }
            if let Err(error) = playlist::accessibility_invoke(hwnd, app, request) {
                return playlist_error(error);
            }
        }
        (Command::Playlist(request), Operation::Select(mode)) if request.is_row() => {
            if let Err(error) = playlist::accessibility_select(hwnd, app, request, *mode) {
                return playlist_error(error);
            }
        }
        (Command::Playlist(request), Operation::ScrollIntoView) if request.is_row() => {
            if let Err(error) = playlist::accessibility_reveal(hwnd, app, request) {
                return playlist_error(error);
            }
        }
        (
            Command::PlaylistScroll(owner),
            Operation::ScrollAmount(..) | Operation::ScrollPercent(..),
        ) => {
            let scroll = match playlist::accessibility_scroll(hwnd, app, *owner) {
                Ok(scroll) => scroll,
                Err(error) => return playlist_error(error),
            };
            let first = match scroll_target(scroll, op) {
                Ok(first) => first,
                Err(error) => return error,
            };
            if let Err(error) = playlist::accessibility_scroll_to(hwnd, app, *owner, first) {
                return playlist_error(error);
            }
        }
        (Command::Song(id), Operation::Invoke) => {
            if !music::accessibility_select(app, *id, 0) {
                return ffi::UNAVAILABLE;
            }
            music::accessibility_action(hwnd, app, music::Action::Open);
        }
        (
            Command::MusicSet { action, stamp },
            operation @ (Operation::Invoke | Operation::Value(_)),
        ) => {
            if music::accessibility_set_stamp(app, *action).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !music::accessibility_set_enabled(app, *action) {
                return ffi::NOT_ENABLED;
            }
            match operation {
                Operation::Value(value) if *action == music::SetAction::Name => {
                    if !music::accessibility_set_name(app, value) {
                        return ffi::INVALID_ARGUMENT;
                    }
                }
                Operation::Invoke if *action != music::SetAction::Name => {
                    music::accessibility_set_action(hwnd, app, *action);
                }
                _ => return ffi::NOT_SUPPORTED,
            }
        }
        (
            Command::MusicDetails { action, stamp },
            operation @ (Operation::Invoke | Operation::Toggle | Operation::Value(_)),
        ) => {
            if music::details::stamp(app, *action).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !music::details::enabled(app, *action) {
                return ffi::NOT_ENABLED;
            }
            match operation {
                Operation::Value(value) if *action == music::Action::Name => {
                    if !music::details::value(app, value) {
                        return ffi::INVALID_ARGUMENT;
                    }
                }
                Operation::Toggle if *action == music::Action::Verified => {
                    music::details::invoke(hwnd, app, *action)
                }
                Operation::Invoke
                    if !matches!(action, music::Action::Name | music::Action::Verified) =>
                {
                    music::details::invoke(hwnd, app, *action)
                }
                _ => return ffi::NOT_SUPPORTED,
            }
        }
        (
            Command::MusicCover { action, stamp },
            operation @ (Operation::Invoke | Operation::Value(_)),
        ) => {
            if music::covers::stamp(app, *action).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !music::covers::enabled(app, *action) {
                return ffi::NOT_ENABLED;
            }
            match operation {
                Operation::Value(value) => {
                    if !music::covers::value(app, *action, value) {
                        return ffi::INVALID_ARGUMENT;
                    }
                }
                Operation::Invoke
                    if !matches!(
                        action,
                        music::covers::Access::Online(music::covers::online::Action::Field(_))
                    ) =>
                {
                    music::covers::invoke(hwnd, app, *action);
                }
                _ => return ffi::NOT_SUPPORTED,
            }
        }
        (Command::MusicTransfer { action, stamp }, Operation::Invoke) => {
            if app.music.as_ref().and_then(music::transfer::stamp).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !music::transfer::enabled(app, &app_layout(hwnd, app), *action) {
                return ffi::NOT_ENABLED;
            }
            music::transfer::invoke(hwnd, app, *action);
        }
        (Command::MusicContext { item, stamp }, Operation::Invoke) => {
            if music::context::stamp(app).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !music::context::enabled(app, *item) {
                return ffi::NOT_ENABLED;
            }
            music::context::invoke(hwnd, app, *item);
        }
        (Command::MusicValue, Operation::Value(value)) => {
            if !music::accessibility_snapshot(app) {
                return ffi::UNAVAILABLE;
            }
            if !music::accessibility_value(app, value) {
                return ffi::INVALID_ARGUMENT;
            }
        }
        (Command::MusicScroll, Operation::ScrollAmount(..) | Operation::ScrollPercent(..)) => {
            if !music::accessibility_snapshot(app) {
                return ffi::UNAVAILABLE;
            }
            let count = app_layout(hwnd, app).music_count();
            let Some(p) = app.music.as_mut() else {
                return ffi::UNAVAILABLE;
            };
            let scroll = crate::accessibility::Scroll::new(
                p.view.first_row(count),
                count,
                p.view.rows().len(),
            );
            let first = match scroll_target(scroll, op) {
                Ok(first) => first,
                Err(error) => return error,
            };
            p.view.scroll_to(first, count);
        }
        (Command::Song(id), Operation::ScrollIntoView) => {
            if !music::accessibility_snapshot(app) {
                return ffi::UNAVAILABLE;
            }
            let count = app_layout(hwnd, app).music_count();
            let Some(p) = app.music.as_mut() else {
                return ffi::UNAVAILABLE;
            };
            let Some(index) = p
                .view
                .rows()
                .iter()
                .position(|&i| p.lib.songs()[i].id == *id)
            else {
                return ffi::UNAVAILABLE;
            };
            let scroll = crate::accessibility::Scroll::new(
                p.view.first_row(count),
                count,
                p.view.rows().len(),
            );
            p.view.scroll_to(scroll.reveal(index), count);
        }
        (Command::SourceScroll, Operation::ScrollAmount(..) | Operation::ScrollPercent(..)) => {
            let scroll = app_layout(hwnd, app).accessible_source_scroll(&app.book);
            let first = match scroll_target(scroll, op) {
                Ok(first) => first,
                Err(error) => return error,
            };
            app.book.scroll_to(first, scroll.visible);
        }
        (Command::Source(key), Operation::ScrollIntoView) if *key >= crate::notes::SELECT => {
            let index = *key - crate::notes::SELECT;
            if index >= app.book.project.ids().len() {
                return ffi::UNAVAILABLE;
            }
            let scroll = app_layout(hwnd, app).accessible_source_scroll(&app.book);
            app.book.scroll_to(scroll.reveal(index), scroll.visible);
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
        (Command::Shortcut(sc::Control::OpenDestination(destination)), Operation::Invoke) => {
            if shortcuts::navigation::requirement(app, *destination).is_some() {
                return ffi::NOT_ENABLED;
            }
            shortcuts::select(hwnd, app, sc::Control::OpenDestination(*destination));
        }
        (Command::Shortcut(sc::Control::OpenRehearsal), Operation::Invoke) => {
            if rehearsal::search_requirement(app).is_some() {
                return ffi::NOT_ENABLED;
            }
            shortcuts::select(hwnd, app, sc::Control::OpenRehearsal);
        }
        (Command::Shortcut(key), Operation::Invoke) => shortcuts::select(hwnd, app, *key),
        (Command::RehearsalBack { owner }, Operation::Invoke) => {
            if !app.midi.back_available(*owner) {
                return ffi::UNAVAILABLE;
            }
            rehearsal::command(hwnd, app, 27);
        }
        (Command::ShortcutValue, Operation::Value(value)) => {
            if value.chars().count() > 64 || value.chars().any(char::is_control) {
                return ffi::INVALID_ARGUMENT;
            }
            let Some(p) = app.preferences.as_mut() else {
                return ffi::UNAVAILABLE;
            };
            if !p.replace_query(value) {
                return ffi::UNAVAILABLE;
            }
        }
        _ => return ffi::NOT_SUPPORTED,
    }
    if recovery_input {
        versions::edited(hwnd, app);
    }
    invalidate(hwnd);
    ffi::OK
}
fn focus(hwnd: Handle, app: &mut App, command: &Command) -> i32 {
    match command {
        Command::Data(access) => {
            return scene::data_scene::execute(hwnd, app, access, &Operation::Focus);
        }
        Command::Assessment(action) => {
            if !calibrate::exercise::action_available(app, *action) {
                return ffi::NOT_ENABLED;
            }
            app.focus = Some(action.focus());
        }
        Command::Navigation(action) => {
            if !navigation::enabled(app, *action) {
                return ffi::NOT_ENABLED;
            }
            let layout = app_layout(hwnd, app);
            let Some(index) = navigation::controls(app, &layout)
                .iter()
                .position(|(candidate, _)| candidate == action)
            else {
                return ffi::UNAVAILABLE;
            };
            app.focus = Some(navigation::FOCUS_BASE + index);
        }
        Command::Workspace(action) => {
            if !workspace::enabled(app, *action) {
                return ffi::NOT_ENABLED;
            }
            workspace::learning::change_focus(app, *action);
        }
        Command::Manual(key) => {
            if app.manual.is_none() || !matches!(*key, 4 | 5) {
                return ffi::UNAVAILABLE;
            }
            app.focus = Some(*key);
        }
        Command::Calibration(_) => {
            if !app.calibration.active() {
                return ffi::UNAVAILABLE;
            }
        }
        Command::Piano { action, revision } => {
            let Some(panel) = app.piano_edit.as_mut().filter(|p| p.revision == *revision) else {
                return ffi::UNAVAILABLE;
            };
            if !panel.enabled(*action) {
                return ffi::NOT_ENABLED;
            }
            panel.focus = *action;
        }
        Command::SoundOpen => {
            if !sound::review_allows_sound(app.practice.as_ref()) {
                return ffi::NOT_ENABLED;
            }
            app.focus = None;
        }
        Command::Sound { key, revision } => {
            let guard = sound_permission(&app.sound, *key, *revision, &Operation::Focus);
            if guard != ffi::OK {
                return guard;
            }
            if let Some(picker) = &mut app.sound.picker {
                picker.focus = *key;
            } else {
                app.sound.focus = *key;
            }
        }
        Command::Editor(command) => return scene::selection_tracks::focus(&mut app.book, command),
        Command::Lesson {
            key,
            owner,
            revision,
        } => {
            let guard = lesson_permission(app, *key, *owner, *revision, &Operation::Focus);
            if guard != ffi::OK {
                return guard;
            }
            app.practice.as_mut().unwrap().history_focus = Some(*key);
            app.focus = None;
        }
        Command::Import { key, revision } => {
            let guard = import_permission(app.import.as_ref(), *key, *revision, &Operation::Focus);
            if guard != ffi::OK {
                return guard;
            }
            if app.loading.active() {
                return ffi::NOT_ENABLED;
            }
            if import::accessibility_focus(app, *key).is_err() {
                return ffi::UNAVAILABLE;
            }
        }
        Command::Catalog(hit) => {
            let Some(panel) = &mut app.catalog else {
                return ffi::UNAVAILABLE;
            };
            panel.focus = *hit;
        }
        Command::CatalogValue => {
            let Some(panel) = &mut app.catalog else {
                return ffi::UNAVAILABLE;
            };
            panel.focus = catalog::Hit::Search;
        }
        Command::Text | Command::TextSearch | Command::TextControl(_) => {
            let Some(editor) = &mut app.book.text else {
                return ffi::UNAVAILABLE;
            };
            editor.find = matches!(command, Command::TextSearch);
            editor.focused = if let Command::TextControl(key) = command {
                *key
            } else {
                0
            };
            editor.confirm = 0;
        }
        Command::Home(index) => app.focus = Some(*index),
        Command::Transport(index) => app.focus = Some(*index),
        Command::Volume => app.focus = Some(3),
        Command::Seek => app.focus = Some(playback::SEEK_FOCUS),
        Command::GameEntry => {
            if !game::entry_available(app) {
                return ffi::NOT_ENABLED;
            }
            app.focus = Some(game::ENTRY_FOCUS);
        }
        Command::PerformanceEntry => {
            if !game::entry_available(app) {
                return ffi::NOT_ENABLED;
            }
            app.focus = Some(game::SETUP_FOCUS);
        }
        Command::AssistEntry => {
            if !game::assist_available(app) {
                return ffi::NOT_ENABLED;
            }
            app.focus = Some(game::ASSIST_FOCUS);
        }
        Command::GameReview { key, stamp } => {
            if game::review_stamp(app, *key).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !game::review_action_enabled(hwnd, app, *key) {
                return ffi::NOT_ENABLED;
            }
            game::focus_review(app, *key);
        }
        Command::P09 {
            owner,
            page,
            key,
            picker,
        } => {
            let Some(p) =
                app.game.acapella.as_mut().filter(|p| {
                    p.ui_owner == *owner && p.page == *page && p.picker_stamp() == *picker
                })
            else {
                return ffi::UNAVAILABLE;
            };
            if !p.button_enabled(*key) {
                return ffi::NOT_ENABLED;
            }
            p.focus = *key;
        }
        Command::CompactEdit {
            kind,
            revision,
            action,
        } => {
            if !music::quick::accessibility_edit_focus(app, *kind, *revision, *action) {
                return ffi::UNAVAILABLE;
            }
        }
        Command::Compact(cmd) => {
            if !music::quick::visible(app) {
                return ffi::UNAVAILABLE;
            }
            app.focus = Some(music::quick::FOCUS);
            if let Some(index) = music::quick::MENU.iter().position(|item| item == cmd) {
                app.quick_music.menu_cursor = index;
            }
        }
        Command::CompactSong(_) | Command::CompactScroll => return ffi::NOT_SUPPORTED,
        Command::Hud { key, revision } => {
            if !desktop_settings::hud_allowed(app, *key, *revision) {
                return ffi::UNAVAILABLE;
            }
            app.desktop.hud_focus = Some(*key);
        }
        Command::Tool(key) => {
            app.focus = match *key {
                0x48 => Some(6),
                0x804 => Some(4),
                sc::FILE => Some(5),
                _ => None,
            };
        }
        Command::Entry(key) => app.focus = Some([9, 11, 8, 7][*key]),
        Command::MusicAudit { action, stamp } => {
            let layout = app_layout(hwnd, app);
            let Some(panel) = app.music.as_mut() else {
                return ffi::UNAVAILABLE;
            };
            if music::audit::stamp(panel).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !music::audit::enabled(panel, &layout, *action) {
                return ffi::NOT_ENABLED;
            }
            music::audit::focus(panel, *action);
        }
        Command::Music(key) => {
            if !music::accessibility_snapshot(app) {
                return ffi::UNAVAILABLE;
            }
            let Some(p) = app.music.as_mut() else {
                return ffi::UNAVAILABLE;
            };
            p.focus = *key;
        }
        Command::MusicSet { action, stamp } => {
            if music::accessibility_set_stamp(app, *action).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !music::accessibility_set_enabled(app, *action) {
                return ffi::NOT_ENABLED;
            }
            music::accessibility_set_focus(app, *action);
        }
        Command::MusicDetails { action, stamp } => {
            if music::details::stamp(app, *action).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !music::details::enabled(app, *action) {
                return ffi::NOT_ENABLED;
            }
            music::details::focus(app, *action);
        }
        Command::MusicCover { action, stamp } => {
            if music::covers::stamp(app, *action).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !music::covers::enabled(app, *action) {
                return ffi::NOT_ENABLED;
            }
            music::covers::focus(app, *action);
        }
        Command::MusicTransfer { action, stamp } => {
            if app.music.as_ref().and_then(music::transfer::stamp).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !music::transfer::enabled(app, &app_layout(hwnd, app), *action) {
                return ffi::NOT_ENABLED;
            }
            music::transfer::focus(app, *action);
        }
        Command::MusicContext { item, stamp } => {
            if music::context::stamp(app).as_ref() != Some(stamp) {
                return ffi::UNAVAILABLE;
            }
            if !music::context::enabled(app, *item) {
                return ffi::NOT_ENABLED;
            }
            music::context::focus(app, *item);
        }
        Command::Song(id) => {
            if !music::accessibility_select(app, *id, 3) {
                return ffi::UNAVAILABLE;
            }
        }
        Command::Preserved(request) => {
            if let Err(error) = music::legacy::accessibility_focus(hwnd, app, request) {
                return preserved_error(error);
            }
        }
        Command::Playlist(request) => {
            if let Err(error) = playlist::accessibility_focus(hwnd, app, request) {
                return playlist_error(error);
            }
        }
        Command::MusicValue => {
            if !music::accessibility_snapshot(app) {
                return ffi::UNAVAILABLE;
            }
            let Some(p) = app.music.as_mut() else {
                return ffi::UNAVAILABLE;
            };
            if p.name.is_none() {
                p.focus = music::Action::Search;
            }
        }
        Command::Resume(request) => {
            if !music::resume::accessibility_focus(app, *request) {
                return ffi::UNAVAILABLE;
            }
        }
        Command::Version(action) => {
            if app.history.resume.is_some() {
                return ffi::UNAVAILABLE;
            }
            let Some(panel) = app.history.panel.as_mut() else {
                return ffi::UNAVAILABLE;
            };
            panel.focus = *action;
        }
        Command::VersionItem(entry) => {
            if !versions::accessibility_focus(app, entry) {
                return ffi::UNAVAILABLE;
            }
        }
        Command::VersionName => {
            let Some(panel) = app
                .history
                .panel
                .as_mut()
                .filter(|panel| panel.name.is_some())
            else {
                return ffi::UNAVAILABLE;
            };
            panel.focus = versions::Action::NameField;
        }
        Command::Source(key) => {
            if app.book.streams {
                // UIA can focus the Sound launcher before Invoke. Its live
                // ticket supplies the visible focus and Enter/Tab routing;
                // keep the underlying event-view focus for the owned return.
                // Otherwise a round-trip silently replaces the selected
                // event's navigation focus with the transition button.
                if *key != crate::notes::archive::SOUND {
                    app.book.archive.focus = *key;
                }
            } else if *key == crate::notes::roll_edit::OPEN {
                app.focus = Some(*key);
            } else if *key >= crate::notes::SELECT {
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
            // UIA retains and paints its focus ticket separately. Focusing
            // the Find button must not activate it and replace Button/Invoke
            // with Edit/Value before a client's subsequent Invoke. Likewise,
            // focusing a search result must keep that result on the screen.
            // Activation still goes through the normal shortcuts::select.
            if p.focus != sc::Control::Find && *key != sc::Control::Find {
                p.focus = *key;
            }
        }
        Command::Appearance { action, revision } => {
            let Some(panel) = app
                .appearance
                .panel
                .as_mut()
                .filter(|p| p.revision == *revision)
            else {
                return ffi::UNAVAILABLE;
            };
            panel.focus = *action;
        }
        Command::ShortcutValue => {}
        Command::RehearsalBack { owner } => {
            if !app.midi.back_available(*owner) {
                return ffi::UNAVAILABLE;
            }
        }
        Command::MusicScroll
        | Command::SourceScroll
        | Command::VersionScroll
        | Command::PlaylistScroll(_) => {
            return ffi::NOT_SUPPORTED;
        }
    }
    ffi::OK
}

#[cfg(test)]
mod import_tests {
    use super::*;

    #[test]
    fn sound_buffer_profile_uses_toggle_and_refuses_retired_or_closed_picker() {
        let mut panel = sound::Panel::new(std::path::PathBuf::new());
        panel.open = true;
        panel.picker = Some(sound::midi::Picker::new(
            Vec::new(),
            &None,
            Vec::new(),
            None,
            Vec::new(),
        ));
        let revision = panel.accessibility_revision();
        for key in [sound::BUFFER_PROFILE, sound::REMEMBER] {
            assert_eq!(
                sound_permission(&panel, key, revision, &Operation::Toggle),
                ffi::OK
            );
            assert_eq!(
                sound_permission(&panel, key, revision, &Operation::Invoke),
                ffi::NOT_SUPPORTED
            );
            assert_eq!(
                sound_permission(&panel, key, revision + 1, &Operation::Toggle),
                ffi::UNAVAILABLE
            );
        }
        panel.picker = None;
        assert_ne!(
            sound_permission(&panel, sound::BUFFER_PROFILE, revision, &Operation::Toggle),
            ffi::OK
        );
        panel.open = false;
        assert_eq!(
            sound_permission(&panel, sound::BUFFER_PROFILE, revision, &Operation::Toggle),
            ffi::UNAVAILABLE
        );
    }

    #[test]
    fn saved_review_commands_refuse_replaced_training_and_retired_confirmation() {
        use crate::training::reviews::{Panel, View};
        let mut panel = Panel::default();
        panel.view = View::ConfirmDelete;
        let (owner, revision) = (panel.owner, panel.revision);
        for operation in [Operation::Focus, Operation::Invoke] {
            assert_eq!(
                lesson_owner_permission(Some(&panel), owner, revision, &operation),
                ffi::OK
            );
        }
        assert_eq!(
            lesson_owner_permission(None, owner, revision, &Operation::Invoke),
            ffi::UNAVAILABLE
        );
        assert_eq!(
            lesson_owner_permission(Some(&Panel::default()), owner, revision, &Operation::Invoke),
            ffi::UNAVAILABLE
        );
        // Returning and opening another review cannot retarget a held Delete
        // or Save provider to the new attempt, even in the same Training.
        panel.close();
        panel.view = View::ConfirmDelete;
        for operation in [Operation::Focus, Operation::Invoke] {
            assert_eq!(
                lesson_owner_permission(Some(&panel), owner, revision, &operation),
                ffi::UNAVAILABLE
            );
        }
        assert_eq!(panel.view, View::ConfirmDelete);
        assert!(!panel.busy());
    }

    #[test]
    fn saved_review_permissions_never_turn_selection_value_or_toggle_into_mutations() {
        let panel = crate::training::reviews::Panel::default();
        for operation in [
            Operation::Toggle,
            Operation::Value("delete".into()),
            Operation::Select(0),
        ] {
            assert_eq!(
                lesson_owner_permission(Some(&panel), panel.owner, panel.revision, &operation),
                ffi::NOT_SUPPORTED
            );
        }
        assert!(!panel.opened() && !panel.busy());
        assert!(panel.saved.is_none() && panel.detail.is_none());
    }

    #[test]
    fn saved_clip_prepare_and_return_retire_the_previous_uia_commands() {
        let (mut training, project) = crate::training::saved_clip_fixture();
        let (owner, detail_revision) = (training.reviews.owner, training.reviews.revision);
        let detail = training
            .reviews
            .detail
            .as_ref()
            .unwrap()
            .1
            .encode()
            .unwrap();
        let event = training
            .reviews
            .detail
            .as_ref()
            .unwrap()
            .1
            .snapshot
            .events
            .len()
            - 1;
        training.reviews.event = event;
        let prepared = training.prepare_saved_clip(&project, false).unwrap();
        let mut chart = crate::model::Chart::new(&training.song);
        let (visit, _) = training
            .commit_saved_clip(prepared, &project, &mut chart)
            .unwrap();
        let exercise_revision = training.reviews.revision;
        for operation in [Operation::Focus, Operation::Invoke] {
            assert_eq!(
                lesson_owner_permission(
                    Some(&training.reviews),
                    owner,
                    detail_revision,
                    &operation
                ),
                ffi::UNAVAILABLE
            );
            assert_eq!(
                lesson_owner_permission(
                    Some(&training.reviews),
                    owner,
                    exercise_revision,
                    &operation
                ),
                ffi::OK
            );
        }
        training.exit_saved_clip(visit, &project).unwrap();
        for revision in [detail_revision, exercise_revision] {
            for operation in [Operation::Focus, Operation::Invoke] {
                assert_eq!(
                    lesson_owner_permission(Some(&training.reviews), owner, revision, &operation),
                    ffi::UNAVAILABLE
                );
            }
        }
        assert_eq!(
            lesson_owner_permission(
                Some(&training.reviews),
                owner,
                training.reviews.revision,
                &Operation::Invoke
            ),
            ffi::OK
        );
        assert_eq!(training.reviews.event, event);
        assert_eq!(
            training
                .reviews
                .detail
                .as_ref()
                .unwrap()
                .1
                .encode()
                .unwrap(),
            detail
        );
    }

    #[test]
    fn import_commands_refuse_missing_stale_hidden_and_disabled_owners() {
        let mut panel = import::Panel::default();
        let revision = panel.accessibility_revision();
        assert_eq!(
            import_permission(None, 3, revision, &Operation::Invoke),
            ffi::UNAVAILABLE
        );
        assert_eq!(
            import_permission(
                Some(&panel),
                3,
                revision.wrapping_add(1),
                &Operation::Invoke
            ),
            ffi::UNAVAILABLE
        );
        assert_eq!(
            import_permission(Some(&panel), 3, revision, &Operation::Invoke),
            ffi::OK
        );
        panel.draft = true;
        assert!(!panel.visible(4));
        assert_eq!(
            import_permission(Some(&panel), 4, revision, &Operation::Invoke),
            ffi::UNAVAILABLE
        );
        assert!(!panel.enabled(10));
        assert_eq!(
            import_permission(Some(&panel), 10, revision, &Operation::Invoke),
            ffi::NOT_ENABLED
        );
    }

    #[test]
    fn import_permissions_do_not_convert_unsupported_patterns_into_actions() {
        let panel = import::Panel::default();
        let revision = panel.accessibility_revision();
        assert_eq!(
            import_permission(Some(&panel), 6, revision, &Operation::Toggle),
            ffi::OK
        );
        assert_eq!(
            import_permission(Some(&panel), 6, revision, &Operation::Invoke),
            ffi::NOT_SUPPORTED
        );
        assert_eq!(
            import_permission(Some(&panel), 3, revision, &Operation::Toggle),
            ffi::NOT_SUPPORTED
        );
        assert_eq!(
            import_permission(Some(&panel), 3, revision, &Operation::Select(0)),
            ffi::NOT_SUPPORTED
        );
        assert_eq!(
            import_permission(
                Some(&panel),
                3,
                revision,
                &Operation::Value("ignored".into())
            ),
            ffi::NOT_SUPPORTED
        );
        assert_eq!(panel.focus, 0);
        assert!(panel.from.is_none() && panel.to.is_none());
    }

    #[test]
    fn history_index_selection_cannot_toggle_or_remove_the_selected_kind() {
        let mut panel = import::Panel::default();
        panel.draft = true;
        panel.history = true;
        let revision = panel.accessibility_revision();
        for key in [17, 18] {
            assert_eq!(
                import_permission(Some(&panel), key, revision, &Operation::Select(0)),
                ffi::OK
            );
            assert_eq!(
                import_permission(Some(&panel), key, revision, &Operation::Toggle),
                ffi::NOT_SUPPORTED
            );
            assert_eq!(
                import_permission(Some(&panel), key, revision, &Operation::Select(2)),
                ffi::INVALID_OPERATION
            );
        }
        assert_eq!(
            import_permission(Some(&panel), 16, revision, &Operation::Toggle),
            ffi::OK
        );
        assert_eq!(
            import_permission(Some(&panel), 16, revision, &Operation::Invoke),
            ffi::NOT_SUPPORTED
        );
        assert_eq!(
            import_permission(Some(&panel), 19, revision, &Operation::Select(0)),
            ffi::UNAVAILABLE
        );
        assert_eq!(
            import_permission(Some(&panel), 24, revision, &Operation::Invoke),
            ffi::NOT_ENABLED
        );
    }

    #[test]
    fn saved_archive_mode_is_a_toggle_and_never_authorizes_hidden_destination() {
        let mut panel = import::Panel::default();
        panel.draft = true;
        panel.archived = true;
        let revision = panel.accessibility_revision();
        assert_eq!(
            import_permission(Some(&panel), 25, revision, &Operation::Toggle),
            ffi::OK
        );
        assert_eq!(
            import_permission(Some(&panel), 25, revision, &Operation::Invoke),
            ffi::NOT_SUPPORTED
        );
        assert_eq!(
            import_permission(Some(&panel), 5, revision, &Operation::Invoke),
            ffi::UNAVAILABLE
        );
        assert_eq!(
            import_permission(Some(&panel), 11, revision, &Operation::Invoke),
            ffi::NOT_ENABLED
        );
        assert_eq!(
            import_permission(
                Some(&panel),
                25,
                revision.wrapping_add(1),
                &Operation::Toggle
            ),
            ffi::UNAVAILABLE
        );
    }
}
