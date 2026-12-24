//! Native section landings delegate to existing owners. Merely visiting
//! never opens a picker, changes the document or starts an audio route.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    MidiFile,
    Files,
    Folder,
    MidiCatalog,
    PasteLink,
    Notes,
    New,
    Settings,
    Profile,
    Back,
    Sound,
    MidiInput,
    AudioDiagnostics,
    PreviewBack,
    Assist,
    Calibration,
    TrainingGuide,
    TrainingBack,
    Instructions,
    DiagnosticExport,
    Sources,
    HelpBack,
    RecognitionQueue,
    RecognitionDiagnostics,
    RecognitionHelp,
    RecognitionBack,
    OverlayEdit,
    OverlayToggle,
    OverlayHelp,
    OverlayBack,
    PreviewManual,
    PreviewKeys,
    PreviewWave,
    PreviewTracks,
}

impl Action {
    pub(crate) const HOVER_COUNT: usize = Self::PreviewTracks as usize + 1;
    pub(crate) const ALL: [Self; 10] = [
        Self::MidiFile,
        Self::Files,
        Self::Folder,
        Self::MidiCatalog,
        Self::PasteLink,
        Self::Notes,
        Self::New,
        Self::Settings,
        Self::Profile,
        Self::Back,
    ];
    const PREVIEW: [Self; 8] = [
        Self::Sound,
        Self::PreviewManual,
        Self::MidiInput,
        Self::PreviewKeys,
        Self::PreviewWave,
        Self::PreviewTracks,
        Self::AudioDiagnostics,
        Self::PreviewBack,
    ];
    const TRAINING: [Self; 4] = [
        Self::Assist,
        Self::Calibration,
        Self::TrainingGuide,
        Self::TrainingBack,
    ];
    const HELP: [Self; 4] = [
        Self::Instructions,
        Self::DiagnosticExport,
        Self::Sources,
        Self::HelpBack,
    ];

    const RECOGNITION: [Self; 4] = [
        Self::RecognitionQueue,
        Self::RecognitionDiagnostics,
        Self::RecognitionHelp,
        Self::RecognitionBack,
    ];
    const OVERLAY: [Self; 4] = [
        Self::OverlayEdit,
        Self::OverlayToggle,
        Self::OverlayHelp,
        Self::OverlayBack,
    ];

    pub(crate) fn page(self) -> Page {
        match self {
            Self::Sound
            | Self::MidiInput
            | Self::AudioDiagnostics
            | Self::PreviewBack
            | Self::PreviewManual
            | Self::PreviewKeys
            | Self::PreviewWave
            | Self::PreviewTracks => Page::Preview,
            Self::Assist | Self::Calibration | Self::TrainingGuide | Self::TrainingBack => {
                Page::Training
            }
            Self::Instructions | Self::DiagnosticExport | Self::Sources | Self::HelpBack => {
                Page::Help
            }
            Self::RecognitionQueue
            | Self::RecognitionDiagnostics
            | Self::RecognitionHelp
            | Self::RecognitionBack => Page::Recognition,
            Self::OverlayEdit | Self::OverlayToggle | Self::OverlayHelp | Self::OverlayBack => {
                Page::Overlay
            }
            _ => Page::Import,
        }
    }

