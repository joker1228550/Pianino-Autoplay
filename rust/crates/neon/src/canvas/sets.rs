//! A collection row selects a destination. The open filter stays visible
//! independently so that both ends of a move are clear.
use super::*;
use crate::win::music::{
    Panel, Picker,
    SetAction::{self, *},
};

const TOP: i32 = 150;
const STEP: i32 = 40;
type Button = (SetAction, i32, i32, i32, &'static str);

impl Layout {
    pub fn sets_count(&self) -> usize {
        ((self.h - TOP - 133) / STEP).max(1) as usize
    }

    fn sets_buttons(&self, sets: &Picker) -> Vec<Button> {
        // Proportional columns inside the fixed margins of the 880 px layout.
        let x = |at: i32| 36 + (at - 36) * (self.w - 72) / 808;
        let button = |a, left, right, y, label| (a, x(left), y, x(right) - x(left), label);
        let b = self.h - 48;
        if let Some(action) = sets.editing {
            return vec![
                button(Back, 36, 154, b, "Отмена"),
                button(action, 164, 315, b, "Сохранить"),
            ];
        }
        vec![
            button(Create, 36, 154, 94, "Новая пустая"),
            button(Save, 164, 337, 94, "Сохранить показанные"),
            button(Rename, 347, 487, 94, "Переименовать"),
            button(
                Delete,
                497,
                635,
                94,
                if sets.deleting {
                    "Удалить?"
                } else {
                    "Удалить"
                },
            ),
            button(Restore, 645, 844, 94, "Вернуть в подборку"),
            button(Back, 36, 154, b, "Назад"),
            button(Open, 164, 287, b, "Открыть"),
            button(AddMarked, 297, 435, b, "+ Выделенные"),
            button(AddVisible, 445, 578, b, "+ Показанные"),
            button(Move, 588, 706, b, "Перенести"),
            button(Exclude, 716, 844, b, "Исключить"),
        ]
    }

    pub(crate) fn accessible_sets(
        &self,
        p: &Panel,
        sets: &Picker,
    ) -> Vec<(SetAction, crate::accessibility::Bounds, String)> {
        let mut actions = self
            .sets_buttons(sets)
            .into_iter()
            .map(|(key, x, y, width, label)| {
                (
                    key,
                    self.accessible_rect(x, y - 18, width, 36),
                    label.into(),
                )
            })
            .collect::<Vec<_>>();
        if sets.editing.is_some() {
            actions.push((
                Name,
                self.accessible_rect(58, 192, self.w - 116, 45),
                "Название подборки".into(),
            ));
        } else {
            let count = self.sets_count();
            let first = sets.current / count * count;
            for (i, set) in p.lib.sets().iter().enumerate().skip(first).take(count) {
                actions.push((
                    Row(i),
                    self.accessible_rect(36, TOP + (i - first) as i32 * STEP, self.w - 72, 37),
                    format!("{} · композиций: {}", set.title, sets.counts[i]),
                ));
            }
        }
        actions
    }

    pub fn sets_hit(&self, p: &Panel, sets: &Picker, x: i32, y: i32) -> Option<SetAction> {
        let (x, y) = self.logical_point(x, y);
        if let Some((a, ..)) =
            self.sets_buttons(sets)
                .into_iter()
                .find(|&(_, left, cy, width, _)| {
                    (left..left + width).contains(&x) && (cy - 18..cy + 18).contains(&y)
                })
        {
            return Some(a);
        }
        if sets.editing.is_some() {
            return ((58..self.w - 58).contains(&x) && (192..237).contains(&y)).then_some(Name);
        }
        if y < TOP || !(36..self.w - 36).contains(&x) {
            return None;
        }
        let n = self.sets_count();
        let slot = ((y - TOP) / STEP) as usize;
        let i = sets.current / n * n + slot;
        (slot < n && (y - TOP) % STEP < 37 && i < p.lib.sets().len()).then_some(Row(i))
    }
}

impl Canvas<'_> {
    pub(super) fn sets(&mut self, p: &Panel, sets: &Picker) {
        let (w, h) = (self.layout.w, self.layout.h);
        let marked = p.view.marked().len();
        let shown = p.view.rows().len();
        let list = p.lib.sets();
        let selected = list.get(sets.current);
        let active = list.iter().find(|s| Some(s.id) == p.view.set);
        if !self.layout.workspace || sets.editing.is_some() || list.is_empty() {
            let heading_y = if self.layout.workspace {
                if sets.editing.is_some() { 94 } else { 130 }
            } else {
                32
            };
            self.label(
                (if self.layout.workspace { 36 } else { 298 }, heading_y, 159),
                "Подборки",
                18,
                700,
                WHITE,
                0,
            );
            self.label(
                (
                    if self.layout.workspace { 215 } else { 460 },
                    heading_y,
                    if self.layout.workspace {
                        w - 251
                    } else {
                        w - 496
                    },
                ),
                &format!("Выделено  {marked}     ·     Показано  {shown}"),
                14,
                600,
                CYAN,
                2,
            );
        }
        if let Some(op) = sets.editing {
            let name = p.name.as_deref().unwrap_or_default();
            let (title, hint) = match op {
                Save => (
                    "Сохранить показанные",
                    "В новую подборку войдут все композиции, показанные в «Моей музыке».",
                ),
                Rename => (
                    "Переименовать подборку",
                    "Названия композиций и файлы останутся без изменений.",
                ),
                _ => (
                    "Новая пустая подборка",
                    "Добавить композиции можно будет после создания подборки.",
                ),
            };
            self.panel(36, 127, w - 72, 177, PURPLE);
            self.label((58, 163, w - 116), title, 19, 700, WHITE, 0);
            self.round(
                58,
                192,
                w - 116,
                45,
                11,
                if sets.focus == Name { CYAN } else { PURPLE },
            );
            self.round(59, 193, w - 118, 43, 10, SURFACE);
            let skip = name
                .chars()
                .count()
                .saturating_sub(((w - 175) / 18) as usize);
            let text = if name.is_empty() {
                "Название подборки".to_owned()
            } else {
                let prefix = if skip > 0 { "…" } else { "" };
                format!("{prefix}{}│", name.chars().skip(skip).collect::<String>())
            };
            self.label(
                (75, 214, w - 150),
                &text,
                17,
                600,
                if name.is_empty() { MUTED } else { WHITE },
                0,
            );
            if op == Rename
                && let Some(set) = selected
            {
                self.label(
                    (58, 266, w - 116),
                    &format!("Прежнее название   ·   {}", set.title),
                    14,
                    600,
                    MUTED,
                    0,
                );
            } else {
                self.label((58, 266, w - 116), hint, 14, 600, MUTED, 0);
            }
        } else if list.is_empty() {
            self.panel(36, 148, w - 72, 150, PURPLE);
            self.label((58, 193, w - 116), "Подборок пока нет", 20, 700, WHITE, 1);
            self.label(
                (58, 244, w - 116),
                "Создайте пустую подборку или сохраните показанные композиции.",
                15,
                600,
                MUTED,
                1,
            );
        } else {
            let n = self.layout.sets_count();
            let first = sets.current / n * n;
            let end = (first + n).min(list.len());
            self.label((51, 131, 60), "№", 13, 600, MUTED, 0);
            self.label(
                (116, 131, w - 407),
                &if self.layout.workspace {
                    format!(
                        "Подборки {}–{end}/{} · выделено {marked} · показано {shown}",
                        first + 1,
                        list.len()
                    )
                } else {
                    format!("Название    {}–{} из {}", first + 1, end, list.len())
                },
                13,
                600,
                MUTED,
                0,
            );
            self.label((w - 187, 131, 130), "Композиций", 13, 600, MUTED, 2);
            for (i, s) in list.iter().enumerate().take(end).skip(first) {
                let y = TOP + (i - first) as i32 * STEP;
                let current = sets.current == i;
                if sets.focus == Row(i) {
                    self.round(35, y - 1, w - 70, 39, 11, PURPLE);
                }
                self.round(
                    36,
                    y,
                    w - 72,
                    37,
                    10,
                    if current { 0x29274d } else { SURFACE },
                );
                self.label((51, y + 19, 60), &(i + 1).to_string(), 14, 600, MUTED, 0);
                self.label(
                    (116, y + 19, w - 411),
                    &s.title,
                    15,
                    if current { 700 } else { 600 },
                    WHITE,
                    0,
                );
                if Some(s.id) == p.view.set {
                    self.round(39, y + 6, 4, 25, 2, CYAN);
                    self.label((w - 283, y + 19, 93), "Открыта", 14, 700, CYAN, 1);
                }
                self.label(
                    (w - 187, y + 19, 130),
                    &sets.counts[i].to_string(),
                    14,
                    600,
                    if current { WHITE } else { MUTED },
                    2,
                );
            }
        }
        let filter = active.map(|s| format!("Открыта в «Моей музыке»   ·   {}", s.title));
        self.label(
            (36, h - 119, w - 72),
            filter.as_deref().unwrap_or("Фильтр по подборке выключен"),
            14,
            600,
            if active.is_some() { CYAN } else { MUTED },
            0,
        );
        let (message, color) = if !p.message.is_empty() {
            (
                p.message.as_str(),
                if p.error {
                    0xff92a5
                } else if sets.deleting {
                    0xffce89
                } else {
                    CYAN
                },
            )
        } else if sets.editing.is_some() {
            (
                "До 64 символов. Enter сохраняет название, Esc отменяет ввод.",
                MUTED,
            )
        } else if sets.deleting {
            (
                "Нажмите «Удалить?» ещё раз. Композиции останутся в «Моей музыке».",
                0xffce89,
            )
        } else {
            let tip = match sets.focus {
                Restore => "Отменить последнее исключение или перенос композиций.",
                Exclude => {
                    "Выберите открытую подборку, чтобы исключить из неё выделенные композиции."
                }
                Move => {
                    "Выберите другую подборку, чтобы перенести в неё выделенные композиции из открытой."
                }
                AddMarked => "Добавить в выбранную подборку только выделенные композиции.",
                AddVisible => "Добавить в выбранную подборку все показанные композиции.",
                Delete => "Удалится только подборка. Все композиции останутся в «Моей музыке».",
                _ => "↑ ↓   Выбор     Enter   Открыть подборку     Esc   Назад",
            };
            (tip, MUTED)
        };
        self.label((36, h - 91, w - 72), message, 14, 600, color, 0);
        for (a, x, y, width, label) in self.layout.sets_buttons(sets) {
            let enabled = p.set_enabled(a);
            let primary =
                enabled && (sets.editing == Some(a) || a == Open || a == Create && list.is_empty());
            let confirm = a == Delete && sets.deleting;
            if sets.focus == a || confirm {
                self.round(
                    x - 2,
                    y - 20,
                    width + 4,
                    40,
                    12,
                    if confirm { 0xffce89 } else { PURPLE },
                );
            }
            self.cta(x, y - 18, width, 36, primary);
            let ink = if primary {
                BG
            } else if confirm {
                0xffce89
            } else if enabled {
                WHITE
            } else {
                MUTED
            };
            self.label(
                (x + 3, y, width - 6),
                label,
                if a == Save && sets.editing.is_none() {
                    13
                } else {
                    14
                },
                700,
                ink,
                1,
            );
        }
    }
}
