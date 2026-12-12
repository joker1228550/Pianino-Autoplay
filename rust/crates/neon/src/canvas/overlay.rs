//! The HUD shares the owner's sample clock and physical keyboard layout.
use super::*;
use crate::{hud::premultiply, keys::Mapping};
use std::cell::RefCell;

const KEY_INK: u32 = 0x0b1a31;

fn hud_keyboard(mapping: Mapping, assist: bool, low: u8, high: u8) -> Keyboard {
    // The two mappings begin and end on white keys. Never move the user's
    // keyboard when Assist hands a phrase to the automatic accompaniment.
    let mapped = |&p: &u8| mapping.label(p).is_some();
    let first = (0..=127).find(mapped).unwrap_or(36);
    let last = (0..=127).rfind(mapped).unwrap_or(84);
    if assist {
        Keyboard {
            first,
            last,
            left: 24,
            span: 720,
        }
    } else {
        // In ordinary playback include even the unmapped bass and treble.
        Keyboard::new(low.min(first), high.max(last), 24, 720)
    }
}

// A column covers four logical pixels. One bit per scanline for the entire
// note lane. The two masks are bounded independently of MIDI event density.
struct Occupancy([u128; 180]);

impl Occupancy {
    fn cells(r: Rect) -> (std::ops::Range<usize>, u128) {
        let x = |v: i32| (v - 24).clamp(0, 720) as usize;
        let y = |v: i32| (v - 60).clamp(0, 116);
        let rows = (1u128 << y(r.b)) - (1u128 << y(r.t));
        (x(r.l) / 4..x(r.r).div_ceil(4), rows)
    }
    fn mark(&mut self, r: Rect) {
        let (cols, rows) = Self::cells(r);
        for v in &mut self.0[cols] {
            *v |= rows;
        }
    }
    fn intersects(&self, r: Rect) -> bool {
        let (cols, rows) = Self::cells(r);
        self.0[cols].iter().any(|v| v & rows != 0)
    }
}

// Prefer the attack end of a sustained note. A short note keeps its exact
// duration and receives a legend in open space alongside its vertical lane.
fn note_legend(note: Rect, notes: &Occupancy, labels: &mut Occupancy) -> Option<(Rect, u32)> {
    let cx = ((note.l + note.r) / 2).clamp(31, 737);
    let tag = |top| Rect {
        l: cx - 7,
        r: cx + 7,
        t: top,
        b: top + 16,
    };
    if note.b - note.t >= 18 && note.r - note.l >= 11 {
        let inner = Rect {
            l: note.l + 1,
            r: note.r,
            ..tag(note.b - 17)
        };
        if !labels.intersects(inner) {
            labels.mark(inner);
            return Some((inner, KEY_INK));
        }
    }
    for r in [tag(note.t - 18), tag(note.b + 2)] {
        if r.t >= 61 && r.b <= 175 && !notes.intersects(r) && !labels.intersects(r) {
            labels.mark(r);
            return Some((r, WHITE));
        }
    }
    None
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GdiFlush() -> i32;
}

#[derive(Default)]
pub struct Storage(RefCell<Backdrop>);

#[derive(Default)]
struct Backdrop {
    pixels: Vec<u32>,
    size: (i32, i32),
    keyboard: Option<(Mapping, u8, u8)>,
    fonts: BTreeMap<(i32, i32), H>,
}
impl Drop for Backdrop {
    fn drop(&mut self) {
        for &font in self.fonts.values() {
            // SAFETY: label restores the previous font before returning.
            unsafe {
                DeleteObject(font);
            }
        }
    }
}

