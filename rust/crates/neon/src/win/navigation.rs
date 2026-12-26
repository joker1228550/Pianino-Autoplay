//! R2 entries use the existing document and output owners. Navigation never
//! arms P09, emits a key edge or starts the current composition.
use super::*;
use pianino_neon::studio_navigation::{
    Action, ImportAction, ImportState, Mode, Section, Setting, SettingsPage,
};

#[link(name = "user32")]
unsafe extern "system" {
    fn PostMessageW(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> i32;
}

pub(crate) const FOCUS_BASE: usize = 0x2000;

pub(crate) fn visible(app: &App) -> bool {
    app.catalog.is_none()
        && app.music.is_none()
        && app.data.is_none()
        && app.history.panel.is_none()
        && app.preferences.is_none()
        && app.manual.is_none()
        && app.appearance.panel.is_none()
        && app.piano_edit.is_none()
        && !app.game.open
        && !app.sound.open
        && app.midi.step == 0
        && !app.calibration.active()
        && !app.book.open
        && !app.placement.editing()
        && app.import.is_none()
        && app.practice.as_ref().is_none_or(|t| t.panel().is_none())
}

pub(crate) fn enabled(app: &App, action: Action) -> bool {
    if !visible(app) || blocked(app) || app.loading.active() || app.pressed.is_some() {
        return false;
    }
    let idle = !app.state.busy() && !app.player.read().0.busy();
    match action {
        Action::Section(Section::Studio | Section::Learning | Section::Help) => idle,
        Action::Section(Section::MidiCatalog | Section::NotesCatalog) => {
            idle && app.practice.is_none() && app.pending.is_none()
        }
        Action::Section(_) => idle,
        Action::Setting(setting) => {
            idle && !notice_bridge::performing(app)
                && app.settings_page.is_some_and(|page| page.contains(setting))
                && match setting {
                    Setting::Sound => {
                        !app.book.is_home()
                            && source::available(app)
                            && sound::review_allows_sound(app.practice.as_ref())
                    }
                    _ => true,
                }
        }
        Action::Import(action) => {
            idle && app.import_page
                && !notice_bridge::performing(app)
                && import_state(app).unavailable(action).is_none()
        }
        Action::Mode(Mode::Assist) => game::assist_available(app) && idle,
        Action::Mode(_) => {
            idle && source::available(app)
                && !app.book.is_home()
                && !app.book.dirty()
                && app.pending.is_none()
        }
        Action::Computer => idle && !app.book.is_home(),
        Action::Game => game::entry_available(app) && !app.book.is_home(),
        Action::LearningAssist => {
            app.learning_page && source::available(app) && assist_settings::available(app)
        }
        Action::Assess => idle && calibrate::exercise::available(app),
        Action::Calibration => idle && source::available(app),
        Action::Fragment => idle && lesson::enabled(app, 0x42),
        Action::Review => idle && lesson::enabled(app, 0x42) && app.state == Phase::Finished,
    }
}

fn blocked(app: &App) -> bool {
    app.quick_music.more || app.quick_music.edit_kind().is_some() || !modal_owner::close_guard()
}

pub(crate) fn selected(app: &App, action: Action) -> bool {
    match action {
        Action::Section(Section::Studio) => {
            !app.learning_page && app.settings_page.is_none() && !app.import_page
        }
        Action::Section(Section::Learning) => app.learning_page,
        Action::Section(Section::Settings) => app.settings_page.is_some(),
        Action::Section(Section::Import) => app.import_page,
        Action::Mode(Mode::Automatic) => app.practice.is_none(),
        Action::Mode(Mode::Assist) => app.practice.is_some(),
        Action::Computer => true,
        _ => false,
    }
}

pub(crate) fn help(app: &App, action: Action) -> &'static str {
    match action {
        Action::Import(action) => import_state(app)
            .unavailable(action)
            .unwrap_or_else(|| action.description()),
        Action::Setting(Setting::Sound) if app.book.is_home() => {
            "Откройте композицию в Студии для выбора звучания и MIDI-выхода."
        }
        Action::Setting(Setting::Sound) if !sound::review_allows_sound(app.practice.as_ref()) => {
            "Вернитесь из сохранённого учебного фрагмента к исходной композиции для настройки звука."
        }
        Action::Setting(Setting::Execution) => {
            "Параметры подготовки, импорта MIDI, таймингов клавиш и повтора прослушивания."
        }
        Action::Setting(Setting::Back) => "Вернуться к разделам настроек без изменения значений.",
        Action::Setting(setting) => setting.description(),
        Action::Game if app.practice.is_some() => {
            "Завершите локальный Assist перед подготовкой игры. Игровой полуавтомат ещё не подключён."
        }
        Action::Game => {
            "Открыть настройку окна игры, MIDI и акапеллы. Исполнение запускается отдельным действием."
        }
        Action::Mode(Mode::Assist) => {
            "Ваша партия и сопровождение по явно выбранному профилю. Открыть настройку помощи."
        }
        Action::Mode(Mode::Manual) => {
            "Ручная репетиция текущей партии на компьютере. Приложение ждёт ваши нажатия."
        }
        Action::LearningAssist if app.book.is_home() => {
            "Откройте композицию в Студии для обучения с помощью. Оценка навыков доступна и без композиции."
        }
        Action::LearningAssist if app.book.dirty() => {
            "Сохраните текущие правки композиции перед подготовкой обучения с помощью."
        }
        Action::LearningAssist => {
            "Открыть выбор профиля, сложности и распределения нот. Исполнение начнётся после кнопки «Начать» в настройке помощи."
        }
        Action::Assess if app.keyboard != keys::Mapping::Virtual => {
            "Для измерения навыка выберите раскладку Virtual Piano в шапке Studio."
        }
        Action::Assess => {
            "Пройдите короткий тест клавиш и сохраните измеренный профиль. Композиция не требуется."
        }
        Action::Review if app.state != Phase::Finished => {
            "Разбор доступен после завершённой попытки Assist."
        }
        Action::Fragment if app.practice.is_none() => {
            "Сначала подготовьте полуавтоматическую партию и остановите её; затем выберите учебный участок."
        }
        Action::Fragment => {
            "Открыть параметры учебного участка без запуска. Выделенные ноты передаются по учебной сетке; иначе сохраняется текущий диапазон упражнения."
        }
        Action::Computer => {
            "Текущий локальный выход. Устройство и звучание выбираются в разделе «Звучание»."
        }
        Action::Section(Section::MidiCatalog | Section::NotesCatalog) if app.practice.is_some() => {
            "Вернитесь к автоматическому режиму для выбора новой композиции."
        }
        _ => "Выбор открывает раздел без автоматического запуска композиции.",
    }
}

