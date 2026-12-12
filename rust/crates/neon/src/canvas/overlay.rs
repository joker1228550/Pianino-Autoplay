//! Cached HUD backdrop, identical keyboard range and time source to the owner.
use super::*;
use crate::hud::premultiply;
use std::cell::RefCell;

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
    let keys = Keyboard::new(app.chart.low, app.chart.high, 24, 720);
    let changed = bg.size != (width, height);
    if changed {
        *bg = Backdrop::default();
        bg.size = (width, height);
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
        c.round(1, 1, 765, 253, 21, 0x466582);
        c.round(2, 2, 763, 251, 20, 0x101a30);
        c.round(24, 59, 720, 117, 6, 0x0a1224);
        for pitch in keys.first..=keys.last {
            if pitch % 12 == 0 {
                c.bar(keys.key(pitch).x, 60, 1, 115, 0x20334d);
            }
        }
        c.bar(24, 177, 720, 2, 0x447698);
        c.keyboard(keys, &[0; 128], 183, 232);
        c.round(24, 242, 720, 3, 2, 0x2b3b55);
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
        self.round(24, 16, 34, 32, 9, mix(SURFACE, ink, 18, 100));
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
            let key = t.cue(&app.chart).unwrap_or("—");
            let line = format!(
                "{}   ·   {} / {}",
                s.level().label(),
                s.score().results.hits(),
                s.total()
            );
            self.label((71, 32, 145), &line, 15, 700, ink, 0);
            self.round(222, 18, 30, 28, 7, 0x376474);
            self.round(223, 19, 28, 25, 6, 0x153347);
            self.label((222, 31, 30), key, 16, 700, WHITE, 1);
        } else {
            self.label((72, 32, 185), status, 17, 700, ink, 0);
        }
        self.bar(267, 23, 1, 18, 0x3a4d66);
        self.label(
            (286, 32, 160),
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
        self.label((450, 32, 294), &commands, 14, 600, MUTED, 2);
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
        for n in app.chart.visible(current, origin + range) {
            let key = keys.key(n.pitch);
            let live = n.start <= current && matches!(app.state, Phase::Playing | Phase::Paused);
            let color = [CYAN, PURPLE, 0x84addf, 0xf9ba85][usize::from(n.voice % 4)];
            let breadth = (key.width - 3).max(3);
            let x = key.x + (key.width - breadth) / 2;
            let a = y(n.end);
            let b = if live { 176 } else { y(n.start) - 1 };
            let len = (b - a).max(3).min(176 - a);
            let shade = if live {
                color
            } else {
                mix(0x111d34, color, 60 + i32::from(n.velocity) / 5, 100)
            };
            self.round(
                x - 1,
                a - 1,
                breadth + 2,
                len + 2,
                4,
                mix(0x0a1224, shade, 27, 100),
            );
            self.round(x, a, breadth, len, 3, shade);
            if app.practice.is_some() && n.voice == 0 {
                self.bar(x, a, breadth.min(2), len, WHITE);
            }
            if live && (app.practice.is_none() || n.voice != 0) {
                lit[usize::from(n.pitch)] = color;
                self.bar(x, 174, breadth, 3, WHITE);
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
                    self.circle(k.x + k.width / 2, 222, 2, 0x162f45);
                } else if black && (color != 0 || lit[i - 1] != 0 || lit[i + 1] != 0) {
                    self.round(k.x - 1, 182, k.width + 2, 31, 4, 0x090f1b);
                    self.round(
                        k.x,
                        183,
                        k.width,
                        26,
                        3,
                        if color == 0 { 0x23314b } else { color },
                    );
                    if color != 0 {
                        self.circle(k.x + k.width / 2, 202, 2, 0x162f45);
                    }
                }
            }
        }
        if app.countdown != 0 {
            self.round(337, 73, 94, 88, 20, 0x38556d);
            self.round(338, 74, 92, 86, 19, 0x13223b);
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
