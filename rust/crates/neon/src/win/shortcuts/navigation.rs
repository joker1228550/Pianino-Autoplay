//! K01 visits existing screens; the destination still owns every active action.
use super::*;
use sc::Destination as D;

#[derive(Default)]
pub(crate) struct Owner {
    origin: Option<Context>,
    visit: Option<Visit>,
    opening: bool,
}

struct Document {
    // The snapshot retains the immutable archive allocation. Comparing its
    // original-song address permits edits but cannot mistake a reopened file
    // (even identical bytes) for the source that owned this navigation visit.
    _retained: pianino_midi::ProjectSnapshot,
    original: usize,
}
impl Document {
    fn new(app: &App) -> Self {
        Self {
            _retained: app.book.project.snapshot(),
            original: std::ptr::from_ref(app.book.project.original()) as usize,
        }
    }
    fn matches(&self, app: &App) -> bool {
        self.original == std::ptr::from_ref(app.book.project.original()) as usize
    }
}

struct Context {
    document: Document,
    source_view: crate::notes::roll_edit::SourceView,
    focus: Option<usize>,
    workspace_focus: Option<workspace::Action>,
    accessible_focus: Option<accessibility::FocusBookmark>,
    learning: bool,
    learning_tab: workspace::LearningTab,
    learning_page: bool,
    settings_page: Option<pianino_neon::studio_navigation::SettingsPage>,
    import_page: bool,
}
impl Context {
    fn new(app: &App) -> Self {
        Self {
            document: Document::new(app),
            source_view: crate::notes::roll_edit::SourceView::new(&app.book),
            focus: app.focus,
            workspace_focus: accessibility::focused_workspace_action().or(app.workspace.focus),
            accessible_focus: accessibility::bookmark_focus(),
            learning: app.workspace.learning,
            learning_tab: app.workspace.learning_tab,
            learning_page: app.learning_page,
            settings_page: app.settings_page,
            import_page: app.import_page,
        }
    }
    fn restore(self, app: &mut App, focus: bool) {
        if !self.document.matches(app) {
            return;
        }
        self.source_view.restore(&mut app.book);
        app.workspace.learning = self.learning;
        app.workspace.learning_tab = self.learning_tab;
        app.learning_page = self.learning_page;
        app.settings_page = self.settings_page;
        app.import_page = self.import_page;
        if focus {
            app.focus = self.focus;
            app.workspace.focus = self.workspace_focus;
            accessibility::restore_focus(self.accessible_focus);
        }
    }
}

struct Visit {
    editor: Editor,
    destination: D,
    context: Context,
}

pub(super) fn remember(app: &mut App) {
    // A fresh palette owns its actual initiator, including after another
    // ordinary route closed the previous editor. A retained visit never
    // replaces its original initiator while the child owns input.
    if app.command_search.visit.is_none() {
        app.command_search.origin = Some(Context::new(app));
    }
}

pub(super) fn close(app: &mut App) {
    let owner = std::mem::take(&mut app.command_search);
    app.preferences = None;
    app.hover = None;
    app.workspace.hover = None;
    accessibility::product_focus();
    if let Some(origin) = owner.origin {
        origin.restore(app, true);
    }
}

/// One read-only admission result drives paint, UIA, Enter and pointer input.
pub(crate) fn context(app: &App) -> String {
    if app.book.is_home() {
        "Контекст: композиция ещё не открыта".into()
    } else {
        format!(
            "Контекст: {} · {}",
            if app.workspace.learning {
                "Обучение"
            } else {
                "Студия"
            },
            workspace::mode(app).label()
        )
    }
}