pub fn paint(dc: H, buf: &mut [u32], bounds: [i32; 4], app: &App) {
    let [_, _, width, height] = bounds;
    let layout = Layout {
        width,
        height,
        w: 768,
        h: 256,
        scale: width as f32 / 768.0,
    };
    let mut bg = app.overlay.0.borrow_mut();
    let keys = hud_keyboard(
        app.keyboard,
        app.practice.is_some(),
        app.chart.low,
        app.chart.high,
    );
    let signature = Some((app.keyboard, keys.first, keys.last));
    let changed = bg.size != (width, height) || bg.keyboard != signature;
    if changed {
        *bg = Backdrop::default();
        bg.size = (width, height);
        bg.keyboard = signature;
    }
    let mut c = Canvas {
        dc,
        layout: &layout,
        fonts: std::mem::take(&mut bg.fonts),
    };
    // SAFETY: layer supplies a private 32-bit DIB. The memory DC, brush and
    // pen remain selected for its lifetime. Flush before inspecting pixels.
    unsafe {
        SelectObject(dc, GetStockObject(8));
        SelectObject(dc, GetStockObject(18));
        SetBkMode(dc, 1);
    }
    if changed {
        c.round(1, 1, 765, 253, 21, 0x47537c);
        c.round(2, 2, 763, 251, 20, 0x111126);
        for i in 0..120 {
            let color = mix(CYAN, PURPLE, i, 119);
            let opacity = (60 - (60 - i).abs()).max(0);
            c.bar(24 + 6 * i, 1, 6, 2, mix(0x47537c, color, opacity, 60));
        }
        c.round(24, 59, 720, 117, 6, 0x080b19);
        for pitch in keys.first..=keys.last {
            if pitch % 12 == 0 {
                c.bar(keys.key(pitch).x, 60, 1, 115, 0x222846);
            }
        }
        for i in 0..4 {
            c.bar(24, 174 + i, 720, 1, mix(0x080b19, CYAN, 2 + i * i, 44));
        }
        c.bar(24, 178, 720, 1, 0x40b6b8);
        c.keyboard(keys, &[0; 128], 183, 232);
        for pitch in keys.first..=keys.last {
            c.key_legend(app.keyboard, keys, pitch, false);
        }
        c.round(24, 242, 720, 3, 2, 0x323458);
        // SAFETY: synchronize GDI before CPU access to the section.
        unsafe {
            GdiFlush();
        }
        bg.pixels.extend_from_slice(buf);
    } else {
        buf.copy_from_slice(&bg.pixels);
    }
    c.hud_header(app);
    c.hud_notes(app, keys);
    let progress = (720 * app.frame.min(app.duration) / app.duration) as i32;
    c.round(24, 242, progress, 3, 2, CYAN);
    bg.fonts = c.fonts;
    // SAFETY: finish all queued GDI writes before premultiplication.
    unsafe {
        GdiFlush();
    }
    premultiply(buf);
}

