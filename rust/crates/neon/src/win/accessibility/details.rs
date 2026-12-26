//! L04 exposes its owned draft, not the library controls hidden beneath it.
use super::*;
use music::Action::*;

pub(super) fn id(action: music::Action) -> &'static str {
    match action {
        Back => "library.details.back",
        SaveDetails => "library.details.save",
        CoverDetails => "library.details.cover",
        TagAdd => "library.details.add-tags",
        TagRemove => "library.details.remove-tags",
        TagReplace => "library.details.replace-tags",
        Number => "library.details.title",
        Verified => "library.details.verified",
        Name => "library.details.value",
        _ => unreachable!("visible L04 control"),
    }
}

fn nodes(layout: &canvas::Layout, panel: &music::Panel) -> Vec<(Node, Option<Command>)> {
    let Some(card) = &panel.card else {
        return Vec::new();
    };
    let mut nodes = Vec::new();
    for (action, bounds, label) in layout.accessible_details(card) {
        let stamp = panel.detail_stamp(action).unwrap();
        let mut node = Node::button(id(action), label, bounds);
        node.identity.clone_from(&stamp);
        node.enabled = panel.detail_enabled(action);
        node.focused = panel.focus == action;
        node.help = match action {
            SaveDetails => "Сохранить названия, теги и отметки всех выбранных записей одним действием. Имена исходных файлов и состав подборок сохраняются.",
            CoverDetails => "Открыть выбор обложки и вернуться к этому черновику. Обложка применяется отдельно; отмена сведений отменяет только названия, теги и отметки.",
            Back if card.editing.is_some() => "Отменить ввод этого поля и вернуться к прежнему черновику. Библиотека не изменится.",
            Back => "Вернуться к прежнему списку, фильтрам и выбору. Все несохранённые сведения будут отменены.",
            Verified => "Пользовательская отметка в черновике. Она сохранится только по кнопке «Сохранить сведения» и не подтверждает игровую проверку.",
            Name => "Редактируемое поле черновика. Ввод не изменяет библиотеку или исходные файлы.",
            _ if card.editing.is_some() => "Применить поле к черновику. Для записи в библиотеку затем нажмите «Сохранить сведения».",
            TagAdd => "Добавить теги к выделенным записям в черновике, сохраняя остальные. До 16 тегов, до 32 символов каждый.",
            TagRemove => "Убрать только перечисленные теги из выделенных записей в черновике.",
            TagReplace => "Явно заменить все теги в черновике. Пустое значение убирает теги; остальные сведения сохраняются.",
            Number => "Изменить название в библиотеке. Для группы номера следуют текущему порядку выбранных записей. Имена файлов сохраняются.",
            _ => "",
        }.into();
        if action == Name {
            node.name = match card.editing {
                Some(Number) if card.ids.len() == 1 => "Название композиции",
                Some(Number) => "Основа нумерованных названий",
                Some(TagRemove) => "Теги для удаления",
                Some(TagReplace) => "Новый набор тегов",
                _ => "Теги для добавления",
            }
            .into();
            node.role = Role::Edit;
            node.invoke = false;
            node.value = panel.name.clone();
        } else if action == Verified {
            node.name = "Проверено пользователем".into();
            node.role = Role::CheckBox;
            node.invoke = false;
            node.toggle = Some(card.all_checked);
        }
        nodes.push((node, Some(Command::MusicDetails { action, stamp })));
    }
    let first = card.draft.title(card.ids[0]).unwrap_or_default();
    let last = card
        .draft
        .title(*card.ids.last().unwrap())
        .unwrap_or_default();
    let mut summary = Node::new(
        "library.details.summary",
        format!(
            "Выбрано: {}. Проверено пользователем: {}. {}. Первая запись: {}. Последняя запись: {}.",
            card.ids.len(),
            card.checked_count,
            if card.draft.dirty() {
                "Есть несохранённые сведения"
            } else {
                "Сведения не изменены"
            },
            first,
            last
        ),
        Role::Text,
        layout.accessible_detail_summary(),
    );
    summary.help = format!(
        "Выбранные записи: {:?}. Общие теги: {}. Имя исходного файла: {}",
        card.ids,
        if card.common_tags.is_empty() {
            "нет".into()
        } else {
            card.common_tags.join(", ")
        },
        if card.ids.len() == 1 {
            card.source_path.to_string_lossy().into_owned()
        } else {
            "несколько файлов, сохраняются".into()
        }
    );
    nodes.push((summary, None));
    nodes
}

