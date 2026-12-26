//! G02.A004 requires a concrete choice before removing the current link.
//! Confirmation edits only the draft; its independent Save remains explicit.
use super::*;

impl Panel {
    pub(crate) fn removal_pending(&self) -> bool {
        self.removal_pending
    }

    pub(crate) fn removal_lines(&self) -> [String; 4] {
        [
            format!("Композиция: {}", self.title),
            self.binding.as_ref().map_or_else(String::new, |binding| {
                format!("Вокальный файл: {}", binding.path().display())
            }),
            "Будет изменена только привязка этой композиции. Аудиофайл останется на месте.".into(),
            "Чтобы сохранить отвязку, нажмите «Сохранить привязку» после подтверждения.".into(),
        ]
    }

    pub(super) fn removal_button_enabled(&self, key: usize) -> bool {
        self.removal_pending
            && !self.window_close.waiting
            && !self.has_work()
            && self.binding.is_some()
            && matches!(key, REMOVE_CONFIRM | REMOVE_CANCEL)
    }

    pub(super) fn removal_focus(&self) -> Option<usize> {
        self.removal_button_enabled(self.focus)
            .then_some(self.focus)
            .or_else(|| {
                self.removal_button_enabled(REMOVE_CANCEL)
                    .then_some(REMOVE_CANCEL)
            })
    }

    pub(super) fn removal_tab(&mut self, _reverse: bool) {
        if let Some(key) = self.removal_focus() {
            self.focus = if key == REMOVE_CANCEL {
                REMOVE_CONFIRM
            } else {
                REMOVE_CANCEL
            };
        }
    }

    pub(super) fn request_binding_removal(&mut self) {
        if self.binding.is_none() {
            return;
        }
        self.removal_pending = true;
        self.ui_owner = PANEL_OWNER.fetch_add(1, Ordering::Relaxed);
        self.focus = REMOVE_CANCEL;
        self.notice("Подтвердите отвязку только от выбранной композиции.", false);
    }

    pub(super) fn removal_command(&mut self, command: usize) {
        if command == 9 {
            self.removal_tab(false);
            return;
        }
        let command = match command {
            BACK => REMOVE_CANCEL,
            13 => self.removal_focus().unwrap_or(REMOVE_CANCEL),
            command => command,
        };
        if !self.removal_button_enabled(command) {
            return;
        }
        // A captured affirmative action belongs only to this exact visit.
        self.ui_owner = PANEL_OWNER.fetch_add(1, Ordering::Relaxed);
        self.removal_pending = false;
        if command == REMOVE_CONFIRM {
            self.binding = None;
            self.report = None;
            self.preview_status = None;
            self.preview_cue = 0;
            self.focus = SAVE_TRACK;
            self.notice(
                "Привязка убрана из черновика. Аудиофайл не изменён. Сохраните привязку, чтобы применить отвязку.",
                false,
            );
        } else {
            self.focus = REMOVE;
            self.notice(
                "Отвязка отменена. Текущая привязка сохранена в черновике.",
                false,
            );
        }
    }
}
