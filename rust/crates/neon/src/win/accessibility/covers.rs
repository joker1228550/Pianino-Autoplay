//! The visible L06 editor replaces its parent metadata scene. Every action
//! uses the same geometry, state checks and owned draft as mouse/keyboard.
use super::*;
use music::covers::{self, Access, Button, online::Action};

fn id(action: Access) -> String {
    let tail = match action {
        Access::Button(button) => match button {
            Button::File => "file",
            Button::Clipboard => "clipboard",
            Button::Hide => "hide",
            Button::Auto => "automatic",
            Button::Archive => "archive",
            Button::Search => "search",
            Button::Link => "link",
            Button::Cancel => "cancel",
            Button::Apply => "apply",
        },
        Access::Online(action) => match action {
            Action::Field(index) => return format!("library.cover.online.field.{index}"),
            Action::Row(index) => return format!("library.cover.online.result.{index}"),
            Action::Submit => "online.submit",
            Action::Direct => "online.direct",
            Action::SourcePage => "online.page",
            Action::Prev => "online.previous",
            Action::Next => "online.next",
            Action::Cancel => "online.cancel",
            Action::Choose => "online.choose",
        },
    };
    format!("library.cover.{tail}")
}

fn nodes(layout: &canvas::Layout, panel: &music::Panel) -> Vec<(Node, Option<Command>)> {
    let Some(editor) = &panel.art.editor else {
        return Vec::new();
    };
    let controls = if let Some(online) = &editor.online {
        layout
            .accessible_cover_online(online)
            .into_iter()
            .map(|(action, rect, label)| (Access::Online(action), rect, label))
            .collect()
    } else {
        layout
            .accessible_cover_controls()
            .into_iter()
            .map(|(action, rect, label)| (Access::Button(action), rect, label))
            .collect::<Vec<_>>()
    };
    let mut result = Vec::new();
    for (action, rect, label) in controls {
        let stamp = covers::accessibility::stamp_for(panel, action).unwrap();
        let mut node = Node::button(id(action), label, rect);
        node.identity = stamp.clone();
        node.enabled = covers::accessibility::enabled_for(panel, action);
        node.focused = match action {
            Access::Button(button) => editor.focus == button,
            Access::Online(action) => editor
                .online
                .as_ref()
                .is_some_and(|online| online.focus == action),
        };
        node.help = match action {
            Access::Button(Button::Apply) if editor.return_to_details() => "Сохранить обложку отдельно и вернуться к прежнему черновику сведений. Отмена сведений не отменит эту обложку.",
            Access::Button(Button::Apply) => "Сохранить только показанную обложку и вернуться к библиотеке. Исходный файл сохраняется.",
            Access::Button(Button::Cancel) if editor.return_to_details() => "Отменить только выбор обложки и вернуться к тому же черновику названия, тегов и отметок.",
            Access::Button(Button::Cancel) => "Закрыть выбор без изменения сохранённой обложки.",
            Access::Button(Button::Hide) => "Предпросмотр скрытия. Сохранённая обложка изменится только после «Применить».",
            Access::Button(Button::Search | Button::Link) => "Открыть поля поиска или ссылки. Запрос выполняется только отдельной командой.",
            Access::Online(Action::Choose) => "Перенести выбранный предпросмотр в черновик обложки. Затем применить его отдельной командой.",
            Access::Online(Action::Cancel) => "Вернуться к прежнему кандидату обложки без сохранения результатов поиска.",
            Access::Online(Action::Field(_)) => "Поле поиска обложки. Ввод не начинает сетевой запрос и не изменяет сохранённую обложку.",
            _ => "Изменения относятся только к выбору обложки. Сведения и музыкальный файл сохраняются.",
        }.into();
        if let (Access::Online(action), Some(online)) = (action, &editor.online) {
            match action {
                Action::Direct | Action::SourcePage => {
                    node.help = format!(
                        "{}. Изменение способа очистит введённую ссылку и её предпросмотр.",
                        if online.from_page == (action == Action::SourcePage) {
                            "Текущий способ ссылки"
                        } else {
                            "Выбрать этот способ ссылки"
                        }
                    );
                }
                Action::Row(index) => {
                    let row = &online.result.as_ref().unwrap().candidates[index];
                    node.help = format!(
                        "{}. {}. Источник изображения: Cover Art Archive, релиз {}. Выбор строки загрузит только предпросмотр.",
                        if online.selected == Some(index) {
                            "Текущий результат"
                        } else {
                            "Результат не выбран"
                        },
                        if row.version {
                            "Другая версия записи"
                        } else if !row.official {
                            "Проверьте неофициальное издание"
                        } else {
                            "Официальное издание"
                        },
                        row.release()
                    );
                }
                _ => {}
            }
        }
        if let Access::Online(Action::Field(index)) = action {
            node.role = Role::Edit;
            node.invoke = false;
            node.value = Some(editor.online.as_ref().unwrap().fields[index].clone());
        }
        result.push((node, Some(Command::MusicCover { action, stamp })));
    }
    if let Some(online) = &editor.online {
        let mut preview = Node::new(
            "library.cover.online.preview",
            if online.image().is_some() {
                "Предпросмотр результата готов. Обложка ещё не применена."
            } else {
                "Предпросмотр результата не выбран."
            },
            Role::Text,
            layout.accessible_cover_online_preview(online),
        );
        preview.help = online
            .origin()
            .unwrap_or("Источник будет показан после получения изображения.")
            .into();
        result.push((preview, None));
        if let Some(rows) = &online.result
            && !online.direct
            && rows.candidates.len() > 4
        {
            result.push((
                Node::new(
                    "library.cover.online.pagination",
                    format!(
                        "Страница {} из {}",
                        online.page + 1,
                        rows.candidates.len().div_ceil(4)
                    ),
                    Role::Text,
                    layout.accessible_cover_online_page(online),
                ),
                None,
            ));
        }
        result.push((
            Node::new(
                "library.cover.online.status",
                layout.cover_online_status(panel, editor, online),
                Role::Text,
                layout.accessible_cover_online_status(),
            ),
            None,
        ));
    } else {
        let [current, draft] = layout.accessible_cover_preview();
        let present = |yes| if yes { "есть" } else { "нет" };
        result.push((
            Node::new(
                "library.cover.current",
                format!(
                    "Сохранённая обложка: {}. Изображение: {}.",
                    editor.current_description(),
                    present(editor.current_image().is_some())
                ),
                Role::Text,
                current,
            ),
            None,
        ));
        let mut preview = Node::new(
            "library.cover.preview",
            format!(
                "Предпросмотр обложки: {}. Изображение: {}. {}.",
                editor.draft_description(),
                present(editor.image().is_some()),
                if editor.dirty {
                    "Есть неприменённый выбор"
                } else {
                    "Выбор не изменён"
                }
            ),
            Role::Text,
            draft,
        );
        preview.help = editor
            .origin()
            .unwrap_or("Локальный выбор без сетевого происхождения.")
            .into();
        result.push((preview, None));
    }
    let mut summary = Node::new(
        "library.cover.summary",
        format!("Обложка композиции: {}", editor.title()),
        Role::Text,
        if editor.online.is_some() {
            layout.accessible_cover_online_summary()
        } else {
            layout.accessible_cover_summary()
        },
    );
    summary.help = format!(
        "Исходный файл: {}. {}",
        editor.source_path().display(),
        if editor.return_to_details() {
            "Черновик сведений сохранён. Обложка применяется отдельно."
        } else {
            "Применение и отмена вернут в библиотеку."
        }
    );
    result.push((summary, None));
    result
}

