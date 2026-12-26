//! Explicit text-scale draft uses the same controls as paint and pointer input.
use super::*;
use crate::appearance_settings::Action;

impl Builder<'_> {
    pub(super) fn appearance(&mut self) {
        let panel = self.app.appearance.panel.as_ref().unwrap();
        let controls = self.layout.appearance_controls();
        let first = controls[0].1;
        let last = controls[2].1;
        let mut group = Node::new(
            "appearance.scales",
            "Масштаб текста",
            Role::List,
            Bounds {
                width: last.x + last.width - first.x,
                ..first
            },
        );
        group.selection_required = true;
        self.add(group, None);
        let first = controls[3].1;
        let last = controls[4].1;
        let mut navigation = Node::new(
            "appearance.navigation",
            "Левая навигация",
            Role::List,
            Bounds {
                width: last.x + last.width - first.x,
                ..first
            },
        );
        navigation.selection_required = true;
        self.add(navigation, None);
        for (action, bounds) in controls {
            let mut node = Node::button(action.id(), action.label(), bounds);
            node.identity = format!("{}:{}", panel.revision, action.id());
            node.focused = action == panel.focus;
            if let Some(selected) = action.selected(panel.editor.draft) {
                node.role = Role::ListItem;
                node.parent = if matches!(action, Action::Scale(_)) {
                    "appearance.scales"
                } else {
                    "appearance.navigation"
                }
                .into();
                node.selected = Some(selected);
                node.help = if matches!(action, Action::Scale(_)) {
                    "Изменяет только образец; применяется после сохранения"
                } else {
                    "Применяется после сохранения. В малом окне разделы всегда открываются через меню; широкая библиотека сохраняется."
                }.into();
            }
            self.add(
                node,
                Some(Command::Appearance {
                    action,
                    revision: panel.revision,
                }),
            );
        }
        self.status(if panel.notice.is_empty() {
            format!("Черновик: текст {}, навигация — {}. Применено: текст {}, навигация — {}. Главная, студия, обучение, настройки и ноты; шапка, HUD и другие панели — 100%.",
                panel.editor.draft.text_scale.label(), panel.editor.draft.navigation.label(),
                self.app.appearance.applied.text_scale.label(), self.app.appearance.applied.navigation.label())
        } else { panel.notice.clone() });
    }
}
