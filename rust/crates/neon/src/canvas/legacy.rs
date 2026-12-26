//! Preserved legacy identities stay visible and distinct while the user
//! reviews a restoration or replacement of the current native queue.
use super::*;
use crate::accessibility::Bounds;
use crate::win::music::legacy::{Action, Pane, Phase, Tab};

const LEFT: i32 = 36;
const TOP: i32 = 154;
const STEP: i32 = 48;
const GUID_WIDTH: i32 = 356;
type Button = (Action, i32, i32, i32);

impl Layout {
    pub(crate) fn legacy_count(&self) -> usize {
        ((self.h - TOP - 142) / STEP).max(1) as usize
    }

    pub(crate) fn legacy_first(&self, pane: &Pane) -> usize {
        pane.view().first(self.legacy_count())
    }

    fn legacy_buttons(&self) -> [Button; 8] {
        use Action::*;
        let bottom = self.h - 48;
        [
            (Trash, LEFT, 94, 158),
            (Queue, 204, 94, 224),
            (Refresh, self.w - 184, 94, 148),
            (Back, LEFT, bottom, 126),
            (Prev, 172, bottom, 94),
            (Next, 276, bottom, 94),
            (Mode, 380, bottom, 144),
            (Apply, self.w - 300, bottom, 264),
        ]
    }

    pub(crate) fn legacy_enabled(&self, pane: &Pane, action: Action) -> bool {
        pane.view().enabled(action, self.legacy_count())
    }

    /// A list has one tab stop; arrows move its current row. Pointer hits
    /// still address every visible row, including a distinct duplicate ID.
    pub(crate) fn legacy_actions(&self, pane: &Pane) -> Vec<Action> {
        use Action::*;
        let mut actions = vec![Trash, Queue, Refresh];
        if !pane.rows.is_empty() {
            actions.push(Row(pane.current.min(pane.rows.len() - 1)));
        }
        actions.extend([Back, Prev, Next, Mode, Apply]);
        actions.retain(|&action| self.legacy_enabled(pane, action));
        actions
    }

    pub(crate) fn legacy_hit(&self, pane: &Pane, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        for (action, left, cy, width) in self.legacy_buttons() {
            if (left..left + width).contains(&x) && (cy - 18..cy + 18).contains(&y) {
                return self.legacy_enabled(pane, action).then_some(action);
            }
        }
        if !(LEFT..self.w - LEFT).contains(&x)
            || !(TOP..TOP + self.legacy_count() as i32 * STEP).contains(&y)
            || (y - TOP) % STEP >= STEP - 2
        {
            return None;
        }
        let index = self.legacy_first(pane) + ((y - TOP) / STEP) as usize;
        let action = if x < 80 && pane.tab == Tab::Trash {
            Action::Mark(index)
        } else {
            Action::Row(index)
        };
        self.legacy_enabled(pane, action).then_some(action)
    }

