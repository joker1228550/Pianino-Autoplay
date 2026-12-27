//! Destructive draft changes authorize one exact proposal, never a later one.
use super::{ACTIONS, Bindings, Control, Editor, name};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) struct Confirmation {
    serial: u64,
    draft: Bindings,
    swap: Option<(usize, usize)>,
}

impl Confirmation {
    pub(super) fn new(draft: Bindings, swap: Option<(usize, usize)>) -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let serial = NEXT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
                next.checked_add(1)
            })
            .ok()?;
        Some(Self {
            serial,
            draft,
            swap,
        })
    }
}

impl Editor {
    pub fn confirming_empty(&self) -> bool {
        self.confirmation.as_ref().is_some_and(|p| p.swap.is_none())
    }

    pub fn confirmation_current(&self) -> bool {
        self.confirmation.as_ref().is_some_and(|p| {
            p.draft == self.draft
                && match p.swap {
                    Some(pair) => self.listening.zip(self.swap) == Some(pair),
                    None => self.listening.is_none() && self.swap.is_none(),
                }
        })
    }

    pub fn confirmation_identity(&self) -> String {
        self.confirmation.as_ref().map_or_else(String::new, |p| {
            format!("shortcut-confirmation:{}", p.serial)
        })
    }

    pub fn confirmation_description(&self) -> String {
        self.confirmation_lines().join(" ")
    }

    pub fn confirmation_lines(&self) -> Vec<String> {
        let Some(p) = &self.confirmation else {
            return Vec::new();
        };
        if let Some((first, second)) = p.swap {
            let mut lines = vec![
                format!(
                    "«{}»: {} → {}",
                    ACTIONS[first].name,
                    name(p.draft.0[first]),
                    name(p.draft.0[second])
                ),
                format!(
                    "«{}»: {} → {}",
                    ACTIONS[second].name,
                    name(p.draft.0[second]),
                    name(p.draft.0[first])
                ),
            ];
            let shared = ACTIONS[first].scope & ACTIONS[second].scope;
            let scopes: Vec<_> = [
                (super::STUDIO, "Студия"),
                (super::NOTES, "Ноты"),
                (super::EDIT, "Правка ноты"),
                (super::GAME, "Подготовка к игре"),
                (super::MIDI, "MIDI-репетиция"),
                (super::SOUND, "Звучание"),
                (super::LESSON, "Обучение"),
                (super::HUD, "HUD"),
                (super::CAL, "Калибровка"),
                (super::REVIEW, "Разбор"),
                (super::ARCHIVE, "MIDI-события"),
                (super::TEXT, "Текст нот"),
                (super::ACAPELLA, "Акапелла"),
            ]
            .into_iter()
            .filter_map(|(scope, label)| (shared & scope != 0).then_some(label))
            .collect();
            for (index, names) in scopes.chunks(4).enumerate() {
                lines.push(format!(
                    "{}{}",
                    if index == 0 {
                        "Общий контекст: "
                    } else {
                        ""
                    },
                    names.join(" · ")
                ));
            }
            lines.push("Остальные назначения сохранятся. Затем отдельно сохраните профиль.".into());
            lines.push("Можно нажать другую клавишу или оставить прежние назначения.".into());
            lines
        } else {
            vec![
                format!(
                    "В черновике Studio сейчас назначено: {} из {}.",
                    p.draft.count(),
                    super::COUNT
                ),
                "Подтверждение уберёт все эти сочетания из черновика.".into(),
                "Действующие клавиши и настройки акапеллы не изменятся.".into(),
                "Чтобы применить пустой профиль, отдельно нажмите «Сохранить».".into(),
                "«Шаг назад» вернёт назначения после подтверждения.".into(),
            ]
        }
    }

    pub fn request_empty(&mut self) {
        self.cancel_capture();
        if self.draft.count() == 0 {
            return;
        }
        let Some(confirmation) = Confirmation::new(self.draft, None) else {
            self.notice = "Перезапустите приложение перед следующим подтверждением.".into();
            return;
        };
        self.confirmation = Some(confirmation);
        self.focus = Control::KeepEmpty;
        self.hover = None;
        self.notice = self.confirmation_description();
    }

