//! Keep mouse hit boxes and rendering in one logical coordinate system.
use super::*;
use crate::shortcuts::{self as sc, ACTIONS, Control as C, Editor, GROUPS};

#[derive(Clone, Copy)]
pub struct Area(pub C, pub i32, pub i32, pub i32, pub i32);

impl Layout {
    pub fn shortcut_controls(&self, p: &Editor) -> Vec<Area> {
        let (w, h) = (self.w, self.h);
        let mut v = Vec::new();
        let dy = ((h - 209) / 8).clamp(35, 57);
        for i in 0..GROUPS.len() {
            v.push(Area(C::Group(i), 36, 118 + i as i32 * dy, 202, dy - 4));
        }
        let step = ((h - 211) / 7).clamp(40, 66);
        for (row, i) in p.rows().enumerate() {
            let y = 118 + row as i32 * step;
            v.push(Area(C::Bind(i), w - 337, y, 172, step - 6));
            v.push(Area(C::Clear(i), w - 156, y, 112, step - 6));
        }
        if p.swap.is_some() {
            v.extend([
                Area(C::Swap, 32, h - 63, 248, 40),
                Area(C::Keep, 290, h - 63, 204, 40),
                Area(C::Cancel, w - 338, h - 63, 131, 40),
            ]);
            return v;
        }
        v.extend([
            Area(C::Reset, 32, h - 63, 142, 40),
            Area(C::Extended, 182, h - 63, 158, 40),
            Area(C::Empty, 348, h - 63, 146, 40),
            Area(C::Cancel, w - 338, h - 63, 131, 40),
            Area(C::Save, w - 198, h - 63, 166, 40),
        ]);
        v
    }
    pub fn shortcut_hit(&self, p: &Editor, x: i32, y: i32) -> Option<C> {
        self.shortcut_controls(p)
            .into_iter()
            .find(|&Area(_, l, t, w, h)| {
                (self.px(l)..self.px(l + w)).contains(&x)
                    && (self.px(t)..self.px(t + h)).contains(&y)
            })
            .map(|a| a.0)
    }
    pub fn tools(&self, app: &App) -> Vec<(usize, i32, i32, &'static str)> {
        let w = self.w;
        if app.placement.editing() {
            return vec![
                (13, w - 368, 120, "Готово"),
                (27, w - 475, 99, "Отмена"),
                (0x52, w - 594, 111, "Движение"),
            ];
        }
        let mut v = vec![(
            0x48,
            w - 311,
            68,
            if app.placement.active {
                "HUD ✓"
            } else {
                "HUD"
            },
        )];
        if !app.state.busy() {
            v.push((0x804, w - 447, 128, "Управление"));
            if app.practice.is_none() {
                v.push((sc::FILE, w - 549, 94, "Открыть"));
            }
        }
        v
    }
    pub fn tools_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        let cy = if self.h < 680 { 106 } else { 117 };
        if !(self.px(cy - 18)..self.px(cy + 18)).contains(&y) {
            return None;
        }
        self.tools(app)
            .into_iter()
            .find(|&(_, l, width, _)| (self.px(l)..self.px(l + width)).contains(&x))
            .map(|r| r.0)
    }
    pub fn quick(&self, app: &App) -> Vec<(usize, i32, i32, String)> {
        let mut items = vec![];
        let mut x = 275;
        let mut add = |k, w, text: String| {
            items.push((k, x, w, text));
            x += w + 8;
        };
        add(
            0x4d,
            144,
            if app.player.rehearse {
                "Отсчёт 3 с  ·  вкл."
            } else {
                "Отсчёт 3 с  ·  выкл."
            }
            .into(),
        );
        add(0x50, 138, "Настроить HUD".into());
        if let Some(t) = &app.practice {
            add(0x22, 40, "−".into());
            add(0x21, 40, "+".into());
            if t.session.offer().is_some() && t.hints && app.state == Phase::Finished {
                add(0x4e, 162, "Принять темп".into());
            }
        }
        items
    }
    pub fn quick_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        let t = 118 + 6 * ((self.h - 211) / 7).clamp(40, 66);
        if !(self.px(t)..self.px(t + 34)).contains(&y) {
            return None;
        }
        self.quick(app)
            .into_iter()
            .find(|&(_, l, width, _)| (self.px(l)..self.px(l + width)).contains(&x))
            .map(|r| r.0)
    }
}
impl Canvas<'_> {
    pub(super) fn shortcuts(&mut self, app: &App, p: &Editor) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.label((296, 32, 234), "Горячие клавиши", 18, 700, WHITE, 0);
        self.label(
            (w - 320, 32, 284),
            &format!(
                "Назначено {} из {}   /   Только в окне",
                p.draft.count(),
                sc::COUNT
            ),
            14,
            600,
            CYAN,
            2,
        );
        self.label((43, 90, 196), "Разделы", 14, 700, MUTED, 0);
        self.label((275, 90, w - 480), GROUPS[p.group], 17, 700, WHITE, 0);
        self.label(
            (w - 400, 90, 354),
            if p.swap.is_some() {
                "Подтвердите обмен или нажмите другую клавишу"
            } else {
                "Нажмите на назначение для замены"
            },
            13,
            600,
            MUTED,
            2,
        );
        let step = ((h - 211) / 7).clamp(40, 66);
        self.bar(252, 82, 1, h - 198, BORDER);
        for Area(c, x, y, bw, bh) in self.layout.shortcut_controls(p) {
            let focus = c == p.focus;
            let hot = Some(c) == p.hover;
            let mut ink = WHITE;
            let mut fill = SURFACE;
            let mut align = 1;
            let title = match c {
                C::Group(i) => {
                    align = 0;
                    if p.group == i {
                        fill = 0x13323d;
                        ink = CYAN
                    } else {
                        fill = BG;
                        ink = MUTED
                    }
                    GROUPS[i].to_owned()
                }
                C::Bind(i) => {
                    let active = p.listening == Some(i);
                    let key = sc::name(p.draft.0[i]);
                    self.label(
                        (275, y + bh / 2, w - 622),
                        ACTIONS[i].name,
                        if w < 960 { 14 } else { 16 },
                        600,
                        if active { CYAN } else { WHITE },
                        0,
                    );
                    if let (Some(from), Some(to)) = (p.listening, p.swap)
                        && (i == from || i == to)
                    {
                        ink = 0xffd098;
                        fill = 0x392b30;
                        let next = sc::name(p.draft.0[if i == from { to } else { from }]);
                        if key.len() + next.len() > 16 {
                            format!("→ {next}")
                        } else {
                            format!("{key} → {next}")
                        }
                    } else if active {
                        fill = 0x153e47;
                        ink = CYAN;
                        "Нажмите клавишу".into()
                    } else if key.is_empty() {
                        ink = MUTED;
                        "Назначить".into()
                    } else {
                        ink = CYAN;
                        fill = 0x15303d;
                        key
                    }
                }
                C::Clear(i) => {
                    ink = if p.draft.0[i] == 0 {
                        0x78819e
                    } else {
                        0xffacb9
                    };
                    "Убрать".into()
                }
                C::Reset => "По умолчанию".into(),
                C::Extended => "Расширенные".into(),
                C::Empty => {
                    ink = 0xffacb9;
                    "Убрать все".into()
                }
                C::Cancel => "Отмена".into(),
                C::Swap => {
                    ink = BG;
                    fill = CYAN;
                    "Поменять местами  Enter".into()
                }
                C::Keep => "Оставить как есть  Esc".into(),
                C::Save => {
                    ink = BG;
                    fill = CYAN;
                    "Сохранить".into()
                }
            };
            if let C::Bind(i) = c
                && i > 0
                && ACTIONS[i - 1].group == p.group
            {
                self.bar(275, y - 4, w - 626, 1, 0x191c32);
            }
            if hot || focus {
                self.round(
                    x - 2,
                    y - 2,
                    bw + 4,
                    bh + 4,
                    10,
                    if focus { PURPLE } else { BORDER },
                );
            }
            self.round(x, y, bw, bh, 9, fill);
            if align == 0 {
                self.label((x + 12, y + bh / 2, bw - 20), &title, 14, 700, ink, 0);
            } else {
                self.label(
                    (x, y + bh / 2, bw),
                    &title,
                    if step < 43 { 13 } else { 14 },
                    700,
                    ink,
                    1,
                );
            }
        }
        if p.group == 0 && p.swap.is_none() {
            for (_, x, bw, txt) in self.layout.quick(app) {
                let y = 118 + 6 * step;
                self.round(x, y, bw, 34, 9, 0x26233e);
                self.label((x, y + 17, bw), &txt, 13, 700, 0xd7c9ff, 1);
            }
        }
        let info = if !p.notice.is_empty() {
            p.notice.as_str()
        } else if p.listening.is_some() {
            "F1–F24, буквы, цифры или Ctrl с клавишей.  Del — убрать, Esc — отменить."
        } else if p.draft == app.keys {
            "Enter — назначить     ·     Del — убрать     ·     ← → разделы     ·     Esc — выйти"
        } else {
            "Есть несохранённые изменения. Нажмите «Сохранить» или выберите «Отмена»."
        };
        self.label(
            (36, h - 88, w - 72),
            info,
            14,
            600,
            if p.notice.is_empty() { MUTED } else { 0xffb7a1 },
            0,
        );
    }
    pub(super) fn tools(&mut self, app: &App, cy: i32) {
        for (id, x, width, name) in self.layout.tools(app) {
            let focus = matches!(
                (id, app.focus),
                (0x804, Some(4)) | (sc::FILE, Some(5)) | (0x48, Some(6))
            );
            if focus {
                self.round(x - 2, cy - 19, width + 4, 38, 12, PURPLE);
            }
            self.round(
                x,
                cy - 17,
                width,
                34,
                10,
                if id == 0x804 { 0x2b2649 } else { 0x182437 },
            );
            self.label(
                (x, cy, width),
                name,
                14,
                700,
                if id == 0x804 { 0xd4c5ff } else { CYAN },
                1,
            );
        }
    }
}
