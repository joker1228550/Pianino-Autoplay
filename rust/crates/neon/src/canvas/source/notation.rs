//! A keyboard score is editable even while it is incomplete. Painting only
//! reads the pad's grapheme cells and the most recent diagnostic.
use super::*;
use crate::notes::pad::syntax::{Syntax, Token};
use crate::notes::writing::{
    APPLY, BACK, BODY, CATALOG, COPY, CUT, Editor, FIND, NEXT, PASTE, PLAY, PREV, REDO, SAVE,
    SAVE_AS, SELECT_ALL, TIMING, UNDO,
};

const INSET: i32 = 36;
const TOP: i32 = 158;
const LEFT: i32 = 108;

fn search_count(e: &Editor, key: String) -> (String, i32) {
    let p = &e.pad;
    let matches = p.matches();
    let selected = p.selection();
    let i = matches.partition_point(|m| m.start < selected.start);
    let current = if matches.get(i) == Some(&selected) {
        i + 1
    } else {
        0
    };
    let count = if p.query().is_empty() {
        key
    } else if current == 0 {
        format!("Найдено  {}", matches.len())
    } else {
        format!("{current} / {}", matches.len())
    };
    let right = if count.len() < 10 { 84 } else { 136 };
    (count, right)
}

impl Layout {
    /// Upper-left caret and lower edge of its row in physical client pixels.
    pub fn ime_anchor(&self, e: &Editor) -> (i32, i32, i32) {
        let (x, y, h) = if e.find {
            let Button(_, x, y, w, _) = self
                .writing_controls(e.can_save_as(), e.is_legacy())
                .find(|b| b.0 == FIND)
                .unwrap();
            let x = if e.pad.query().is_empty() {
                x + 34
            } else {
                x + w - search_count(e, String::new()).1 - 2
            };
            (x, y - 8, 16)
        } else {
            let (x, top, cw, ch, _, rows) = self.text_grid();
            let (row, col) = e.pad.position(e.pad.caret());
            let visible = row.saturating_sub(e.pad.top()).min(rows - 1);
            (x + col as i32 * cw, top + visible as i32 * ch, ch)
        };
        (self.xpx(x), self.px(y), self.px(y + h))
    }

    /// Text origin, advance, line height and visible capacity, in logical units.
    pub fn text_grid(&self) -> (i32, i32, i32, i32, usize, usize) {
        let (cw, ch) = if self.w >= 1040 && self.h >= 600 {
            (13, 27)
        } else {
            (12, 24)
        };
        let cols = ((self.w - LEFT - 62) / cw).max(1) as usize;
        let rows = ((self.h - TOP - 141) / ch).max(1) as usize;
        (LEFT, TOP, cw, ch, cols, rows)
    }

    pub(in crate::canvas) fn writing_controls(
        &self,
        can_copy: bool,
        legacy: bool,
    ) -> impl Iterator<Item = Button> {
        let w = self.w;
        let bottom = self.h - 49;
        let search = (w / 3).clamp(300, 400);
        let separate = can_copy.then(|| Button(SAVE_AS, w - 528, bottom, 144, "Сохранить как…"));
        let legacy_width = (w - 666).min(304) / 2;
        let timing = legacy.then_some(Button(
            TIMING,
            622,
            131,
            legacy_width,
            if legacy_width >= 130 {
                "Паузы и темп"
            } else {
                "Паузы…"
            },
        ));
        let catalog = legacy.then_some(Button(
            CATALOG,
            630 + legacy_width,
            131,
            legacy_width,
            "Каталог…",
        ));
        let (back, play, span, save) = if can_copy {
            (
                104,
                150,
                156,
                Button(SAVE, w - 372, bottom, 162, "Сохранить"),
            )
        } else {
            (
                128,
                176,
                162,
                Button(SAVE, w - 469, bottom, 232, "Сохранить черновик"),
            )
        };
        [
            Button(BACK, 36, bottom, back, "Назад"),
            Button(UNDO, 36, 131, 105, "Отменить"),
            Button(REDO, 149, 131, 108, "Повторить"),
            Button(CUT, 277, 131, 98, "Вырезать"),
            Button(COPY, 383, 131, 121, "Копировать"),
            Button(PASTE, 512, 131, 98, "Вставить"),
            Button(
                crate::win::versions::TEXT_ENTRY,
                w - 224 - search,
                89,
                84,
                "Версии",
            ),
            Button(FIND, w - 130 - search, 89, search, "Поиск"),
            Button(PREV, w - 122, 89, 39, "↑"),
            Button(NEXT, w - 75, 89, 39, "↓"),
            Button(PLAY, play, bottom, span, "Слушать"),
            save,
            Button(
                APPLY,
                w - 198 - if can_copy { 0 } else { 27 },
                bottom,
                if can_copy { 162 } else { 189 },
                "Применить",
            ),
        ]
        .into_iter()
        .chain(separate)
        .chain(timing)
        .chain(catalog)
    }

