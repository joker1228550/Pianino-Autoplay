//! Ordinary accessible controls for the visible preserved-data pane. Its
//! existing dispatcher owns all preparation, cancellation and confirmed writes.
use super::*;
use crate::win::music::legacy::{Action, Pane, Phase, Tab};

fn control(
    layout: &canvas::Layout,
    pane: &Pane,
    action: Action,
    bounds: Bounds,
    label: String,
) -> (Node, Option<Command>) {
    let request = pane.access(action).expect("visible preserved-data control");
    let mut node = Node::button(request.id(), label, bounds);
    node.identity = format!("{request:?}");
    node.enabled = layout.legacy_enabled(pane, action);
    node.focused = pane.focus == action;
    node.help = match action {
        Action::Trash => "Сохранённые удалённые записи. Выбор вкладки не восстанавливает данные.",
        Action::Queue => "Сохранённая очередь отдельно от текущей. Выбор вкладки не заменяет очередь.",
        Action::Refresh => "Заново прочитать сохранённые данные. Прежние строки и подтверждения больше не действуют.",
        Action::Back if pane.phase == Phase::Confirm => "Отменить показанный план. Библиотека, текущая очередь и сохранённый архив не изменятся.",
        Action::Back if pane.busy() => "Отменить чтение или подготовку и вернуться к музыке без записи изменений.",
        Action::Back => "Вернуться к тому же списку «Моя музыка». Открытая композиция и её позиция сохраняются.",
        Action::Prev | Action::Next => "Перейти к другой странице сохранённых записей. Это не переключение музыкальной композиции.",
        Action::Mode if pane.tab == Tab::Trash => "Отметить все доступные записи или снять все отметки. Текущая строка и отметки для восстановления независимы.",
        Action::Mode => "При подготовке переноса включать только доступные записи. Пропуски будут показаны до подтверждения; исходный архив сохранится.",
        Action::Apply if pane.phase == Phase::Confirm && pane.tab == Tab::Trash => "Выполнить именно показанный план восстановления. Существующая очередь и открытая композиция сохранятся.",
        Action::Apply if pane.phase == Phase::Confirm => "Заменить текущую очередь именно показанным планом. Позиция новой очереди будет сброшена; воспроизведение не начнётся.",
        Action::Apply if pane.tab == Tab::Trash => "Проверить отмеченные записи и показать план. До отдельного подтверждения изменений нет.",
        Action::Apply => "Проверить сохранённую очередь и показать план замены текущей. До отдельного подтверждения изменений нет.",
        Action::Row(_) | Action::Mark(_) => "",
    }.into();
    if matches!(action, Action::Trash | Action::Queue) {
        node.parent = "library.preserved.tabs".into();
        node.role = Role::ListItem;
        node.selected = pane.view().selected(action);
    } else if action == Action::Mode && pane.tab == Tab::Queue {
        node.role = Role::CheckBox;
        node.invoke = false;
        node.toggle = Some(pane.available_only);
    }
    (node, Some(Command::Preserved(request)))
}