pub(crate) fn activate(hwnd: Handle, app: &mut App, action: Action) {
    if !enabled(app, action) {
        app.hud_error = Some(help(app, action).into());
        invalidate(hwnd);
        return;
    }
    app.focus = None;
    app.hover = None;
    app.hud_error = None;
    // Editor routes retain their Settings return address. Leaving the
    // section explicitly discards only that address, never editor values.
    if !matches!(
        action,
        Action::Setting(_) | Action::Section(Section::Settings | Section::Help)
    ) {
        app.settings_page = None;
    }
    if !matches!(
        action,
        Action::Import(_) | Action::Section(Section::Import | Section::Help)
    ) {
        app.import_page = false;
    }
    match action {
        Action::Section(Section::Studio) => app.learning_page = false,
        Action::Section(Section::Learning) => app.learning_page = true,
        Action::Section(Section::MidiCatalog | Section::NotesCatalog) => {
            app.learning_page = false;
            catalog::open(hwnd, app);
            if let Some(panel) = &mut app.catalog {
                panel.format = if action == Action::Section(Section::MidiCatalog) {
                    crate::catalog::Format::Midi
                } else {
                    crate::catalog::Format::TextNotes
                };
                panel.row = 0;
                panel.top = 0;
            }
        }
        Action::Section(Section::Import) => {
            app.learning_page = false;
            app.import_page = true;
        }
        Action::Import(action) => open_import(hwnd, app, action),
        Action::Section(Section::Recognition) => recognition::open(hwnd, app),
        Action::Section(Section::Settings) => {
            app.learning_page = false;
            app.settings_page = Some(SettingsPage::General);
        }
        Action::Setting(setting) => open_setting(hwnd, app, setting),
        Action::Section(Section::Help) => {
            if let Err(error) = super::help::open(
                hwnd,
                app.ci,
                app.keys,
                app.appearance.applied.text_scale.percent(),
                false,
            ) {
                app.hud_error = Some(error);
            }
        }
        Action::Mode(Mode::Automatic) => {
            app.learning_page = false;
            if app.practice.is_some() {
                game::toggle_assist(hwnd, app);
            }
        }
        Action::Mode(Mode::Assist) => {
            app.learning_page = false;
            if let Err(error) = assist_settings::open(hwnd, app) {
                app.hud_error = Some(error);
            }
        }
        Action::Mode(Mode::Manual) => {
            app.learning_page = false;
            if let Err(error) = manual::enter_local(hwnd, app) {
                app.hud_error = Some(error.into());
            }
        }
        Action::Computer => sound::open(hwnd, app),
        Action::Game => {
            app.learning_page = false;
            game::open_setup(hwnd, app);
        }
        Action::LearningAssist => {
            // Keep the overview and the current take behind the preview.
            // Only a successfully accepted Start leaves Learning.
            if let Err(error) = assist_settings::open(hwnd, app) {
                app.hud_error = Some(error);
            }
        }
        Action::Assess => {
            app.learning_page = false;
            calibrate::exercise::open(hwnd, app);
        }
        Action::Calibration => {
            app.learning_page = false;
            calibrate::command(hwnd, app, 0x75);
        }
        Action::Review => {
            app.learning_page = false;
            lesson::handle(hwnd, app, 0x42);
        }
        Action::Fragment => {
            app.learning_page = false;
            let range = selected_range(app).or_else(|| {
                app.practice
                    .as_ref()
                    .and_then(|t| t.desk.as_ref())
                    .map(|desk| desk.range())
            });
            lesson::handle(hwnd, app, 0x42);
            if let Some(t) = &mut app.practice
                && let Some(desk) = &mut t.desk
            {
                if desk.page == crate::desk::Page::Review {
                    desk.edit_selection(&t.session);
                }
                if desk.page == crate::desk::Page::Setup
                    && let Some(range) = range
                    && desk.grid.len() >= 2
                {
                    let first = desk
                        .grid
                        .partition_point(|&at| at <= range.start)
                        .saturating_sub(1)
                        .min(desk.grid.len() - 2);
                    let last = desk
                        .grid
                        .partition_point(|&at| at < range.end)
                        .clamp(first + 1, desk.grid.len() - 1);
                    desk.first = first;
                    desk.span = last - first;
                }
            }
        }
    }
    sync_layer(hwnd, app);
    invalidate(hwnd);
}