    pub(crate) fn actions(self) -> &'static [Self] {
        match self.page() {
            Page::Preview => &Self::PREVIEW,
            Page::Training => &Self::TRAINING,
            Page::Help => &Self::HELP,
            Page::Recognition => &Self::RECOGNITION,
            Page::Overlay => &Self::OVERLAY,
            _ => &Self::ALL,
        }
    }

    fn back(self) -> Self {
        match self.page() {
            Page::Preview => Self::PreviewBack,
            Page::Training => Self::TrainingBack,
            Page::Help => Self::HelpBack,
            Page::Recognition => Self::RecognitionBack,
            Page::Overlay => Self::OverlayBack,
            _ => Self::Back,
        }
    }

    pub(crate) fn heading(self) -> &'static str {
        match self.page() {
            Page::Preview => "Предпросмотр и звук",
            Page::Training => "Обучение и калибровка",
            Page::Help => "Помощь и поддержка",
            Page::Recognition => "Аудио и YouTube → MIDI",
            Page::Overlay => "Оверлей нот",
            _ => "Добавить музыку в студию",
        }
    }

    pub(crate) fn introduction(self) -> &'static str {
        match self.page() {
            Page::Preview => "Выберите локальный инструмент. Игровой ввод не запускается.",
            Page::Training => "Выберите тренировку или проверку задержки.",
            Page::Help => "Инструкции, диагностика и каталог источников.",
            Page::Recognition => "Подготовьте источник, выберите модель и запустите задачу явно.",
            Page::Overlay => "Настройка размещения и отдельное включение оверлея.",
            _ => "Выберите источник. Музыка не изменится до подтверждения операции.",
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::MidiFile => "workspace.import.midi",
            Self::Files => "workspace.import.files",
            Self::Folder => "workspace.import.folder",
            Self::MidiCatalog => "workspace.import.midi-catalog",
            Self::PasteLink => "workspace.import.paste-link",
            Self::Notes => "workspace.import.notes",
            Self::New => "workspace.import.new",
            Self::Settings => "workspace.import.settings",
            Self::Profile => "workspace.import.profile",
            Self::Back => "workspace.import.back",
            Self::Sound => "workspace.preview.sound",
            Self::MidiInput => "workspace.preview.midi-input",
            Self::AudioDiagnostics => "workspace.preview.audio-diagnostics",
            Self::PreviewBack => "workspace.preview.back",
            Self::Assist => "workspace.training.assist",
            Self::Calibration => "workspace.training.calibration",
            Self::TrainingGuide => "workspace.training.guide",
            Self::TrainingBack => "workspace.training.back",
            Self::Instructions => "workspace.help.instructions",
            Self::DiagnosticExport => "workspace.help.diagnostics",
            Self::Sources => "workspace.help.sources",
            Self::HelpBack => "workspace.help.back",
            Self::RecognitionQueue => "workspace.recognition.queue",
            Self::RecognitionDiagnostics => "workspace.recognition.diagnostics",
            Self::RecognitionHelp => "workspace.recognition.help",
            Self::RecognitionBack => "workspace.recognition.back",
            Self::OverlayEdit => "workspace.overlay.edit",
            Self::OverlayToggle => "workspace.overlay.toggle",
            Self::OverlayHelp => "workspace.overlay.help",
            Self::OverlayBack => "workspace.overlay.back",
            Self::PreviewManual => "workspace.preview.manual",
            Self::PreviewKeys => "workspace.preview.keys",
            Self::PreviewWave => "workspace.preview.wave",
            Self::PreviewTracks => "workspace.preview.tracks",
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::MidiFile => "Открыть MIDI или проект",
            Self::Files => "Добавить файлы",
            Self::Folder => "Добавить папку",
            Self::MidiCatalog => "Найти MIDI",
            Self::PasteLink => "Импорт по ссылке",
            Self::Notes => "Virtual Piano · каталог нот",
            Self::New => "Новая буквенная партия",
            Self::Settings => "Настройки импорта MIDI",
            Self::Profile => "Перенос профиля",
            Self::Sound => "Локальное прослушивание",
            Self::PreviewManual => "Играть самому",
            Self::PreviewKeys => "Клавиши в студии",
            Self::PreviewWave => "Звуковая волна в студии",
            Self::PreviewTracks => "Дорожки текущей партии",
            Self::MidiInput => "MIDI-вход и запись",
            Self::AudioDiagnostics => "Диагностика аудио",
            Self::Assist => "Assist и уроки",
            Self::Calibration => "Калибровка задержки",
            Self::TrainingGuide => "Руководство по обучению",
            Self::Instructions => "Инструкции и первый запуск",
            Self::DiagnosticExport => "Отчёт диагностики",
            Self::Sources => "Все источники нот и MIDI",
            Self::RecognitionQueue => "Открыть распознавание",
            Self::RecognitionDiagnostics => "Отчёт диагностики",
            Self::RecognitionHelp => "Руководство по распознаванию",
            Self::OverlayEdit => "Настроить положение",
            Self::OverlayToggle => "Показать / скрыть оверлей",
            Self::OverlayHelp => "Руководство по оверлею",
            Self::Back
            | Self::PreviewBack
            | Self::TrainingBack
            | Self::HelpBack
            | Self::RecognitionBack
            | Self::OverlayBack => "Вернуться в студию",
        }
    }
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::MidiFile => "Выберите файл; исходный темп сохраняется.",
            Self::Files => "Пакетное добавление в существующую библиотеку.",
            Self::Folder => "Проверка и импорт файлов из выбранной папки.",
            Self::MidiCatalog => "Поиск в каталоге Online Sequencer.",
            Self::PasteLink => "Ссылка Online Sequencer или Virtual Piano из буфера.",
            Self::Notes => "Поиск и открытие нот через действующий каталог.",
            Self::New => "Открыть пустой редактор для вставки буквенных нот.",
            Self::Settings => "Октава и параметры преобразования MIDI.",
            Self::Profile => "Перенос прежних данных. Доступен из пустой студии.",
            Self::Sound => "A/B, выбор звука и устройств, экспорт WAV.",
            Self::PreviewManual => {
                "Текущая редакция без адаптации и ударных; Start запускает локальный звук."
            }
            Self::PreviewKeys => "Открыть партитуру с подписями текущей раскладки.",
            Self::PreviewWave => "Показать измеренную PCM-волну текущего источника.",
            Self::PreviewTracks => "Открыть реальный микшер и перенос октавы.",
            Self::MidiInput => "Настроить MIDI-клавиатуру и открыть репетицию.",
            Self::AudioDiagnostics => "Отдельное окно проверки звука и PCM.",
            Self::Assist => "Выбрать уровень, затем урок, навыки и разбор.",
            Self::Calibration => "Измерение реакции; результат сохраняется явно.",
            Self::TrainingGuide => "Режимы, упражнения и подсказки.",
            Self::Instructions => "Справка по игре, вокалу, кабелю и HUD.",
            Self::DiagnosticExport => "Подготовить локальный отчёт после выбора.",
            Self::Sources => "Открыть существующий список музыкальных источников.",
            Self::RecognitionQueue => "Источник, модели, очередь, проверка и экспорт MIDI.",
            Self::RecognitionDiagnostics => "Локальный отчёт; состав выбирается явно.",
            Self::RecognitionHelp => "Ограничения источников и проверка результатов.",
            Self::OverlayEdit => "Монитор, перемещение, масштаб, закрепление и сброс.",
            Self::OverlayToggle => "Только отображение HUD, без игрового ввода.",
            Self::OverlayHelp => "Размещение и безопасное использование HUD.",
            Self::Back
            | Self::PreviewBack
            | Self::TrainingBack
            | Self::HelpBack
            | Self::RecognitionBack
            | Self::OverlayBack => "Сохранить текущую композицию без изменений.",
        }
    }

    pub(crate) fn live_label(self, app: &App) -> &'static str {
        if self == Self::PreviewManual && app.manual_prepare.busy() {
            "Отменить подготовку"
        } else {
            self.label()
        }
    }

    fn listening_score(self, app: &App) -> bool {
        super::listening_navigation(app)
            && app.book.pending_kind().is_none()
            && matches!(app.player.read().0, Phase::Playing | Phase::Paused)
            && match self {
                Self::PreviewKeys => true,
                Self::PreviewWave => app.workspace_wave.cached_for(app),
                _ => false,
            }
    }

    pub(crate) fn live_description(self, app: &App) -> &'static str {
        if app.manual_prepare.busy() {
            return match self {
                Self::PreviewManual | Self::PreviewBack => {
                    "Отменить подготовку без замены текущей композиции."
                }
                _ => "Дождитесь подготовки или отмените её.",
            };
        }
        if self == Self::PreviewManual && app.player.midi_output().is_some() {
            return "Для ручной репетиции сначала отключите внешний MIDI-выход.";
        }
        if self == Self::PreviewWave && !app.player.waveform_available() {
            return "Нужна обычная локальная партия без внешнего MIDI-выхода.";
        }
        if self.listening_score(app) {
            return if self == Self::PreviewWave {
                "Показать готовую PCM-волну в студии без прерывания звука."
            } else {
                "Показать клавиши в студии без прерывания звука."
            };
        }
        if self != self.back() && super::listening_navigation(app) {
            return "Остановите прослушивание, чтобы открыть инструмент.";
        }
        match self {
            Self::OverlayToggle if app.placement.visible() => {
                "Оверлей включён. Нажмите, чтобы скрыть."
            }
            Self::OverlayToggle => "Оверлей выключен. Нажмите, чтобы показать.",
            Self::RecognitionQueue if recognition::busy(OWNER.get()) => {
                "Задача выполняется. Открыть существующее окно."
            }
            Self::RecognitionQueue if recognition::opened(OWNER.get()) => {
                "Окно уже открыто. Вернуться к его текущему состоянию."
            }
            _ => self.description(),
        }
    }
}

