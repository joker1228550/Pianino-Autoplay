//! The actual listening queue, separate from library selection and Studio.
//! Expose only the viewport plus retained selection/current rows. Read-only
//! publication performs no filesystem scan, queue save or transport action.
use super::*;
use crate::library::Library;
use crate::win::playlist::{Action, Deck};
use pianino_preview::{RATE, scaled_frame};

fn clock(frame: u64) -> String {
    let seconds = frame / u64::from(RATE);
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

fn control(
    deck: &Deck,
    library: &Library,
    action: Action,
    bounds: Bounds,
    label: String,
) -> (Node, Option<Command>) {
    let request = deck.access(action).expect("visible queue owner");
    let name = match action {
        Action::Slower => "Замедлить выбранную композицию на 5 %".into(),
        Action::Faster => "Ускорить выбранную композицию на 5 %".into(),
        _ => label,
    };
    let mut node = Node::button(request.id(), name, bounds);
    node.identity = format!("{request:?}");
    node.enabled = deck.enabled_in_library(library, action);
    node.focused = deck.focus == action;
    node.help = match action {
        Action::Play => "Начать с выбранной записи; недоступные источники пропускаются. Студия остаётся без изменений.",
        Action::Pause => "Пауза и продолжение только прослушивания очереди.",
        Action::Stop => "Остановить прослушивание очереди и сбросить её позицию.",
        Action::Previous | Action::Next => "Перейти относительно текущей звучащей записи. Выделение списка сохраняется.",
        Action::Remove => "Убрать только выбранную запись из очереди. Библиотека и исходный файл сохраняются.",
        Action::Cycle => "Переключить повтор: без повтора, одна композиция, вся очередь.",
        Action::Shuffle => "Перемешать очередь или вернуть прежний порядок. Порядок библиотеки сохраняется.",
        Action::Insert => "Поставить выбранные в библиотеке композиции после текущей записи. Выбор строки очереди и состояние прослушивания сохраняются.",
        Action::Append => "Добавить выбранные в библиотеке композиции в конец без повторных записей. Выбор строки очереди и состояние прослушивания сохраняются.",
        Action::Slower | Action::Faster => "Темп только выбранной записи, 50–150 %. Для звучащей записи изменение применяется при следующем запуске.",
        Action::Back => "Вернуться в «Мою музыку». Состояние очереди сохраняется для следующего явного запуска.",
        Action::Row(_) => "Выбрать композицию без запуска.",
    }.into();
    if action == Action::Shuffle {
        node.role = Role::CheckBox;
        node.toggle = Some(deck.queue.shuffle);
    }
    (node, Some(Command::Playlist(request)))
}

fn nodes(layout: &canvas::Layout, deck: &Deck, library: &Library) -> Vec<(Node, Option<Command>)> {
    let mut out = Vec::new();
    let [
        summary_bounds,
        transport_bounds,
        position_bounds,
        notice_bounds,
    ] = layout.accessible_queue_text();
    let controls = layout.accessible_queue_controls(deck);
    for (action, bounds, name) in controls.iter().take(7) {
        out.push(control(deck, library, *action, *bounds, name.clone()));
    }
    let visible = layout.queue_count();
    let first = deck.first(visible);
    let mut list = Node::new(
        "playlist.list",
        "Очередь прослушивания",
        Role::List,
        layout.accessible_queue_list(),
    );
    list.identity = deck.accessibility_owner().to_string();
    list.selection_required = !deck.queue.items.is_empty();
    list.scroll = Some(deck.scroll(visible));
    out.push((
        list,
        Some(Command::PlaylistScroll(deck.accessibility_owner())),
    ));
    let mut rows = (first..(first + visible).min(deck.queue.items.len())).collect::<Vec<_>>();
    if deck.cursor < deck.queue.items.len() {
        rows.push(deck.cursor);
    }
    if let Some(current) = deck.queue.current
        && let Some(index) = deck.queue.items.iter().position(|item| item.id == current)
    {
        rows.push(index);
    }
    rows.sort_unstable();
    rows.dedup();
    for index in rows {
        let item = &deck.queue.items[index];
        let selected = index == deck.cursor;
        let current = deck.queue.current == Some(item.id);
        let song = deck.song(library, item);
        let request = deck.access(Action::Row(index)).expect("current queue row");
        let bounds = layout.accessible_queue_row(deck, index);
        let mut row = Node::button(
            request.id(),
            song.map_or_else(|| "Запись недоступна".into(), |song| song.title.clone()),
            bounds,
        );
        row.identity = format!("{request:?}");
        row.parent = "playlist.list".into();
        row.role = Role::ListItem;
        row.selected = Some(selected);
        row.tab_stop = selected;
        row.scroll_item = true;
        row.offscreen = bounds.width == 0.0;
        row.focused = deck.focus == Action::Row(index);
        let duration = if song.is_none() {
            "Недоступна: запись библиотеки отсутствует или её содержимое изменено.".into()
        } else if let Some(times) = &deck.times {
            times.get(&item.id).map_or_else(
                || "Недоступна: источник не удалось прочитать.".into(),
                |frames| format!("Длительность {}.", clock(*frames)),
            )
        } else if deck.measuring() {
            "Длительность проверяется.".into()
        } else {
            "Длительность неизвестна.".into()
        };
        row.help = format!(
            "Запись {} из {}. Темп {} %. {} {}Выбор не запускает музыку; выполнение начинает прослушивание с этой позиции и пропускает недоступные источники.",
            index + 1,
            deck.queue.items.len(),
            item.speed,
            duration,
            if current {
                "Текущая запись транспорта. "
            } else {
                ""
            },
        );
        out.push((row, Some(Command::Playlist(request))));
    }
    for (action, bounds, name) in controls.into_iter().skip(7) {
        out.push(control(deck, library, action, bounds, name));
    }
    out.push((
        Node::new(
            "playlist.library-selection",
            format!(
                "Выбрано в библиотеке: {}. Для изменения выбора вернитесь к моей музыке.",
                deck.library_selection_count()
            ),
            Role::Text,
            layout.accessible_queue_selection(),
        ),
        None,
    ));
    let summary = if deck.measuring() {
        format!(
            "Очередь: {} записей. Считаем длительность…",
            deck.queue.items.len()
        )
    } else if let Some(times) = &deck.times {
        format!(
            "Доступно {} из {}. Общая длительность доступных записей {}.",
            times.len(),
            deck.queue.items.len(),
            clock(deck.total)
        )
    } else {
        format!(
            "Очередь: {} записей. Общая длительность неизвестна.",
            deck.queue.items.len()
        )
    };
    out.push((
        Node::new("playlist.summary", summary, Role::Text, summary_bounds),
        None,
    ));
    let current = deck
        .queue
        .current
        .and_then(|id| deck.queue.items.iter().find(|item| item.id == id))
        .and_then(|item| deck.song(library, item))
        .map_or("Выберите композицию", |song| {
            song.title.as_str()
        });
    out.push((
        Node::new(
            "playlist.transport",
            format!("{} · {current}", deck.state_label()),
            Role::Text,
            transport_bounds,
        ),
        None,
    ));
    out.push((
        Node::new(
            "playlist.position",
            format!(
                "{} / {}",
                clock(scaled_frame(deck.position, deck.playing_speed)),
                if deck.duration_known() {
                    clock(deck.duration)
                } else {
                    "длительность неизвестна".into()
                }
            ),
            Role::Text,
            position_bounds,
        ),
        None,
    ));
    let note = if deck.message.is_empty() {
        "↑ ↓ — выбор; Enter — играть; Esc — к музыке. Исходная партия остаётся в Студии."
    } else {
        &deck.message
    };
    out.push((
        Node::new("playlist.notice", note, Role::Text, notice_bounds),
        None,
    ));
    out
}

impl Builder<'_> {
    pub(super) fn playlist(&mut self) {
        let Some(panel) = &self.app.music else {
            return;
        };
        for (mut node, command) in nodes(&self.layout, &panel.deck, &panel.lib) {
            let shortcut = match &command {
                Some(Command::Playlist(request)) => match request.button() {
                    Some(Action::Play) => Some(sc::START),
                    Some(Action::Pause) => Some(sc::PAUSE),
                    Some(Action::Stop) => Some(sc::STOP),
                    _ => None,
                },
                _ => None,
            };
            if let Some(command) = shortcut {
                node.shortcut = self.app.keys.label(sc::STUDIO, command);
            }
            node.focused &= self.app.workspace.focus.is_none();
            self.add(node, command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::Repeat;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Fixture {
        directory: PathBuf,
        library: Library,
        deck: Deck,
    }
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let directory = std::env::temp_dir().join(format!(
                "pianino-queue-uia-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&directory).unwrap();
            let mut library = Library::open(directory.clone()).unwrap();
            // Read-only semantic fixtures describe local library identities;
            // they neither decode nor play the placeholder source paths.
            library
                .add(
                    (1_u64..=12)
                        .map(|id| {
                            (
                                directory.join(format!("Партия-{id}.mid")),
                                pianino_midi::project_file::sha256(&id.to_le_bytes()),
                            )
                        })
                        .collect(),
                )
                .unwrap();
            let mut deck = Deck::new(Some(directory.clone()));
            deck.add(&library.songs().iter().collect::<Vec<_>>(), false)
                .unwrap();
            deck.open = true;
            deck.queue.current = Some(1);
            Self {
                directory,
                library,
                deck,
            }
        }
        fn snapshot(&self, layout: &canvas::Layout) -> Scene {
            let root = Node::new(
                "pianino.studio",
                "Pianino Studio",
                Role::Pane,
                layout.accessible_client(),
            );
            let mut scene = Scene {
                context: "playlist".into(),
                nodes: vec![root],
            };
            scene.nodes.extend(
                nodes(layout, &self.deck, &self.library)
                    .into_iter()
                    .map(|(node, _)| node),
            );
            assert!(scene.valid());
            scene
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }

    #[test]
    fn queue_tree_exposes_selected_and_current_sources_independently_without_writing() {
        let mut fixture = Fixture::new();
        fixture.deck.cursor = 11;
        fixture.deck.focus = Action::Row(11);
        fixture.deck.position = u64::from(RATE) * 3;
        let layout = canvas::Layout::new(880, 520, 96);
        let library_before = std::fs::read(fixture.directory.join("music.pnlib")).unwrap();
        let queue_before = std::fs::read(fixture.directory.join("queue.pnq")).unwrap();
        let scene = fixture.snapshot(&layout);
        let selected = scene.node("playlist.song.12").unwrap();
        let current = scene.node("playlist.song.1").unwrap();
        assert_eq!(selected.role, Role::ListItem);
        assert_eq!(selected.selected, Some(true));
        assert!(selected.focused && !selected.offscreen);
        assert_eq!(current.selected, Some(false));
        assert!(current.offscreen && current.help.contains("Текущая запись транспорта"));
        assert!(scene.node("playlist.list").unwrap().selection_required);
        assert_eq!(
            scene.node("playlist.list").unwrap().scroll,
            Some(fixture.deck.scroll(layout.queue_count()))
        );
        assert!(!scene.node("playlist.pause").unwrap().enabled);
        assert!(scene.node("playlist.stop").unwrap().enabled);
        assert!(
            scene
                .node("playlist.summary")
                .unwrap()
                .name
                .contains("длительность неизвестна")
        );
        assert_eq!(
            scene.node("playlist.position").unwrap().name,
            "00:03 / длительность неизвестна"
        );
        assert_eq!(
            scene
                .nodes
                .iter()
                .filter(|node| node.role == Role::ListItem)
                .count(),
            layout.queue_count() + 1
        );
        assert_eq!(
            std::fs::read(fixture.directory.join("music.pnlib")).unwrap(),
            library_before
        );
        assert_eq!(
            std::fs::read(fixture.directory.join("queue.pnq")).unwrap(),
            queue_before
        );
    }

    #[test]
    fn queue_tree_reports_repeat_speed_availability_and_dynamic_transport_labels() {
        let mut fixture = Fixture::new();
        fixture.deck.queue.repeat = Repeat::One;
        fixture.deck.queue.toggle_shuffle(7);
        fixture.deck.cursor = fixture.deck.at(1);
        fixture.deck.queue.set_speed(1, 50).unwrap();
        fixture.deck.phase = crate::runtime::Phase::Paused;
        fixture.deck.duration = u64::from(RATE) * 2;
        fixture.deck.times = Some(std::collections::HashMap::from([(
            1,
            fixture.deck.duration,
        )]));
        fixture.deck.total = fixture.deck.duration;
        let scene = fixture.snapshot(&canvas::Layout::new(880, 520, 96));
        assert_eq!(scene.node("playlist.repeat").unwrap().name, "Повтор одной");
        assert_eq!(scene.node("playlist.shuffle").unwrap().toggle, Some(true));
        assert_eq!(
            scene.node("playlist.shuffle").unwrap().name,
            "Вернуть порядок"
        );
        assert!(!scene.node("playlist.slower").unwrap().enabled);
        assert!(scene.node("playlist.faster").unwrap().enabled);
        assert_eq!(scene.node("playlist.pause").unwrap().name, "Продолжить");
        assert_eq!(scene.node("playlist.play").unwrap().name, "С начала");
        assert!(
            scene
                .node("playlist.summary")
                .unwrap()
                .name
                .contains("Доступно 1 из 12")
        );
        assert!(
            scene
                .node("playlist.song.1")
                .unwrap()
                .help
                .contains("Темп 50 %")
        );
        assert!(
            scene
                .nodes
                .iter()
                .filter(|node| node.role == Role::ListItem && node.id != "playlist.song.1")
                .all(|node| node.help.contains("Недоступна"))
        );
        fixture.deck.queue = crate::queue::Queue::default();
        fixture.deck.cursor = 0;
        fixture.deck.position = 0;
        fixture.deck.duration = 0;
        fixture.deck.times = Some(std::collections::HashMap::new());
        fixture.deck.total = 0;
        fixture.deck.phase = crate::runtime::Phase::Ready;
        let empty = fixture.snapshot(&canvas::Layout::new(880, 520, 96));
        assert!(!empty.node("playlist.list").unwrap().selection_required);
        assert!(!empty.node("playlist.play").unwrap().enabled);
        assert!(empty.node("playlist.back").unwrap().enabled);
        assert!(!empty.nodes.iter().any(|node| node.role == Role::ListItem));
    }

    #[test]
    fn queue_control_provider_bounds_hit_the_same_native_actions_and_stale_rows_retire() {
        let mut fixture = Fixture::new();
        let layout = canvas::Layout::new(1366, 768, 120);
        let before = nodes(&layout, &fixture.deck, &fixture.library);
        let mut buttons = Vec::new();
        for (node, command) in &before {
            let Some(Command::Playlist(request)) = command else {
                continue;
            };
            let Some(action) = request.button() else {
                continue;
            };
            buttons.push((node.id.as_str(), action));
            let x = (node.bounds.x + node.bounds.width / 2.0) as i32;
            let y = (node.bounds.y + node.bounds.height / 2.0) as i32;
            assert_eq!(layout.queue_hit(&fixture.deck, x, y), Some(action));
        }
        assert_eq!(
            buttons,
            [
                ("playlist.repeat", Action::Cycle),
                ("playlist.shuffle", Action::Shuffle),
                ("playlist.slower", Action::Slower),
                ("playlist.faster", Action::Faster),
                ("playlist.remove", Action::Remove),
                ("playlist.insert", Action::Insert),
                ("playlist.append", Action::Append),
                ("playlist.back", Action::Back),
                ("playlist.previous", Action::Previous),
                ("playlist.next", Action::Next),
                ("playlist.stop", Action::Stop),
                ("playlist.pause", Action::Pause),
                ("playlist.play", Action::Play),
            ],
            "the complete approved queue buttons must retain their own UIA commands"
        );
        let (old, Some(Command::Playlist(request))) = before
            .iter()
            .find(|(node, _)| node.id == "playlist.song.1")
            .unwrap()
        else {
            panic!("first row")
        };
        fixture.deck.queue.items[0].digest[0] ^= 1;
        let after = fixture.snapshot(&layout);
        assert_ne!(
            after.node("playlist.song.1").unwrap().identity,
            old.identity
        );
        assert_eq!(
            fixture.deck.resolve(request),
            Err(crate::win::playlist::AccessError::Unavailable)
        );
        assert!(
            after
                .node("playlist.song.1")
                .unwrap()
                .help
                .contains("содержимое изменено")
        );
    }
}
