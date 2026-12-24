//! Double-buffered GDI for the M1 native window. The same layout drives hit
//! testing and painting. Display time comes from played frames, never a timer.
mod appearance;
mod archive;
mod audit;
mod calibrate;
mod catalog;
mod covers;
mod data;
pub(crate) use covers::paint_tiles;
mod game;
mod home;
mod hud_controls;
mod import;
mod import_workspace;
mod legacy;
mod lesson;
mod manual;
mod music;
mod neon;
pub(crate) mod notifications;
pub mod overlay;
pub(crate) mod p09_controls;
mod piano_edit;
mod playlist;
mod quick_music;
mod rehearsal;
mod resume;
mod sets;
mod shortcuts;
mod sound;
mod source;
mod text_layout;
mod text_scale;
mod transfer;
mod versions;
mod workspace;
use crate::layer::Dib;
use crate::shortcuts as sc;
use crate::{
    keys,
    model::Keyboard,
    runtime::Phase,
    win::{App, Rect, wide},
};
use overlay::ink::{HudFace, Letters};
use pianino_neon::appearance::{Palette, Role, TextScale, reflow};
use pianino_preview::RATE;
use std::collections::BTreeMap;

type H = usize;
#[link(name = "user32")]
unsafe extern "system" {
    fn DrawFocusRect(dc: H, rect: *const Rect) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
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

pub(crate) const BG: u32 = 0x080914;
pub(crate) const SURFACE: u32 = 0x14162b;
pub(crate) const BORDER: u32 = 0x2b304b;
pub(crate) const WHITE: u32 = 0xf3f6ff;
pub(crate) const MUTED: u32 = 0xa7afd0;
pub(crate) const CYAN: u32 = 0x44ffdf;
pub(crate) const PURPLE: u32 = 0xaa87ff;
const BUTTONS: [(i32, i32); 3] = [(36, 188), (236, 166), (414, 145)];

fn cap_width(key: &str, max: i32) -> i32 {
    let width = (key.len() as i32 * 8 + 10).max(30);
    if key.is_empty() || width > max {
        0
    } else {
        width
    }
}
pub(crate) fn bgr(c: u32) -> u32 {
    (c & 0xff00) | ((c & 255) << 16) | (c >> 16)
}
fn mix(a: u32, b: u32, n: i32, total: i32) -> u32 {
    let channel = |s: u32| {
        (((a >> s) & 255) * (total - n) as u32 + ((b >> s) & 255) * n as u32) / total as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}
pub struct Layout {
    modern: bool,
    sidebar_px: i32,
    width: i32,
    height: i32,
    w: i32,
    h: i32,
    scale: f32,
    text_scale: TextScale,
    text_scope: u8,
    home_reflow: Option<reflow::Home>,
    transport_reflow: Option<reflow::Transport>,
    source_reflow: Option<reflow::Source>,
}
mod accessibility;

/// Data management may temporarily cover an open HUD draft without discarding it.
/// The notification position follows the visible toolbar, not the retained draft.
pub fn hud_toolbar_visible(app: &App) -> bool {
    app.placement.editing() && app.data.is_none()
}

// Reserve space for both Ctrl shortcuts before placing the calibration
// target. Narrow clients keep an action name alongside each accelerator.
#[derive(Clone, Copy)]
struct HeaderAction {
    left: i32,
    right: i32,
    label: &'static str,
}
impl HeaderAction {
    fn hit(self, layout: &Layout, x: i32, y: i32) -> bool {
        (layout.px(self.left)..layout.px(self.right)).contains(&x)
            && (layout.px(13)..layout.px(51)).contains(&y)
    }
    fn room(self, key_width: i32) -> i32 {
        self.right - self.left - 14 - key_width
    }
}

impl Layout {
    fn notification_bell_rect(&self, hud_editing: bool) -> (i32, i32, i32, i32) {
        // The HUD editor uses the brand row for four centered control groups.
        // Its right corner retains a separate notification target at every scale.
        (if hud_editing { self.w - 43 } else { 239 }, 13, 34, 38)
    }
    pub fn notification_bell_hit(&self, x: i32, y: i32, hud_editing: bool) -> bool {
        let (left, top, width, height) = self.notification_bell_rect(hud_editing);
        (self.px(left)..self.px(left + width)).contains(&x)
            && (self.px(top)..self.px(top + height)).contains(&y)
    }
    pub fn new(w: i32, h: i32, dpi: u32) -> Self {
        let scale = (dpi as f32 / 96.0)
            .min(w as f32 / 850.0)
            .min(h as f32 / 500.0)
            .max(0.25);
        Self {
            modern: false,
            sidebar_px: 0,
            width: w,
            height: h,
            w: (w as f32 / scale).round() as i32,
            h: (h as f32 / scale).round() as i32,
            scale,
            text_scale: TextScale::Normal,
            text_scope: 0,
            home_reflow: None,
            transport_reflow: None,
            source_reflow: None,
        }
    }
    pub(crate) fn workspace(w: i32, h: i32, dpi: u32) -> Self {
        // Keep at least the original 850×500 logical workspace and enough
        // vertical space for all eleven labelled navigation rows.
        if w < 850 || h < 500 {
            let mut layout = Self::new(w, h, dpi);
            layout.modern = true;
            return layout;
        }
        // Keep labelled navigation at the supported minimum client size.
        // Reflow in logical units before rendering into physical pixels.
        let (rail, min_height) = if w < 1040 || h < 660 {
            (164.0, 620.0)
        } else {
            (188.0, 660.0)
        };
        let scale = (dpi as f32 / 96.0)
            .min(w as f32 / (850.0 + rail))
            .min(h as f32 / min_height)
            .max(0.25);
        let side = (rail * scale).round() as i32;
        let mut layout = Self::new(w - side, h, dpi);
        layout.modern = true;
        layout.sidebar_px = side;
        layout.scale = scale;
        layout.w = ((w - side) as f32 / scale).round() as i32;
        layout.h = (h as f32 / scale).round() as i32;
        layout
    }
    pub(crate) fn modern(&self) -> bool {
        self.modern
    }
    pub(crate) fn sidebar_px(&self) -> i32 {
        self.sidebar_px
    }
    pub(crate) fn sidebar_layout(&self) -> Self {
        let mut layout = Self::new(self.width + self.sidebar_px, self.height, 96);
        layout.scale = self.scale;
        layout.w = (self.sidebar_px as f32 / self.scale).round() as i32;
        layout.h = self.h;
        layout
    }
    pub fn logical_point(&self, x: i32, y: i32) -> (i32, i32) {
        (
            (x as f32 / self.scale) as i32,
            (y as f32 / self.scale) as i32,
        )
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
    fn header_actions(&self) -> [HeaderAction; 2] {
        let (left, right, label) = match self.w {
            ..932 => (284, 409, "Играть"),
            932..1000 => (293, 486, "Играть самому"),
            _ => (293, 515, "Играть самому"),
        };
        let start = (right + 8).max(self.w - 501);
        let end = self.w - 325;
        [
            HeaderAction { left, right, label },
            HeaderAction {
                left: start,
                right: end,
                label: if end - start >= 150 {
                    "Звучание"
                } else {
                    "Звук"
                },
            },
        ]
    }
    pub fn sound_open(&self, x: i32, y: i32) -> bool {
        self.header_actions()[1].hit(self, x, y)
    }
    pub fn rehearsal_open(&self, x: i32, y: i32) -> bool {
        self.header_actions()[0].hit(self, x, y)
    }
    fn slider(&self) -> (i32, i32) {
        self.transport_reflow
            .as_ref()
            .map_or((self.w - 225, self.w - 93), |g| {
                (g.slider.x, g.slider.right())
            })
    }
    pub(crate) fn scrub_at(&self, x: i32, y: i32, duration: u64, drag: bool) -> Option<u64> {
        let (x, y) = self.logical_point(x, y);
        if duration == 0
            || (!drag && ((y - (self.h - 117)).abs() > 14 || !(92..=self.w - 92).contains(&x)))
        {
            return None;
        }
        let width = (self.w - 200).max(1);
        let offset = (x - 100).clamp(0, width);
        Some(((u128::from(duration - 1) * offset as u128) / width as u128) as u64)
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
        self.transport_buttons()
            .iter()
            .position(|&(a, w)| x >= a && x < a + w)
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
        let y0 = if compact { 149 } else { 170 }
            + 82
            + if layout.studio_strip(app) { 44 } else { 0 }
            + if layout.studio_audio_strip(app) {
                26
            } else {
                0
            };
        let y1 = layout.h - 153 - if compact { 76 } else { 96 } - 19;
        let low = (i32::from(app.chart.low) - 3).max(0);
        let high = (i32::from(app.chart.high) + 3).max(low + 12);
        let (start, stop) = keys::studio_window(app.frame, app.duration);
        Self {
            x0: 99,
            x1: layout.quick_score_right(app) - 55,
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
// Map the half-open physical graph bounds to the complete source timeline.
// The final visible pixel selects the last valid frame, never duration itself.
fn wave_frame_at(x: i32, left: i32, right: i32, duration: u64) -> Option<u64> {
    if duration == 0 || right <= left || !(left..right).contains(&x) {
        return None;
    }
    let width = (right - left - 1).max(1);
    Some((u128::from(duration - 1) * (x - left) as u128 / width as u128) as u64)
}

impl Layout {
    pub(crate) fn wave_seek_at(&self, app: &App, x: i32, y: i32) -> Option<u64> {
        if !self.score_bar(app)
            || !app.workspace_wave.wave()
            || app.workspace_wave.envelope()?.frames != app.duration
        {
            return None;
        }
        let roll = Roll::new(self, app);
        if !(self.px(roll.y0)..self.px(roll.y1)).contains(&y) {
            return None;
        }
        wave_frame_at(x, self.px(roll.x0), self.px(roll.x1), app.duration)
    }

    pub(crate) fn accessible_wave_result(&self, app: &App) -> crate::accessibility::Bounds {
        let roll = Roll::new(self, app);
        self.accessible_rect(roll.x0, roll.y0, roll.x1 - roll.x0, roll.y1 - roll.y0)
    }
}

struct Canvas<'a> {
    dc: H,
    layout: &'a Layout,
    bitmap: &'a mut Dib,
    letters: &'a mut Letters,
    palette: Palette,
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
        self.bar_as(self.base_role(color), x, y, w, h, color);
    }
    fn bar_as(&self, role: Role, x: i32, y: i32, w: i32, h: i32, color: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = self.rect(x, y, w, h);
        unsafe {
            SetDCBrushColor(self.dc, bgr(self.palette.color(role, color)));
            FillRect(self.dc, &r, GetStockObject(18));
        }
    }
    fn round(&self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32) {
        self.round_as(self.base_role(color), (x, y, w, h), radius, color);
    }
    fn round_as(&self, role: Role, (x, y, w, h): (i32, i32, i32, i32), radius: i32, color: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = self.rect(x, y, w, h);
        let k = self.layout.px(radius * 2);
        unsafe {
            if self.palette.high_contrast() && matches!(role, Role::Surface | Role::Button) {
                // Forced-colour panels retain a visible edge even where Neon
                // previously distinguished two low-contrast surface shades.
                SetDCBrushColor(self.dc, bgr(self.palette.color(Role::Border, BORDER)));
                RoundRect(self.dc, r.l, r.t, r.r + 1, r.b + 1, k, k);
                SetDCBrushColor(self.dc, bgr(self.palette.color(role, color)));
                if r.r - r.l > 2 && r.b - r.t > 2 {
                    RoundRect(
                        self.dc,
                        r.l + 1,
                        r.t + 1,
                        r.r,
                        r.b,
                        (k - 2).max(0),
                        (k - 2).max(0),
                    );
                }
                return;
            }
            SetDCBrushColor(self.dc, bgr(self.palette.color(role, color)));
            RoundRect(self.dc, r.l, r.t, r.r + 1, r.b + 1, k, k);
        }
    }
    fn circle(&self, x: i32, y: i32, radius: i32, color: u32) {
        let r = self.rect(x - radius, y - radius, 2 * radius, 2 * radius);
        unsafe {
            let role = match color {
                BG | SURFACE => Role::Background,
                WHITE => Role::Text,
                _ => Role::Accent,
            };
            SetDCBrushColor(self.dc, bgr(self.palette.color(role, color)));
            Ellipse(self.dc, r.l, r.t, r.r + 1, r.b + 1);
        }
    }
    fn triangle(&self, x: i32, y: i32, color: u32) {
        self.triangle_as(
            if color == BG {
                Role::SelectionText
            } else {
                Role::Text
            },
            x,
            y,
            color,
        );
    }
    fn triangle_as(&self, role: Role, x: i32, y: i32, color: u32) {
        let p = |n| self.layout.px(n);
        let pts = [[p(x), p(y - 8)], [p(x + 13), p(y)], [p(x), p(y + 8)]];
        unsafe {
            SetDCBrushColor(self.dc, bgr(self.palette.color(role, color)));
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
        self.label_as(Role::Text, pos, s, (size, weight), color, align);
    }
    fn label_as(
        &mut self,
        role: Role,
        pos: (i32, i32, i32),
        s: &str,
        (size, weight): (i32, i32),
        color: u32,
        align: u32,
    ) {
        let size = self.layout.font_at(pos.1, size);
        self.letters.record(pos, s, size, weight, self.layout.scale);
        // The same natural advances feed reflow and the submitted glyphs.
        HudFace {
            pixels: self.bitmap.pixels_mut(),
            width: self.layout.width,
            height: self.layout.height,
            scale: self.layout.scale,
            scale_y: self.layout.scale,
            letters: self.letters,
            palette: self.palette,
            text_role: role,
        }
        .text(pos, s, size, weight, color, align as i32);
    }
}

/// The client owns its private DIB and glyph cache. No target DC is retained.
#[derive(Default)]
pub struct Cache(std::cell::RefCell<Option<Surface>>);

impl Cache {
    pub(crate) fn rail_metric(&self, key: usize) -> isize {
        let Ok(cache) = self.0.try_borrow() else {
            return -1;
        };
        let Some(surface) = cache.as_ref() else {
            return -1;
        };
        let Some(rail) = surface.rail.as_ref() else {
            return -1;
        };
        match key {
            1050 => rail.draws as isize,
            1051 => rail.reuses as isize,
            1052 => surface.sidebar_px as isize,
            _ => -1,
        }
    }

    // A clipped PrintWindow result can be compared with the complete source
    // of the last successful BitBlt. Never draw a replacement on request.
    pub(crate) fn submitted(&self, layout: &Layout) -> Option<()> {
        let cache = self.0.try_borrow().ok()?;
        let surface = cache.as_ref().filter(|s| {
            s.size == (layout.width, layout.height)
                && s.sidebar_px == layout.sidebar_px
                && s.palette == pianino_neon::appearance::system::current()
                && s.text_scale == layout.text_scale
                && s.text_scope == layout.text_scope
        })?;
        surface
            .composite
            .as_ref()
            .unwrap_or(&surface.bitmap)
            .write_frame("PIANINO_CLIENT_FRAME")?;
        if layout.text_scope != 0 && std::env::var_os("PIANINO_TEXT_LAYOUT").is_some() {
            // The geometry/font receipt and both pixel buffers belong to this
            // same synchronous owner-thread capture, before another timer.
            self.write_text_layout(layout)?;
        }
        Some(())
    }
}

struct RailSurface {
    bitmap: Dib,
    frame: Option<workspace::RailFrame>,
    draws: usize,
    reuses: usize,
}

struct Surface {
    lights: neon::Lights,
    bitmap: Dib,
    composite: Option<Dib>,
    rail: Option<RailSurface>,
    sidebar_px: i32,
    size: (i32, i32),
    letters: Letters,
    palette: Palette,
    text_scale: TextScale,
    text_scope: u8,
}

impl Surface {
    fn new(size: (i32, i32)) -> Option<Self> {
        let bitmap = Dib::new([size.0, size.1]).ok()?;
        // SAFETY: select the stock null pen and DC brush only into the
        // private context of this surface. The Dib owns its bitmap and DC.
        unsafe {
            let dc = bitmap.context();
            SelectObject(dc, GetStockObject(8));
            SelectObject(dc, GetStockObject(18));
            SetBkMode(dc, 1);
        }
        Some(Self {
            lights: neon::Lights::default(),
            bitmap,
            composite: None,
            rail: None,
            sidebar_px: 0,
            size,
            letters: Letters::default(),
            palette: pianino_neon::appearance::system::current(),
            text_scale: TextScale::Normal,
            text_scope: 0,
        })
    }
}

pub fn paint(target: H, layout: &Layout, app: &App) {
    if target == 0 || layout.width < 100 || layout.height < 100 {
        return;
    }
    let size = (layout.width, layout.height);
    let palette = pianino_neon::appearance::system::current();
    let mut cache = app.cache.0.borrow_mut();
    if cache.as_ref().is_none_or(|s| {
        s.size != size
            || s.sidebar_px != layout.sidebar_px
            || s.palette != palette
            || s.text_scale != layout.text_scale
    }) {
        *cache = Surface::new(size).and_then(|mut surface| {
            surface.sidebar_px = layout.sidebar_px;
            if layout.sidebar_px > 0 {
                let composite = Dib::new([size.0 + layout.sidebar_px, size.1]).ok()?;
                // SAFETY: configure only the private composite memory DC.
                unsafe {
                    SelectObject(composite.context(), GetStockObject(8));
                    SelectObject(composite.context(), GetStockObject(18));
                    SetBkMode(composite.context(), 1);
                }
                surface.composite = Some(composite);
                let rail = Dib::new([layout.sidebar_px, size.1]).ok()?;
                // SAFETY: this is a private layer, never the submitted target.
                unsafe {
                    SelectObject(rail.context(), GetStockObject(8));
                    SelectObject(rail.context(), GetStockObject(18));
                    SetBkMode(rail.context(), 1);
                }
                surface.rail = Some(RailSurface {
                    bitmap: rail,
                    frame: None,
                    draws: 0,
                    reuses: 0,
                });
            }
            Some(surface)
        });
    }
    let Some(surface) = cache.as_mut() else {
        return;
    };
    surface.text_scale = layout.text_scale;
    surface.text_scope = layout.text_scope;
    surface
        .letters
        .begin_audit(app.ci && layout.text_scope != 0);
    let mut c = Canvas {
        dc: surface.bitmap.context(),
        layout,
        bitmap: &mut surface.bitmap,
        letters: &mut surface.letters,
        palette,
    };
    c.draw(app, &mut surface.lights);
    c.notification_bell(app);
    // The sidebar and original workspace render at native pixel density.
    // The complete composite is also the exact submitted frame for readback.
    let source = if let (Some(composite), Some(layer)) = (&mut surface.composite, &mut surface.rail)
    {
        let mut rail = layout.sidebar_layout();
        rail.width = layout.sidebar_px;
        let frame = workspace::RailFrame::capture(&rail, app);
        // A requested text-layout receipt records every draw, not only the
        // changed layers. The normal renderer can retain the exact rail pixels.
        let audit =
            app.ci && layout.text_scope != 0 && std::env::var_os("PIANINO_TEXT_LAYOUT").is_some();
        if app.measure_rail_reference || audit || layer.frame.as_ref() != Some(&frame) {
            let mut sidebar = Canvas {
                dc: layer.bitmap.context(),
                layout: &rail,
                bitmap: &mut layer.bitmap,
                letters: &mut surface.letters,
                palette,
            };
            sidebar.workspace_navigation(&frame);
            layer.frame = Some(frame);
            layer.draws = layer.draws.saturating_add(1);
        } else {
            layer.reuses = layer.reuses.saturating_add(1);
        }
        let dc = composite.context();
        // Always restore the rail from its private layer before adding the
        // current focus rectangle; an old XOR outline cannot survive reuse.
        // SAFETY: all three private memory DCs remain live for both copies.
        if unsafe {
            BitBlt(
                dc,
                0,
                0,
                layout.sidebar_px,
                size.1,
                layer.bitmap.context(),
                0,
                0,
                0x00cc0020,
            ) == 0
                || BitBlt(
                    dc,
                    layout.sidebar_px,
                    0,
                    size.0,
                    size.1,
                    surface.bitmap.context(),
                    0,
                    0,
                    0x00cc0020,
                ) == 0
        } {
            *cache = None;
            return;
        }
        dc
    } else {
        surface.bitmap.context()
    };
    if let Some(rect) = crate::win::accessibility::focus_rect() {
        // SAFETY: this rectangle is in complete physical client coordinates.
        unsafe {
            DrawFocusRect(source, &rect);
        }
    }
    // SAFETY: the destination and our memory DC remain live during BitBlt.
    let ok = unsafe {
        BitBlt(
            target,
            0,
            0,
            size.0 + layout.sidebar_px,
            size.1,
            source,
            0,
            0,
            0x00cc0020,
        )
    };
    if ok == 0 {
        *cache = None;
    }
}

fn mmss(frame: u64) -> String {
    let s = frame / u64::from(RATE);
    format!("{:02}:{:02}", s / 60, s % 60)
}
impl Canvas<'_> {
    fn notification_bell(&self, app: &App) {
        // Painting and pointer routing share the page-appropriate rectangle,
        // including the HUD toolbar and fractional DPI scaling.
        let (x, y, width, height) = self.layout.notification_bell_rect(hud_toolbar_visible(app));
        let focused = app.focus == Some(10);
        self.round(x, y, width, height, 9, if focused { PURPLE } else { BG });
        self.round(x + 1, y + 1, width - 2, height - 2, 8, BG);
        let color = if app.notifications.unread() > 0 {
            CYAN
        } else {
            MUTED
        };
        self.round(x + 8, y + 10, 18, 17, 8, color);
        self.round(x + 11, y + 13, 12, 12, 5, BG);
        self.bar(x + 6, y + 25, 22, 2, color);
        self.round(x + 15, y + 6, 4, 4, 2, color);
        self.round(x + 14, y + 29, 6, 3, 2, color);
        if app.notifications.unread() > 0 {
            self.circle(x + 27, y + 8, 5, CYAN);
        }
    }

    fn draw(&mut self, app: &App, lights: &mut neon::Lights) {
        let (w, h) = (self.layout.w, self.layout.h);
        let compact = h < 680;
        self.bar(0, 0, w + 1, h + 1, BG);
        let studio = app.catalog.is_none()
            && app.music.is_none()
            && app.data.is_none()
            && app.history.panel.is_none()
            && app.preferences.is_none()
            && !app.game.open
            && !app.sound.open
            && app.midi.step == 0
            && !app.calibration.active()
            && !app.book.open
            && app.practice.as_ref().is_none_or(|t| t.panel().is_none());
        // Leave the entire title and help line clear for long metadata.
        lights.draw(
            self,
            studio && app.title.chars().count() <= 23 && app.hud_error.is_none(),
        );
        self.bar(0, 63, w, 1, 0x292743);
        self.brand(
            if app
                .music
                .as_ref()
                .is_some_and(|p| !p.deck.open && p.name.is_none())
            {
                "Моя музыка"
            } else {
                "Pianino Studio"
            },
        );
        self.bar(276, 24, 1, 16, 0x42405c);
        if let Some(p) = &app.data {
            self.data(p);
            return;
        }
        if let Some(p) = &app.catalog {
            self.catalog(p);
            return;
        }
        if let Some(p) = &app.music {
            self.music(p);
            return;
        }
        if let Some(p) = &app.history.panel {
            self.versions(p, crate::win::versions::can_name(app));
            return;
        }
        if let Some(m) = &app.manual {
            self.manual(app, &m.guide);
            return;
        }
        if let Some(panel) = &app.appearance.panel {
            self.appearance_panel(panel);
            return;
        }
        if let Some(p) = &app.preferences {
            self.shortcuts(app, p);
            return;
        }
        if app.game.open {
            self.game(app);
            return;
        }
        if app.sound.open {
            self.sound(app);
            return;
        }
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
        if app.workspace_import.is_some() {
            self.workspace_import(app);
            return;
        }
        if app.book.is_home() && !app.book.open {
            if let Some(panel) = &app.import {
                self.import(panel);
            } else {
                self.home(app);
            }
            return;
        }
        let ready =
            studio && !app.state.busy() && app.practice.as_ref().is_none_or(|t| t.desk.is_none());
        if ready {
            let [midi, sound] = self.layout.header_actions();
            for (slot, key, ink) in [(midi, 7, WHITE), (sound, 8, CYAN)] {
                let shortcut = app.keys.label(sc::STUDIO, 111 + key);
                let wide_midi = key == 7 && w >= 1000;
                let kw = cap_width(
                    &shortcut,
                    slot.right - slot.left - if wide_midi { 130 } else { 72 },
                );
                let x = slot.right - kw - 4;
                self.label(
                    (slot.left + 4, 32, slot.room(kw)),
                    slot.label,
                    if wide_midi { 16 } else { 14 },
                    if key == 7 { 600 } else { 700 },
                    ink,
                    if wide_midi { 0 } else { 2 },
                );
                if kw > 0 {
                    self.round(x, 21, kw, 22, 6, 0x292944);
                    self.label((x, 32, kw), &shortcut, 12, 700, MUTED, 1);
                }
            }
        } else if app.practice.is_some() {
            self.label((298, 32, 120), "Тренировка", 16, 600, WHITE, 0);
            self.round(419, 20, 65, 24, 8, 0x15363e);
            self.label((419, 32, 65), "Assist", 13, 700, CYAN, 1);
        } else {
            self.label(
                (298, 32, if w >= 1050 { w - 830 } else { w - 630 }),
                if let Some(e) = app.book.text.as_ref().filter(|e| e.independent()) {
                    e.filename().unwrap_or("Новая партия")
                } else if app.book.text.is_some() {
                    "Редактор нот"
                } else if app.book.backup.is_some() {
                    "Партия из текста"
                } else {
                    "Предпросмотр"
                },
                16,
                600,
                WHITE,
                0,
            );
        }
        if !ready && w >= 1050 {
            let output = if app.ci {
                "Тестовый выход"
            } else {
                "Выход Windows"
            };
            self.label((w - 514, 32, 158), output, 13, 600, MUTED, 2);
            self.bar(w - 335, 24, 1, 16, 0x42405c);
        }
        let hint = app.keys.label(sc::STUDIO, 0x75);
        let kw = if ready { cap_width(&hint, 58) } else { 0 };
        self.label(
            (w - 320, 32, 143 - kw),
            &app.calibration.status(),
            14,
            600,
            WHITE,
            2,
        );
        if kw > 0 {
            self.round(w - 169 - kw, 21, kw, 22, 6, 0x292944);
            self.label((w - 169 - kw, 32, kw), &hint, 12, 700, MUTED, 1);
        }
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
        if let Some(panel) = &app.piano_edit {
            self.piano_edit(panel);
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
        if self.layout.modern() {
            self.cover_picture(
                36,
                y - 28,
                57,
                crate::win::music::covers::studio::image(app),
            );
        } else {
            // Legacy artwork is decorative, not a measured waveform.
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
        let phase = if app.state == Phase::Playing && app.player.repeat_snapshot().armed {
            ("Повтор", CYAN)
        } else {
            phase
        };
        self.label(
            (
                111,
                y - 12,
                self.layout
                    .tools(app)
                    .iter()
                    .map(|t| t.1)
                    .min()
                    .unwrap_or(w - 250)
                    - 123,
            ),
            &app.title,
            if compact { 24 } else { 28 },
            500,
            WHITE,
            0,
        );
        self.tools(app, y);
        let meta = if app.workspace_assist.choosing() {
            "Выберите сложность Assist · Esc — отмена".into()
        } else if let Some(message) = app.loading.status() {
            message.to_owned()
        } else if let Some(error) = &app.binding_error {
            error.clone()
        } else if app.staged() && !app.state.busy() {
            "Новая версия прозвучит при следующем запуске".into()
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
        } else if let Some(prepared) = &app.game.active {
            format!(
                "Majestic    /    Нот: {}    /    Темп {}%",
                app.chart.notes.len(),
                prepared.report.speed
            )
        } else if let Some(sheet) = app.book.project.sheet() {
            let mode = if app.player.rehearse {
                "Вступление 3 с"
            } else {
                "Клавишная партия"
            };
            format!(
                "Ноты {}    /    {}    /    Нот: {}",
                sheet.version,
                mode,
                app.chart.notes.len()
            )
        } else if self.layout.modern() {
            let octave = crate::notes::tracks::actual_octave(&app.book.project)
                .map_or("Перенос не определён", |value| {
                    value.label()
                });
            if app.book.dirty() {
                format!("{octave}  ·  Сохраните в «Ноты»")
            } else {
                format!(
                    "{octave}  /  MIDI: {} нот  /  {}",
                    app.chart.notes.len(),
                    if app.player.rehearse {
                        "Вступление 3 с"
                    } else {
                        "Фортепиано"
                    }
                )
            }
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
        self.label(
            (
                112,
                y + 18,
                self.layout
                    .tools(app)
                    .iter()
                    .map(|t| t.1)
                    .min()
                    .unwrap_or(w - 250)
                    - 123,
            ),
            &meta,
            14,
            600,
            ink,
            0,
        );
        if !self.shortcut(app, y) {
            self.round(w - 230, y - 16, 194, 34, 12, mix(SURFACE, phase.1, 7, 100));
            self.led(w - 209, y + 1, 4, phase.1);
            self.label((w - 195, y + 1, 152), phase.0, 14, 700, phase.1, 0);
        }
        self.score(app, if compact { 149 } else { 170 }, h - 153);
        self.workspace_studio_actions(app);
        self.transport(app);
        self.quick_music(app);
        if hud_toolbar_visible(app) {
            self.hud_controls(app);
        }
    }
    fn score(&mut self, app: &App, top: i32, bottom: i32) {
        let w = self.layout.w;
        self.panel(32, top, w - 64, bottom - top, PURPLE);
        let colors = [CYAN, PURPLE, 0x84addf, 0xf9ba85];
        if self.layout.score_bar(app) {
            self.workspace_score_actions(app);
        } else {
            if let Some(t) = &app.practice {
                let next = t.cue(&app.chart, app.keyboard);
                let heading = if app.state == Phase::Finished {
                    if let Some(offer) = t.session.offer().filter(|_| t.hints) {
                        let total = t.session.offer_total().unwrap_or_default();
                        format!(
                            "Посмотреть «{}»  ·  {} → {total}",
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
            } else if !app.state.busy() && !app.placement.editing() {
                self.composition_entry(app, top);
                self.versions_entry(app);
                self.music_entry(app);
            } else {
                self.label((56, top + 26, 250), "Партитура", 17, 700, WHITE, 0);
            }
            if !app.state.busy()
                && !app.placement.editing()
                && app.practice.as_ref().is_none_or(|t| t.desk.is_none())
            {
                self.action_label(
                    (w - 547, top + 26, 106),
                    &app.keys.caption(sc::STUDIO, 0x45, "Ноты"),
                    CYAN,
                );
                if app.practice.is_none() {
                    self.game_entry(app, top);
                }
            }
            let channels = app.chart.channels;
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
            } else if count <= 1 || (count <= 3 && (app.state.busy() || app.placement.editing())) {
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
                    (right - 118, top + 26, 118),
                    &format!("Каналы MIDI · {count}"),
                    14,
                    600,
                    MUTED,
                    2,
                );
            }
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
        if self.layout.score_bar(app) && app.workspace_wave.wave() {
            self.studio_waveform(app, roll, bottom);
            return;
        }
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
            // Keep the last timestamp clear of the compact panel's edge.
            let label_left = if crate::win::music::quick::visible(app) {
                (x - 25).min(x1 - 40)
            } else {
                x - 25
            };
            self.label(
                (label_left, y0 - 16, 50),
                &mmss(second * span),
                12,
                600,
                MUTED,
                1,
            );
        }
        let xplay = xp(app.frame);
        for step in 1..=if self.palette.decoration() { 14 } else { 0 } {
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
            if self.palette.decoration() {
                self.round(
                    x - 2,
                    y - 2,
                    ww + 4,
                    height + 4,
                    6,
                    mix(0x0a0c1c, color, if live { 62 } else { 17 }, 100),
                );
            }
            self.round_as(
                if live { Role::Text } else { Role::Accent },
                (x, y, ww, height),
                4,
                fill,
            );
            if self.palette.decoration() && ww >= 10 && height >= 6 {
                self.bar(x + 3, y + 1, ww - 6, 1, mix(fill, WHITE, 3, 9));
            }
            if app.practice.is_some() && n.voice == 0 {
                self.bar(x, y, ww.min(3), height, WHITE);
            }
        }
        self.bar(xplay - 1, y0, 2, y1 - y0 + 3, CYAN);
        self.circle(xplay, y0, 4, CYAN);
        self.circle(xplay, y0, 2, WHITE);
        let keys = studio_keys(app, self.layout.quick_score_right(app));
        self.played(app, &mut lit);
        self.keyboard(keys, &lit, ky, bottom - 16);
        if app.practice.is_some() || self.layout.score_bar(app) && app.workspace_wave.keys() {
            self.legends(keys, ky, bottom - 16, app.keyboard, &lit);
        }
    }

    fn studio_waveform(&mut self, app: &App, roll: Roll, bottom: i32) {
        let (x, y, w, h) = (roll.x0, roll.y0, roll.x1 - roll.x0, roll.y1 - roll.y0);
        self.wash((x, y, w, h), 7, 0x090b1b, 0x11112b);
        self.label(
            (x, y - 16, w),
            "PCM синтезатора · до громкости · без вокала",
            12,
            600,
            MUTED,
            0,
        );
        if let Some(report) = app.workspace_wave.envelope() {
            let center = y + h / 2;
            let amplitude = (h - 12).max(2) / 2;
            let yy = |v: i16| center - i32::from(v) * amplitude / 32768;
            self.bar(x, center, w, 1, 0x303750);
            let columns = w.clamp(1, 512) as usize;
            for i in 0..columns {
                let Some(peak) = report.column(i, columns) else {
                    continue;
                };
                let px = x + i as i32 * w / columns as i32;
                let next = x + (i as i32 + 1) * w / columns as i32;
                self.bar(
                    px,
                    yy(peak.max),
                    (next - px).max(1),
                    (yy(peak.min) - yy(peak.max) + 1).max(1),
                    CYAN,
                );
            }
            let last = report.frames.saturating_sub(1);
            let frame = app.scrub_frame.unwrap_or(app.frame).min(last);
            let progress =
                (u128::from(frame) * (w - 1).max(0) as u128 / u128::from(last.max(1))) as i32;
            self.bar(x + progress, y, (w - progress).clamp(1, 2), h, WHITE);
        } else {
            self.label(
                (x + 12, y + h / 2, w - 24),
                app.workspace_wave.status(),
                14,
                600,
                MUTED,
                1,
            );
        }
        let mut lit = [0; 128];
        if matches!(app.state, Phase::Playing | Phase::Paused) {
            for note in app.chart.visible(app.frame, app.frame.saturating_add(1)) {
                lit[note.pitch as usize] = CYAN;
            }
        }
        let keys = studio_keys(app, self.layout.quick_score_right(app));
        self.keyboard(keys, &lit, roll.y1 + 19, bottom - 16);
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

    fn keyboard(&mut self, keys: Keyboard, lit: &[u32; 128], y: i32, bottom: i32) {
        if self.palette.decoration() {
            self.smooth_studio_keys(keys, lit, y, bottom);
            return;
        }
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
                if self.palette.high_contrast() {
                    let height = if black { h * 3 / 5 } else { h };
                    self.round_as(
                        if black { Role::LightKey } else { Role::DarkKey },
                        (x - 1, y - 1, width + 2, height + 2),
                        4,
                        BG,
                    );
                    self.round_as(
                        if c != 0 {
                            Role::Selection
                        } else if black {
                            Role::DarkKey
                        } else {
                            Role::LightKey
                        },
                        (x, y, width, height),
                        3,
                        c,
                    );
                    continue;
                }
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

    fn transport(&mut self, app: &App) {
        let w = self.layout.w;
        let h = self.layout.h;
        let y = h - 57;
        let frame = app.scrub_frame.unwrap_or(app.frame).min(app.duration);
        self.label((35, h - 117, 60), &mmss(frame), 14, 700, WHITE, 0);
        self.label(
            (w - 100, h - 117, 64),
            &mmss(app.duration),
            14,
            600,
            MUTED,
            2,
        );
        let xend = 100 + (((w - 200) as u64 * frame) / app.duration.max(1)) as i32;
        if crate::win::playback::seek_visible(app) && !app.workspace_assist.modal() {
            if app.focus == Some(crate::win::playback::SEEK_FOCUS) {
                self.round_as(Role::Selection, (94, h - 125, w - 188, 17), 6, 0x353653);
            }
            self.label(
                (100, h - 100, w - 200),
                "Перемотка · щелчок или перетаскивание",
                12,
                600,
                MUTED,
                1,
            );
        }
        self.round(100, h - 119, w - 200, 5, 2, 0x272b47);
        self.round(100, h - 119, xend - 100, 5, 2, CYAN);
        self.led(xend, h - 117, 6, CYAN);
        self.circle(xend, h - 117, 3, WHITE);
        for (index, (x, bw)) in self.layout.transport_buttons().into_iter().enumerate() {
            let paused = matches!(app.state, Phase::Paused | Phase::CountPaused);
            let enabled = !app.workspace_assist.modal()
                && match index {
                    0 => !app.state.busy() || app.state == Phase::Stopping,
                    1 => matches!(
                        app.state,
                        Phase::Playing | Phase::Paused | Phase::CountIn | Phase::CountPaused
                    ),
                    _ => {
                        app.state.busy() && app.state != Phase::Stopping
                            || app.state == Phase::Ready && app.frame > 0
                    }
                };
            let main = enabled && (index == 0 || (index == 1 && paused));
            let hot = app.hover == Some(index) && enabled;
            let words = match index {
                0 => {
                    if app.state == Phase::Finished {
                        "Повторить"
                    } else if app.practice.is_some() || app.manual.is_some() {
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
            let ink_role = if main {
                Role::SelectionText
            } else if enabled {
                Role::ButtonText
            } else {
                Role::DisabledText
            };
            if app.focus == Some(index) {
                self.round(x - 2, y - 25, bw + 4, 50, 13, WHITE);
            } else if enabled {
                let glow = if self.palette.decoration()
                    && app.motion.animated()
                    && crate::win::music::quick::visible(app)
                {
                    i32::from(app.motion.value(index))
                } else if hot {
                    100
                } else {
                    0
                };
                if glow > 0 {
                    self.smooth_role_round(
                        Role::Focus,
                        (x - 2, y - 25, bw + 4, 50),
                        13,
                        mix(BG, PURPLE, glow, 100),
                    );
                }
            }
            if app.pressed == Some(index) && enabled {
                self.smooth_role_round(
                    if main { Role::Selection } else { Role::Button },
                    (x, y - 23, bw, 46),
                    11,
                    if main { 0x38c1bb } else { 0x344361 },
                );
            } else if enabled {
                self.cta(x, y - 23, bw, 46, main);
            } else {
                self.round_as(Role::Button, (x, y - 23, bw, 46), 11, 0x16182d);
            }
            if index == 0 || (index == 1 && paused) {
                self.triangle_as(ink_role, x + 17, y, ink);
            } else if index == 1 {
                self.round_as(ink_role, (x + 18, y - 7, 4, 15), 1, ink);
                self.round_as(ink_role, (x + 26, y - 7, 4, 15), 1, ink);
            } else {
                self.round_as(ink_role, (x + 17, y - 6, 13, 13), 3, ink);
            }
            let k = sc::name(app.keys.0[index]);
            let kw = self.layout.transport_reflow.as_ref().map_or_else(
                || cap_width(&k, if index == 1 && paused { 38 } else { 65 }),
                |g| g.captions[index].key_width,
            );
            self.label_as(
                ink_role,
                (x + 33, y, bw - 43 - kw),
                words,
                (if index == 1 && paused { 13 } else { 15 }, 700),
                ink,
                1,
            );
            if kw > 0 {
                self.round_as(
                    Role::Button,
                    (x + bw - kw - 8, y - 12, kw, 24),
                    5,
                    if main { 0x7affee } else { 0x262a46 },
                );
                self.label_as(
                    if enabled {
                        Role::ButtonText
                    } else {
                        Role::DisabledText
                    },
                    (x + bw - kw - 8, y, kw),
                    &k,
                    (12, 700),
                    ink,
                    1,
                );
            }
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
    fn waveform_hit_maps_full_source_and_rejects_outside_pixels() {
        assert_eq!(wave_frame_at(10, 10, 111, 1001), Some(0));
        assert_eq!(wave_frame_at(60, 10, 111, 1001), Some(500));
        assert_eq!(wave_frame_at(110, 10, 111, 1001), Some(1000));
        assert_eq!(wave_frame_at(9, 10, 111, 1001), None);
        assert_eq!(wave_frame_at(111, 10, 111, 1001), None);
        assert_eq!(wave_frame_at(10, 10, 111, 0), None);
        assert_eq!(wave_frame_at(10, 10, 10, 1001), None);
        assert_eq!(wave_frame_at(10, 10, 11, 1001), Some(0));
        assert_eq!(wave_frame_at(110, 10, 111, u64::MAX), Some(u64::MAX - 1));
    }

    #[test]
    fn ready_header_keeps_midi_sound_and_calibration_separate() {
        for w in 850..=1051 {
            let layout = Layout::new(w, 640, 96);
            let [midi, sound] = layout.header_actions();
            // Both keycaps may show Ctrl simultaneously.
            assert!(midi.room(56) >= if w < 932 { 55 } else { 123 });
            assert!(sound.room(56) >= if sound.label == "Звук" { 38 } else { 80 });
            assert!(midi.right + 8 <= sound.left && sound.right <= w - 325);
        }
        for w in [
            850, 864, 880, 931, 932, 999, 1000, 1024, 1050, 1280, 1366, 1920,
        ] {
            for dpi in [96, 120, 144, 168, 192] {
                let layout = Layout::new(w, 640, dpi);
                let [midi, sound] = layout.header_actions();
                let y = layout.px(32);
                for x in 0..w {
                    let is_midi = layout.rehearsal_open(x, y);
                    let is_sound = layout.sound_open(x, y);
                    if is_midi || is_sound {
                        assert!(!(is_midi && is_sound));
                        assert!(!layout.calibration_open(x, y));
                        assert!(!layout.mapping_hit(x, y));
                    }
                }
                for x in [midi.left + 4, midi.right - 5] {
                    assert!(layout.rehearsal_open(layout.px(x), y));
                }
                for x in [sound.left + 4, sound.right - 5] {
                    assert!(layout.sound_open(layout.px(x), y));
                }
            }
        }
    }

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