impl Builder<'_> {
    pub(super) fn details(&mut self) {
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
    use crate::win::music::details::tests::Fixture;

    fn scene(layout: &canvas::Layout, panel: &music::Panel) -> Scene {
        let mut scene = Scene {
            context: "metadata".into(),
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
    fn details_scene_exposes_draft_and_keeps_value_provider_only_for_its_edit_visit() {
        let mut fixture = Fixture::new();
        let layout = canvas::Layout::new(880, 520, 96);
        fixture.panel.open_card().unwrap();
        let initial = scene(&layout, &fixture.panel);
        assert!(!initial.node(id(SaveDetails)).unwrap().enabled);
        let checked = initial.node(id(Verified)).unwrap();
        assert_eq!(checked.toggle, Some(false));
        assert!(!checked.invoke);
        assert!(initial.node("library.action.remove").is_none());
        assert!(
            initial
                .node("library.details.summary")
                .unwrap()
                .help
                .contains("Выбранные записи: [1, 2]")
        );
        let mut published = Published::default();
        published.publish(initial);
        fixture.panel.detail_action(TagAdd).unwrap();
        published.publish(scene(&layout, &fixture.panel));
        let value = published.ticket(id(Name)).unwrap();
        let apply = published.ticket(id(TagAdd)).unwrap();
        assert_eq!(published.resolve(&value).unwrap().role, Role::Edit);
        assert!(published.resolve(&value).unwrap().focused);
        fixture.panel.name = Some("Practice".into());
        published.publish(scene(&layout, &fixture.panel));
        assert_eq!(published.ticket(id(Name)).unwrap(), value);
        assert!(published.resolve(&apply).is_none());
        fixture.panel.detail_action(TagAdd).unwrap();
        published.publish(scene(&layout, &fixture.panel));
        assert!(published.resolve(&value).is_none());
        let save = published.ticket(id(SaveDetails)).unwrap();
        assert!(published.resolve(&save).unwrap().enabled);
        fixture.panel.detail_action(Back).unwrap();
        fixture.panel.open_card().unwrap();
        published.publish(scene(&layout, &fixture.panel));
        assert!(published.resolve(&save).is_none());
    }

    #[test]
    fn details_shared_hit_geometry_stays_inside_client_at_supported_scales() {
        let mut fixture = Fixture::new();
        fixture.panel.open_card().unwrap();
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
                for editing in [false, true] {
                    if editing {
                        fixture.panel.detail_action(TagAdd).unwrap();
                    }
                    let card = fixture.panel.card.as_ref().unwrap();
                    let controls = layout.accessible_details(card);
                    for (index, (action, rect, _)) in controls.iter().enumerate() {
                        assert!(rect.width > 0. && rect.height > 0.);
                        assert!(rect.x >= client.x && rect.y >= client.y);
                        assert!(rect.x + rect.width <= client.x + client.width + 1.);
                        assert!(rect.y + rect.height <= client.y + client.height + 1.);
                        assert_eq!(
                            layout.detail_hit(
                                card,
                                (rect.x + rect.width / 2.) as i32,
                                (rect.y + rect.height / 2.) as i32
                            ),
                            Some(*action)
                        );
                        for (_, other, _) in controls.iter().skip(index + 1) {
                            assert!(
                                rect.x + rect.width <= other.x
                                    || other.x + other.width <= rect.x
                                    || rect.y + rect.height <= other.y
                                    || other.y + other.height <= rect.y
                            );
                        }
                    }
                    let _ = scene(&layout, &fixture.panel);
                    if editing {
                        fixture.panel.detail_action(Back).unwrap();
                    }
                }
            }
        }
    }
}