fn import_state(app: &App) -> ImportState {
    ImportState {
        has_document: !app.book.is_home(),
        dirty: app.book.dirty(),
        assist: app.practice.is_some(),
        source_ready: source::available(app),
        pending: app.pending.is_some(),
    }
}

fn open_import(hwnd: Handle, app: &mut App, action: ImportAction) {
    match action {
        ImportAction::OpenFile => document::request(hwnd, app, None),
        ImportAction::New => document::create(hwnd, app),
        ImportAction::AddFiles | ImportAction::AddFolder | ImportAction::Archive => {
            music::open(hwnd, app);
            music::accessibility_action(
                hwnd,
                app,
                match action {
                    ImportAction::AddFiles => music::Action::Add,
                    ImportAction::AddFolder => music::Action::Folder,
                    _ => music::Action::Archive,
                },
            );
        }
        ImportAction::MidiSettings => {
            if let Err(error) = midi_import_settings::open(hwnd, app.ci) {
                app.hud_error = Some(error);
            }
        }
        ImportAction::Catalog => catalog::open(hwnd, app),
        ImportAction::Recognition => recognition::open(hwnd, app),
        ImportAction::Legacy => import::open(app),
        ImportAction::SaveCurrent => source::handle(hwnd, app, 0x45),
        ImportAction::Back => app.import_page = false,
    }
}

