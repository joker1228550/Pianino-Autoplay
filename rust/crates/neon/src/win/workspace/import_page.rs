//! Import landing delegates to existing owners. Merely visiting never opens a
//! picker, changes a document, copies a file or starts an audio route.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    MidiFile,
    Files,
    Folder,
    Notes,
    New,
    Settings,
    Profile,
    Back,
}

impl Action {
    pub(crate) const ALL: [Self; 8] = [
        Self::MidiFile,
        Self::Files,
        Self::Folder,
        Self::Notes,
        Self::New,
        Self::Settings,
        Self::Profile,
        Self::Back,
    ];
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::MidiFile => "workspace.import.midi",
            Self::Files => "workspace.import.files",
            Self::Folder => "workspace.import.folder",
            Self::Notes => "workspace.import.notes",
            Self::New => "workspace.import.new",
            Self::Settings => "workspace.import.settings",
            Self::Profile => "workspace.import.profile",
            Self::Back => "workspace.import.back",
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::MidiFile => "Открыть MIDI или проект",
            Self::Files => "Добавить файлы",
            Self::Folder => "Добавить папку",
            Self::Notes => "Virtual Piano · каталог нот",
            Self::New => "Новая буквенная партия",
            Self::Settings => "Настройки импорта MIDI",
            Self::Profile => "Перенос профиля",
            Self::Back => "Вернуться в студию",
        }
    }
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::MidiFile => "Выберите файл; исходный темп сохраняется.",
            Self::Files => "Пакетное добавление в существующую библиотеку.",
            Self::Folder => "Проверка и импорт файлов из выбранной папки.",
            Self::Notes => "Поиск и открытие нот через действующий каталог.",
            Self::New => "Открыть пустой редактор для вставки буквенных нот.",
            Self::Settings => "Октава и параметры преобразования MIDI.",
            Self::Profile => "Перенос прежних данных. Доступен из пустой студии.",
            Self::Back => "Сохранить текущую композицию без изменений.",
        }
    }
}

pub(crate) fn available(app: &App, action: Action) -> bool {
    app.workspace_import.is_some() && base(app) && (action != Action::Profile || app.book.is_home())
}

pub(in crate::win) fn activate(hwnd: Handle, app: &mut App, action: Action) -> bool {
    if !enabled(hwnd) || !available(app, action) {
        return false;
    }
    accessibility::product_focus();
    app.workspace_import = None;
    match action {
        Action::MidiFile => {
            document::request(hwnd, app, None);
            retain_after_request(app, action);
        }
        Action::Files | Action::Folder => {
            music::open(hwnd, app);
            if app.music.is_some() {
                music::accessibility_action(
                    hwnd,
                    app,
                    if action == Action::Files {
                        music::Action::Add
                    } else {
                        music::Action::Folder
                    },
                );
            } else {
                app.workspace_import = Some(action);
            }
        }
        Action::Notes => {
            if !catalog_page(hwnd, app, Page::Notes) {
                app.workspace_import = Some(action);
            }
        }
        Action::New => document::create(hwnd, app),
        Action::Settings => {
            app.workspace_import = Some(action);
            if let Err(error) = midi_import_settings::open(hwnd, app.ci) {
                app.hud_error = Some(error);
            }
        }
        Action::Profile => import::open(app),
        Action::Back => {}
    }
    invalidate(hwnd);
    true
}

pub(in crate::win) fn route(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> bool {
    let Some(focus) = app.workspace_import else {
        return false;
    };
    // A native modal owner or an actual async document operation retains
    // its original message/close contract. Do not intercept WM_CLOSE.
    match msg {
        0x100 if lp & (1 << 30) == 0 => {
            accessibility::product_focus();
            match wp {
                27 => {
                    activate(hwnd, app, Action::Back);
                }
                9 | 0x25..=0x28 => {
                    let back =
                        wp == 0x25 || wp == 0x26 || (wp == 9 && unsafe { GetKeyState(16) < 0 });
                    let i = Action::ALL.iter().position(|&a| a == focus).unwrap_or(0);
                    for step in 1..=Action::ALL.len() {
                        let offset = if back { Action::ALL.len() - step } else { step };
                        let next = Action::ALL[(i + offset) % Action::ALL.len()];
                        if available(app, next) {
                            app.workspace_import = Some(next);
                            break;
                        }
                    }
                }
                13 | 32 => {
                    activate(hwnd, app, focus);
                }
                _ => {}
            }
            invalidate(hwnd);
            true
        }
        0x100..=0x109 => true,
        0x201 => {
            let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
            if let Some(action) = app_layout(hwnd, app).workspace_import_hit(x, y) {
                activate(hwnd, app, action);
            }
            true
        }
        0x200..=0x20e => true,
        0x233 => {
            app.workspace_import = None;
            document::request(hwnd, app, Some(wp));
            retain_after_request(app, focus);
            true
        }
        _ => false,
    }
}

fn retain_after_request(app: &mut App, action: Action) {
    if app.loading.active() {
        app.loading.return_to_workspace_import(action);
    } else if base(app) {
        app.workspace_import = Some(action);
    }
}
