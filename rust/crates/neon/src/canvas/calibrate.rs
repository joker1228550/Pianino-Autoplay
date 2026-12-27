//! Reuse the studio header and input route. Only one source can be active:
//! on the sound pass the central waveform stays still, even at click onset.
mod skills;
use super::*;
use crate::calibration::{MIN_TRIALS, Method};
use crate::win::calibrate::Step;
use crate::win::calibrate::exercise::{self, Page};

const TOP: i32 = 150;
impl Layout {
    pub(crate) fn accessible_calibration(
        &self,
        app: &App,
    ) -> Vec<(
        usize,
        &'static str,
        &'static str,
        crate::accessibility::Bounds,
    )> {
        let mut out = vec![(
            27,
            "calibration.back",
            "Назад к студии",
            self.accessible_rect(36, self.h - 78, 158, 44),
        )];
        let mut add = |key, id, name, x, width| {
            out.push((
                key,
                id,
                name,
                self.accessible_rect(x, self.h - 78, width, 44),
            ))
        };
        if app.calibration.step == Step::Skill {
            match app.calibration.exercise {
                Page::Ready => {
                    add(
                        0x25,
                        "calibration.profile.choose",
                        "Открыть профиль навыков",
                        208,
                        170,
                    );
                    if app.practice.as_ref().is_some_and(|t| t.skill.is_some()) {
                        add(
                            0x27,
                            "calibration.profile.reset",
                            "Вернуться к базовым настройкам",
                            392,
                            170,
                        );
                    }
                    add(
                        13,
                        "calibration.skill.start",
                        "Начать оценку навыков",
                        self.w - 258,
                        222,
                    );
                }
                Page::Choice(_) => add(
                    13,
                    "calibration.profile.confirm",
                    "Применить выбранный профиль",
                    self.w - 258,
                    222,
                ),
                Page::Review(_) => {
                    add(
                        0x52,
                        "calibration.skill.repeat",
                        "Повторить оценку",
                        208,
                        170,
                    );
                    add(
                        13,
                        "calibration.profile.save",
                        "Сохранить и применить измеренный профиль",
                        self.w - 258,
                        222,
                    );
                }
                Page::Rejected(_) => add(
                    0x52,
                    "calibration.skill.repeat",
                    "Повторить оценку",
                    208,
                    170,
                ),
                Page::Playing(..) => {}
            }
        } else {
            if matches!(app.calibration.step, Step::Error | Step::Review) && !app.calibration.busy()
            {
                add(0x52, "calibration.repeat", "Повторить калибровку", 208, 170);
            }
            if app.calibration.step == Step::Review && !app.calibration.busy() {
                add(
                    13,
                    "calibration.apply",
                    "Применить калибровку",
                    self.w - 258,
                    222,
                );
            }
            if matches!(app.calibration.step, Step::Screen | Step::Error) && exercise::can_open(app)
            {
                add(
                    9,
                    "calibration.skill.open",
                    "Оценить навыки",
                    self.w - 258,
                    222,
                );
            }
        }
        out
    }
    pub(crate) fn assessment_view(&self, app: &App) -> crate::skill_test::surface::View {
        exercise::view(app, self.w, self.h)
    }
    pub fn calibration_open(&self, x: i32, y: i32) -> bool {
        !self.workspace
            && (self.xpx(self.w - 320)..self.xpx(self.w - 163)).contains(&x)
            && (self.px(12)..self.px(52)).contains(&y)
    }
    pub fn calibration_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        let x = (x as f32 / self.scale) as i32;
        let y = (y as f32 / self.scale) as i32;
        let (w, h) = (self.w, self.h);
        let step = app.calibration.step;
        if step == Step::Skill {
            return self
                .assessment_view(app)
                .hit(x, y)
                .map(|action| action.key());
        }
        if (h - 78..h - 34).contains(&y) {
            if matches!(step, Step::Screen | Step::Error)
                && exercise::can_open(app)
                && (w - 258..w - 36).contains(&x)
            {
                return Some(9);
            }
            return match x {
                36..=193 => Some(27),
                _ if matches!(step, Step::Error | Step::Review)
                    && !app.calibration.busy()
                    && (208..378).contains(&x) =>
                {
                    Some(0x52)
                }
                _ if step == Step::Review
                    && !app.calibration.busy()
                    && (w - 258..w - 36).contains(&x) =>
                {
                    Some(13)
                }
                _ => None,
            };
        }
        if step == Step::Review && (TOP..h - 155).contains(&y) {
            if (36..w / 2 - 8).contains(&x) {
                return Some(0x25);
            }
            if (w / 2 + 8..w - 36).contains(&x) {
                return Some(0x27);
            }
        }
        None
    }
}
fn ms(n: i64) -> String {
    format!("{:+.1} мс", n as f64 / 1000.).replace('.', ",")
}
impl Canvas<'_> {
    pub(super) fn calibrate(&mut self, app: &App) {
        let p = &app.calibration;
        let (w, h) = (self.layout.w, self.layout.h);
        if p.step == Step::Skill {
            self.skills(app);
            return;
        }
        let first = p.step == Step::Screen;
        let current = match p.step {
            Step::Screen => 0,
            Step::Sound => 1,
            _ => 2,
        };
        let accent = if p.step == Step::Sound { PURPLE } else { CYAN };
        let title = if p.step == Step::Review {
            "Выберите поправку"
        } else {
            "Калибровка ритма"
        };
        self.label((36, 108, w - 472), title, 24, 500, WHITE, 0);
        for (i, name) in ["Экран", "Звук", "Итог"].iter().enumerate() {
            let x = w - 410 + i as i32 * 132;
            let color = if i == current {
                accent
            } else if i < current {
                WHITE
            } else {
                MUTED
            };
            self.circle(x + 12, 108, 13, mix(BG, color, 3, 10));
            self.circle(x + 12, 108, 12, if i == current { accent } else { SURFACE });
            self.label(
                (x, 108, 24),
                &(i + 1).to_string(),
                13,
                700,
                if i == current { BG } else { WHITE },
                1,
            );
            self.label((x + 34, 108, 62), name, 14, 700, color, 0);
            if i != 2 {
                self.bar(x + 94, 108, 22, 1, BORDER);
            }
        }
        let saved = p.saved.as_ref().map_or(0, |s| s.offset_us());
        let middle = (TOP + h - 155) / 2;
        match p.step {
            Step::Screen | Step::Sound => {
                self.panel(36, TOP, w - 72, h - 155 - TOP, accent);
                let cx = w / 4 - 12;
                let size = ((h - 155 - TOP) / 2 - 22).clamp(58, 98);
                // Three restrained concentric traces and a luminous target.
                // Screen feedback is limited to this area.
                for (n, r) in [size, size * 3 / 4, size / 2].into_iter().enumerate() {
                    let e = if p.flash { 7 } else { 2 };
                    self.circle(cx, middle, r, mix(SURFACE, accent, e + n as i32, 10));
                    self.circle(
                        cx,
                        middle,
                        r - 1,
                        mix(
                            SURFACE,
                            accent,
                            if p.flash { 2 + n as i32 } else { n as i32 },
                            15,
                        ),
                    );
                }
                if first {
                    let r = size / 3;
                    self.circle(cx, middle, r, if p.flash { WHITE } else { accent });
                    if !p.flash {
                        self.circle(cx, middle, r - 2, BG);
                        self.circle(cx, middle, 5, CYAN);
                    }
                } else {
                    for (i, amp) in [6, 14, 26, 42, 20, 30, 10].into_iter().enumerate() {
                        self.round(
                            cx - 17 + i as i32 * 5,
                            middle - amp / 2,
                            4,
                            amp,
                            2,
                            mix(CYAN, PURPLE, i as i32, 6),
                        );
                    }
                }
                let x = w * 2 / 5;
                let right = w - x - 70;
                let count = p.samples.len() as i32;
                let tag = if first {
                    "ЗРИТЕЛЬНЫЙ РИТМ"
                } else {
                    "ЗВУКОВОЙ РИТМ"
                };
                self.label((x, middle - 68, right), tag, 13, 700, accent, 0);
                let instruction = if first {
                    "Нажимайте пробел в такт вспышкам"
                } else {
                    "Нажимайте пробел в такт щелчкам"
                };
                self.label(
                    (x, middle - 31, right),
                    instruction,
                    if w < 950 { 18 } else { 21 },
                    700,
                    WHITE,
                    0,
                );
                self.label(
                    (x, middle + 5, right),
                    if first {
                        "Ловите момент, когда загорается центр кольца."
                    } else {
                        "Слушайте звук. На экране подсказок не будет."
                    },
                    15,
                    600,
                    MUTED,
                    0,
                );
                let gap = (right - 91) / MIN_TRIALS as i32;
                for i in 0..MIN_TRIALS as i32 {
                    self.round(
                        x + gap * i,
                        middle + 50,
                        gap - 5,
                        7,
                        3,
                        if i < count { accent } else { BORDER },
                    );
                }
                self.label(
                    (x + right - 90, middle + 53, 90),
                    &format!("{count} / {MIN_TRIALS}"),
                    17,
                    700,
                    WHITE,
                    2,
                );
            }
            Step::Review => {
                let Some(d) = &p.draft else { return };
                for (i, (name, s, method, color)) in [
                    ("Экран", d.screen, Method::Screen, CYAN),
                    ("Звук", d.sound, Method::Sound, PURPLE),
                ]
                .into_iter()
                .enumerate()
                {
                    let x = if i == 0 { 36 } else { w / 2 + 8 };
                    let width = w / 2 - 44;
                    let chosen = d.method == method;
                    self.panel(
                        x,
                        TOP,
                        width,
                        h - 155 - TOP,
                        if chosen { color } else { BORDER },
                    );
                    let left = x + 26;
                    let right = width - 52;
                    self.label(
                        (left, TOP + 35, right - 120),
                        name,
                        18,
                        700,
                        if chosen { color } else { WHITE },
                        0,
                    );
                    self.label(
                        (left + right - 120, TOP + 35, 120),
                        if chosen {
                            "Выбрано"
                        } else {
                            "Выбрать"
                        },
                        14,
                        700,
                        if chosen { color } else { MUTED },
                        2,
                    );
                    if chosen {
                        self.beam(left, TOP + 1, width - 52, 2, color);
                    }
                    self.label(
                        (left, middle - 5, right),
                        &ms(s.median_us),
                        30,
                        500,
                        if chosen { WHITE } else { MUTED },
                        0,
                    );
                    let info = format!(
                        "{} нажатий    ·    Разброс {:.1} мс",
                        s.count,
                        s.mad_us as f64 / 1000.
                    )
                    .replace('.', ",");
                    self.label((left, h - 196, right), &info, 15, 600, MUTED, 0);
                }
                let delta = ms(d.offset_us() - saved);
                let footer = if p.busy() {
                    "Завершаем проверку аудиовыхода. Применение будет доступно после завершения."
                        .into()
                } else {
                    format!(
                        "Было {}     /     Изменение {delta}     /     Выберите одну поправку стрелками ← →",
                        ms(saved)
                    )
                };
                self.label((36, h - 120, w - 72), &footer, 15, 600, WHITE, 0);
            }
            Step::Error => {
                self.panel(36, TOP, w - 72, h - 155 - TOP, PURPLE);
                self.label(
                    (66, middle - 24, w - 132),
                    "Тест остановлен",
                    24,
                    500,
                    WHITE,
                    0,
                );
                self.label((66, middle + 24, w - 132), &p.message, 16, 600, MUTED, 0);
            }
            Step::Skill | Step::Closed => return,
        }
        if p.step != Step::Review {
            let text = if app.ci {
                "Тестовый выход без звука    /    Оценка реакции по сообщениям окна"
            } else {
                "Тест оценивает вашу реакцию. Для измерения задержки устройства нужен внешний сигнал."
            };
            self.label((36, h - 120, w - 72), text, 15, 600, MUTED, 0);
        }
        self.cta(36, h - 78, 158, 44, false);
        self.label((36, h - 56, 158), "Отмена   Esc", 15, 700, WHITE, 1);
        if matches!(p.step, Step::Review | Step::Error) {
            self.cta(208, h - 78, 170, 44, false);
            self.label(
                (208, h - 56, 170),
                &app.keys.caption(sc::CAL, 0x52, "Повторить"),
                15,
                700,
                if p.busy() { MUTED } else { WHITE },
                1,
            );
        }
        if p.step == Step::Review {
            self.cta(w - 258, h - 78, 222, 44, !p.busy());
            self.label(
                (w - 258, h - 56, 222),
                if p.checking() {
                    "Проверка выхода"
                } else {
                    "Применить   Enter"
                },
                15,
                700,
                if p.busy() { MUTED } else { BG },
                1,
            );
        } else if matches!(p.step, Step::Screen | Step::Error) && exercise::can_open(app) {
            self.cta(w - 258, h - 78, 222, 44, false);
            self.label(
                (w - 258, h - 56, 222),
                "Тест навыков   Tab",
                15,
                700,
                WHITE,
                1,
            );
        } else {
            self.label(
                (w - 416, h - 56, 380),
                &format!("Текущая поправка    {}", ms(saved)),
                15,
                600,
                WHITE,
                2,
            );
        }
    }
}
