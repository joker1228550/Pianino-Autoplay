//! L08 duplicate groups: only commands from this report and current page.
use super::*;
use music::audit::Access;

fn id(action: Access) -> String {
    match action {
        Access::Back => "library.audit.back".into(),
        Access::Previous => "library.audit.previous".into(),
        Access::Next => "library.audit.next".into(),
        Access::Group(index) => format!("library.audit.group.{}", index + 1),
    }
}

fn nodes(layout: &canvas::Layout, panel: &music::Panel) -> Vec<(Node, Option<Command>)> {
    let Some(stamp) = music::audit::stamp(panel) else {
        return Vec::new();
    };
    let a = panel.audit.as_ref().unwrap();
    let mut nodes = Vec::new();
    for (action, bounds, name) in layout.accessible_audit(a) {
        let mut node = Node::button(id(action), name, bounds);
        node.identity.clone_from(&stamp);
        node.focused = a.focus == action;
        node.help = match action {
            Access::Back if a.group().is_some() => "Вернуться к прежней странице и выбранной группе этого отчёта.",
            Access::Back => "Вернуться к прежнему выбору и фильтру библиотеки. Сравнение не меняет файлы и записи.",
            Access::Previous | Access::Next => "Показать другую страницу текущего отчёта.",
            Access::Group(_) => "Открыть сохранённый состав группы и признаки совпадения. Просмотр не меняет и не запускает композиции.",
        }.into();
        nodes.push((
            node,
            Some(Command::MusicAudit {
                action,
                stamp: stamp.clone(),
            }),
        ));
    }
    let (title, help) = if let Some((index, group)) = a.group() {
        (
            format!("Группа {} · {} записей", index + 1, group.members.len()),
            format!(
                "{} Состав на момент проверки. Только просмотр.",
                group.criteria()
            ),
        )
    } else if let Some(r) = &a.report {
        (format!("Проверено {} · Групп {} · В группах {} · Пропущено {}", r.checked, r.groups, r.members, r.skipped),
            "Сравнение всей библиотеки независимо от фильтра. Откройте найденную группу для просмотра состава.".into())
    } else if a.error.is_empty() {
        (
            "Сравниваем все партии в библиотеке…".into(),
            "Можно отменить сравнение и вернуться к списку.".into(),
        )
    } else {
        (
            a.error.clone(),
            "Сравнение прервано. Библиотека сохранена.".into(),
        )
    };
    let mut status = Node::new(
        "library.audit.status",
        title,
        Role::Text,
        layout.accessible_audit_summary(),
    );
    status.identity.clone_from(&stamp);
    status.help = help;
    nodes.push((status, None));
    for (slot, index) in (a.offset..a.count())
        .take(layout.audit_count(a))
        .enumerate()
    {
        if a.is_group_row(index) {
            continue;
        }
        let identity = if let Some((_, group)) = a.group() {
            format!("library.audit.member.{}", group.members[index].id)
        } else {
            format!("library.audit.row.{index}")
        };
        let mut node = Node::new(
            identity,
            a.row_title(index).unwrap_or_default(),
            Role::Text,
            layout.accessible_audit_row(a, slot),
        );
        node.identity.clone_from(&stamp);
        if let Some(path) = a.row_path(index) {
            node.help = format!(
                "Файл: {}. Сведения на момент проверки.",
                path.to_string_lossy()
            );
        }
        nodes.push((node, None));
    }
    nodes
}

impl Builder<'_> {
    pub(super) fn audit(&mut self) {
        let Some(panel) = &self.app.music else { return };
        for (mut node, command) in nodes(&self.layout, panel) {
            node.focused &= self.app.workspace.focus.is_none();
            self.add(node, command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::{Published, Scene};
    use music::{audit::tests::report, details::tests::Fixture};

    fn scene(layout: &canvas::Layout, panel: &music::Panel) -> Scene {
        let mut scene = Scene {
            context: "duplicates".into(),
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
    fn duplicate_group_provider_does_not_retarget_after_page_or_report_replacement() {
        let mut f = Fixture::new();
        let layout = canvas::Layout::new(880, 520, 96);
        f.panel.audit = Some(music::Audit::ready(report(10)));
        let mut published = Published::default();
        published.publish(scene(&layout, &f.panel));
        let group = published.ticket("library.audit.group.1").unwrap();
        assert!(published.resolve(&group).unwrap().enabled);
        f.panel.audit.as_mut().unwrap().offset = 6;
        published.publish(scene(&layout, &f.panel));
        assert!(published.resolve(&group).is_none());
        let next = published.ticket("library.audit.group.7").unwrap();
        f.panel.audit = Some(music::Audit::ready(report(10)));
        f.panel.audit.as_mut().unwrap().offset = 6;
        published.publish(scene(&layout, &f.panel));
        assert!(published.resolve(&next).is_none());
        assert!(published.scene().node("library.action.remove").is_none());
    }

    #[test]
    fn duplicate_group_buttons_use_painted_hit_geometry_at_all_supported_sizes() {
        for (width, height) in [(880, 520), (1024, 768), (1920, 1080)] {
            for dpi in [96, 120, 144, 192] {
                let layout = canvas::Layout::new(width, height, dpi);
                let a = music::Audit::ready(report(12));
                let client = layout.accessible_client();
                for (action, bounds, _) in layout.accessible_audit(&a) {
                    assert!(bounds.width > 0. && bounds.height > 0.);
                    assert!(bounds.x >= client.x && bounds.y >= client.y);
                    assert!(bounds.x + bounds.width <= client.x + client.width + 1.);
                    assert!(bounds.y + bounds.height <= client.y + client.height + 1.);
                    assert_eq!(
                        layout.audit_hit(
                            &a,
                            (bounds.x + bounds.width / 2.) as i32,
                            (bounds.y + bounds.height / 2.) as i32
                        ),
                        Some(action)
                    );
                }
            }
        }
    }
}
