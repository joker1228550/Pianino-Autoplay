//! R2 header and learning routes share geometry with mouse and UI Automation.
use super::*;
use crate::win::studio_mode;
use pianino_neon::studio_navigation::{self as navigation, Action};

impl Layout {
    pub(super) fn studio_inset(&self) -> i32 {
        if self.r2_studio {
            navigation::STUDIO_INSET
        } else {
            0
        }
    }

    pub fn studio_header_hit(&self, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        navigation::header(self.w)
            .into_iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(action, _)| action)
    }

    pub fn accessible_studio_header(&self) -> Vec<(Action, crate::accessibility::Bounds)> {
        navigation::header(self.w)
            .into_iter()
            .map(|(action, r)| (action, self.accessible_rect(r.x, r.y, r.width, r.height)))
            .collect()
    }

    pub fn navigation_hit(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = self.logical_point(x, y);
        (0..8).find(|&index| navigation::section_rect(self.h, index).contains(x, y))
    }

    pub fn accessible_navigation(&self) -> Vec<(usize, crate::accessibility::Bounds, String)> {
        navigation::SECTIONS
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let r = navigation::section_rect(self.h, index);
                (
                    index,
                    self.accessible_rect(r.x, r.y, r.width, r.height),
                    (*name).into(),
                )
            })
            .collect()
    }

    fn learning_buttons(&self) -> [reflow::Rect; 8] {
        let left = 220;
        let width = self.w - left - 32;
        let half = (width - 12) / 2;
        let top = 150;
        std::array::from_fn(|i| {
            if i == 6 {
                reflow::Rect::new(left, self.h - 89, width, 38)
            } else if i == 7 {
                reflow::Rect::new(left, (self.h - 172).min(348), width, 36)
            } else {
                reflow::Rect::new(
                    left + (i % 2) as i32 * (half + 12),
                    top + (i / 2) as i32 * 58,
                    half,
                    46,
                )
            }
        })
    }

    pub fn learning_hit(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = self.logical_point(x, y);
        self.learning_buttons()
            .iter()
            .position(|r| r.contains(x, y))
    }

    pub fn accessible_learning(&self) -> Vec<(usize, crate::accessibility::Bounds, String)> {
        self.learning_buttons()
            .into_iter()
            .enumerate()
            .map(|(index, r)| {
                (
                    index,
                    self.accessible_rect(r.x, r.y, r.width, r.height),
                    studio_mode::LEARNING[index].into(),
                )
            })
            .collect()
    }
}

impl Canvas<'_> {
    pub(super) fn studio_header(&mut self, app: &App) {
        for (index, (action, rect)) in navigation::header(self.layout.w).into_iter().enumerate() {
            let enabled = studio_mode::enabled(app, action);
            let selected = studio_mode::chosen(app, action);
            let focused = app.focus == Some(studio_mode::FOCUS + index);
            if focused {
                self.round(
                    rect.x - 2,
                    rect.y - 1,
                    rect.width + 4,
                    rect.height + 2,
                    8,
                    PURPLE,
                );
            }
            self.round(
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                7,
                if selected { 0x18505a } else { 0x24243c },
            );
            let label = if action == Action::Mapping {
                match app.keyboard {
                    keys::Mapping::Virtual => "Virtual Piano",
                    keys::Mapping::Studio => "Studio · 37",
                }
            } else {
                action.label()
            };
            self.label(
                (rect.x + 3, rect.center_y(), rect.width - 6),
                label,
                13,
                if selected { 700 } else { 600 },
                if !enabled {
                    MUTED
                } else if selected {
                    CYAN
                } else {
                    WHITE
                },
                1,
            );
            if selected {
                self.bar(rect.x + 8, rect.bottom() - 3, rect.width - 16, 2, CYAN);
            }
        }
    }

    pub(super) fn navigation(&mut self, app: &App) {
        self.label((24, 76, 156), "РАЗДЕЛЫ", 11, 700, MUTED, 0);
        for (index, name) in navigation::SECTIONS.iter().enumerate() {
            let r = navigation::section_rect(self.layout.h, index);
            let selected = if app.studio.learning {
                index == 1
            } else {
                index == 0
            };
            let focused = app.focus == Some(studio_mode::NAV_FOCUS + index);
            let enabled = studio_mode::navigation_enabled(app);
            self.round(
                r.x,
                r.y,
                r.width,
                r.height,
                9,
                if focused {
                    PURPLE
                } else if selected {
                    0x163c48
                } else {
                    SURFACE
                },
            );
            self.label(
                (r.x + 12, r.center_y(), r.width - 24),
                name,
                14,
                if selected { 700 } else { 500 },
                if !enabled {
                    MUTED
                } else if selected {
                    CYAN
                } else {
                    WHITE
                },
                0,
            );
        }
    }

    pub(super) fn learning(&mut self, app: &App) {
        self.navigation(app);
        let left = 220;
        let width = self.layout.w - left - 32;
        self.label(
            (300, 32, self.layout.w - 332),
            "Обучение",
            17,
            700,
            WHITE,
            0,
        );
        self.label(
            (left, 96, width),
            "Оценка → упражнение → разбор → повтор",
            20,
            700,
            WHITE,
            0,
        );
        self.label(
            (left, 127, width),
            "Выберите этап. Переход не запускает исполнение.",
            14,
            500,
            MUTED,
            0,
        );
        for (index, r) in self.layout.learning_buttons().into_iter().enumerate() {
            let enabled = studio_mode::learn_enabled(app, index);
            let focused = app.focus == Some(studio_mode::LEARN_FOCUS + index);
            self.round(
                r.x,
                r.y,
                r.width,
                r.height,
                11,
                if focused {
                    PURPLE
                } else if enabled {
                    0x203447
                } else {
                    SURFACE
                },
            );
            self.label(
                (r.x + 10, r.center_y(), r.width - 20),
                if index == 7 {
                    match app.keyboard {
                        keys::Mapping::Virtual => "Раскладка: Virtual Piano · изменить",
                        keys::Mapping::Studio => "Раскладка: Studio · 37 клавиш · изменить",
                    }
                } else {
                    studio_mode::LEARNING[index]
                },
                14,
                700,
                if enabled { WHITE } else { MUTED },
                1,
            );
        }
        let status = if let Some(error) = app.hud_error.as_deref() {
            error
        } else if app.book.is_home() {
            "Откройте композицию для упражнения. Оценка уровня доступна отдельно."
        } else if app.practice.is_none() {
            "Выберите фрагмент или сохранённый разбор. Настройки упражнения доступны перед запуском."
        } else if !app
            .practice
            .as_ref()
            .is_some_and(crate::training::Training::completed_review_available)
        {
            "Разбор игры появится после завершённой попытки. Сохранённая история доступна отдельно."
        } else {
            "Откройте разбор и выберите проблемный фрагмент для повторения."
        };
        self.label(
            (left, self.layout.h - 113, width),
            status,
            13,
            500,
            MUTED,
            0,
        );
    }
}
