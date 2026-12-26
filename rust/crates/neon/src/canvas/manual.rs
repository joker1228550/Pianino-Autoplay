//! Pinned chord, one accepted state per pitch. Keep the full keyboard and
//! at most three rows visible even on the smallest logical client.
use super::*;
use crate::manual::Guide;

impl Layout {
    pub(super) fn manual_game_rect(&self) -> reflow::Rect {
        reflow::Rect::new(48, self.manual_options_top(), (self.w - 390).min(230), 36)
    }
    fn manual_caption_rect(&self, top: i32) -> reflow::Rect {
        if self.workspace {
            let left = self.manual_game_rect().right() + 16;
            reflow::Rect::new(
                left,
                self.manual_options_top(),
                (self.w - 334 - left).min(260),
                36,
            )
        } else {
            reflow::Rect::new(53, top + 1, 260, 36)
        }
    }
    fn manual_options_top(&self) -> i32 {
        if self.workspace {
            self.workspace_mode_y() + 54
        } else {
            14
        }
    }
    fn manual_panel_bottom(&self) -> i32 {
        self.h
            - if self.compact_workspace() && self.h < 680 {
                125
            } else {
                153
            }
    }
    fn manual_options(&self) -> [(i32, i32); 2] {
        [(self.w - 318, 124), (self.w - 182, 148)]
    }
    fn manual_chord_layout(&self, top: i32, keyboard: i32, count: i32) -> (i32, i32, i32) {
        let rows = (count + 23) / 24;
        let size = if count <= 10 && self.h >= 620 {
            62
        } else if count <= 14 {
            44
        } else {
            30
        };
        let content = top + if self.workspace { 46 } else { 29 };
        let tile = (size - 5).min((keyboard - content - 5) / rows - 3);
        let first = content + (keyboard - content - rows * (tile + 3)) / 2;
        (size, tile, first)
    }
    pub(crate) fn accessible_manual(
        &self,
        app: &App,
    ) -> Vec<(usize, crate::accessibility::Bounds, String)> {
        self.manual_options()
            .into_iter()
            .enumerate()
            .map(|(i, (x, w))| {
                (
                    i + 4,
                    self.accessible_rect(x, self.manual_options_top(), w, 36),
                    if i == 0 {
                        if app.placement.visible() {
                            "Скрыть HUD"
                        } else {
                            "Показать HUD"
                        }
                    } else {
                        "Назад"
                    }
                    .into(),
                )
            })
            .collect()
    }
    pub fn manual_hit(&self, x: i32, y: i32) -> Option<usize> {
        let top = self.manual_options_top();
        if !(self.px(top)..self.px(top + 36)).contains(&y) {
            return None;
        }
        self.manual_options()
            .into_iter()
            .position(|(l, w)| (self.xpx(l)..self.xpx(l + w)).contains(&x))
            .map(|i| i + 4)
    }
}

