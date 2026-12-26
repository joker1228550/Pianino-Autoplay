//! Pinned chord, one accepted state per pitch. Keep the full keyboard and
//! at most three rows visible even on the smallest logical client.
use super::*;
use crate::manual::Guide;

impl Layout {
    fn manual_options(&self) -> [(i32, i32); 2] {
        [(self.w - 318, 124), (self.w - 182, 148)]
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
                    self.accessible_rect(x, 14, w, 36),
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
        if !(self.px(13)..self.px(51)).contains(&y) {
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
        self.label((296, 32, w - 630), "Игра по шагам", 16, 700, WHITE, 0);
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
        let top = if self.layout.workspace {
            self.layout.workspace_mode_y() + 50
        } else if small {
            148
        } else {
            172
        };
        self.workspace_studio_controls(app);
        let bottom = h - 153;
        self.panel(32, top, w - 64, bottom - top, PURPLE);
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
                &format!("Пройдено шагов   {count}   ·   Сыграно нот   {hits}"),
                19,
                700,
                CYAN,
                1,
            );
        } else {
            let rows = (keys_count + 23) / 24;
            let size = if keys_count <= 10 && !small {
                62
            } else if keys_count <= 14 {
                44
            } else {
                30
            };
            let tile = (size - 5).min((ky - top - 34) / rows - 3);
            let first = top + 29 + (ky - top - 29 - rows * (tile + 3)) / 2;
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
        self.transport(app);
    }
}
