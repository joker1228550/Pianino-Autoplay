//! Track controls use the same logical rectangles for drawing and pointer input.
use super::*;
use crate::accessibility::{Bounds, Scroll};
use crate::notes::tracks as t;
use pianino_midi::legacy::MusicWorkspace;
use pianino_midi::mix::SLOTS;

const FIRST: i32 = 228;
const STRIDE: i32 = 48;
const SIDE: i32 = 340;
const ARCHIVE: usize = 2;

// These labels come from the old document. Keep them in their own line,
// without embedded breaks or direction controls affecting adjacent text.
fn workspace_label(name: &str) -> String {
    let line = name
        .split(|c: char| {
            c.is_whitespace() || c.is_control()
                || matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        })
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if line.is_empty() {
        return "Без названия".to_owned();
    }
    let mut chars = line.chars();
    let mut out: String = chars.by_ref().take(18).collect();
    if chars.next().is_some() {
        out.pop();
        out.push('…');
    }
    out
}

fn audio_time(frame: u64) -> String {
    millis(frame.saturating_mul(1_000_000) / u64::from(RATE))
}

fn voice_name(id: u16, compact: bool) -> String {
    if id >= 10_000 {
        format!("Канал {}", id - 9_999)
    } else if compact {
        format!("Дор. {}", id + 1)
    } else {
        format!("Дорожка {}", id + 1)
    }
}
fn span(low: u8, high: u8) -> String {
    if low == high {
        pitch(low)
    } else {
        format!("{}–{}", pitch(low), pitch(high))
    }
}
impl Layout {
    // Leave the same margin for the last row at every logical DPI.
    pub fn track_page(&self) -> usize {
        ((self.h - 308) / STRIDE).clamp(1, 32) as usize
    }
    fn track_rows(&self, r: &t::Rack) -> std::ops::Range<usize> {
        let n = self.track_page();
        let start = r.first_row(n);
        start..(start + n).min(r.voices.len())
    }
    pub fn accessible_track_scroll(&self, r: &t::Rack) -> Scroll {
        Scroll::new(
            r.first_row(self.track_page()),
            self.track_page(),
            r.voices.len(),
        )
    }
    pub fn accessible_track_list(&self) -> Bounds {
        self.accessible_rect(
            42,
            FIRST - STRIDE / 2,
            self.w - SIDE - 48,
            self.track_page() as i32 * STRIDE,
        )
    }
    pub fn accessible_track_row(&self, r: &t::Rack, index: usize) -> Bounds {
        let rows = self.track_rows(r);
        if !rows.contains(&index) {
            return Bounds::default();
        }
        self.accessible_rect(
            42,
            FIRST - 22 + (index - rows.start) as i32 * STRIDE,
            self.w - SIDE - 48,
            44,
        )
    }
    pub fn accessible_track_check(&self, r: &t::Rack, index: usize) -> Bounds {
        let rows = self.track_rows(r);
        if !rows.contains(&index) {
            return Bounds::default();
        }
        self.accessible_rect(54, FIRST - 9 + (index - rows.start) as i32 * STRIDE, 18, 18)
    }
    pub fn accessible_track_octave(&self, r: &t::Rack, index: usize) -> Bounds {
        let rows = self.track_rows(r);
        if !rows.contains(&index) {
            return Bounds::default();
        }
        self.accessible_rect(
            self.w - 470,
            FIRST - 14 + (index - rows.start) as i32 * STRIDE,
            66,
            28,
        )
    }
    pub fn accessible_tracks(&self, app: &App, r: &t::Rack) -> Vec<(usize, Bounds, String, bool)> {
        self.track_buttons(app, r)
            .into_iter()
            .map(|Button(key, x, y, w, label)| {
                let half = self.source_button_half(y, w);
                (
                    key,
                    self.accessible_rect(x, y - half, w, half * 2),
                    label.into(),
                    !unavailable(app, r, key),
                )
            })
            .collect()
    }
    pub fn accessible_track_slot(&self) -> Bounds {
        self.accessible_rect(self.w - 260, 238, 160, 36)
    }
    pub fn accessible_track_preset(&self) -> Bounds {
        self.accessible_rect(self.w - 257, 231, 154, 36)
    }
    pub fn accessible_track_cue(&self) -> Bounds {
        self.accessible_rect(self.w - 257, 319, 154, 36)
    }
    fn track_buttons(&self, app: &App, r: &t::Rack) -> Vec<Button> {
        let (w, h) = (self.w, self.h);
        let paused = app
            .audition
            .as_ref()
            .is_some_and(|(_, p)| p.read().0 == Phase::Paused);
        let mut buttons = vec![
            Button(t::A, w - 512, 93, 124, "A · До"),
            Button(t::B, w - 377, 93, 124, "B · После"),
            Button(
                sc::PAUSE,
                w - 243,
                93,
                112,
                if paused {
                    "Продолжить"
                } else {
                    "Пауза"
                },
            ),
            Button(sc::STOP, w - 121, 93, 85, "Стоп"),
            Button(t::EARLIER, w - 318, 143, 76, "−5 с"),
            Button(t::LATER, w - 112, 143, 76, "+5 с"),
            Button(
                27,
                36,
                h - 49,
                137,
                if r.workspace {
                    "Назад  Esc"
                } else {
                    "Отмена  Esc"
                },
            ),
            Button(
                t::APPLY,
                w - 232,
                h - 49,
                196,
                if r.focus == t::APPLY {
                    "Применить  Enter"
                } else {
                    "Применить"
                },
            ),
        ];
        if r.layer == ARCHIVE {
            buttons.push(Button(
                t::WORKSPACE,
                w - 640,
                93,
                118,
                if r.workspace {
                    "Мои ячейки"
                } else {
                    "Из файла"
                },
            ));
        }
        if app.book.root().sheet().is_some() {
            for (i, (x, width, text)) in [
                (w - 313, 88, "Клавиши"),
                (w - 218, 78, "MIDI"),
                (w - 133, 86, "Архив"),
            ]
            .into_iter()
            .enumerate()
            {
                buttons.push(Button(t::SOURCE + i, x, 198, width, text));
            }
        }
        if !r.voices.is_empty() {
            buttons.extend([
                Button(t::ALL, 36, 143, 108, "Все"),
                Button(t::MELODY, 155, 143, 186, "Мелодия и бас"),
                Button(
                    t::LIGHT,
                    352,
                    143,
                    136,
                    if r.plan.current.light {
                        "✓ Легко"
                    } else {
                        "Легко"
                    },
                ),
            ]);
            if r.workspace {
                buttons.extend(self.archive_options());
            } else {
                buttons.extend([
                    Button(t::PREV_SLOT, w - 306, 260, 42, "←"),
                    Button(t::NEXT_SLOT, w - 97, 260, 42, "→"),
                    Button(
                        t::STORE,
                        w - 305,
                        310,
                        121,
                        if r.confirm == t::STORE {
                            "Заменить?"
                        } else {
                            "Запомнить"
                        },
                    ),
                    Button(t::LOAD, w - 176, 310, 121, "Загрузить"),
                    Button(
                        t::ERASE,
                        w - 305,
                        354,
                        250,
                        if r.confirm == t::ERASE {
                            "Удалить вариант?"
                        } else {
                            "Очистить ячейку"
                        },
                    ),
                ]);
            }
            let rows = self.track_rows(r);
            if rows.start > 0 {
                buttons.push(Button(t::PREV_PAGE, 190, h - 49, 45, "←"));
            }
            if rows.end < r.voices.len() {
                buttons.push(Button(t::NEXT_PAGE, 245, h - 49, 45, "→"));
            }
            for (j, i) in rows.enumerate() {
                let y = FIRST + j as i32 * STRIDE;
                buttons.push(Button(t::DOWN + i, w - 509, y, 34, "−"));
                buttons.push(Button(t::UP + i, w - 399, y, 34, "+"));
            }
        }
        buttons
    }
    fn archive_options(&self) -> [Button; 5] {
        let w = self.w;
        [
            Button(t::PREV_PRESET, w - 306, 249, 42, "←"),
            Button(t::NEXT_PRESET, w - 97, 249, 42, "→"),
            Button(t::IMPORT, w - 305, 291, 250, "В черновик"),
            Button(t::PREV_CUE, w - 306, 337, 42, "←"),
            Button(t::NEXT_CUE, w - 97, 337, 42, "→"),
        ]
    }
    pub(super) fn track_hit(&self, app: &App, r: &t::Rack, x: i32, y: i32) -> Option<usize> {
        for Button(k, left, cy, width, _) in self.track_buttons(app, r) {
            if (left..left + width).contains(&x)
                && (y - cy).abs() <= self.source_button_half(cy, width)
            {
                return (!unavailable(app, r, k)).then_some(k);
            }
        }
        let rows = self.track_rows(r);
        if (42..self.w - SIDE - 6).contains(&x) && y >= FIRST - STRIDE / 2 {
            let i = rows.start + ((y - FIRST + STRIDE / 2) / STRIDE) as usize;
            if i < rows.end {
                return Some(if x < 86 { t::CHECK + i } else { t::ROW + i });
            }
        }
        None
    }
}
fn unavailable(app: &App, r: &t::Rack, k: usize) -> bool {
    match k {
        t::SOURCE..=t::LAST_SOURCE => !app.book.has_layer(k - t::SOURCE),
        sc::PAUSE => app.audition.is_none(),
        sc::STOP => !app.audition_busy(),
        t::ERASE | t::LOAD => r.plan.slots[r.slot].is_none(),
        t::PREV_PRESET | t::NEXT_PRESET => {
            t::workspace(&app.book).is_none_or(|ws| ws.track_presets.is_empty())
        }
        _ => false,
    }
}

