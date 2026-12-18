//! One set of logical rectangles for the A/B view, its WAV summary and
//! pointer input. The blind view never derives text or colour from a voice.
use super::*;
use crate::desk::time;
use crate::win::sound::{OUTPUT, REMEMBER};

const A: usize = 0x41;
const B: usize = 0x42;
const HIDE: usize = 0x48;
const SOURCE: usize = 0x53;
const WAV: usize = 0x57;
const PAUSE: usize = 0x72;
const STOP: usize = 0x73;
const BACK: usize = 27;
const APPLY: usize = 13;
const LEFT: usize = 0x25;
const UP: usize = 0x26;
const RIGHT: usize = 0x27;
const DOWN: usize = 0x28;
const ROSE: u32 = 0xff94a5;

#[derive(Clone, Copy)]
struct Area {
    w: i32,
    top: i32,
    height: i32,
    foot: i32,
}

#[derive(Clone, Copy)]
struct Button(usize, i32, i32, i32, i32);

impl Area {
    fn new(w: i32, h: i32) -> Self {
        let top = 130 + (h - 500).clamp(0, 192) / 8;
        Self {
            w,
            top,
            height: h - top - 126,
            foot: h - 50,
        }
    }
    fn row(self, percent: i32) -> i32 {
        self.top + self.height * percent / 100
    }
    fn heading(self) -> i32 {
        (64 + self.top) / 2
    }
    fn picker(self) -> [Button; 5] {
        let y = self.row(48) - 22;
        [
            Button(LEFT, 58, y, 54, 44),
            Button(RIGHT, self.w - 112, y, 54, 44),
            Button(BACK, 36, self.foot - 21, 154, 42),
            Button(REMEMBER, 202, self.foot - 21, self.w - 466, 42),
            Button(APPLY, self.w - 252, self.foot - 21, 216, 42),
        ]
    }
    fn buttons(self) -> [Button; 14] {
        let w = self.w;
        let y = self.row(84);
        let ht = self.row(44) - self.top;
        let half = w / 2;
        [
            Button(BACK, 36, self.foot - 21, 154, 42),
            Button(APPLY, w - 252, self.foot - 21, 216, 42),
            Button(WAV, 202, self.foot - 21, 176, 42),
            Button(OUTPUT, 390, self.foot - 21, 170, 42),
            Button(SOURCE, w - 392, self.heading() - 18, 161, 36),
            Button(HIDE, w - 219, self.heading() - 18, 183, 36),
            Button(A, 36, self.top, half - 44, ht),
            Button(B, half + 8, self.top, w - half - 44, ht),
            Button(PAUSE, 36, y - 19, 155, 38),
            Button(STOP, 201, y - 19, 116, 38),
            Button(LEFT, 342, y - 19, 42, 38),
            Button(RIGHT, 446, y - 19, 42, 38),
            Button(DOWN, w - 188, y - 19, 42, 38),
            Button(UP, w - 78, y - 19, 42, 38),
        ]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Hidden,
    Disabled,
    Enabled,
}

fn state(key: usize, app: &App) -> State {
    use State::*;
    let s = &app.sound;
    if key == BACK {
        return Enabled;
    }
    if s.exporting || (s.confirm && key != APPLY) {
        return Hidden;
    }
    if s.duration == 0 && !s.matching && key != SOURCE {
        return Disabled;
    }
    let available = match key {
        OUTPUT => !s.blind && !s.matching && !s.phase.busy(),
        APPLY | WAV => !s.blind && !s.matching,
        PAUSE => matches!(s.phase, Phase::Playing | Phase::Paused),
        STOP => s.phase.busy() && s.phase != Phase::Stopping,
        DOWN => s.volume > 0,
        UP => s.volume < 100,
        LEFT => !s.matching && s.anchor > 0,
        RIGHT => !s.matching && s.anchor < s.last_anchor(),
        _ => !s.matching,
    };
    if available { Enabled } else { Disabled }
}

impl Layout {
    pub fn sound_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        if !app.sound.open {
            return None;
        }
        let area = Area::new(self.w, self.h);
        if app.sound.picker.is_some() {
            return area.picker().into_iter().find_map(|Button(k, l, t, w, h)| {
                ((self.px(l)..self.px(l + w)).contains(&x)
                    && (self.px(t)..self.px(t + h)).contains(&y))
                .then_some(k)
            });
        }
        area.buttons()
            .into_iter()
            .find_map(|Button(key, l, t, w, h)| {
                ((self.px(l)..self.px(l + w)).contains(&x)
                    && (self.px(t)..self.px(t + h)).contains(&y)
                    && state(key, app) == State::Enabled)
                    .then_some(key)
            })
    }
}

