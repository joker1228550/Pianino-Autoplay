//! Product semantics built from the current screen and shared paint geometry.
use super::*;
use crate::accessibility::{Bounds, Node, Range, Role, Scene, Scroll};
use std::collections::BTreeMap;
#[path = "audit.rs"]
mod audit_scene;
#[path = "catalog.rs"]
mod catalog_scene;
#[path = "covers.rs"]
mod covers_scene;
#[path = "data.rs"]
pub(super) mod data_scene;
#[path = "details.rs"]
mod details_scene;
#[path = "import.rs"]
mod import_scene;
#[path = "legacy.rs"]
mod legacy_scene;
#[path = "lesson.rs"]
mod lesson_scene;
#[path = "music_context.rs"]
mod music_context_scene;
#[path = "piano_edit.rs"]
mod piano_edit_scene;
#[path = "playlist.rs"]
mod playlist_scene;
#[path = "selection_tracks.rs"]
pub(super) mod selection_tracks;
#[path = "sound.rs"]
mod sound_scene;
#[path = "text_scale.rs"]
mod text_scale_scene;
#[path = "transfer.rs"]
mod transfer_scene;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Command {
    Navigation(pianino_neon::studio_navigation::Action),
    Assessment(crate::skill_test::surface::Action),
    Home(usize),
    Workspace(workspace::Action),
    Calibration(usize),
    Manual(usize),
    Transport(usize),
    Volume,
    Seek,
    Compact(music::quick::Command),
    CompactSong(crate::library::Id),
    CompactScroll,
    CompactEdit {
        kind: music::quick::EditKind,
        revision: u64,
        action: music::quick::EditAction,
    },
    GameEntry,
    PerformanceEntry,
    AssistEntry,
    GameReview {
        key: usize,
        stamp: String,
    },
    P09 {
        owner: u64,
        page: game::acapella::Page,
        key: usize,
        picker: Option<(u64, usize)>,
    },
    Tool(usize),
    Hud {
        key: usize,
        revision: u64,
    },
    Entry(usize),
    Music(music::Action),
    MusicAudit {
        action: music::audit::Access,
        stamp: String,
    },
    MusicSet {
        action: music::SetAction,
        stamp: String,
    },
    MusicDetails {
        action: music::Action,
        stamp: String,
    },
    MusicCover {
        action: music::covers::Access,
        stamp: String,
    },
    MusicTransfer {
        action: music::Command,
        stamp: String,
    },
    MusicContext {
        item: music::context::Item,
        stamp: String,
    },
    Song(crate::library::Id),
    MusicValue,
    MusicScroll,
    Playlist(playlist::Access),
    PlaylistScroll(u64),
    Preserved(crate::legacy_access::Access),
    Resume(music::resume::Access),
    Source(usize),
    SourceScroll,
    Text,
    TextControl(usize),
    TextSearch,
    Version(versions::Action),
    VersionItem(crate::recovery::Entry),
    VersionName,
    VersionScroll,
    Velocity,
    Shortcut(sc::Control),
    ShortcutValue,
    RehearsalBack {
        owner: u64,
    },
    Appearance {
        action: crate::appearance_settings::Action,
        revision: u64,
    },
    Catalog(catalog::Hit),
    Data(data::Access),
    CatalogValue,
    Import {
        key: usize,
        revision: u64,
    },
    Editor(selection_tracks::EditorCommand),
    SoundOpen,
    Piano {
        action: piano_edit::Action,
        revision: u64,
    },
    Sound {
        key: usize,
        revision: u64,
    },
    Lesson {
        key: usize,
        owner: u64,
        revision: u64,
    },
}
pub struct Frame {
    pub(super) scene: Scene,
    pub(super) commands: BTreeMap<String, Command>,
    pub(super) ci: bool,
    // Retain both archives while their pointers identify this document/layer.
    // A replacement allocation therefore cannot reuse the live identity.
    pub(super) _documents: [pianino_midi::Project; 2],
}

pub(super) fn seek_range(app: &App) -> Option<Range> {
    if !playback::seek_visible(app) {
        return None;
    }
    let rate = f64::from(pianino_preview::RATE);
    let end = app.duration.saturating_sub(1);
    Some(Range {
        value: app.scrub_frame.unwrap_or(app.frame).min(end) as f64 / rate,
        min: 0.,
        max: end as f64 / rate,
        step: 5.,
    })
}

