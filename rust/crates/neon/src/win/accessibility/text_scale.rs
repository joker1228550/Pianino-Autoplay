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
        for (action, bounds) in controls {
            let mut node = Node::button(action.id(), action.label(), bounds);
            node.identity = format!("{}:{}", panel.revision, action.id());
            node.focused = action == panel.focus;
            if let Action::Scale(scale) = action {
                node.role = Role::ListItem;
                node.parent = "appearance.scales".into();
                node.selected = Some(scale == panel.editor.draft.text_scale);
                node.help = "Изменяет только образец; применяется после сохранения".into();
            } else if let Action::Motion(policy) = action {
                node.help = if policy == panel.editor.draft.motion {
                    "Выбрано; применяется после сохранения".into()
                } else {
                    "Выбрать длительность анимаций; применяется после сохранения".into()
                };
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
            format!("Черновик {}. Применено {}. Главная, студия и список нот; шапка, HUD и остальные панели — 100%.",
                panel.editor.draft.text_scale.label(),self.app.appearance.applied.text_scale.label())
        } else { panel.notice.clone() });
    }
}
