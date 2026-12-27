//! The catalog exposes its actual paint/hit controls to UI Automation.
use super::*;
use crate::win::catalog::{Hit, Panel};

#[cfg(test)]
#[path = "catalog_restore_tests.rs"]
mod restore_tests;

fn label(panel: &Panel, hit: Hit) -> String {
    match hit {
        Hit::Tab(0) => "Источники".into(),
        Hit::Tab(1) => "Поиск композиций".into(),
        Hit::Tab(2) => "Последние запросы".into(),
        Hit::Tab(_) => "Очередь загрузки".into(),
        Hit::Search => "Поиск в каталоге".into(),
        Hit::Format => panel.format.label().into(),
        Hit::Source => panel.query.source.source().name.into(),
        Hit::Sort => ["Новые", "Популярные", "Больше нот", "Старые", "Длинные"]
            [usize::from(panel.query.sort - 1)]
        .into(),
        Hit::Period => {
            ["Сегодня", "Неделя", "Месяц", "Всё время"][usize::from(panel.query.period - 1)].into()
        }
        Hit::Filter => ["Избранные сайта", "С аккаунтом", "Все композиции"]
            [usize::from(panel.query.filter - 1)]
        .into(),
        Hit::Go if panel.tab == 2 => "Восстановить и найти".into(),
        Hit::Go => "Найти".into(),
        Hit::RestoreQuery => "Восстановить запрос".into(),
        Hit::Cancel => "Отменить".into(),
        Hit::Reset => "Сброс фильтров".into(),
        Hit::Previous => "Предыдущая страница".into(),
        Hit::Next => "Следующая страница".into(),
        Hit::Up | Hit::MaterialUp => "Выше".into(),
        Hit::Down | Hit::MaterialDown => "Ниже".into(),
        Hit::Site | Hit::MaterialSite => "Открыть сайт".into(),
        Hit::Catalog => "Встроенный каталог".into(),
        Hit::Import => "Открыть локальный файл…".into(),
        Hit::Back | Hit::MaterialBack => "Назад".into(),
        Hit::QueueImport => "Из прежнего профиля…".into(),
        Hit::QueueCancel => "Отменить задание".into(),
        Hit::QueueRetry => "Повторить".into(),
        Hit::QueueClear => "Убрать завершённые".into(),
        Hit::QueueStart => "Запустить очередь".into(),
        Hit::QueuePause => "Пауза очереди".into(),
        Hit::QueueReload => "Обновить".into(),
        Hit::QueueEnqueue => "В очередь…".into(),
        Hit::QueueDestination => "Выбрать подборку".into(),
        Hit::QueueConfirm => "Подтвердить задание".into(),
        Hit::QueueDraftCancel => "Отмена".into(),
        Hit::Stop => "Стоп".into(),
        Hit::Prepare => "Подготовить".into(),
        Hit::MaterialCancel => if panel.material.loading() {
            "Отменить подготовку"
        } else {
            "Получить заново"
        }
        .into(),
        Hit::MaterialPreview => "Прослушать карточку".into(),
        Hit::MaterialStop => "Остановить".into(),
        Hit::MaterialDestination => format!("Подборка · {}", panel.material.destination_name()),
        Hit::MaterialSave => "В библиотеку".into(),
        Hit::MaterialOpen => "Открыть в студии".into(),
        Hit::MaterialOriginal => {
            if panel.material.provider() == Some(crate::catalog::SourceId::VirtualPiano) {
                "Сохранить .html…"
            } else {
                "Сохранить .sequence…"
            }
            .into()
        }
        Hit::MaterialResume => "Композиция".into(),
        Hit::MaterialTransfer => "В старый текст…".into(),
        Hit::Row(index) => match panel.tab {
            0 => panel.sources().get(index).map(|source| source.name.into()),
            1 => panel
                .session
                .view()
                .page
                .as_ref()
                .and_then(|page| page.items.get(index))
                .map(|item| item.title.clone()),
            2 => panel
                .session
                .history()
                .get(index)
                .map(|query| format!("{} · {}", query.source.source().name, query.search)),
            _ => panel.jobs().get(index).map(|job| job.title().into()),
        }
        .unwrap_or_default(),
    }
}
fn id(panel: &Panel, hit: Hit) -> String {
    let tail = match hit {
        Hit::Tab(index) => return format!("catalog.tab.{index}"),
        Hit::Row(index) => {
            // A retained row cannot silently select a new result at its index.
            let identity = match panel.tab {
                0 => panel.sources().get(index).map(|source| source.key.into()),
                1 => panel
                    .session
                    .view()
                    .page
                    .as_ref()
                    .and_then(|page| page.items.get(index))
                    .map(|item| item.id.clone()),
                2 => panel
                    .session
                    .history()
                    .get(index)
                    .map(|query| format!("{query:?}")),
                _ => panel.jobs().get(index).map(|job| job.id.clone()),
            }
            .unwrap_or_default();
            let hash = pianino_midi::project_file::sha256(identity.as_bytes());
            let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
            return format!("catalog.row.{}.{index}.{hash}", panel.tab);
        }
        Hit::Search => "search",
        Hit::Format => "format",
        Hit::Source => "source",
        Hit::Sort => "sort",
        Hit::Period => "period",
        Hit::Filter => "filter",
        Hit::Go => "go",
        Hit::RestoreQuery => "restore-query",
        Hit::Cancel => "cancel",
        Hit::Reset => "reset",
        Hit::Previous => "previous",
        Hit::Next => "next",
        Hit::Up => "up",
        Hit::Down => "down",
        Hit::Site => "site",
        Hit::Catalog => "browse",
        Hit::Import => "import",
        Hit::Back => "back",
        Hit::QueueImport => "queue.import",
        Hit::QueueCancel => "queue.cancel",
        Hit::QueueRetry => "queue.retry",
        Hit::QueueClear => "queue.clear",
        Hit::QueueStart => "queue.start",
        Hit::QueuePause => "queue.pause",
        Hit::QueueReload => "queue.reload",
        Hit::QueueEnqueue => "queue.enqueue",
        Hit::QueueDestination => "queue.destination",
        Hit::QueueConfirm => "queue.confirm",
        Hit::QueueDraftCancel => "queue.back",
        Hit::Stop => "stop",
        Hit::Prepare => "prepare",
        Hit::MaterialBack => "material.back",
        Hit::MaterialCancel => "material.cancel",
        Hit::MaterialPreview => "material.preview",
        Hit::MaterialStop => "material.stop",
        Hit::MaterialDestination => "material.destination",
        Hit::MaterialSave => "material.save",
        Hit::MaterialOpen => "material.open",
        Hit::MaterialOriginal => "material.original",
        Hit::MaterialSite => "material.site",
        Hit::MaterialResume => "material.resume",
        Hit::MaterialUp => "material.up",
        Hit::MaterialDown => "material.down",
        Hit::MaterialTransfer => "material.transfer",
    };
    format!("catalog.{tail}")
}
impl Builder<'_> {
    pub(super) fn catalog(&mut self) {
        let panel = self.app.catalog.as_ref().unwrap();
        let controls = self.layout.catalog_controls(panel);
        let list_id = format!("catalog.list.{}", panel.tab);
        let rows = controls
            .iter()
            .filter(|control| matches!(control.hit, Hit::Row(_)))
            .map(|control| control.rect)
            .reduce(|[x, y, w, h], [a, b, c, d]| {
                let left = x.min(a);
                let top = y.min(b);
                [
                    left,
                    top,
                    (x + w).max(a + c) - left,
                    (y + h).max(b + d) - top,
                ]
            });
        if let Some([x, y, w, h]) = rows {
            let mut list = Node::new(
                &list_id,
                ["Источники", "Композиции", "Последние запросы", "Задания"][usize::from(panel.tab)],
                Role::List,
                self.layout.accessible_rect(x, y, w, h),
            );
            list.selection_required = true;
            self.add(list, None);
        }
        for control in controls {
            let [x, y, w, h] = control.rect;
            let mut node = Node::button(
                id(panel, control.hit),
                label(panel, control.hit),
                self.layout.accessible_rect(x, y, w, h),
            );
            node.enabled = control.enabled;
            node.focused = panel.focus == control.hit;
            if panel.tab == 2 && matches!(control.hit, Hit::RestoreQuery | Hit::Go) {
                node.identity = panel.history_action_identity();
                node.help = if control.hit == Hit::RestoreQuery {
                    "Восстановить источник, запрос, фильтры и страницу для редактирования. Поиск и загрузка не запускаются."
                } else {
                    "Восстановить выбранный запрос и выполнить один новый поиск."
                }.into();
            }
            if control.hit == Hit::MaterialTransfer {
                node.enabled &= self
                    .app
                    .book
                    .text
                    .as_ref()
                    .is_some_and(|e| e.is_legacy() && !e.composing && !e.dragging)
                    && source::available(self.app)
                    && !self.app.audition_busy()
                    && !self.app.player.read().0.busy();
                node.help = "Предварительный просмотр замены или добавления карточки в открытый старый текст. Перенос создаёт одну отменяемую правку черновика.".into();
            }
            if control.hit == Hit::Search {
                node.role = Role::Edit;
                node.invoke = false;
                node.value = Some(panel.input().into());
                self.add(node, Some(Command::CatalogValue));
            } else {
                if let Hit::Row(index) = control.hit {
                    node.role = Role::ListItem;
                    node.parent = list_id.clone();
                    node.selected = Some(index == panel.row);
                }
                self.add(node, Some(Command::Catalog(control.hit)));
            }
        }
        self.status(if panel.material.open {
            &panel.material.note
        } else {
            &panel.note
        });
    }
}
