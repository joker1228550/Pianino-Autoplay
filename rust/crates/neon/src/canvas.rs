//! Double-buffered GDI for the M1 native window. The same layout drives hit
//! testing and painting. Display time comes from played frames, never a timer.
mod calibrate;
mod lesson;
mod neon;
pub mod overlay;
mod rehearsal;
mod source;
use crate::{
    keys,
    model::Keyboard,
    runtime::Phase,
    win::{App, Rect, wide},
};
use pianino_preview::RATE;
use std::collections::BTreeMap;

type H = usize;
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: H) -> H;
    fn CreateCompatibleBitmap(dc: H, w: i32, h: i32) -> H;
    fn DeleteDC(dc: H) -> i32;
    fn DeleteObject(obj: H) -> i32;
    fn GetStockObject(index: i32) -> H;
    fn SelectObject(dc: H, obj: H) -> H;
    fn SetDCBrushColor(dc: H, c: u32) -> u32;
    fn SetTextColor(dc: H, c: u32) -> u32;
    fn SetBkMode(dc: H, mode: i32) -> i32;
    fn RoundRect(dc: H, l: i32, t: i32, r: i32, b: i32, rw: i32, rh: i32) -> i32;
    fn Ellipse(dc: H, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn Polygon(dc: H, pts: *const [i32; 2], count: i32) -> i32;
    fn CreateFontW(
        h: i32,
        w: i32,
        es: i32,
        o: i32,
        weight: i32,
        it: u32,
        under: u32,
        strike: u32,
        cs: u32,
        op: u32,
        cp: u32,
        q: u32,
        pf: u32,
        face: *const u16,
    ) -> H;
    fn BitBlt(
        dest: H,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: H,
        x0: i32,
        y0: i32,
        raster: u32,
    ) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn FillRect(dc: H, r: *const Rect, brush: H) -> i32;
    fn DrawTextW(dc: H, text: *const u16, len: i32, r: *mut Rect, flags: u32) -> i32;
}

const BG: u32 = 0x080914;
const SURFACE: u32 = 0x14162b;
const BORDER: u32 = 0x2b304b;
const WHITE: u32 = 0xf3f6ff;
const MUTED: u32 = 0xa7afd0;
const CYAN: u32 = 0x44ffdf;
const PURPLE: u32 = 0xaa87ff;
const BUTTONS: [(i32, i32); 3] = [(36, 188), (236, 166), (414, 145)];

fn bgr(c: u32) -> u32 {
    (c & 0xff00) | ((c & 255) << 16) | (c >> 16)
}
fn mix(a: u32, b: u32, n: i32, total: i32) -> u32 {
    let channel = |s: u32| {
        (((a >> s) & 255) * (total - n) as u32 + ((b >> s) & 255) * n as u32) / total as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}
pub struct Layout {
    width: i32,
    height: i32,
    w: i32,
    h: i32,
    scale: f32,
}

impl Layout {
    pub fn new(w: i32, h: i32, dpi: u32) -> Self {
        let scale = (dpi as f32 / 96.0)
            .min(w as f32 / 850.0)
            .min(h as f32 / 500.0)
            .max(0.25);
        Self {
            width: w,
            height: h,
            w: (w as f32 / scale).round() as i32,
            h: (h as f32 / scale).round() as i32,
            scale,
        }
    }
    fn px(&self, x: i32) -> i32 {
        (x as f32 * self.scale).round() as i32
    }
    pub fn rehearsal_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        rehearsal::hit(
            self.w,
            self.h,
            (x as f32 / self.scale).round() as i32,
            (y as f32 / self.scale).round() as i32,
            app,
        )
    }
    pub fn rehearsal_open(&self, x: i32, y: i32) -> bool {
        (self.px(293)..self.px(515)).contains(&x) && (self.px(13)..self.px(51)).contains(&y)
    }
    fn slider(&self) -> (i32, i32) {
        (self.w - 225, self.w - 93)
    }
    pub fn volume_at(&self, x: i32) -> u8 {
        let (l, r) = self.slider();
        let x = x as f32 / self.scale;
        ((x - l as f32) * 100. / (r - l) as f32)
            .round()
            .clamp(0., 100.) as u8
    }
    pub fn mapping_hit(&self, x: i32, y: i32) -> bool {
        (self.px(self.w - 155)..self.px(self.w - 25)).contains(&x)
            && (self.px(12)..self.px(52)).contains(&y)
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        let y = (y as f32 / self.scale) as i32;
        let x = (x as f32 / self.scale) as i32;
        if (y - (self.h - 57)).abs() > 23 {
            return None;
        }
        let (l, r) = self.slider();
        if x >= l - 8 && x <= r + 8 {
            return Some(3);
        }
        BUTTONS.iter().position(|&(a, w)| x >= a && x < a + w)
    }
}

