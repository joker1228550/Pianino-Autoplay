//! One set of logical rectangles for the A/B view, its WAV summary and
//! pointer input. The blind view never derives text or colour from a voice.
use super::*;
use crate::desk::time;
use crate::win::sound::{BUFFER_PROFILE, BUILTIN_BANK, LEGACY_PREVIEW, OUTPUT, REMEMBER, midi};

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
    fn picker(self, midi: bool) -> Vec<Button> {
        let y = if midi {
            self.top + 26
        } else {
            self.row(36) - 22
        };
        let mut buttons = vec![
            Button(LEFT, 58, y, 54, 44),
            Button(RIGHT, self.w - 112, y, 54, 44),
            Button(BACK, 36, self.foot - 21, 154, 42),
            Button(APPLY, self.w - 252, self.foot - 21, 216, 42),
        ];
        if midi {
            buttons.extend([
                Button(midi::SOURCE_PREVIOUS, 58, self.top + 78, 54, 34),
                Button(midi::SOURCE_NEXT, self.w - 112, self.top + 78, 54, 34),
            ]);
            let width = (self.w - 128 - 7 * 8) / 8;
            for channel in 0..16 {
                buttons.push(Button(
                    midi::CHANNEL + channel,
                    64 + (channel as i32 % 8) * (width + 8),
                    self.top + 149 + (channel as i32 / 8) * 42,
                    width,
                    34,
                ));
            }
        } else {
            buttons.push(Button(
                LEGACY_PREVIEW,
                self.w - 270,
                self.heading() - 18,
                234,
                36,
            ));
            buttons.push(Button(
                BUFFER_PROFILE,
                132,
                self.row(63) - 18,
                self.w - 264,
                36,
            ));
            buttons.push(Button(REMEMBER, 202, self.foot - 21, self.w - 466, 42));
        }
        buttons
    }
    fn buttons(self) -> [Button; 15] {
        let w = self.w;
        let y = self.row(84);
        let ht = self.row(44) - self.top;
        let half = w / 2;
        [
            Button(BACK, 36, self.foot - 21, 154, 42),
            Button(APPLY, w - 252, self.foot - 21, 216, 42),
            Button(WAV, 202, self.foot - 21, 176, 42),
            Button(OUTPUT, 390, self.foot - 21, 170, 42),
            Button(BUILTIN_BANK, w - 590, self.heading() - 18, 186, 36),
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

#[cfg(test)]
mod legacy_preview_geometry_tests {
    use super::*;

    #[test]
    fn legacy_import_action_uses_free_heading_space_at_compact_and_large_sizes() {
        for (w, h) in [(850, 500), (880, 520), (1280, 720)] {
            let area = Area::new(w, h);
            let buttons = area.picker(false);
            assert_eq!(buttons.iter().filter(|b| b.0 == LEGACY_PREVIEW).count(), 1);
            for (i, Button(_, x, y, width, height)) in buttons.iter().enumerate() {
                assert!(*x >= 0 && *y >= 0 && x + width <= w && y + height <= h);
                for Button(_, xx, yy, ww, hh) in buttons.iter().skip(i + 1) {
                    assert!(
                        x + width <= *xx || xx + ww <= *x || y + height <= *yy || yy + hh <= *y
                    );
                }
            }
            let legacy = buttons.iter().find(|b| b.0 == LEGACY_PREVIEW).unwrap();
            assert!(legacy.2 + legacy.4 < area.top);
            assert!(!area.picker(true).iter().any(|b| b.0 == LEGACY_PREVIEW));
        }
    }
}

fn state(key: usize, app: &App) -> State {
    use State::*;
    let s = &app.sound;
    if !s.visible(key) {
        return Hidden;
    }
    let available = s.enabled(key);
    if available { Enabled } else { Disabled }
}

impl Layout {
    pub fn sound_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        if !app.sound.open {
            return None;
        }
        let area = Area::new(self.w, self.h);
        if let Some(picker) = &app.sound.picker {
            return area.picker(picker.midi().is_some()).into_iter().find_map(
                |Button(k, l, t, w, h)| {
                    (picker.enabled(k)
                        && (self.px(l)..self.px(l + w)).contains(&x)
                        && (self.px(t)..self.px(t + h)).contains(&y))
                    .then_some(k)
                },
            );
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

    pub fn accessible_sound_open(&self) -> crate::accessibility::Bounds {
        if self.r2_studio {
            return self
                .accessible_studio_header()
                .into_iter()
                .find(|(action, _)| *action == pianino_neon::studio_navigation::Action::Sound)
                .unwrap()
                .1;
        }
        let action = self.header_actions()[1];
        self.accessible_rect(action.left, 13, action.right - action.left, 38)
    }

    pub fn accessible_sound(&self, app: &App) -> Vec<(usize, crate::accessibility::Bounds)> {
        let a = Area::new(self.w, self.h);
        let buttons = if let Some(picker) = &app.sound.picker {
            a.picker(picker.midi().is_some())
        } else {
            a.buttons()
                .into_iter()
                .filter(|Button(key, ..)| {
                    app.sound.visible(*key)
                        && !(app.sound.midi_output.is_some() && matches!(*key, A | B))
                })
                .collect()
        };
        buttons
            .into_iter()
            .map(|Button(key, x, y, w, h)| (key, self.accessible_rect(x, y, w, h)))
            .collect()
    }

    pub fn accessible_sound_summary(
        &self,
        picker: bool,
        midi: bool,
    ) -> crate::accessibility::Bounds {
        let a = Area::new(self.w, self.h);
        if picker {
            if midi {
                self.accessible_rect(132, a.top + 26, self.w - 264, 44)
            } else {
                self.accessible_rect(132, a.row(36) - 22, self.w - 264, 44)
            }
        } else {
            self.accessible_rect(36, a.top, self.w - 72, (a.row(44) - a.top).max(44))
        }
    }

    pub fn accessible_sound_source(&self) -> crate::accessibility::Bounds {
        let a = Area::new(self.w, self.h);
        self.accessible_rect(132, a.top + 78, self.w - 264, 34)
    }
    pub fn accessible_legacy_preview(&self) -> crate::accessibility::Bounds {
        let a = Area::new(self.w, self.h);
        self.accessible_rect(58, a.row(12) - 12, self.w - 116, 24)
    }
    pub fn accessible_sound_position(&self) -> crate::accessibility::Bounds {
        let a = Area::new(self.w, self.h);
        self.accessible_rect(263, a.row(56) - 12, self.w - 526, 24)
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
            if s.midi_output.is_some() {
                "MIDI-выход   ·   запуск из студии"
            } else {
                s.bank_label()
            },
            14,
            600,
            MUTED,
            2,
        );
        if let Some(p) = &s.picker {
            self.output_picker(a, p, p.remember, &s.status);
            return;
        }
        let room = if summary {
            w - 72
        } else if s.bank_choice_visible() {
            w - 646
        } else {
            w - 448
        };
        self.label((36, a.heading(), room), &app.title, 23, 500, WHITE, 0);
        if summary {
            self.wav_summary(a, app);
        } else if let Some(target) = &s.midi_output {
            self.panel(36, a.top, w - 72, a.row(44) - a.top, PURPLE);
            self.label(
                (58, a.top + 28, w - 116),
                &target.port.name,
                20,
                600,
                WHITE,
                0,
            );
            let channels = (0..16)
                .filter(|&channel| target.channels.contains(channel))
                .map(|channel| (channel + 1).to_string())
                .collect::<Vec<_>>()
                .join(", ");
            self.label(
                (58, a.top + 59, w - 116),
                &format!("Исходный порт {} · каналы {channels}", target.source_port),
                15,
                500,
                MUTED,
                0,
            );
            self.sound_transport(a, app);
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
        } else if s.midi_output.is_some() {
            "Примените выход, затем нажмите «Слушать» в студии. Порт откроется только при запуске."
        } else if let Some(summary) = &s.output_summary {
            summary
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
                if s.midi_output.is_none() {
                    self.sound_choice(b, app, enabled);
                }
                continue;
            }
            let source;
            let label = match key {
                SOURCE => {
                    source = s.source.to_string();
                    &source
                }
                BUILTIN_BANK if s.bank_selection == pianino_preview::BankSelection::Builtin => {
                    "Банк: штатный"
                }
                BUILTIN_BANK => "Штатный банк",
                HIDE if s.blind => "Показать имена",
                HIDE => "Вслепую",
                PAUSE if s.phase == Phase::Paused => "Продолжить",
                PAUSE => "Пауза",
                STOP => "Стоп",
                BACK if s.confirm && !s.exporting => "Назад  Esc",
                BACK => "Отмена  Esc",
                OUTPUT if s.midi_output.is_some() => "MIDI-выход",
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
                    BUILTIN_BANK if s.bank_selection == pianino_preview::BankSelection::Builtin => {
                        CYAN
                    }
                    SOURCE => PURPLE,
                    _ => WHITE,
                }
            };
            self.action_label(
                (x, y + bh / 2, bw),
                &app.keys.caption(sc::SOUND, key, label),
                color,
            );
            if enabled && s.focus == key {
                self.beam(x + 12, y + bh - 4, (bw - 24).max(1), 2, CYAN);
            }
        }
    }

    fn output_picker(
        &mut self,
        a: Area,
        picker: &crate::win::sound::Picker,
        remember: bool,
        status: &str,
    ) {
        let w = a.w;
        let midi = picker.midi().is_some();
        self.label((36, a.heading(), w - 342), "Выход звука", 23, 600, WHITE, 0);
        self.panel(36, a.top, w - 72, a.height, PURPLE);
        let count = format!("{} / {}", picker.cursor + 1, picker.rows.len());
        let legacy = (!midi).then_some(picker.legacy.as_ref()).flatten();
        let heading = legacy.map_or(count, |source| source.preferences().label());
        self.label(
            (58, if midi { a.top + 13 } else { a.row(12) }, w - 116),
            &heading,
            15,
            600,
            CYAN,
            1,
        );
        self.label(
            (132, if midi { a.top + 48 } else { a.row(36) }, w - 264),
            &picker.row().label,
            19,
            600,
            WHITE,
            1,
        );
        if midi {
            self.label(
                (132, a.top + 95, w - 264),
                &picker.source_label(),
                16,
                600,
                WHITE,
                1,
            );
            self.label(
                (58, a.top + 132, w - 116),
                "Каналы только для Pianino · отметьте свободные каналы",
                14,
                500,
                MUTED,
                1,
            );
        } else {
            self.label(
                (58, a.row(85), w - 116),
                "Если выбранный выход отключится, звук остановится.",
                15,
                500,
                MUTED,
                1,
            );
        }
        self.label(
            (36, a.foot - 49, w - 72),
            if !status.is_empty() { status } else if !picker.row().available { "Выход недоступен. Подключите устройство и заново откройте список выходов." } else if midi { "MIDI-выход выбирается для текущего проигрывателя. Tab — следующий элемент, Enter — выбрать." } else { "Выход, профиль и громкость сохранятся после «Применить» в разделе «Звучание»." },
            14,
            500,
            MUTED,
            0,
        );
        for Button(key, x, y, width, height) in a.picker(midi) {
            let enabled = picker.enabled(key);
            if (midi::CHANNEL..midi::CHANNEL + 16).contains(&key) {
                let channel = key - midi::CHANNEL;
                let selected = picker.channels & (1 << channel) != 0;
                self.cta(x, y, width, height, false);
                let accent = if !enabled {
                    MUTED
                } else if selected {
                    CYAN
                } else {
                    WHITE
                };
                self.round(x + 9, y + 8, 18, 18, 5, accent);
                if selected {
                    self.label((x + 9, y + 17, 18), "✓", 14, 700, BG, 1);
                } else {
                    self.round(x + 10, y + 9, 16, 16, 4, SURFACE);
                }
                self.label(
                    (x + 32, y + height / 2, width - 38),
                    &(channel + 1).to_string(),
                    15,
                    600,
                    accent,
                    1,
                );
                if enabled && picker.focus == key {
                    self.beam(x + 6, y + height - 3, width - 12, 2, CYAN);
                }
                continue;
            }
            let label = match key {
                BACK => "Назад   Esc",
                APPLY => "Выбрать   Enter",
                REMEMBER if remember => "Запомнить при применении: да  R",
                REMEMBER => "Запомнить при применении: нет  R",
                BUFFER_PROFILE
                    if picker.buffer_profile
                        == pianino_output::latency::BufferProfile::LowLatency =>
                {
                    "Профиль: малая задержка  L"
                }
                BUFFER_PROFILE => "Профиль: устойчивый  L",
                LEGACY_PREVIEW => "Прежний звук…",
                LEFT | midi::SOURCE_PREVIOUS => "←",
                _ => "→",
            };
            if enabled {
                self.cta(x, y, width, height, key == APPLY);
            } else {
                self.round(x, y, width, height, 10, SURFACE);
            }
            let color = if !enabled {
                MUTED
            } else if key == APPLY {
                BG
            } else {
                WHITE
            };
            self.action_label((x, y + height / 2, width), label, color);
            if enabled && picker.focus == key {
                self.beam(
                    x + 8,
                    y + height - 4,
                    (width - 16).max(1),
                    2,
                    if key == APPLY { BG } else { CYAN },
                );
            }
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
        let midi = s.midi_output.is_some();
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
        let phase = if midi && !s.matching && s.phase != Phase::Error {
            format!("MIDI · {} нот", s.midi_notes)
        } else if s.matching || s.phase == Phase::Error {
            name.to_owned()
        } else {
            format!("{name}  {letter}")
        };
        self.label((36, y, 224), &phase, 16, 700, color, 0);
        self.label(
            (263, y, w - 526),
            &format!(
                "{}    {}",
                if midi {
                    "Старт MIDI"
                } else {
                    "Старт A/B"
                },
                time(s.anchor)
            ),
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
                "WAV   ·   44,1 кГц   ·   16 бит   ·   стерео",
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
                for buttons in [
                    area.buttons().to_vec(),
                    area.picker(false),
                    area.picker(true),
                ] {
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
