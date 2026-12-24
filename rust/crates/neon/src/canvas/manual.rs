//! Pinned chord, one accepted state per pitch. Keep the full keyboard and
//! at most three rows visible even on the smallest logical client.
use super::*;
use crate::manual::Guide;
use reflow::Rect;

impl Layout {
    fn manual_panel_geometry(&self) -> (i32, i32, i32) {
        let small = self.h < 620;
        let top = if small { 148 } else { 172 };
        let bottom = self.h - 153;
        let keyboard = bottom - if small { 85 } else { (self.h / 5).min(155) };
        (top, keyboard, bottom)
    }

    fn manual_tiles(&self, count: usize) -> Vec<Rect> {
        if !(1..=61).contains(&count) {
            return Vec::new();
        }
        let count = count as i32;
        let rows = (count + 23) / 24;
        let size = if count <= 10 && self.h >= 620 {
            62
        } else if count <= 14 {
            44
        } else {
            30
        };
        let (top, ky, _) = self.manual_panel_geometry();
        let tile = (size - 5).min((ky - top - 34) / rows - 3);
        let first = top + 29 + (ky - top - 29 - rows * (tile + 3)) / 2;
        (0..count)
            .map(|i| {
                let row = i / 24;
                let n = (count - 24 * row).min(24);
                Rect::new(
                    (self.w - n * size) / 2 + (i % 24) * size + 2,
                    first + row * (tile + 3),
                    size - 4,
                    tile,
                )
            })
            .collect()
    }

    pub(crate) fn accessible_manual_chord(
        &self,
        guide: &Guide,
    ) -> Vec<(u8, bool, crate::accessibility::Bounds)> {
        guide
            .chord()
            .zip(self.manual_tiles(guide.chord().count()))
            .map(|((pitch, accepted), r)| {
                (
                    pitch,
                    accepted,
                    self.accessible_rect(r.x, r.y, r.width, r.height),
                )
            })
            .collect()
    }

    fn manual_options(&self) -> [(i32, i32); 2] {
        [(self.w - 318, 124), (self.w - 182, 148)]
    }
    pub(crate) fn accessible_manual_options(&self) -> [(usize, crate::accessibility::Bounds); 2] {
        let rows = self.manual_options();
        std::array::from_fn(|i| {
            let (x, width) = rows[i];
            (i + 4, self.accessible_rect(x, 13, width, 38))
        })
    }

    pub fn manual_hit(&self, x: i32, y: i32) -> Option<usize> {
        if !(self.px(13)..self.px(51)).contains(&y) {
            return None;
        }
        self.manual_options()
            .into_iter()
            .position(|(l, w)| (self.px(l)..self.px(l + w)).contains(&x))
            .map(|i| i + 4)
    }
}