impl Canvas<'_> {
    pub(super) fn manual(&mut self, app: &App, g: &Guide) {
        let (w, h) = (self.layout.w, self.layout.h);
        let small = h < 620;
        let options_top = self.layout.manual_options_top();
        self.label((296, 32, w - 630), "Игра по шагам", 16, 700, WHITE, 0);
        let (complete, count) = g.progress();
        let (hits, total, extras) = g.counts();
        let step = if g.done() { count } else { complete + 1 };
        let headline = match app.state {
            Phase::CountIn => format!("До старта   {}", app.countdown),
            Phase::CountPaused | Phase::Paused => "Пауза".into(),
            Phase::Error => "Проверьте звук".into(),
            Phase::Stopped | Phase::Stopping => "Остановлено".into(),
            _ if g.done() && hits == 0 => "Нет следующих нот".into(),
            _ if g.done() => "Достигнут конец партии".into(),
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
                "Следующий запуск начнёт партию с выбранной позиции.".into(),
                MUTED,
            ),
            _ if g.done() => (
                "В этой позиции больше нет нот. «Начать» повторит партию с начала.".into(),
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
        let top = if self.layout.workspace {
            self.layout.workspace_mode_y() + 50
        } else if small {
            148
        } else {
            172
        };
        let bottom = self.layout.manual_panel_bottom();
        self.panel(32, top, w - 64, bottom - top, PURPLE);
        self.workspace_studio_controls(app);
        for (i, (x, width)) in self.layout.manual_options().into_iter().enumerate() {
            if app.focus == Some(i + 4) || app.hover == Some(i + 4) {
                self.round(
                    x - 2,
                    options_top - 2,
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
            self.cta(x, options_top, width, 36, false);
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
                (x, options_top + 18, width),
                name,
                14,
                700,
                if i == 0 { CYAN } else { WHITE },
                1,
            );
        }
        let ky = bottom - if small { 85 } else { (h / 5).min(155) };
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
                &format!("Конец партии   ·   Сыграно нот   {hits} / {total}"),
                19,
                700,
                CYAN,
                1,
            );
        } else {
            let (size, tile, first) = self.layout.manual_chord_layout(top, ky, keys_count);
            let msg = if keys_count == 1 {
                "Одна нота".into()
            } else {
                format!("Аккорд    {passed} / {keys_count}")
            };
            let caption = self.layout.manual_caption_rect(top);
            self.label(
                (caption.x, caption.center_y(), caption.width),
                &msg,
                14,
                700,
                WHITE,
                0,
            );
            if !self.layout.workspace {
                self.label(
                    (w - 520, top + 19, 466),
                    "Светлые — сыграть     ·     Бирюзовые — готово",
                    13,
                    600,
                    MUTED,
                    2,
                );
            }
            for (i, (pitch, ok)) in g.chord().enumerate() {
                let row = i as i32 / 24;
                let n = (keys_count - 24 * row).min(24);
                let x = (w - n * size) / 2 + (i as i32 % 24) * size + 2;
                let y = first + row * (tile + 3);
                self.round(
                    x,
                    y,
                    size - 4,
                    tile,
                    (tile / 4).min(11),
                    if ok { CYAN } else { 0xe4e9ff },
                );
                self.label(
                    (x, y + tile / 2, size - 4),
                    app.keyboard.label(pitch).unwrap_or(""),
                    (tile * 3 / 5).clamp(12, 28),
                    700,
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
        if self.layout.workspace {
            self.label(
                (
                    38,
                    bottom
                        + if self.layout.compact_workspace() && h < 680 {
                            5
                        } else {
                            15
                        },
                    w - 76,
                ),
                "Светлые — сыграть     ·     Бирюзовые — готово",
                12,
                600,
                MUTED,
                0,
            );
        }
        self.transport(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r2_manual_game_caption_and_existing_commands_remain_disjoint_at_desktop_dpi() {
        for (width, height) in [
            (880, 520),
            (1024, 768),
            (1280, 720),
            (1584, 821),
            (1920, 1080),
        ] {
            for dpi in [96, 120, 144, 192] {
                let mut l = Layout::new(width, height, dpi);
                l.workspace = true;
                l.offset = if l.w < 1160 || l.h < 680 { 0 } else { 184 };
                l.w -= l.offset;
                let game = l.manual_game_rect();
                let caption = l.manual_caption_rect(l.workspace_mode_y() + 50);
                assert!(game.width >= 200 && caption.width >= 200);
                assert!(game.x >= 32 && game.y > l.workspace_mode_y() + 38);
                assert!(game.right() + 16 <= caption.x);
                assert!(caption.right() + 16 <= l.manual_options()[0].0);
                assert_eq!(game.y, caption.y);
                assert_eq!(
                    l.manual_hit(l.xpx(game.x + game.width / 2), l.px(game.center_y())),
                    None
                );
                for (i, (x, w)) in l.manual_options().into_iter().enumerate() {
                    assert!(l.xpx(x + w) <= width && l.px(game.bottom()) <= height);
                    assert_eq!(
                        l.manual_hit(l.xpx(x + w / 2), l.px(game.center_y())),
                        Some(i + 4)
                    );
                }
                let keyboard =
                    l.manual_panel_bottom() - if l.h < 620 { 85 } else { (l.h / 5).min(155) };
                for count in [1, 10, 24, 25, 48, 61] {
                    let (_, tile, first) =
                        l.manual_chord_layout(l.workspace_mode_y() + 50, keyboard, count);
                    assert!(first >= game.bottom() && first >= caption.bottom());
                    assert!(tile >= 12);
                }
            }
        }
    }

    #[test]
    fn r2_manual_commands_keep_real_hit_targets_below_the_common_header() {
        for (w, h) in [(880, 520), (1096, 720), (1400, 821)] {
            let mut l = Layout::new(w, h, 96);
            l.workspace = true;
            let top = l.manual_options_top();
            assert_eq!(top, l.workspace_mode_y() + 54);
            assert!(
                top > 64
                    && top + 36
                        < l.manual_panel_bottom() - if h < 620 { 85 } else { (h / 5).min(155) }
            );
            for (i, (x, width)) in l.manual_options().into_iter().enumerate() {
                assert_eq!(
                    l.manual_hit(l.xpx(x + width / 2), l.px(top + 18)),
                    Some(i + 4)
                );
                assert_eq!(l.manual_hit(l.xpx(x + width / 2), l.px(32)), None);
            }
            let keyboard = l.manual_panel_bottom() - if h < 620 { 85 } else { (h / 5).min(155) };
            for count in [1, 10, 24, 25, 48, 61] {
                let (_, tile, first) =
                    l.manual_chord_layout(l.workspace_mode_y() + 50, keyboard, count);
                assert!(tile >= 12 && first >= top + 36);
                assert!(first + ((count + 23) / 24 - 1) * (tile + 3) + tile <= keyboard);
            }
        }
    }
}
