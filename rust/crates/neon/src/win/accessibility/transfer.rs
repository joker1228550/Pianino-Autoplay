//! L08 commands share the painted geometry and the transfer's live owner.
use super::*;
use music::{Command as TransferAction, Stage};

fn id(action: TransferAction) -> &'static str {
    use TransferAction::*;
    match action {
        Shown => "library.transfer.shown",
        Full => "library.transfer.full",
        Import => "library.transfer.import",
        Last => "library.transfer.last",
        Leave => "library.transfer.leave",
        Prev => "library.transfer.previous",
        Next => "library.transfer.next",
        Apply => "library.transfer.apply",
        Retry => "library.transfer.retry",
    }
}

fn nodes(layout: &canvas::Layout, panel: &music::Panel) -> Vec<(Node, Option<Command>)> {
    let Some(stamp) = music::transfer::stamp(panel) else {
        return Vec::new();
    };
    let t = panel.transfer.as_ref().unwrap();
    let actions = layout.transfer_actions(t);
    let mut nodes = Vec::new();
    for (action, bounds, name) in layout.accessible_transfer(t) {
        let mut node = Node::button(id(action), name, bounds);
        node.identity.clone_from(&stamp);
        node.enabled = actions.contains(&action);
        node.focused = t.focus == action;
        node.help = match action {
            TransferAction::Shown => "Выбрать ZIP для всех записей текущего фильтра, на всех страницах. Сначала появится проверенный состав.",
            TransferAction::Full => "Выбрать ZIP для всей библиотеки и всех подборок. Текущий фильтр не уменьшает полную копию.",
            TransferAction::Import => "Выбрать локальный ZIP и проверить состав. Импорт начнётся только после отдельного подтверждения плана.",
            TransferAction::Leave if t.busy() => "Запросить отмену и дождаться фактического результата. Сохранённые записи останутся в отчёте; операция не запускается повторно.",
            TransferAction::Leave if t.stage == Stage::Preview => "Отменить проверенный план. Библиотека и исходные файлы не изменятся.",
            TransferAction::Leave => "Вернуться к прежнему списку библиотеки, фильтрам и выбору.",
            TransferAction::Apply if t.stage == Stage::Report => "Сохранить фактический отчёт в новый локальный текстовый файл. Существующий файл не заменяется.",
            TransferAction::Apply => "Выполнить именно показанный план. Изменившийся архив или библиотека требуют новой проверки.",
            TransferAction::Last => "Показать фактический результат последнего импорта, включая сохранённую и незавершённую часть.",
            TransferAction::Retry => "Повторить только незавершённую часть. Уже сохранённые музыкальные файлы и местные правки не заменяются.",
            TransferAction::Prev | TransferAction::Next => "Показать другую страницу состава или отчёта.",
        }.into();
        nodes.push((
            node,
            Some(Command::MusicTransfer {
                action,
                stamp: stamp.clone(),
            }),
        ));
    }
    let state = if t.cancelling {
        "Ожидаем безопасной остановки"
    } else {
        match t.stage {
            Stage::Idle => "Выберите импорт, экспорт показанных или полную копию",
            Stage::Checking => "Проверяем состав. Изменения ещё не сохранены",
            Stage::Preview => "Проверенный план. Требуется отдельное подтверждение",
            Stage::Applying => "Сохраняем изменения. Можно запросить отмену",
            Stage::Done if t.summary.as_ref().is_some_and(|s| s.incomplete()) => {
                "Импорт завершён частично"
            }
            Stage::Done => "Операция завершена. Показан фактический результат",
            Stage::Error => "Операция прервана",
            Stage::Cancelled => "Операция отменена до сохранения изменений",
            Stage::Report => "Фактический отчёт импорта",
        }
    };
    let detail = t.summary.as_ref().map_or_else(
        || t.message.clone(),
        |s| {
            format!(
                "{}. {}. {}",
                s.heading(),
                s.details(),
                if s.cancelled {
                    "Получен запрос отмены. Сохранённые данные перечислены в этом отчёте"
                } else {
                    ""
                }
            )
        },
    );
    let mut status = Node::new(
        "library.transfer.status",
        state,
        Role::Text,
        layout.accessible_transfer_summary(),
    );
    status.identity.clone_from(&stamp);
    status.help = detail;
    nodes.push((status, None));
    if let Some(summary) = &t.summary {
        for (row, index) in (t.offset..summary.rows.len())
            .take(layout.transfer_count())
            .enumerate()
        {
            let mut node = Node::new(
                format!("library.transfer.row.{index}"),
                summary.display_row(index).as_ref(),
                Role::Text,
                layout.accessible_transfer_row(row),
            );
            node.identity.clone_from(&stamp);
            nodes.push((node, None));
        }
    }
    nodes
}

