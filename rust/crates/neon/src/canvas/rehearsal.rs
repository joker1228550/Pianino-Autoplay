//! The same logical rectangles drive the MIDI panel and pointer commands.
//! The keyboard reads only this take's input state, never the backing track.
use super::*;
use crate::desk::{pitch, time};
use crate::win::rehearsal::Panel;

const ROSE: u32 = 0xff859e;

#[derive(Clone, Copy)]
struct Area {
    w: i32,
    top: i32,
    height: i32,
    footer: i32,
}

impl Area {
    fn new(w: i32, h: i32) -> Self {
        let top = 126 + (h - 500).clamp(0, 168) / 6;
        Self {
            w,
            top,
            height: h - top - 134,
            footer: h - 50,
        }
    }
    fn row(self, percent: i32) -> i32 {
        self.top + self.height * percent / 100
    }
    fn split(self) -> i32 {
        self.w - (self.w / 3).clamp(292, 428)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Normal,
    Action,
    Selected,
    Disabled,
    Stop,
}
struct Button(usize, i32, i32, i32, &'static str, Style);

fn buttons(a: Area, m: &Panel) -> Vec<Button> {
    use Style::*;
    if !(1..=4).contains(&m.step) {
        return Vec::new();
    }
    let (w, foot) = (a.w, a.footer);
    let mut out = Vec::with_capacity(10);
    if m.step != 3 {
        let back = if m.step == 1 && m.returns_to_search() {
            "К поиску  Esc"
        } else if m.step == 1 {
            "В студию  Esc"
        } else {
            "Назад  Esc"
        };
        out.push(Button(
            27,
            36,
            foot,
            149,
            back,
            if m.step == 1 && m.input_closing() {
                Disabled
            } else {
                Normal
            },
        ));
    }
    let selected = |yes| if yes { Selected } else { Normal };
    let enabled = |yes| if yes { Action } else { Disabled };
    if matches!(m.step, 1 | 4) {
        let y = a.row(if m.step == 1 { 75 } else { 82 });
        let dynamics = if m.dynamics {
            "Динамика вкл."
        } else {
            "Динамика выкл."
        };
        let sustain = if m.sustain {
            "Педаль вкл."
        } else {
            "Педаль выкл."
        };
        out.extend([
            Button(0x44, w - 464, y, 204, dynamics, selected(m.dynamics)),
            Button(0x50, w - 248, y, 188, sustain, selected(m.sustain)),
            Button(
                0x52,
                if m.step == 1 { 356 } else { 197 },
                foot,
                178,
                "Открыть дубль",
                Normal,
            ),
        ]);
    }
    match m.step {
        1 => {
            let y = a.row(26) + 9;
            let ports = if m.ports.len() > 1 { Normal } else { Disabled };
            out.extend([
                Button(0x25, a.split() - 120, y, 43, "←", ports),
                Button(0x27, a.split() - 69, y, 43, "→", ports),
                Button(0x28, w - 154, y, 43, "↓", Normal),
                Button(0x26, w - 103, y, 43, "↑", Normal),
                Button(0x74, 197, foot, 147, "Обновить", Normal),
                Button(
                    13,
                    w - 252,
                    foot,
                    216,
                    "Проверить  Enter",
                    enabled(m.port < m.ports.len() && !m.input_closing()),
                ),
            ]);
        }
        2 if m.count == 0 => out.push(Button(
            13,
            w - 270,
            foot,
            234,
            "Записать дубль  Enter",
            enabled(m.verified),
        )),
        3 => out.push(Button(0x73, w - 262, foot, 226, "Завершить", Stop)),
        4 => {
            let y = a.row(50);
            let has_notes = m.take.as_ref().is_some_and(|t| t.attacks() > 0);
            out.extend([
                Button(
                    0x41,
                    w - 556,
                    y,
                    170,
                    "Оригинал",
                    selected(m.listening == 1),
                ),
                Button(
                    0x42,
                    w - 374,
                    y,
                    150,
                    "Дубль",
                    if has_notes {
                        selected(m.listening == 2)
                    } else {
                        Disabled
                    },
                ),
                Button(
                    0x73,
                    w - 212,
                    y,
                    152,
                    "Стоп",
                    if m.listening == 0 { Disabled } else { Normal },
                ),
                Button(
                    0x53,
                    w - 257,
                    foot,
                    221,
                    if m.saved {
                        "Сохранено"
                    } else {
                        "Сохранить"
                    },
                    enabled(!m.saved && has_notes),
                ),
            ]);
        }
        _ => {}
    }
    if m.step == 4 && m.listening != 0 {
        for b in &mut out {
            if b.0 == m.listening + 0x40 {
                b.0 = sc::PAUSE;
                b.4 = if m.paused {
                    "Продолжить"
                } else {
                    "Пауза"
                };
            }
        }
    }
    out
}

pub(crate) fn hit(w: i32, h: i32, x: i32, y: i32, app: &App) -> Option<usize> {
    let a = Area::new(w, h);
    buttons(a, &app.midi)
        .into_iter()
        .find_map(|Button(id, left, cy, width, _, style)| {
            let half = if cy == a.footer { 21 } else { 18 };
            (style != Style::Disabled
                && (left..left + width).contains(&x)
                && (cy - half..cy + half).contains(&y))
            .then_some(id)
        })
}

fn port_name(m: &Panel) -> String {
    match m.ports.get(m.port) {
        Some(name) => format!("№{}   ·   {}", m.port + 1, name),
        None => "Нет доступных входов".into(),
    }
}
fn channel(value: u8) -> String {
    if value == 0 {
        "Все".into()
    } else {
        value.to_string()
    }
}

fn notice(m: &Panel) -> &str {
    if !m.notice.is_empty() {
        return &m.notice;
    }
    if m.input_closing() {
        return crate::win::rehearsal::INPUT_CLOSING;
    }
    match m.step {
        1 if m.ports.is_empty() => "Подключите MIDI-клавиатуру и обновите список входов.",
        1 => "Выберите порт и канал. Если названия совпадают, проверьте вход одной нотой.",
        2 if m.count > 0 => "Дождитесь окончания отсчёта. Проверочная нота в дубль не попадёт.",
        2 if m.verified => "Если вы сыграли эту ноту, начните запись. До старта будет три секунды.",
        2 => "Сыграйте одну ноту на выбранной клавиатуре. Запись ещё не идёт.",
        3 => "Запись идёт в отдельную дорожку. Оригинал останется без изменений.",
        4 if m.take.as_ref().is_none_or(|t| t.attacks() == 0) => {
            "В дубле нет нот. Вернитесь к выбору входа и повторите запись."
        }
        4 if !m.saved && !m.restored => "Дубль ещё не сохранён. Сохраните его перед выходом.",
        _ => "Сравните оригинал и дубль. Для совпадения важны высота ноты и время нажатия.",
    }
}

impl Layout {
    pub fn accessible_rehearsal_back(
        &self,
        panel: &Panel,
    ) -> Option<(crate::accessibility::Bounds, &'static str)> {
        if panel.step != 1 {
            return None;
        }
        buttons(Area::new(self.w, self.h), panel)
            .into_iter()
            .find_map(|Button(key, x, y, width, label, _)| {
                (key == 27).then(|| (self.accessible_rect(x, y - 21, width, 42), label))
            })
    }

    pub fn accessible_rehearsal_status<'a>(
        &self,
        panel: &'a Panel,
    ) -> (crate::accessibility::Bounds, &'a str) {
        let area = Area::new(self.w, self.h);
        (
            self.accessible_rect(36, area.footer - 59, self.w - 72, 24),
            notice(panel),
        )
    }
}

impl Canvas<'_> {
    pub(super) fn rehearsal(&mut self, app: &App) {
        let a = Area::new(self.layout.w, self.layout.h);
        let w = a.w;
        let m = &app.midi;
        let interrupted = m.take.as_ref().is_some_and(|t| t.interrupted());
        let heading = match m.step {
            1 => "Репетиция с MIDI",
            2 if m.count > 0 => "Обратный отсчёт",
            2 => "Проверка входа",
            3 => "Запись дубля",
            4 if interrupted => "Неполный дубль",
            4 => "Сравнение дубля",
            _ => return,
        };
        let y = (a.top + 64) / 2;
        let alert = m.step == 3 || (m.step == 4 && interrupted);
        let accent = if alert { ROSE } else { CYAN };
        self.label(
            (36, y, w - 492),
            heading,
            23,
            500,
            if alert { ROSE } else { WHITE },
            0,
        );
        for (i, name) in ["Вход", "Проверка", "Запись", "Разбор"].iter().enumerate()
        {
            let x = w - 452 + i as i32 * 104;
            let here = m.step == i + 1;
            self.label(
                (x, y, 104),
                name,
                14,
                700,
                if here { accent } else { MUTED },
                1,
            );
            if here {
                self.beam(x + 26, y + 17, 52, 2, accent);
            }
        }
        self.panel(36, a.top, w - 72, a.height, accent);
        match m.step {
            1 => {
                let y = a.row(26);
                let right = a.split() + 24;
                self.label(
                    (60, y - 20, a.split() - 180),
                    if app.ci {
                        "Тестовый MIDI-вход"
                    } else {
                        "MIDI-вход"
                    },
                    14,
                    700,
                    MUTED,
                    0,
                );
                self.label(
                    (60, y + 10, a.split() - 196),
                    &port_name(m),
                    19,
                    700,
                    WHITE,
                    0,
                );
                self.bar(a.split(), y - 27, 1, 59, BORDER);
                self.label((right, y - 20, 96), "Канал", 14, 700, MUTED, 0);
                self.label(
                    (right, y + 10, w - right - 166),
                    &channel(m.channel),
                    19,
                    700,
                    CYAN,
                    0,
                );
            }
            2 | 3 => self.midi_monitor(a, m, app.ci),
            _ => self.midi_review(a, m, app.ci),
        }
        if matches!(m.step, 1 | 4) {
            let y = a.row(if m.step == 1 { 75 } else { 82 });
            self.bar(
                60,
                a.row(if m.step == 1 { 51 } else { 65 }),
                w - 120,
                1,
                BORDER,
            );
            self.label(
                (60, y - 12, w - 540),
                "Прослушивание дубля",
                16,
                700,
                WHITE,
                0,
            );
            self.label(
                (60, y + 13, w - 540),
                "Исходные события сохраняются",
                14,
                600,
                MUTED,
                0,
            );
        }
        self.label(
            (36, a.footer - 47, w - 72),
            notice(m),
            15,
            600,
            if m.notice.is_empty() { MUTED } else { WHITE },
            0,
        );
        self.bar(36, a.footer - 28, w - 72, 1, BORDER);
        if m.step == 3 {
            self.led(47, a.footer, 5, ROSE);
            self.label((66, a.footer, 170), "Запись MIDI", 16, 700, ROSE, 0);
            self.circle(248, a.footer, 4, CYAN);
            self.label((261, a.footer, 104), "Нажатие", 14, 700, WHITE, 0);
            self.circle(373, a.footer, 4, PURPLE);
            self.label(
                (386, a.footer, w - 667),
                "Удержание педалью",
                14,
                700,
                WHITE,
                0,
            );
        }
        for Button(k, x, cy, width, text, style) in buttons(a, m) {
            let half = if cy == a.footer { 21 } else { 18 };
            let ink = match style {
                Style::Disabled => {
                    self.round(x, cy - half, width, 2 * half, 10, 0x131526);
                    0x828cac
                }
                Style::Stop => {
                    self.round(x, cy - half, width, 2 * half, 11, ROSE);
                    self.wash(
                        (x + 1, cy - half + 1, width - 2, 2 * half - 2),
                        10,
                        0x531f38,
                        0x36172a,
                    );
                    ROSE
                }
                other => {
                    self.cta(x, cy - half, width, 2 * half, other == Style::Action);
                    match other {
                        Style::Selected => CYAN,
                        Style::Action => BG,
                        _ => WHITE,
                    }
                }
            };
            self.action_label((x, cy, width), &app.keys.caption(sc::MIDI, k, text), ink);
        }
    }