pub(crate) fn requirement(app: &App, destination: D) -> Option<&'static str> {
    let Some(editor) = app.preferences.as_ref() else {
        return Some("Выберите экран в поиске команд");
    };
    if editor.focus != C::Find || editor.selected_destination() != Some(destination) {
        return Some("Выберите этот результат в поиске команд");
    }
    if editor.draft != app.keys {
        return Some("Сначала сохраните или отмените изменения клавиш");
    }
    if app.loading.active() || app.pending.is_some() {
        return Some("Дождитесь завершения подготовки композиции");
    }
    if app.state.busy() || app.player.read().0.busy() || source::busy(app) {
        return Some("Сначала остановите текущее прослушивание");
    }
    if app.calibration.busy() || app.calibration.active() || app.midi.input_active() {
        return Some("Завершите проверку или запись и дождитесь освобождения устройства");
    }
    if app.pressed.is_some()
        || app.placement.editing()
        || app.book.open
        || app.game.open
        || app.sound.open
        || app.midi.step != 0
        || app.music.is_some()
        || app.catalog.is_some()
        || app.data.is_some()
        || app.history.panel.is_some()
        || app.import.is_some()
        || app.appearance.panel.is_some()
        || app.piano_edit.is_some()
        || !modal_owner::close_guard()
    {
        return Some("Закройте текущую панель и завершите ввод");
    }
    if app.manual.is_some() {
        return Some("Сначала вернитесь из ручного ввода в Студию");
    }
    if app.practice.as_ref().is_some_and(|t| {
        t.active || t.is_saved_clip_active() || t.reviews.opened() || t.history_busy()
    }) {
        return Some("Завершите текущий проход и вернитесь к выбору фрагмента");
    }
    if matches!(
        destination,
        D::Assist | D::Game | D::Versions | D::Notes | D::Tracks
    ) && app.book.is_home()
    {
        return Some("Сначала откройте композицию в Студии");
    }
    if matches!(destination, D::Assist | D::Game) && app.book.dirty() {
        return Some("Сначала сохраните текущую редакцию композиции");
    }
    if destination == D::Assist && app.game.active.is_some() {
        return Some("Вернитесь из подготовленной игровой партии к исходной композиции");
    }
    if matches!(
        destination,
        D::Game | D::Versions | D::Notes | D::Tracks | D::Library | D::MidiCatalog | D::NoteCatalog
    ) && app.practice.is_some()
    {
        return Some("Сначала вернитесь из обучения к исходной композиции");
    }
    if destination == D::Game && app.music_link.is_none() {
        return Some("Сначала откройте композицию из «Моя музыка»");
    }
    if destination == D::Tracks && !app.book.has_tracks() {
        return Some("В этом источнике нет отдельных дорожек");
    }
    if matches!(destination, D::Recognition | D::Models) {
        return recognition::navigation::requirement(destination == D::Models);
    }
    None
}

fn opened(app: &App, destination: D) -> bool {
    match destination {
        D::Assist => assist_settings::opened(),
        D::Learning => app.workspace.learning,
        D::Game => app.game.open || app.game.acapella.is_some(),
        D::Sound => app.sound.open || sound::busy(app),
        D::Notes => app.book.open,
        D::Tracks => app.book.open && app.book.rack.is_some(),
        D::Versions => app.history.panel.is_some(),
        D::Library => app.music.is_some(),
        D::MidiCatalog | D::NoteCatalog => app.catalog.is_some(),
        D::Import => app.import_page,
        D::LegacyImport => app.import.is_some(),
        D::Settings => app.settings_page.is_some(),
        // Native windows and the existing Data overlay leave the exact
        // palette alive underneath. They do not park another editor.
        D::Recognition | D::Models | D::NotificationCenter | D::NotificationSettings | D::Data => {
            false
        }
    }
}

fn open_retaining_editor(
    hwnd: Handle,
    app: &mut App,
    destination: D,
) -> Option<Result<(), String>> {
    match destination {
        D::Recognition | D::Models => Some(recognition::navigation::open(
            hwnd,
            app,
            destination == D::Models,
        )),
        D::NotificationCenter | D::NotificationSettings => {
            let page = if destination == D::NotificationSettings {
                notifications::Page::Settings
            } else {
                notifications::Page::Center
            };
            let busy = notice_bridge::performing(app);
            app.notifications.set_stop_binding(app.keys.0[2]);
            app.notifications.sync(hwnd, busy);
            Some(app.notifications.open_deferred(hwnd, page))
        }
        D::Data => {
            open_data(hwnd, app);
            Some(if app.data.is_some() {
                Ok(())
            } else {
                Err("Закройте текущую операцию перед открытием данных.".into())
            })
        }
        _ => None,
    }
}