impl Canvas<'_> {
    pub(super) fn tracks(&mut self, app: &App, r: &t::Rack) {
        let (w, h) = (self.layout.w, self.layout.h);
        let b = &app.book;
        let voices = r.voices.len();
        let enabled = r.enabled();
        let compact = r.layer == ARCHIVE && w < 970;
        self.label(
            (36, 93, if compact { 110 } else { 128 }),
            "Дорожки",
            23,
            700,
            WHITE,
            0,
        );
        let count = if voices == 0 {
            "Клавиши".into()
        } else if compact {
            format!("{enabled}/{voices}")
        } else {
            format!("Включено   {enabled} / {voices}")
        };
        let count_x = if compact { 151 } else { 168 };
        let count_end = if r.layer == ARCHIVE { w - 650 } else { w - 526 };
        self.label(
            (count_x, 93, count_end - count_x),
            &count,
            15,
            700,
            if voices != 0 && enabled == 0 {
                ROSE
            } else {
                CYAN
            },
            0,
        );
        if w >= 1010 {
            self.label((497, 143, w - 832), "Слушать с позиции", 14, 600, MUTED, 2);
        }
        self.label(
            (w - 239, 143, 124),
            &audio_time(r.anchor),
            16,
            700,
            WHITE,
            1,
        );
        self.panel(36, 173, w - SIDE - 36, h - 271, CYAN);
        self.panel(w - 324, 173, 288, h - 271, PURPLE);
        let rows = self.layout.track_rows(r);
        if voices == 0 {
            self.label((56, 143, w - 405), "Партия из документа", 16, 600, CYAN, 0);
            self.label((56, 222, w - 418), "Клавишная партия", 21, 700, WHITE, 0);
            self.label(
                (56, 261, w - 418),
                &format!(
                    "Нот   {}      ·      Изменено   {}",
                    r.base.song().notes.len(),
                    r.base.edits().len()
                ),
                16,
                600,
                CYAN,
                0,
            );
            self.label(
                (56, 310, w - 418),
                "Чтобы вернуться к своим правкам, нажмите «Применить».",
                14,
                600,
                MUTED,
                0,
            );
            self.label(
                (56, 338, w - 418),
                "Для выбора дорожек откройте поток MIDI или архив.",
                14,
                600,
                MUTED,
                0,
            );
        } else {
            self.track_list(app, r);
            self.track_range(r, FIRST - STRIDE / 2 + rows.len() as i32 * STRIDE);
        }
        self.track_presets(app, r);
        let hint = if let Some(s) = b.message {
            s
        } else if r.voices.is_empty() {
            "Tab   Выбрать действие      Enter   Выполнить      Esc   Отмена"
        } else if r.focus == t::LIGHT || app.hover == Some(t::LIGHT + 4) {
            "В режиме «Легко» из каждого аккорда звучит только верхняя нота."
        } else if r.focus == t::ALL || app.hover == Some(t::ALL + 4) {
            "«Все» включает дорожки, сбрасывает переносы и выключает режим «Легко»."
        } else if r.workspace {
            "«В черновик» переносит настройки дорожек. Выбор метки сразу задаёт позицию A/B.    Esc   К ячейкам"
        } else if r.layer == ARCHIVE
            && (r.focus == t::WORKSPACE || app.hover == Some(t::WORKSPACE + 4))
        {
            "«Из файла» открывает настройки дорожек, метки времени и фрагмент из рабочей области."
        } else {
            "↑ ↓   Дорожка      ← →   Октава      Пробел   Включить или выключить      Tab   Действие      Enter   Выполнить"
        };
        self.label(
            (37, h - 83, w - 74),
            hint,
            13,
            600,
            if b.error {
                ROSE
            } else if b.message.is_some() {
                CYAN
            } else {
                MUTED
            },
            0,
        );
        let paged = voices > self.layout.track_page();
        let x = if paged { 305 } else { 193 };
        let summary = if paged {
            format!("Дорожки   {}–{} из {voices}", rows.start + 1, rows.end)
        } else if let Some(end) = r.until
            && !r.workspace
        {
            format!("Фрагмент   {} – {}", audio_time(r.anchor), audio_time(end))
        } else if r.plan.current.light {
            "В аккорде звучит только верхняя нота".to_owned()
        } else if r.dirty() || r.layer != b.layers.active {
            "Вариант ещё не применён".to_owned()
        } else {
            "Текущий вариант".to_owned()
        };
        self.label((x, h - 49, w - 250 - x), &summary, 14, 600, MUTED, 0);
        for btn in self.layout.track_buttons(app, r) {
            self.track_button(app, r, btn)
        }
    }
    fn track_button(&mut self, app: &App, r: &t::Rack, Button(k, x, y, width, caption): Button) {
        let half = self.layout.source_button_half(y, width);
        let disabled = unavailable(app, r, k);
        let over = app.hover == Some(k + 4) && !disabled;
        let active = k == t::SOURCE + r.layer
            || k == t::LIGHT && r.plan.current.light
            || k == t::WORKSPACE && r.workspace
            || app
                .audition
                .as_ref()
                .is_some_and(|(a, _)| k == usize::from(*a) + 0x40);
        let focus = r.focus == k;
        let primary = focus && k == t::APPLY;
        let confirm = k == r.confirm;
        let accent = if confirm {
            GOLD
        } else if over || active {
            CYAN
        } else {
            PURPLE
        };
        if focus || over || active || confirm {
            self.round(
                x - 2,
                y - half - 2,
                width + 4,
                half * 2 + 4,
                12,
                if focus { PURPLE } else { accent },
            );
        }
        if disabled {
            self.round(x, y - half, width, half * 2, 10, mix(SURFACE, BG, 1, 3));
        } else if active || confirm {
            self.round(x, y - half, width, half * 2, 10, mix(SURFACE, accent, 1, 7));
        } else {
            self.cta(x, y - half, width, half * 2, primary)
        }
        let ink = if primary {
            BG
        } else if disabled {
            0x8189a9
        } else if active || over || confirm {
            accent
        } else {
            WHITE
        };
        if matches!(k, t::A | t::B) {
            self.triangle(x + 10, y, if k == t::A { PURPLE } else { CYAN });
            self.label((x + 26, y, width - 31), caption, 14, 700, ink, 1);
        } else {
            self.action_label((x, y, width), caption, ink);
        }
    }
    fn track_list(&mut self, app: &App, r: &t::Rack) {
        let w = self.layout.w;
        let wide = w >= 1060;
        self.label((88, 189, 116), "Дорожка", 13, 600, MUTED, 0);
        if wide {
            self.label((241, 189, w - 927), "Программа MIDI", 13, 600, MUTED, 0)
        }
        self.label((w - 661, 189, 53), "Нот", 13, 600, MUTED, 2);
        self.label((w - 597, 189, 78), "До сдвига", 13, 600, MUTED, 1);
        self.label((w - 502, 189, 130), "Октава", 13, 600, MUTED, 1);
        for (j, i) in self.layout.track_rows(r).enumerate() {
            let y = FIRST + j as i32 * STRIDE;
            let v = r.voices[i];
            let checked = r.plan.current.enabled(v.id);
            let octave = r.plan.current.octave(v.id);
            let current = i == r.cursor;
            let over = app.hover == Some(t::ROW + i + 4) || app.hover == Some(t::CHECK + i + 4);
            let ink = if checked { WHITE } else { MUTED };
            if current || over || checked {
                self.round(
                    42,
                    y - 22,
                    w - SIDE - 48,
                    44,
                    10,
                    mix(
                        SURFACE,
                        if current { PURPLE } else { CYAN },
                        if current || over { 3 } else { 1 },
                        19,
                    ),
                );
            }
            if current {
                self.beam(43, y - 11, 3, 22, PURPLE)
            }
            self.round(
                54,
                y - 9,
                18,
                18,
                5,
                if checked || over { CYAN } else { MUTED },
            );
            if checked {
                self.label((54, y, 18), "✓", 14, 700, BG, 1)
            } else {
                self.round(55, y - 8, 16, 16, 4, SURFACE)
            }
            self.label(
                (88, y, (w - 756).min(148)),
                &voice_name(v.id, w < 930),
                15,
                700,
                ink,
                0,
            );
            if wide {
                let program = match v.program {
                    -1 => "По умолчанию".into(),
                    n => format!("№ {}", n + 1),
                };
                self.label((241, y, w - 927), &program, 14, 600, MUTED, 0);
            }
            self.label((w - 661, y, 53), &v.count.to_string(), 15, 600, ink, 2);
            self.label((w - 597, y, 78), &span(v.min, v.max), 14, 600, ink, 1);
            let shift = if octave == 0 {
                "0".into()
            } else {
                format!("{octave:+}")
            };
            self.label(
                (w - 470, y, 66),
                &shift,
                16,
                700,
                if octave == 0 { ink } else { CYAN },
                1,
            );
        }
    }
    fn workspace_options(&mut self, r: &t::Rack, ws: &MusicWorkspace) {
        let left = self.layout.w - 305;
        let middle = left + 48;
        let presets = ws.track_presets.len() + 1;
        let cues = ws.bookmarks.len() + 2 + usize::from(ws.range_start_ms < ws.range_end_ms);
        let cue = if r.cue < cues {
            format!("Позиция A/B   {} / {cues}", r.cue + 1)
        } else {
            // A five-second step leaves the document's list of cues.
            "Позиция A/B".to_owned()
        };
        for (cy, heading, name) in [
            (
                249,
                format!("Настройка   {} / {presets}", r.preset + 1),
                t::preset_name(ws, r.preset),
            ),
            (337, cue, t::cue_name(ws, r.cue)),
        ] {
            self.label((middle, cy - 9, 154), &heading, 12, 600, MUTED, 1);
            self.label(
                (middle, cy + 9, 154),
                &workspace_label(name),
                15,
                700,
                WHITE,
                1,
            );
        }
        let start = audio_time(r.anchor);
        let time = if let Some(end) = r.until {
            format!("{start}   –   {}", audio_time(end))
        } else {
            start
        };
        self.round(left, 363, 250, 28, 9, mix(SURFACE, CYAN, 1, 11));
        self.label((left + 6, 377, 238), &time, 15, 700, CYAN, 1);
        if self.layout.h >= 610 {
            self.bar(left, 408, 250, 1, BORDER);
            let rows = r
                .preset
                .checked_sub(1)
                .and_then(|index| ws.track_presets.get(index))
                .map_or(&ws.tracks, |preset| &preset.tracks);
            let enabled = rows.iter().filter(|v| v.enabled).count();
            let shifted = rows.iter().filter(|v| v.octave_offset != 0).count();
            self.label((left, 431, 250), "В выбранной настройке", 15, 700, WHITE, 0);
            for (y, name, value) in [
                (
                    457,
                    "Включено дорожек",
                    format!("{enabled} / {}", rows.len()),
                ),
                (481, "С переносом октавы", shifted.to_string()),
            ] {
                self.label((left, y, 157), name, 14, 500, MUTED, 0);
                self.label((left + 161, y, 89), &value, 14, 700, WHITE, 2);
            }
        }
        if self.layout.h >= 700 {
            self.bar(left, 505, 250, 1, BORDER);
            self.label((left, 532, 250), "Сравнение A/B", 15, 700, WHITE, 0);
            self.label(
                (left, 557, 250),
                "Обе версии звучат с одной метки.",
                14,
                500,
                MUTED,
                0,
            );
            self.label(
                (left, 580, 250),
                "Фрагмент проигрывается один раз.",
                14,
                500,
                MUTED,
                0,
            );
        }
    }
    fn track_presets(&mut self, app: &App, r: &t::Rack) {
        let (w, h) = (self.layout.w, self.layout.h);
        let left = w - 305;
        if app.book.root().sheet().is_none() {
            self.label((left, 198, 250), "Варианты дорожек", 18, 700, WHITE, 0);
        }
        self.bar(left, 226, 250, 1, BORDER);
        if r.workspace
            && let Some(ws) = t::workspace(&app.book)
        {
            self.workspace_options(r, ws);
            return;
        }
        if r.voices.is_empty() {
            for (i, s) in [
                "Клавиши хранят свои правки.",
                "MIDI — события документа.",
                "Архив — исходная партия",
                "из рабочей области.",
            ]
            .into_iter()
            .enumerate()
            {
                self.label((left, 258 + i as i32 * 28, 250), s, 15, 600, MUTED, 0)
            }
            return;
        }
        let occupied = r.plan.slots[r.slot].is_some();
        self.label(
            (left + 45, 256, 160),
            &format!("Ячейка   {} / {SLOTS}", r.slot + 1),
            16,
            700,
            WHITE,
            1,
        );
        for (i, slot) in r.plan.slots.iter().enumerate() {
            let color = if i == r.slot {
                PURPLE
            } else if slot.is_some() {
                CYAN
            } else {
                BORDER
            };
            self.round(left + 46 + i as i32 * 10, 273, 8, 4, 2, color);
        }
        self.label(
            (left, 387, 250),
            if occupied {
                "В ячейке есть вариант"
            } else {
                "Ячейка свободна"
            },
            14,
            600,
            if occupied { CYAN } else { MUTED },
            1,
        );
        if h >= 620 {
            self.bar(left, 410, 250, 1, BORDER);
            for (j, s) in [
                "Вариант хранит дорожки,",
                "октавы и режим «Легко».",
                "Правки нот сохраняются отдельно.",
            ]
            .into_iter()
            .enumerate()
            {
                self.label((left, 437 + j as i32 * 23, 250), s, 14, 500, MUTED, 0)
            }
        }
        if h >= 700 {
            self.label((left, 533, 250), "Как сохранить", 15, 700, WHITE, 0);
            self.label(
                (left, 559, 250),
                "Примените вариант и сохраните",
                14,
                500,
                MUTED,
                0,
            );
            self.label((left, 581, 250), "проект в окне «Ноты».", 14, 500, MUTED, 0);
        }
    }
}