impl Builder<'_> {
    pub(super) fn transfer(&mut self) {
        let Some(panel) = &self.app.music else { return };
        for (mut node, command) in nodes(&self.layout, panel) {
            node.focused &= self.app.workspace.focus.is_none();
            if node.id == "library.transfer.leave"
                && data::child_context(self.app) == Some("music")
                && panel
                    .transfer
                    .as_ref()
                    .is_some_and(|t| !t.busy() && t.stage != Stage::Preview)
            {
                node.help = "Вернуться в «Данные и место на диске» к прежней области и поиску. Перед очисткой потребуется новый расчёт.".into();
            }
            self.add(node, command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::{Published, Scene};
    use crate::win::music::details::tests::Fixture;

    fn scene(layout: &canvas::Layout, panel: &music::Panel) -> Scene {
        let mut scene = Scene {
            context: "transfer".into(),
            nodes: vec![Node::new(
                "pianino.studio",
                "Pianino Studio",
                Role::Pane,
                layout.accessible_client(),
            )],
        };
        scene
            .nodes
            .extend(nodes(layout, panel).into_iter().map(|(n, _)| n));
        assert!(scene.valid());
        scene
    }

    #[test]
    fn transfer_provider_cannot_retarget_preview_apply_to_report_or_new_visit() {
        let mut f = Fixture::new();
        let layout = canvas::Layout::new(880, 520, 96);
        let mut t = music::Transfer::new(false);
        t.stage = Stage::Preview;
        t.summary = Some(crate::bundle::Summary::default());
        f.panel.transfer = Some(t);
        let mut published = Published::default();
        published.publish(scene(&layout, &f.panel));
        let preview_apply = published.ticket(id(TransferAction::Apply)).unwrap();
        assert!(published.resolve(&preview_apply).unwrap().enabled);
        f.panel.transfer.as_mut().unwrap().stage = Stage::Report;
        published.publish(scene(&layout, &f.panel));
        assert!(published.resolve(&preview_apply).is_none());
        let report = published.ticket(id(TransferAction::Apply)).unwrap();
        f.panel.transfer = Some(music::Transfer::new(false));
        published.publish(scene(&layout, &f.panel));
        assert!(published.resolve(&report).is_none());
        assert!(published.scene().node("library.action.remove").is_none());
    }

    #[test]
    fn transfer_controls_match_hit_geometry_at_supported_window_sizes() {
        for (width, height) in [(880, 520), (1024, 768), (1920, 1080)] {
            for dpi in [96, 120, 144, 192] {
                let layout = canvas::Layout::new(width, height, dpi);
                let mut t = music::Transfer::new(true);
                t.stage = Stage::Preview;
                let mut summary = crate::bundle::Summary::default();
                summary.rows.resize(30, "row".into());
                t.summary = Some(summary);
                let client = layout.accessible_client();
                for (action, bounds, _) in layout.accessible_transfer(&t) {
                    assert!(bounds.width > 0. && bounds.height > 0.);
                    assert!(bounds.x >= client.x && bounds.y >= client.y);
                    assert!(bounds.x + bounds.width <= client.x + client.width + 1.);
                    assert!(bounds.y + bounds.height <= client.y + client.height + 1.);
                    if layout.transfer_actions(&t).contains(&action) {
                        assert_eq!(
                            layout.transfer_hit(
                                &t,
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
}
