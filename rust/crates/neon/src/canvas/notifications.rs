//! Notification windows share the main Neon DIB, font cache and palette.
//! Every interactive rectangle below is also used by the native controller.
use super::*;
use pianino_neon::notifications::{Action, Category, Corner, Entry, Kind, Preferences};

const PAD: i32 = 20;
const LIST_TOP: i32 = 118;
const ROW: i32 = 44;
pub const TOAST_WIDTH: i32 = 368;
pub const TOAST_HEIGHT: i32 = 148;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Center,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Search,
    Filter(bool),
    MarkRead(u64, u64),
    Clear,
    ClearConfirm,
    ClearCancel,
    Settings,
    Entry(u64),
    ListUp,
    ListDown,
    Details,
    DetailsUp,
    DetailsDown,
    Action,
    Close,
    Popup(Category),
    History(Category),
    Corner,
    SecondsDown,
    SecondsUp,
    Quiet,
    Sound,
    Save,
    Reset,
    Cancel,
    ToastOpen,
    ToastDismiss,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub width: i32,
    pub height: i32,
    pub w: i32,
    pub h: i32,
    scale: f32,
}

impl Geometry {
    pub fn panel(width: i32, height: i32, dpi: u32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let scale = (dpi.clamp(96, 384) as f32 / 96.)
            .min(width as f32 / 560.)
            .min(height as f32 / 490.);
        Some(Self {
            width,
            height,
            w: (width as f32 / scale).round() as i32,
            h: (height as f32 / scale).round() as i32,
            scale,
        })
    }

    /// Physical screen placement inside the main client's content, with
    /// its exact header and transport scale, including negative origins.
    pub fn toast(dpi: u32, client: [i32; 4], corner: Corner) -> Option<([i32; 4], Self)> {
        let [x, y, w, h] = client;
        if w <= 0 || h <= 0 {
            return None;
        }
        let owner = Layout::new(w, h, dpi);
        let margin = owner.px(12).max(8);
        let top = owner.px(64) + margin;
        let bottom = h - owner.px(98) - margin;
        let scale = (dpi.clamp(96, 384) as f32 / 96.)
            .min((w - 2 * margin) as f32 / TOAST_WIDTH as f32)
            .min((bottom - top) as f32 / TOAST_HEIGHT as f32);
        // A toast can wait in the center instead of covering transport or
        // becoming unreadably small on a temporarily collapsed client.
        if scale < 0.9 {
            return None;
        }
        let width = (TOAST_WIDTH as f32 * scale).round() as i32;
        let height = (TOAST_HEIGHT as f32 * scale).round() as i32;
        let left = match corner {
            Corner::TopLeft | Corner::BottomLeft => margin,
            Corner::TopRight | Corner::BottomRight => w - margin - width,
        };
        let top = match corner {
            Corner::TopLeft | Corner::TopRight => top,
            Corner::BottomLeft | Corner::BottomRight => bottom - height,
        };
        Some((
            [x + left, y + top, width, height],
            Self {
                width,
                height,
                w: TOAST_WIDTH,
                h: TOAST_HEIGHT,
                scale,
            },
        ))
    }

    fn layout(self) -> Layout {
        Layout {
            width: self.width,
            height: self.height,
            w: self.w,
            h: self.h,
            scale: self.scale,
            ..Layout::new(self.width, self.height, 96)
        }
    }

    pub fn point(self, x: i32, y: i32) -> [i32; 2] {
        [
            (x as f32 / self.scale) as i32,
            (y as f32 / self.scale) as i32,
        ]
    }

    pub fn pixels(self, [x, y, w, h]: [i32; 4]) -> [i32; 4] {
        let p = |n: i32| (n as f32 * self.scale).round() as i32;
        [p(x), p(y), p(x + w), p(y + h)]
    }

    pub fn detail_top(self) -> i32 {
        self.h - 208
    }

    pub fn visible_rows(self) -> usize {
        ((self.detail_top() - LIST_TOP - 12) / ROW).max(1) as usize
    }

