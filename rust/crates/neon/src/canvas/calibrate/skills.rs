use super::*;
use crate::skill_test::{COUNT, Group};
use crate::win::calibrate::exercise::Page;

fn legend(group: &Group) -> String {
    let keys = group
        .notes
        .iter()
        .map(|note| char::from(note.key).to_string())
        .collect::<Vec<_>>()
        .join(" + ");
    if group.notes[0].shift {
        format!("Shift + {keys}")
    } else {
        keys
    }
}

impl Canvas<'_> {
    pub(super) fn skills(&mut self, app: &App) {
        let p = &app.calibration;
        let (w, h) = (self.layout.w, self.layout.h);
        let mid = (TOP + h - 152) / 2;
        let width = w - 132;
        self.label((36, 108, w - 340), "Тест навыков", 24, 500, WHITE, 0);
        self.label((w - 302, 108, 266), "VIRTUAL PIANO", 14, 700, CYAN, 2);
        self.panel(36, TOP, w - 72, h - 152 - TOP, CYAN);
        let active = app.practice.as_ref().and_then(|t| t.skill.as_ref());
        let mut action = None;
        let hint;
        match &p.exercise {
            Page::Ready => {
                self.label(
                    (66, mid - 64, width),
                    "72 ГРУППЫ    /    ОКОЛО 28 СЕКУНД",
                    14,
                    700,
                    CYAN,
                    0,
                );
                self.label(
                    (66, mid - 21, width),
                    "Играйте в момент подсветки",
                    25,
                    600,
                    WHITE,
                    0,
                );
                self.label((66,mid+20,width),"Используйте физические клавиши латинской раскладки. Отпускайте их после удара.",15,500,WHITE,0);
                self.label(
                    (66, mid + 54, width),
                    "Для чёрных клавиш удерживайте Shift. В аккорде нажимайте все клавиши вместе.",
                    15,
                    500,
                    MUTED,
                    0,
                );
                hint = if !p.message.is_empty() {
                    p.message.clone()
                } else if let Some(skill) = active {
                    format!("Активный профиль    {:+.2} мс", skill.offset_ms()).replace('.', ",")
                } else if app.practice.is_none() {
                    "Пройдите тест и сохраните профиль; выбрать его можно в настройке Assist."
                        .to_owned()
                } else {
                    "Базовые настройки. Можно открыть сохранённый профиль или пройти тест."
                        .to_owned()
                };
                if app.practice.is_some() {
                    self.cta(208, h - 78, 170, 44, false);
                    self.label((208, h - 56, 170), "←  Открыть…", 15, 700, WHITE, 1);
                }
                if active.is_some() {
                    self.cta(392, h - 78, 170, 44, false);
                    self.label((392, h - 56, 170), "Базовые  →", 15, 700, WHITE, 1);
                }
                action = Some("Начать   Enter");
            }
            Page::Choice(next) => {
                let old = active.map_or(0., |s| s.offset_ms());
                let (title, detail, offset) = if let Some(next) = next {
                    let (rate, keys, chords) = next.skill.limits();
                    (
                        "Подключить профиль?",
                        format!(
                            "Нот/с   {rate}      Клавиш вместе   {keys}      Аккордов   {chords}"
                        ),
                        next.skill.offset_ms(),
                    )
                } else {
                    (
                        "Вернуться к базовым настройкам?",
                        "Копии профилей и история останутся на диске.".to_owned(),
                        0.,
                    )
                };
                self.label((66, mid - 62, width), "ПРОФИЛЬ НАВЫКОВ", 14, 700, CYAN, 0);
                self.label((66, mid - 21, width), title, 22, 600, WHITE, 0);
                self.label((66, mid + 19, width), &detail, 16, 600, WHITE, 0);
                self.label(
                    (66, mid + 56, width),
                    &format!("Поправка   {old:+.2} → {offset:+.2} мс").replace('.', ","),
                    16,
                    600,
                    MUTED,
                    0,
                );
                hint =
                    "Для следующей фиксированной или адаптивной партии Virtual Piano.".to_owned();
                action = Some("Применить   Enter");
            }
            Page::Playing(run, start) => {
                let time = start.elapsed().as_secs_f64() * 1000.;
                let mut next = run.upcoming(time);
                let current = next.next();
                let passed = run.groups.partition_point(|g| g.time + g.window < time);
                let tag = match current.map(|g| g.rate) {
                    Some(0) => "АККОРДЫ".to_owned(),
                    Some(rate) => format!("{rate} НОТ/С"),
                    None => "ЗАВЕРШЕНИЕ".to_owned(),
                };
                self.label((66, mid - 66, width), &tag, 14, 700, CYAN, 0);
                self.label(
                    (66, mid - 66, width),
                    &format!(
                        "Верно   {} / {COUNT}     Лишних   {}",
                        run.correct(),
                        run.wrong
                    ),
                    15,
                    600,
                    WHITE,
                    2,
                );
                let third = width / 3;
                if let Some(g) = current {
                    let left = g.time - time;
                    let lit = left.abs() <= g.window.min(45.);
                    self.round(66, mid - 36, third, 78, 12, if lit { CYAN } else { BORDER });
                    self.label(
                        (66, mid + 3, third),
                        &legend(g),
                        25,
                        700,
                        if lit { BG } else { WHITE },
                        1,
                    );
                    let span = (width - third - 16) / 4;
                    for (i, group) in next.enumerate() {
                        let x = 82 + third + i as i32 * span;
                        self.label(
                            (x, mid + 3, span - 6),
                            &legend(group),
                            if span < 130 { 15 } else { 17 },
                            600,
                            MUTED,
                            1,
                        );
                    }
                    let fill = (third as f64 * (1. - left / 500.).clamp(0., 1.)) as i32;
                    if fill > 0 {
                        self.bar(66, mid + 48, fill, 3, CYAN);
                    }
                }
                self.bar(66, mid + 73, width, 3, BORDER);
                if passed > 0 {
                    self.bar(
                        66,
                        mid + 73,
                        width * passed as i32 / COUNT as i32,
                        3,
                        PURPLE,
                    );
                }
                hint = "Играйте слева при вспышке. Справа показаны следующие клавиши.".to_owned();
            }
            Page::Review(card) => {
                let old = app
                    .practice
                    .as_ref()
                    .and_then(|t| t.skill.as_ref())
                    .map_or(0., |s| s.offset_ms());
                self.label((66, mid - 62, width), "РЕЗУЛЬТАТ ТЕСТА", 14, 700, CYAN, 0);
                self.label(
                    (66, mid - 21, width),
                    &format!(
                        "Верно   {} / {COUNT}      Лишних нажатий   {}",
                        card.correct, card.wrong
                    ),
                    22,
                    600,
                    WHITE,
                    0,
                );
                self.label(
                    (66, mid + 19, width),
                    &format!(
                        "Темп   {} нот/с      Клавиш вместе   {}      Подтверждено аккордов   {}",
                        card.rate,
                        card.width,
                        card.chords.len()
                    ),
                    16,
                    600,
                    WHITE,
                    0,
                );
                self.label(
                    (66, mid + 56, width),
                    &format!(
                        "Поправка   {old:+.1} → {:+.1} мс      Разброс   {:.1} мс",
                        card.offset, card.spread
                    )
                    .replace('.', ","),
                    16,
                    600,
                    MUTED,
                    0,
                );
                hint = if p.message.is_empty() {
                    if app.practice.is_some() {
                        "Новая копия в Practice/Skills применится при следующем старте Assist."
                    } else {
                        "Новая копия в Practice/Skills. Выберите её в настройке Assist перед игрой."
                    }
                    .to_owned()
                } else {
                    p.message.clone()
                };
                action = Some(if app.practice.is_some() {
                    "Применить   Enter"
                } else {
                    "Сохранить   Enter"
                });
            }
            Page::Rejected(reason) => {
                self.label((66, mid - 22, width), "Повторите тест", 24, 600, WHITE, 0);
                self.label((66, mid + 22, width), reason, 17, 600, MUTED, 0);
                hint = "Прежний профиль сохранён.".to_owned();
            }
        }
        self.label((36, h - 118, w - 72), &hint, 15, 600, MUTED, 0);
        self.cta(36, h - 78, 158, 44, false);
        self.label((36, h - 56, 158), "Отмена   Esc", 15, 700, WHITE, 1);
        if matches!(p.exercise, Page::Rejected(_) | Page::Review(_)) {
            self.cta(208, h - 78, 170, 44, false);
            self.label(
                (208, h - 56, 170),
                &app.keys.caption(sc::CAL, 0x52, "Повторить"),
                15,
                700,
                WHITE,
                1,
            );
        }
        if let Some(text) = action {
            self.cta(w - 258, h - 78, 222, 44, true);
            self.label((w - 258, h - 56, 222), text, 15, 700, BG, 1);
        }
    }
}