    fn midi_monitor(&mut self, a: Area, m: &Panel, ci: bool) {
        let w = a.w;
        let y = a.top + 29;
        let port = if ci {
            "Тестовый вход"
        } else {
            "Порт"
        };
        self.label(
            (60, y, w - 395),
            &format!(
                "{port} {}    ·    Канал {}",
                port_name(m),
                channel(m.channel)
            ),
            16,
            700,
            WHITE,
            0,
        );
        let (status, ink) = if m.step == 3 {
            (format!("Запись    {}", mmss(m.elapsed)), ROSE)
        } else if m.count != 0 {
            (format!("Начало через {} с", m.count), CYAN)
        } else if m.verified {
            ("Сигнал получен".into(), CYAN)
        } else {
            ("Жду нажатия".into(), MUTED)
        };
        self.label((w - 326, y, 266), &status, 19, 700, ink, 2);
        self.bar(60, y + 24, w - 120, 1, BORDER);
        let cy = a.top + 54 + (a.height - 123) / 4;
        let take = m.take.as_ref();
        let (note, velocity, ch) = m.last.map_or_else(
            || ("—".into(), 0, "—".into()),
            |(n, v, c)| (pitch(n), v, c.to_string()),
        );
        self.label((60, cy, 78), &note, 23, 500, CYAN, 0);
        self.label((143, cy, 99), &format!("Канал {ch}"), 14, 700, MUTED, 0);
        self.label(
            (247, cy, 96),
            &format!("Сила  {velocity}"),
            15,
            700,
            WHITE,
            0,
        );
        let span = w - 663;
        self.round(347, cy - 3, span, 6, 3, BORDER);
        self.round(347, cy - 3, span * i32::from(velocity) / 127, 6, 3, CYAN);
        let mut lit = [0; 128];
        if let Some(t) = take {
            let pedal = t.pedal();
            self.label(
                (w - 299, cy, 144),
                if pedal {
                    "Педаль нажата"
                } else {
                    "Педаль отпущена"
                },
                14,
                700,
                if pedal { PURPLE } else { MUTED },
                0,
            );
            self.label(
                (w - 154, cy, 94),
                &format!("Нот  {}", t.attacks()),
                14,
                700,
                WHITE,
                2,
            );
            for (idx, color) in lit.iter_mut().enumerate() {
                *color = if t.held(idx as u8) {
                    CYAN
                } else if t.sounding(idx as u8) {
                    PURPLE
                } else {
                    0
                };
            }
        } else {
            // The verification step remembers an attack, not its duration.
            self.label((w - 302, cy, 242), "Контрольная нота", 14, 700, MUTED, 2);
        }
        let bottom = a.top + a.height - 50;
        let top = cy + 30;
        let keys = Keyboard::new(0, 127, 60, w - 118);
        self.keyboard(keys, &lit, top, bottom);
        if m.step == 2
            && let Some((n, _, _)) = m.last
        {
            let key = keys.key(n);
            self.beam(key.x, top - 7, key.width, 3, CYAN);
        }
        for p in (0..=120).step_by(12) {
            let key = keys.key(p);
            self.label(
                (key.x + key.width / 2 - 17, bottom + 22, 34),
                &pitch(p),
                12,
                700,
                MUTED,
                1,
            );
        }
    }