    pub fn detail_rows(self) -> usize {
        ((self.h - 84 - self.detail_top() - 39) / 19).max(1) as usize
    }

    fn clear_buttons(self) -> [[i32; 4]; 2] {
        let y = self.detail_top() + 87;
        [[PAD + 8, y, 180, 30], [PAD + 200, y, 132, 30]]
    }

    fn settings_row(self) -> i32 {
        ((self.h - 290) / 8).clamp(24, 32)
    }

    pub fn controls(self, model: &Model) -> Vec<Control> {
        let mut out = Vec::with_capacity(30);
        let mut add = |hit, rect, enabled| out.push(Control { hit, rect, enabled });
        match model {
            Model::Center(view) => {
                if view.clear.is_some() {
                    let [confirm, cancel] = self.clear_buttons();
                    add(Hit::ClearConfirm, confirm, true);
                    add(Hit::ClearCancel, cancel, true);
                    add(Hit::Close, [self.w - 122, self.h - 48, 102, 30], true);
                    return out;
                }
                add(Hit::Filter(false), [self.w - 250, 14, 62, 28], true);
                add(Hit::Filter(true), [self.w - 178, 14, 158, 28], true);
                add(Hit::Search, [PAD, 70, self.w - 264, 32], true);
                add(
                    Hit::Clear,
                    [self.w - 232, 70, 100, 32],
                    view.clearable_count() != 0,
                );
                add(Hit::Settings, [self.w - 122, 70, 102, 32], true);
                let rows = view.filtered();
                let top = view
                    .scroll
                    .min(rows.len().saturating_sub(self.visible_rows()));
                for (i, entry) in rows.iter().skip(top).take(self.visible_rows()).enumerate() {
                    add(
                        Hit::Entry(entry.id),
                        [PAD, LIST_TOP + i as i32 * ROW, self.w - 72, ROW - 4],
                        true,
                    );
                }
                add(Hit::ListUp, [self.w - 43, LIST_TOP, 23, 26], top != 0);
                add(
                    Hit::ListDown,
                    [self.w - 43, self.detail_top() - 40, 23, 26],
                    top + self.visible_rows() < rows.len(),
                );
                let selected = view.selected();
                if let Some(entry) = selected {
                    add(
                        Hit::MarkRead(entry.id, entry.revision),
                        [self.w - 224, self.detail_top(), 204, 26],
                        entry.unread,
                    );
                }
                add(
                    Hit::Details,
                    [
                        PAD,
                        self.detail_top() + 30,
                        self.w - 72,
                        self.h - 110 - self.detail_top(),
                    ],
                    selected.is_some(),
                );
                add(
                    Hit::DetailsUp,
                    [self.w - 43, self.detail_top() + 30, 23, 25],
                    view.detail_scroll != 0,
                );
                add(
                    Hit::DetailsDown,
                    [self.w - 43, self.h - 107, 23, 25],
                    view.detail_scroll + self.detail_rows() < view.lines.len(),
                );
                add(
                    Hit::Action,
                    [PAD, self.h - 48, 248, 30],
                    selected.is_some_and(|e| e.action.is_some()),
                );
                add(Hit::Close, [self.w - 122, self.h - 48, 102, 30], true);
            }
            Model::Settings(view) => {
                add(Hit::Search, [PAD, 59, self.w - 40, 30], true);
                for (i, category) in view.categories().into_iter().enumerate() {
                    let y = 120 + i as i32 * self.settings_row();
                    add(Hit::Popup(category), [self.w - 194, y, 76, 23], true);
                    add(
                        Hit::History(category),
                        [self.w - 96, y, 76, 23],
                        category != Category::Updates,
                    );
                }
                add(Hit::Corner, [PAD, self.h - 156, 256, 29], true);
                add(
                    Hit::SecondsDown,
                    [self.w - 169, self.h - 156, 32, 29],
                    view.draft.seconds > 2,
                );
                add(
                    Hit::SecondsUp,
                    [self.w - 52, self.h - 156, 32, 29],
                    view.draft.seconds < 15,
                );
                add(Hit::Quiet, [PAD, self.h - 116, 330, 28], true);
                add(Hit::Sound, [self.w - 182, self.h - 116, 162, 28], true);
                add(Hit::Save, [PAD, self.h - 48, 150, 30], view.can_save);
                add(Hit::Reset, [182, self.h - 48, 140, 30], true);
                add(Hit::Cancel, [self.w - 142, self.h - 48, 122, 30], true);
            }
        }
        out
    }