pub(crate) fn import_status(app: &App) -> &'static str {
    if app.loading.active() {
        "Открываю композицию… Esc — отменить."
    } else if app.practice.is_some() {
        "Партия Assist сохранена. Для смены источника вернитесь к автоматическому режиму."
    } else if app.book.dirty() {
        "Есть несохранённые правки. Сохраните их перед открытием или созданием партии."
    } else {
        "MIDI · TXT · .autoplay · .pianino — открыть в Студии или добавить в библиотеку."
    }
}

fn open_setting(hwnd: Handle, app: &mut App, setting: Setting) {
    let result = match setting {
        Setting::Sound => {
            sound::open(hwnd, app);
            Ok(())
        }
        Setting::Shortcuts => {
            shortcuts::editor(hwnd, app);
            Ok(())
        }
        Setting::Appearance => app.appearance.open().map_err(str::to_owned),
        Setting::Execution => {
            app.settings_page = Some(SettingsPage::Execution);
            Ok(())
        }
        Setting::Data => {
            shortcuts::open_data(hwnd, app);
            Ok(())
        }
        Setting::Updates => super::open_updates(hwnd, app),
        Setting::Notifications => {
            notice_bridge::open(hwnd, app, true);
            Ok(())
        }
        Setting::Preparation => preparation_settings::open(hwnd, app.ci),
        Setting::MidiImport => midi_import_settings::open(hwnd, app.ci),
        Setting::KeyboardTiming => keyboard_timing_settings::open(hwnd, app.ci),
        Setting::Playback => playback_settings::open(hwnd, app.ci),
        Setting::Back => {
            app.settings_page = Some(SettingsPage::General);
            Ok(())
        }
    };
    if let Err(error) = result {
        app.hud_error = Some(error);
    }
}

pub(crate) fn settings_status(app: &App) -> &'static str {
    if app.settings_page == Some(SettingsPage::Execution) {
        "Параметры действуют после сохранения в выбранном разделе."
    } else if app.book.is_home() {
        "Звук доступен после открытия композиции. Остальные разделы готовы."
    } else if !sound::review_allows_sound(app.practice.as_ref()) {
        "Для настройки звука вернитесь к исходной композиции."
    } else {
        "Выберите раздел. Возврат сохраняет текущую композицию и режим."
    }
}

fn selected_range(app: &App) -> Option<std::ops::Range<u64>> {
    let clock = &app.book.project.song().tempo_map;
    let mut range: Option<std::ops::Range<u64>> = None;
    for id in app.book.selected_ids() {
        let info = app.book.project.info(*id)?;
        if info.index.is_none() || info.edited.channel == 9 {
            continue;
        }
        let start = clock.tick_to_frame(info.edited.start_tick, pianino_preview::RATE)?;
        let end = clock.tick_to_frame(info.edited.end_tick, pianino_preview::RATE)?;
        if end <= start {
            continue;
        }
        range = Some(match range {
            Some(range) => range.start.min(start)..range.end.max(end),
            None => start..end,
        });
    }
    range
}

pub(crate) fn learning_summary(app: &App) -> Vec<String> {
    let Some(training) = &app.practice else {
        return vec![
            if app.book.is_home() {
                "Композиция не выбрана".into()
            } else {
                app.title.clone()
            },
            "Измеренный профиль для текущей партии не выбран.".into(),
            if app.book.is_home() {
                "Для обучения с помощью откройте композицию в Студии.".into()
            } else {
                "«Начать обучение с помощью» откроет профиль и распределение нот.".into()
            },
            if app.book.is_home() {
                "Оценка навыков доступна без композиции.".into()
            } else {
                "Упражнение и разбор станут доступны после подготовки партии.".into()
            },
        ];
    };
    let choice = crate::training::setup::Choice::current(training);
    let profile = crate::training::profile::summary(training.skill.as_ref());
    let assigned = training.session.assigned();
    let human = assigned.iter().filter(|&&human| human).count();
    let mut lines = vec![format!(
        "{} · {} · {}% · ваша партия {}, сопровождение {}",
        if choice.fixed {
            "Фиксированная помощь"
        } else {
            "Адаптивно, потолок"
        },
        choice.level.label(),
        choice.speed,
        human,
        assigned.len() - human
    )];
    lines.extend(profile.lines().map(str::to_owned));
    if lines.len() < 4 {
        lines.push(format!("Композиция: {}", app.title));
    }
    lines
}

