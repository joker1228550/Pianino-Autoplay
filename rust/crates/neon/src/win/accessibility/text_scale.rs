//! Appearance drafts use the same controls as paint and pointer input.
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
        let first = controls[5].1;
        let last = controls[6].1;
        let mut keyboard = Node::new(
            "appearance.keyboard",
            "Клавиатура под партитурой",
            Role::List,
            Bounds {
                width: last.x + last.width - first.x,
                ..first
            },
        );
        keyboard.selection_required = true;
        self.add(keyboard, None);
        let first = controls[7].1;
        let last = controls[8].1;
        let mut motion = Node::new(
            "appearance.motion",
            "Декоративное движение",
            Role::List,
            Bounds {
                width: last.x + last.width - first.x,
                ..first
            },
        );
        motion.selection_required = true;
        self.add(motion, None);
        for (action, bounds) in controls {
            let mut node = Node::button(action.id(), action.label(), bounds);
            node.identity = format!("{}:{}", panel.revision, action.id());
            node.focused = action == panel.focus;
            if let Some(selected) = action.selected(panel.editor.draft) {
                node.role = Role::ListItem;
                node.parent = action.group().expect("appearance choice group").into();
                node.selected = Some(selected);
                node.help = match action {
                    Action::Scale(_) => "Изменяет только образец; применяется после сохранения",
                    Action::Navigation(_) => "Применяется после сохранения. В малом окне разделы всегда открываются через меню; широкая библиотека сохраняется.",
                    Action::Keyboard(_) => "Применяется после сохранения. Скрытие освобождает место для нот; звук, клавиатурный и MIDI-ввод продолжают работать.",
                    Action::Motion(_) => "Применяется после сохранения. Уменьшает декоративные эффекты; ноты, курсор, звуковые сигналы и ввод сохраняются. Не меняет настройку Windows.",
                    _ => unreachable!("appearance choice"),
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
            let observed = match pianino_neon::appearance::system::client_area_animation() {
                Some(true) => "включена",
                Some(false) => "выключена",
                None => "состояние неизвестно; декоративное движение отключено",
            };
            format!("Черновик: текст {}, навигация — {}, движение — {}, клавиатура — {}. Применено: текст {}, навигация — {}, движение — {}, клавиатура — {}. Анимация Windows: {}. Главная, студия, обучение, настройки и ноты; шапка, HUD и другие панели — 100%.",
                panel.editor.draft.text_scale.label(), panel.editor.draft.navigation.label(),
                panel.editor.draft.motion.label(),
                panel.editor.draft.keyboard.label(),
                self.app.appearance.applied.text_scale.label(), self.app.appearance.applied.navigation.label(),
                self.app.appearance.applied.motion.label(), self.app.appearance.applied.keyboard.label(), observed)
        } else { panel.notice.clone() });
    }
}