    pub fn hit(self, model: &Model, x: i32, y: i32) -> Option<Hit> {
        self.controls(model).into_iter().find_map(|c| {
            let [l, t, r, b] = self.pixels(c.rect);
            (c.enabled && (l..r).contains(&x) && (t..b).contains(&y)).then_some(c.hit)
        })
    }

    pub fn toast_hit(self, x: i32, y: i32) -> Option<Hit> {
        let [x, y] = self.point(x, y);
        if (self.w - 38..self.w - 10).contains(&x) && (10..38).contains(&y) {
            Some(Hit::ToastDismiss)
        } else if (16..self.w - 16).contains(&x) && (109..137).contains(&y) {
            Some(Hit::ToastOpen)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Control {
    pub hit: Hit,
    pub rect: [i32; 4],
    pub enabled: bool,
}

pub fn matches(query: &str, value: &str) -> bool {
    let value = value.to_lowercase().replace('ё', "е");
    query
        .to_lowercase()
        .replace('ё', "е")
        .split_whitespace()
        .all(|word| value.contains(word))
}

pub struct CenterView {
    /// Newest first; this is a bounded presentation copy, never a second policy.
    pub entries: Vec<Entry>,
    pub query: String,
    pub unread_only: bool,
    pub selected: Option<u64>,
    pub scroll: usize,
    pub detail_scroll: usize,
    pub lines: Vec<String>,
    pub unread: usize,
    pub update_pending: bool,
    pub focus: Hit,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub clear: Option<ClearConfirmation>,
}

/// Immutable event versions shown by the existing details pane before Clear.
/// The live list may change while the user considers the confirmation.
pub struct ClearConfirmation {
    pub entries: Vec<(u64, u64)>,
}

impl CenterView {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            query: String::new(),
            unread_only: false,
            selected: None,
            scroll: 0,
            detail_scroll: 0,
            lines: Vec::new(),
            unread: 0,
            update_pending: false,
            focus: Hit::Search,
            error: None,
            notice: None,
            clear: None,
        }
    }

    pub fn filtered(&self) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|entry| {
                (!self.unread_only || entry.unread)
                    && matches(
                        &self.query,
                        &format!(
                            "{} {} {} {}",
                            entry.category.label(),
                            entry.kind.label(),
                            entry.source,
                            entry.message
                        ),
                    )
            })
            .collect()
    }

    pub fn clearable_count(&self) -> usize {
        self.filtered()
            .iter()
            .filter(|entry| entry.clearable())
            .count()
    }

    pub fn begin_clear(&mut self) -> bool {
        if self.clear.is_some() {
            return false;
        }
        let entries: Vec<_> = self
            .filtered()
            .into_iter()
            .filter(|entry| entry.clearable())
            .map(|entry| (entry.id, entry.revision))
            .collect();
        if entries.is_empty() {
            return false;
        }
        self.clear = Some(ClearConfirmation { entries });
        self.notice = None;
        self.focus = Hit::ClearCancel;
        true
    }

    pub fn cancel_clear(&mut self) -> bool {
        if self.clear.take().is_none() {
            return false;
        }
        self.focus = if self.clearable_count() == 0 {
            Hit::Search
        } else {
            Hit::Clear
        };
        true
    }

    pub fn selected(&self) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|entry| Some(entry.id) == self.selected)
    }

    pub fn normalize(&mut self, geometry: Geometry) {
        let rows = self.filtered();
        let count = rows.len();
        let selected = rows
            .iter()
            .find(|e| Some(e.id) == self.selected)
            .map(|e| e.id)
            .or_else(|| rows.first().map(|e| e.id));
        if selected != self.selected {
            self.selected = selected;
            self.detail_scroll = 0;
        }
        self.scroll = self
            .scroll
            .min(count.saturating_sub(geometry.visible_rows()));
        if let Hit::MarkRead(id, revision) = self.focus
            && !self
                .selected()
                .is_some_and(|entry| entry.id == id && entry.revision == revision && entry.unread)
        {
            self.focus = self.selected.map_or(Hit::Search, Hit::Entry);
        }
    }
}

