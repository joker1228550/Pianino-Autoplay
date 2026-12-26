//! Small live controls use the same Neon palette, glyph cache and DIB
//! renderer as the main window. Geometry is shared with mouse hit testing.
use super::*;
use pianino_neon::acapella::{
    chord_hint::{ChordHint, CueState},
    commands::{CommandState, ControlPhase, UiCommand},
};

const WIDTH: i32 = 376;
const HEIGHT: i32 = 66;
const PRIMARY: [i32; 4] = [12, 28, 246, 28];
const STOP: [i32; 4] = [270, 28, 94, 28];
const SEEK_BACKWARD: [i32; 4] = [12, 66, 170, 24];
const SEEK_FORWARD: [i32; 4] = [194, 66, 170, 24];
const SEEK_HEIGHT: i32 = 32;
const COLUMNS: usize = 6;
const KEY_TOP: i32 = 108;
const KEY_ROW: i32 = 23;
const KEY_WIDTH: i32 = 55;
const KEY_HEIGHT: i32 = 20;

fn key_rect(index: usize, shift: i32) -> [i32; 4] {
    [
        12 + (index % COLUMNS) as i32 * (KEY_WIDTH + 4),
        KEY_TOP + shift + (index / COLUMNS) as i32 * KEY_ROW,
        KEY_WIDTH,
        KEY_HEIGHT,
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Primary,
    Stop,
    SeekBackward,
    SeekForward,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub width: i32,
    pub height: i32,
    logical_height: i32,
    key_count: Option<usize>,
    seek_row: bool,
    allow_seek: bool,
    scale: f32,
}

impl Geometry {
    pub fn new(
        dpi: u32,
        available: [i32; 2],
        phase: ControlPhase,
        chord: Option<&ChordHint>,
    ) -> Option<Self> {
        Self::with_seek(dpi, available, phase, chord, true)
    }

    /// Scored game attempts retain one immutable clock and cannot seek.
    /// Keep the paused Resume/Stop controls without invisible seek targets.
    pub fn without_seeking(
        dpi: u32,
        available: [i32; 2],
        phase: ControlPhase,
        chord: Option<&ChordHint>,
    ) -> Option<Self> {
        Self::with_seek(dpi, available, phase, chord, false)
    }

    fn with_seek(
        dpi: u32,
        available: [i32; 2],
        phase: ControlPhase,
        chord: Option<&ChordHint>,
        allow_seek: bool,
    ) -> Option<Self> {
        let key_count = chord.map(|hint| hint.keys().len());
        let seek_row = allow_seek && matches!(phase, ControlPhase::Paused | ControlPhase::Seeking);
        let logical_height = match key_count {
            None => HEIGHT,
            Some(0) => 116,
            Some(count) => KEY_TOP + count.div_ceil(COLUMNS) as i32 * KEY_ROW + 28,
        } + if seek_row { SEEK_HEIGHT } else { 0 };
        // Keep all required keys at a readable scale. The caller rejects
        // a foreground viewport which cannot fit the complete guide and
        // Stop; there is no silent clipping, paging or invisible key.
        if available[0] < WIDTH || available[1] < logical_height {
            return None;
        }
        let scale = (dpi.clamp(96, 384) as f32 / 96.0)
            .min(available[0] as f32 / WIDTH as f32)
            .min(available[1] as f32 / logical_height as f32);
        Some(Self {
            width: (WIDTH as f32 * scale).round() as i32,
            height: (logical_height as f32 * scale).round() as i32,
            logical_height,
            key_count,
            seek_row,
            allow_seek,
            scale,
        })
    }

    fn pixels(self, [x, y, w, h]: [i32; 4]) -> [i32; 4] {
        let p = |v: i32| (v as f32 * self.scale).round() as i32;
        [p(x), p(y), p(x + w), p(y + h)]
    }

    pub fn hit(self, x: i32, y: i32) -> Option<Hit> {
        [
            (PRIMARY, Hit::Primary, true),
            (STOP, Hit::Stop, true),
            (SEEK_BACKWARD, Hit::SeekBackward, self.seek_row),
            (SEEK_FORWARD, Hit::SeekForward, self.seek_row),
        ]
        .into_iter()
        .find_map(|(rect, hit, visible)| {
            let [l, t, r, b] = self.pixels(rect);
            (visible && (l..r).contains(&x) && (t..b).contains(&y)).then_some(hit)
        })
    }

    fn layout(self) -> Layout {
        Layout {
            width: self.width,
            height: self.height,
            w: WIDTH,
            h: self.logical_height,
            scale: self.scale,
            ..Layout::new(self.width, self.height, 96)
        }
    }

    #[cfg(test)]
    pub(crate) fn key_pixels(self, index: usize) -> Option<[i32; 4]> {
        (index < self.key_count?).then(|| self.pixels(key_rect(index, self.chord_shift())))
    }

    fn chord_shift(self) -> i32 {
        if self.seek_row { SEEK_HEIGHT } else { 0 }
    }
}

pub fn primary(phase: ControlPhase) -> Option<(UiCommand, &'static str)> {
    match phase {
        ControlPhase::AwaitingStart => Some((UiCommand::Start, "Старт")),
        ControlPhase::ManualReady => Some((UiCommand::ConfirmReady, "Сел за пианино")),
        ControlPhase::Playing => Some((UiCommand::Pause, "Пауза")),
        ControlPhase::Paused => Some((UiCommand::Resume, "Продолжить")),
        ControlPhase::Unavailable | ControlPhase::Seeking => None,
    }
}

pub fn command(hit: Hit, phase: ControlPhase) -> Option<UiCommand> {
    match hit {
        Hit::Primary => primary(phase).map(|(command, _)| command),
        Hit::SeekBackward => Some(UiCommand::SeekBackward),
        Hit::SeekForward => Some(UiCommand::SeekForward),
        Hit::Stop => None,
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
        chord: Option<&ChordHint>,
    ) -> bool {
        if geometry.key_count != chord.map(|hint| hint.keys().len()) {
            return false;
        }
        if geometry.seek_row
            != (geometry.allow_seek
                && matches!(state.phase, ControlPhase::Paused | ControlPhase::Seeking))
        {
            return false;
        }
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
            palette: pianino_neon::appearance::system::current(),
        };
        c.bar(0, 0, WIDTH, geometry.logical_height, BG);
        c.bar(0, 0, WIDTH, 1, BORDER);
        c.label((12, 14, WIDTH - 24), status, 12, 600, MUTED, 0);
        let action = primary(state.phase);
        let enabled = !stopping && action.is_some_and(|(command, _)| state.enabled(command));
        let label = if stopping {
            "Остановка…"
        } else if state.phase == ControlPhase::Seeking {
            "Перемотка…"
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
        if geometry.seek_row {
            for (rect, label, command) in [
                (SEEK_BACKWARD, "−5 с", UiCommand::SeekBackward),
                (SEEK_FORWARD, "+5 с", UiCommand::SeekForward),
            ] {
                let [x, y, w, h] = rect;
                let enabled = !stopping && state.enabled(command);
                c.round(x, y, w, h, 5, SURFACE);
                c.label(
                    (x + 4, y + h / 2, w - 8),
                    label,
                    12,
                    600,
                    if enabled { WHITE } else { MUTED },
                    1,
                );
            }
        }
        if let Some(chord) = chord {
            let shift = geometry.chord_shift();
            c.bar(12, HEIGHT + shift, WIDTH - 24, 1, BORDER);
            c.label(
                (12, 79 + shift, WIDTH - 24),
                chord.title(),
                12,
                600,
                match chord.state {
                    CueState::Waiting | CueState::Current | CueState::Completed => CYAN,
                    CueState::Paused => PURPLE,
                    CueState::Upcoming | CueState::BeforeMidi | CueState::Rest => WHITE,
                },
                0,
            );
            let progress = chord.detail(state.phase);
            c.label((12, 97 + shift, WIDTH - 24), &progress, 11, 400, MUTED, 0);
            for (index, key) in chord.keys().iter().enumerate() {
                let [x, y, w, h] = key_rect(index, shift);
                let fresh = chord.state == CueState::Waiting && !key.accepted;
                let fill = if fresh { CYAN } else { SURFACE };
                let color = if key.accepted || chord.state == CueState::Paused {
                    MUTED
                } else if fresh {
                    BG
                } else {
                    WHITE
                };
                c.round(x, y, w, h, 4, fill);
                let label = if key.shifted {
                    format!("↑ {}", char::from(key.legend))
                } else {
                    char::from(key.legend).to_string()
                };
                c.label((x + 3, y + h / 2, w - 6), &label, 12, 600, color, 1);
                // Accepted positions remain present and are marked in
                // addition to color, so partial chords keep their layout.
                if key.accepted {
                    c.bar(x + 5, y + h - 3, w - 10, 1, MUTED);
                }
            }
            if !chord.keys().is_empty() {
                c.label(
                    (12, geometry.logical_height - 14, WIDTH - 24),
                    chord.footer(),
                    10,
                    400,
                    MUTED,
                    0,
                );
            }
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
    fn scored_assist_pause_keeps_resume_and_stop_without_seek_pixels_or_hits() {
        for dpi in [96, 144, 192, 288] {
            let regular = Geometry::new(dpi, [1400, 600], ControlPhase::Paused, None).unwrap();
            let assist =
                Geometry::without_seeking(dpi, [1400, 600], ControlPhase::Paused, None).unwrap();
            assert!(assist.height < regular.height);
            assert!(!assist.seek_row);
            assert_eq!(
                primary(ControlPhase::Paused),
                Some((UiCommand::Resume, "Продолжить"))
            );
            for (rect, hit) in [(PRIMARY, Hit::Primary), (STOP, Hit::Stop)] {
                let [l, t, r, b] = assist.pixels(rect);
                assert_eq!(assist.hit((l + r) / 2, (t + b) / 2), Some(hit));
            }
            for rect in [SEEK_BACKWARD, SEEK_FORWARD] {
                let [l, t, r, b] = assist.pixels(rect);
                assert_eq!(assist.hit((l + r) / 2, (t + b) / 2), None);
            }
            assert!(regular.seek_row);
        }
    }

    #[test]
    fn live_buttons_keep_disjoint_painted_hit_regions_at_supported_dpi() {
        for dpi in [96, 120, 144, 192, 240, 288, 384] {
            for width in [376, 420, 640, 1920] {
                let g = Geometry::new(dpi, [width, 480], ControlPhase::Playing, None).unwrap();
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
        assert!(Geometry::new(96, [375, 480], ControlPhase::Playing, None).is_none());
        assert!(Geometry::new(96, [800, 65], ControlPhase::Playing, None).is_none());
    }
}