fn studio_keys(app: &App, w: i32) -> Keyboard {
    Keyboard::new(
        app.chart.low,
        if app.keyboard == keys::Mapping::Virtual && app.practice.is_some() {
            app.chart.high.max(96)
        } else {
            app.chart.high
        },
        54,
        w - 108,
    )
}
struct Roll {
    x0: i32,
    x1: i32,
    y0: i32,
    y1: i32,
    low: i32,
    high: i32,
    start: u64,
    stop: u64,
}
impl Roll {
    fn new(layout: &Layout, app: &App) -> Self {
        let compact = layout.h < 680;
        let y0 = if compact { 149 } else { 170 } + 82;
        let y1 = layout.h - 153 - if compact { 76 } else { 96 } - 19;
        let low = (i32::from(app.chart.low) - 3).max(0);
        let high = (i32::from(app.chart.high) + 3).max(low + 12);
        let (start, stop) = keys::studio_window(app.frame, app.duration);
        Self {
            x0: 99,
            x1: layout.w - 55,
            y0,
            y1,
            low,
            high,
            start,
            stop,
        }
    }
    fn x(&self, frame: u64) -> i32 {
        let window = self.stop - self.start;
        self.x0
            + ((frame.saturating_sub(self.start).min(window) * (self.x1 - self.x0) as u64) / window)
                as i32
    }
    fn y(&self, pitch: i32) -> i32 {
        self.y1 - (pitch - self.low) * (self.y1 - self.y0) / (self.high - self.low)
    }
    fn rect(&self, n: &crate::model::Tone) -> (i32, i32, i32, i32) {
        let height = ((self.y1 - self.y0) / (self.high - self.low) + 2).clamp(4, 10);
        let x = self.x(n.start);
        (
            x,
            self.y(i32::from(n.pitch)) - height / 2,
            (self.x(n.end) - x - 2).max(3).min(self.x1 - x),
            height,
        )
    }
}
struct Canvas<'a> {
    dc: H,
    layout: &'a Layout,
    fonts: BTreeMap<(i32, i32), H>,
}
impl Canvas<'_> {
    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> Rect {
        let p = |n| self.layout.px(n);
        Rect {
            l: p(x),
            t: p(y),
            r: p(x + w),
            b: p(y + h),
        }
    }
    // SAFETY for drawing operations: the offscreen DC and its selected stock
    // brush remain alive for the whole synchronous paint. No handles escape.
    fn bar(&self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = self.rect(x, y, w, h);
        unsafe {
            SetDCBrushColor(self.dc, bgr(color));
            FillRect(self.dc, &r, GetStockObject(18));
        }
    }
    fn round(&self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = self.rect(x, y, w, h);
        let k = self.layout.px(radius * 2);
        unsafe {
            SetDCBrushColor(self.dc, bgr(color));
            RoundRect(self.dc, r.l, r.t, r.r + 1, r.b + 1, k, k);
        }
    }
    fn circle(&self, x: i32, y: i32, radius: i32, color: u32) {
        let r = self.rect(x - radius, y - radius, 2 * radius, 2 * radius);
        unsafe {
            SetDCBrushColor(self.dc, bgr(color));
            Ellipse(self.dc, r.l, r.t, r.r + 1, r.b + 1);
        }
    }
    fn triangle(&self, x: i32, y: i32, color: u32) {
        let p = |n| self.layout.px(n);
        let pts = [[p(x), p(y - 8)], [p(x + 13), p(y)], [p(x), p(y + 8)]];
        unsafe {
            SetDCBrushColor(self.dc, bgr(color));
            Polygon(self.dc, pts.as_ptr(), 3);
        }
    }
    // Coordinates are left edge, vertical centre and available width.
    fn label(
        &mut self,
        pos: (i32, i32, i32),
        s: &str,
        size: i32,
        weight: i32,
        color: u32,
        align: u32,
    ) {
        let (x, y, w) = pos;
        let mut r = self.rect(x, y - size, w, 2 * size);
        let name = if weight == 500 {
            "Unbounded"
        } else {
            "Manrope"
        };
        let sz = self.layout.px(size);
        let data = wide(s);
        let font = *self.fonts.entry((sz, weight)).or_insert_with(|| unsafe {
            CreateFontW(
                -sz,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                4,
                0,
                wide(name).as_ptr(),
            )
        });
        // SAFETY: no DT_MODIFYSTRING. Select the old object back before deletion.
        unsafe {
            let old = SelectObject(self.dc, font);
            SetTextColor(self.dc, bgr(color));
            DrawTextW(
                self.dc,
                data.as_ptr(),
                -1,
                &mut r,
                0x20 | 0x04 | 0x800 | 0x8000 | align,
            );
            SelectObject(self.dc, old);
        }
    }
}