pub(crate) fn available(app: &App, action: Action) -> bool {
    if app.manual_prepare.busy() {
        return app
            .workspace_import
            .is_some_and(|focus| focus.page() == Page::Preview)
            && matches!(action, Action::PreviewManual | Action::PreviewBack);
    }
    app.workspace_import
        .is_some_and(|focus| focus.page() == action.page())
        && (base(app)
            || action == action.back() && super::listening_navigation(app)
            || action.listening_score(app))
        && match action {
            Action::Profile => app.book.is_home(),
            Action::PreviewManual => super::manual_preview_available(app),
            Action::PreviewWave => app.player.waveform_available(),
            Action::PreviewTracks => app.book.has_tracks(),
            Action::Sound
            | Action::PreviewKeys
            | Action::MidiInput
            | Action::Calibration
            | Action::OverlayEdit
            | Action::OverlayToggle => !app.book.is_home(),
            Action::Assist => assist::can_enter(app),
            _ => true,
        }
}

pub(in crate::win) fn activate(hwnd: Handle, app: &mut App, action: Action) -> bool {
    if !enabled(hwnd) || !available(app, action) {
        return false;
    }
    accessibility::product_focus();
    app.focus = None;
    app.hover = None;
    app.hud_error = None;
    if action == Action::PreviewManual {
        app.workspace_import = Some(action);
        if app.manual_prepare.busy() {
            app.manual_prepare.cancel(hwnd);
        } else if let Err(error) = manual::prepare_preview(hwnd, app) {
            app.hud_error = Some(error);
        }
        invalidate(hwnd);
        return true;
    }
    if app.manual_prepare.busy() {
        app.manual_prepare.cancel(hwnd);
    }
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
        Action::Notes | Action::MidiCatalog => {
            let page = if action == Action::Notes {
                Page::Notes
            } else {
                Page::Midi
            };
            if !catalog_page(hwnd, app, page) {
                app.workspace_import = Some(action);
            }
        }
        Action::PasteLink => {
            let result = clipboard::paste(hwnd)
                .map_err(str::to_owned)
                .and_then(|raw| parse_link(&raw).map_err(str::to_owned))
                .and_then(|(source, url)| catalog::open_workspace_link(hwnd, app, source, &url));
            match result {
                Ok(()) => app.hud_error = None,
                Err(error) => {
                    app.hud_error = Some(error);
                    if app.catalog.is_none() {
                        app.workspace_import = Some(action);
                    }
                }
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
        Action::Sound => {
            sound::open(hwnd, app);
            if !app.sound.open {
                app.workspace_import = Some(action);
            }
        }
        Action::PreviewKeys | Action::PreviewWave | Action::PreviewTracks => {
            let target = match action {
                Action::PreviewKeys => score::Action::Keys,
                Action::PreviewWave => score::Action::Wave,
                _ => score::Action::Tracks,
            };
            let already = target == score::Action::Keys && app.workspace_wave.keys()
                || target == score::Action::Wave && app.workspace_wave.wave();
            if !already && !score::activate(hwnd, app, target) {
                app.workspace_import = Some(action);
                app.hud_error = Some("Не удалось открыть инструмент текущей партии.".into());
            }
        }
        Action::PreviewManual => unreachable!("handled before clearing the landing"),
        Action::MidiInput => {
            rehearsal::open(hwnd, app);
            if app.midi.step == 0 {
                app.workspace_import = Some(action);
            }
        }
        Action::Assist => {
            if !studio_action(hwnd, app, StudioAction::Assist) {
                app.workspace_import = Some(action);
            }
        }
        Action::Calibration => {
            calibrate::command(hwnd, app, 0x75);
            if !app.calibration.active() {
                app.workspace_import = Some(action);
            }
        }
        Action::Sources => {
            if !catalog_page(hwnd, app, Page::Help) {
                app.workspace_import = Some(action);
            }
        }
        Action::RecognitionQueue => {
            recognition::open(hwnd, app);
            app.workspace_import = Some(action);
        }
        Action::OverlayEdit => {
            desktop_settings::hud_command(hwnd, app, 0x50, false);
            sync_layer(hwnd, app);
            if !app.placement.editing() {
                app.workspace_import = Some(action);
            }
        }
        Action::OverlayToggle => {
            desktop_settings::hud_command(hwnd, app, 0x48, false);
            app.workspace_import = Some(action);
            sync_layer(hwnd, app);
        }
        Action::AudioDiagnostics
        | Action::TrainingGuide
        | Action::Instructions
        | Action::DiagnosticExport
        | Action::RecognitionDiagnostics
        | Action::RecognitionHelp
        | Action::OverlayHelp => {
            // The native owner handles dialog lifetime and disables Studio.
            // Keep the landing unchanged when its dialog is dismissed.
            app.workspace_import = Some(action);
            let result = match action {
                Action::AudioDiagnostics => audio_diagnostics::open(hwnd, app),
                Action::DiagnosticExport | Action::RecognitionDiagnostics => {
                    diagnostic_export::open(hwnd, app.ci)
                }
                _ => help::open(
                    hwnd,
                    app.ci,
                    app.keys,
                    app.appearance.applied.text_scale.percent(),
                    true,
                ),
            };
            if let Err(error) = result {
                app.hud_error = Some(error);
            }
        }
        Action::Back
        | Action::PreviewBack
        | Action::TrainingBack
        | Action::HelpBack
        | Action::RecognitionBack
        | Action::OverlayBack => {}
    }
    invalidate(hwnd);
    true
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LandingFocus {
    Card(Action),
    Transport(usize),
}

fn step_focus(hwnd: Handle, app: &mut App, focus: Action, backwards: bool, tab: bool) {
    let mut slots: Vec<_> = focus
        .actions()
        .iter()
        .copied()
        .filter(|&action| available(app, action))
        .map(LandingFocus::Card)
        .collect();
    if super::landing_transport(app) {
        slots.extend(
            (0..=3)
                .filter(|&index| playback::control_enabled(app, index))
                .map(LandingFocus::Transport),
        );
        if playback::seek_visible(app) {
            slots.push(LandingFocus::Transport(playback::SEEK_FOCUS));
        }
    }
    if notifications_available(app) {
        slots.push(LandingFocus::Transport(10));
    }
    if slots.is_empty() {
        return;
    }
    let current = app
        .focus
        .map_or(LandingFocus::Card(focus), LandingFocus::Transport);
    let at = slots.iter().position(|&slot| slot == current);
    if tab
        && super::shell_tab_available(app)
        && at.is_some_and(|i| {
            if backwards {
                i == 0
            } else {
                i + 1 == slots.len()
            }
        })
        && accessibility::focus_rail(hwnd, app, backwards)
    {
        return;
    }
    let next = at.map_or(if backwards { slots.len() - 1 } else { 0 }, |at| {
        (at + if backwards { slots.len() - 1 } else { 1 }) % slots.len()
    });
    match slots[next] {
        LandingFocus::Card(card) => {
            app.workspace_import = Some(card);
            app.focus = None;
        }
        LandingFocus::Transport(index) => app.focus = Some(index),
    }
}

pub(crate) fn notifications_available(app: &App) -> bool {
    app.workspace_import.is_some()
        && !app.loading.active()
        && !app.manual_prepare.busy()
        && app.pressed.is_none()
        && app.scrub_frame.is_none()
        && !app.workspace_assist.modal()
}

pub(in crate::win) fn open_notifications(hwnd: Handle, app: &mut App, settings: bool) -> bool {
    if !notifications_available(app) {
        return false;
    }
    app.focus = Some(10);
    notice_bridge::open(hwnd, app, settings);
    invalidate(hwnd);
    true
}

fn common_key(hwnd: Handle, app: &mut App, wp: usize) -> bool {
    if wp > 255 {
        return false;
    }
    let down = |key| unsafe { GetKeyState(key) < 0 };
    if down(16) || down(18) || down(91) || down(92) {
        return false;
    }
    let ctrl = down(17);
    let key = wp as u16 | if ctrl { sc::CTRL } else { 0 };
    let command = app.keys.resolve(sc::STUDIO, key);
    if !super::landing_transport(app) {
        return match command {
            Some(sc::NOTIFICATIONS) => open_notifications(hwnd, app, false),
            Some(sc::NOTIFICATION_SETTINGS) => open_notifications(hwnd, app, true),
            _ => false,
        };
    }
    // Match Studio's focused timeline precedence before shortcut dispatch.
    if !ctrl
        && app.focus == Some(playback::SEEK_FOCUS)
        && playback::seek_visible(app)
        && matches!(wp, 0x23 | 0x24 | 0x25 | 0x27)
    {
        let at = app.player.read().1;
        let end = app.duration.saturating_sub(1);
        let delta = 5 * u64::from(pianino_preview::RATE);
        let next = match wp {
            0x24 => 0,
            0x23 => end,
            0x25 => at.saturating_sub(delta),
            _ => at.saturating_add(delta).min(end),
        };
        playback::seek_to(hwnd, app, next);
        return true;
    }
    match command {
        Some(sc::NOTIFICATIONS) => return open_notifications(hwnd, app, false),
        Some(sc::NOTIFICATION_SETTINGS) => return open_notifications(hwnd, app, true),
        _ => {}
    }
    if let Some(command) = command
        && (sc::START..=sc::STOP).contains(&command)
    {
        let index = command - sc::START;
        if playback::control_enabled(app, index) {
            super::super::action(hwnd, app, index);
        }
        return true;
    }
    if !ctrl && app.focus == Some(3) && matches!(wp, 0x25..=0x28) {
        let volume = app.player.volume();
        app.player.set_volume(if wp == 0x25 || wp == 0x28 {
            volume.saturating_sub(5)
        } else {
            volume.saturating_add(5)
        });
        return true;
    }
    false
}

fn transport_pointer(hwnd: Handle, app: &mut App, msg: u32, lp: isize) -> bool {
    let layout = app_layout(hwnd, app);
    if playback::scrub(hwnd, app, &layout, msg, lp) {
        return true;
    }
    let x = lp as i16 as i32;
    let y = (lp >> 16) as i16 as i32;
    if msg == 0x200 {
        motion::pointer(hwnd, app, &layout, x, y);
    }
    let hit = super::landing_transport(app)
        .then(|| layout.hit(x, y))
        .flatten()
        .filter(|&index| playback::control_enabled(app, index));
    let before = app.hover;
    app.hover = hit;
    if hit.is_none() && app.pressed.is_none() {
        if before != hit {
            invalidate(hwnd);
        }
        return false;
    }
    if msg == 0x201 {
        accessibility::product_focus();
        app.focus = hit;
        app.pressed = hit;
        if hit.is_some() {
            unsafe { SetCapture(hwnd) };
        }
    }
    if app.pressed == Some(3) && super::landing_transport(app) {
        app.player.set_volume(layout.volume_at(x));
    }
    if msg == 0x202 {
        let pressed = app.pressed.take();
        if pressed.is_some() {
            unsafe { ReleaseCapture() };
        }
        if let Some(index) = pressed.filter(|&index| Some(index) == hit && index < 3) {
            super::super::action(hwnd, app, index);
        }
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
        0x100 | 0x104
            if lp & (1 << 30) == 0 && (msg == 0x100 || (wp == 0x79 && lp & (1 << 29) == 0)) =>
        {
            accessibility::product_focus();
            if common_key(hwnd, app, wp) {
                invalidate(hwnd);
                return true;
            }
            // Ctrl/Alt/Win combinations not assigned to the transport do not
            // become an unrelated landing action.
            if [17, 18, 91, 92]
                .into_iter()
                .any(|key| unsafe { GetKeyState(key) < 0 })
            {
                return true;
            }
            if msg == 0x104 {
                return true;
            }
            match wp {
                27 => {
                    activate(hwnd, app, focus.back());
                }
                9 | 0x25..=0x28 => {
                    let back =
                        wp == 0x25 || wp == 0x26 || (wp == 9 && unsafe { GetKeyState(16) < 0 });
                    step_focus(hwnd, app, focus, back, wp == 9);
                }
                13 | 32 => {
                    if let Some(index) = app.focus {
                        if index == 10 {
                            open_notifications(hwnd, app, false);
                        } else if super::landing_transport(app)
                            && index < 3
                            && playback::control_enabled(app, index)
                        {
                            super::super::action(hwnd, app, index);
                        }
                    } else {
                        activate(hwnd, app, focus);
                    }
                }
                _ => {}
            }
            invalidate(hwnd);
            true
        }
        0x100..=0x109 => true,
        0x201 | 0x204
            if notifications_available(app)
                && app_layout(hwnd, app).notification_bell_hit(
                    lp as i16 as i32,
                    (lp >> 16) as i16 as i32,
                    false,
                ) =>
        {
            accessibility::product_focus();
            open_notifications(hwnd, app, msg == 0x204);
            true
        }
        0x200..=0x202 => {
            if !transport_pointer(hwnd, app, msg, lp) && msg == 0x201 {
                let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
                if let Some(action) = app_layout(hwnd, app).workspace_import_hit(focus, x, y) {
                    activate(hwnd, app, action);
                }
            }
            true
        }
        0x203..=0x20e => true,
        0x233 => {
            if focus.page() != Page::Import || !base(app) {
                document::discard_drop(wp);
                app.hud_error = Some(if focus.page() != Page::Import {
                    "Откройте раздел «Импорт» для добавления файла.".into()
                } else {
                    "Остановите воспроизведение перед добавлением файла.".into()
                });
                invalidate(hwnd);
                return true;
            }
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

fn parse_link(raw: &str) -> Result<(SourceId, String), &'static str> {
    // Never interpret an arbitrary clipboard string as a shell target.
    // These are individual score pages, not searches, login or download URLs.
    let raw = raw.trim();
    if !raw.is_empty() && !raw.chars().any(char::is_control) {
        for source in [SourceId::OnlineSequencer, SourceId::VirtualPiano] {
            if let Ok(url) = source.page_url(raw) {
                return Ok((source, url));
            }
        }
    }
    Err("Нужна ссылка на композицию Online Sequencer или Virtual Piano.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_actions_are_distinct_and_do_not_escape_their_page() {
        let mut ids = std::collections::BTreeSet::new();
        for first in [
            Action::MidiFile,
            Action::Sound,
            Action::Assist,
            Action::Instructions,
            Action::RecognitionQueue,
            Action::OverlayEdit,
        ] {
            let actions = first.actions();
            assert!(actions.contains(&first.back()));
            for &action in actions {
                assert_eq!(action.page(), first.page());
                assert!(ids.insert(action.id()));
            }
        }
        assert_eq!(ids.len(), 34);
    }

    #[test]
    fn clipboard_score_links_only_use_existing_source_authority() {
        for (raw, source) in [
            (
                " https://onlinesequencer.net/12345 ",
                SourceId::OnlineSequencer,
            ),
            (
                "https://virtualpiano.net/music-sheet/hello/",
                SourceId::VirtualPiano,
            ),
        ] {
            let (actual, url) = parse_link(raw).unwrap();
            assert_eq!(actual, source);
            assert_eq!(url, source.page_url(raw.trim()).unwrap());
        }
        for raw in [
            "",
            "file:///C:/music.mid",
            "http://onlinesequencer.net/12345",
            "https://virtualpiano.net.evil.invalid/music-sheet/hello/",
            "https://virtualpiano.net@evil.invalid/music-sheet/hello/",
            "https://onlinesequencer.net/12345?download=1",
            "https://onlinesequencer.net/12345\nhttps://onlinesequencer.net/2",
            "https://virtualpiano.net/",
        ] {
            assert!(parse_link(raw).is_err(), "{raw}");
        }
    }
}
