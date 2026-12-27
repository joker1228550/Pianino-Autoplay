//! U05 uses the same controls, file manifest, focus and hit geometry as paint.
//! No filesystem observation is performed while building or querying this tree.
use super::super::{actions, ffi};
use super::*;
use crate::win::data::{Access, Hit, Menu, Panel, Stage};

fn id(hit: Hit) -> &'static str {
    match hit {
        Hit::Native => "data.native",
        Hit::Legacy => "data.legacy",
        Hit::Path => "data.path",
        Hit::Contents => "data.contents",
        Hit::Related => "data.related",
        Hit::Backup => "data.backup",
        Hit::Migrate => "data.migrate",
        Hit::Browser => "data.browser",
        Hit::BrowserOnline => "data.browser.online-sequencer",
        Hit::BrowserVirtual => "data.browser.virtual-piano",
        Hit::Search => "data.search",
        Hit::List => "data.list",
        Hit::Up => "data.up",
        Hit::Down => "data.down",
        Hit::Back => "data.back",
        Hit::Cancel => "data.cancel",
        Hit::Confirm => "data.confirm",
        Hit::Primary => "data.primary",
        Hit::Row(_) => unreachable!("rows have product identities"),
    }
}

fn label(panel: &Panel, hit: Hit) -> &str {
    match hit {
        Hit::Native => "Рабочий профиль · только обзор",
        Hit::Legacy => "Выбрать прежнюю установку…",
        Hit::Path => "Полный путь",
        Hit::Contents if panel.show_files => "Категории",
        Hit::Contents => "Состав плана",
        Hit::Related => "Связанные действия…",
        Hit::Backup => "Резервная копия · операции всей библиотеки…",
        Hit::Migrate => "Перенос старых данных · независимый профиль…",
        Hit::Browser => "Браузерный кэш · выбрать открытый сайт…",
        Hit::BrowserOnline => "Online Sequencer · кэш в открытом окне сайта",
        Hit::BrowserVirtual => "Virtual Piano · кэш в открытом окне сайта",
        Hit::Search => "Поиск категории или файла",
        Hit::Up => "Выше",
        Hit::Down => "Ниже",
        Hit::Back => "Назад",
        Hit::Cancel if panel.busy() => "Отменить задачу",
        Hit::Cancel => "Отмена",
        Hit::Confirm => "Подтвердить очистку",
        Hit::Primary => panel.primary_label(),
        Hit::List | Hit::Row(_) => unreachable!("list names are derived separately"),
    }
}

fn scroll(panel: &Panel, visible: usize) -> Scroll {
    Scroll {
        first: panel.scroll,
        visible,
        total: panel.rows().len(),
    }
}

pub(in crate::win::accessibility) fn execute(
    hwnd: Handle,
    app: &mut App,
    access: &Access,
    op: &actions::Operation,
) -> i32 {
    use actions::Operation;
    let layout = app_layout(hwnd, app);
    let visible = layout.data_visible_rows();
    let Some(panel) = &mut app.data else {
        return ffi::UNAVAILABLE;
    };
    if !panel.accepts_access(access) {
        return ffi::UNAVAILABLE;
    }
    if !panel.enabled(access.hit, visible) {
        return ffi::NOT_ENABLED;
    }
    match op {
        Operation::Focus => panel.accessible_focus(access.hit),
        Operation::Value(value) if access.hit == Hit::Search => {
            if !panel.accessible_query(value) {
                return ffi::INVALID_ARGUMENT;
            }
        }
        Operation::ScrollAmount(..) | Operation::ScrollPercent(..) if access.hit == Hit::List => {
            let first = match actions::scroll_target(scroll(panel, visible), op) {
                Ok(first) => first,
                Err(error) => return error,
            };
            panel.accessible_scroll(first, visible);
        }
        Operation::Toggle if matches!(access.hit, Hit::Row(index) if panel.rows().get(index).is_some_and(|r| r.category.is_some())) =>
        {
            data::accessibility_activate(hwnd, app, access.hit);
        }
        Operation::Invoke
            if !matches!(access.hit, Hit::Search | Hit::List)
                && !matches!(access.hit, Hit::Row(index) if panel.rows().get(index).is_none_or(|r| r.category.is_some() || r.file.is_none())) =>
        {
            data::accessibility_activate(hwnd, app, access.hit);
        }
        _ => return ffi::NOT_SUPPORTED,
    }
    invalidate(hwnd);
    ffi::OK
}