pub struct SettingsView {
    pub draft: Preferences,
    pub saved: Preferences,
    pub query: String,
    pub focus: Hit,
    pub can_save: bool,
    pub error: Option<String>,
}

impl SettingsView {
    pub fn new(saved: Preferences, can_save: bool, error: Option<String>) -> Self {
        Self {
            draft: saved,
            saved,
            query: String::new(),
            focus: Hit::Search,
            can_save,
            error,
        }
    }

    pub fn categories(&self) -> Vec<Category> {
        Category::ALL
            .into_iter()
            .filter(|c| matches(&self.query, c.label()))
            .collect()
    }

    pub fn dirty(&self) -> bool {
        self.saved != self.draft
    }
}

pub enum Model {
    Center(CenterView),
    Settings(SettingsView),
}

impl Model {
    pub fn focus(&self) -> Hit {
        match self {
            Self::Center(v) => v.focus,
            Self::Settings(v) => v.focus,
        }
    }
    pub fn set_focus(&mut self, hit: Hit) {
        match self {
            Self::Center(v) => v.focus = hit,
            Self::Settings(v) => v.focus = hit,
        }
    }
    pub fn query_mut(&mut self) -> &mut String {
        match self {
            Self::Center(v) => &mut v.query,
            Self::Settings(v) => &mut v.query,
        }
    }
    pub fn next_focus(&mut self, geometry: Geometry, backwards: bool) {
        let controls: Vec<_> = geometry
            .controls(self)
            .into_iter()
            .filter(|c| c.enabled)
            .collect();
        if controls.is_empty() {
            return;
        }
        let current = controls
            .iter()
            .position(|c| c.hit == self.focus())
            .unwrap_or(0);
        let next = if backwards {
            (current + controls.len() - 1) % controls.len()
        } else {
            (current + 1) % controls.len()
        };
        self.set_focus(controls[next].hit);
    }
}

pub fn action_label(action: Action) -> &'static str {
    match action {
        Action::OpenUpdates => "Обновления",
        Action::OpenSettings => "Открыть настройки",
        Action::OpenLibrary => "Открыть библиотеку",
        Action::OpenDiagnostics => "Открыть диагностику",
        Action::OpenPerformance => "Открыть выступление",
    }
}

fn color(kind: Kind) -> u32 {
    match kind {
        Kind::Error => 0xff7896,
        Kind::Warning => 0xffd188,
        Kind::Update => PURPLE,
        Kind::Success => CYAN,
        Kind::Info | Kind::Progress => MUTED,
    }
}

#[derive(Default)]
pub struct Painter {
    surface: Option<Surface>,
    measure: Option<Measure>,
}

struct Measure {
    font: H,
    scale: f32,
}
impl Drop for Measure {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.font) };
    }
}

impl Painter {
    fn surface(&mut self, geometry: Geometry) -> bool {
        let size = (geometry.width, geometry.height);
        if self.surface.as_ref().is_none_or(|s| s.size != size) {
            self.surface = Surface::new(size);
        }
        self.surface.is_some()
    }