struct Builder<'a> {
    app: &'a App,
    layout: canvas::Layout,
    frame: Frame,
    origin: [i32; 2],
}
impl Builder<'_> {
    fn navigation(&mut self) {
        for (index, (action, bounds)) in navigation::controls(self.app, &self.layout)
            .into_iter()
            .enumerate()
        {
            if !matches!(
                action,
                pianino_neon::studio_navigation::Action::Setting(_)
                    | pianino_neon::studio_navigation::Action::Import(_)
            ) {
                continue;
            }
            let selected = navigation::selected(self.app, action);
            let mut n = Node::button(action.id(), action.label(), bounds);
            n.enabled = navigation::enabled(self.app, action);
            n.focused = self.app.focus == Some(navigation::FOCUS_BASE + index);
            n.help = navigation::help(self.app, action).into();
            if selected {
                n.help.push_str(" Выбрано.");
            }
            n.shortcut = "Alt+F6".into();
            self.add(n, Some(Command::Navigation(action)));
        }
    }
    fn add(&mut self, mut node: Node, command: Option<Command>) {
        node.bounds.x += self.origin[0] as f64;
        node.bounds.y += self.origin[1] as f64;
        if let Some(document) = &mut node.text {
            for cell in &mut Arc::make_mut(document).cells {
                cell.bounds.x += self.origin[0] as f64;
                cell.bounds.y += self.origin[1] as f64;
            }
        }
        crate::accessibility::truncate_scalars(&mut node.name, 4096);
        crate::accessibility::truncate_scalars(&mut node.help, 8192);
        if node.focused {
            node.focused = self.app.focused;
        }
        node.enabled &= !self.app.loading.active();
        if let Some(command) = command {
            self.frame.commands.insert(node.id.clone(), command);
        }
        self.frame.scene.nodes.push(node);
    }
    fn status(&mut self, text: impl Into<String>) {
        let text = text.into();
        if text.is_empty() {
            return;
        }
        self.add(
            Node::new(
                "screen.status",
                text,
                Role::Text,
                self.layout.accessible_status(self.app),
            ),
            None,
        );
    }
    fn workspace(&mut self) {
        let learning = workspace::learning_visible(self.app);
        for (action, bounds, label) in self.layout.accessible_workspace(self.app) {
            let selected = match action {
                workspace::Action::ExportControl(control) => self
                    .app
                    .workspace
                    .export
                    .as_ref()
                    .and_then(|panel| panel.selected(control)),
                workspace::Action::Navigate(d) => Some(workspace::selected(self.app) == d),
                workspace::Action::Mode(m) => Some(workspace::mode(self.app) == m),
                workspace::Action::Learning(workspace::LearningControl::Tab(tab)) => {
                    Some(self.app.workspace.learning_tab == tab)
                }
                workspace::Action::Learning(workspace::LearningControl::Review(action)) => {
                    Some(workspace::learning::review::selected(self.app, action))
                }
                _ => None,
            };
            let name = if selected == Some(true) {
                format!("{label} · выбран")
            } else {
                label
            };
            let mut node = Node::button(action.id(learning), name, bounds);
            if let workspace::Action::ExportControl(_) = action
                && let Some(panel) = &self.app.workspace.export
            {
                node.id = format!(
                    "{}:visit:{}:revision:{}",
                    node.id, panel.visit, panel.generation
                );
            }
            if let workspace::Action::Learning(control) = action {
                use workspace::LearningControl as C;
                match control {
                    C::PreviousNote => node.name = "Предыдущая нота".into(),
                    C::NextNote => node.name = "Следующая нота".into(),
                    C::Review(action) => node.name = action.label().into(),
                    C::ReviewSurface => {
                        node.role = Role::Pane;
                        node.invoke = false;
                    }
                    _ => {}
                }
            }
            if action == workspace::Action::Fragment {
                node.role = Role::Pane;
                node.invoke = false;
            }
            if let workspace::Action::ScorePart(part) = action {
                node.role = Role::CheckBox;
                node.invoke = false;
                node.toggle = Some(workspace::parts::view(self.app).shown(part));
                node.name = format!(
                    "{} · {} нот",
                    match part {
                        crate::score_parts::Part::Human => "Показать ваши ноты",
                        crate::score_parts::Part::Program => "Показать помощь программы",
                    },
                    workspace::parts::count(self.app, part)
                );
            }
            node.enabled = workspace::enabled(self.app, action);
            node.focused = self.app.workspace.focus == Some(action);
            node.selected = selected;
            node.help = match action {
                workspace::Action::Setup if !node.enabled && self.app.book.is_home() => {
                    "Сначала выберите композицию, чтобы настроить помощь."
                }
                workspace::Action::Mode(_) => {
                    "Выбор режима готовит партию; для исполнения нажмите «Начать»."
                }
                workspace::Action::Assess if self.app.keyboard != crate::keys::Mapping::Virtual => {
                    "Для оценки откройте Обучение → Раскладка клавиш и выберите Virtual Piano. Текущая партия не изменяется автоматически."
                }
                workspace::Action::Assess => {
                    "Короткая оценка собственной игры; используется раскладка Virtual Piano."
                }
                workspace::Action::Learning(workspace::LearningControl::Offer) => {
                    "Заслуженный следующий уровень: сначала предварительный просмотр, затем отдельное подтверждение. Отмена сохраняет текущий разбор. Применение готовит новую партию без запуска."
                }
                _ => "",
            }
            .into();
            if action == workspace::Action::Fragment {
                node.help = workspace::fragment::help(self.app);
            }
            if let workspace::Action::ScorePart(part) = action {
                node.help = workspace::parts::help(self.app, part);
            }
            if let workspace::Action::ExportControl(control) = action {
                node.help = workspace::export::help(self.app, control);
            }
            if matches!(
                action,
                workspace::Action::Learning(
                    workspace::LearningControl::PreviousNote
                        | workspace::LearningControl::NextNote
                        | workspace::LearningControl::FlipNote
                )
            ) {
                node.help = workspace::learning::note_help(self.app);
            }
            if matches!(
                action,
                workspace::Action::Learning(
                    workspace::LearningControl::Review(_)
                        | workspace::LearningControl::ReviewSurface
                        | workspace::LearningControl::ReviewExercise
                        | workspace::LearningControl::RepeatTake
                        | workspace::LearningControl::Repeat
                )
            ) {
                node.help = workspace::learning::review::help(self.app);
            }
            self.add(node, Some(Command::Workspace(action)));
        }
    }
    fn home(&mut self) {
        if self.layout.workspace_drawer_open(self.app) {
            return;
        }
        const IDS: [&str; 7] = [
            "open",
            "new",
            "music",
            "versions",
            "controls",
            "recognition",
            "import",
        ];
        for (index, bounds, name) in self.layout.accessible_home() {
            let mut n = Node::button(format!("home.{}", IDS[index]), name, bounds);
            n.focused = self.app.focus == Some(index);
            self.add(n, Some(Command::Home(index)));
        }
        self.status(
            self.app
                .loading
                .status()
                .or(self.app.hud_error.as_deref())
                .unwrap_or("Нет открытой композиции"),
        );
    }
    fn studio(&mut self) {
        if self.layout.workspace_drawer_open(self.app) {
            return;
        }
        if self.layout.quick_count(self.app) != 0
            && (self.app.quick_music.more || self.app.quick_music.edit_kind().is_some())
        {
            // The visible modal replaces the underlying interaction tree.
            // Retained transport and list commands must not leak through.
            self.compact();
            return;
        }
        for (id, bounds, text) in self.layout.accessible_studio_assistance(self.app) {
            self.add(Node::new(id, text, Role::Text, bounds), None);
        }
        if self.layout.legacy_workspace() {
            let mut sound = Node::button(
                "studio.sound",
                "Звучание",
                self.layout.accessible_sound_open(),
            );
            sound.enabled = source::available(self.app)
                && !self.app.book.open
                && self.app.pressed.is_none()
                && !self.app.calibration.active()
                && sound::review_allows_sound(self.app.practice.as_ref());
            if !sound::review_allows_sound(self.app.practice.as_ref()) {
                sound.help = sound::RETURN_FOR_SOUND.into();
            }
            self.add(sound, Some(Command::SoundOpen));
        }
        self.transport();
        self.compact();
        if self.layout.legacy_workspace()
            && self.app.practice.is_none()
            && self.app.manual.is_none()
        {
            for (key, bounds, name) in self.layout.accessible_entries(self.app) {
                let id = [
                    "studio.music",
                    "studio.source",
                    "studio.versions",
                    "studio.new",
                ][key];
                let mut n = Node::button(id, name, bounds);
                n.enabled = source::available(self.app);
                n.focused = self.app.focus == Some([9, 11, 8, 7][key]);
                self.add(n, Some(Command::Entry(key)));
            }
        }
        if self.layout.legacy_workspace() && game::entry_available(self.app) {
            let mut n = Node::button(
                "studio.game",
                "Адаптация Majestic",
                self.layout.accessible_game_entry(self.app),
            );
            n.help = "Сравнить исходную и адаптированную партии, F9".into();
            n.focused = self.app.focus == Some(game::ENTRY_FOCUS);
            self.add(n, Some(Command::GameEntry));
            let mut n = Node::button(
                "studio.performance",
                "Majestic / MP3",
                self.layout.accessible_performance_entry(),
            );
            n.help = "Настройка Majestic: режим исполнения, MP3, окно процесса и аудиовыход. Не запускает игру.".into();
            n.focused = self.app.focus == Some(game::SETUP_FOCUS);
            self.add(n, Some(Command::PerformanceEntry));
        }
        if self.layout.legacy_workspace() && game::assist_available(self.app) {
            let mut n = Node::button(
                "studio.assist",
                if self.app.practice.is_some() {
                    "Выйти из Assist"
                } else {
                    "Assist (ПК)"
                },
                self.layout.accessible_assist_entry(self.app),
            );
            n.help =
                "Локальный Assist на ПК: часть нот играет человек, часть — приложение. Не управляет Majestic.".into();
            n.focused = self.app.focus == Some(game::ASSIST_FOCUS);
            self.add(n, Some(Command::AssistEntry));
        }
        if self.app.practice.is_some() {
            self.lesson_controls();
        }
        self.tools();
        self.status(
            self.app
                .hud_error
                .as_deref()
                .unwrap_or(match self.app.state {
                    Phase::Ready => "Готово",
                    Phase::Playing if self.app.player.repeat_snapshot().armed => {
                        "Повтор прослушивания"
                    }
                    Phase::Playing => "Воспроизведение",
                    Phase::Paused if self.app.player.repeat_snapshot().armed => {
                        "Повтор прослушивания на паузе"
                    }
                    Phase::Paused | Phase::CountPaused => "Пауза",
                    Phase::Finished => "Завершено",
                    Phase::Error => "Ошибка вывода",
                    _ => "Подготовка воспроизведения",
                }),
        );
    }
    fn assessment(&mut self) {
        use crate::skill_test::surface;
        use crate::win::calibrate::exercise;
        let view = self.layout.assessment_view(self.app);
        for (id, name, rect) in [
            (
                "learning.assessment.title".to_owned(),
                surface::TITLE.to_owned(),
                view.title(),
            ),
            (
                format!("learning.assessment.{}", view.stage.id()),
                exercise::description(self.app),
                view.body(),
            ),
            (
                "learning.assessment.status".to_owned(),
                exercise::hint(self.app),
                view.status(),
            ),
        ] {
            let bounds = self
                .layout
                .accessible_rect(rect.x, rect.y, rect.width, rect.height);
            self.add(Node::new(id, name, Role::Text, bounds), None);
        }
        for (action, rect) in view.controls() {
            let bounds = self
                .layout
                .accessible_rect(rect.x, rect.y, rect.width, rect.height);
            let mut node = Node::button(
                action.id(),
                exercise::action_label(self.app, action),
                bounds,
            );
            node.enabled = exercise::action_available(self.app, action);
            node.focused = self.app.focus == Some(action.focus());
            node.shortcut = match action.key() {
                13 => "Enter".into(),
                27 => "Escape".into(),
                key => self.app.keys.label(sc::CAL, key),
            };
            self.add(node, Some(Command::Assessment(action)));
        }
    }
    fn transport(&mut self) {
        for (index, bounds, mut name) in self.layout.accessible_transport() {
            if index == 3 {
                let mut n = Node::new("studio.volume", name, Role::Slider, bounds);
                n.focusable = true;
                n.focused = self.app.focus == Some(3);
                n.range = Some(Range {
                    value: self.app.player.volume() as f64,
                    min: 0.,
                    max: 100.,
                    step: 1.,
                });
                self.add(n, Some(Command::Volume));
                continue;
            }
            let state = self.app.state;
            let enabled = match index {
                0 => !state.busy() || state == Phase::Stopping,
                1 => matches!(
                    state,
                    Phase::Playing | Phase::Paused | Phase::CountIn | Phase::CountPaused
                ),
                _ => {
                    state.busy() && state != Phase::Stopping
                        || state == Phase::Ready && self.app.frame > 0
                }
            };
            if index == 0 && state == Phase::Finished {
                name = "Повторить".into();
            } else if index == 0 && (self.app.practice.is_some() || self.app.manual.is_some()) {
                name = "Начать".into();
            }
            if index == 1 && matches!(state, Phase::Paused | Phase::CountPaused) {
                name = "Продолжить".into();
            }
            let mut n = Node::button(
                ["studio.play", "studio.pause", "studio.stop"][index],
                name,
                bounds,
            );
            n.enabled = enabled;
            n.focused = self.app.focus == Some(index);
            self.add(n, Some(Command::Transport(index)));
        }
        if let Some(range) = seek_range(self.app) {
            let mut n = Node::new(
                "studio.seek",
                "Позиция воспроизведения, секунды",
                Role::Slider,
                self.layout.accessible_seek(),
            );
            n.range_continuous = true;
            n.range = Some(range);
            n.focusable = true;
            n.focused = self.app.focus == Some(playback::SEEK_FOCUS);
            n.help = "Стрелки — пять секунд; Home — начало; End — конец".into();
            self.add(n, Some(Command::Seek));
        }
    }
    fn manual(&mut self) {
        let Some(visit) = &self.app.manual else {
            return;
        };
        let (complete, count) = visit.guide.progress();
        let (hits, total, extras) = visit.guide.counts();
        self.transport();
        for (key, bounds, name) in self.layout.accessible_manual(self.app) {
            let mut node = Node::button(
                if key == 4 {
                    "manual.hud"
                } else {
                    "manual.back"
                },
                name,
                bounds,
            );
            node.focused = self.app.focus == Some(key);
            node.help = if key == 4 {
                "Показать или скрыть окно подсказок без смены партии."
            } else {
                "Вернуться к исходной партии. Текущие звучащие ноты остановятся."
            }
            .into();
            self.add(node, Some(Command::Manual(key)));
        }
        self.status(format!("Ручная репетиция: пройдено шагов {complete} из {count}, сыграно нот {hits} из {total}, лишних {extras}."));
    }
    fn compact(&mut self) {
        use music::quick::{self, Command as C};
        let count = self.layout.quick_count(self.app);
        if count == 0 {
            return;
        }
        let p = &self.app.quick_music;
        if let Some(kind) = p.edit_kind() {
            use quick::{EditAction as E, EditKind as K};
            let revision = p.edit_revision();
            let mut parent = Node::new(
                "studio.compact",
                "Редактор композиции",
                Role::Pane,
                self.layout.accessible_compact_panel(),
            );
            parent.help = if p.message.is_empty() {
                format!("Найдено: {}", p.len())
            } else {
                p.message.clone()
            };
            self.add(parent, None);
            for (action, bounds) in self.layout.accessible_compact_editor() {
                let (id, label) = match action {
                    E::Value if kind == K::Search => ("value", "Поиск по названию"),
                    E::Value => ("value", "Новое название"),
                    E::Accept if kind == K::Search => ("accept", "Применить поиск"),
                    E::Accept => ("accept", "Сохранить название"),
                    E::Cancel => ("cancel", "Отменить редактирование"),
                };
                let mut n = if action == E::Value {
                    let mut n = Node::new(
                        format!("studio.compact.editor.{id}"),
                        label,
                        Role::Edit,
                        bounds,
                    );
                    n.value = Some(p.edit_value().unwrap_or("").into());
                    n.focusable = true;
                    n
                } else {
                    Node::button(format!("studio.compact.editor.{id}"), label, bounds)
                };
                n.parent = "studio.compact".into();
                n.identity = format!("{kind:?}:{revision}");
                n.enabled = p.can_open();
                n.focused = self.app.focus == Some(quick::FOCUS) && p.edit_focus == action;
                self.add(
                    n,
                    Some(Command::CompactEdit {
                        kind,
                        revision,
                        action,
                    }),
                );
            }
            return;
        }
        let mut list = Node::new(
            "studio.compact",
            "Компактный список композиций",
            if p.more { Role::Pane } else { Role::List },
            self.layout.accessible_compact_panel(),
        );
        list.help = p.filter_description();
        let first = p.page_start(count);
        list.enabled = quick::enabled(self.app, C::Scroll);
        if !p.more {
            list.scroll = Some(Scroll::new(first, count, p.len()));
            list.selection_required = p.len() != 0;
        }
        self.add(list, (!p.more).then_some(Command::CompactScroll));
        for (cmd, bounds) in self.layout.accessible_compact_actions(self.app) {
            let id = match cmd {
                C::Open => "open",
                C::Import => "import",
                C::Favorite => "favorite",
                C::More => "more",
                C::Search => "search",
                C::Rename => "rename",
                C::Remove => "remove",
                C::Undo => "undo",
                C::Library => "library",
                C::Performance => "performance",
                C::Dismiss => "dismiss",
                _ => continue,
            };
            let mut n = Node::button(
                format!("studio.compact.{id}"),
                if cmd == C::Dismiss {
                    "Закрыть меню"
                } else {
                    p.label(cmd)
                },
                bounds,
            );
            n.parent = "studio.compact".into();
            n.enabled = quick::enabled(self.app, cmd);
            n.help = quick::help(self.app, cmd).into();
            if matches!(
                cmd,
                C::Open | C::Favorite | C::Rename | C::Remove | C::Performance
            ) {
                n.identity = format!(
                    "{:?}:{}:{:?}",
                    p.selected,
                    p.label(cmd),
                    p.selected_song().map(|s| s.digest)
                );
            }
            n.focused = p.more
                && quick::MENU.get(p.menu_cursor) == Some(&cmd)
                && self.app.focus == Some(quick::FOCUS);
            self.add(n, Some(Command::Compact(cmd)));
        }
        if p.more {
            return;
        }
        for index in p.viewport_indices(count) {
            let Some(song) = p.item(index) else {
                continue;
            };
            let selected = p.selected == Some(song.id);
            let bounds = self.layout.accessible_compact_row(self.app, index);
            let mut n = Node::button(
                format!("studio.compact.song.{}", song.id),
                song.title.clone(),
                bounds,
            );
            n.parent = "studio.compact".into();
            n.role = Role::ListItem;
            n.selected = Some(selected);
            n.scroll_item = true;
            n.offscreen = bounds.width == 0.;
            n.enabled = quick::enabled(self.app, C::Row(index));
            n.help = quick::help(self.app, C::Row(index)).into();
            n.focused = selected && self.app.focus == Some(quick::FOCUS);
            n.identity = format!("{:?}", song.digest);
            self.add(n, Some(Command::CompactSong(song.id)));
        }
    }

    fn game(&mut self) {
        use game::acapella as p09;
        if let Some(p) = &self.app.game.acapella {
            if let Some(picker) = &p.picker {
                self.add(
                    Node::new(
                        "p09.picker.title",
                        picker.kind.title(),
                        Role::Text,
                        self.layout.accessible_picker_heading(),
                    ),
                    None,
                );
                self.add(
                    Node::new(
                        "p09.picker.count",
                        picker.count_label(),
                        Role::Text,
                        self.layout.accessible_picker_count(),
                    ),
                    None,
                );
                for (key, bounds) in self.layout.accessible_p09_current_buttons(p) {
                    let Some(label) = picker.label(key) else {
                        continue;
                    };
                    let mut node = Node::button(
                        format!("p09.picker.{}", p09::picker::Picker::id(key)),
                        label,
                        bounds,
                    );
                    node.enabled = p.button_enabled(key);
                    node.focused = p.focused() == Some(key);
                    node.identity = format!("{:?}", picker.stamp());
                    self.add(
                        node,
                        Some(Command::P09 {
                            owner: p.ui_owner,
                            page: p.page,
                            key,
                            picker: p.picker_stamp(),
                        }),
                    );
                }
                return;
            }
            if p.removal_pending() {
                let lines = p.removal_lines();
                for ((id, label), bounds) in [
                    ("title", "Отвязать вокал от композиции?"),
                    ("song", lines[0].as_str()),
                    ("file", lines[1].as_str()),
                    ("scope", lines[2].as_str()),
                    ("save", lines[3].as_str()),
                    ("status", p.status.as_str()),
                ]
                .into_iter()
                .zip(self.layout.accessible_p09_exit_text())
                {
                    self.add(
                        Node::new(format!("p09.removal.{id}"), label, Role::Text, bounds),
                        None,
                    );
                }
            } else if p.exit_pending() {
                let lines = p.exit_lines();
                for ((id, label), bounds) in [
                    ("title", "Сохранить изменения перед выходом?"),
                    ("song", lines[0].as_str()),
                    ("binding", lines[1].as_str()),
                    ("profile", lines[2].as_str()),
                    ("scope", lines[3].as_str()),
                    ("status", p.status.as_str()),
                ]
                .into_iter()
                .zip(self.layout.accessible_p09_exit_text())
                {
                    self.add(
                        Node::new(format!("p09.exit.{id}"), label, Role::Text, bounds),
                        None,
                    );
                }
            }
            for (key, bounds) in self.layout.accessible_p09_current_buttons(p) {
                let (id, name) = p09_label(p, key);
                let mut n = if key == p09::TRACK_SEARCH {
                    let mut n = Node::new(format!("p09.{id}"), name, Role::Edit, bounds);
                    n.value = Some(p.track_view.query().into());
                    n.focusable = true;
                    n.help = format!(
                        "Поиск по названию файла. {}. Esc очищает поиск; «Назад» возвращает к акапелле.",
                        p.track_count_label()
                    );
                    n
                } else {
                    Node::button(format!("p09.{id}"), name, bounds)
                };
                n.enabled = p.button_enabled(key);
                n.focused = p.focused() == Some(key);
                if matches!(key, p09::ATTACH | p09::TRACK_ADD) {
                    let file = p.binding.as_ref().and_then(|b| b.path().file_name());
                    n.help = file.map_or_else(
                        || "Поддерживаются MP3, WAV, FLAC и OGG.".into(),
                        |name| format!("Файл: {}. MP3, WAV, FLAC и OGG.", name.to_string_lossy()),
                    );
                }
                if key == p09::VOICE {
                    n.help =
                        "Выберите допустимую физическую клавишу. LAlt означает левый Alt.".into();
                }
                if key == p09::TRACK_USE {
                    n.identity = format!("{}:{:?}", p.ui_owner, p.track_view.current());
                    n.help = p
                        .track_view
                        .selected(&p.catalog.tracks)
                        .map_or_else(String::new, |track| {
                            track.path().to_string_lossy().into_owned()
                        });
                }
                if key == p09::TRACK_REFRESH {
                    n.help = "Повторно проверить доступность файлов и PCM-длительность выбранной дорожки. Esc отменяет рабочую проверку без сохранения привязок.".into();
                }
                if matches!(key, p09::ARM | p09::ARM_MIDI | p09::ARM_MANUAL) {
                    n.help = match key {
                        p09::ARM_MIDI => p.midi_readiness_hint(),
                        p09::ARM_MANUAL => p.manual_readiness_hint(),
                        _ => p.readiness_hint(),
                    }
                    .into();
                    n.identity = p.target_label();
                }
                self.add(
                    n,
                    Some(Command::P09 {
                        owner: p.ui_owner,
                        page: p.page,
                        key,
                        picker: None,
                    }),
                );
            }
            if p.removal_pending() || p.exit_pending() {
                return;
            }
            if p.page == p09::Page::Tracks {
                for ((id, label), bounds) in p
                    .track_detail_labels()
                    .into_iter()
                    .zip(self.layout.accessible_p09_track_details())
                {
                    let mut node = Node::new(format!("p09.{id}"), label, Role::Text, bounds);
                    if matches!(id, "track-availability" | "track-duration") {
                        node.help = p.track_detail_help();
                    }
                    self.add(node, None);
                }
                for (visible, (index, link)) in p.track_related_rows().enumerate() {
                    let mut node = Node::new(
                        format!("p09.track-related.{index}"),
                        link.label.clone(),
                        Role::Text,
                        self.layout.accessible_p09_track_link(visible),
                    );
                    node.identity = format!("{}:{:?}", link.song.id, link.song.digest);
                    self.add(node, None);
                }
            }
            if p.page == p09::Page::Live && p.midi_status.is_none() && p.manual_status.is_none() {
                for (i, cell) in p.live_indicators().into_iter().enumerate() {
                    self.add(
                        Node::new(
                            format!("p09.indicator.{}", cell.id),
                            format!("{}: {}", cell.label, cell.value),
                            Role::Text,
                            self.layout.accessible_live_cell(i as i32),
                        ),
                        None,
                    );
                }
            }
            if let Some(lines) = p.preflight_lines() {
                for (index, line) in lines.into_iter().enumerate() {
                    self.add(
                        Node::new(
                            format!("p09.preflight.{}", line.id),
                            line.text,
                            Role::Text,
                            self.layout.accessible_live_preflight(index),
                        ),
                        None,
                    );
                }
            }
            let status = if p.page == p09::Page::Live && !p.live_active() {
                format!(
                    "С вокалом: {} Только MIDI: {} {}",
                    p.readiness_hint(),
                    p.midi_readiness_hint(),
                    p.status
                )
            } else {
                p.status.clone()
            };
            if !status.is_empty() {
                self.add(
                    Node::new(
                        "screen.status",
                        status,
                        Role::Text,
                        self.layout.accessible_acapella_status(p.page),
                    ),
                    None,
                );
            }
        } else {
            for action in self.layout.accessible_game_review(self.app) {
                let Some(stamp) = game::review_stamp(self.app, action.key) else {
                    continue;
                };
                let mut node = Node::button(action.id, action.name, action.bounds);
                node.enabled = action.enabled;
                node.focused = self.app.game.review_focus == Some(action.key);
                node.identity = stamp.clone();
                self.add(
                    node,
                    Some(Command::GameReview {
                        key: action.key,
                        stamp,
                    }),
                );
            }
            if self.app.game.loading() {
                self.add(
                    Node::new(
                        "game.preparing",
                        game::PREPARING_LABEL,
                        Role::Text,
                        self.layout.accessible_game_loading(),
                    ),
                    None,
                );
            } else {
                let p = &self.app.game;
                if !p.inspecting
                    && let Some(acoustic) = p.draft.as_ref().and_then(|r| r.report.acoustic)
                {
                    self.add(
                        Node::new(
                            "game.acoustic",
                            acoustic.label(),
                            Role::Text,
                            self.layout.accessible_game_acoustic(),
                        ),
                        None,
                    );
                }
                let hint = if p.inspecting && !p.error {
                    p.changes
                        .as_ref()
                        .zip(p.draft.as_ref())
                        .map_or("", |(c, r)| {
                            c.output().map_or(
                                "Нет пары для сравнения. Нота остаётся в исходнике.",
                                |idx| r.repeat_reason(idx),
                            )
                        })
                } else {
                    &p.status
                };
                if !hint.is_empty() {
                    self.add(
                        Node::new(
                            "screen.status",
                            hint,
                            Role::Text,
                            self.layout.accessible_game_status(self.app),
                        ),
                        None,
                    );
                }
            }
        }
    }

    fn tools(&mut self) {
        for (key, bounds, name) in self.layout.accessible_tools(self.app) {
            let id = match key {
                0x48 => "studio.hud",
                0x804 => "studio.controls",
                sc::FILE => "studio.open",
                13 => "hud.save",
                27 => "hud.cancel",
                0x52 => "hud.motion",
                crate::hud::IMPORT => "hud.legacy-import",
                crate::hud::RESET_POSITION => "hud.reset-position",
                _ => continue,
            };
            let mut n = Node::button(id, name, bounds);
            if matches!(key, 0x48 | 0x52) {
                n.role = Role::CheckBox;
                n.invoke = false;
                n.toggle = Some(if key == 0x48 {
                    self.app.placement.visible()
                } else {
                    !self.app.placement.settings().still
                });
            }
            n.focused = self.app.focus
                == Some(match key {
                    0x48 => 6,
                    0x804 => 4,
                    sc::FILE => 5,
                    _ => usize::MAX,
                });
            if self.app.placement.editing() {
                n.focused = self.app.desktop.hud_focus == Some(key);
                n.identity = self.app.desktop.hud_identity();
                self.add(
                    n,
                    Some(Command::Hud {
                        key,
                        revision: self.app.desktop.hud_revision,
                    }),
                );
            } else {
                self.add(n, Some(Command::Tool(key)));
            }
        }
        if self.app.placement.editing() {
            for (key, bounds, name) in self.layout.accessible_hud(true) {
                let id = match key {
                    0x25 => "left",
                    0x27 => "right",
                    0x26 => "up",
                    0x28 => "down",
                    0xbd => "zoom-out",
                    0xbb => "zoom-in",
                    0x21 => "opacity-up",
                    0x22 => "opacity-down",
                    crate::hud::WIDTH_DOWN => "width-down",
                    crate::hud::WIDTH_UP => "width-up",
                    crate::hud::HEIGHT_DOWN => "height-down",
                    crate::hud::HEIGHT_UP => "height-up",
                    crate::hud::AHEAD_DOWN => "ahead-down",
                    crate::hud::AHEAD_UP => "ahead-up",
                    crate::hud::AUTO_SHOW => "auto-show",
                    crate::hud::ALL_KEYS => "all-keys",
                    _ => continue,
                };
                let mut n = Node::button(format!("hud.{id}"), name, bounds);
                let settings = self.app.placement.settings();
                if let Some(v) = settings.legacy() {
                    n.help = format!(
                        "Центр {:.2}%, верх {:.2}%, ширина {:.2}%, высота {:.2}%, масштаб {:.2}%, непрозрачность {:.2}%, вперёд {:.3} с",
                        v.value(0) * 100.,
                        v.value(1) * 100.,
                        v.value(2) * 100.,
                        v.value(3) * 100.,
                        v.value(4) * 100.,
                        v.value(5) * 100.,
                        v.value(6) / 1000.
                    );
                } else {
                    let [x, y, zoom, opacity] = settings.percentages();
                    let native = settings.native_preferences();
                    n.help = format!(
                        "Горизонталь {x}%, вертикаль {y}%, масштаб {zoom}%, непрозрачность {opacity}%. Ширина {}%, высота {}% от стандартного размера; вперёд {:.2} с. Размер ограничен доступной областью экрана.",
                        native.width,
                        native.height,
                        f64::from(native.lookahead_ms) / 1000.
                    );
                }
                if matches!(key, crate::hud::AUTO_SHOW | crate::hud::ALL_KEYS) {
                    n.role = Role::CheckBox;
                    n.invoke = false;
                    n.toggle = Some(if key == crate::hud::AUTO_SHOW {
                        settings.auto_show()
                    } else {
                        settings.all_keys()
                    });
                }
                n.focused = self.app.desktop.hud_focus == Some(key);
                n.identity = self.app.desktop.hud_identity();
                self.add(
                    n,
                    Some(Command::Hud {
                        key,
                        revision: self.app.desktop.hud_revision,
                    }),
                );
            }
        }
    }
    fn resume(&mut self, pane: &music::Pane) {
        for (key, bounds, name) in self.layout.accessible_resume(pane) {
            let id = match key {
                music::ResumeAction::Continue => "continue",
                music::ResumeAction::Draft => "draft",
                music::ResumeAction::Leave => "back",
                music::ResumeAction::Refresh => "refresh",
            };
            let request = pane.access(key);
            let mut node = Node::button(format!("session.{id}"), name, bounds);
            node.focused = pane.focus == key;
            node.identity = format!("{request:?}");
            node.enabled = pane.enabled(key);
            node.help = if let Some(blocked) = &pane.blocked {
                blocked.clone()
            } else if key == music::ResumeAction::Continue {
                pane.song.map_or_else(String::new, |choice| {
                    format!(
                        "{}. Сохранённая позиция {:.3} с. Открытие без воспроизведения.",
                        pane.title.as_deref().unwrap_or("Запись недоступна"),
                        choice.frame as f64 / f64::from(pianino_preview::RATE),
                    )
                })
            } else if key == music::ResumeAction::Leave {
                match pane.origin {
                    music::resume::Origin::Library => "Вернуться к списку музыки без смены композиции.",
                    music::resume::Origin::Versions => "Вернуться к тому же списку версий, выбору и прокрутке без смены композиции.",
                }.into()
            } else {
                String::new()
            };
            if key == music::ResumeAction::Draft
                && let Some(preview) = &pane.preview
            {
                node.help
                    .push_str(&format!(" {}. {}", preview.summary(), preview.text));
            }
            self.add(node, Some(Command::Resume(request)));
        }
        if let (Some(preview), Some((x, y, width, height))) =
            (&pane.preview, self.layout.resume_preview_rect())
        {
            let mut node = Node::new(
                "session.draft-preview",
                format!(
                    "{}: {}",
                    if preview.pending.is_some() {
                        "Правки"
                    } else {
                        "Текст"
                    },
                    preview.text
                ),
                Role::Text,
                self.layout.accessible_rect(x, y, width, height),
            );
            node.identity = format!("{:?}", pane.access(music::ResumeAction::Draft));
            node.help = preview.summary();
            self.add(node, None);
        }
        self.status(if pane.message.is_empty() {
            pane.title.as_deref().unwrap_or("Позиция ещё не сохранена")
        } else {
            &pane.message
        });
    }
    fn music(&mut self) {
        use music::Action::*;
        let p = self.app.music.as_ref().unwrap();
        if let Some(resume) = &p.resume {
            self.resume(resume);
            return;
        }
        if let Some(picker) = &p.picker {
            if !p.view.snapshot_current(&p.lib) {
                self.status("Библиотека изменилась. Откройте её заново.");
                return;
            }
            use music::SetAction::*;
            for (action, bounds, label) in self.layout.accessible_sets(p, picker) {
                let Some(stamp) = music::accessibility_set_stamp(self.app, action) else {
                    continue;
                };
                let id = if let Row(i) = action {
                    format!("library.set.row.{}", p.lib.sets()[i].id)
                } else {
                    let tail = match action {
                        Back => "back",
                        Create => "create",
                        Save => "save",
                        Rename => "rename",
                        Name => "name",
                        Delete => "delete",
                        Restore => "restore",
                        Open => "open",
                        AddMarked => "add-marked",
                        AddVisible => "add-visible",
                        Move => "move",
                        Exclude => "exclude",
                        Row(_) => unreachable!(),
                    };
                    format!("library.set.{tail}")
                };
                let mut n = Node::button(id, label, bounds);
                n.identity = stamp.clone();
                n.enabled = p.set_enabled(action);
                n.focused = picker.focus == action;
                if action == Name {
                    n.role = Role::Edit;
                    n.invoke = false;
                    n.value = p.name.clone();
                }
                if let Row(i) = action {
                    n.help = if p.view.set == Some(p.lib.sets()[i].id) {
                        "Открытая подборка".into()
                    } else if picker.current == i {
                        "Выбранная подборка".into()
                    } else {
                        "Выбрать подборку".into()
                    };
                }
                self.add(n, Some(Command::MusicSet { action, stamp }));
            }
            self.status(p.message.clone());
            return;
        }
        if p.art.editor.is_some() {
            self.covers();
            return;
        }
        if p.context.is_some() {
            self.music_context();
            return;
        }
        if p.card.is_some() {
            self.details();
            return;
        }
        if p.transfer.is_some() {
            self.transfer();
            return;
        }
        if p.audit.is_some() {
            self.audit();
            return;
        }
        if p.legacy.is_some() || p.deck.open {
            self.status("Дополнительная панель библиотеки. Escape возвращает к списку.");
            return;
        }
        let writing = p.accessibility_writing();
        let selected_digest = p.view.selected_digest();
        let Some(visible_digest) = p.view.visible_digest(&p.lib) else {
            self.status("Библиотека изменилась. Откройте её заново.");
            return;
        };
        for (key, bounds, name) in self.layout.accessible_music(p) {
            let id = music_id(key);
            let mut n = Node::button(id, name, bounds);
            n.focused = p.focus == key;
            n.enabled = !writing;
            if matches!(
                key,
                Open | Name
                    | Favorite
                    | Remove
                    | Details
                    | Insert
                    | Append
                    | Archive
                    | Locate
                    | SaveStudio
                    | Clear
            ) {
                n.identity = format!(
                    "{}:{}:{}:{}:{selected_digest:?}",
                    p.saving(),
                    p.removing(),
                    p.clearing(),
                    p.changed()
                );
                if key == Clear {
                    n.identity
                        .push_str(&format!(":{:?}:{visible_digest:?}", p.view.set));
                }
            }
            if key == Search {
                n.role = Role::Edit;
                n.invoke = false;
                n.value = Some(p.view.query.clone());
                self.add(n, Some(Command::MusicValue));
                continue;
            }
            if matches!(key, Starred | Sort) {
                n.role = Role::CheckBox;
                n.invoke = false;
                n.toggle = Some(if key == Starred {
                    p.view.favorites
                } else {
                    p.view.alphabetical
                });
            }
            if matches!(
                key,
                Open | Name | Favorite | Remove | Details | Insert | Append | Locate
            ) {
                n.enabled &= !p.view.marked().is_empty();
            }
            if key == Undo || key == Restore {
                n.enabled &= p.restorable();
            }
            if p.busy() && !matches!(key, Back | Search | Sort | Starred | All | Reset) {
                n.enabled = false;
            }
            self.add(n, Some(Command::Music(key)));
        }
        if let Some(value) = &p.name {
            let mut n = Node::new(
                "library.name",
                "Название композиции",
                Role::Edit,
                self.layout.accessible_rect(36, 160, 500, 48),
            );
            n.focusable = true;
            n.focused = true;
            n.value = Some(value.clone());
            n.enabled = !writing;
            self.add(n, Some(Command::MusicValue));
        } else {
            let mut list = Node::new(
                "library.list",
                "Композиции",
                Role::List,
                self.layout.accessible_music_list(),
            );
            list.multiple = true;
            list.enabled = !writing;
            let count = self.layout.music_count();
            let first = p.view.first_row(count);
            list.scroll = Some(Scroll::new(first, count, p.view.rows().len()));
            self.add(list, Some(Command::MusicScroll));
            // Only the viewport and marked/current rows form the fragment.
            // Retained selected entries can scroll back without changing selection.
            for (index, &row) in p.view.rows().iter().enumerate() {
                let song = &p.lib.songs()[row];
                let selected = p.view.marked().contains(&song.id);
                if !(first..first + count).contains(&index) && !selected && index != p.view.current
                {
                    continue;
                }
                let bounds = self.layout.accessible_music_row(p, index);
                let mut n = Node::button(
                    format!("library.song.{}", song.id),
                    song.title.clone(),
                    bounds,
                );
                n.parent = "library.list".into();
                n.role = Role::ListItem;
                n.selected = Some(selected);
                n.scroll_item = true;
                n.offscreen = bounds.width == 0.;
                n.enabled = !writing;
                n.focused = p.focus == Row(index);
                let path_digest =
                    pianino_midi::project_file::sha256(song.path.to_string_lossy().as_bytes());
                n.identity = format!("{path_digest:?}:{:?}", song.digest);
                n.help = crate::library_rows::help(
                    song,
                    p.row_information.information(song),
                    p.lib.tags(song.id),
                    p.lib.checked(song.id),
                );
                self.add(n, Some(Command::Song(song.id)));
            }
        }
        self.status(if p.message.is_empty() {
            format!(
                "Композиций: {}. Выбрано: {}.",
                p.view.rows().len(),
                p.view.marked().len()
            )
        } else {
            p.message.clone()
        });
    }
    fn text(&mut self) {
        use crate::notes::writing::*;
        let editor = self.app.book.text.as_ref().unwrap();
        let (bounds, document) = self.layout.accessible_text(&editor.pad);
        let mut n = Node::new("source.text", "Текстовая партитура", Role::Edit, bounds);
        n.text = Some(Arc::new(document));
        n.focusable = true;
        n.focused = editor.focused == 0 && !editor.find;
        n.enabled = source::available(self.app) && !editor.composing;
        n.help = if editor.is_legacy() {
            "Старый текст партитуры с сохранёнными правилами пауз. Точка с запятой может быть паузой. Откройте «Паузы и темп», чтобы изменить правила черновика."
        } else {
            "Сырой текст партитуры Studio. Стрелки перемещают курсор, Shift выделяет, Ctrl+F ищет, Escape возвращает назад."
        }.into();
        self.add(n, Some(Command::Text));
        for (key, bounds, label) in self.layout.accessible_writing(editor) {
            let tail = match key {
                BACK => "back",
                UNDO => "undo",
                REDO => "redo",
                CUT => "cut",
                COPY => "copy",
                PASTE => "paste",
                FIND => "search",
                PREV => "previous",
                NEXT => "next",
                PLAY => "play",
                SAVE => "save",
                SAVE_AS => "save-as",
                APPLY => "apply",
                TIMING => "timing",
                CATALOG => "catalog",
                versions::TEXT_ENTRY => "versions",
                _ => continue,
            };
            let mut n = Node::button(format!("source.text.{tail}"), label, bounds);
            n.enabled = source::available(self.app)
                && !editor.composing
                && match key {
                    UNDO => editor.pad.can_undo(),
                    REDO => editor.pad.can_redo(),
                    COPY | CUT => !editor.pad.selection().is_empty(),
                    PREV | NEXT => !editor.pad.matches().is_empty(),
                    _ => true,
                };
            n.focused = editor.focused == key;
            n.shortcut = if key == BACK {
                "Esc".into()
            } else {
                self.app.keys.label(sc::TEXT, key)
            };
            if key == FIND {
                n.role = Role::Edit;
                n.invoke = false;
                n.value = Some(editor.pad.query().into());
                n.name = "Поиск в тексте".into();
                n.focused = editor.find;
                self.add(n, Some(Command::TextSearch));
            } else {
                self.add(n, Some(Command::TextControl(key)));
            }
        }
        self.status(if let Some(issue) = &editor.error {
            issue.message.to_owned()
        } else {
            editor.status.clone()
        });
    }
    fn source_archive(&mut self) {
        use crate::notes::archive as a;
        let b = &self.app.book;
        let identity = format!(
            "{:?}:{}:{}:{}:{}",
            b.id(),
            b.archive.generation,
            b.archive.selected,
            b.archive.cursors[b.archive.selected],
            b.archive.menu
        );
        for (key, bounds, name) in self.layout.accessible_archive(self.app) {
            let tail = match key {
                a::DOCUMENT => "document",
                a::WORKSPACE => "workspace",
                a::PREVIOUS => "previous",
                a::NEXT => "next",
                a::MATERIAL => "material",
                a::ORIGINAL => "original-midi",
                a::EDITED if b.project.sheet().is_some() => "edited-text",
                a::EDITED => "edited-midi",
                a::PROJECT => "project",
                a::LISTEN => "listen",
                a::SAVE_STREAM => "save-stream",
                a::EXACT_SOURCE => "exact-source",
                a::SOUND => "sound",
                sc::PAUSE => "pause",
                sc::STOP => "stop",
                _ => "back",
            };
            let mut node = Node::button(format!("source.archive.{tail}"), name, bounds);
            node.identity = identity.clone();
            node.enabled = source::archive_enabled(self.app, key);
            node.focused = b.archive.focus == key;
            if matches!(key, a::DOCUMENT | a::WORKSPACE) {
                node.selected = Some(b.archive.selected == key - a::DOCUMENT);
            }
            node.help = if matches!(key, a::PREVIOUS | a::NEXT) {
                "Стрелки влево и вправо выбирают исходное событие без правки документа."
            } else {
                "Tab — следующее действие; Enter — выполнить."
            }
            .into();
            self.add(node, Some(Command::Source(key)));
        }
        if !b.archive.menu {
            for (id, text, bounds) in [
                (
                    "source.archive.summary",
                    b.archive.summary_line(),
                    self.layout.accessible_archive_summary(0),
                ),
                (
                    "source.archive.material-kind",
                    b.original_book().archive.material_line(),
                    self.layout.accessible_archive_summary(1),
                ),
            ] {
                self.add(Node::new(id, text, Role::Text, bounds), None);
            }
            for (line, text) in b.archive.detail(b.root()).into_iter().enumerate() {
                let mut node = Node::new(
                    format!("source.archive.event.{line}"),
                    text,
                    Role::Text,
                    self.layout.accessible_archive_detail(line),
                );
                node.identity = identity.clone();
                self.add(node, None);
            }
        }
        self.status(
            b.export_note
                .as_deref()
                .or(b.message)
                .unwrap_or(b.archive.notice()),
        );
    }
    fn source(&mut self) {
        let b = &self.app.book;
        if b.text.is_some() {
            self.text();
            return;
        }
        if b.rack.is_some() {
            self.tracks();
            return;
        }
        if b.selecting() {
            self.selection();
            return;
        }
        if b.streams {
            self.source_archive();
            return;
        }
        let draft = b.draft.is_some();
        for (key, bounds, mut name) in self.layout.accessible_source(self.app) {
            if (crate::notes::FIELD..crate::notes::FIELD + 16).contains(&key) {
                name = format!(
                    "{}: {}",
                    crate::notes::FIELDS[(key - crate::notes::FIELD) / 2],
                    if key % 2 == 0 {
                        "уменьшить"
                    } else {
                        "увеличить"
                    }
                );
            }
            let id = source_id(key, draft);
            let mut n = Node::button(id, name, bounds);
            n.identity = format!("{:?}:{draft}", b.id());
            n.enabled = source::available(self.app) && source_history_enabled(b, key);
            if key == sc::EXPORT && b.project.sheet().is_none() {
                n.enabled &= source::external_available(self.app);
                n.help = "Полный рабочий MIDI с правками. Предпросмотр состава и отдельное сохранение; исходник остаётся неизменным.".into();
            }
            if key == crate::notes::roll_edit::OPEN {
                n.enabled &= crate::notes::roll_edit::available(b).is_ok();
                n.focused = self.app.focus == Some(key);
                n.help = crate::notes::roll_edit::available(b)
                    .err()
                    .unwrap_or("Shift+Tab, затем Enter. Предварительная правка мышью и стрелками.")
                    .into();
            }
            self.add(n, Some(Command::Source(key)));
        }
        if draft {
            for i in 0..8 {
                let mut n = Node::new(
                    format!(
                        "source.field.{}",
                        [
                            "strength",
                            "grid",
                            "velocity",
                            "length",
                            "offset",
                            "transpose",
                            "included",
                            "microtiming"
                        ][i]
                    ),
                    crate::notes::FIELDS[i],
                    if i == 2 && b.batch.is_none() {
                        Role::Slider
                    } else {
                        Role::Text
                    },
                    self.layout.accessible_note_field(i),
                );
                n.help = b.value(i);
                n.identity = format!("{:?}", b.id());
                n.focused = b.field == i;
                if i == 2 && b.batch.is_none() {
                    n.focusable = true;
                    n.range = Some(Range {
                        value: b.edit().velocity.unwrap_or(b.original().velocity) as f64,
                        min: 1.,
                        max: 127.,
                        step: 1.,
                    });
                    self.add(n, Some(Command::Velocity));
                } else {
                    self.add(n, None);
                }
            }
        } else {
            let mut list = Node::new(
                "source.notes",
                "Ноты исходника",
                Role::List,
                self.layout.accessible_note_list(b),
            );
            list.enabled = source::available(self.app);
            list.selection_required = true;
            list.scroll = Some(self.layout.accessible_source_scroll(b));
            self.add(list, Some(Command::SourceScroll));
            let mut rows = self.layout.accessible_notes(b);
            if b.cursor < b.project.ids().len() && !rows.iter().any(|row| row.0 == b.cursor) {
                rows.push((b.cursor, Bounds::default(), String::new()));
                rows.sort_by_key(|row| row.0);
            }
            for (index, bounds, _) in rows {
                let id = b.project.ids()[index];
                let info = b.project.info(id).unwrap();
                let note = &b.project.original().notes[info.original];
                let mut n = Node::button(
                    format!("source.note.{}.{}", id.track, id.ordinal),
                    format!(
                        "Нота {}, MIDI {}, сила {}, начало {}",
                        index + 1,
                        note.pitch,
                        note.velocity,
                        note.start_tick
                    ),
                    bounds,
                );
                n.role = Role::ListItem;
                n.parent = "source.notes".into();
                n.selected = Some(b.cursor == index);
                n.scroll_item = true;
                n.offscreen = bounds.width == 0.;
                n.enabled = source::available(self.app);
                n.focused = b.cursor == index && !b.pick_focus && !b.text_focus && !b.track_focus;
                n.identity = format!("{id:?}");
                self.add(n, Some(Command::Source(crate::notes::SELECT + index)));
            }
        }
        self.status(
            b.export_note
                .as_deref()
                .or(b.message)
                .unwrap_or(if b.draft.is_some() {
                    "Черновик правки. Примените или отмените изменения."
                } else if b.dirty() {
                    "Есть несохранённые правки"
                } else {
                    "Нет несохранённых правок"
                }),
        );
    }
    fn versions(&mut self) {
        if let Some(resume) = self.app.history.resume.as_deref() {
            self.resume(resume);
            return;
        }
        let p = self.app.history.panel.as_ref().unwrap();
        let can_name = versions::can_name(self.app);
        if let Some(name) = &p.name {
            let mut node = Node::new(
                "versions.name",
                "Название версии",
                Role::Edit,
                self.layout.accessible_version_name(),
            );
            node.focusable = true;
            node.focused = p.focus == versions::Action::NameField;
            node.value = Some(name.clone());
            node.help = "До 64 символов. Именованная версия сохраняет текущую партию, не заменяя рабочий файл.".into();
            self.add(node, Some(Command::VersionName));
        } else {
            let count = self.layout.version_count();
            let first = p.first(count);
            let mut list = Node::new(
                "versions.list",
                "История версий",
                Role::List,
                self.layout.accessible_version_list(),
            );
            list.scroll = Some(Scroll::new(first, count, p.rows.len()));
            list.selection_required = !p.rows.is_empty();
            self.add(list, Some(Command::VersionScroll));
            let end = first.saturating_add(count).min(p.rows.len());
            for index in p.accessible_rows(count) {
                let entry = &p.rows[index];
                let mut node = Node::new(
                    format!("versions.item.{}", entry.name()),
                    entry.title.clone(),
                    Role::ListItem,
                    self.layout.accessible_version_row(p, index),
                );
                node.parent = "versions.list".into();
                node.identity = format!("{entry:?}");
                node.help = self.layout.accessible_version_description(entry);
                node.focusable = true;
                node.tab_stop = index == p.tab_row();
                node.focused = p.focus == versions::Action::Row(index);
                node.offscreen = !(first..end).contains(&index);
                node.selected = Some(index == p.selected);
                node.scroll_item = true;
                node.invoke = true;
                self.add(node, Some(Command::VersionItem(entry.clone())));
            }
        }
        for (action, bounds, name) in self.layout.accessible_versions(p) {
            let id = match action {
                versions::Action::Back => "back",
                versions::Action::Name if p.name.is_some() => "save",
                versions::Action::Name => "name",
                versions::Action::Refresh => "refresh",
                versions::Action::Restore => "restore",
                versions::Action::Resume => "resume",
                _ => continue,
            };
            let mut node = Node::button(format!("versions.action.{id}"), name, bounds);
            node.enabled = p.enabled(action, can_name);
            node.focused = p.focus == action;
            if action == versions::Action::Restore {
                node.identity = format!("{:?}", p.rows.get(p.selected));
                node.help = "Открывает выбранную версию в новом файле. Текущая партия сначала сохраняется в истории.".into();
            } else if action == versions::Action::Resume {
                node.help = "Сохранённая позиция и защитная копия. Назад вернёт этот же список версий; открытие панели не запускает воспроизведение.".into();
            }
            self.add(node, Some(Command::Version(action)));
        }
        self.status(if !p.message.is_empty() {
            p.message.as_str()
        } else if p.name.is_some() {
            "Введите название и нажмите Enter. Esc отменяет ввод."
        } else {
            "Выберите новое имя файла. Текущая партия останется в истории."
        });
    }
    fn controls(&mut self) {
        use sc::Control as C;
        let p = self.app.preferences.as_ref().unwrap();
        for (key, bounds) in self.layout.accessible_shortcut_controls(p) {
            let (id, name) = match key {
                C::Group(i) => (format!("controls.group.{i}"), sc::GROUPS[i].to_owned()),
                C::Bind(i) => (
                    format!("controls.bind.{i}"),
                    format!(
                        "Назначить: {}. {}",
                        sc::ACTIONS[i].name,
                        sc::name(p.draft.0[i])
                    ),
                ),
                C::OpenDestination(destination) => (
                    "controls.search.open".into(),
                    format!("Открыть: {}", destination.info().title),
                ),
                C::ClearSearch => ("controls.search.clear".into(), "Очистить запрос".into()),
                C::CloseSearch => ("controls.search.close".into(), "Закрыть поиск".into()),
                C::Clear(i) => (
                    format!("controls.clear.{i}"),
                    format!("Убрать клавишу: {}", sc::ACTIONS[i].name),
                ),
                _ => {
                    let (id, name) = match key {
                        C::Swap => ("swap", "Обменять"),
                        C::Keep => ("keep", "Оставить"),
                        C::Find => ("find", "Поиск команд и настроек"),
                        C::Undo => ("undo", "Шаг назад"),
                        C::Reset => ("reset", "По умолчанию"),
                        C::Extended => ("extended", "Расширенные"),
                        C::Empty => ("empty", "Убрать все"),
                        C::ConfirmEmpty => ("empty.confirm", "Убрать из черновика"),
                        C::KeepEmpty => ("empty.keep", "Оставить назначения"),
                        C::Cancel => ("cancel", "Отмена"),
                        C::Save => ("save", "Сохранить"),
                        C::OpenData => ("open-data", "Открыть данные"),
                        C::OpenMidiImport => ("open-midi-import", "Импорт MIDI"),
                        C::OpenKeyboardTiming => ("open-keyboard-timing", "Тайминги клавиш"),
                        C::OpenPlayback => ("open-playback", "Повтор прослушивания"),
                        C::OpenAppearance => ("open-appearance", "Масштаб текста"),
                        C::OpenUpdates => ("open-updates", "Обновления"),
                        C::OpenDiagnostics => ("open-diagnostics", "Диагностика и отчёт"),
                        C::OpenHelp => ("open-help", "Помощь"),
                        C::OpenAudioDiagnostics => ("open-audio-diagnostics", "Проверка звучания"),
                        C::OpenRehearsal => ("open-rehearsal", sc::REHEARSAL_TITLE),
                        _ => ("open-preparation", "Параметры подготовки"),
                    };
                    (format!("controls.{id}"), name.into())
                }
            };
            let mut n = Node::button(id, name, bounds);
            n.focused = p.focus == key;
            if matches!(key, C::Swap | C::Keep | C::ConfirmEmpty | C::KeepEmpty) {
                n.identity = p.confirmation_identity();
                n.help = p.confirmation_description();
                if matches!(key, C::Swap | C::ConfirmEmpty) {
                    n.enabled = p.confirmation_current();
                }
            }
            if key == C::Undo {
                n.enabled = p.can_undo();
            }
            if let C::OpenDestination(destination) = key {
                let requirement = shortcuts::navigation::requirement(self.app, destination);
                let info = destination.info();
                n.identity = format!("{}:{}:{}", info.id, p.cursor, p.query);
                n.enabled = requirement.is_none();
                n.help = format!("{}. {}", info.path, requirement.unwrap_or(info.description));
            }
            if key == C::OpenRehearsal {
                let requirement = rehearsal::search_requirement(self.app);
                n.enabled = requirement.is_none();
                n.help = format!(
                    "{}. {}",
                    sc::REHEARSAL_PATH,
                    requirement.unwrap_or("Вход и запись включаются отдельно в репетиции."),
                );
            }
            if key == C::Find && p.focus == C::Find {
                n.role = Role::Edit;
                n.invoke = false;
                n.value = Some(p.query.clone());
                self.add(n, Some(Command::ShortcutValue));
            } else {
                self.add(n, Some(Command::Shortcut(key)));
            }
        }
        if p.focus == C::Find
            && let Some(destination) = p.selected_destination()
        {
            let info = destination.info();
            let requirement = shortcuts::navigation::requirement(self.app, destination);
            let bounds = self
                .layout
                .accessible_shortcut_controls(p)
                .into_iter()
                .find(|(key, _)| matches!(key, C::OpenDestination(_)))
                .map(|(_, mut bounds)| {
                    bounds.y += bounds.height + 8.;
                    bounds.height *= 2.5;
                    bounds
                })
                .unwrap_or_default();
            let mut result = Node::new(
                "controls.search.result",
                format!(
                    "{} · {} · {} · {}",
                    info.title,
                    info.path,
                    shortcuts::navigation::context(self.app),
                    requirement.unwrap_or(info.description)
                ),
                Role::Text,
                bounds,
            );
            result.identity = format!("{}:{}:{}", info.id, p.cursor, p.query);
            self.add(result, None);
        }
        if p.group == 0
            && p.listening.is_none()
            && p.swap.is_none()
            && !p.confirming_empty()
            && p.focus != C::Find
        {
            for (key, bounds, name) in self.layout.accessible_quick(self.app) {
                let id = match key {
                    0x50 => "studio.hud-settings",
                    0x4d => "studio.count-in",
                    0x4e => "studio.assist.next-level",
                    sc::CATALOG => "studio.catalog",
                    _ => continue,
                };
                let mut n = Node::button(id, name, bounds);
                if key == 0x4d {
                    n.role = Role::CheckBox;
                    n.invoke = false;
                    n.toggle = Some(self.app.player.rehearse);
                }
                self.add(n, Some(Command::Tool(key)));
            }
        }
        self.status(if p.notice.is_empty() {
            "Назначения клавиш"
        } else {
            &p.notice
        });
    }
}