impl Builder<'_> {
    pub(super) fn data(&mut self) {
        let panel = self.app.data.as_ref().expect("data context");
        let visible = self.layout.data_visible_rows();
        for hit in [
            Hit::Native,
            Hit::Legacy,
            Hit::Contents,
            Hit::Path,
            Hit::Related,
            Hit::Backup,
            Hit::Migrate,
            Hit::Browser,
            Hit::BrowserOnline,
            Hit::BrowserVirtual,
            Hit::Search,
            Hit::Up,
            Hit::Down,
            Hit::Back,
            Hit::Cancel,
            Hit::Confirm,
            Hit::Primary,
        ] {
            if panel.menu != Menu::None
                && !panel.menu.contains(hit)
                && !matches!(hit, Hit::Native | Hit::Legacy | Hit::Contents | Hit::Path)
                || panel.menu == Menu::None
                    && matches!(
                        hit,
                        Hit::Backup
                            | Hit::Migrate
                            | Hit::Browser
                            | Hit::BrowserOnline
                            | Hit::BrowserVirtual
                    )
                || hit == Hit::Confirm && panel.stage() != Stage::Confirm
                || hit == Hit::Cancel && !panel.busy() && panel.stage() != Stage::Confirm
            {
                continue;
            }
            let mut node = Node::button(
                id(hit),
                label(panel, hit),
                self.layout.accessible_data_rect(hit, panel.scroll),
            );
            node.enabled = panel.enabled(hit, visible);
            node.focused = panel.focus == hit;
            node.help = match hit {
                Hit::Native => "Только обзор рабочего профиля. Композиции, проекты, версии, настройки и модели не удаляются.".into(),
                Hit::Legacy => "Выберите папку прежней переносимой установки. Выбор области и расчёт ничего не удаляют.".into(),
                Hit::Contents => "Переключает категории и точные файлы уже рассчитанного плана. Новый расчёт не запускается; изменение состава требует нового плана.".into(),
                Hit::Related => "Резервная копия библиотеки, перенос в независимый профиль и кэш выбранного сайта. Переход отзывает прежнее согласие на очистку; область и поиск сохраняются.".into(),
                Hit::Backup => "Открыть L08: сохранить всю библиотеку или выбранный состав в отдельный архив. Назначение выбирается и подтверждается в следующем окне; композиция Studio сохранится.".into(),
                Hit::Migrate => "Открыть I02: выбрать источник, независимое назначение и проверить план переноса. Переход ничего не переносит; Назад вернёт к этой области данных.".into(),
                Hit::Browser => "Выбрать существующее окно Online Sequencer или Virtual Piano. Кэш WebView2 очищается отдельно с собственным планом и подтверждением.".into(),
                Hit::BrowserOnline | Hit::BrowserVirtual => "Показать соответствующее уже открытое окно сайта и его управление кэшем. Новая страница не загружается; очистка не начинается.".into(),
                Hit::Path => panel.root.as_ref().map_or_else(String::new, |p| p.display().to_string()),
                Hit::Search => "Поиск в показанных категориях или именах файлов. Поиск и прокрутка не изменяют согласованный план. До 80 символов. Ctrl+F.".into(),
                Hit::Confirm | Hit::Cancel => if panel.busy() {
                    "Отмена запрашивается на безопасной границе. Дождитесь итогового отчёта; уже удалённое не восстанавливается.".into()
                } else { panel.confirmation_help() },
                Hit::Primary if panel.plan().is_some() => panel.confirmation_help(),
                Hit::Primary => "Фоновый обзор и план только читают выбранную область. Удаление требует отдельного подтверждения точного плана.".into(),
                Hit::Back if panel.menu == Menu::Browser => "Вернуться к связанным действиям; выбранная область данных сохранится.".into(),
                Hit::Back if panel.menu == Menu::Related => "Вернуться к обзору данных; перед очисткой требуется новый расчёт.".into(),
                Hit::Back => "Вернуться. Выполняемая задача сначала получит отмену; панель закроется после выхода модуля.".into(),
                _ => "Прокрутить текущий список; состав плана не меняется.".into(),
            };
            if hit == Hit::Search {
                node.role = Role::Edit;
                node.invoke = false;
                node.value = Some(panel.query.clone());
                node.shortcut = "Ctrl+F".into();
            }
            self.add(node, Some(Command::Data(panel.access(hit))));
        }
        if panel.menu != Menu::None {
            let mut scope = Node::new(
                "data.scope",
                "Выбранная область",
                Role::Text,
                self.layout.accessible_data_summary(false),
            );
            scope.help = panel
                .root
                .as_ref()
                .map_or_else(String::new, |p| p.display().to_string());
            self.add(scope, None);
            let mut report = Node::new(
                "data.report",
                &panel.note,
                Role::Text,
                self.layout.accessible_data_link_note(),
            );
            report.help = panel.note.clone();
            self.add(report, None);
            self.status(&panel.note);
            return;
        }
        let mut list = Node::new(
            "data.list",
            if panel.show_files {
                "Состав плана очистки"
            } else {
                "Категории данных"
            },
            Role::List,
            self.layout.accessible_data_rect(Hit::List, panel.scroll),
        );
        list.scroll = Some(scroll(panel, visible));
        list.focusable = true;
        list.focused = panel.focus == Hit::List;
        list.enabled = panel.enabled(Hit::List, visible);
        list.help = if panel.show_files {
            panel.confirmation_help()
        } else {
            "Флажки доступны только для двух разрешённых категорий прежнего кэша. Остальные строки — только обзор.".into()
        };
        self.add(list, Some(Command::Data(panel.access(Hit::List))));
        for (index, row) in panel
            .rows()
            .iter()
            .enumerate()
            .skip(panel.scroll)
            .take(visible)
        {
            let hit = Hit::Row(index);
            let row_id = if let Some(category) = row.category {
                format!(
                    "data.category.{}",
                    pianino_neon::maintenance::CacheCategory::ALL[category].code()
                )
            } else if let Some(file) = row.file {
                format!("data.file.{file}")
            } else {
                format!("data.{}", row.key.replace(':', "."))
            };
            let mut node = Node::new(
                row_id,
                &row.name,
                Role::Text,
                self.layout.accessible_data_rect(hit, panel.scroll),
            );
            node.parent = "data.list".into();
            node.identity = row.key.clone();
            let counts = row.counts.map_or_else(
                || "Ещё не рассчитано.".into(),
                |c| {
                    format!(
                        "Файлов: {}. Логические байты: {}.",
                        c.files, c.logical_bytes
                    )
                },
            );
            node.help = if let Some(file) = row.file {
                panel.manifest_file_detail(file).unwrap_or_default()
            } else {
                format!(
                    "{} {counts} {}",
                    row.name,
                    if row.category.is_some() {
                        "Изменение выбора отзывает текущий план. Требуется новый расчёт и подтверждение."
                    } else {
                        "Только обзор; недоступно для удаления."
                    }
                )
            };
            let command = if row.category.is_some() {
                node.role = Role::CheckBox;
                node.toggle = Some(row.selected);
                node.enabled = !panel.busy();
                Some(Command::Data(panel.access(hit)))
            } else if row.file.is_some() {
                node.role = Role::Button;
                node.invoke = true;
                Some(Command::Data(panel.access(hit)))
            } else {
                None
            };
            node.focusable = command.is_some();
            node.focused = panel.focus == Hit::List && panel.cursor == index && node.focusable;
            node.tab_stop = false;
            self.add(node, command);
        }
        let root = panel
            .root
            .as_ref()
            .map_or_else(|| "Область не выбрана".into(), |p| p.display().to_string());
        let mut scope = Node::new(
            "data.scope",
            root,
            Role::Text,
            self.layout.accessible_data_summary(false),
        );
        scope.help = panel
            .mode
            .map_or("Выберите область.", pianino_neon::maintenance::Mode::label)
            .into();
        self.add(scope, None);
        let (title, lines, _) = panel.report();
        let mut report = Node::new(
            "data.report",
            title,
            Role::Text,
            self.layout.accessible_data_summary(true),
        );
        report.help = lines.join("\n");
        self.add(report, None);
    }
}
