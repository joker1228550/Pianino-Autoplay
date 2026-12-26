//! The list and the editor share one aspect-preserving preview renderer.
use super::*;
use crate::{
    bundle::covers::Mode,
    library::Id,
    thumbnails::Image,
    win::music::{
        Action, Panel,
        covers::{self as art, Button, Editor},
    },
};
use Button::*;
use pianino_neon::appearance::raster::{rounded_coverage, stroke};
mod online;

type Control = (Button, i32, i32, i32, &'static str);
impl Layout {
    pub fn cover_region(&self, row: usize) -> Rect {
        let top = self.music_top() + 40 * row as i32;
        Rect {
            l: self.xpx(78),
            t: self.px(top),
            r: self.xpx(117),
            b: self.px(top + 37),
        }
    }
    fn cover_controls(&self) -> [Control; 9] {
        let x = 326;
        let width = ((self.w - x - 78) / 2).min(280);
        let right = x + width + 14;
        let bottom = self.h - 48;
        [
            (File, x, 190, width, "Выбрать файл"),
            (Clipboard, right, 190, width, "Из буфера обмена"),
            (Hide, x, 248, width, "Скрыть обложку"),
            (Auto, right, 248, width, "Авто"),
            (Archive, 66, 338, 202, "Из архива"),
            (Search, x, 300, width, "Поиск обложки"),
            (Link, right, 300, width, "По ссылке"),
            (Cancel, 36, bottom, 145, "Отмена"),
            (Apply, self.w - 208, bottom, 172, "Применить"),
        ]
    }
    pub(crate) fn accessible_cover_controls(&self) -> Vec<super::accessibility::Area<Button>> {
        self.cover_controls()
            .into_iter()
            .map(|(action, x, y, width, label)| {
                (
                    action,
                    self.accessible_rect(x, y - 20, width, 40),
                    label.into(),
                )
            })
            .collect()
    }
    pub(crate) fn accessible_cover_preview(&self) -> [crate::accessibility::Bounds; 2] {
        [
            self.accessible_rect(60, 132, 104, 104),
            self.accessible_rect(184, 132, 104, 104),
        ]
    }
    pub(crate) fn accessible_cover_summary(&self) -> crate::accessibility::Bounds {
        self.accessible_rect(326, 100, self.w - 390, 55)
    }
    pub fn cover_hit(&self, x: i32, y: i32) -> Option<Button> {
        let (x, y) = self.logical_point(x, y);
        self.cover_controls()
            .into_iter()
            .find(|&(_, l, t, w, _)| (l..l + w).contains(&x) && (y - t).abs() <= 20)
            .map(|a| a.0)
    }
}

// WIC returns premultiplied BGRA. Interpolate all four channels before
// compositing against the actual GDI background, including transparent edges.
fn blend(p: [u32; 4], fx: f32, fy: f32, bg: u32) -> u32 {
    let value = |shift: u32| {
        let [a, b, c, d] = p.map(|v| ((v >> shift) & 255) as f32);
        (a + (b - a) * fx) * (1. - fy) + (c + (d - c) * fx) * fy
    };
    let inverse = 1. - value(24) / 255.;
    [0, 8, 16].into_iter().fold(0, |rgb, shift| {
        let channel = value(shift) + inverse * ((bg >> shift) & 255) as f32;
        rgb | ((channel.round().min(255.) as u32) << shift)
    })
}

impl Canvas<'_> {
    fn cover_picture(&mut self, x: i32, y: i32, side: i32, image: Option<&Image>) {
        self.round(x, y, side, side, 7, 0x202443);
        let Some(image) = image else {
            let r = (side / 10).max(3);
            let (cx, cy) = (x + side / 2, y + side / 2);
            self.circle(cx - r, cy + r, r, PURPLE);
            let scale = self.layout.scale;
            let points = [
                [cx, cy + r],
                [cx, cy - 2 * r],
                [cx + r, cy - 2 * r + 1],
                [cx + 2 * r, cy - r],
            ]
            .map(|[x, y]| [(x + self.layout.offset) as f32 * scale, y as f32 * scale]);
            stroke(
                self.bitmap.pixels_mut(),
                (self.layout.width, self.layout.height),
                &points,
                (r as f32 * 0.28 * scale).max(0.65),
                self.palette.color(Role::Accent, PURPLE),
            );
            return;
        };
        let (w, h, pixels) = image.data();
        let (w, h) = (i32::from(w), i32::from(h));
        let rect = self.rect(x, y, side, side);
        let scale = (rect.r - rect.l).min(rect.b - rect.t);
        let dw = (scale * w / w.max(h)).max(1);
        let dh = (scale * h / w.max(h)).max(1);
        let ox = (rect.l + rect.r - dw) / 2;
        let oy = (rect.t + rect.b - dh) / 2;
        let axis = |i: i32, src: i32, dst: i32| {
            let v =
                (((i as f32 + 0.5) * src as f32 / dst as f32) - 0.5).clamp(0., (src - 1) as f32);
            (v as i32, (v as i32 + 1).min(src - 1), v.fract())
        };
        let get = |a, b| pixels[(b * w + a) as usize];
        let out = self.bitmap.pixels_mut();
        let radius = (4. * self.layout.scale).min(dw.min(dh) as f32 * 0.5);
        for j in 0..dh {
            let (t, b, fy) = axis(j, h, dh);
            for i in 0..dw {
                if !(0..self.layout.width).contains(&(ox + i))
                    || !(0..self.layout.height).contains(&(oy + j))
                {
                    continue;
                }
                let alpha =
                    rounded_coverage(i as f32 + 0.5, j as f32 + 0.5, dw as f32, dh as f32, radius);
                if alpha == 0 {
                    continue;
                }
                let (l, r, fx) = axis(i, w, dw);
                let index = ((oy + j) * self.layout.width + ox + i) as usize;
                let background = out[index];
                let image = blend(
                    [get(l, t), get(r, t), get(l, b), get(r, b)],
                    fx,
                    fy,
                    background,
                );
                out[index] = mix(background, image, i32::from(alpha), 255);
            }
        }
    }
    pub(super) fn cover_tile(&mut self, p: &Panel, id: Id, i: usize, y: i32, selected: bool) {
        self.bar(78, y + 1, 39, 35, if selected { 0x28274b } else { SURFACE });
        self.round(
            80,
            y + 1,
            35,
            35,
            9,
            if p.focus == Action::Cover(i) {
                CYAN
            } else {
                BORDER
            },
        );
        self.cover_picture(82, y + 3, 31, p.art.get(id));
    }
    pub(super) fn cover_editor(&mut self, p: &Panel, e: &Editor) {
        if let Some(online) = &e.online {
            self.online_editor(p, e, online);
            return;
        }
        let (w, h) = (self.layout.w, self.layout.h);
        self.label((298, 32, w - 334), "Обложка композиции", 18, 700, WHITE, 0);
        self.panel(36, 88, w - 72, 300, PURPLE);
        self.label((60, 111, 104), "Сейчас", 14, 600, MUTED, 1);
        self.label((184, 111, 104), "Предпросмотр", 14, 600, WHITE, 1);
        self.cover_picture(60, 132, 104, e.current_image());
        self.cover_picture(184, 132, 104, e.image());
        self.label((60, 260, 104), e.current_description(), 14, 600, MUTED, 1);
        self.label((184, 260, 104), e.draft_description(), 14, 600, CYAN, 1);
        let mode = match e.mode() {
            Mode::Manual => "Выбрана вручную",
            Mode::Hidden => "Обложка скрыта",
            Mode::Auto if e.image().is_some() => "Выбрана в архиве",
            Mode::Auto => "Обложка не выбрана",
        };
        self.label((48, 374, 238), mode, 14, 600, CYAN, 1);
        let title = if self.layout.workspace {
            format!("Обложка · {}", e.title())
        } else {
            e.title().to_owned()
        };
        self.label((326, 119, w - 390), &title, 21, 700, WHITE, 0);
        self.label(
            (326, 146, w - 390),
            "PNG, JPEG, GIF или BMP   ·   до 16 МиБ",
            14,
            500,
            MUTED,
            0,
        );
        self.label(
            (326, 341, w - 390),
            e.origin()
                .unwrap_or(if e.mode() == Mode::Auto && e.image().is_none() {
                    "Авто не выбирает картинки без подтверждения."
                } else {
                    "Из архива — просмотр без сохранения."
                }),
            14,
            500,
            if e.origin().is_some() { CYAN } else { MUTED },
            0,
        );
        let (tip, color) = if e.saving {
            ("Сохранение…", CYAN)
        } else if e.loading {
            ("Загрузка изображения…", CYAN)
        } else if p.error {
            (p.message.as_str(), 0xff92a5)
        } else if e.dirty {
            (
                if e.return_to_details() {
                    "Обложка сохранится отдельно. Отмена сведений не отменяет применённую обложку."
                } else {
                    "Предпросмотр. Нажмите «Применить», чтобы сохранить выбор."
                },
                CYAN,
            )
        } else {
            (
                "Выберите изображение или измените режим показа обложки.",
                MUTED,
            )
        };
        self.label((36, h - 102, w - 72), tip, 15, 600, color, 0);
        for (action, x, y, width, title) in self.layout.cover_controls() {
            let enabled = art::accessibility::base_enabled(p, action);
            let primary = action == Apply && enabled;
            if e.focus == action && enabled {
                self.round(x - 2, y - 22, width + 4, 44, 13, PURPLE);
            }
            self.cta(x, y - 20, width, 40, primary);
            self.label(
                (x, y, width),
                title,
                15,
                600,
                if primary {
                    BG
                } else if enabled {
                    WHITE
                } else {
                    0x838aa9
                },
                1,
            );
        }
    }
}

