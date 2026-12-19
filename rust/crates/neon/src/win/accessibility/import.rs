//! Import uses the same visible controls and request owner as paint and input.
//! Planning, archive creation and opening remain explicit product actions.
use super::*;
use crate::win::import::Panel;

const PROJECTS: &str = "import.draft.projects";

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
    for (key, bounds, name) in controls {
        let mut node = Node::button(panel.id(key), name, bounds);
        node.identity = format!("{revision}:{key}");
        node.enabled = panel.enabled(key);
        node.focused = panel.focus == key;
        if panel.draft && member(key) {
            node.role = Role::ListItem;
            node.parent = PROJECTS.into();
            node.selected = Some(panel.chosen(key));
            node.help = "Выбор проекта для отдельной рабочей копии. Музыка не запускается.".into();
        } else if key == 12 || panel.tab == 0 && !panel.draft && (6..=8).contains(&key) {
            node.role = Role::CheckBox;
            node.invoke = false;
            node.toggle = Some(panel.chosen(key));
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
        }
        nodes.push((node, Some(Command::Import { key, revision })));
    }
    nodes
}

impl Builder<'_> {
    pub(super) fn import(&mut self) {
        let panel = self.app.import.as_ref().unwrap();
        for (node, command) in controls(panel, &self.layout) {
            self.add(node, command);
        }
        let status = std::iter::once(panel.note.as_str())
            .chain(std::iter::once(panel.detail.as_str()))
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
            .chain(panel.draft_summaries())
            .collect::<Vec<_>>()
            .join("\n");
        if !status.is_empty() {
            self.add(
                Node::new(
                    "import.status",
                    status,
                    Role::Text,
                    self.layout.accessible_import_status(),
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
}