pub(super) fn build(hwnd: Handle, app: &App) -> Frame {
    let layout = app_layout(hwnd, app);
    let mut origin = [0, 0];
    // SAFETY: local POINT; this capture runs on the owning UI thread.
    unsafe {
        ffi::ClientToScreen(hwnd, &mut origin);
    }
    let context = if workspace::clear::opened(app) {
        "clear-document"
    } else if app.workspace.export.is_some() {
        "export"
    } else if layout.workspace_drawer_open(app) {
        // The drawn drawer is the current interaction surface, including when
        // a settings, import or editor page is retained underneath it.
        "navigation-drawer"
    } else if let Some(context) = data::child_context(app) {
        context
    } else if app.data.is_some() {
        "data"
    } else if app.catalog.is_some() {
        "catalog"
    } else if music::legacy::accessibility_visible(app) {
        "preserved"
    } else if playlist::accessibility_visible(app) {
        "playlist"
    } else if app.music.is_some() {
        "music"
    } else if app.appearance.panel.is_some() {
        "appearance"
    } else if app.piano_edit.is_some() {
        "piano-edit"
    } else if app.preferences.is_some() {
        "controls"
    } else if app.history.panel.is_some() {
        if app.history.panel.as_ref().unwrap().name.is_some() {
            "versions-name"
        } else {
            "versions"
        }
    } else if app.manual.is_some() {
        "manual"
    } else if app.game.open {
        "game"
    } else if app.sound.open {
        "sound"
    } else if app.midi.step != 0 {
        "rehearsal"
    } else if app.calibration.active() {
        if app.calibration.step == calibrate::Step::Skill {
            "assessment"
        } else {
            "calibration"
        }
    } else if app.import.is_some() {
        "import"
    } else if app.import_page && navigation::visible(app) {
        "import-hub"
    } else if app.settings_page.is_some() && navigation::visible(app) {
        if app.settings_page == Some(pianino_neon::studio_navigation::SettingsPage::Execution) {
            "settings-execution"
        } else {
            "settings"
        }
    } else if workspace::learning_visible(app) {
        "learning"
    } else if app.book.is_home() && !app.book.open {
        if app.import.is_some() {
            "import"
        } else {
            "home"
        }
    } else if app.book.open {
        "source"
    } else if app.practice.as_ref().and_then(|t| t.panel()).is_some() {
        "lesson"
    } else if app.placement.editing() {
        "hud"
    } else {
        "studio"
    };
    let mut root = Node::new(
        "pianino.studio",
        "Pianino Studio",
        Role::Pane,
        layout.accessible_client(),
    );
    root.parent.clear();
    root.help = app.title.clone();
    let mut identity = format!(
        "{context}:{:p}:{:p}",
        app.book.root().bytes().as_ptr(),
        app.book.project.bytes().as_ptr(),
    );
    if context == "clear-document" {
        identity.push_str(&format!(":{}", workspace::clear::serial(app).unwrap_or(0)));
    }
    if context == "data"
        && let Some(panel) = &app.data
    {
        identity.push_str(&format!(":{}", panel.accessibility_context()));
    }
    if let Some(panel) = &app.workspace.export {
        identity.push_str(&format!(":export:{}:{}", panel.visit, panel.generation));
    }
    if context == "assessment" {
        identity.push_str(&format!(":{}", app.calibration.exercise.stage().id()));
    }
    if context == "playlist"
        && let Some(panel) = &app.music
    {
        identity.push_str(&format!(":{}", panel.deck.accessibility_owner()));
    }
    if context == "preserved"
        && let Some(pane) = app.music.as_ref().and_then(|panel| panel.legacy.as_ref())
    {
        identity.push_str(&format!(":{:?}", pane.scope()));
    }
    if context == "studio" && layout.quick_count(app) != 0 {
        if let Some(kind) = app.quick_music.edit_kind() {
            identity.push_str(&format!(
                ":compact-edit:{kind:?}:{}",
                app.quick_music.edit_revision()
            ));
        } else if app.quick_music.more {
            identity.push_str(":compact-menu");
        }
    }
    if context == "game"
        && let Some(panel) = &app.game.acapella
    {
        identity.push_str(&format!(":{:?}:{}", panel.page, panel.ui_owner));
    }
    if context == "import"
        && let Some(panel) = &app.import
    {
        // A retained confirmation must never become a later proposal. The
        // panel advances this owner revision when its request or result changes.
        identity.push_str(&format!(":{}", panel.accessibility_revision()));
    }
    if context == "source"
        && let Some(editor) = selection_tracks::context(&app.book)
    {
        identity.push_str(&format!(":{editor}"));
    }
    if let Some(panel) = app
        .appearance
        .panel
        .as_ref()
        .filter(|_| context == "appearance")
    {
        identity.push_str(&format!(":{}", panel.revision));
    }
    if context == "sound" {
        identity.push_str(&format!(":{}", app.sound.accessibility_revision()));
    }
    if context == "rehearsal" {
        identity.push_str(&format!(
            ":{}:{}",
            app.midi.accessibility_owner(),
            app.midi.step
        ));
    }
    if context == "piano-edit"
        && let Some(panel) = &app.piano_edit
    {
        identity.push_str(&format!(":{}", panel.revision));
    }
    if context == "learning" {
        identity.push_str(&format!(":{:?}", app.workspace.learning_tab));
    }
    if matches!(context, "studio" | "lesson" | "learning")
        && let Some(training) = &app.practice
    {
        identity.push_str(&format!(
            ":{}:{}",
            training.reviews.owner, training.reviews.revision
        ));
    }
    if let Some(pane) = music::resume::current(app) {
        identity.push_str(&format!(":{:?}", pane.access(music::ResumeAction::Refresh)));
    }
    let frame = Frame {
        scene: Scene {
            context: identity,
            nodes: vec![],
        },
        commands: BTreeMap::new(),
        ci: app.ci,
        _documents: [app.book.root().clone(), app.book.project.clone()],
    };
    let mut b = Builder {
        app,
        layout,
        frame,
        origin,
    };
    b.add(root, None);
    b.workspace();
    if matches!(context, "settings" | "settings-execution" | "import-hub") {
        b.navigation();
    }
    match context {
        "data" => b.data(),
        "clear-document" => {
            b.status(workspace::clear::description(app));
        }
        "export" => {
            for (id, bounds, text) in b.layout.export_text(app) {
                b.add(Node::new(id, text, Role::Text, bounds), None);
            }
        }
        "navigation-drawer" => {}
        "import-hub" => b.status(
            app.hud_error
                .as_deref()
                .unwrap_or_else(|| navigation::import_status(app)),
        ),
        "settings" | "settings-execution" => b.status(
            app.hud_error
                .as_deref()
                .unwrap_or_else(|| navigation::settings_status(app)),
        ),
        "assessment" => b.assessment(),
        "home" => b.home(),
        "learning" => {
            for (id, bounds, text) in b.layout.learning_text(app) {
                b.add(Node::new(id, text, Role::Text, bounds), None);
            }
        }
        "calibration" => {
            for (key, id, name, bounds) in b.layout.accessible_calibration(app) {
                b.add(
                    Node::button(id, name, bounds),
                    Some(Command::Calibration(key)),
                );
            }
            b.status(if app.calibration.step == calibrate::Step::Skill {
                "Оценка навыков Virtual Piano"
            } else {
                "Калибровка задержки"
            });
        }
        "import" => b.import(),
        "studio" => b.studio(),
        "manual" => b.manual(),
        "hud" => {
            b.tools();
            b.status(app.desktop.hud_status(app.hud_error.as_deref()));
        }
        "music" => b.music(),
        "playlist" => b.playlist(),
        "preserved" => b.preserved(),
        "catalog" => b.catalog(),
        "source" => b.source(),
        "sound" => b.sound(),
        "lesson" => b.lesson(),
        "controls" => b.controls(),
        "rehearsal" => {
            if let Some((bounds, label)) = b.layout.accessible_rehearsal_back(&app.midi) {
                let mut node = Node::button("rehearsal.back", label, bounds);
                node.enabled = app.midi.back_available(app.midi.accessibility_owner());
                node.help = if app.midi.returns_to_search() {
                    "Вернуться к тому же запросу и выбранному результату поиска."
                } else {
                    "Вернуться в Студию."
                }
                .into();
                b.add(
                    node,
                    Some(Command::RehearsalBack {
                        owner: app.midi.accessibility_owner(),
                    }),
                );
                let (bounds, text) = b.layout.accessible_rehearsal_status(&app.midi);
                b.add(
                    Node::new("rehearsal.status", text, Role::Text, bounds),
                    None,
                );
            }
        }
        "appearance" => b.appearance(),
        "piano-edit" => b.piano_edit(),
        "versions" | "versions-name" => b.versions(),
        "game" => b.game(),
        _ => b.status(format!(
            "{} — дополнительная панель. Escape возвращает к предыдущему экрану.",
            app.title
        )),
    }
    if let Some(id) = super::focused_id() {
        if b.frame
            .scene
            .node(&id)
            .is_some_and(|n| n.focusable && n.enabled)
        {
            for n in &mut b.frame.scene.nodes {
                n.focused = app.focused && n.id == id;
            }
        }
    }
    b.frame
}

