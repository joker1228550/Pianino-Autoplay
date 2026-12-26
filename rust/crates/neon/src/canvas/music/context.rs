//! The custom L02 menu paints and exposes the same bounded row rectangles.
use super::*;
use crate::win::music::context::{self, Item};

struct Form {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    row: i32,
}
impl Form {
    fn new(layout: &Layout, p: &Panel) -> Option<Self> {
        let menu = p.context.as_ref()?;
        let count = menu.items().len() as i32;
        let width = 440.min(layout.w - 64);
        let row = ((layout.h - 202) / count.max(1)).clamp(22, 30);
        let height = 106 + count * row;
        let x = menu.anchor.0.clamp(24, layout.w - width - 24);
        let y = menu.anchor.1.clamp(68, (layout.h - height - 12).max(68));
        Some(Self {
            x,
            y,
            width,
            height,
            row,
        })
    }
    fn item(&self, index: usize) -> (i32, i32, i32, i32) {
        (
            self.x + 8,
            self.y + 80 + index as i32 * self.row,
            self.width - 16,
            self.row,
        )
    }
}
impl Layout {
    pub(crate) fn music_context_point(&self, x: i32, y: i32) -> (i32, i32) {
        self.logical_point(x, y)
    }
    pub(crate) fn music_context_anchor(&self, current: usize, first: usize) -> (i32, i32) {
        let visible = current
            .checked_sub(first)
            .filter(|&i| i < self.music_count())
            .unwrap_or(0);
        (130, self.music_top() + visible as i32 * HEIGHT + 20)
    }
    pub(crate) fn accessible_music_context(
        &self,
        p: &Panel,
    ) -> Vec<super::super::accessibility::Area<Item>> {
        let Some(form) = Form::new(self, p) else {
            return Vec::new();
        };
        p.context
            .as_ref()
            .unwrap()
            .items()
            .into_iter()
            .enumerate()
            .map(|(index, item)| {
                let (x, y, width, height) = form.item(index);
                (
                    item,
                    self.accessible_rect(x, y, width, height),
                    context::label(p, item).into(),
                )
            })
            .collect()
    }
    pub(crate) fn accessible_music_context_summary(
        &self,
        p: &Panel,
    ) -> crate::accessibility::Bounds {
        Form::new(self, p).map_or_else(Default::default, |f| {
            self.accessible_rect(f.x + 12, f.y + 6, f.width - 24, 70)
        })
    }
    pub(crate) fn music_context_hit(&self, p: &Panel, x: i32, y: i32) -> Option<Item> {
        self.accessible_music_context(p)
            .into_iter()
            .find(|(_, bounds, _)| bounds.contains(f64::from(x), f64::from(y)))
            .map(|(item, _, _)| item)
    }
}
impl Canvas<'_> {
    pub(super) fn music_context(&mut self, p: &Panel) {
        let Some(menu) = &p.context else {
            return;
        };
        let Some(form) = Form::new(self.layout, p) else {
            return;
        };
        let Form {
            x,
            y,
            width,
            height,
            ..
        } = form;
        self.round(x - 2, y - 2, width + 4, height + 4, 12, PURPLE);
        self.round(x, y, width, height, 10, SURFACE);
        self.label(
            (x + 16, y + 17, width - 32),
            menu.heading(),
            16,
            700,
            WHITE,
            0,
        );
        self.label((x + 16, y + 39, width - 32), &menu.title, 14, 600, CYAN, 0);
        self.label(
            (x + 16, y + 61, width - 32),
            &menu.short_description(),
            12,
            500,
            MUTED,
            0,
        );
        for (index, item) in menu.items().into_iter().enumerate() {
            let (left, top, span, size) = form.item(index);
            let enabled = context::enabled_for(p, item);
            let focused = menu.focus == item;
            if focused {
                self.round(
                    left,
                    top + 1,
                    span,
                    size - 2,
                    6,
                    if enabled { 0x333051 } else { BORDER },
                );
            }
            self.label(
                (left + 12, top + size / 2, span - 24),
                context::label(p, item),
                14,
                if focused { 700 } else { 500 },
                if enabled { WHITE } else { MUTED },
                0,
            );
        }
        self.label(
            (x + 16, y + height - 13, width - 32),
            if p.error {
                &p.message
            } else {
                "↑ ↓  выбор   Enter  выполнить   Esc  назад"
            },
            12,
            500,
            if p.error { 0xff92a5 } else { MUTED },
            0,
        );
    }
}
