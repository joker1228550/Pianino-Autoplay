//! The index and its base order stay separate from the current visible slice.
use super::*;
use crate::win::music::{
    Action::{self, *},
    Card, Panel,
};
mod context;
const TOP: i32 = 150;
const HEIGHT: i32 = 40;
type Button = (Action, i32, i32, i32, &'static str);

fn button_at(buttons: &[Button], x: i32, y: i32) -> Option<Action> {
    buttons
        .iter()
        .find(|&&(a, left, cy, width, _)| {
            (left..left + width).contains(&x)
                && (y - cy).abs()
                    <= if matches!(a, All | Reset | Details | Review | Preserved | Arrange) {
                        12
                    } else {
                        18
                    }
        })
        .map(|b| b.0)
}

impl Layout {
    pub(super) fn music_pos(&self) -> (i32, i32) {
        let super::game::Button(_, x, y, _, _) = self.studio_nav_button(3);
        (x, y)
    }
    pub fn music_entry_hit(&self, x: i32, y: i32) -> bool {
        if self.workspace {
            return false;
        }
        let (x, y) = self.logical_point(x, y);
        let super::game::Button(_, l, t, w, h) = self.studio_nav_button(3);
        (l..l + w).contains(&x) && (t..t + h).contains(&y)
    }
    pub fn music_count(&self) -> usize {
        ((self.h - self.music_top() - 118) / HEIGHT).max(1) as usize
    }
    pub(super) fn music_top(&self) -> i32 {
        TOP + if self.workspace { 48 } else { 0 }
    }
    fn music_header_buttons(&self, arranging: bool, saving: bool) -> Vec<Button> {
        // Keep every header action beyond the shared brand/bell/divider.
        // Both rows fit the 850 px logical minimum, with room for focus rings.
        let mut buttons = vec![(Session, 284, 32, 71, "Сеанс")];
        if arranging {
            buttons.extend([
                (Duplicates, 365, 32, 183, "Одинаковые партии"),
                (Locate, 558, 32, 120, "Найти файл…"),
                (
                    SaveStudio,
                    688,
                    32,
                    self.w - 724,
                    if saving {
                        "Подтвердить"
                    } else {
                        "Из студии…"
                    },
                ),
            ]);
        } else {
            buttons.extend([
                (Insert, 365, 32, 118, "Следующими"),
                (Append, 493, 32, 86, "В конец"),
                (Archive, 589, 32, 65, "ZIP…"),
                (Queue, self.w - 186, 32, 150, "Очередь"),
            ]);
        }
        if self.workspace {
            for (action, x, y, width, _) in &mut buttons {
                *y = 94;
                if *action != Queue {
                    *x -= 248;
                }
                if *action == SaveStudio {
                    *width = self.w - 36 - *x;
                }
            }
        }
        buttons
    }
    pub(super) fn music_buttons(&self, p: &Panel) -> Vec<Button> {
        let (w, b) = (self.w, self.h - 48);
        if p.name.is_some() {
            return vec![
                (Back, 36, b, 113, "Отмена"),
                (Name, 269, b, 122, "Сохранить"),
            ];
        }
        let arranging = p.arranging && !p.busy();
        let mut buttons = self.music_header_buttons(arranging, p.saving());
        buttons.extend([
            (Add, 36, 94, 94, "Файлы…"),
            (Folder, 140, 94, 94, "Папка…"),
            (
                All,
                36,
                130,
                192,
                if p.view.all_marked() {
                    "Снять выделение"
                } else {
                    "Выбрать показанные"
                },
            ),
            (Reset, 245, 130, 167, "Сбросить фильтры"),
            (Details, 424, 130, 138, "Сведения…"),
            (Review, 572, 130, 153, "На проверку"),
            (Arrange, 730, 130, w - 766, "Действия…"),
            (Search, 244, 94, w - 723, "Найти музыку"),
            (Sets, w - 469, 94, 120, "Подборки"),
            (Starred, w - 339, 94, 148, "Избранное"),
            (
                Sort,
                w - 181,
                94,
                145,
                if p.view.alphabetical {
                    "По алфавиту"
                } else {
                    "По порядку"
                },
            ),
            (
                Back,
                36,
                b,
                99,
                if p.busy() {
                    "Отменить"
                } else {
                    "Назад"
                },
            ),
            (Favorite, 144, b, 117, "Избранное"),
            (Name, 270, b, 115, "Название"),
            (
                Remove,
                394,
                b,
                113,
                if p.removing() {
                    "Убрать?"
                } else {
                    "Убрать"
                },
            ),
            (Undo, 516, b, 119, "Вернуть"),
            (
                Open,
                644,
                b,
                w - 680,
                if p.changed() {
                    "Обновить и открыть"
                } else {
                    "Открыть"
                },
            ),
        ]);
        if arranging {
            buttons.retain(|btn| btn.2 != b);
            if let Some(button) = buttons.iter_mut().find(|b| b.0 == Review) {
                *button = (Preserved, 572, 130, 153, "Сохранённое…");
            }
            buttons.extend([
                (Back, 36, b, 126, "К списку"),
                (Up, 172, b, 118, "Выше"),
                (Down, 300, b, 118, "Ниже"),
                (
                    Clear,
                    428,
                    b,
                    197,
                    if p.clearing() {
                        "Подтвердить"
                    } else {
                        "Очистить список…"
                    },
                ),
                (Restore, 635, b, w - 671, "Вернуть"),
            ]);
        }
        if self.workspace {
            for (_, _, y, _, _) in buttons.iter_mut().skip(if arranging { 4 } else { 5 }) {
                if matches!(*y, 94 | 130) {
                    *y += 48;
                }
            }
        }
        buttons
    }
    pub fn music_hit(&self, p: &Panel, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        if let Some(action) = button_at(&self.music_buttons(p), x, y) {
            return Some(action);
        }
        if p.name.is_some() || y < self.music_top() || !(36..self.w - 36).contains(&x) {
            return None;
        }
        let n = self.music_count();
        let row = ((y - self.music_top()) / HEIGHT) as usize;
        let i = p.view.first_row(n) + row;
        (row < n && i < p.view.rows().len()).then_some(if x < 80 {
            Mark(i)
        } else if x < 117 {
            Cover(i)
        } else {
            Row(i)
        })
    }
}
fn tail(text: &str, n: usize) -> String {
    let skipped = text.chars().count().saturating_sub(n);
    if skipped == 0 {
        text.to_owned()
    } else {
        format!("…{}", text.chars().skip(skipped).collect::<String>())
    }
}
impl Layout {
    fn detail_buttons(&self, card: &Card) -> Vec<Button> {
        let y = self.h - 48;
        if let Some(op) = card.editing {
            return vec![
                (Back, 36, y, 123, "Отмена ввода"),
                (op, 169, y, 180, "В черновик"),
            ];
        }
        let action_y = y - 50;
        vec![
            (
                Back,
                36,
                y,
                123,
                if card.draft.dirty() {
                    "Отмена"
                } else {
                    "К списку"
                },
            ),
            (SaveDetails, 169, y, 220, "Сохранить сведения"),
            (CoverDetails, 399, y, 167, "Обложка…"),
            (TagAdd, 36, action_y, 150, "Добавить теги"),
            (TagRemove, 196, action_y, 150, "Убрать теги"),
            (TagReplace, 356, action_y, 150, "Заменить теги"),
            (
                Number,
                516,
                action_y,
                140,
                if card.ids.len() == 1 {
                    "Название"
                } else {
                    "Нумеровать"
                },
            ),
            (
                Verified,
                666,
                action_y,
                self.w - 702,
                if card.all_checked {
                    "На проверку"
                } else {
                    "Проверено"
                },
            ),
        ]
    }
    pub(crate) fn accessible_details(
        &self,
        card: &Card,
    ) -> Vec<super::accessibility::Area<Action>> {
        let mut controls: Vec<_> = self
            .detail_buttons(card)
            .into_iter()
            .map(|(action, x, y, width, label)| {
                (
                    action,
                    self.accessible_rect(x, y - 18, width, 36),
                    label.into(),
                )
            })
            .collect();
        if card.editing.is_some() {
            controls.push((
                Name,
                self.accessible_rect(58, 269, self.w - 116, 44),
                "Черновик сведений".into(),
            ));
        }
        controls
    }
    pub(crate) fn accessible_detail_summary(&self) -> crate::accessibility::Bounds {
        self.accessible_rect(36, 84, self.w - 72, 121)
    }
    pub fn detail_hit(&self, card: &Card, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        if card.editing.is_some() && (58..self.w - 58).contains(&x) && (269..313).contains(&y) {
            return Some(Name);
        }
        self.detail_buttons(card)
            .into_iter()
            .find(|&(_, left, center, width, _)| {
                (left..left + width).contains(&x) && (y - center).abs() <= 18
            })
            .map(|button| button.0)
    }
}
impl Canvas<'_> {
    pub(super) fn music_entry(&mut self, app: &App) {
        let super::game::Button(_, x, y, w, h) = self.layout.studio_nav_button(3);
        if app.focus == Some(9) {
            self.round(x - 2, y - 2, w + 4, h + 4, 12, PURPLE);
        }
        self.round(x, y, w, h, 10, 0x173741);
        self.label((x, y + h / 2, w), "Плейлист", 13, 700, CYAN, 1)
    }
    fn music_rows(&mut self, p: &Panel) {
        let (w, h) = (self.layout.w, self.layout.h);
        let top = self.layout.music_top();
        let n = self.layout.music_count();
        let view = &p.view;
        let first = view.first_row(n);
        let total = view.rows().len();
        if total == 0 {
            self.panel(36, top, w - 72, 177, PURPLE);
            let (a, b) = if p.lib.songs().is_empty() {
                (
                    "Добавьте первую композицию",
                    "Выберите файлы или папку либо перетащите их сюда. Форматы — MIDI, TXT, .autoplay и .pianino.",
                )
            } else {
                (
                    "Совпадений нет",
                    "Измените запрос или нажмите «Сбросить фильтры».",
                )
            };
            self.label((60, top + 47, w - 120), a, 21, 700, WHITE, 1);
            self.label((60, top + 92, w - 120), b, 14, 600, MUTED, 1);
            return;
        }
        for i in first..(first + n).min(total) {
            let s = view.song(&p.lib, i).unwrap();
            let y = top + (i - first) as i32 * HEIGHT;
            let selected = view.marked().contains(&s.id);
            if p.focus == Row(i) {
                self.round(35, y - 1, w - 70, 39, 11, PURPLE);
            }
            self.round(
                36,
                y,
                w - 72,
                37,
                10,
                if selected { 0x28274b } else { SURFACE },
            );
            self.cover_tile(p, s.id, i, y, selected);
            self.round(49, y + 10, 18, 18, 5, if selected { CYAN } else { BORDER });
            if selected {
                self.label((49, y + 19, 18), "✓", 13, 700, BG, 1)
            } else {
                self.round(50, y + 11, 16, 16, 4, SURFACE);
            }
            self.label(
                (125, y + 12, w - 472),
                &s.title,
                15,
                if selected { 700 } else { 600 },
                WHITE,
                0,
            );
            let information = p.row_information.information(s);
            self.label(
                (w - 337, y + 12, 139),
                &information.duration(),
                13,
                600,
                MUTED,
                2,
            );
            self.label(
                (w - 188, y + 12, 65),
                crate::library_rows::format(s),
                13,
                600,
                CYAN,
                2,
            );
            let file = s.path.file_name().unwrap_or_default().to_string_lossy();
            self.label((125, y + 28, w / 2 - 133), &file, 12, 500, MUTED, 0);
            let labels = crate::library_rows::tags(p.lib.tags(s.id));
            let detail = if information.warning() {
                format!("{} · {labels}", information.source())
            } else {
                labels
            };
            self.label(
                (w / 2 + 5, y + 28, w / 2 - 128),
                &detail,
                12,
                500,
                if information.warning() {
                    0xffce89
                } else {
                    MUTED
                },
                0,
            );
            if p.lib.checked(s.id) {
                self.label((w - 116, y + 19, 29), "✓", 17, 700, CYAN, 1);
            }
            if s.favorite {
                self.label((w - 89, y + 19, 40), "★", 17, 700, 0xffce89, 1);
            }
        }
        self.label(
            (36, h - 112, 248),
            &format!(
                "{} / {total}     ·     Выбрано  {}",
                view.current + 1,
                view.marked().len()
            ),
            13,
            600,
            CYAN,
            0,
        );
        if let Some(song) = view.song(&p.lib, view.current) {
            self.label(
                (289, h - 112, w - 325),
                &tail(&song.path.to_string_lossy(), ((w - 330) / 10) as usize),
                13,
                600,
                MUTED,
                0,
            );
        }
    }
    pub(super) fn music(&mut self, p: &Panel) {
        if let Some(pane) = &p.legacy {
            self.legacy(pane);
            return;
        }
        if let Some(e) = &p.art.editor {
            self.cover_editor(p, e);
            return;
        }
        let (w, h) = (self.layout.w, self.layout.h);
        if let Some(r) = &p.resume {
            self.resume(r);
            return;
        }
        if let Some(a) = &p.audit {
            self.audit(a);
            return;
        }
        if let Some(transfer) = &p.transfer {
            self.transfer(transfer);
            return;
        }
        if let Some(sets) = &p.picker {
            self.sets(p, sets);
            return;
        }
        if let Some(card) = &p.card {
            self.details(p, card);
            return;
        }
        if p.deck.open {
            self.playlist(p);
            return;
        }
        if p.name.is_some() {
            self.label((298, 32, w - 334), "Моя музыка", 18, 700, WHITE, 0);
        }
        if let Some(name) = &p.name {
            self.panel(36, 127, w - 72, 169, PURPLE);
            self.label(
                (60, 164, w - 120),
                "Новое название композиции",
                18,
                700,
                WHITE,
                0,
            );
            self.round(58, 191, w - 116, 45, 11, CYAN);
            self.round(59, 192, w - 118, 43, 10, SURFACE);
            let field = tail(name, ((w - 175) / 18) as usize);
            self.label((77, 213, w - 154), &format!("{field}│"), 17, 600, WHITE, 0);
            self.label(
                (60, 263, w - 120),
                "Изменится только название в списке. Исходный файл сохранит своё имя.",
                15,
                600,
                MUTED,
                0,
            );
        } else {
            self.music_rows(p);
        }
        let active_set = p
            .lib
            .sets()
            .iter()
            .find(|s| Some(s.id) == p.view.set)
            .map(|s| {
                format!(
                    "Подборка   ·   {}     /     Показано  {}",
                    s.title,
                    p.view.rows().len()
                )
            });
        let status;
        let (tip, ink) = if let Some((done, total)) = p.progress() {
            status = if total == 0 {
                "Собираем список файлов. Esc отменяет добавление.".to_owned()
            } else {
                format!(
                    "Проверено файлов  {done} из {total}     ·     Esc отменяет добавление всей группы"
                )
            };
            (status.as_str(), CYAN)
        } else if !p.message.is_empty() {
            (
                p.message.as_str(),
                if p.error {
                    0xff92a5
                } else if p.removing() || p.clearing() || p.saving() {
                    0xffce89
                } else {
                    CYAN
                },
            )
        } else if p.name.is_some() {
            ("Enter сохраняет название, Esc отменяет ввод.", MUTED)
        } else if p.arranging
            && (p.view.favorites
                || p.view.unchecked
                || p.view.alphabetical
                || !p.view.query.is_empty())
        {
            (
                "Для перестановки отключите фильтры и сортировку по алфавиту.",
                MUTED,
            )
        } else if matches!(p.focus, Cover(_)) {
            (
                "Enter   Изменить обложку      Tab   Следующее действие      Esc   Назад",
                CYAN,
            )
        } else if let Some(title) = &active_set {
            (title.as_str(), CYAN)
        } else if p.arranging {
            (
                "Выберите одну композицию для перемещения. Очистка затронет весь показанный список.",
                MUTED,
            )
        } else {
            (
                "Пробел   Выделить      Shift + ↑ ↓   Диапазон      Enter   Открыть      Esc   Назад",
                MUTED,
            )
        };
        self.label((36, h - 91, w - 72), tip, 14, 600, ink, 0);
        for (a, x, y, width, label) in self.layout.music_buttons(p) {
            if matches!(a, All | Reset | Details | Review | Preserved | Arrange) {
                let enabled = match a {
                    All => !p.view.rows().is_empty(),
                    Details => !p.view.marked().is_empty(),
                    Review => !p.lib.songs().is_empty(),
                    Arrange | Preserved => true,
                    _ => {
                        p.view.set.is_some()
                            || p.view.favorites
                            || p.view.unchecked
                            || !p.view.query.is_empty()
                    }
                };
                if p.focus == a {
                    self.round(x, y - 12, width, 24, 7, 0x333051);
                }
                let active = a == Review && p.view.unchecked || a == Arrange && p.arranging;
                if active {
                    self.round(x + 2, y - 10, width - 4, 20, 6, CYAN);
                }
                let color = if active {
                    BG
                } else if enabled {
                    CYAN
                } else {
                    MUTED
                };
                if a == All {
                    let selected = p.view.all_marked();
                    self.round(
                        x + 13,
                        y - 9,
                        18,
                        18,
                        5,
                        if selected { CYAN } else { BORDER },
                    );
                    if selected {
                        self.label((x + 13, y, 18), "✓", 13, 700, BG, 1);
                    } else {
                        self.round(x + 14, y - 8, 16, 16, 4, SURFACE);
                    }
                    self.label((x + 42, y, width - 42), label, 13, 600, color, 0);
                } else {
                    self.label((x, y, width), label, 13, 600, color, 1);
                }
                continue;
            }
            let active = a == Sets && p.view.set.is_some()
                || a == Starred && p.view.favorites
                || a == Sort && p.view.alphabetical;
            let primary = a == Open && p.view.marked().len() == 1 || a == Name && p.name.is_some();
            let warning = a == Remove && p.removing()
                || a == Clear && p.clearing()
                || a == SaveStudio && p.saving();
            if p.focus == a || active || warning {
                self.round(
                    x - 2,
                    y - 20,
                    width + 4,
                    40,
                    12,
                    if warning {
                        0xffce89
                    } else if active {
                        CYAN
                    } else {
                        PURPLE
                    },
                )
            }
            self.cta(x, y - 18, width, 36, primary);
            if a == Search {
                let mut text = tail(&p.view.query, ((width - 40) / 15) as usize);
                if p.focus == Search {
                    text.push('│')
                }
                self.label(
                    (x + 14, y, width - 28),
                    if text.is_empty() { label } else { &text },
                    14,
                    600,
                    if text.is_empty() { MUTED } else { WHITE },
                    0,
                );
            } else {
                let disabled = (a == Undo && !p.lib.can_undo())
                    || (a == Restore && !p.restorable())
                    || (a == Open && !primary);
                let label = if a == Queue {
                    format!("Очередь  {}", p.deck.queue.items.len())
                } else if a == Starred {
                    format!("Избранное  {}", p.favorite_count)
                } else {
                    label.into()
                };
                self.label(
                    (x + 2, y, width - 4),
                    &label,
                    if p.changed() && a == Open { 13 } else { 14 },
                    700,
                    if primary {
                        BG
                    } else if disabled {
                        MUTED
                    } else if active {
                        CYAN
                    } else {
                        WHITE
                    },
                    1,
                );
            }
        }
        self.music_context(p);
    }
}