fn nodes(layout: &canvas::Layout, pane: &Pane) -> Vec<(Node, Option<Command>)> {
    let mut out = Vec::new();
    let mut tabs = Node::new(
        "library.preserved.tabs",
        "Сохранённые данные",
        Role::List,
        layout.accessible_legacy_tabs(),
    );
    tabs.identity = format!("{:?}", pane.scope());
    tabs.selection_required = true;
    out.push((tabs, None));
    let controls = layout.accessible_legacy_controls(pane);
    for (action, bounds, label) in controls.iter().take(3) {
        out.push(control(layout, pane, *action, *bounds, label.clone()));
    }
    let mut list = Node::new(
        "library.preserved.list",
        match pane.tab {
            Tab::Trash => "Сохранённая корзина",
            Tab::Queue => "Сохранённый состав очереди",
        },
        Role::List,
        layout.accessible_legacy_list(),
    );
    list.identity = format!("{:?}:{:?}", pane.scope(), pane.tab);
    list.selection_required = !pane.rows.is_empty();
    list.help = format!(
        "Записей: {}. Отмечено для восстановления: {}. Текущая строка выбирается отдельно от отметок.",
        pane.rows.len(),
        pane.rows.iter().filter(|row| row.marked).count()
    );
    out.push((list, None));
    let first = layout.legacy_first(pane);
    for (index, row) in pane
        .rows
        .iter()
        .enumerate()
        .skip(first)
        .take(layout.legacy_count())
    {
        let request = pane
            .access(Action::Row(index))
            .expect("visible preserved row");
        let title = if row.title.is_empty() {
            "Без названия"
        } else {
            &row.title
        };
        let mut node = Node::button(
            request.id(),
            title,
            layout.accessible_legacy_row(pane, index, false),
        );
        node.identity = format!("{request:?}");
        node.parent = "library.preserved.list".into();
        node.role = Role::ListItem;
        node.selected = Some(index == pane.current);
        node.enabled = layout.legacy_enabled(pane, Action::Row(index));
        node.focused = pane.focus == Action::Row(index);
        node.tab_stop = index == pane.current;
        node.help = format!(
            "Запись {} из {}. ID {}. {}. {}. {} Выбор строки не запускает музыку и не отмечает запись для восстановления.",
            index + 1,
            pane.rows.len(),
            row.id,
            row.status,
            row.detail,
            if row.eligible {
                "Доступна для подготовки."
            } else {
                "Недоступна для подготовки; причина указана в состоянии."
            }
        );
        out.push((node, Some(Command::Preserved(request))));
        if pane.tab == Tab::Trash {
            let request = pane
                .access(Action::Mark(index))
                .expect("visible preserved mark");
            let mut node = Node::button(
                request.id(),
                format!("Отметить для восстановления: {title}"),
                layout.accessible_legacy_row(pane, index, true),
            );
            node.identity = format!("{request:?}");
            node.parent = "library.preserved.list".into();
            node.role = Role::CheckBox;
            node.invoke = false;
            node.toggle = Some(row.marked);
            node.enabled = layout.legacy_enabled(pane, Action::Mark(index));
            node.focused = pane.focus == Action::Mark(index);
            node.tab_stop = false;
            node.help = format!(
                "ID {}. {}. Отметка не записывает изменения; потребуется подготовить и подтвердить план.",
                row.id, row.status
            );
            out.push((node, Some(Command::Preserved(request))));
        }
    }
    for (action, bounds, label) in controls.into_iter().skip(3) {
        out.push(control(layout, pane, action, bounds, label));
    }
    for (id, bounds, text) in layout.accessible_legacy_text(pane) {
        if !text.is_empty() {
            out.push((
                Node::new(format!("library.preserved.{id}"), text, Role::Text, bounds),
                None,
            ));
        }
    }
    out
}