    pub(crate) fn accessible_legacy_controls(&self, pane: &Pane) -> Vec<(Action, Bounds, String)> {
        self.legacy_buttons()
            .into_iter()
            .map(|(action, x, y, width)| {
                (
                    action,
                    self.accessible_rect(x, y - 18, width, 36),
                    button_label(pane, action).into(),
                )
            })
            .collect()
    }
    pub(crate) fn accessible_legacy_tabs(&self) -> Bounds {
        self.accessible_rect(LEFT, 76, 392, 36)
    }
    pub(crate) fn accessible_legacy_list(&self) -> Bounds {
        self.accessible_rect(
            LEFT,
            TOP,
            self.w - 72,
            self.legacy_count() as i32 * STEP - 2,
        )
    }
    pub(crate) fn accessible_legacy_row(&self, pane: &Pane, index: usize, mark: bool) -> Bounds {
        let first = self.legacy_first(pane);
        if index < first || index >= (first + self.legacy_count()).min(pane.rows.len()) {
            return Bounds::default();
        }
        let (x, width) = if mark { (LEFT, 44) } else { (80, self.w - 116) };
        self.accessible_rect(x, TOP + (index - first) as i32 * STEP, width, STEP - 2)
    }
    pub(crate) fn accessible_legacy_text(
        &self,
        pane: &Pane,
    ) -> [(&'static str, Bounds, String); 3] {
        let first = self.legacy_first(pane);
        let (line, second) = hint(pane);
        [
            (
                "summary",
                self.accessible_rect(LEFT, 122, self.w - 72, 20),
                pane.summary.clone(),
            ),
            (
                "page",
                self.accessible_rect(self.w - 246, 22, 210, 20),
                if pane.rows.is_empty() {
                    String::new()
                } else {
                    format!(
                        "{}–{} из {}",
                        first + 1,
                        (first + self.legacy_count()).min(pane.rows.len()),
                        pane.rows.len()
                    )
                },
            ),
            (
                "notice",
                self.accessible_rect(LEFT, self.h - 139, self.w - 72, 40),
                if second.is_empty() {
                    line.into()
                } else {
                    format!("{line}\n{second}")
                },
            ),
        ]
    }
}

fn button_label(pane: &Pane, action: Action) -> &'static str {
    use Action::*;
    match action {
        Trash => "Корзина",
        Queue => "Сохранённая очередь",
        Refresh => "Обновить",
        Back if pane.busy() || pane.confirming() => "Отмена",
        Back => "К музыке",
        Prev => "Раньше",
        Next => "Дальше",
        Mode if pane.tab == Tab::Queue && pane.available_only => "Доступные: да",
        Mode if pane.tab == Tab::Queue => "Доступные: нет",
        Mode if pane.rows.iter().any(|row| row.eligible)
            && pane
                .rows
                .iter()
                .filter(|row| row.eligible)
                .all(|row| row.marked) =>
        {
            "Снять всё"
        }
        Mode => "Выбрать все",
        Apply if pane.confirming() => "Подтвердить",
        Apply if pane.tab == Tab::Trash => "Восстановить…",
        Apply => "Перенести очередь…",
        Row(_) | Mark(_) => "",
    }
}

fn hint(pane: &Pane) -> (&str, &str) {
    if !pane.message.is_empty() {
        return pane.message.split_once('\n').unwrap_or((&pane.message, ""));
    }
    match pane.phase {
        Phase::Loading => ("Читаем сохранённые записи…", "Esc отменит чтение."),
        Phase::Planning => (
            "Проверяем записи перед подтверждением…",
            "Esc отменит подготовку изменений.",
        ),
        Phase::Writing => ("Сохраняем изменения…", ""),
        Phase::Confirm => (
            "Проверьте состав перед подтверждением.",
            "Esc вернёт к просмотру сохранённых записей.",
        ),
        Phase::Ready if pane.tab == Tab::Trash => (
            "Выберите записи и нажмите «Восстановить…».",
            "Исходный сохранённый архив останется без изменений.",
        ),
        Phase::Ready if pane.available_only => (
            "Сохранённая очередь заменит текущую только после подтверждения.",
            "Только доступные. Порядок: «Далее», затем «В конец». Запуск — отдельно.",
        ),
        Phase::Ready => (
            "Сохранённая очередь заменит текущую только после подтверждения.",
            "Все записи должны быть доступны. Воспроизведение запускается отдельно.",
        ),
    }
}