impl Canvas<'_> {
    fn details(&mut self, p: &Panel, c: &Card) {
        let (w, h) = (self.layout.w, self.layout.h);
        let n = c.ids.len();
        let first = c.draft.title(c.ids[0]).unwrap_or_default();
        let last = c.draft.title(*c.ids.last().unwrap()).unwrap_or_default();
        let single = n == 1;
        self.label((298, 32, w - 540), "Сведения", 18, 700, WHITE, 0);
        self.label(
            (w - 232, 32, 196),
            &format!("Выбрано  {n}"),
            15,
            600,
            CYAN,
            2,
        );
        self.panel(36, 84, w - 72, 121, PURPLE);
        let title = if self.layout.workspace {
            format!("Сведения · {first}")
        } else {
            first.into()
        };
        self.label((58, 111, w - 312), &title, 19, 700, WHITE, 0);
        let status = if single {
            if c.all_checked {
                "Проверено"
            } else {
                "На проверку"
            }
            .to_owned()
        } else {
            format!("Проверено  {} из {n}", c.checked_count)
        };
        self.label(
            (w - 248, 111, 190),
            &status,
            14,
            700,
            if c.all_checked { CYAN } else { MUTED },
            2,
        );
        if single {
            self.label(
                (58, 146, w - 116),
                &tail(&c.source_path.to_string_lossy(), ((w - 120) / 10) as usize),
                14,
                600,
                MUTED,
                0,
            );
            let hash = c
                .source_digest
                .iter()
                .map(|v| format!("{v:02x}"))
                .collect::<String>();
            self.label(
                (58, 178, w - 116),
                &format!("SHA-256   {hash}"),
                13,
                600,
                MUTED,
                0,
            );
        } else {
            self.label(
                (58, 146, w - 116),
                &format!("Последняя в группе   ·   {last}"),
                15,
                600,
                WHITE,
                0,
            );
            self.label(
                (58, 178, w - 116),
                "Порядок совпадает со списком. Изменения затронут только выделенные композиции.",
                14,
                600,
                MUTED,
                0,
            );
        }
        self.panel(36, 219, w - 72, h - 338, CYAN);
        let x = 58;
        let width = w - 2 * x;
        if let (Some(op), Some(text)) = (c.editing, p.name.as_deref()) {
            let (what, hint) = match op {
                Number if single => ("Новое название", "Имя исходного файла останется прежним."),
                Number => (
                    "Общее название группы",
                    "К названию каждой композиции добавится её номер в порядке выделенных строк.",
                ),
                TagRemove => (
                    "Убрать теги",
                    "Перечислите теги через запятую. Остальные теги сохранятся.",
                ),
                TagReplace => (
                    "Заменить все теги",
                    "Разделяйте теги запятыми. Пустая строка удалит все теги у выбранных композиций.",
                ),
                _ => (
                    "Добавить теги",
                    "Разделяйте теги запятыми. До 16 тегов на композицию, до 32 символов в каждом.",
                ),
            };
            self.label((x, 246, width), what, 18, 700, WHITE, 0);
            self.round(
                x,
                269,
                width,
                44,
                10,
                if p.focus == Name { CYAN } else { MUTED },
            );
            self.round(x + 1, 270, width - 2, 42, 9, SURFACE);
            let field = tail(text, ((width - 54) / 18) as usize);
            self.label(
                (x + 14, 291, width - 28),
                &format!("{field}{}", if p.focus == Name { "│" } else { "" }),
                17,
                600,
                WHITE,
                0,
            );
            self.label((x, 341, width), hint, 14, 600, MUTED, 0);
            if op == Number && !single && !text.trim().is_empty() {
                let digits = n.to_string().len().max(2);
                let name = text.trim();
                self.label(
                    (x, 373, width),
                    &format!("{name} {:0digits$}    …    {name} {n:0digits$}", 1),
                    15,
                    600,
                    CYAN,
                    0,
                );
            } else if op != Number {
                self.label(
                    (x, 373, width),
                    &format!(
                        "Сейчас   ·   {}",
                        if c.common_tags.is_empty() {
                            "—".into()
                        } else {
                            c.common_tags.join(", ")
                        }
                    ),
                    14,
                    600,
                    CYAN,
                    0,
                );
            }
        } else {
            self.label(
                (x, 247, width),
                if single {
                    "Теги"
                } else {
                    "Общие теги"
                },
                18,
                700,
                WHITE,
                0,
            );
            if c.common_tags.is_empty() {
                self.label(
                    (x, 291, width),
                    if single {
                        "Тегов пока нет"
                    } else {
                        "У выбранных композиций нет общих тегов"
                    },
                    16,
                    600,
                    MUTED,
                    0,
                );
            } else {
                let total = c.common_tags.len().div_ceil(4);
                if total > 1 {
                    self.label(
                        (x + 180, 247, width - 180),
                        &format!("↑ ↓   Страница {} из {total}", c.tag_page + 1),
                        14,
                        600,
                        MUTED,
                        2,
                    );
                }
                for (i, tag) in c
                    .common_tags
                    .iter()
                    .skip(4 * c.tag_page)
                    .take(4)
                    .enumerate()
                {
                    self.label((x, 280 + (i as i32) * 25, width), tag, 15, 600, CYAN, 0);
                }
            }
        }
        let tip = if !p.message.is_empty() {
            p.message.as_str()
        } else if c.editing.is_some() {
            "Enter   Добавить в черновик      Esc   Отменить ввод"
        } else {
            "Изменения применятся вместе по кнопке «Сохранить сведения». Esc отменяет черновик."
        };
        self.label(
            (36, h - if c.editing.is_some() { 91 } else { 147 }, w - 72),
            tip,
            14,
            600,
            if p.error { 0xff92a5 } else { MUTED },
            0,
        );
        for (a, x, y, width, label) in self.layout.detail_buttons(c) {
            let primary = Some(a) == c.editing || a == SaveDetails;
            let enabled = p.detail_enabled(a);
            if p.focus == a {
                self.round(x - 2, y - 20, width + 4, 40, 12, PURPLE);
            }
            self.cta(x, y - 18, width, 36, primary);
            self.label(
                (x + 3, y, width - 6),
                label,
                14,
                700,
                if !enabled {
                    MUTED
                } else if primary {
                    BG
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
    #[test]
    fn r2_library_actions_and_partial_cover_paint_share_the_content_rows() {
        for (w, h) in [(880, 520), (1096, 720), (1400, 821)] {
            let mut l = Layout::new(w, h, 96);
            l.workspace = true;
            for arranging in [false, true] {
                let buttons = l.music_header_buttons(arranging, false);
                for (i, &(action, x, y, width, _)) in buttons.iter().enumerate() {
                    assert!(y - 20 > 64 && y + 20 < 142 - 18);
                    assert!(x >= 36 && x + width <= l.w - 36 && width >= 65);
                    assert_eq!(button_at(&buttons, x + width / 2, y), Some(action));
                    assert!(!l.notification_bell_hit(l.xpx(x + width / 2), l.px(y), false));
                    for &(_, next, _, span, _) in buttons.iter().skip(i + 1) {
                        assert!(x + width + 4 <= next || next + span + 4 <= x);
                    }
                }
            }
            assert_eq!(l.music_top(), 198);
            assert_eq!(l.accessible_music_list().y, f64::from(l.px(l.music_top())));
            assert!(l.cover_region(0).t >= l.px(l.music_top()));
            assert!(l.music_top() + l.music_count() as i32 * HEIGHT <= l.h - 118);
        }
    }

    #[test]
    fn library_header_actions_and_notifications_remain_separate_at_each_scale() {
        for (width, height) in [
            (850, 500),
            (880, 554),
            (960, 600),
            (1024, 640),
            (1280, 720),
            (1920, 1080),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 168, 192, 240] {
                let layout = Layout::new(width, height, dpi);
                let (bell_x, bell_y, bell_w, bell_h) = layout.notification_bell_rect(false);
                for arranging in [false, true] {
                    for saving in [false, true] {
                        let buttons = layout.music_header_buttons(arranging, saving);
                        let expected: &[_] = if arranging {
                            &[Session, Duplicates, Locate, SaveStudio]
                        } else {
                            &[Session, Insert, Append, Archive, Queue]
                        };
                        assert_eq!(buttons.iter().map(|b| b.0).collect::<Vec<_>>(), expected);
                        let hit = |x, y| {
                            let (x, y) = layout.logical_point(x, y);
                            button_at(&buttons, x, y)
                        };
                        for (i, &(action, x, y, span, _)) in buttons.iter().enumerate() {
                            assert!(x - 2 >= bell_x + bell_w + 4);
                            assert!(x + span + 2 <= layout.w - 34 && span >= 65);
                            assert!(y - 20 >= 0 && y + 20 < 63);
                            for &(_, other_x, _, other_w, _) in buttons.iter().skip(i + 1) {
                                assert!(
                                    x + span + 4 <= other_x || other_x + other_w + 4 <= x,
                                    "{action:?} overlaps another header focus ring"
                                );
                            }
                            let (cx, cy) = (layout.px(x + span / 2), layout.px(y));
                            assert_eq!(hit(cx, cy), Some(action));
                            assert!(!layout.notification_bell_hit(cx, cy, false));
                        }
                        let bell_center = (
                            layout.px(bell_x + bell_w / 2),
                            layout.px(bell_y + bell_h / 2),
                        );
                        assert!(layout.notification_bell_hit(bell_center.0, bell_center.1, false));
                        assert_eq!(hit(bell_center.0, bell_center.1), None);
                        for x in 0..width {
                            let y = layout.px(32);
                            assert!(
                                !layout.notification_bell_hit(x, y, false) || hit(x, y).is_none(),
                                "header click is intercepted at {width}x{height}, DPI {dpi}"
                            );
                        }
                    }
                }
            }
        }
    }
}