impl Builder<'_> {
    pub(super) fn preserved(&mut self) {
        let Some(pane) = self
            .app
            .music
            .as_ref()
            .and_then(|panel| panel.legacy.as_ref())
        else {
            return;
        };
        for (mut node, command) in nodes(&self.layout, pane) {
            node.focused &= self.app.workspace.focus.is_none();
            self.add(node, command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::{Published, Scene};
    use crate::win::music::legacy::Row;

    fn pane(tab: Tab) -> Pane {
        let mut pane = Pane::fixture(tab, Phase::Ready);
        pane.rows = (0..7)
            .map(|index| Row {
                // Same GUID in the same segment is still two different positions.
                id: if index < 2 {
                    "b".repeat(32)
                } else {
                    format!("{index:032x}")
                },
                title: "Одинаковое название".into(),
                status: if index == 2 {
                    "Нет файла"
                } else {
                    "В библиотеке"
                }
                .into(),
                detail: "Далее".into(),
                eligible: index != 2,
                marked: index == 0,
                native_id: if index == 2 { 0 } else { 43 },
                state: if index == 2 { 5 } else { 2 },
                segment: 1,
            })
            .collect();
        pane.current = 1;
        pane.focus = Action::Row(1);
        pane.summary = "Сохранённые записи: 7. Текущая очередь: 1.".into();
        pane.can_apply = true;
        pane
    }
    fn snapshot(layout: &canvas::Layout, pane: &Pane) -> Scene {
        let mut scene = Scene {
            context: format!("preserved:{:?}", pane.scope()),
            nodes: vec![Node::new(
                "pianino.studio",
                "Pianino Studio",
                Role::Pane,
                layout.accessible_client(),
            )],
        };
        scene
            .nodes
            .extend(nodes(layout, pane).into_iter().map(|(node, _)| node));
        assert!(scene.valid());
        scene
    }

    #[test]
    fn preserved_tree_exposes_current_row_marks_and_duplicate_ids_independently() {
        let layout = canvas::Layout::new(880, 520, 96);
        let pane = pane(Tab::Trash);
        let scene = snapshot(&layout, &pane);
        let first = pane.access(Action::Row(0)).unwrap().id();
        let selected = pane.access(Action::Row(1)).unwrap().id();
        let checked = pane.access(Action::Mark(0)).unwrap().id();
        assert_ne!(first, selected);
        assert_eq!(scene.node(&first).unwrap().selected, Some(false));
        assert_eq!(scene.node(&selected).unwrap().selected, Some(true));
        assert!(scene.node(&selected).unwrap().focused);
        assert_eq!(scene.node(&checked).unwrap().toggle, Some(true));
        assert!(!scene.node(&checked).unwrap().invoke);
        assert_eq!(scene.node(&selected).unwrap().toggle, None);
        let unavailable = pane.access(Action::Mark(2)).unwrap().id();
        assert!(!scene.node(&unavailable).unwrap().enabled);
        assert!(
            scene
                .node(&pane.access(Action::Row(2)).unwrap().id())
                .unwrap()
                .enabled
        );
        assert!(
            scene
                .node(&pane.access(Action::Row(4)).unwrap().id())
                .is_none()
        );
        let list = scene.node("library.preserved.list").unwrap();
        assert_eq!(list.role, Role::List);
        assert!(list.selection_required && !list.multiple);
        assert!(list.scroll.is_none()); // Existing page buttons own paging.
        let mut published = Published::default();
        assert!(published.publish(scene));
        let list_ticket = published.ticket("library.preserved.list").unwrap();
        assert_eq!(
            published.selected_children(&list_ticket).unwrap(),
            vec![published.ticket(&selected).unwrap()]
        );
        let tabs_ticket = published.ticket("library.preserved.tabs").unwrap();
        assert_eq!(
            published.selected_children(&tabs_ticket).unwrap(),
            vec![published.ticket("library.preserved.trash").unwrap()]
        );
    }

    #[test]
    fn preserved_publication_retires_prepare_confirm_hidden_and_reopened_targets() {
        let layout = canvas::Layout::new(880, 520, 96);
        let mut pane = pane(Tab::Trash);
        let mut published = Published::default();
        assert!(published.publish(snapshot(&layout, &pane)));
        let prepare = published
            .ticket("library.preserved.prepare-restore")
            .unwrap();
        let row_id = pane.access(Action::Row(1)).unwrap().id();
        let row = published.ticket(&row_id).unwrap();
        pane.phase = Phase::Confirm;
        pane.message =
            "Восстановить выбранные записи: 1?\nОткрытый проект и очередь сохранятся.".into();
        let confirm_scene = snapshot(&layout, &pane);
        assert!(published.publish(confirm_scene.clone()));
        assert!(published.resolve(&prepare).is_none());
        let confirm = published
            .ticket("library.preserved.confirm-restore")
            .unwrap();
        assert!(published.resolve(&confirm).unwrap().enabled);
        assert!(published.resolve(&row).is_none());
        let enabled = confirm_scene
            .nodes
            .iter()
            .filter(|node| node.enabled && (node.invoke || node.toggle.is_some()))
            .map(|node| node.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            enabled,
            [
                "library.preserved.back",
                "library.preserved.confirm-restore"
            ]
        );
        pane.phase = Phase::Ready;
        assert!(published.publish(snapshot(&layout, &pane)));
        assert!(published.resolve(&confirm).is_none());
        let row = published.ticket(&row_id).unwrap();
        pane.current = 5;
        pane.focus = Action::Row(5);
        assert!(published.publish(snapshot(&layout, &pane)));
        assert!(published.resolve(&row).is_none());
        let back = published.ticket("library.preserved.back").unwrap();
        let reopened = self::pane(Tab::Trash);
        assert!(published.publish(snapshot(&layout, &reopened)));
        assert!(published.resolve(&back).is_none());
    }

    #[test]
    fn preserved_busy_tree_is_readable_and_never_offers_a_hidden_writer_action() {
        let layout = canvas::Layout::new(1366, 768, 120);
        let mut pane = pane(Tab::Queue);
        pane.available_only = true;
        pane.message =
            "Заменить текущую очередь (1): записей 2, пропусков 1?\nПозиция 0; запуск вручную."
                .into();
        for phase in [
            Phase::Loading,
            Phase::Planning,
            Phase::Writing,
            Phase::Confirm,
        ] {
            pane.phase = phase;
            let scene = snapshot(&layout, &pane);
            let filter = scene.node("library.preserved.available-only").unwrap();
            assert_eq!(filter.role, Role::CheckBox);
            assert_eq!(filter.toggle, Some(true));
            assert!(!filter.enabled && !filter.invoke);
            assert!(scene.nodes.iter().all(|node| !node.id.contains(".mark.")));
            assert_eq!(
                scene.node("library.preserved.notice").unwrap().name,
                pane.message
            );
            let enabled = scene
                .nodes
                .iter()
                .filter(|node| node.enabled && (node.invoke || node.toggle.is_some()))
                .map(|node| node.id.as_str())
                .collect::<Vec<_>>();
            assert_eq!(
                enabled,
                match phase {
                    Phase::Loading | Phase::Planning => vec!["library.preserved.back"],
                    Phase::Writing => vec![],
                    Phase::Confirm =>
                        vec!["library.preserved.back", "library.preserved.confirm-queue"],
                    Phase::Ready => unreachable!(),
                }
            );
        }
    }
}