/// One backing bitmap and a small font map per native client. The outer
/// message loop prevents recursive painting. No destination DC is retained.
#[derive(Default)]
pub struct Cache(std::cell::RefCell<Option<Surface>>);

struct Surface {
    lights: neon::Lights,
    dc: H,
    bitmap: H,
    previous: H,
    size: (i32, i32),
    fonts: BTreeMap<(i32, i32), H>,
}

impl Surface {
    fn new(target: H, size: (i32, i32)) -> Option<Self> {
        // SAFETY: the message owns the destination DC for this call. The
        // memory DC owns its bitmap selection until the surface is dropped.
        unsafe {
            let dc = CreateCompatibleDC(target);
            if dc == 0 {
                return None;
            }
            let bitmap = CreateCompatibleBitmap(target, size.0, size.1);
            if bitmap == 0 {
                DeleteDC(dc);
                return None;
            }
            let previous = SelectObject(dc, bitmap);
            if previous == 0 || previous == H::MAX {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return None;
            }
            SelectObject(dc, GetStockObject(8));
            SelectObject(dc, GetStockObject(18));
            SetBkMode(dc, 1);
            Some(Self {
                lights: neon::Lights::default(),
                dc,
                bitmap,
                previous,
                size,
                fonts: BTreeMap::new(),
            })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: no live paint borrows this surface. Restore the original
        // selected bitmap and delete only resources we created ourselves.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
            for &font in self.fonts.values() {
                DeleteObject(font);
            }
        }
    }
}

pub fn paint(target: H, layout: &Layout, app: &App) {
    if target == 0 || layout.width < 100 || layout.height < 100 {
        return;
    }
    let size = (layout.width, layout.height);
    let mut cache = app.cache.0.borrow_mut();
    if cache.as_ref().is_none_or(|s| s.size != size) {
        *cache = Surface::new(target, size);
    }
    let Some(surface) = cache.as_mut() else {
        return;
    };
    let mut c = Canvas {
        dc: surface.dc,
        layout,
        fonts: std::mem::take(&mut surface.fonts),
    };
    if app.video {
        c.video(app);
        if app.countdown != 0 {
            let (x, y) = (layout.w / 2, layout.h / 2);
            c.round(x - 52, y - 52, 104, 104, 52, SURFACE);
            c.label(
                (x - 50, y, 100),
                &app.countdown.to_string(),
                50,
                700,
                WHITE,
                1,
            );
        }
    } else {
        c.draw(app, &mut surface.lights);
    }
    surface.fonts = c.fonts;
    // SAFETY: the destination and our memory DC remain live during BitBlt.
    let ok = unsafe { BitBlt(target, 0, 0, size.0, size.1, surface.dc, 0, 0, 0x00cc0020) };
    if ok == 0 {
        *cache = None;
    }
}

