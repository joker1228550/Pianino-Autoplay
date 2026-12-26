use super::*;

impl Layout {
    pub(super) fn catalog_queue_draft_controls(&self, p: &Panel) -> Vec<Control> {
        let confirming = p
            .queue_draft
            .as_ref()
            .is_some_and(|draft| draft.request.is_some());
        let ready = p.downloads.available
            && p.downloads.library_available
            && !p.downloads.loading
            && !p.downloads.commands_pending
            && !confirming;
        let destination = p
            .queue_draft
            .as_ref()
            .and_then(|draft| draft.destination_name(&p.downloads))
            .is_some();
        vec![
            Control {
                hit: Hit::Stop,
                rect: self.catalog_stop_rect(),
                enabled: true,
            },
            Control {
                hit: Hit::QueueDestination,
                rect: [PAD, 204, self.w - 2 * PAD, 38],
                enabled: ready,
            },
            Control {
                hit: Hit::QueueDraftCancel,
                rect: [PAD, self.h - 48, 160, 32],
                enabled: !confirming,
            },
            Control {
                hit: Hit::QueueConfirm,
                rect: [self.w - 286, self.h - 48, 250, 32],
                enabled: ready && destination,
            },
        ]
    }
}

impl Canvas<'_> {
    pub(super) fn catalog_queue_draft(&mut self, p: &Panel) {
        let Some(draft) = &p.queue_draft else {
            return;
        };
        let w = self.layout.w;
        self.label((300, 32, w - 464), "Добавить в очередь", 17, 700, WHITE, 0);
        self.round(PAD, 78, w - 2 * PAD, 108, 10, SURFACE);
        let title = if self.layout.workspace {
            format!("Добавить в очередь · {}", draft.item.title)
        } else {
            draft.item.title.clone()
        };
        self.label(
            (
                PAD + 12,
                103,
                w - 2 * PAD - 24 - if self.layout.workspace { 124 } else { 0 },
            ),
            &title,
            17,
            700,
            WHITE,
            0,
        );
        self.label(
            (PAD + 12, 132, w - 2 * PAD - 24),
            &draft.item.id,
            12,
            500,
            CYAN,
            0,
        );
        self.label(
            (PAD + 12, 161, w - 2 * PAD - 24),
            match crate::catalog_download::provider(&draft.item.id) {
                Ok(SourceId::VirtualPiano) => {
                    "Virtual Piano · сохранить ноты и исходную HTML-страницу"
                }
                _ => "Online Sequencer · сохранить подготовленную композицию",
            },
            13,
            500,
            MUTED,
            0,
        );
        self.catalog_lines(
            "Выберите подборку. В задании сохранятся выбранная композиция и её назначение.",
            268,
            2,
            WHITE,
        );
        self.catalog_lines("Скачивание начинается отдельной кнопкой «Запустить» в очереди. Прослушивание и открытие в студии остаются самостоятельными действиями.", 322, 3, MUTED);
        if let Some(error) = &p.downloads.library_error {
            self.catalog_lines(error, self.layout.h - 100, 2, 0xff929d);
        } else if !p.note.is_empty() {
            self.catalog_lines(
                &p.note,
                self.layout.h - 100,
                2,
                if p.error { 0xff929d } else { MUTED },
            );
        }
        for control in self.layout.catalog_queue_draft_controls(p) {
            let [x, y, cw, ch] = control.rect;
            let border = if control.enabled && control.hit == p.focus {
                CYAN
            } else {
                BORDER
            };
            self.round(x, y, cw, ch, 8, border);
            self.round(x + 1, y + 1, cw - 2, ch - 2, 7, SURFACE);
            let text = match control.hit {
                Hit::Stop => "Стоп".into(),
                Hit::QueueDestination => format!(
                    "Подборка · {}  ›",
                    draft.destination_name(&p.downloads).unwrap_or("недоступна")
                ),
                Hit::QueueDraftCancel => "Назад".into(),
                Hit::QueueConfirm => "Добавить задание".into(),
                _ => continue,
            };
            self.label(
                (x + 12, y + ch / 2, cw - 24),
                &text,
                13,
                600,
                if control.enabled { WHITE } else { MUTED },
                if control.hit == Hit::QueueDestination {
                    0
                } else {
                    1
                },
            );
        }
    }
}
