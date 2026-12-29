//! Product semantics built from the current screen and shared paint geometry.
use super::*;
use crate::accessibility::{Bounds, Node, Range, Role, Scene, Scroll};
use std::collections::BTreeMap;
#[path = "catalog.rs"]
mod catalog_scene;
#[path = "import.rs"]
mod import_scene;
#[path = "lesson.rs"]
mod lesson_scene;
#[path = "piano_edit.rs"]
mod piano_edit_scene;
#[path = "rehearsal.rs"]
mod rehearsal_scene;
#[path = "selection_tracks.rs"]
pub(super) mod selection_tracks;
#[path = "sound.rs"]
mod sound_scene;
#[path = "text_scale.rs"]
mod text_scale_scene;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Command {
    Home(usize),
    Studio(studio_mode::Action),
    Section(usize),
    Learning(usize),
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
    MusicSet {
        action: music::SetAction,
        stamp: String,
    },
    Song(crate::library::Id),
    MusicValue,
    MusicScroll,
    Resume(music::ResumeAction),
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
    Appearance {
        action: crate::appearance_settings::Action,
        revision: u64,
    },
    Catalog(catalog::Hit),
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
    Rehearsal {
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
struct Builder<'a> {
    app: &'a App,
    layout: canvas::Layout,
    frame: Frame,
    origin: [i32; 2],
}
impl Builder<'_> {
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
    fn home(&mut self) {
        self.navigation();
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
    fn navigation(&mut self) {
        const IDS: [&str; 8] = [
            "studio",
            "learning",
            "midi",
            "notes",
            "import",
            "recognition",
            "settings",
            "help",
        ];
        for (index, bounds, name) in self.layout.accessible_navigation() {
            let mut node = Node::button(format!("navigation.{}", IDS[index]), name, bounds);
            node.enabled = studio_mode::navigation_enabled(self.app);
            node.focused = self.app.focus == Some(studio_mode::NAV_FOCUS + index);
            self.add(node, Some(Command::Section(index)));
        }
    }
    fn learning(&mut self) {
        self.navigation();
        for (index, bounds, mut name) in self.layout.accessible_learning() {
            if index == 7 {
                name = match self.app.keyboard {
                    keys::Mapping::Virtual => "Раскладка: Virtual Piano · изменить",
                    keys::Mapping::Studio => "Раскладка: Studio · 37 клавиш · изменить",
                }
                .into();
            }
            let mut node = Node::button(format!("learning.step.{index}"), name, bounds);
            node.enabled = studio_mode::learn_enabled(self.app, index);
            node.focused = self.app.focus == Some(studio_mode::LEARN_FOCUS + index);
            if !node.enabled {
                node.help = match index {
                    0 => "Выберите раскладку Virtual Piano и остановите исполнение.",
                    3 => "Сначала завершите попытку в полуавтоматическом режиме.",
                    4 => {
                        "Остановите исполнение и закройте текущую панель перед просмотром истории."
                    }
                    _ => "Сначала откройте композицию и настройте полуавтомат.",
                }
                .into();
            }
            self.add(node, Some(Command::Learning(index)));
        }
    }
    fn manual(&mut self) {
        let Some(visit) = self.app.manual.as_ref() else {
            return;
        };
        for (index, bounds, name) in self.layout.accessible_transport() {
            if index == 3 {
                let mut node = Node::new("manual.volume", name, Role::Slider, bounds);
                node.focusable = true;
                node.range = Some(Range {
                    value: self.app.player.volume() as f64,
                    min: 0.,
                    max: 100.,
                    step: 1.,
                });
                self.add(node, Some(Command::Volume));
            } else {
                let mut node = Node::button(
                    ["manual.start", "manual.pause", "manual.stop"][index],
                    if index == 0 {
                        "Начать вручную".into()
                    } else {
                        name
                    },
                    bounds,
                );
                node.enabled = match index {
                    0 => !self.app.state.busy() || self.app.state == Phase::Stopping,
                    1 => matches!(
                        self.app.state,
                        Phase::Playing | Phase::Paused | Phase::CountIn | Phase::CountPaused
                    ),
                    _ => self.app.state.busy(),
                };
                node.focused = self.app.focus == Some(index);
                self.add(node, Some(Command::Manual(index)));
            }
        }
        for (index, bounds, name) in self.layout.accessible_manual() {
            let mut node = Node::button(
                if index == 4 {
                    "manual.hud"
                } else {
                    "manual.back"
                },
                name,
                bounds,
            );
            node.focused = self.app.focus == Some(index);
            self.add(node, Some(Command::Manual(index)));
        }
        let (complete, total) = visit.guide.progress();
        self.status(format!("Вручную: шаг {complete} из {total}. Музыка начинается только по команде «Начать вручную»."));
    }
    fn studio_header(&mut self) {
        let controls = self.layout.accessible_studio_header();
        for (start, end, id, label) in [
            (0, 3, "studio.modes", "Как играть"),
            (3, 5, "studio.places", "Где играть"),
        ] {
            let first = controls[start].1;
            let last = controls[end - 1].1;
            let bounds = Bounds {
                x: first.x,
                y: first.y,
                width: last.x + last.width - first.x,
                height: first.height,
            };
            let mut group = Node::new(id, label, Role::List, bounds);
            group.selection_required = true;
            self.add(group, None);
        }
        for (index, (action, bounds)) in controls.into_iter().enumerate() {
            let name = if action == studio_mode::Action::Mapping {
                match self.app.keyboard {
                    keys::Mapping::Virtual => "Раскладка Virtual Piano",
                    keys::Mapping::Studio => "Раскладка Studio, 37 клавиш",
                }
            } else {
                action.label()
            };
            let mut node = Node::button(action.id(), name, bounds);
            node.enabled = studio_mode::enabled(self.app, action);
            node.focused = self.app.focus == Some(studio_mode::FOCUS + index);
            match action {
                studio_mode::Action::Mode(_) => {
                    node.parent = "studio.modes".into();
                    node.selected = Some(studio_mode::chosen(self.app, action));
                }
                studio_mode::Action::Place(_) => {
                    node.parent = "studio.places".into();
                    node.selected = Some(studio_mode::chosen(self.app, action));
                }
                _ => {}
            }
            node.help = if !node.enabled
                && ((action == studio_mode::Action::Mode(studio_mode::Mode::Assisted)
                    && self.app.studio.place == studio_mode::Place::Game)
                    || (action == studio_mode::Action::Place(studio_mode::Place::Game)
                        && self.app.practice.is_some()))
            {
                "Сначала завершите текущее действие и сохраните изменения композиции."
            } else {
                "Выбор не запускает музыку или ввод в игру. Запуск выполняется отдельно."
            }
            .into();
            self.add(node, Some(Command::Studio(action)));
        }
    }
    fn studio(&mut self) {
        if self.layout.quick_count(self.app) != 0
            && (self.app.quick_music.more || self.app.quick_music.edit_kind().is_some())
        {
            // The visible modal replaces the underlying interaction tree.
            // Retained transport and list commands must not leak through.
            self.compact();
            return;
        }
        if studio_mode::visible(self.app) {
            self.navigation();
            self.studio_header();
        } else {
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
            if index == 0
                && studio_mode::visible(self.app)
                && self.app.studio.place == studio_mode::Place::Game
            {
                name = "Подготовка к игре".into();
            } else if index == 0 && state == Phase::Finished {
                name = "Повторить".into();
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
        if playback::seek_visible(self.app) {
            let mut n = Node::new(
                "studio.seek",
                "Позиция воспроизведения, секунды",
                Role::Slider,
                self.layout.accessible_seek(),
            );
            let rate = f64::from(pianino_preview::RATE);
            let end = self.app.duration.saturating_sub(1);
            n.range_continuous = true;
            n.range = Some(Range {
                value: self.app.scrub_frame.unwrap_or(self.app.frame).min(end) as f64 / rate,
                min: 0.,
                max: end as f64 / rate,
                step: 5.,
            });
            n.focusable = true;
            n.focused = self.app.focus == Some(playback::SEEK_FOCUS);
            n.help = "Стрелки — пять секунд; Home — начало; End — конец".into();
            self.add(n, Some(Command::Seek));
        }
        self.compact();
        if self.app.practice.is_none() && self.app.manual.is_none() {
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
        } else if self.app.practice.as_ref().is_some_and(|t| t.desk.is_none())
            && !self.app.state.busy()
            && !self.app.placement.editing()
        {
            let mut n = Node::button(
                "studio.source",
                "Разбор нот",
                self.layout.accessible_note_entry(self.app),
            );
            n.enabled = source::available(self.app);
            n.focused = self.app.focus == Some(11);
            self.add(n, Some(Command::Entry(1)));
        }
        if game::entry_available(self.app) {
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
        if game::assist_available(self.app) {
            let mut n = Node::button(
                "studio.assist",
                if self.app.practice.is_some() {
                    "Выйти из Assist"
                } else if self.app.studio.place == studio_mode::Place::Game {
                    "Assist (игра)"
                } else {
                    "Assist (ПК)"
                },
                self.layout.accessible_assist_entry(self.app),
            );
            n.help = if self.app.studio.place == studio_mode::Place::Game {
                "Фиксированная партия в выбранном игровом окне. Настройка и подготовка не запускают ввод."
            } else {
                "Локальный Assist на ПК: часть нот играет человек, часть — приложение. Не управляет Majestic."
            }
            .into();
            n.focused = self.app.focus == Some(game::ASSIST_FOCUS);
            self.add(n, Some(Command::AssistEntry));
        }
        if self.app.practice.is_some() {
            self.lesson_controls();
        }
        self.tools();
        if self.app.hud_error.is_none()
            && self.app.state == Phase::Finished
            && let Some(training) = self.app.practice.as_ref().filter(|training| {
                training
                    .desk
                    .as_ref()
                    .is_some_and(|desk| desk.page == crate::desk::Page::Playing)
            })
        {
            // Announce the same completed-exercise fact as the visible header.
            // Ordinary Studio, live scoring and explicit errors keep their
            // existing status; no animation-rate achievement announcements.
            self.status(training.status(
                &self.app.chart,
                self.app.keyboard,
                self.app.state,
                self.app.frame,
                self.app.player.rehearse,
            ));
            return;
        }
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
        let first = p.page_start(count);
        if !p.more {
            list.scroll = Some(Scroll::new(first, count, p.len()));
            list.selection_required = p.len() != 0;
        }
        if let Some((text, _)) = drop_hover::cue().compact() {
            list.help = text.into();
        }
        self.add(list, (!p.more).then_some(Command::CompactScroll));
        if let Some((text, _)) = drop_hover::cue().compact() {
            let mut status = Node::new(
                "studio.compact.drop-status",
                text,
                Role::Text,
                self.layout.accessible_compact_drop_status(),
            );
            status.parent = "studio.compact".into();
            self.add(status, None);
        }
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
            n.enabled = p.enabled(cmd, self.app.loading.active());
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
            n.enabled = p.enabled(C::Row(index), self.app.loading.active());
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
            for (key, bounds) in self.layout.accessible_p09_current_buttons(p) {
                let (id, name) = p09_label(p, key);
                let mut n = Node::button(format!("p09.{id}"), name, bounds);
                n.enabled = p.button_enabled(key);
                n.focused = p.focused() == Some(key);
                if key == p09::ATTACH {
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
                    n.identity = format!("{}:{}", p.ui_owner, p.track_cursor);
                    n.help = p
                        .catalog
                        .tracks
                        .get(p.track_cursor)
                        .map_or_else(String::new, |track| {
                            track.path().to_string_lossy().into_owned()
                        });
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
            for (key, bounds, name) in self
                .layout
                .accessible_hud(self.app.placement.settings().legacy().is_some())
            {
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
                n.help = format!(
                    "Положение и размер HUD: {:?}",
                    self.app.placement.settings().percentages()
                );
                if let Some(v) = self.app.placement.settings().legacy() {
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
                    if matches!(key, crate::hud::AUTO_SHOW | crate::hud::ALL_KEYS) {
                        n.role = Role::CheckBox;
                        n.invoke = false;
                        n.toggle = Some(if key == crate::hud::AUTO_SHOW {
                            v.enabled()
                        } else {
                            v.all_keys()
                        });
                    }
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
    fn music(&mut self) {
        use music::Action::*;
        let p = self.app.music.as_ref().unwrap();
        if let Some(r) = &p.resume {
            for (key, bounds, name) in self.layout.accessible_resume() {
                let id = match key {
                    music::ResumeAction::Continue => "continue",
                    music::ResumeAction::Draft => "draft",
                    music::ResumeAction::Leave => "back",
                    music::ResumeAction::Refresh => "refresh",
                };
                let mut n = Node::button(format!("session.{id}"), name, bounds);
                n.focused = r.focus == key;
                n.identity = format!("{:?}:{:?}", r.song, r.pin);
                n.enabled = match key {
                    music::ResumeAction::Continue => r.song.is_some() && r.title.is_some(),
                    music::ResumeAction::Draft => r.pin.is_some() && r.entry.is_some(),
                    _ => true,
                };
                if key == music::ResumeAction::Draft
                    && let Some(preview) = &r.preview
                {
                    n.help = format!("{}. {}", preview.summary(), preview.text);
                }
                self.add(n, Some(Command::Resume(key)));
            }
            if let (Some(preview), Some((x, y, width, height))) =
                (&r.preview, self.layout.resume_preview_rect())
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
                node.identity = format!("{:?}", r.pin);
                node.help = preview.summary();
                self.add(node, None);
            }
            self.status(if p.message.is_empty() {
                r.title.as_deref().unwrap_or("Позиция ещё не сохранена")
            } else {
                &p.message
            });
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
        if p.card.is_some()
            || p.legacy.is_some()
            || p.art.editor.is_some()
            || p.transfer.is_some()
            || p.deck.open
            || p.audit.is_some()
        {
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
                Open | Name | Favorite | Remove | Details | Insert | Append | Archive | Locate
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
                n.help = format!(
                    "{}; {}",
                    song.path.display(),
                    if song.favorite {
                        "Избранное"
                    } else {
                        "Композиция"
                    }
                );
                self.add(n, Some(Command::Song(song.id)));
            }
        }
        self.status(if let Some((tip, _)) = drop_hover::cue().full() {
            tip.to_owned()
        } else if p.message.is_empty() {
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
            self.status("Дополнительный редактор. Escape возвращает к разбору нот.");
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
                _ => continue,
            };
            let mut node = Node::button(format!("versions.action.{id}"), name, bounds);
            node.enabled = p.enabled(action, can_name);
            node.focused = p.focus == action;
            if action == versions::Action::Restore {
                node.identity = format!("{:?}", p.rows.get(p.selected));
                node.help = "Открывает выбранную версию в новом файле. Текущая партия сначала сохраняется в истории.".into();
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
                        C::Navigate(route) => (route.id(), route.title()),
                        C::OpenAudioDiagnostics => ("open-audio-diagnostics", "Проверка звучания"),
                        _ => ("open-preparation", "Параметры подготовки"),
                    };
                    (format!("controls.{id}"), name.into())
                }
            };
            let mut n = Node::button(id, name, bounds);
            n.focused = p.focus == key;
            if key == C::Undo {
                n.enabled = p.can_undo();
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
        if p.group == 0 && p.listening.is_none() && p.swap.is_none() && p.focus != C::Find {
            for (key, bounds, name) in self.layout.accessible_quick(self.app) {
                let id = match key {
                    0x50 => "studio.hud-settings",
                    0x4d => "studio.count-in",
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
    let context = if app.data.is_some() {
        "data"
    } else if app.catalog.is_some() {
        "catalog"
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
        "calibration"
    } else if app.import.is_some() {
        "import"
    } else if app.studio.learning {
        "learning"
    } else if app.book.is_home() && !app.book.open {
        "home"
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
        identity.push_str(&format!(":{}", app.midi.accessibility_revision()));
    }
    if context == "piano-edit"
        && let Some(panel) = &app.piano_edit
    {
        identity.push_str(&format!(":{}", panel.revision));
    }
    if matches!(context, "studio" | "lesson")
        && let Some(training) = &app.practice
    {
        identity.push_str(&format!(
            ":{}:{}",
            training.reviews.owner, training.reviews.revision
        ));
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
    match context {
        "home" => b.home(),
        "learning" => b.learning(),
        "manual" => b.manual(),
        "import" => b.import(),
        "studio" => b.studio(),
        "hud" => {
            b.tools();
            b.status(app.desktop.hud_status(
                app.hud_error.as_deref(),
                app.placement.settings().legacy().is_some(),
            ));
        }
        "music" => b.music(),
        "catalog" => b.catalog(),
        "source" => b.source(),
        "sound" => b.sound(),
        "rehearsal" => b.rehearsal(),
        "lesson" => b.lesson(),
        "controls" => b.controls(),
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