    pub fn confirm_empty(&mut self) {
        if self.confirming_empty() && self.confirmation_current() {
            self.replace(Bindings::empty());
            self.cancel_capture();
            self.focus = Control::Empty;
        } else {
            self.cancel_capture();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_request_and_cancel_preserve_exact_draft_and_existing_undo() {
        let mut editor = Editor::new(Bindings::extended());
        editor.bind(0, super::super::CTRL | 0x79);
        let before = editor.draft.bytes();
        assert!(editor.can_undo());
        editor.request_empty();
        assert_eq!(editor.draft.bytes(), before);
        assert_eq!(editor.focus, Control::KeepEmpty);
        assert!(editor.confirming_empty() && editor.confirmation_current());
        assert!(
            editor
                .confirmation_description()
                .contains("настройки акапеллы не изменятся")
        );
        editor.cancel_capture();
        assert!(!editor.confirming_empty());
        assert_eq!(editor.draft.bytes(), before);
        assert_eq!(editor.focus, Control::Empty);
        editor.undo();
        assert_eq!(editor.draft.bytes(), Bindings::extended().bytes());
    }

    #[test]
    fn confirmed_clear_is_one_undoable_draft_change_and_never_applies_active_bindings() {
        let active = Bindings::extended();
        let mut editor = Editor::new(active);
        editor.request_empty();
        editor.confirm_empty();
        assert_eq!(editor.draft, Bindings::empty());
        assert_eq!(active, Bindings::extended());
        assert!(!editor.confirming_empty());
        assert!(editor.can_undo());
        editor.undo();
        assert_eq!(editor.draft.bytes(), active.bytes());
        assert!(!editor.can_undo());
    }

    #[test]
    fn clear_consent_cannot_cross_changed_draft_cancel_or_new_editor() {
        let mut editor = Editor::new(Bindings::default());
        editor.request_empty();
        let first = editor.confirmation_identity();
        editor.cancel_capture();
        editor.confirm_empty();
        assert_eq!(editor.draft, Bindings::default());
        editor.request_empty();
        assert_ne!(editor.confirmation_identity(), first);
        editor.draft.set(0, 0x7b).unwrap();
        let changed = editor.draft;
        assert!(!editor.confirmation_current());
        editor.confirm_empty();
        assert_eq!(editor.draft, changed);
        assert!(!editor.confirming_empty());
        let mut reopened = Editor::new(Bindings::default());
        reopened.request_empty();
        assert_ne!(reopened.confirmation_identity(), first);
        reopened.lost_focus();
        assert_eq!(reopened.draft, Bindings::default());
        assert!(!reopened.confirming_empty());
    }

    #[test]
    fn swap_review_binds_the_exact_pair_and_whole_draft_without_losing_other_keys() {
        let mut editor = Editor::new(Bindings::extended());
        let original = editor.draft;
        editor.listening = Some(0);
        editor.bind(0, 0x72);
        let first = editor.confirmation_identity();
        assert!(
            editor
                .confirmation_description()
                .contains("«Пауза и продолжение»: F3 → F2")
        );
        editor.bind(0, 0x73);
        assert_ne!(editor.confirmation_identity(), first);
        assert!(
            editor
                .confirmation_description()
                .contains("«Стоп»: F4 → F2")
        );
        assert!(
            editor
                .confirmation_description()
                .contains("Общий контекст: Студия · HUD")
        );
        editor.confirm_swap();
        assert_eq!(&editor.draft.0[..3], &[0x73, 0x72, 0x71]);
        assert_eq!(editor.draft.0[3..], original.0[3..]);
        assert_eq!(editor.focus, Control::Bind(0));
        editor.undo();
        assert_eq!(editor.draft.bytes(), original.bytes());

        editor.listening = Some(0);
        editor.bind(0, 0x72);
        editor.draft.set(2, 0x7b).unwrap();
        let changed = editor.draft;
        assert!(!editor.confirmation_current());
        editor.confirm_swap();
        assert_eq!(editor.draft, changed);
    }
}