fn p09_label(p: &game::acapella::Panel, key: usize) -> (&'static str, String) {
    use game::acapella::*;
    use pianino_neon::acapella::profile::{command_label, key_label};
    let binding = p.binding.as_ref();
    let (id, label) = match key {
        ATTACH => (
            "attach",
            if binding.is_some() {
                "Заменить MP3 или WAV"
            } else {
                "Добавить MP3 или WAV"
            },
        ),
        RELOCATE => ("relocate", "Найти исходный вокал"),
        REMOVE => ("remove", "Убрать привязку вокала"),
        ENABLED => (
            "enabled",
            match binding {
                Some(b) if b.settings.enabled => "Акапелла включена",
                Some(_) => "Включить акапеллу",
                None => "Сначала добавьте аудиофайл",
            },
        ),
        VOLUME_DOWN => ("volume-down", "Уменьшить громкость вокала"),
        VOLUME_UP => ("volume-up", "Увеличить громкость вокала"),
        OFFSET_DOWN => ("offset-down", "Уменьшить смещение вокала"),
        OFFSET_UP => ("offset-up", "Увеличить смещение вокала"),
        OFFSET_STEP => ("offset-step", "Изменить шаг смещения"),
        NORMALIZE => (
            "normalize",
            if binding.is_some_and(|b| b.settings.normalize) {
                "Нормализация включена"
            } else {
                "Нормализация выключена"
            },
        ),
        SHOW_TRACKS => ("tracks", "Библиотека вокала"),
        TRACK_PREV => ("track-prev", "Предыдущая дорожка"),
        TRACK_NEXT => ("track-next", "Следующая дорожка"),
        TRACK_CHOOSE => ("track-choose", "Открыть список дорожек"),
        TRACK_USE => ("track-use", "Привязать выбранную дорожку"),
        TRACK_REFRESH => ("track-refresh", "Обновить библиотеку вокала"),
        TRACK_SEARCH => ("track-search", "Поиск вокальной дорожки по названию файла"),
        TRACK_ADD => ("track-add", "Добавить вокальный файл"),
        TRACK_LINKS_PREV => ("track-links-prev", "Предыдущие связанные композиции"),
        TRACK_LINKS_NEXT => ("track-links-next", "Следующие связанные композиции"),
        MODE => return ("mode", mode_button_label(key, p.profile.mode)),
        MODE_MANUAL => return ("mode-manual", mode_button_label(key, p.profile.mode)),
        MODE_CHORDS => return ("mode-chords", mode_button_label(key, p.profile.mode)),
        VOCAL => {
            return (
                "vocal",
                format!(
                    "Виртуальный выход: {}",
                    p.endpoint_label(p.profile.vocal.as_deref(), false)
                ),
            );
        }
        MONITOR => {
            return (
                "monitor",
                format!(
                    "Монитор: {}",
                    p.endpoint_label(p.profile.monitor.as_deref(), true)
                ),
            );
        }
        REFRESH => ("refresh", "Обновить аудиоустройства"),
        VOICE => {
            return (
                "voice",
                format!(
                    "Клавиша микрофона: {}",
                    key_label(p.profile.config.voice.physical())
                ),
            );
        }
        INTERACTION => {
            return (
                "interaction",
                format!(
                    "Взаимодействие: {}",
                    key_label(p.profile.config.interaction)
                ),
            );
        }
        AUTO_E => (
            "auto-seat",
            if p.profile.config.automatic_interaction {
                "Автоматическая посадка включена"
            } else {
                "Ручная посадка"
            },
        ),
        SAVE_TRACK => ("save-track", "Сохранить привязку"),
        SAVE_PROFILE => ("save-profile", "Сохранить профиль"),
        EXIT_DISCARD => (
            "exit-discard",
            "Отбросить несохранённое и вернуться в Студию",
        ),
        EXIT_KEEP => ("exit-keep", "Продолжить настройку без потери черновика"),
        REMOVE_CONFIRM => (
            "remove-confirm",
            "Отвязать вокал в черновике этой композиции",
        ),
        REMOVE_CANCEL => ("remove-cancel", "Оставить текущую привязку без изменений"),
        ANALYZE => ("analyze", "Проверить вокал"),
        PREVIEW => (
            "preview",
            if p.preview_active() && !p.preview_paused() {
                "Пауза прослушивания"
            } else {
                "Прослушать"
            },
        ),
        PREVIEW_STOP => ("preview-stop", "Остановить прослушивание"),
        SEEK_BACK => ("seek-back", "Назад на пять секунд"),
        SEEK_FORWARD => ("seek-forward", "Вперёд на пять секунд"),
        SHOW_LIVE => ("live", "Запуск в игре"),
        TARGET if p.page == Page::Live => return ("target", p.target_label()),
        TARGET => return ("target", p.target_label()),
        ARM => ("arm", "Подготовить сеанс с вокалом и подтверждением"),
        ARM_MIDI => ("arm-midi", "Подготовить только MIDI без микрофона"),
        ARM_MANUAL => ("arm-manual", "Ручная игра без вокала и автоматических нот"),
        LIVE_STOP => ("live-stop", "Остановить сеанс"),
        SHOW_CALIBRATION => ("calibration", "Калибровка"),
        CORRECTION_DOWN => ("correction-down", "Уменьшить поправку"),
        CORRECTION_STEP => ("correction-step", "Шаг поправки"),
        CORRECTION_UP => ("correction-up", "Увеличить поправку"),
        SEATING_DOWN => ("seating-down", "Уменьшить задержку посадки"),
        SEATING_UP => ("seating-up", "Увеличить задержку посадки"),
        LATE_DOWN => ("late-down", "Уменьшить допустимое опоздание"),
        LATE_UP => ("late-up", "Увеличить допустимое опоздание"),
        RESET_TIMING => ("reset-timing", "Сбросить задержки"),
        COMMAND_START => {
            return (
                "start-key",
                format!(
                    "Клавиша старта: {}",
                    command_label(p.profile.commands.start)
                ),
            );
        }
        COMMAND_PAUSE => {
            return (
                "pause-key",
                format!("Клавиша паузы: {}", command_label(p.profile.commands.pause)),
            );
        }
        COMMAND_STOP => {
            return (
                "stop-key",
                format!("Клавиша стоп: {}", command_label(p.profile.commands.stop)),
            );
        }
        CABLE_TEST => (
            "cable-test",
            if p.cable_test_active() {
                "Остановить тест выхода"
            } else {
                "Тест выхода"
            },
        ),
        EXPORT_REPORT => ("report", "Сохранить отчёт"),
        BACK => ("back", "Назад или отмена"),
        _ => ("unknown", "Действие"),
    };
    (id, label.into())
}