    fn lines(&mut self, geometry: Geometry, text: &str, width: i32) -> Vec<String> {
        if !self.surface(geometry) {
            return vec![text.into()];
        }
        if self
            .measure
            .as_ref()
            .is_none_or(|m| m.scale != geometry.scale)
        {
            let font = unsafe {
                CreateFontW(
                    -(14. * geometry.scale * 4.).round() as i32,
                    0,
                    0,
                    0,
                    400,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    3,
                    0,
                    wide("Manrope").as_ptr(),
                )
            };
            self.measure = (font != 0).then_some(Measure {
                font,
                scale: geometry.scale,
            });
        }
        let Some(measure) = &self.measure else {
            return vec![text.into()];
        };
        let dc = self.surface.as_ref().unwrap().bitmap.context();
        let old = unsafe { SelectObject(dc, measure.font) };
        let limit = (width as f32 * geometry.scale * 4.).floor() as i32;
        let lines = wrap(text, |s| {
            let units = wide(s);
            let mut rect = Rect::default();
            unsafe {
                DrawTextW(
                    dc,
                    units.as_ptr(),
                    (units.len() - 1) as i32,
                    &mut rect,
                    0x400 | 0x20 | 0x800,
                )
            };
            rect.r <= limit
        });
        unsafe { SelectObject(dc, old) };
        lines
    }

    pub fn prepare(&mut self, geometry: Geometry, model: &mut Model) {
        if let Model::Center(view) = model {
            view.normalize(geometry);
            view.lines = view
                .selected()
                .map(|entry| format!("{}\n{}", entry.source, entry.message))
                .map_or_else(Vec::new, |text| {
                    self.lines(geometry, &text, geometry.w - 100)
                });
            view.detail_scroll = view
                .detail_scroll
                .min(view.lines.len().saturating_sub(geometry.detail_rows()));
        }
    }

    pub fn paint(&mut self, target: H, geometry: Geometry, model: &Model) -> bool {
        if !self.surface(geometry) {
            return false;
        }
        let surface = self.surface.as_mut().unwrap();
        let layout = geometry.layout();
        let mut c = Canvas {
            dc: surface.bitmap.context(),
            layout: &layout,
            bitmap: &mut surface.bitmap,
            letters: &mut surface.letters,
            palette: pianino_neon::appearance::system::current(),
        };
        c.bar(0, 0, geometry.w, geometry.h, BG);
        match model {
            Model::Center(view) => draw_center(&mut c, geometry, view),
            Model::Settings(view) => draw_settings(&mut c, geometry, view),
        }
        for control in geometry.controls(model) {
            if control.enabled && control.hit == model.focus() {
                outline(&c, control.rect, CYAN);
            }
        }
        unsafe {
            BitBlt(
                target,
                0,
                0,
                geometry.width,
                geometry.height,
                surface.bitmap.context(),
                0,
                0,
                0x00cc0020,
            ) != 0
        }
    }

    pub fn toast(&mut self, target: H, geometry: Geometry, entry: &Entry) -> bool {
        let lines = self.lines(geometry, &entry.message, geometry.w - 36);
        if !self.surface(geometry) {
            return false;
        }
        let surface = self.surface.as_mut().unwrap();
        let layout = geometry.layout();
        let mut c = Canvas {
            dc: surface.bitmap.context(),
            layout: &layout,
            bitmap: &mut surface.bitmap,
            letters: &mut surface.letters,
            palette: pianino_neon::appearance::system::current(),
        };
        c.bar(0, 0, geometry.w, geometry.h, BG);
        c.round(1, 1, geometry.w - 2, geometry.h - 2, 12, SURFACE);
        c.bar(1, 12, 3, geometry.h - 24, color(entry.kind));
        let title = if entry.count > 1 {
            format!(
                "{} · {} ×{}",
                entry.kind.label(),
                entry.category.label(),
                entry.count
            )
        } else {
            format!("{} · {}", entry.kind.label(), entry.category.label())
        };
        c.label(
            (16, 24, geometry.w - 64),
            &title,
            12,
            600,
            color(entry.kind),
            0,
        );
        c.label((geometry.w - 35, 24, 22), "×", 20, 400, MUTED, 1);
        for (i, line) in lines.iter().take(2).enumerate() {
            let text = if i == 1 && lines.len() > 2 {
                format!("{line}…")
            } else {
                line.clone()
            };
            c.label(
                (16, 55 + i as i32 * 22, geometry.w - 32),
                &text,
                14,
                400,
                WHITE,
                0,
            );
        }
        button(
            &mut c,
            [16, 109, geometry.w - 32, 28],
            entry.action.map_or("Подробнее", action_label),
            true,
            true,
        );
        unsafe {
            BitBlt(
                target,
                0,
                0,
                geometry.width,
                geometry.height,
                surface.bitmap.context(),
                0,
                0,
                0x00cc0020,
            ) != 0
        }
    }
}