fn mmss(frame: u64) -> String {
    let s = frame / u64::from(RATE);
    format!("{:02}:{:02}", s / 60, s % 60)
}
impl Canvas<'_> {
    fn draw(&mut self, app: &App, lights: &mut neon::Lights) {
        let (w, h) = (self.layout.w, self.layout.h);
        let compact = h < 680;
        self.bar(0, 0, w + 1, h + 1, BG);
        let studio = app.midi.step == 0
            && !app.calibration.active()
            && !app.book.open
            && app.practice.as_ref().is_none_or(|t| t.panel().is_none());
        // Leave the entire title and help line clear for long metadata.
        lights.draw(
            self,
            studio && app.title.chars().count() <= 23 && app.hud_error.is_none(),
        );
        self.bar(0, 63, w, 1, 0x292743);
        self.brand();
        self.bar(276, 24, 1, 16, 0x42405c);
        if app.midi.step != 0 {
            self.label((298, 32, 237), "Играть самому", 16, 600, WHITE, 0);
            self.round(450, 20, 63, 24, 8, 0x15363e);
            self.label((450, 32, 63), "MIDI", 13, 700, CYAN, 1);
            self.label(
                (w - 320, 32, 286),
                if app.ci {
                    "Тестовый MIDI-вход"
                } else {
                    "Локальная репетиция"
                },
                14,
                600,
                MUTED,
                2,
            );
            self.rehearsal(app);
            return;
        }
        let ready =
            studio && !app.state.busy() && app.practice.as_ref().is_none_or(|t| t.desk.is_none());
        let view = if ready {
            "Играть самому"
        } else if app.practice.is_some() {
            "Тренировка"
        } else {
            "Предпросмотр"
        };
        self.label((298, 32, 151), view, 16, 600, WHITE, 0);
        if ready {
            self.round(450, 21, 58, 22, 6, 0x292944);
            self.label(
                (450, 32, 58),
                if app.keys.0.contains(&7) {
                    "Ctrl+F7"
                } else {
                    "F7"
                },
                12,
                700,
                MUTED,
                1,
            );
        } else if app.practice.is_some() {
            self.round(419, 20, 65, 24, 8, 0x15363e);
            self.label((419, 32, 65), "Assist", 13, 700, CYAN, 1);
        }
        if w >= 1050 {
            let output = if app.ci {
                "Тестовый выход"
            } else {
                "Выход Windows"
            };
            self.label((w - 514, 32, 158), output, 13, 600, MUTED, 2);
            self.bar(w - 335, 24, 1, 16, 0x42405c);
        }
        let shortcut = if app.keys.0.contains(&6) {
            "Ctrl+F6"
        } else {
            "F6"
        };
        let kw = if shortcut == "F6" { 30 } else { 56 };
        self.label(
            (w - 320, 32, 143 - kw),
            &app.calibration.status(),
            14,
            600,
            WHITE,
            2,
        );
        self.round(w - 169 - kw, 21, kw, 22, 6, 0x292944);
        self.label((w - 169 - kw, 32, kw), shortcut, 12, 700, MUTED, 1);
        let legend = match app.keyboard {
            keys::Mapping::Virtual => "Virtual Piano",
            keys::Mapping::Studio => "Studio · 37",
        };
        self.round(w - 147, 16, 115, 32, 11, 0x152c39);
        self.label((w - 147, 32, 115), legend, 14, 700, CYAN, 1);
        if app.calibration.active() {
            self.calibrate(app);
            return;
        }
        if app.book.open {
            self.source(app);
            return;
        }
        if let Some(t) = &app.practice {
            if let Some(d) = t.panel() {
                self.lesson(app, t, d);
                return;
            }
        }
        let y = if compact { 106 } else { 117 };
        // Artwork is a stylised waveform, distinct from the measured playhead.
        self.round(36, y - 28, 57, 57, 14, 0x7565bc);
        self.wash((37, y - 27, 55, 55), 13, 0x443579, 0x10384f);
        for (i, length) in [8, 19, 31, 16, 25, 12, 6].into_iter().enumerate() {
            self.round(
                48 + 5 * i as i32,
                y - length / 2,
                3,
                length,
                2,
                mix(CYAN, PURPLE, i as i32, 6),
            );
        }
        let phase = match app.state {
            Phase::CountIn => ("Вступление", CYAN),
            Phase::CountPaused => ("Пауза вступления", PURPLE),
            Phase::Ready => ("Готово", MUTED),
            Phase::Opening => ("Подключение", MUTED),
            Phase::Playing => ("Воспроизведение", CYAN),
            Phase::Paused => ("Пауза", PURPLE),
            Phase::Finished => ("Завершено", CYAN),
            Phase::Stopping => ("Остановка", MUTED),
            Phase::Stopped => ("Остановлено", MUTED),
            Phase::Error => ("Ошибка вывода", 0xff959e),
        };
        self.label(
            (111, y - 12, w - 390),
            &app.title,
            if compact { 24 } else { 28 },
            500,
            WHITE,
            0,
        );
        let meta = if app.staged() && !app.state.busy() {
            format!(
                "Новая версия на F{}    /    B — разбор прежней попытки",
                app.keys.0[0]
            )
        } else if let Some(reason) = &app.hud_error {
            reason.clone()
        } else if app.countdown != 0 {
            format!("До старта   ·   {} с", app.countdown)
        } else if app.state == Phase::Error {
            "Проверьте аудиовыход Windows и повторите запуск".to_owned()
        } else if let Some(t) = &app.practice {
            t.status(
                &app.chart,
                app.keyboard,
                app.state,
                app.frame,
                app.player.rehearse,
            )
        } else if app.player.rehearse {
            format!(
                "MIDI    /    Нот: {}    /    Вступление 3 с",
                app.chart.notes.len()
            )
        } else {
            format!(
                "MIDI    /    Нот: {}    /    Фортепиано",
                app.chart.notes.len()
            )
        };
        let ink = if app.practice.is_some() && app.state == Phase::Finished {
            CYAN
        } else {
            MUTED
        };
        self.label((112, y + 18, w - 380), &meta, 14, 600, ink, 0);
        if !self.shortcut(app, y) {
            self.round(w - 230, y - 16, 194, 34, 12, mix(SURFACE, phase.1, 7, 100));
            self.led(w - 209, y + 1, 4, phase.1);
            self.label((w - 195, y + 1, 152), phase.0, 14, 700, phase.1, 0);
        }
        self.score(app, if compact { 149 } else { 170 }, h - 153);
        self.transport(app);
    }
    fn score(&mut self, app: &App, top: i32, bottom: i32) {
        let w = self.layout.w;
        self.panel(32, top, w - 64, bottom - top, PURPLE);
        if let Some(t) = &app.practice {
            let next = t.cue(&app.chart, app.keyboard);
            let heading = if app.state == Phase::Finished {
                if let Some(offer) = t.session.offer().filter(|_| t.hints) {
                    let total = t.session.offer_total().unwrap_or_default();
                    format!(
                        "N   /   Посмотреть «{}»  ·  {} → {total}",
                        offer.label(),
                        t.session.total()
                    )
                } else {
                    format!(
                        "{} очк.   /   Лучшая серия {}",
                        t.session.score().points,
                        t.session.score().best_combo
                    )
                }
            } else if let Some(key) = next.filter(|_| app.state.busy()) {
                self.cta(249, top + 11, 34, 30, true);
                self.label((249, top + 26, 34), key, 16, 700, BG, 1);
                "Следующая клавиша".into()
            } else {
                "Партитура".to_owned()
            };
            self.label(
                (56, top + 26, w - if app.state.busy() { 516 } else { 610 }),
                &heading,
                16,
                700,
                WHITE,
                0,
            );
        } else {
            self.label((56, top + 26, 250), "Партитура", 17, 700, WHITE, 0);
        }
        if !app.state.busy()
            && !app.placement.editing()
            && app.practice.as_ref().is_none_or(|t| t.desk.is_none())
        {
            self.action_label((w - 547, top + 26, 106), "Ноты  E", CYAN);
        }
        let channels = app.chart.channels;
        let colors = [CYAN, PURPLE, 0x84addf, 0xf9ba85];
        let mut right = w - 54;
        let count = channels.iter().filter(|x| **x).count();
        if let Some(t) = &app.practice {
            let human = t.session.total();
            let piano = t.piano;
            self.round(right - 373, top + 21, 10, 11, 3, CYAN);
            self.label(
                (right - 354, top + 26, 157),
                &format!("Ваша партия · {human}"),
                14,
                700,
                WHITE,
                0,
            );
            self.circle(right - 191, top + 27, 5, PURPLE);
            self.label(
                (right - 178, top + 26, 183),
                &format!("Сопровождение · {piano}"),
                14,
                600,
                MUTED,
                0,
            );
        } else if count <= 3 {
            for ch in (0..16).rev() {
                if channels[ch] {
                    self.circle(right - 93, top + 27, 4, colors[ch % 4]);
                    self.label(
                        (right - 80, top + 26, 80),
                        &format!("Канал {}", ch + 1),
                        14,
                        600,
                        MUTED,
                        0,
                    );
                    right -= 111;
                }
            }
        } else {
            self.label(
                (right - 150, top + 26, 150),
                &format!("Каналы MIDI · {count}"),
                14,
                600,
                MUTED,
                2,
            );
        }
        let roll = Roll::new(self.layout, app);
        let Roll {
            x0,
            x1,
            y0,
            y1,
            low,
            high,
            start,
            stop,
        } = roll;
        let ky = y1 + 19;
        let span = u64::from(RATE);
        let xp = |f| roll.x(f);
        let ypos = |p| roll.y(p);
        self.wash((x0, y0, x1 - x0, y1 - y0), 7, 0x090b1b, 0x11112b);
        let step = if y1 - y0 < (high - low) * 2 { 24 } else { 12 };
        for p in (0..=132).step_by(step) {
            if p >= low && p <= high {
                let y = ypos(p);
                self.bar(x0, y, x1 - x0, 1, 0x21233d);
                self.label((47, y, 39), &format!("C{}", p / 12 - 1), 13, 600, MUTED, 2);
            }
        }
        for second in start.div_ceil(span)..=stop / span {
            let x = xp(second * span);
            self.bar(
                x,
                y0,
                1,
                y1 - y0,
                if second % 2 == 0 { 0x292c47 } else { 0x171930 },
            );
            self.label(
                (x - 25, y0 - 16, 50),
                &mmss(second * span),
                12,
                600,
                MUTED,
                1,
            );
        }
        let xplay = xp(app.frame);
        for step in 1..=14 {
            if xplay - step >= x0 {
                self.bar(
                    xplay - step,
                    y0,
                    1,
                    y1 - y0,
                    mix(0x0c1022, CYAN, (15 - step) * (15 - step), 1300),
                );
            }
        }
        let mut lit = [0u32; 128];
        for n in app.chart.visible(start, stop) {
            let (x, y, ww, height) = roll.rect(n);
            if ww <= 0 {
                continue;
            }
            let color = colors[n.voice as usize % 4];
            let live = n.start <= app.frame
                && app.frame < n.end
                && matches!(app.state, Phase::Playing | Phase::Paused);
            if live && (app.practice.is_none() || n.voice != 0) {
                lit[n.pitch as usize] = color;
            }
            let fill = if live {
                WHITE
            } else if n.end <= app.frame {
                mix(SURFACE, color, 42, 100)
            } else {
                mix(SURFACE, color, 79 + i32::from(n.velocity) / 6, 100)
            };
            self.round(
                x - 2,
                y - 2,
                ww + 4,
                height + 4,
                6,
                mix(0x0a0c1c, color, if live { 62 } else { 17 }, 100),
            );
            self.round(x, y, ww, height, 4, fill);
            if ww >= 10 && height >= 6 {
                self.bar(x + 3, y + 1, ww - 6, 1, mix(fill, WHITE, 3, 9));
            }
            if app.practice.is_some() && n.voice == 0 {
                self.bar(x, y, ww.min(3), height, WHITE);
            }
        }
        self.bar(xplay - 1, y0, 2, y1 - y0 + 3, CYAN);
        self.circle(xplay, y0, 4, CYAN);
        self.circle(xplay, y0, 2, WHITE);
        let keys = studio_keys(app, w);
        self.played(app, &mut lit);
        self.keyboard(keys, &lit, ky, bottom - 16);
        if app.practice.is_some() {
            self.legends(keys, ky, bottom - 16, app.keyboard, &lit);
        }
    }

    fn played(&self, app: &App, lit: &mut [u32; 128]) {
        if let Some(t) = &app.practice {
            for pitch in 36..=96 {
                if t.held.contains(pitch) {
                    lit[usize::from(pitch)] = CYAN;
                }
            }
        }
    }

    fn legends(
        &mut self,
        keyboard: Keyboard,
        top: i32,
        bottom: i32,
        mapping: keys::Mapping,
        lit: &[u32; 128],
    ) {
        let h = bottom - top;
        for pitch in 36..=96 {
            let k = keyboard.key(pitch);
            if k.width < 10 {
                continue;
            }
            let color = if k.black && lit[usize::from(pitch)] == 0 {
                WHITE
            } else {
                0x13223b
            };
            let y = if k.black {
                top + h / 4
            } else {
                bottom - h / 5 - 2
            };
            if let Some(key) = mapping.label(pitch) {
                self.label((k.x, y, k.width), key, 12, 700, color, 1);
            }
        }
    }

    fn keyboard(&self, keys: Keyboard, lit: &[u32; 128], y: i32, bottom: i32) {
        let h = bottom - y;
        // Black keys overlap their two neighbours. Paint them last.
        for black in [false, true] {
            for pitch in keys.first..=keys.last {
                let k = keys.key(pitch);
                if k.black != black {
                    continue;
                }
                let (x, width) = (k.x, k.width);
                let c = lit[usize::from(pitch)];
                if black {
                    self.round(x - 1, y - 1, width + 2, h * 3 / 5 + 2, 4, 0x080917);
                    self.round(
                        x,
                        y,
                        width,
                        h * 3 / 5 - 3,
                        3,
                        if c == 0 { 0x1b203a } else { c },
                    );
                    if c == 0 {
                        self.round(x + 2, y + 2, width - 4, 3, 1, 0x333c5a);
                    } else {
                        self.circle(x + width / 2, y + h * 3 / 5 - 10, 2, 0x162f45);
                    }
                } else {
                    self.round(x, y, width, h, 4, if c == 0 { 0x838fb8 } else { c });
                    self.round(x, y, width, h - 4, 4, if c == 0 { 0xe2e9fc } else { c });
                    if c != 0 {
                        self.circle(x + width / 2, bottom - 7, 2, 0x162f45);
                    }
                }
            }
        }
    }

    // P07: content-only preview. No second clock, capture, file names or controls.
    fn video(&self, app: &App) {
        let (w, h) = (self.layout.w, self.layout.h);
        let unit = (w / 16).min(h / 9);
        let (width, height) = (unit * 16, unit * 9);
        let (x, y) = ((w - width) / 2, (h - height) / 2);
        self.bar(0, 0, w + 1, h + 1, 0x02040a);
        for i in 0..64 {
            let a = i * height / 64;
            let b = (i + 1) * height / 64;
            self.bar(x, y + a, width, b - a, mix(0x070a18, 0x251d46, i, 64));
        }
        let inset = width / 20;
        let keys = Keyboard::new(app.chart.low, app.chart.high, x + inset, width - inset * 2);
        let top = y + height / 20;
        let bottom = y + height * 19 / 20;
        let strike = bottom - height / 5;
        let field = strike - top;
        let range = keys::VIDEO;
        let until = app.frame + range;
        let yp = |at: u64| {
            let ahead = at.saturating_sub(app.frame).min(range);
            strike - (ahead * field as u64 / range) as i32
        };
        let mut lit = [0u32; 128];
        for pitch in keys.first..=keys.last {
            if pitch % 12 == 0 {
                let k = keys.key(pitch);
                self.bar(k.x, top, 1, field, 0x1c2b46);
            }
        }
        for n in app.chart.visible(app.frame, until) {
            let k = keys.key(n.pitch);
            let color = [CYAN, PURPLE, 0x84addf, 0xf9ba85][usize::from(n.voice % 4)];
            let live = n.start <= app.frame && matches!(app.state, Phase::Playing | Phase::Paused);
            let a = yp(n.end);
            let b = if live { strike } else { yp(n.start) - 2 };
            let len = (b - a).max(3).min(strike - a);
            let size = (k.width * 4 / 5).max(3);
            let cx = k.x + k.width / 2;
            let left = cx - size / 2;
            let radius = (size / 3).clamp(2, 8);
            let surface = if live { 0x203754 } else { 0x141f38 };
            for i in (1..=3).rev() {
                let gap = 2 * i;
                self.round(
                    left - gap,
                    a - gap,
                    size + gap * 2,
                    len + gap * 2,
                    radius + gap,
                    mix(surface, color, (4 - i) * if live { 9 } else { 5 }, 100),
                );
            }
            let tint = mix(surface, color, 58 + i32::from(n.velocity) / 4, 100);
            self.round(left, a, size, len, radius, if live { color } else { tint });
            self.round(
                left + 2,
                a + 1,
                size - 4,
                len.min(5) - 1,
                2,
                mix(tint, WHITE, 42, 100),
            );
            if live && (app.practice.is_none() || n.voice != 0) {
                lit[usize::from(n.pitch)] = color;
                self.round(
                    left + 2,
                    strike - len.min(9),
                    size - 4,
                    len.min(9),
                    3,
                    WHITE,
                );
            }
        }
        self.beam(keys.left, strike - 1, keys.span, 3, 0x54deeb);
        self.played(app, &mut lit);
        self.keyboard(keys, &lit, strike + 5, bottom);
        for pitch in keys.first..=keys.last {
            let color = lit[usize::from(pitch)];
            if color != 0 {
                let k = keys.key(pitch);
                let cx = k.x + k.width / 2;
                self.bar(cx - k.width, strike, k.width * 2, 2, color);
                self.circle(cx, strike, 5, color);
                self.circle(cx, strike, 3, WHITE);
            }
        }
    }

    fn transport(&mut self, app: &App) {
        let w = self.layout.w;
        let h = self.layout.h;
        let y = h - 57;
        let frame = app.frame.min(app.duration);
        self.label((35, h - 117, 60), &mmss(frame), 14, 700, WHITE, 0);
        self.label(
            (w - 100, h - 117, 64),
            &mmss(app.duration),
            14,
            600,
            MUTED,
            2,
        );
        let xend = 100 + (((w - 200) as u64 * frame) / app.duration) as i32;
        self.round(100, h - 119, w - 200, 5, 2, 0x272b47);
        self.round(100, h - 119, xend - 100, 5, 2, CYAN);
        self.led(xend, h - 117, 6, CYAN);
        self.circle(xend, h - 117, 3, WHITE);
        for (index, (x, bw)) in BUTTONS.into_iter().enumerate() {
            let paused = matches!(app.state, Phase::Paused | Phase::CountPaused);
            let enabled = match index {
                0 => !app.state.busy() || app.state == Phase::Stopping,
                1 => matches!(
                    app.state,
                    Phase::Playing | Phase::Paused | Phase::CountIn | Phase::CountPaused
                ),
                _ => app.state.busy() && app.state != Phase::Stopping,
            };
            let main = enabled && (index == 0 || (index == 1 && paused));
            let hot = app.hover == Some(index) && enabled;
            let words = match index {
                0 => {
                    if app.state == Phase::Finished {
                        "Повторить"
                    } else if app.practice.is_some() {
                        "Начать"
                    } else {
                        "Слушать"
                    }
                }
                1 => {
                    if paused {
                        "Продолжить"
                    } else {
                        "Пауза"
                    }
                }
                _ => "Стоп",
            };
            let ink = if main {
                BG
            } else if enabled {
                WHITE
            } else {
                0x9099b9
            };
            if app.focus == Some(index) || hot {
                self.round(
                    x - 2,
                    y - 25,
                    bw + 4,
                    50,
                    13,
                    if app.focus == Some(index) {
                        WHITE
                    } else {
                        PURPLE
                    },
                );
            }
            if app.pressed == Some(index) && enabled {
                self.round(
                    x,
                    y - 23,
                    bw,
                    46,
                    11,
                    if main { 0x38c1bb } else { 0x344361 },
                );
            } else if enabled {
                self.cta(x, y - 23, bw, 46, main);
            } else {
                self.round(x, y - 23, bw, 46, 11, 0x16182d);
            }
            if index == 0 || (index == 1 && paused) {
                self.triangle(x + 17, y, ink);
            } else if index == 1 {
                self.round(x + 18, y - 7, 4, 15, 1, ink);
                self.round(x + 26, y - 7, 4, 15, 1, ink);
            } else {
                self.round(x + 17, y - 6, 13, 13, 3, ink);
            }
            self.label(
                (x + 36, y, bw - 80),
                words,
                if index == 1 && paused { 13 } else { 15 },
                700,
                ink,
                1,
            );
            let k = format!("F{}", app.keys.0[index]);
            self.round(
                x + bw - 40,
                y - 12,
                32,
                24,
                5,
                if main { 0x7affee } else { 0x262a46 },
            );
            self.label((x + bw - 40, y, 32), &k, 12, 700, ink, 1);
        }
        let (a, b) = self.layout.slider();
        if w > 930 {
            self.label((a - 115, y, 99), "Громкость", 14, 600, MUTED, 2);
        }
        let v = app.player.volume();
        let loc = a + (b - a) * i32::from(v) / 100;
        self.round(
            a,
            y - 2,
            b - a,
            5,
            2,
            if app.focus == Some(3) {
                PURPLE
            } else {
                0x2c4161
            },
        );
        self.round(a, y - 2, loc - a, 5, 2, CYAN);
        self.led(loc, y, 7, CYAN);
        self.circle(loc, y, 5, WHITE);
        self.label((b + 9, y, 50), &format!("{v}%"), 14, 700, WHITE, 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_focus_and_pointer_targets_share_the_layout_at_each_scale() {
        for (w, h) in [(864, 515), (1024, 640), (1366, 768), (1920, 1080)] {
            for dpi in [96, 120, 144, 192] {
                let l = Layout::new(w, h, dpi);
                let y = l.px(l.h - 57);
                for (i, (left, width)) in BUTTONS.into_iter().enumerate() {
                    let x = l.px(left + width / 2);
                    assert_eq!(l.hit(x, y), Some(i));
                    assert_eq!(l.hit(x, l.px(l.h - 117)), None);
                }
                let (a, b) = l.slider();
                assert!(a > BUTTONS[2].0 + BUTTONS[2].1);
                assert_eq!(l.hit(l.px(a), y), Some(3));
                assert_eq!(l.hit(l.px(b), y), Some(3));
                assert_eq!(l.volume_at(l.px(a)), 0);
                assert_eq!(l.volume_at(l.px(b)), 100);
                assert_eq!(l.volume_at(l.px((a + b) / 2)), 50);
            }
        }
    }
}