    pub(super) fn text_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        for Button(k, l, mid, w, _) in self.writing_controls(
            app.book.text.as_ref().is_some_and(Editor::can_save_as),
            app.book.text.as_ref().is_some_and(Editor::is_legacy),
        ) {
            if (l..l + w).contains(&x) && (mid - y).abs() <= self.source_button_half(mid, w) {
                return Some(k);
            }
        }
        let (l, t, cw, ch, cols, rows) = self.text_grid();
        ((l..=l + cols as i32 * cw).contains(&x) && (t..t + rows as i32 * ch).contains(&y))
            .then_some(BODY)
    }
}

fn token_color(token: Token) -> u32 {
    match token {
        Token::Plain => WHITE,
        Token::Muted => MUTED,
        Token::Timing => GOLD,
        Token::Chord => CYAN,
        Token::Rhythm => PURPLE,
    }
}

// A toolbar command can be narrower than its accelerator. Leave room
// for both lines instead of dropping an assigned key from the button.
fn stacked(w: i32, word: &str, key: &str) -> bool {
    !key.is_empty() && cap_width(key, w - 24 - word.chars().count() as i32 * 8) == 0
}

impl Canvas<'_> {
    pub(super) fn notation(&mut self, app: &App) {
        let e = app.book.text.as_ref().unwrap();
        let pad = &e.pad;
        let (w, h) = (self.layout.w, self.layout.h);
        self.label(
            (36, 89, 170),
            if e.is_legacy() {
                "Старый текст"
            } else {
                "Текст нот"
            },
            22,
            700,
            WHITE,
            0,
        );
        let (state, ink) = if e.saved && e.independent() && e.destination().is_some() {
            ("Черновик сохранён", CYAN)
        } else if e.saved && e.independent() && e.filename().is_some() {
            ("Открыт текст", CYAN)
        } else if e.saved && e.independent() {
            ("Новый черновик", MUTED)
        } else if e.saved && app.book.saved && e.error.is_some() {
            ("Черновик сохранён", CYAN)
        } else if e.saved {
            ("Без изменений", CYAN)
        } else {
            ("Не сохранено", GOLD)
        };
        self.led(190, 89, 3, ink);
        let room = w - 434 - (w / 3).clamp(300, 400);
        let state = if room < 150 && state == "Черновик сохранён" {
            "Сохранено"
        } else {
            state
        };
        self.label((203, 89, room), state, 14, 600, ink, 0);
        self.bar(267, 121, 1, 20, BORDER);
        for button in self.layout.writing_controls(e.can_save_as(), e.is_legacy()) {
            self.writing_control(app, e, button);
        }
        let (syntax, caret) = if app.measure_full_scan {
            // Paired --ci comparison only. Reproduce the M1.30 prefix scan
            // in the same executable with the same typeface and window.
            let first = pad.line(pad.top()).start;
            let caret = pad.caret();
            let (a, b) = (first.min(caret), first.max(caret));
            let mut near = Syntax::default();
            near.advance_in(&pad.text()[..a], pad.dialect());
            let mut far = near;
            far.advance_in(&pad.text()[a..b], pad.dialect());
            if first <= caret {
                (near, far)
            } else {
                (far, near)
            }
        } else {
            pad.syntax_positions()
        };
        let position = format!("Стр. {}     Столб. {}", caret.line + 1, caret.column + 1);
        if !e.is_legacy() {
            self.label((622, 131, w - 658), &position, 14, 600, MUTED, 2);
        }
        self.score_lines(e, syntax);
        if e.is_legacy() {
            self.label(
                (36, h - 113, w - 72),
                "[tu] аккорд   {tu} быстрый шаг   Паузы и длительности — в таблице правил",
                14,
                600,
                MUTED,
                0,
            );
        } else {
            self.notation_help();
        }
        let hint;
        let (status, color) = if app.history.warning.is_some() {
            (
                "Нет автокопии. Откройте «Версии» или сохраните черновик в файл.",
                GOLD,
            )
        } else if let Some(issue) = &e.error {
            (issue.message.as_str(), ROSE)
        } else if !e.status.is_empty() {
            (e.status.as_str(), CYAN)
        } else if e.find {
            (
                "Введите текст для поиска. Стрелки рядом с полем выбирают совпадение.",
                MUTED,
            )
        } else {
            let key = app.keys.label(sc::TEXT, SELECT_ALL);
            hint = if key.is_empty() {
                "Выделяйте текст мышью или стрелками с Shift. Колесо мыши прокручивает текст."
                    .to_owned()
            } else {
                format!(
                    "{key}   Выделить всё      Shift + стрелки   Выделить фрагмент      Колесо мыши   Прокрутка"
                )
            };
            (hint.as_str(), MUTED)
        };
        self.label((37, h - 84, w - 74), status, 14, 600, color, 0);
    }

    fn notation_help(&mut self) {
        let (w, y) = (self.layout.w, self.layout.h - 113);
        for (x, width, token, color, space, description) in [
            (36, 42, "[tu]", CYAN, 65, "аккорд"),
            (156, 26, "-", PURPLE, 55, "пауза"),
            (
                434,
                120,
                "<250,180,95>",
                GOLD,
                245,
                "шаг и длина в мс, сила нажатия",
            ),
            (826, 94, "<bpm=90>", GOLD, 58, "темп"),
            (1008, 45, "{tu}", PURPLE, 143, "вдвое быстрее"),
        ] {
            if x + width + space + 8 > w - INSET {
                continue;
            }
            self.round(x, y - 11, width, 22, 6, mix(SURFACE, color, 1, 8));
            self.label((x, y, width), token, 14, 700, color, 1);
            self.label((x + width + 8, y, space), description, 14, 600, MUTED, 0);
        }
        self.bar(258, y - 7, 1, 14, BORDER);
        self.label((273, y, 155), "Пробелы без пауз", 14, 600, WHITE, 0);
    }

    fn writing_control(&mut self, app: &App, e: &Editor, Button(id, x, y, w, name): Button) {
        let over = app.hover == Some(id + 4);
        let active = id == PLAY && e.playing || id == FIND && e.find;
        let primary = id == APPLY;
        let name = if primary && e.independent() {
            "Создать"
        } else {
            name
        };
        let half = self.layout.source_button_half(y, w);
        if over || active || e.focused == id || e.confirm == id {
            let edge = if e.confirm == id {
                GOLD
            } else if over || active {
                CYAN
            } else {
                PURPLE
            };
            self.round(x - 2, y - half - 2, w + 4, half * 2 + 4, 13, edge);
        }
        self.cta(x, y - half, w, half * 2, primary);
        let key = if e.find && id != PASTE {
            String::new()
        } else if id == BACK {
            "Esc".to_owned()
        } else {
            app.keys.label(sc::TEXT, id)
        };
        if id == FIND {
            self.writing_search(e, x, y, w, key);
            return;
        }
        let idle = match id {
            UNDO => !e.pad.can_undo(),
            REDO => !e.pad.can_redo(),
            COPY | CUT => e.pad.selection().is_empty(),
            PREV | NEXT => e.pad.matches().is_empty(),
            _ => false,
        };
        let ink = if primary {
            BG
        } else if active || over || e.focused == id {
            CYAN
        } else if idle {
            MUTED
        } else {
            WHITE
        };
        if e.confirm == id {
            self.action_label(
                (x, y, w),
                if id == BACK {
                    "Выйти?  Esc"
                } else {
                    "Применить?"
                },
                if primary { BG } else { GOLD },
            );
            return;
        }
        let (x, w, name) = if id == PLAY {
            if e.playing {
                self.round(x + 15, y - 6, 12, 12, 3, CYAN);
            } else {
                self.triangle(x + 15, y, CYAN);
            }
            (x + 36, w - 40, if e.playing { "Стоп" } else { name })
        } else {
            (x, w, name)
        };
        if key.is_empty() {
            self.action_label((x, y, w), name, ink);
        } else if stacked(w, name, &key) {
            self.label((x + 3, y - 6, w - 6), name, 13, 700, ink, 1);
            self.label(
                (x + 3, y + 7, w - 6),
                &key,
                11,
                700,
                if primary || idle { ink } else { CYAN },
                1,
            );
        } else {
            self.action_label((x, y, w), &format!("{name}  {key}"), ink);
        }
    }

    fn writing_search(&mut self, e: &Editor, x: i32, y: i32, w: i32, key: String) {
        let p = &e.pad;
        let empty = p.query().is_empty();
        let ink = if e.find { CYAN } else { MUTED };
        self.circle(x + 18, y - 2, 6, ink);
        self.circle(x + 18, y - 2, 4, 0x1c203a);
        for d in 0..5 {
            self.bar(x + 21 + d, y + 2 + d, 2, 2, ink);
        }
        let (count, right) = search_count(e, key);
        let matches = p.matches();
        self.label(
            (x + w - right, y, right - 11),
            &count,
            13,
            700,
            if !empty && matches.is_empty() {
                ROSE
            } else {
                ink
            },
            2,
        );
        let room = w - right - 38;
        if empty {
            self.label((x + 39, y, room - 6), "Поиск по тексту", 14, 600, MUTED, 0);
            if e.find {
                self.bar(x + 34, y - 8, 2, 16, CYAN);
            }
        } else {
            let n = (room / 12).max(1) as usize;
            self.label(
                (x + 34, y, room),
                p.query_tail(n),
                15,
                700,
                WHITE,
                if e.find { 2 } else { 0 },
            );
            if e.find {
                self.bar(x + 36 + room, y - 8, 2, 16, CYAN);
            }
        }
    }

    fn score_lines(&mut self, e: &Editor, mut syntax: Syntax) {
        let pad = &e.pad;
        let text = pad.text();
        let selection = pad.selection();
        let (x, top, cw, ch, cols, rows) = self.layout.text_grid();
        let (w, h) = (self.layout.w, self.layout.h);
        let (current, col) = pad.position(pad.caret());
        let height = rows as i32 * ch;
        let size = if ch < 27 { 17 } else { 19 };
        let edge = if e.error.is_some() { ROSE } else { CYAN };
        self.panel(INSET, top - 7, w - 2 * INSET, h - top - 125, edge);
        self.bar(x - 14, top, 1, height, BORDER);
        for guide in (8..cols).step_by(8) {
            self.bar(x + guide as i32 * cw - 1, top, 1, height, 0x1c2038);
        }
        let end = pad.line_count().min(pad.top() + rows);
        let mut offset = pad.line(pad.top()).start;
        let matches = pad.matches();
        let mut found = matches.partition_point(|m| m.end <= offset);
        for row in pad.top()..end {
            let line = pad.line(row);
            syntax.advance_in(&text[offset..line.start], pad.dialect());
            offset = line.end;
            let y = top + ch * (row - pad.top()) as i32;
            let middle = y + ch / 2;
            let focused = row == current;
            if focused {
                self.round(x - 7, y, w - x - 51, ch, 5, 0x202646);
                self.round(42, y + 3, 3, ch - 6, 2, CYAN);
            }
            if syntax.column == 0 {
                let ink = if focused { CYAN } else { MUTED };
                self.label(
                    (45, middle, 42),
                    &(syntax.line + 1).to_string(),
                    12,
                    600,
                    ink,
                    2,
                );
            } else {
                self.bar(78, middle, 8, 1, BORDER);
            }
            for (bytes, column, width) in pad.cells(row) {
                let px = x + column as i32 * cw;
                let span = width as i32 * cw;
                let glyph = &text[bytes.clone()];
                let mut ink = token_color(syntax.advance_in(glyph, pad.dialect()));
                while found < matches.len() && matches[found].end <= bytes.start {
                    found += 1;
                }
                let hit = matches.get(found).is_some_and(|m| m.start < bytes.end);
                let marked = selection.start < bytes.end && selection.end > bytes.start;
                let error = e
                    .error
                    .as_ref()
                    .is_some_and(|m| m.start < bytes.end && m.end > bytes.start);
                if marked {
                    self.bar_as(
                        Role::Selection,
                        px,
                        y,
                        span,
                        ch,
                        if error { 0x793852 } else { 0x395797 },
                    );
                    ink = WHITE;
                } else if error || hit {
                    let (fill, accent) = if error {
                        (0x552840, ROSE)
                    } else {
                        (0x493c34, GOLD)
                    };
                    self.bar_as(Role::Selection, px, y + 1, span, ch - 2, fill);
                    ink = accent;
                }
                if error {
                    self.bar_as(Role::Text, px, y + ch - 3, span, 2, ROSE);
                }
                if !matches!(glyph, " " | "\t") {
                    HudFace {
                        pixels: self.bitmap.pixels_mut(),
                        width: self.layout.width,
                        height: self.layout.height,
                        scale: self.layout.scale,
                        scale_y: self.layout.scale,
                        letters: self.letters,
                        palette: self.palette,
                        text_role: Role::Text,
                    }
                    .cell(
                        (px + self.layout.offset, middle, span),
                        glyph,
                        size,
                        ink,
                    );
                }
            }
            let end_col = if row + 1 < pad.line_count() && pad.line(row + 1).start == line.end {
                cols
            } else {
                pad.position(line.end).1
            };
            let last = x + end_col as i32 * cw;
            if line.end < selection.end && selection.start <= line.end && end_col < cols {
                self.bar_as(Role::Selection, last, y, cw / 2, ch, 0x395797);
            }
            if e.error
                .as_ref()
                .is_some_and(|m| m.start == line.end && m.end == m.start)
            {
                self.bar_as(Role::Text, last - 2, y + ch - 3, cw, 2, ROSE);
            }
            if focused && !e.find && e.focused == 0 {
                self.bar(x + col as i32 * cw - 1, y + 2, 2, ch - 4, CYAN);
            }
        }
        if text.is_empty() && e.error.is_none() {
            self.label(
                (x + 6, top + ch / 2, w - x - 80),
                "Введите ноты или вставьте текст из буфера обмена",
                16,
                600,
                MUTED,
                0,
            );
        }
        if pad.line_count() > rows {
            let thumb = (height * rows as i32 / pad.line_count() as i32).max(18);
            let track = height - thumb;
            let y = top + (track as usize * pad.top() / (pad.line_count() - rows)) as i32;
            self.round(w - 51, top, 4, height, 2, BORDER);
            self.round(w - 51, y, 4, thumb, 2, PURPLE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_score_control_and_cell_bounds_are_distinct() {
        for (w, h, dpi) in [
            (850, 500, 96),
            (880, 520, 96),
            (1280, 720, 96),
            (1280, 720, 144),
            (2560, 1440, 192),
        ] {
            let l = Layout::new(w, h, dpi);
            let (x, y, cw, ch, cols, rows) = l.text_grid();
            assert!(cols >= 56 && rows >= 8);
            assert!(x + cw * cols as i32 <= l.w - 62);
            assert!(y + ch * rows as i32 <= l.h - 141);
            for saved in [false, true] {
                let controls: Vec<_> = l.writing_controls(saved, false).collect();
                assert_eq!(controls.len(), 13 + usize::from(saved));
                let history: Vec<_> = controls
                    .iter()
                    .filter(|btn| btn.0 == crate::win::versions::TEXT_ENTRY)
                    .collect();
                assert_eq!(history.len(), 1);
                assert!(history[0].1 >= 321 && history[0].2 == 89);
                assert_eq!(controls.iter().any(|x| x.0 == SAVE_AS), saved);
                for (i, &Button(_, left, mid, width, _)) in controls.iter().enumerate() {
                    let half = l.source_button_half(mid, width);
                    assert!(left >= 36 && left + width <= l.w - 36);
                    assert!(mid - half > 64 && mid + half < l.h);
                    assert!(mid + half < y - 7 || mid - half > l.h - 132);
                    for &Button(_, other, cy, span, _) in &controls[..i] {
                        assert!(
                            (mid - cy).abs() > half + l.source_button_half(cy, span)
                                || left + width < other
                                || other + span < left
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn legacy_timing_and_catalog_controls_do_not_cover_editing_or_history() {
        for (w, h, dpi) in [
            (850, 500, 96),
            (880, 520, 96),
            (1280, 720, 96),
            (1280, 720, 144),
            (2560, 1440, 192),
        ] {
            let layout = Layout::new(w, h, dpi);
            for saved in [false, true] {
                let controls: Vec<_> = layout.writing_controls(saved, true).collect();
                assert_eq!(controls.len(), 15 + usize::from(saved));
                for key in [TIMING, CATALOG] {
                    let extra = controls.iter().find(|button| button.0 == key).unwrap();
                    assert!(extra.1 >= 622 && extra.1 + extra.3 <= layout.w - 36);
                    assert!(
                        extra.2 + layout.source_button_half(extra.2, extra.3)
                            < layout.text_grid().1 - 7
                    );
                    for button in controls.iter().filter(|button| button.0 != key) {
                        let half = layout.source_button_half(button.2, button.3);
                        assert!(
                            (extra.2 - button.2).abs()
                                > half + layout.source_button_half(extra.2, extra.3)
                                || extra.1 + extra.3 < button.1
                                || button.1 + button.3 < extra.1
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn parser_locations_and_colours_survive_wraps_and_comments() {
        let text = "; [q]\r\n[t; comment\nu]<250,180,95;100,70>";
        let mut pad = crate::notes::pad::Pad::new(text.into());
        pad.select(text.len(), text.len());
        let (mut visible, cursor) = pad.syntax_positions();
        assert_eq!((visible.line, visible.column), (2, 0));
        assert_eq!(token_color(visible.advance("u")), CYAN);
        assert_eq!(token_color(visible.advance("]")), CYAN);
        assert_eq!(token_color(visible.advance("<250,180,95;")), GOLD);
        assert_eq!(token_color(visible.advance("100,70>")), GOLD);
        assert_eq!(token_color(visible.advance("t")), WHITE);
        assert_eq!(
            (cursor.line, cursor.column),
            (2, text.split('\n').next_back().unwrap().len())
        );
    }
}