pub(super) fn open(hwnd: Handle, app: &mut App, destination: D) {
    if let Some(reason) = requirement(app, destination) {
        if let Some(editor) = app.preferences.as_mut() {
            editor.notice = reason.into();
        }
        invalidate(hwnd);
        return;
    }
    if let Some(result) = open_retaining_editor(hwnd, app, destination) {
        if let Err(reason) = result
            && let Some(editor) = app.preferences.as_mut()
        {
            editor.notice = reason;
        }
        // Modeless native tools may keep working independently. Retaining
        // the palette directly lets their ordinary close return to Find
        // without closing a queue, consuming its draft, or starting output.
        sync_layer(hwnd, app);
        invalidate(hwnd);
        return;
    }
    let context = Context::new(app);
    let editor = app.preferences.take().expect("checked search owner");
    app.command_search.opening = true;
    app.focus = None;
    app.workspace.focus = None;
    accessibility::product_focus();
    let action = match destination {
        D::Assist => Some(workspace::Action::Setup),
        D::Learning => Some(workspace::Action::Navigate(
            workspace::Destination::Learning,
        )),
        D::Sound => Some(workspace::Action::Sound),
        D::Notes => Some(workspace::Action::Notes),
        D::Tracks => Some(workspace::Action::Tracks),
        D::Versions => Some(workspace::Action::Versions),
        D::Library => Some(workspace::Action::Library),
        D::MidiCatalog => Some(workspace::Action::Navigate(
            workspace::Destination::MidiCatalog,
        )),
        D::NoteCatalog => Some(workspace::Action::Navigate(
            workspace::Destination::NoteCatalog,
        )),
        D::Import => Some(workspace::Action::Navigate(workspace::Destination::Import)),
        D::Settings => Some(workspace::Action::Navigate(
            workspace::Destination::Settings,
        )),
        D::Game | D::LegacyImport => None,
        D::Recognition | D::Models | D::NotificationCenter | D::NotificationSettings | D::Data => {
            unreachable!("destination handled while retaining the palette")
        }
    };
    if let Some(action) = action {
        workspace::activate(hwnd, app, action);
    } else if destination == D::LegacyImport {
        import::open(app);
    } else if let Err(reason) = game::open_direct(hwnd, app) {
        app.hud_error = Some(reason.into());
    }
    app.command_search.opening = false;
    if opened(app, destination) {
        app.command_search.visit = Some(Visit {
            editor,
            destination,
            context,
        });
    } else {
        context.restore(app, false);
        app.preferences = Some(editor);
        if let Some(editor) = app.preferences.as_mut() {
            editor.notice = app
                .hud_error
                .take()
                .unwrap_or_else(|| "Не удалось открыть экран. Поиск сохранён.".into());
        }
    }
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

/// An explicit sidebar navigation leaves the search visit. Back/Escape in
/// the destination itself instead reaches poll(), which restores its query.
pub(in crate::win) fn depart(app: &mut App) {
    if !app.command_search.opening {
        app.command_search = Owner::default();
    }
}

pub(in crate::win) fn poll(hwnd: Handle, app: &mut App) -> bool {
    if app.command_search.opening {
        return false;
    }
    let Some(visit) = app.command_search.visit.as_ref() else {
        return false;
    };
    // An explicit source replacement or performance takes ownership. Never
    // cover it with an old query or restore UI state belonging to another file.
    if !visit.context.document.matches(app) || app.state.busy() || app.player.read().0.busy() {
        app.command_search = Owner::default();
        return false;
    }
    if opened(app, visit.destination) || source::busy(app) || !modal_owner::close_guard() {
        return false;
    }
    // Tracks was entered directly from search. Its ordinary Back releases
    // the rack to Notes; the retained context then closes that intermediate
    // page as part of this same visit, without undoing any applied edits.
    let returned_tracks = visit.destination == D::Tracks && app.book.rack.is_none();
    if app.game.open
        || app.sound.open
        || app.book.open && !returned_tracks
        || app.catalog.is_some()
        || app.music.is_some()
        || app.data.is_some()
        || app.history.panel.is_some()
        || app.import.is_some()
        || app.calibration.active()
        || app.midi.step != 0
        || app.preferences.is_some()
        || app.appearance.panel.is_some()
    {
        app.command_search = Owner::default();
        return false;
    }
    let mut visit = app.command_search.visit.take().expect("checked visit");
    let returning_focus = visit.context.accessible_focus.take();
    visit.context.restore(app, false);
    app.preferences = Some(visit.editor);
    app.focus = None;
    app.workspace.focus = None;
    app.hover = None;
    accessibility::product_focus();
    accessibility::restore_focus(returning_focus);
    sync_layer(hwnd, app);
    invalidate(hwnd);
    true
}

#[cfg(test)]
mod tests;
