//! Import uses the same visible controls and request owner as paint and input.
//! Planning, archive creation and opening remain explicit product actions.
use super::*;
use crate::win::import::Panel;

const PROJECTS: &str = "import.draft.projects";
const HISTORY_INDICES: &str = "import.history.indices";
const HISTORY_VERSIONS: &str = "import.history.versions";
const BATCH_PROJECTS: &str = "import.batch.projects";

fn member(key: usize) -> bool {
    matches!(key, 6..=8 | 13..=15)
}

fn union(a: Bounds, b: Bounds) -> Bounds {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Bounds {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

fn controls(panel: &Panel, layout: &canvas::Layout) -> Vec<(Node, Option<Command>)> {
    let controls = layout.accessible_import(panel);
    let revision = panel.accessibility_revision();
    let mut nodes = Vec::with_capacity(controls.len() + 1);
    if panel.batch_mode()
        && !panel.batch_archive_view()
        && let Some(bounds) = controls
            .iter()
            .filter(|(key, _, _)| (36..=38).contains(key))
            .map(|(_, bounds, _)| *bounds)
            .reduce(union)
    {
        let mut node = Node::new(
            BATCH_PROJECTS,
            "Проекты отдельного профиля",
            Role::List,
            bounds,
        );
        node.identity = revision.to_string();
        node.selection_required = controls
            .iter()
            .any(|(key, _, _)| (36..=38).contains(key) && panel.chosen(*key));
        node.help = "Каждая строка сохраняет идентичность архива и проекта. Выбор строки не открывает музыку.".into();
        nodes.push((node, None));
    }
    if panel.draft
        && let Some(bounds) = controls
            .iter()
            .filter(|(key, _, _)| member(*key))
            .map(|(_, bounds, _)| *bounds)
            .reduce(union)
    {
        let mut node = Node::new(
            PROJECTS,
            "Проверенные проекты черновика",
            Role::List,
            bounds,
        );
        node.identity = revision.to_string();
        node.selection_required = controls
            .iter()
            .any(|(key, _, _)| member(*key) && panel.chosen(*key));
        node.help =
            "Выберите основной или резервный проект. Открытие выполняется отдельной командой."
                .into();
        nodes.push((node, None));
    }
    if panel.history_mode() {
        for (id, name, keys, help) in [
            (
                HISTORY_INDICES,
                "Индекс старой истории",
                17..=18,
                "Выберите основной или резервный индекс. Копия самого черновика выбирается отдельно.",
            ),
            (
                HISTORY_VERSIONS,
                "Версии старой истории",
                19..=21,
                "Выберите версию по её идентификатору. Проверка содержимого выполняется отдельной командой.",
            ),
        ] {
            if let Some(bounds) = controls
                .iter()
                .filter(|(key, _, _)| keys.contains(key))
                .map(|(_, bounds, _)| *bounds)
                .reduce(union)
            {
                let mut node = Node::new(id, name, Role::List, bounds);
                node.identity = revision.to_string();
                node.selection_required = controls
                    .iter()
                    .any(|(key, _, _)| keys.contains(key) && panel.chosen(*key));
                node.help = help.into();
                nodes.push((node, None));
            }
        }
    }
    for (key, bounds, name) in controls {
        let mut node = Node::button(panel.id(key), name, bounds);
        node.identity = format!("{revision}:{key}");
        node.enabled = panel.enabled(key);
        node.focused = panel.focus == key;
        if panel.batch_mode() && (36..=38).contains(&key) {
            node.role = Role::ListItem;
            node.parent = BATCH_PROJECTS.into();
            node.selected = Some(panel.chosen(key));
            node.help =
                "Выбрать проект для удаления из пакета. Исходный архив не изменяется.".into();
        } else if panel.batch_mode() && (28..=33).contains(&key) {
            node.role = Role::CheckBox;
            node.invoke = false;
            node.toggle = Some(panel.chosen(key));
            node.help =
                "Отметить проект. Добавление в пакет выполняется отдельной командой.".into();
        } else if panel.history_mode() && (17..=21).contains(&key) {
            node.role = Role::ListItem;
            node.parent = if key <= 18 {
                HISTORY_INDICES
            } else {
                HISTORY_VERSIONS
            }
            .into();
            node.selected = Some(panel.chosen(key));
            node.help = if key <= 18 {
                "Индекс истории и основная/резервная копия черновика выбираются независимо."
            } else {
                "Строка индекса ещё не подтверждает содержимое документа. Проверьте выбранную версию."
            }.into();
        } else if panel.draft && member(key) {
            node.role = Role::ListItem;
            node.parent = PROJECTS.into();
            node.selected = Some(panel.chosen(key));
            node.help = "Выбор проекта для отдельной рабочей копии. Музыка не запускается.".into();
        } else if matches!(key, 12 | 16 | 25 | 26)
            || panel.tab == 0 && !panel.draft && (6..=8).contains(&key)
        {
            node.role = Role::CheckBox;
            node.invoke = false;
            node.toggle = Some(panel.chosen(key));
        } else if panel.tab == 1 && matches!(key, 13..=15 | 27 | 28) {
            node.help = if panel.chosen(key) {
                "Выбранный комплект. Проверка и создание отдельной копии выполняются следующими командами."
            } else {
                "Выбрать этот вид комплекта. Текущий план будет сброшен без записи файлов."
            }.into();
        } else if key <= 2 && panel.chosen(key) {
            node.help = "Выбранное направление переноса".into();
        }
        if (3..=5).contains(&key) {
            let path = [&panel.from, &panel.profile, &panel.to][key - 3];
            node.help = path.as_ref().map_or_else(
                || "Папка не выбрана".into(),
                |path| path.to_string_lossy().into_owned(),
            );
        }
        if key == 9 {
            node.shortcut = "Esc".into();
        } else if key == 22 || key == 39 {
            node.shortcut = "PageUp".into();
        } else if key == 23 || key == 40 {
            node.shortcut = "PageDown".into();
        }
        nodes.push((node, Some(Command::Import { key, revision })));
    }
    nodes
}

impl Builder<'_> {
    pub(super) fn import(&mut self) {
        let panel = self.app.import.as_ref().unwrap();
        for (mut node, command) in controls(panel, &self.layout) {
            if node.id == "import.back"
                && data::child_context(self.app) == Some("import")
                && !panel.busy()
                && !panel.ready()
            {
                node.help = "Вернуться в «Данные и место на диске» к прежней области и поиску. Перенос не запускается.".into();
            }
            self.add(node, command);
        }
        let status = std::iter::once(panel.note.as_str())
            .chain(std::iter::once(panel.detail.as_str()))
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
            .chain(panel.draft_summaries())
            .chain(panel.history_summaries())
            .chain(panel.archive_summaries())
            .chain(panel.batch_summaries())
            .collect::<Vec<_>>()
            .join("\n");
        if !status.is_empty() {
            self.add(
                Node::new(
                    "import.status",
                    status,
                    Role::Text,
                    self.layout.accessible_import_status(panel),
                ),
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_geometry_and_semantics_follow_the_visible_product_controls() {
        let panel = Panel::default();
        let layout = canvas::Layout::new(880, 520, 96);
        let visible = layout.accessible_import(&panel);
        let nodes = controls(&panel, &layout);
        for (key, bounds, _) in visible {
            let (node, command) = nodes
                .iter()
                .find(|(node, _)| node.id == panel.id(key))
                .unwrap();
            assert_eq!(node.bounds, bounds);
            assert_eq!(node.enabled, panel.enabled(key));
            assert_eq!(node.focused, panel.focus == key);
            assert_eq!(
                command,
                &Some(Command::Import {
                    key,
                    revision: panel.accessibility_revision(),
                })
            );
        }
        let recover = nodes
            .iter()
            .find(|(node, _)| node.id == panel.id(6))
            .unwrap();
        assert_eq!(recover.0.role, Role::CheckBox);
        assert_eq!(recover.0.toggle, Some(false));
        assert!(!recover.0.invoke);
    }

    #[test]
    fn history_index_selection_and_mode_have_distinct_accessible_patterns() {
        let mut panel = Panel::default();
        panel.draft = true;
        panel.history = true;
        let layout = canvas::Layout::new(880, 520, 96);
        let nodes = controls(&panel, &layout);
        let mode = nodes
            .iter()
            .find(|(node, _)| node.id == panel.id(16))
            .unwrap();
        assert_eq!(mode.0.role, Role::CheckBox);
        assert_eq!(mode.0.toggle, Some(true));
        assert!(!mode.0.invoke);
        let indices = nodes
            .iter()
            .find(|(node, _)| node.id == HISTORY_INDICES)
            .unwrap();
        assert_eq!(indices.0.role, Role::List);
        for key in [17, 18] {
            let (node, command) = nodes
                .iter()
                .find(|(node, _)| node.id == panel.id(key))
                .unwrap();
            assert_eq!(node.role, Role::ListItem);
            assert_eq!(node.parent, HISTORY_INDICES);
            assert_eq!(node.selected, Some(panel.chosen(key)));
            assert!(node.toggle.is_none());
            assert_eq!(
                command,
                &Some(Command::Import {
                    key,
                    revision: panel.accessibility_revision()
                })
            );
        }
        let refresh = nodes
            .iter()
            .find(|(node, _)| node.id == panel.id(24))
            .unwrap();
        assert_eq!(refresh.0.role, Role::Button);
        assert!(refresh.0.selected.is_none() && refresh.0.toggle.is_none());
        assert!(!refresh.0.enabled);
    }

    #[test]
    fn saved_archive_exposes_its_own_mode_and_complete_folder_without_destination() {
        let mut panel = Panel::default();
        panel.draft = true;
        panel.archived = true;
        let path = PathBuf::from("C:/Музыка 🎹/Проверенный архив без источника");
        panel.from = Some(path.clone());
        let layout = canvas::Layout::new(880, 520, 96);
        let nodes = controls(&panel, &layout);
        let mode = nodes
            .iter()
            .find(|(node, _)| node.id == "import.archive_mode")
            .unwrap();
        assert_eq!(mode.0.role, Role::CheckBox);
        assert_eq!(mode.0.toggle, Some(true));
        assert!(!mode.0.invoke);
        let source = nodes
            .iter()
            .find(|(node, _)| node.id == "import.source")
            .unwrap();
        assert!(source.0.name.ends_with(path.to_str().unwrap()));
        assert_eq!(source.0.help, path.to_string_lossy());
        assert!(!nodes.iter().any(|(node, _)| matches!(
            node.id.as_str(),
            "import.destination" | "import.custom_profile"
        )));
        let inspect = nodes
            .iter()
            .find(|(node, _)| node.id == "import.proceed")
            .unwrap();
        assert!(inspect.0.enabled);
        assert_eq!(inspect.0.name, "Проверить архив");
    }

    #[test]
    fn batch_mode_and_separate_confirmation_actions_use_distinct_patterns() {
        let mut panel = Panel::default();
        panel.batched = true;
        let layout = canvas::Layout::new(880, 520, 96);
        let nodes = controls(&panel, &layout);
        let (mode, command) = nodes
            .iter()
            .find(|(node, _)| node.id == "import.batch_mode")
            .unwrap();
        assert_eq!(mode.role, Role::CheckBox);
        assert_eq!(mode.toggle, Some(true));
        assert!(!mode.invoke);
        assert_eq!(
            command,
            &Some(Command::Import {
                key: 26,
                revision: panel.accessibility_revision()
            })
        );
        let (plan, _) = nodes
            .iter()
            .find(|(node, _)| node.id == "import.batch.proceed")
            .unwrap();
        let (open, _) = nodes
            .iter()
            .find(|(node, _)| node.id == "import.batch.open")
            .unwrap();
        assert!(!plan.enabled && !open.enabled);
        assert_eq!(plan.role, Role::Button);
        assert!(
            nodes
                .iter()
                .all(|(node, _)| !node.id.starts_with("import.draft.primary"))
        );
    }
}