impl Canvas<'_> {
    pub(super) fn manual(&mut self, app: &App, g: &Guide) {
        let (w, h) = (self.layout.w, self.layout.h);
        let small = h < 620;
        self.label(
            (296, 32, w - 630),
            if app.manual.as_ref().is_some_and(|visit| visit.preview()) {
                "Локальная репетиция"
            } else {
                "Игра по шагам"
            },
            16,
            700,
            WHITE,
            0,
        );
        for (i, (x, width)) in self.layout.manual_options().into_iter().enumerate() {
            if app.focus == Some(i + 4) || app.hover == Some(i + 4) {
                self.round(
                    x - 2,
                    12,
                    width + 4,
                    40,
                    11,
                    if app.focus == Some(i + 4) {
                        WHITE
                    } else {
                        PURPLE
                    },
                );
            }
            self.cta(x, 14, width, 36, false);
            let name = if i == 0 {
                if app.placement.visible() {
                    "Скрыть HUD"
                } else {
                    "Показать HUD"
                }
            } else {
                "Назад   Esc"
            };
            self.label(
                (x, 32, width),
                name,
                14,
                700,
                if i == 0 { CYAN } else { WHITE },
                1,
            );
        }
        let (complete, count) = g.progress();
        let (hits, total, extras) = g.counts();
        let step = if g.done() { count } else { complete + 1 };
        let headline = match app.state {
            Phase::CountIn => format!("До старта   {}", app.countdown),
            Phase::CountPaused | Phase::Paused => "Пауза".into(),
            Phase::Error => "Проверьте звук".into(),
            Phase::Stopped | Phase::Stopping => "Остановлено".into(),
            _ if g.done() => "Партия сыграна".into(),
            _ => format!("Шаг {step} из {count}"),
        };
        let y = if small { 91 } else { 102 };
        self.label(
            (38, y, w - 468),
            &headline,
            if small { 22 } else { 27 },
            700,
            WHITE,
            0,
        );
        self.label(
            (w - 440, y, 402),
            &format!("Ноты  {hits} / {total}     ·     Лишние  {extras}"),
            16,
            700,
            CYAN,
            2,
        );
        let (help, color) = match app.state {
            Phase::Error => (
                "Проверьте устройство вывода Windows и начните заново.".into(),
                0xffabbd,
            ),
            Phase::CountPaused | Phase::Paused => (
                "Прогресс сохранён. Продолжите и доиграйте оставшиеся ноты.".into(),
                CYAN,
            ),
            Phase::Stopped | Phase::Stopping => (
                "Следующий запуск начнёт партию с первого шага.".into(),
                MUTED,
            ),
            _ if g.done() => (
                "Все шаги пройдены. Можно повторить партию или вернуться к подготовке.".into(),
                CYAN,
            ),
            _ if app.hud_error.is_some() => (app.hud_error.clone().unwrap(), 0xffabbd),
            _ if g.extra().is_some() => (
                format!(
                    "Лишняя клавиша   {}     ·     Доиграйте светлые ноты.",
                    g.extra().and_then(|p| app.keyboard.label(p)).unwrap_or("—")
                ),
                0xffabbd,
            ),
            _ if app.keyboard == keys::Mapping::Virtual => (
                "Аккорд можно собрать по одной ноте. Для чёрных клавиш удерживайте Shift.".into(),
                MUTED,
            ),
            _ => (
                "Аккорд можно собрать по одной ноте. Для повтора отпустите клавишу.".into(),
                MUTED,
            ),
        };
        self.label(
            (39, if small { 124 } else { 141 }, w - 78),
            &help,
            15,
            600,
            color,
            0,
        );
        let (top, ky, bottom) = self.layout.manual_panel_geometry();
        self.panel(32, top, w - 64, bottom - top, PURPLE);
        let mut lit = [0u32; 128];
        for pitch in 36..=96 {
            if g.held().contains(pitch) {
                lit[usize::from(pitch)] = 0xff91a8;
            }
        }
        let (keys_count, passed) = g
            .chord()
            .fold((0i32, 0), |(n, m), (_, ok)| (n + 1, m + i32::from(ok)));
        if g.done() {
            self.label(
                (48, (top + ky) / 2, w - 96),
                &format!("Пройдено шагов   {count}   ·   Сыграно нот   {hits}"),
                19,
                700,
                CYAN,
                1,
            );
        } else {
            let msg = if keys_count == 1 {
                "Одна нота".into()
            } else {
                format!("Аккорд    {passed} / {keys_count}")
            };
            self.label((53, top + 19, 260), &msg, 14, 700, WHITE, 0);
            self.label(
                (w - 520, top + 19, 466),
                "Светлые — сыграть     ·     Бирюзовые — готово",
                13,
                600,
                MUTED,
                2,
            );
            for ((pitch, ok), r) in g.chord().zip(self.layout.manual_tiles(keys_count as usize)) {
                self.smooth_role_round(
                    if ok { Role::Selection } else { Role::Button },
                    (r.x, r.y, r.width, r.height),
                    (r.height / 4).min(11),
                    if ok { CYAN } else { 0xe4e9ff },
                );
                self.label_as(
                    if ok {
                        Role::SelectionText
                    } else {
                        Role::ButtonText
                    },
                    (r.x, r.center_y(), r.width),
                    app.keyboard.label(pitch).unwrap_or(""),
                    ((r.height * 3 / 5).clamp(12, 28), 700),
                    BG,
                    1,
                );
            }
        }
        let kb = Keyboard {
            first: 36,
            last: 96,
            left: 52,
            span: w - 104,
        };
        self.keyboard(kb, &lit, ky, bottom - 14);
        self.legends(kb, ky, bottom - 14, app.keyboard, &lit);
        self.transport(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_chord_tiles_fit_full_keyboard_and_never_overlap() {
        for (w, h) in [
            (850, 500),
            (880, 520),
            (1280, 720),
            (1440, 810),
            (1920, 1080),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 192] {
                for layout in [Layout::new(w, h, dpi), Layout::workspace(w, h, dpi)] {
                    let (top, ky, _) = layout.manual_panel_geometry();
                    for count in 1..=61 {
                        let tiles = layout.manual_tiles(count);
                        assert_eq!(tiles.len(), count);
                        for (i, r) in tiles.iter().enumerate() {
                            assert!(r.x >= 32 && r.right() <= layout.w - 32);
                            assert!(r.y >= top + 29 && r.bottom() <= ky);
                            assert!(r.width > 0 && r.height > 0);
                            assert!(tiles[i + 1..].iter().all(|b| {
                                r.right() <= b.x
                                    || b.right() <= r.x
                                    || r.bottom() <= b.y
                                    || b.bottom() <= r.y
                            }));
                            let physical = layout.accessible_rect(r.x, r.y, r.width, r.height);
                            assert!(physical.width > 0. && physical.height > 0.);
                        }
                    }
                    assert!(layout.manual_tiles(0).is_empty());
                }
            }
        }
    }
}
