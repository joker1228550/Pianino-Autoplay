//! Small live controls use the same Neon palette, glyph cache and DIB
//! renderer as the main window. Geometry is shared with mouse hit testing.
use super::*;
use pianino_neon::acapella::commands::{CommandState, ControlPhase, UiCommand};

const WIDTH: i32 = 376;
const HEIGHT: i32 = 66;
const PRIMARY: [i32; 4] = [12, 28, 246, 28];
const STOP: [i32; 4] = [270, 28, 94, 28];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Primary,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub width: i32,
    pub height: i32,
    scale: f32,
}

impl Geometry {
    pub fn new(dpi: u32, available: [i32; 2]) -> Option<Self> {
        // Do not shrink controls into unreadable targets. A tiny or
        // minimized game client has no visible strip; keyboard/Stop in
        // the main window remain available and never auto-start it.
        if available[0] < WIDTH || available[1] < HEIGHT {
            return None;
        }
        let scale = (dpi.clamp(96, 384) as f32 / 96.0)
            .min(available[0] as f32 / WIDTH as f32)
            .min(available[1] as f32 / HEIGHT as f32);
        Some(Self {
            width: (WIDTH as f32 * scale).round() as i32,
            height: (HEIGHT as f32 * scale).round() as i32,
            scale,
        })
    }

    fn pixels(self, [x, y, w, h]: [i32; 4]) -> [i32; 4] {
        let p = |v: i32| (v as f32 * self.scale).round() as i32;
        [p(x), p(y), p(x + w), p(y + h)]
    }

    pub fn hit(self, x: i32, y: i32) -> Option<Hit> {
        [(PRIMARY, Hit::Primary), (STOP, Hit::Stop)]
            .into_iter()
            .find_map(|(rect, hit)| {
                let [l, t, r, b] = self.pixels(rect);
                ((l..r).contains(&x) && (t..b).contains(&y)).then_some(hit)
            })
    }

    fn layout(self) -> Layout {
        Layout {
            width: self.width,
            height: self.height,
            w: WIDTH,
            h: HEIGHT,
            scale: self.scale,
        }
    }
}

pub fn primary(phase: ControlPhase) -> Option<(UiCommand, &'static str)> {
    match phase {
        ControlPhase::AwaitingStart => Some((UiCommand::Start, "Старт")),
        ControlPhase::ManualReady => Some((UiCommand::ConfirmReady, "Сел за пианино")),
        ControlPhase::Playing => Some((UiCommand::Pause, "Пауза")),
        ControlPhase::Paused => Some((UiCommand::Resume, "Продолжить")),
        ControlPhase::Unavailable => None,
    }
}

#[derive(Default)]
pub struct Painter(Option<Surface>);

impl Painter {
    pub fn paint(
        &mut self,
        target: H,
        geometry: Geometry,
        state: CommandState,
        status: &str,
        stopping: bool,
    ) -> bool {
        let size = (geometry.width, geometry.height);
        if self.0.as_ref().is_none_or(|s| s.size != size) {
            self.0 = Surface::new(size);
        }
        let Some(surface) = &mut self.0 else {
            return false;
        };
        let layout = geometry.layout();
        let mut c = Canvas {
            dc: surface.bitmap.context(),
            layout: &layout,
            bitmap: &mut surface.bitmap,
            letters: &mut surface.letters,
        };
        c.bar(0, 0, WIDTH, HEIGHT, BG);
        c.bar(0, 0, WIDTH, 1, BORDER);
        c.label((12, 14, WIDTH - 24), status, 12, 600, MUTED, 0);
        let action = primary(state.phase);
        let enabled = !stopping && action.is_some_and(|(command, _)| state.enabled(command));
        let label = if stopping {
            "Остановка…"
        } else if state.pending.is_some() {
            "Выполняется…"
        } else {
            action.map_or("Подготовка…", |(_, label)| label)
        };
        for (rect, label, enabled, accent) in [
            (PRIMARY, label, enabled, true),
            (STOP, "Стоп", !stopping, false),
        ] {
            let [x, y, w, h] = rect;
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
        // SAFETY: the DIB and caller's paint/print DC are live on the
        // creating thread. Only this strip's pixels are copied.
        unsafe {
            BitBlt(
                target,
                0,
                0,
                size.0,
                size.1,
                surface.bitmap.context(),
                0,
                0,
                0x00cc0020,
            ) != 0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_buttons_keep_disjoint_painted_hit_regions_at_supported_dpi() {
        for dpi in [96, 120, 144, 192, 240, 288, 384] {
            for width in [376, 420, 640, 1920] {
                let g = Geometry::new(dpi, [width, 480]).unwrap();
                assert!(g.width <= width && g.height <= 480);
                for (region, hit) in [(PRIMARY, Hit::Primary), (STOP, Hit::Stop)] {
                    let [l, t, r, b] = g.pixels(region);
                    assert_eq!(g.hit(l, t), Some(hit));
                    assert_eq!(g.hit(r - 1, b - 1), Some(hit));
                    assert_ne!(g.hit(r, b), Some(hit));
                }
                let [_, _, right, _] = g.pixels(PRIMARY);
                let [left, _, _, _] = g.pixels(STOP);
                assert!(right < left);
                assert_eq!(g.hit(-1, 40), None);
                assert_eq!(g.hit(g.width, g.height), None);
            }
        }
        assert!(Geometry::new(96, [375, 480]).is_none());
        assert!(Geometry::new(96, [800, 65]).is_none());
    }
}