fn outline(c: &Canvas<'_>, [x, y, w, h]: [i32; 4], color: u32) {
    c.bar(x - 2, y - 2, w + 4, 1, color);
    c.bar(x - 2, y + h + 1, w + 4, 1, color);
    c.bar(x - 2, y - 2, 1, h + 4, color);
    c.bar(x + w + 1, y - 2, 1, h + 4, color);
}

fn button(c: &mut Canvas<'_>, [x, y, w, h]: [i32; 4], label: &str, enabled: bool, accent: bool) {
    c.round(
        x,
        y,
        w,
        h,
        6,
        if enabled && accent { CYAN } else { SURFACE },
    );
    c.label(
        (x + 6, y + h / 2, w - 12),
        label,
        13,
        600,
        if !enabled {
            MUTED
        } else if accent {
            BG
        } else {
            WHITE
        },
        1,
    );
}

fn search(c: &mut Canvas<'_>, rect: [i32; 4], query: &str, hint: &str, focused: bool) {
    let [x, y, w, h] = rect;
    c.round(x, y, w, h, 6, SURFACE);
    let text = if query.is_empty() {
        hint.to_owned()
    } else if focused {
        format!("{query}│")
    } else {
        query.to_owned()
    };
    c.label(
        (x + 10, y + h / 2, w - 20),
        &text,
        13,
        400,
        if query.is_empty() { MUTED } else { WHITE },
        0,
    );
}