impl Canvas<'_> {
    pub(super) fn legacy(&mut self, pane: &Pane) {
        let (w, h) = (self.layout.w, self.layout.h);
        let count = self.layout.legacy_count();
        let first = self.layout.legacy_first(pane);
        self.label(
            if self.layout.workspace {
                (440, 94, w - 636)
            } else {
                (298, 32, w - 568)
            },
            "Сохранённые записи",
            if self.layout.workspace { 14 } else { 18 },
            700,
            WHITE,
            0,
        );
        self.label((LEFT, 132, w - 72), &pane.summary, 14, 600, CYAN, 0);
        if !pane.rows.is_empty() {
            self.label(
                (w - 246, 32, 210),
                &format!(
                    "{}–{} из {}",
                    first + 1,
                    (first + count).min(pane.rows.len()),
                    pane.rows.len()
                ),
                13,
                600,
                MUTED,
                2,
            );
        }
        self.legacy_rows(pane, first, count);
        let color = if pane.error {
            0xff92a5
        } else if pane.confirming() {
            0xffce89
        } else {
            MUTED
        };
        let (first_line, second_line) = hint(pane);
        for (y, text) in [(h - 129, first_line), (h - 109, second_line)] {
            self.label((LEFT, y, w - 72), text, 14, 600, color, 0);
        }
        let keyboard = if pane.phase == Phase::Writing {
            "Сохранение выполняется…"
        } else if pane.busy() {
            "Esc   Отменить"
        } else if pane.confirming() {
            "Tab   Выбрать действие      Enter   Выполнить      Esc   Отмена"
        } else if pane.tab == Tab::Trash {
            "↑ ↓   Выбрать     Пробел   Отметить     Tab   Действия     Esc   К музыке"
        } else {
            "↑ ↓   Выбрать     PgUp / PgDn   Листать     Tab   Действия     Esc   К музыке"
        };
        self.label((LEFT, h - 88, w - 72), keyboard, 13, 600, MUTED, 0);
        self.legacy_controls(pane);
    }

    fn legacy_rows(&mut self, pane: &Pane, first: usize, count: usize) {
        let w = self.layout.w;
        if pane.rows.is_empty() {
            self.panel(LEFT, TOP, w - 72, count as i32 * STEP - 2, BORDER);
            let title = if pane.phase == Phase::Loading {
                "Читаем сохранённые записи…"
            } else if pane.error {
                "Не удалось прочитать сохранённые записи"
            } else {
                "Нет записей для просмотра"
            };
            self.label((60, TOP + 46, w - 120), title, 20, 700, WHITE, 1);
            if !pane.busy() {
                self.label(
                    (60, TOP + 84, w - 120),
                    "Выберите другой раздел или нажмите «Обновить».",
                    14,
                    600,
                    MUTED,
                    1,
                );
            }
            return;
        }
        for (slot, row) in pane.rows.iter().skip(first).take(count).enumerate() {
            let index = first + slot;
            let y = TOP + slot as i32 * STEP;
            let focus = matches!(pane.focus, Action::Row(i) | Action::Mark(i) if i == index)
                && !pane.busy()
                && !pane.confirming();
            if focus {
                self.round(LEFT - 1, y - 1, w - 70, STEP, 10, PURPLE);
            }
            self.round(
                LEFT,
                y,
                w - 72,
                STEP - 2,
                9,
                if row.marked { 0x28274b } else { SURFACE },
            );
            if pane.tab == Tab::Trash {
                self.round(
                    49,
                    y + 14,
                    18,
                    18,
                    5,
                    if row.marked { CYAN } else { BORDER },
                );
                if row.marked {
                    self.label((49, y + 23, 18), "✓", 13, 700, BG, 1);
                } else {
                    self.round(50, y + 15, 16, 16, 4, SURFACE);
                    if !row.eligible {
                        self.label((49, y + 23, 18), "−", 13, 600, MUTED, 1);
                    }
                }
            } else {
                self.label(
                    (42, y + 23, 30),
                    &(index + 1).to_string(),
                    12,
                    600,
                    MUTED,
                    2,
                );
            }
            self.label((84, y + 15, w - 338), &row.title, 15, 700, WHITE, 0);
            self.label(
                (w - 240, y + 15, 186),
                &row.status,
                13,
                600,
                if !row.eligible {
                    0xffce89
                } else if row.native_id != 0 {
                    CYAN
                } else {
                    WHITE
                },
                2,
            );
            // Reserve the whole GUID independently of title/detail length.
            // Byte-identical legacy songs are never visually collapsed.
            self.label(
                (84, y + 34, GUID_WIDTH),
                &format!("ID  {}", row.id),
                13,
                600,
                MUTED,
                0,
            );
            self.label((456, y + 34, w - 510), &row.detail, 13, 600, MUTED, 0);
        }
    }

    fn legacy_controls(&mut self, pane: &Pane) {
        for (action, x, y, width) in self.layout.legacy_buttons() {
            let enabled = self.layout.legacy_enabled(pane, action);
            let primary = enabled && action == Action::Apply;
            let chosen = matches!(action, Action::Trash) && pane.tab == Tab::Trash
                || matches!(action, Action::Queue) && pane.tab == Tab::Queue
                || action == Action::Mode && pane.tab == Tab::Queue && pane.available_only;
            if enabled && pane.focus == action {
                self.round(x - 2, y - 20, width + 4, 40, 12, PURPLE);
            }
            self.round(
                x,
                y - 18,
                width,
                36,
                10,
                if primary {
                    CYAN
                } else if chosen {
                    0x173741
                } else {
                    SURFACE
                },
            );
            self.label(
                (x + 8, y, width - 16),
                button_label(pane, action),
                14,
                700,
                if primary {
                    BG
                } else if !enabled {
                    MUTED
                } else if chosen {
                    CYAN
                } else {
                    WHITE
                },
                1,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::music::legacy::Row;

    fn fixture(tab: Tab, phase: Phase) -> Pane {
        let mut pane = Pane::fixture(tab, phase);
        pane.rows = (0..10)
            .map(|index| Row {
                id: format!("DDDDDDDDDDDDDDDDDDDDDDDDDDDDDD{index:02X}"),
                title: "Одинаковая композиция с длинным названием".into(),
                status: "В старой корзине".into(),
                detail: if tab == Tab::Queue {
                    format!("Далее · {}", index + 1)
                } else {
                    String::new()
                },
                eligible: index != 2,
                marked: index == 0,
                native_id: 0,
                state: 1,
                segment: usize::from(tab == Tab::Queue),
            })
            .collect();
        pane.can_apply = true;
        pane.focus = Action::Row(0);
        pane
    }

    #[test]
    fn legacy_geometry_preserves_ids_pages_and_frozen_confirmation_at_each_scale() {
        for dpi in [96, 120, 144, 192] {
            for (w, h, expected) in [(850, 500, 4), (880, 520, 4), (1280, 720, 8)] {
                let size = |value| value * dpi as i32 / 96;
                let layout = Layout::new(size(w), size(h), dpi);
                let mut pane = fixture(Tab::Trash, Phase::Ready);
                assert_eq!(layout.legacy_count(), expected);
                let controls = layout.legacy_buttons();
                for (i, &(action, left, cy, width)) in controls.iter().enumerate() {
                    assert!(left >= LEFT && left + width <= layout.w - LEFT);
                    assert!(cy - 20 >= 64 && cy + 20 <= layout.h - 28);
                    for &(_, other, middle, span) in controls.iter().skip(i + 1) {
                        assert!(
                            left + width + 4 <= other
                                || other + span + 4 <= left
                                || cy + 20 <= middle - 20
                                || middle + 20 <= cy - 20,
                            "control {action:?} overlaps another focus ring"
                        );
                    }
                }
                let rows_bottom = TOP + expected as i32 * STEP - 2;
                assert!(rows_bottom + 8 <= layout.h - 136);
                assert!(456 < layout.w - 54);
                let hit = |pane: &Pane, x, y| layout.legacy_hit(pane, layout.px(x), layout.px(y));
                assert_eq!(hit(&pane, 58, TOP + 23), Some(Action::Mark(0)));
                assert_eq!(hit(&pane, 58, TOP + STEP + 23), Some(Action::Mark(1)));
                assert_ne!(pane.rows[0].id, pane.rows[1].id);
                assert_eq!(pane.rows[0].title, pane.rows[1].title);
                assert_eq!(hit(&pane, 58, TOP + 2 * STEP + 23), None);
                assert_eq!(hit(&pane, 160, TOP + 2 * STEP + 23), Some(Action::Row(2)));
                assert_eq!(hit(&pane, 160, TOP + STEP - 1), None);
                pane.current = expected;
                assert_eq!(hit(&pane, 160, TOP + 15), Some(Action::Row(expected)));
                assert!(!layout.legacy_actions(&pane).contains(&Action::Row(0)));
                assert!(
                    layout
                        .legacy_actions(&pane)
                        .contains(&Action::Row(expected))
                );

                // Stale selection/can_apply must never leave a write target
                // clickable while loading, preparing or committing data.
                for phase in [
                    Phase::Loading,
                    Phase::Planning,
                    Phase::Writing,
                    Phase::Confirm,
                ] {
                    pane.phase = phase;
                    let expected_actions = match phase {
                        Phase::Loading | Phase::Planning => vec![Action::Back],
                        Phase::Writing => Vec::new(),
                        Phase::Confirm => vec![Action::Back, Action::Apply],
                        Phase::Ready => unreachable!(),
                    };
                    assert_eq!(layout.legacy_actions(&pane), expected_actions);
                    for &(action, x, cy, width) in &controls {
                        assert_eq!(
                            hit(&pane, x + width / 2, cy),
                            expected_actions.contains(&action).then_some(action)
                        );
                    }
                    assert_eq!(hit(&pane, 58, TOP + 23), None);
                    assert_eq!(hit(&pane, 160, TOP + 23), None);
                }
                pane.can_apply = false;
                assert_eq!(hit(&pane, layout.w - 168, layout.h - 48), None);
            }
        }
    }

    #[test]
    fn accessible_preserved_targets_match_hit_testing_and_keep_marks_separate_at_each_size() {
        for dpi in [96, 120, 144, 168, 192] {
            for (width, height) in [
                (880, 520),
                (1024, 640),
                (1366, 768),
                (1920, 1080),
                (3840, 2160),
            ] {
                let layout = Layout::new(width, height, dpi);
                let center = |bounds: Bounds| {
                    (
                        (bounds.x + bounds.width / 2.) as i32,
                        (bounds.y + bounds.height / 2.) as i32,
                    )
                };
                for tab in [Tab::Trash, Tab::Queue] {
                    let mut pane = fixture(tab, Phase::Ready);
                    for phase in [
                        Phase::Ready,
                        Phase::Loading,
                        Phase::Planning,
                        Phase::Confirm,
                        Phase::Writing,
                    ] {
                        pane.phase = phase;
                        for (action, bounds, _) in layout.accessible_legacy_controls(&pane) {
                            let (x, y) = center(bounds);
                            assert_eq!(
                                layout.legacy_hit(&pane, x, y),
                                layout.legacy_enabled(&pane, action).then_some(action)
                            );
                        }
                        let row = layout.accessible_legacy_row(&pane, 0, false);
                        let mark = layout.accessible_legacy_row(&pane, 0, true);
                        assert!(mark.x + mark.width <= row.x);
                        assert!(row.width > 0. && row.height > 0.);
                        let (x, y) = center(row);
                        assert_eq!(
                            layout.legacy_hit(&pane, x, y),
                            layout
                                .legacy_enabled(&pane, Action::Row(0))
                                .then_some(Action::Row(0))
                        );
                        if tab == Tab::Trash {
                            let (x, y) = center(mark);
                            assert_eq!(
                                layout.legacy_hit(&pane, x, y),
                                layout
                                    .legacy_enabled(&pane, Action::Mark(0))
                                    .then_some(Action::Mark(0))
                            );
                        }
                    }
                    pane.phase = Phase::Ready;
                    pane.current = pane.rows.len() - 1;
                    if layout.legacy_first(&pane) > 0 {
                        assert_eq!(layout.accessible_legacy_row(&pane, 0, false).width, 0.);
                    }
                    let current = layout.accessible_legacy_row(&pane, pane.current, false);
                    let (x, y) = center(current);
                    assert_eq!(
                        layout.legacy_hit(&pane, x, y),
                        Some(Action::Row(pane.current))
                    );
                }
            }
        }
    }

    fn text_fits(
        surface: &Surface,
        layout: &Layout,
        text: &str,
        font: (i32, i32),
        width: i32,
    ) -> bool {
        // Measure at the same fourfold font scale as HudFace::text, without
        // DT_END_ELLIPSIS: the last GUID digit and confirmation tail must fit.
        let handle = unsafe {
            CreateFontW(
                -((font.0 as f32 * layout.scale * 4.).round().max(16.) as i32),
                0,
                0,
                0,
                font.1,
                0,
                0,
                0,
                1,
                0,
                0,
                3,
                0,
                wide("Manrope").as_ptr(),
            )
        };
        assert_ne!(handle, 0);
        let value = wide(text);
        let mut rect = Rect::default();
        let dc = surface.bitmap.context();
        // SAFETY: the private test DIB owns this DC. Restore its previous
        // font before deleting the one used for the synchronous measurement.
        unsafe {
            let previous = SelectObject(dc, handle);
            DrawTextW(
                dc,
                value.as_ptr(),
                (value.len() - 1) as i32,
                &mut rect,
                0x400 | 0x20 | 0x800,
            );
            SelectObject(dc, previous);
            DeleteObject(handle);
        }
        rect.r <= (width as f32 * layout.scale).round() as i32 * 4
    }

    #[test]
    fn legacy_text_keeps_full_guids_and_two_line_review_at_compact_and_high_dpi_sizes() {
        for (w, h, dpi) in [
            (850, 500, 96),
            (880, 520, 96),
            (1280, 720, 96),
            (1320, 780, 144),
            (1760, 1040, 192),
        ] {
            let layout = Layout::new(w, h, dpi);
            let mut surface = Surface::new((w, h)).expect("native test DIB");
            for digit in "0123456789abcdefABCDEF".chars() {
                let id = format!("ID  {}", digit.to_string().repeat(32));
                assert!(
                    text_fits(&surface, &layout, &id, (13, 600), GUID_WIDTH),
                    "complete ID must fit at {w}x{h}/{dpi}: {id}"
                );
            }
            for (tab, review) in [
                (
                    Tab::Trash,
                    "Восстановить выбранные записи: 10000?\nСтарые ID останутся раздельными. Открытый проект и очередь сохранятся.",
                ),
                (
                    Tab::Queue,
                    "Заменить текущую очередь (10000): записей 20000, пропусков 10000?\nПорядок: «Далее», затем «В конец». Позиция 0; запуск вручную.",
                ),
            ] {
                let mut pane = fixture(tab, Phase::Confirm);
                pane.message = review.into();
                pane.summary = "Сохранено: 20000 · Доступно: 20000 · Текущая очередь: 10000 · Старый пропуск: выкл.".into();
                assert!(text_fits(
                    &surface,
                    &layout,
                    &pane.summary,
                    (14, 600),
                    layout.w - 72
                ));
                let (first, second) = hint(&pane);
                assert_eq!(format!("{first}\n{second}"), review);
                for line in [first, second] {
                    assert!(text_fits(&surface, &layout, line, (14, 600), layout.w - 72));
                }
                for phase in [Phase::Ready, Phase::Confirm, Phase::Writing] {
                    pane.phase = phase;
                    for available in [false, true] {
                        pane.available_only = available;
                        for (action, _, _, width) in layout.legacy_buttons() {
                            assert!(text_fits(
                                &surface,
                                &layout,
                                button_label(&pane, action),
                                (14, 700),
                                width - 16
                            ));
                        }
                    }
                }
                pane.phase = Phase::Confirm;
                let mut canvas = Canvas {
                    dc: surface.bitmap.context(),
                    layout: &layout,
                    bitmap: &mut surface.bitmap,
                    letters: &mut surface.letters,
                    palette: Palette::Neon,
                };
                canvas.bar(0, 0, layout.w, layout.h, BG);
                canvas.legacy(&pane);
            }
        }
    }
}