pub(crate) fn controls(
    app: &App,
    layout: &canvas::Layout,
) -> Vec<(Action, crate::accessibility::Bounds)> {
    if !visible(app) || blocked(app) {
        return Vec::new();
    }
    layout.navigation_controls(app)
}

pub(super) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    if !visible(app) || blocked(app) {
        return false;
    }
    let secondary = app.learning_page || app.settings_page.is_some() || app.import_page;
    if matches!(msg, 0x200..=0x202) {
        let hit = layout.navigation_hit(app, lp as i16 as i32, (lp >> 16) as i16 as i32);
        if let Some(action) = hit {
            if msg == 0x201 {
                activate(hwnd, app, action);
            }
            return true;
        }
        return secondary;
    }
    if matches!(msg, 0x100 | 0x104) && lp & (1 << 30) == 0 {
        // F6 moves between the main workspace and its named navigation.
        // It is only used with Alt; ordinary calibration F6 remains intact.
        let alt = unsafe { GetKeyState(18) < 0 };
        let ctrl = unsafe { GetKeyState(17) < 0 };
        let shift = unsafe { GetKeyState(16) < 0 };
        if secondary && msg == 0x104 && wp == 0x73 && lp & (1 << 29) != 0 {
            // Preserve the system close shortcut through Studio's ordinary
            // dirty-save, worker and updater guards on the outer pump.
            unsafe { PostMessageW(hwnd, 0x10, 0, 0) };
            return true;
        }
        if secondary && !alt && !shift && wp <= 255 {
            let key = wp as u16 | if ctrl { sc::CTRL } else { 0 };
            if app.keys.resolve(sc::STUDIO, key) == Some(sc::STOP) {
                notice_bridge::stop(hwnd, app);
                return true;
            }
            if sc::main_search(&app.keys, sc::STUDIO, key) {
                shortcuts::search(hwnd, app);
                return true;
            }
        }
        if wp == 0x75 && alt {
            app.focus = if app.focus.is_some_and(|v| v >= FOCUS_BASE) && !secondary {
                Some(0)
            } else {
                Some(FOCUS_BASE)
            };
            invalidate(hwnd);
            return true;
        }
        if wp == 9 && (secondary || app.focus.is_some_and(|v| v >= FOCUS_BASE)) && !alt && !ctrl {
            let indices: Vec<_> = controls(app, layout)
                .into_iter()
                .enumerate()
                .filter(|(_, (action, _))| enabled(app, *action))
                .map(|(i, _)| i)
                .collect();
            if indices.is_empty() {
                return false;
            }
            let reverse = unsafe { GetKeyState(16) < 0 };
            let old = app
                .focus
                .and_then(|v| v.checked_sub(FOCUS_BASE))
                .and_then(|v| indices.iter().position(|&i| i == v));
            let index = if reverse {
                old.map_or(indices.len() - 1, |i| {
                    (i + indices.len() - 1) % indices.len()
                })
            } else {
                old.map_or(0, |i| (i + 1) % indices.len())
            };
            app.focus = Some(FOCUS_BASE + indices[index]);
            invalidate(hwnd);
            return true;
        }
        if !alt
            && !ctrl
            && !shift
            && matches!(wp, 13 | 32)
            && let Some(index) = app.focus.and_then(|v| v.checked_sub(FOCUS_BASE))
        {
            if let Some((action, _)) = controls(app, layout).get(index).copied() {
                activate(hwnd, app, action);
            }
            return true;
        }
        if wp == 27 && secondary {
            match app.settings_page {
                Some(SettingsPage::Execution) => app.settings_page = Some(SettingsPage::General),
                Some(SettingsPage::General) => app.settings_page = None,
                None => {
                    app.learning_page = false;
                    app.import_page = false;
                }
            }
            app.focus = None;
            sync_layer(hwnd, app);
            invalidate(hwnd);
            return true;
        }
    }
    // No hidden Studio transport or piano target can consume input while a
    // section page owns the workspace. Repeated keys and double clicks are
    // included, not just the first down edge handled above.
    secondary && pianino_neon::studio_navigation::owns_workspace_input(msg)
}