fn draw_center(c: &mut Canvas<'_>, g: Geometry, v: &CenterView) {
    let pending = v.clear.is_some();
    c.label((PAD, 27, g.w - 290), "Уведомления", 22, 500, WHITE, 0);
    c.label(
        (PAD, 51, g.w - 40),
        &format!("Непрочитанных: {} · История текущего сеанса", v.unread),
        12,
        400,
        MUTED,
        0,
    );
    button(c, [g.w - 250, 14, 62, 28], "Все", !pending, !v.unread_only);
    button(
        c,
        [g.w - 178, 14, 158, 28],
        "Непрочитанные",
        !pending,
        v.unread_only,
    );
    search(
        c,
        [PAD, 70, g.w - 264, 32],
        &v.query,
        "Поиск событий…",
        !pending && v.focus == Hit::Search,
    );
    button(
        c,
        [g.w - 232, 70, 100, 32],
        "Очистить",
        !pending && v.clearable_count() != 0,
        false,
    );
    button(c, [g.w - 122, 70, 102, 32], "Настройки", !pending, false);
    let rows = v.filtered();
    if rows.is_empty() {
        c.label(
            (PAD + 16, LIST_TOP + 36, g.w - 72),
            if v.unread_only {
                "Непрочитанные события не найдены"
            } else if v.query.is_empty() {
                "Здесь появятся события программы"
            } else {
                "События не найдены"
            },
            14,
            400,
            MUTED,
            0,
        );
    }
    for (i, entry) in rows
        .iter()
        .skip(v.scroll)
        .take(g.visible_rows())
        .enumerate()
    {
        let y = LIST_TOP + i as i32 * ROW;
        c.round(
            PAD,
            y,
            g.w - 72,
            ROW - 4,
            7,
            if Some(entry.id) == v.selected {
                0x263342
            } else {
                SURFACE
            },
        );
        c.bar(PAD + 1, y + 9, 3, 22, color(entry.kind));
        let title = format!(
            "{}{}{}",
            entry.category.label(),
            if entry.unread { " · новое" } else { "" },
            if entry.count > 1 {
                format!(" · ×{}", entry.count)
            } else {
                String::new()
            }
        );
        c.label(
            (PAD + 12, y + 12, g.w - 100),
            &title,
            11,
            600,
            color(entry.kind),
            0,
        );
        c.label(
            (PAD + 12, y + 29, g.w - 100),
            &entry.message,
            13,
            400,
            WHITE,
            0,
        );
    }
    button(
        c,
        [g.w - 43, LIST_TOP, 23, 26],
        "↑",
        !pending && v.scroll > 0,
        false,
    );
    button(
        c,
        [g.w - 43, g.detail_top() - 40, 23, 26],
        "↓",
        !pending && v.scroll + g.visible_rows() < rows.len(),
        false,
    );
    let y = g.detail_top();
    c.bar(PAD, y - 6, g.w - 40, 1, BORDER);
    if let Some(confirmation) = &v.clear {
        c.round(PAD, y, g.w - 40, g.h - 80 - y, 7, SURFACE);
        c.label(
            (PAD + 8, y + 13, g.w - 56),
            "Очистить события из текущего списка?",
            14,
            600,
            WHITE,
            0,
        );
        c.label(
            (PAD + 8, y + 39, g.w - 56),
            &format!(
                "Будет удалено: {} · Учитываются поиск и фильтр",
                confirmation.entries.len()
            ),
            12,
            400,
            WHITE,
            0,
        );
        c.label(
            (PAD + 8, y + 62, g.w - 56),
            "Актуальное уведомление об обновлении останется.",
            12,
            400,
            MUTED,
            0,
        );
        let [confirm, cancel] = g.clear_buttons();
        button(c, confirm, "Очистить", true, false);
        button(c, cancel, "Отмена", true, true);
    } else {
        c.label(
            (PAD + 8, y + 12, g.w - 264),
            "Подробности",
            13,
            600,
            PURPLE,
            0,
        );
        if let Some(entry) = v.selected() {
            button(
                c,
                [g.w - 224, y, 204, 26],
                "Отметить прочитанным",
                entry.unread,
                false,
            );
        }
    }
    if !pending && v.selected().is_some() {
        for (i, line) in v
            .lines
            .iter()
            .skip(v.detail_scroll)
            .take(g.detail_rows())
            .enumerate()
        {
            c.label(
                (PAD + 8, y + 39 + i as i32 * 19, g.w - 100),
                line,
                14,
                400,
                WHITE,
                0,
            );
        }
        button(
            c,
            [g.w - 43, y + 30, 23, 25],
            "↑",
            v.detail_scroll > 0,
            false,
        );
        button(
            c,
            [g.w - 43, g.h - 107, 23, 25],
            "↓",
            v.detail_scroll + g.detail_rows() < v.lines.len(),
            false,
        );
    } else if !pending {
        c.label(
            (PAD + 8, y + 42, g.w - 80),
            "Выберите событие, чтобы увидеть подробности",
            13,
            400,
            MUTED,
            0,
        );
    }
    let status = if pending {
        "Esc — отменить очистку · Новые и изменившиеся события сохранятся"
    } else {
        v.error
            .as_deref()
            .or(v.notice.as_deref())
            .unwrap_or(if v.update_pending {
                "При очистке актуальное обновление останется в центре"
            } else {
                "Tab — переход · ↑ ↓ — список и подробности · Esc — закрыть"
            })
    };
    c.label(
        (PAD, g.h - 66, g.w - 40),
        status,
        11,
        400,
        if v.error.is_some() { 0xff7896 } else { MUTED },
        0,
    );
    let action = v.selected().and_then(|e| e.action);
    button(
        c,
        [PAD, g.h - 48, 248, 30],
        action.map_or("Нет дополнительного действия", action_label),
        !pending && action.is_some(),
        !pending && action.is_some(),
    );
    button(c, [g.w - 122, g.h - 48, 102, 30], "Закрыть", true, false);
}