fn music_id(a: music::Action) -> String {
    use music::Action::*;
    let tail = match a {
        Back => "back",
        Insert => "insert",
        Append => "append",
        Queue => "queue",
        Archive => "archive",
        Duplicates => "duplicates",
        Locate => "locate",
        SaveStudio => "save-studio",
        Session => "session",
        Preserved => "preserved",
        Arrange => "arrange",
        Up => "up",
        Down => "down",
        Clear => "clear",
        Restore => "restore",
        Add => "add",
        Folder => "folder",
        Search => return "library.search".into(),
        Starred => return "library.favorites".into(),
        Sort => return "library.sort".into(),
        Sets => "sets",
        All => "all",
        Reset => "reset",
        Details => "details",
        Review => "review",
        Favorite => "favorite",
        Name => "name",
        Remove => "remove",
        Undo => "undo",
        Open => "open",
        _ => "other",
    };
    format!("library.action.{tail}")
}
fn source_id(key: usize, draft: bool) -> String {
    let tail = match key {
        27 => "back",
        13 => {
            if draft {
                "apply"
            } else {
                "edit"
            }
        }
        0x53 => "save",
        0x5a => "undo",
        0x59 => "redo",
        0x41 => "source",
        0x42 => "result",
        0x21 => "previous",
        0x22 => "next",
        crate::notes::writing::OPEN_LEGACY => "legacy-text",
        crate::notes::roll_edit::OPEN => "piano-roll",
        sc::STREAMS => "midi-events",
        sc::EXPORT => "export-edited",
        _ => return format!("source.command.{key}"),
    };
    format!("source.action.{tail}")
}

