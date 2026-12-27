//! The selected ghost notes use the exact shared render/hit rectangles.
//! Mode and grid controls are real modal controls; note metadata is read-only.
use super::*;
use crate::win::piano_edit::Action;

impl Builder<'_> {
    pub(super) fn piano_edit(&mut self) {
        let panel = self.app.piano_edit.as_ref().unwrap();
        let current = panel.session.current(&self.app.book);
        let surface = self.layout.piano_edit_surface();
        let mut root = Node::new(
            "roll.surface",
            "Пианоролл: предварительная правка",
            Role::Pane,
            surface,
        );
        root.focusable = true;
        root.enabled = current && !panel.captured();
        root.focused = panel.focus == Action::Surface;
        root.help = format!(
            "{} Видимая высота: {}–{}. Время: {}–{} тиков.",
            Action::Surface.help(),
            crate::desk::pitch(panel.view.low as u8),
            crate::desk::pitch(panel.view.high as u8),
            panel.view.start,
            panel.view.stop,
        );
        root.identity = format!("{}:surface", panel.revision);
        self.add(
            root,
            Some(Command::Piano {
                action: Action::Surface,
                revision: panel.revision,
            }),
        );
        let controls = self.layout.piano_edit_controls();
        for (id, name, start, end) in [
            ("roll.modes", "Вид жеста", 0, 2),
            ("roll.snaps", "Привязка", 3, 5),
        ] {
            let first = controls[start].1;
            let last = controls[end].1;
            let mut group = Node::new(
                id,
                name,
                Role::List,
                Bounds {
                    width: last.x + last.width - first.x,
                    ..first
                },
            );
            group.selection_required = true;
            self.add(group, None);
        }
        for (action, bounds) in controls {
            let name = match action {
                Action::Earlier | Action::Later | Action::Lower | Action::Higher => action.help(),
                Action::ZoomOut => "Уменьшить масштаб времени",
                Action::ZoomIn => "Увеличить масштаб времени",
                Action::PitchZoomOut => "Уменьшить масштаб высоты",
                Action::PitchZoomIn => "Увеличить масштаб высоты",
                _ => action.label(),
            };
            let mut node = Node::button(action.id(), name, bounds);
            node.identity = format!("{}:{}", panel.revision, action.id());
            node.help = action.help().into();
            node.focused = panel.focus == action;
            node.enabled = panel.enabled(action) && (current || action == Action::Cancel);
            if matches!(
                action,
                Action::Move | Action::Start | Action::End | Action::Strength(_)
            ) {
                node.role = Role::ListItem;
                node.parent = if matches!(action, Action::Strength(_)) {
                    "roll.snaps"
                } else {
                    "roll.modes"
                }
                .into();
                node.selected = Some(panel.selected(action));
            }
            self.add(
                node,
                Some(Command::Piano {
                    action,
                    revision: panel.revision,
                }),
            );
        }
        for n in self.layout.piano_edit_selected(panel) {
            let id = n.note.id;
            let mut node = Node::new(
                format!("roll.note.{}.{}", id.track, id.ordinal),
                format!(
                    "{} · тики {}–{} · источник {}:{} · отмечена",
                    crate::desk::pitch(n.note.pitch),
                    n.note.start,
                    n.note.end,
                    id.track,
                    id.ordinal
                ),
                Role::Text,
                n.bounds,
            );
            node.parent = "roll.surface".into();
            node.identity = format!("{}:{}:{}", panel.revision, id.track, id.ordinal);
            node.help = if id == panel.session.anchor() {
                "Опорная нота привязки"
            } else {
                "Сдвигается вместе с выделением"
            }
            .into();
            self.add(node, None);
        }
        self.status(panel.status());
    }
}