fn draw_settings(c: &mut Canvas<'_>, g: Geometry, v: &SettingsView) {
    c.label(
        (PAD, 26, g.w - 40),
        "Настройки уведомлений",
        21,
        500,
        WHITE,
        0,
    );
    c.label(
        (PAD, 46, g.w - 40),
        "Экран и история настраиваются отдельно",
        12,
        400,
        MUTED,
        0,
    );
    search(
        c,
        [PAD, 59, g.w - 40, 30],
        &v.query,
        "Поиск категории: ошибки, игра, результаты…",
        v.focus == Hit::Search,
    );
    c.label((PAD, 105, g.w - 254), "Категория", 12, 600, MUTED, 0);
    c.label((g.w - 194, 105, 76), "На экране", 12, 600, MUTED, 1);
    c.label((g.w - 96, 105, 76), "В истории", 12, 600, MUTED, 1);
    let categories = v.categories();
    if categories.is_empty() {
        c.label(
            (PAD, 150, g.w - 40),
            "Категории не найдены",
            14,
            400,
            MUTED,
            0,
        );
    }
    for (i, category) in categories.into_iter().enumerate() {
        let y = 120 + i as i32 * g.settings_row();
        c.label(
            (PAD, y + 11, g.w - 252),
            category.label(),
            13,
            400,
            WHITE,
            0,
        );
        let popup = v.draft.popup_mask & category.bit() != 0;
        let history = v.draft.history_mask & category.bit() != 0;
        button(
            c,
            [g.w - 194, y, 76, 23],
            if popup { "Да" } else { "Нет" },
            true,
            popup,
        );
        button(
            c,
            [g.w - 96, y, 76, 23],
            if category == Category::Updates {
                "Всегда"
            } else if history {
                "Да"
            } else {
                "Нет"
            },
            category != Category::Updates,
            history,
        );
    }
    c.bar(PAD, g.h - 165, g.w - 40, 1, BORDER);
    button(
        c,
        [PAD, g.h - 156, 256, 29],
        &format!("Угол: {}  ›", v.draft.corner.label()),
        true,
        false,
    );
    c.label((g.w - 238, g.h - 142, 60), "Показ", 13, 400, MUTED, 0);
    button(
        c,
        [g.w - 169, g.h - 156, 32, 29],
        "−",
        v.draft.seconds > 2,
        false,
    );
    c.label(
        (g.w - 130, g.h - 142, 70),
        &format!("{} с", v.draft.seconds),
        14,
        600,
        WHITE,
        1,
    );
    button(
        c,
        [g.w - 52, g.h - 156, 32, 29],
        "+",
        v.draft.seconds < 15,
        false,
    );
    button(
        c,
        [PAD, g.h - 116, 330, 28],
        if v.draft.quiet_during_playback {
            "Тихо при исполнении: да"
        } else {
            "Тихо при исполнении: нет"
        },
        true,
        false,
    );
    button(
        c,
        [g.w - 182, g.h - 116, 162, 28],
        if v.draft.sound {
            "Звук: включён"
        } else {
            "Звук: выключен"
        },
        true,
        false,
    );
    let status = v.error.as_deref().unwrap_or(if v.dirty() {
        "Есть несохранённые изменения"
    } else {
        "Сброс меняет черновик · Отмена сохраняет прежние настройки"
    });
    c.label(
        (PAD, g.h - 72, g.w - 40),
        status,
        11,
        400,
        if v.error.is_some() { 0xff7896 } else { MUTED },
        0,
    );
    button(c, [PAD, g.h - 48, 150, 30], "Сохранить", v.can_save, true);
    button(c, [182, g.h - 48, 140, 30], "Сбросить", true, false);
    button(c, [g.w - 142, g.h - 48, 122, 30], "Отмена", true, false);
}

fn wrap(text: &str, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if fits(&candidate) {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            for ch in word.chars() {
                let mut candidate = line.clone();
                candidate.push(ch);
                if !line.is_empty() && !fits(&candidate) {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(ch);
            }
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests;