impl Canvas<'_> {
    fn hud_glyph(&mut self, area: Rect, label: &str, size: i32, ink: u32) {
        let &[symbol] = label.as_bytes() else { return };
        let mut r = self.rect(area.l, area.t, area.r - area.l, area.b - area.t);
        let px = self.layout.px(size).max(8).min((r.b - r.t).max(1));
        let width = ((px * 3 + 2) / 5).min((r.r - r.l - 1).max(1));
        // A fixed-pitch face keeps l, I, 1 and punctuation distinct. Use
        // grayscale antialiasing on transparent pixels. Negative widths
        // distinguish glyph entries from the header's positive font weights.
        let font = *self.fonts.entry((px, -width)).or_insert_with(|| {
            // SAFETY: CreateFontW consumes the terminated name synchronously.
            unsafe {
                CreateFontW(
                    -px,
                    width,
                    0,
                    0,
                    700,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    4,
                    1,
                    wide("Consolas").as_ptr(),
                )
            }
        });
        let unit = u16::from(symbol);
        // SAFETY: the mapping returns one ASCII character. Pass one UTF-16
        // unit, disable accelerator prefixes (literal &) and restore the DC.
        unsafe {
            let previous = SelectObject(self.dc, font);
            SetTextColor(self.dc, bgr(ink));
            DrawTextW(self.dc, &unit, 1, &mut r, 0x20 | 0x04 | 0x800 | 1);
            SelectObject(self.dc, previous);
        }
    }

    fn key_legend(&mut self, mapping: Mapping, keys: Keyboard, pitch: u8, pressed: bool) {
        let key = keys.key(pitch);
        let Some(label) = mapping.label(pitch) else {
            if pressed {
                self.circle(
                    key.x + key.width / 2,
                    if key.black { 202 } else { 222 },
                    2,
                    KEY_INK,
                );
            }
            return;
        };
        let (t, b, size) = if key.black {
            (185, 207, 15)
        } else {
            (212, 230, 16)
        };
        let ink = if key.black && !pressed {
            WHITE
        } else {
            KEY_INK
        };
        self.hud_glyph(
            Rect {
                l: key.x,
                r: key.x + key.width,
                t,
                b,
            },
            label,
            size,
            ink,
        );
    }

    fn hud_header(&mut self, app: &App) {
        if app.placement.editing() {
            let opt = app.placement.settings();
            self.label(
                (24, 22, 475),
                "Стрелки — сдвиг    ± масштаб    PgUp / PgDn — фон",
                14,
                700,
                WHITE,
                0,
            );
            let motion = if opt.still { "выкл." } else { "вкл." };
            let line = format!(
                "Непрозрачность {}%    R — движение {motion}",
                (100 * u16::from(opt.opacity) + 127) / 255
            );
            self.label((24, 41, 440), &line, 13, 600, MUTED, 0);
            self.label(
                (480, 32, 263),
                "Enter — применить    Esc — отменить",
                13,
                700,
                CYAN,
                2,
            );
            return;
        }
        let (status, ink) = match app.state {
            Phase::CountIn => ("Вступление", CYAN),
            Phase::CountPaused => ("Пауза", PURPLE),
            Phase::Playing => ("Воспроизведение", CYAN),
            Phase::Paused => ("Пауза", PURPLE),
            Phase::Opening => ("Подключение", MUTED),
            Phase::Stopping => ("Остановка", MUTED),
            Phase::Error => ("Ошибка вывода", 0xff959e),
            Phase::Finished => ("Завершено", CYAN),
            Phase::Ready => ("Готово", MUTED),
            Phase::Stopped => ("Остановлено", MUTED),
        };
        let paused = matches!(app.state, Phase::Paused | Phase::CountPaused);
        self.round(24, 16, 34, 32, 10, mix(SURFACE, ink, 33, 100));
        self.round(25, 17, 32, 30, 9, mix(SURFACE, ink, 12, 100));
        if paused {
            self.round(35, 25, 4, 15, 2, ink);
            self.round(43, 25, 4, 15, 2, ink);
        } else {
            for (i, h) in [7, 15, 21, 11].into_iter().enumerate() {
                self.round(32 + 5 * i as i32, 32 - h / 2, 3, h, 2, ink);
            }
        }
        if let Some(t) = app
            .practice
            .as_ref()
            .filter(|_| app.state == Phase::Playing)
        {
            let s = &t.session;
            let key = t.cue(&app.chart, app.keyboard).unwrap_or("—");
            let line = format!(
                "{}   ·   {} / {}",
                s.level().label(),
                s.score().results.hits(),
                s.total()
            );
            self.label((71, 32, 145), &line, 15, 700, ink, 0);
            self.cta(220, 16, 34, 32, true);
            self.label((220, 32, 34), key, 17, 700, BG, 1);
        } else {
            self.label((72, 32, 185), status, 17, 700, ink, 0);
        }
        self.bar(267, 23, 1, 18, 0x3a4d66);
        self.label(
            (283, 32, 138),
            &format!("{}   /   {}", mmss(app.frame), mmss(app.duration)),
            15,
            600,
            WHITE,
            0,
        );
        let [play, pause, stop] = app.keys.0;
        let commands = if paused {
            format!("F{pause}  Продолжить      F{stop}  Стоп")
        } else if matches!(app.state, Phase::Playing | Phase::CountIn) {
            format!("F{pause}  Пауза      F{stop}  Стоп")
        } else if app.state.busy() {
            format!("F{stop}  Стоп")
        } else {
            format!("F{play}  Начать      P  Настроить")
        };
        if app.keyboard == Mapping::Virtual {
            let hint = if app.practice.is_some() && app.state.busy() {
                "Shift для чёрных    ·    Ins  HUD    ·    Home  Вид"
            } else {
                "Чёрные клавиши с Shift    ·    H  HUD"
            };
            self.label((450, 22, 294), &commands, 14, 600, WHITE, 2);
            self.label((422, 42, 322), hint, 13, 600, MUTED, 2);
        } else {
            self.label((450, 32, 294), &commands, 14, 600, MUTED, 2);
        }
    }

    fn hud_notes(&mut self, app: &App, keys: Keyboard) {
        let current = app.frame;
        let moving = !app.placement.settings().still;
        let range = keys::HUD;
        let origin = if moving {
            current
        } else {
            current / range * range
        };
        let y = |t: u64| 176 - (t.saturating_sub(origin).min(range) * 115 / range) as i32;
        let mut lit = [0u32; 128];
        let assist = app.practice.is_some();
        let bars = || {
            app.chart
                .hud_notes(current, origin + range, assist)
                .filter(|n| (keys.first..=keys.last).contains(&n.pitch))
                .map(|n| {
                    let key = keys.key(n.pitch);
                    let live =
                        n.start <= current && matches!(app.state, Phase::Playing | Phase::Paused);
                    let width = (key.width - 3).max(3);
                    let l = key.x + (key.width - width) / 2;
                    let t = y(n.end);
                    let b = if live { 176 } else { y(n.start) - 1 };
                    let r = Rect {
                        l,
                        t,
                        r: l + width,
                        b: b.max(t + 3).min(176),
                    };
                    (n, live, r)
                })
        };
        let mut occupied = Occupancy([0; 180]);
        for (n, live, rect) in bars() {
            occupied.mark(rect);
            let (x, a, breadth, len) = (rect.l, rect.t, rect.r - rect.l, rect.b - rect.t);
            let color = [CYAN, PURPLE, 0x84addf, 0xf9ba85][usize::from(n.voice % 4)];
            let shade = if live {
                color
            } else {
                mix(0x111d34, color, 74 + i32::from(n.velocity) / 5, 100)
            };
            if len >= 5 {
                self.round(x - 3, a, breadth + 6, len, 5, mix(0x080b19, shade, 11, 100));
            }
            self.round(
                x - 1,
                a - 1,
                breadth + 2,
                len + 2,
                4,
                mix(0x080b19, shade, 27, 100),
            );
            self.round(x, a, breadth, len, 3, shade);
            if assist {
                self.bar(x, a, breadth.min(2), len, WHITE);
            } else if live {
                lit[usize::from(n.pitch)] = color;
                self.bar(x, 174, breadth, 3, WHITE);
            }
        }
        // Draw in attack order after every bar is known. A later note never
        // obscures an earlier cue. Keep the countdown completely unobstructed.
        let mut labels = Occupancy([0; 180]);
        if app.countdown != 0 {
            labels.mark(Rect {
                l: 335,
                r: 433,
                t: 71,
                b: 163,
            });
        }
        let mut last = [u64::MAX; 128];
        for (n, _, rect) in bars() {
            let i = usize::from(n.pitch);
            if last[i] == n.start {
                continue; // Simultaneous unisons share one physical key.
            }
            last[i] = n.start;
            if let Some(symbol) = app.keyboard.label(n.pitch)
                && let Some((area, ink)) = note_legend(rect, &occupied, &mut labels)
            {
                self.hud_glyph(area, symbol, 14, ink);
            }
        }
        self.played(app, &mut lit);
        // Repaint only depressed keys and their neighbouring black keys over
        // the static keyboard. Long holds are present at the left boundary.
        for black in [false, true] {
            for pitch in keys.first..=keys.last {
                let k = keys.key(pitch);
                if k.black != black {
                    continue;
                }
                let i = usize::from(pitch);
                let color = lit[i];
                if !black && color != 0 {
                    self.round(k.x, 183, k.width, 49, 4, color);
                    self.bar(k.x + 2, 183, k.width - 4, 2, WHITE);
                    self.key_legend(app.keyboard, keys, pitch, true);
                } else if black && (color != 0 || lit[i - 1] != 0 || lit[i + 1] != 0) {
                    self.round(k.x - 1, 182, k.width + 2, 31, 4, 0x080917);
                    self.round(
                        k.x,
                        183,
                        k.width,
                        26,
                        3,
                        if color == 0 { 0x1b203a } else { color },
                    );
                    self.round(
                        k.x + 2,
                        185,
                        k.width - 4,
                        3,
                        1,
                        if color == 0 { 0x333c5a } else { WHITE },
                    );
                    self.key_legend(app.keyboard, keys, pitch, color != 0);
                }
            }
        }
        if app.countdown != 0 {
            self.panel(337, 73, 94, 88, CYAN);
            self.label(
                (344, 106, 80),
                &app.countdown.to_string(),
                38,
                700,
                WHITE,
                1,
            );
            self.label((342, 140, 84), "До старта", 12, 600, CYAN, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assist_fits_every_mapped_key_even_for_an_extreme_accompaniment() {
        for (mapping, first, last) in [(Mapping::Virtual, 36, 96), (Mapping::Studio, 48, 84)] {
            let k = hud_keyboard(mapping, true, 0, 127);
            assert_eq!((k.first, k.last), (first, last));
            for pitch in k.first..=k.last {
                let key = k.key(pitch);
                assert!(key.width >= 12 && key.x >= 24 && key.x + key.width <= 744);
                assert_eq!(mapping.label(pitch).unwrap().len(), 1);
            }
            let all = hud_keyboard(mapping, false, 0, 127);
            assert_eq!((all.first, all.last), (0, 127));
            let small = hud_keyboard(mapping, false, 60, 61);
            assert!(small.first <= first && small.last >= last);
        }
    }

    #[test]
    fn cue_placement_respects_short_attacks_chords_and_field_edges() {
        let mut notes = Occupancy([0; 180]);
        let mut labels = Occupancy([0; 180]);
        let short = Rect {
            l: 24,
            t: 61,
            r: 33,
            b: 64,
        };
        let long = Rect {
            l: 100,
            t: 122,
            r: 116,
            b: 176,
        };
        notes.mark(short);
        notes.mark(long);
        let (a, short_ink) = note_legend(short, &notes, &mut labels).unwrap();
        assert!(a.t > short.b && a.l >= 24 && !notes.intersects(a));
        assert_eq!(short_ink, WHITE);
        let (b, long_ink) = note_legend(long, &notes, &mut labels).unwrap();
        assert!(b.l >= long.l && b.r <= long.r && b.t >= long.t && b.b < long.b);
        assert_eq!(long_ink, KEY_INK);
        let near = Rect {
            l: 30,
            r: 40,
            ..short
        };
        assert!(note_legend(near, &notes, &mut labels).is_none());
        let edge = Rect {
            l: 737,
            r: 744,
            t: 172,
            b: 176,
        };
        notes.mark(edge);
        let (c, _) = note_legend(edge, &notes, &mut labels).unwrap();
        assert!(c.r <= 744 && c.b < edge.t);
        let fast = Rect {
            l: 101,
            r: 110,
            t: 147,
            b: 151,
        };
        assert!(note_legend(fast, &notes, &mut labels).is_none());
    }
}