    fn midi_review(&mut self, a: Area, m: &Panel, ci: bool) {
        let w = a.w;
        let y = a.row(18);
        let left = 60 + (w - 120) * 46 / 100;
        let right = 60 + (w - 120) * 73 / 100;
        let state = match (m.restored, m.saved, ci) {
            (true, _, _) => "Дубль из файла",
            (_, true, _) => "Дубль сохранён",
            (_, _, true) => "Тестовый дубль",
            _ => "Новый дубль",
        };
        self.label(
            (60, y - 14, left - 72),
            "Совпало с партией   ·   ±130 мс",
            14,
            700,
            MUTED,
            0,
        );
        let result = format!("{} из {}", m.matched, m.expected);
        self.label((60, y + 14, left - 72), &result, 20, 700, CYAN, 0);
        self.label(
            (left, y - 14, right - left - 8),
            "Сыграно нот",
            14,
            700,
            MUTED,
            0,
        );
        self.label(
            (left, y + 14, right - left - 8),
            &m.take.as_ref().map_or(0, |t| t.attacks()).to_string(),
            20,
            700,
            WHITE,
            0,
        );
        self.label((right, y - 14, w - right - 60), state, 14, 700, MUTED, 0);
        self.label(
            (right, y + 14, w - right - 60),
            &time(m.elapsed),
            20,
            700,
            WHITE,
            0,
        );
        self.bar(60, a.row(35), w - 120, 1, BORDER);
        let text = match m.listening {
            1 if m.paused => "Оригинал на паузе",
            2 if m.paused => "Дубль на паузе",
            1 => "Играет оригинал",
            2 => "Играет дубль",
            _ => "Сравнить на слух",
        };
        self.label(
            (60, a.row(50), w - 630),
            text,
            16,
            700,
            if m.listening == 0 { WHITE } else { CYAN },
            0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessible_input_back_and_status_use_the_visible_panel_geometry() {
        let mut panel = Panel::default();
        panel.step = 1;
        for (w, h, dpi) in [
            (880, 520, 96),
            (880, 520, 120),
            (1366, 768, 96),
            (1920, 1080, 144),
        ] {
            let mut layout = Layout::new(w, h, dpi);
            layout.offset = if layout.w >= 1160 && layout.h >= 680 {
                184
            } else {
                0
            };
            layout.w -= layout.offset;
            let (bounds, label) = layout.accessible_rehearsal_back(&panel).unwrap();
            assert_eq!(label, "В студию  Esc");
            let a = Area::new(layout.w, layout.h);
            let Button(_, x, y, width, actual, _) =
                buttons(a, &panel).into_iter().find(|b| b.0 == 27).unwrap();
            assert_eq!(label, actual);
            assert_eq!(bounds, layout.accessible_rect(x, y - 21, width, 42));
            let (status, text) = layout.accessible_rehearsal_status(&panel);
            assert_eq!(text, notice(&panel));
            assert!(text.contains("Подключите MIDI-клавиатуру"));
            assert!(status.y + status.height <= bounds.y);
            assert!(bounds.y + bounds.height <= f64::from(h));
            assert!(bounds.x >= 0. && bounds.x + bounds.width <= f64::from(w));
        }
        for step in [0, 2, 3, 4] {
            panel.step = step;
            assert!(
                Layout::new(880, 520, 96)
                    .accessible_rehearsal_back(&panel)
                    .is_none()
            );
        }
    }
}