fn source_history_enabled(book: &crate::notes::Book, key: usize) -> bool {
    // A source-layer hop belongs to Book history without editing either Project.
    match key {
        0x5a => book.can_undo(),
        0x59 => book.can_redo(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::source_history_enabled;
    use crate::notes::{Book, tracks};
    use std::path::Path;

    const ARCHIVE: &[u8] = include_bytes!("../../../../../fixtures/t05-streams.autoplay");

    fn publish(book: &mut Book, action: usize) {
        let update = book.prepare_update(action).unwrap().unwrap();
        book.publish(update);
        book.finish_draft();
    }

    fn enabled(book: &Book) -> (bool, bool) {
        (
            source_history_enabled(book, 0x5a),
            source_history_enabled(book, 0x59),
        )
    }

    #[test]
    fn source_history_buttons_follow_layer_hops_without_project_edits() {
        let mut book = Book::read(Path::new("test.autoplay"), ARCHIVE).unwrap();
        let original = book.project.song().clone();
        book.cursor = 23;
        assert_eq!(enabled(&book), (false, false));
        assert!(!book.project.can_undo() && !book.project.can_redo());

        book.open_rack().unwrap();
        book.rack_action(tracks::SOURCE + 1, 4).unwrap();
        publish(&mut book, tracks::APPLY);
        assert_eq!(book.layers.active, 1);
        assert!(book.dirty());
        assert!(!book.project.can_undo() && !book.project.can_redo());
        assert!(book.can_undo());
        assert_eq!(enabled(&book), (true, false));

        book.cursor = 12;
        publish(&mut book, 0x5a);
        assert_eq!(book.layers.active, 0);
        assert_eq!(book.cursor, 23);
        assert_eq!(book.project.song(), &original);
        assert!(!book.dirty());
        assert!(!book.project.can_undo() && !book.project.can_redo());
        assert!(book.can_redo());
        assert_eq!(enabled(&book), (false, true));
        assert!(book.prepare_update(0x5a).unwrap().is_none());

        publish(&mut book, 0x59);
        assert_eq!(book.layers.active, 1);
        assert_eq!(book.cursor, 12);
        assert!(!book.project.can_undo() && !book.project.can_redo());
        assert_eq!(enabled(&book), (true, false));
        assert!(book.prepare_update(0x59).unwrap().is_none());
        assert_eq!(book.root().bytes(), ARCHIVE);
        assert!(source_history_enabled(&book, 13));
    }
}