// A fresh thumbnail invalidates only its reserved column. Mixed damage,
// a resized buffer or a different screen always goes through normal paint.
pub(crate) fn paint_tiles(target: H, l: &Layout, app: &App, r: Rect) -> bool {
    let Some(p) = app.music.as_ref() else {
        return false;
    };
    if target == 0 || p.art.editor.is_some() || !art::list(p) {
        return false;
    }
    let n = l.music_count();
    let start = p.view.current / n * n;
    let count = p.view.rows().len().saturating_sub(start).min(n);
    let first = l.cover_region(0);
    if count == 0
        || r.l != first.l
        || r.r != first.r
        || r.t < first.t
        || r.b > l.cover_region(count - 1).b
    {
        return false;
    }
    let mut cache = app.cache.0.borrow_mut();
    let Some(s) = cache.as_mut().filter(|s| {
        s.size == (l.width, l.height) && s.palette == pianino_neon::appearance::system::current()
    }) else {
        return false;
    };
    let mut c = Canvas {
        dc: s.bitmap.context(),
        layout: l,
        bitmap: &mut s.bitmap,
        letters: &mut s.letters,
        palette: pianino_neon::appearance::system::current(),
    };
    for offset in 0..count {
        let tile = l.cover_region(offset);
        if tile.b <= r.t || tile.t >= r.b {
            continue;
        }
        let i = start + offset;
        let Some(song) = p.view.song(&p.lib, i) else {
            return false;
        };
        c.cover_tile(
            p,
            song.id,
            i,
            l.music_top() + 40 * offset as i32,
            p.view.marked().contains(&song.id),
        );
    }
    // SAFETY: both DCs are live. BeginPaint clips disjoint tile regions.
    unsafe {
        BitBlt(
            target,
            r.l,
            r.t,
            r.r - r.l,
            r.b - r.t,
            c.dc,
            r.l,
            r.t,
            0x00cc0020,
        ) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn premultiplied_edges_respect_the_background() {
        assert_eq!(blend([0; 4], 0.25, 0.25, 0x123456), 0x123456);
        assert_eq!(blend([0xff123456; 4], 0.75, 0.75, 0), 0x123456);
        assert_eq!(
            blend([0xffff0000, 0, 0xffff0000, 0], 0.5, 0., 0x0000ff),
            0x800080
        );
    }
}