impl Builder<'_> {
    pub(super) fn covers(&mut self) {
        let Some(panel) = &self.app.music else {
            return;
        };
        for (mut node, command) in nodes(&self.layout, panel) {
            node.focused &= self.app.workspace.focus.is_none();
            self.add(node, command);
        }
        self.status(panel.message.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::{Published, Scene};
    use music::{
        Action as DetailAction,
        covers::accessibility::tests::{fixture, ready},
    };

    fn scene(layout: &canvas::Layout, panel: &music::Panel) -> Scene {
        let mut scene = Scene {
            context: "music".into(),
            nodes: vec![Node::new(
                "pianino.studio",
                "Pianino Studio",
                Role::Pane,
                layout.accessible_client(),
            )],
        };
        scene
            .nodes
            .extend(nodes(layout, panel).into_iter().map(|(node, _)| node));
        assert!(scene.valid());
        scene
    }

    #[test]
    fn cover_scene_has_distinct_current_candidate_and_owned_online_value_visit() {
        let mut f = fixture();
        f.panel.detail_action(DetailAction::CoverDetails).unwrap();
        ready(&mut f.panel);
        let layout = canvas::Layout::new(880, 520, 96);
        let first = scene(&layout, &f.panel);
        assert!(first.node("library.cover.current").is_some());
        assert!(first.node("library.cover.preview").is_some());
        assert!(!first.node("library.cover.apply").unwrap().enabled);
        assert!(
            first
                .nodes
                .iter()
                .all(|node| !node.id.starts_with("library.details."))
        );
        let mut published = Published::default();
        published.publish(first);
        let apply = published.ticket("library.cover.apply").unwrap();
        covers::accessibility::tests::show_search(&mut f.panel);
        published.publish(scene(&layout, &f.panel));
        assert!(published.resolve(&apply).is_none());
        let value = published.ticket("library.cover.online.field.0").unwrap();
        covers::accessibility::tests::search_value(&mut f.panel, "New text");
        published.publish(scene(&layout, &f.panel));
        assert_eq!(
            published.ticket("library.cover.online.field.0").unwrap(),
            value
        );
    }

    #[test]
    fn cover_controls_and_two_previews_share_paint_geometry_at_supported_scales() {
        let mut f = fixture();
        f.panel.detail_action(DetailAction::CoverDetails).unwrap();
        ready(&mut f.panel);
        for (width, height) in [
            (880, 520),
            (1024, 768),
            (1366, 768),
            (1920, 1080),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 168, 192] {
                let layout = canvas::Layout::new(width, height, dpi);
                let client = layout.accessible_client();
                for (button, bounds, _) in layout.accessible_cover_controls() {
                    assert!(bounds.width > 0. && bounds.height > 0.);
                    assert!(
                        bounds.x >= 0.
                            && bounds.y >= 0.
                            && bounds.x + bounds.width <= client.width + 1.
                            && bounds.y + bounds.height <= client.height + 1.
                    );
                    assert_eq!(
                        layout.cover_hit(
                            (bounds.x + bounds.width / 2.) as i32,
                            (bounds.y + bounds.height / 2.) as i32
                        ),
                        Some(button)
                    );
                }
                let [current, candidate] = layout.accessible_cover_preview();
                assert!(current.x + current.width < candidate.x);
                let _ = scene(&layout, &f.panel);
            }
        }
    }
}