fn tone(second: bool) -> &'static str {
    if second {
        "Выразительное"
    } else {
        "Прежнее"
    }
}

impl Canvas<'_> {
    pub(super) fn sound(&mut self, app: &App) {
        let a = Area::new(self.layout.w, self.layout.h);
        let s = &app.sound;
        let w = a.w;
        let summary = s.confirm || s.exporting;
        let title = if s.exporting {
            "Сохранение WAV"
        } else if s.confirm {
            "Экспорт WAV"
        } else {
            "Звучание"
        };
        self.label((298, 32, 235), title, 16, 700, WHITE, 0);
        self.label(
            (w - 315, 32, 279),
            "Штатный банк   ·   Фортепиано",
            14,
            600,
            MUTED,
            2,
        );
        if let Some(p) = &s.picker {
            self.output_picker(a, p, p.remember);
            return;
        }
        let room = if summary { w - 72 } else { w - 448 };
        self.label((36, a.heading(), room), &app.title, 23, 500, WHITE, 0);
        if summary {
            self.wav_summary(a, app);
        } else {
            self.sound_transport(a, app);
        }
        let notice = if !s.status.is_empty() {
            &s.status
        } else if s.exporting {
            "Идёт запись. Нажмите Esc, чтобы отменить экспорт."
        } else if s.confirm {
            "Сохранится вся композиция с затуханием последней ноты."
        } else if s.matching {
            "Выравниваем громкость для сравнения…"
        } else if s.blind {
            "Имена скрыты. Сравните A и B на слух, затем выберите «Показать имена», чтобы узнать результат."
        } else {
            "Выберите A или B, чтобы послушать с общей точки. Стрелки ← и → сдвигают её на 5 с."
        };
        let ink = if s.error {
            ROSE
        } else if s.status.is_empty() {
            MUTED
        } else {
            WHITE
        };
        self.label((36, a.foot - 49, w - 72), notice, 15, 600, ink, 0);
        self.bar(36, a.foot - 28, w - 72, 1, BORDER);
        for b in a.buttons() {
            let Button(key, x, y, bw, bh) = b;
            let enabled = match state(key, app) {
                State::Hidden => continue,
                State::Disabled => false,
                State::Enabled => true,
            };
            if matches!(key, A | B) {
                self.sound_choice(b, app, enabled);
                continue;
            }
            let source;
            let label = match key {
                SOURCE => {
                    source = s.source.to_string();
                    &source
                }
                HIDE if s.blind => "Показать имена",
                HIDE => "Вслепую",
                PAUSE if s.phase == Phase::Paused => "Продолжить",
                PAUSE => "Пауза",
                STOP => "Стоп",
                BACK if s.confirm && !s.exporting => "Назад  Esc",
                BACK => "Отмена  Esc",
                OUTPUT if s.endpoint.is_some() => "Выход выбран",
                OUTPUT => "Аудиовыход",
                WAV => "Экспорт WAV",
                APPLY if s.confirm => "Сохранить  Enter",
                APPLY => "Применить  Enter",
                LEFT => "←",
                RIGHT => "→",
                DOWN => "↓",
                UP => "↑",
                _ => unreachable!(),
            };
            let color = if !enabled {
                self.round(x, y, bw, bh, 10, 0x14172b);
                0x8992b4
            } else {
                self.cta(x, y, bw, bh, key == APPLY);
                match key {
                    APPLY => BG,
                    HIDE if s.blind => CYAN,
                    SOURCE => PURPLE,
                    _ => WHITE,
                }
            };
            self.action_label(
                (x, y + bh / 2, bw),
                &app.keys.caption(sc::SOUND, key, label),
                color,
            );
        }
    }

    fn output_picker(&mut self, a: Area, picker: &crate::win::sound::Picker, remember: bool) {
        let w = a.w;
        self.label((36, a.heading(), w - 72), "Аудиовыход", 23, 600, WHITE, 0);
        self.panel(36, a.top, w - 72, a.height, PURPLE);
        let count = format!("{} / {}", picker.cursor + 1, picker.rows.len());
        self.label((132, a.row(20), w - 264), &count, 15, 600, CYAN, 1);
        self.label(
            (132, a.row(48), w - 264),
            &picker.rows[picker.cursor].1,
            19,
            600,
            WHITE,
            1,
        );
        self.label(
            (58, a.row(76), w - 116),
            "Если выбранный выход отключится, звук остановится.",
            15,
            500,
            MUTED,
            1,
        );
        self.label(
            (36, a.foot - 49, w - 72),
            "Выберите выход. Выход и громкость сохранятся только после «Применить» в разделе «Звучание».",
            14,
            500,
            MUTED,
            0,
        );
        for Button(key, x, y, width, height) in a.picker() {
            let label = match key {
                BACK => "Назад   Esc",
                APPLY => "Выбрать   Enter",
                REMEMBER if remember => "Запомнить при применении: да  R",
                REMEMBER => "Запомнить при применении: нет  R",
                LEFT => "←",
                _ => "→",
            };
            self.cta(x, y, width, height, key == APPLY);
            let color = if key == APPLY { BG } else { WHITE };
            self.action_label((x, y + height / 2, width), label, color);
        }
    }

    fn sound_choice(&mut self, b: Button, app: &App, enabled: bool) {
        let s = &app.sound;
        let Button(key, x, y, w, h) = b;
        let second = key == B;
        let chosen = enabled && s.second == second;
        let accent = if chosen { CYAN } else { MUTED };
        let cy = y + h / 2;
        let letter = if second { "B" } else { "A" };
        let name = if s.blind {
            if second {
                "Вариант B"
            } else {
                "Вариант A"
            }
        } else {
            tone(second)
        };
        let detail = if !enabled && s.error {
            "Звучание недоступно"
        } else if !enabled {
            "Подготовка звука…"
        } else if s.blind {
            "Нажмите для прослушивания"
        } else if second {
            "Педаль, динамика и высота тона"
        } else {
            "Как в прежних проектах"
        };
        self.panel(x, y, w, h, if chosen { CYAN } else { PURPLE });
        if chosen {
            self.beam(x + 26, y + 1, w - 52, 2, CYAN);
        }
        let left = x + 24;
        self.round(left, cy - 22, 44, 44, 13, mix(SURFACE, accent, 1, 7));
        self.label((left, cy, 44), letter, 20, 700, accent, 1);
        self.label(
            (x + 84, cy - 13, w - 142),
            name,
            20,
            700,
            if enabled { WHITE } else { MUTED },
            0,
        );
        self.label((x + 84, cy + 14, w - 100), detail, 14, 600, MUTED, 0);
        if enabled {
            self.triangle(x + w - 39, cy - 13, accent);
        }
    }

    fn sound_transport(&mut self, a: Area, app: &App) {
        let s = &app.sound;
        let w = a.w;
        let y = a.row(56);
        let v = a.row(84);
        let letter = if s.second { "B" } else { "A" };
        let (name, color) = match s.phase {
            _ if s.matching => ("Расчёт громкости", MUTED),
            Phase::Error => ("Ошибка вывода", ROSE),
            Phase::Playing => ("Играет", CYAN),
            Phase::Opening => ("Подключение", MUTED),
            Phase::Paused => ("Пауза", PURPLE),
            Phase::Stopping => ("Остановка", MUTED),
            _ => ("Выбрано", WHITE),
        };
        let phase = if s.matching || s.phase == Phase::Error {
            name.to_owned()
        } else {
            format!("{name}  {letter}")
        };
        self.label((36, y, 224), &phase, 16, 700, color, 0);
        self.label(
            (263, y, w - 526),
            &format!("Старт A/B    {}", time(s.anchor)),
            14,
            700,
            PURPLE,
            1,
        );
        self.label(
            (w - 260, y, 224),
            &format!("{}    /    {}", time(s.frame), time(s.duration)),
            15,
            700,
            WHITE,
            2,
        );
        let track_y = a.row(65);
        let at =
            |frame: u64| 40 + (frame.min(s.duration) * (w - 80) as u64 / s.duration.max(1)) as i32;
        let end = at(s.frame);
        self.round(40, track_y - 2, w - 80, 5, 2, 0x272b47);
        self.round(40, track_y - 2, end - 40, 5, 2, CYAN);
        self.led(end, track_y, 6, CYAN);
        self.circle(end, track_y, 3, WHITE);
        self.round(at(s.anchor) - 2, track_y - 9, 4, 18, 2, PURPLE);
        self.label((386, v, 58), "5 с", 15, 700, WHITE, 1);
        self.label((500, v, w - 704), "Громкость", 14, 600, MUTED, 2);
        self.label(
            (w - 143, v, 62),
            &format!("{}%", s.volume),
            15,
            700,
            WHITE,
            1,
        );
    }

    fn wav_summary(&mut self, a: Area, app: &App) {
        let s = &app.sound;
        let w = a.w;
        self.panel(36, a.top, w - 72, a.height, PURPLE);
        let split = w / 2;
        let duration = format!("00:00 — {}    ·    с затуханием", time(s.duration));
        let rows = [
            (60, 17, "Партия", s.source.as_str()),
            (split + 22, 17, "Звучание", tone(s.second)),
            (60, 50, "Вся композиция", duration.as_str()),
            (
                split + 22,
                50,
                "Формат",
                "WAV   ·   44,1 кГц   ·   16 бит   ·   моно",
            ),
        ];
        for (x, percent, label, value) in rows {
            let y = a.row(percent);
            self.label((x, y - 14, split - 83), label, 14, 600, MUTED, 0);
            self.label((x, y + 13, split - 83), value, 17, 700, WHITE, 0);
        }
        self.bar(60, a.row(67), w - 120, 1, BORDER);
        self.label(
            (60, a.row(83) - 14, w - 120),
            "Имя файла",
            14,
            600,
            MUTED,
            0,
        );
        self.label((60, a.row(83) + 13, w - 120), &s.file, 17, 700, CYAN, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_controls_have_disjoint_targets_at_every_scale() {
        for (width, height) in [
            (850, 500),
            (880, 520),
            (1024, 640),
            (1366, 768),
            (1920, 1080),
            (2560, 1440),
            (3840, 2160),
        ] {
            for dpi in [96, 120, 144, 168, 192] {
                let l = Layout::new(width, height, dpi);
                let area = Area::new(l.w, l.h);
                for buttons in [area.buttons().to_vec(), area.picker().to_vec()] {
                    for (i, &Button(key, x, y, w, h)) in buttons.iter().enumerate() {
                        let (left, top, right, bottom) =
                            (l.px(x), l.px(y), l.px(x + w), l.px(y + h));
                        assert!(left >= 0 && top >= 64 && right <= width && bottom <= height);
                        assert!(right > left && bottom > top);
                        for &Button(other, bx, by, bw, bh) in &buttons[..i] {
                            assert_ne!(key, other);
                            assert!(
                                right <= l.px(bx)
                                    || left >= l.px(bx + bw)
                                    || bottom <= l.px(by)
                                    || top >= l.px(by + bh)
                            );
                        }
                    }
                }
            }
        }
    }
}