impl Canvas<'_> {
    // Show the selected register on all 128 MIDI keys when there is room
    // below the last row. The list never loses a row to this diagram.
    fn track_range(&mut self, r: &t::Rack, top: i32) {
        let room = self.layout.h - 98 - top;
        if room < 100 {
            return;
        }
        let v = r.voices[r.cursor];
        let shift = 12 * i16::from(r.plan.current.octave(v.id));
        let (lo, hi) = (i16::from(v.min) + shift, i16::from(v.max) + shift);
        let enabled = r.plan.current.enabled(v.id);
        let valid = lo >= 0 && hi <= 127;
        let color = if !enabled {
            MUTED
        } else if valid {
            CYAN
        } else {
            ROSE
        };
        let width = self.layout.w - SIDE - 72;
        let y = top + room / 10 + 19 + (room - 238).max(0) / 3;
        self.bar(54, top + 5, width, 1, BORDER);
        self.label(
            (54, y, width - 182),
            &format!("{}   ·   Диапазон", voice_name(v.id, false)),
            15,
            700,
            WHITE,
            0,
        );
        let caption = if !enabled {
            "Выключена".to_owned()
        } else if !valid {
            "Вне диапазона MIDI".to_owned()
        } else {
            span(lo as u8, hi as u8)
        };
        self.label((54 + width - 176, y, 176), &caption, 15, 700, color, 2);
        let key_y = y + room / 14 + 12;
        let free = top + room - key_y;
        let labels = free >= 86;
        let height = (free - if labels { 34 } else { 16 }).min(116);
        let left = |n: i32| 54 + width * n / 75;
        for black in [false, true] {
            let mut n = 0;
            for midi in 0..128_i16 {
                let dark = matches!(midi % 12, 1 | 3 | 6 | 8 | 10);
                if dark == black {
                    let mut x = left(n);
                    let mut size = left(n + 1) - x - 1;
                    let mut h = height;
                    if dark {
                        size = (size * 2 / 3).max(3);
                        x -= size / 2;
                        h = height * 3 / 5;
                    }
                    let selected = enabled && (lo..=hi).contains(&midi);
                    let ink = match (selected, dark) {
                        (true, true) => PURPLE,
                        (true, false) => CYAN,
                        (false, true) => BG,
                        (false, false) => 0x606b89,
                    };
                    self.round(x, key_y, size, h, 2, ink);
                    if !dark && midi % 12 == 0 && labels && (width >= 740 || midi % 24 == 12) {
                        self.label(
                            (x - 15, key_y + height + 16, size + 30),
                            &pitch(midi as u8),
                            12,
                            600,
                            MUTED,
                            1,
                        )
                    }
                }
                if !dark {
                    n += 1
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rack_scroll_places_visible_voice_fields_inside_the_painted_rows() {
        let mut book = Book::read(
            std::path::Path::new("tracks.mid"),
            include_bytes!("../../../../../fixtures/neon-etude.mid"),
        )
        .unwrap();
        book.open_rack().unwrap();
        for (width, height) in [(850, 500), (880, 520), (1024, 640), (1920, 1080)] {
            for dpi in [96, 120, 144, 192] {
                let layout = Layout::new(width, height, dpi);
                let rack = book.rack.as_mut().unwrap();
                rack.scroll_to(usize::MAX, layout.track_page());
                let scroll = layout.accessible_track_scroll(rack);
                let list = layout.accessible_track_list();
                assert!(
                    list.x >= 0.
                        && list.y >= 0.
                        && list.x + list.width <= width as f64
                        && list.y + list.height <= height as f64
                );
                for index in scroll.first..scroll.total {
                    let row = layout.accessible_track_row(rack, index);
                    assert!(
                        row.x >= list.x
                            && row.y >= list.y
                            && row.x + row.width <= list.x + list.width
                            && row.y + row.height <= list.y + list.height
                    );
                    for field in [
                        layout.accessible_track_check(rack, index),
                        layout.accessible_track_octave(rack, index),
                    ] {
                        assert!(
                            field.x >= row.x
                                && field.y >= row.y
                                && field.x + field.width <= row.x + row.width
                                && field.y + field.height <= row.y + row.height
                        );
                    }
                }
                assert_eq!(rack.cursor, 0);
                assert!(!rack.dirty() && !book.dirty());
            }
        }
    }

    #[test]
    fn file_labels_are_single_line_and_bounded() {
        assert_eq!(
            workspace_label("  \r\n\0\u{202e}\u{2067}\t"),
            "Без названия"
        );
        assert_eq!(
            workspace_label(" \u{feff}До\r\nприпева \t 🎹"),
            "До припева 🎹"
        );
        assert_eq!(workspace_label("Октавой ниже"), "Октавой ниже");
        let label = workspace_label(&"🎼".repeat(160));
        assert_eq!(label.chars().count(), 18);
        assert!(label.ends_with('…'));
    }

    #[test]
    fn archived_controls_fit_below_source_tabs_and_clear_the_clock() {
        for (w, h) in [(850, 500), (880, 520), (1280, 720)] {
            let layout = Layout::new(w, h, 96);
            let buttons = layout.archive_options();
            for (i, &Button(_, x, y, width, _)) in buttons.iter().enumerate() {
                let half = layout.source_button_half(y, width);
                assert!(x > w - 324 && x + width < w - 36 && y - half > 226 && y + half < 363);
                for &Button(_, left, cy, size, _) in &buttons[..i] {
                    assert!(
                        x + width <= left
                            || left + size <= x
                            || (y - cy).abs() > half + layout.source_button_half(cy, size)
                    );
                }
            }
        }
    }
}
