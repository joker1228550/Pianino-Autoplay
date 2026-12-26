//! A layered Neon piano, in the proportions of the 3.18.7 61-key window.
pub(super) mod ink;
use super::*;
use super::{cap_width, sc};
use crate::{
    hud::{HEIGHT, WIDTH, over},
    keys::Mapping,
    training::{ComboEvent, combo_progress, score_flash_remaining},
};
use ink::*;
use std::cell::RefCell;

const KEY_INK: u32 = 0x09182a;
const SKY: u32 = 0x72eaff;
const TOP: i32 = 55;
const HIT: i32 = 242;

/// Only decorative feedback uses this policy. The existing HUD note origin,
/// musical cursor, count-in and input/sound signals remain independent.
pub fn decorative_motion(app: &App) -> bool {
    app.appearance
        .applied
        .motion
        .allows(pianino_neon::appearance::system::client_area_animation())
        && !app.placement.settings().still
}

fn score_hint(event: Option<(i64, u8)>, motion: bool) -> (String, i32) {
    if let Some((extra, amount)) = event {
        let dy = if motion {
            i32::from(255 - amount) / 86
        } else {
            0
        };
        (format!("+{extra}"), 32 - dy)
    } else {
        ("СЧЁТ".to_owned(), 32)
    }
}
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
            left: 36,
            span: 792,
        }
    } else {
        // In ordinary playback include even the unmapped bass and treble.
        Keyboard::new(low.min(first), high.max(last), 36, 792)
    }
}

pub fn keyboard(app: &App) -> Keyboard {
    let assist = app.practice.is_some() || app.manual.is_some();
    let preferences = app.placement.settings();
    if !preferences.score_range() {
        return hud_keyboard(app.keyboard, assist, app.chart.low, app.chart.high);
    }
    let range = if preferences.all_keys() {
        crate::hud::Range::COMPLETE
    } else {
        crate::hud::Range::score(app.chart.low, app.chart.high)
    };
    let mut keys = Keyboard {
        first: range.first,
        last: range.last,
        left: 36,
        span: 792,
    };
    // The legacy manual range is C2–C7. Ordinary listening must also retain
    // unmapped bass/treble from the score, as the existing Studio HUD does.
    if !assist {
        keys.first = keys.first.min(app.chart.low);
        keys.last = keys.last.max(app.chart.high);
        if matches!(keys.first % 12, 1 | 3 | 6 | 8 | 10) {
            keys.first -= 1;
        }
        if matches!(keys.last % 12, 1 | 3 | 6 | 8 | 10) {
            keys.last += 1;
        }
    }
    keys
}

// A column covers four logical pixels. One bit per scanline for the entire
// note lane. The two masks are bounded independently of MIDI event density.
struct Occupancy([[u128; 2]; 198]);

impl Occupancy {
    fn cells(r: Rect) -> (std::ops::Range<usize>, [u128; 2]) {
        let x = |v: i32| (v - 36).clamp(0, 792) as usize;
        let mask = |base: i32| {
            let low_bits = |v: i32| {
                u128::MAX
                    .checked_shr(128 - (v - base).clamp(0, 128) as u32)
                    .unwrap_or(0)
            };
            low_bits(r.b) ^ low_bits(r.t)
        };
        (x(r.l) / 4..x(r.r).div_ceil(4), [mask(TOP), mask(TOP + 128)])
    }
    fn mark(&mut self, r: Rect) {
        let (cols, [a, b]) = Self::cells(r);
        for v in &mut self.0[cols] {
            v[0] |= a;
            v[1] |= b;
        }
    }
    fn intersects(&self, r: Rect) -> bool {
        let (cols, [a, b]) = Self::cells(r);
        self.0[cols].iter().any(|v| v[0] & a != 0 || v[1] & b != 0)
    }
}
impl Default for Occupancy {
    fn default() -> Self {
        Self([[0; 2]; 198])
    }
}

// Prefer the attack end of a sustained note. A short note keeps its exact
// duration and receives a legend in open space alongside its vertical lane.
fn note_legend(note: Rect, notes: &Occupancy, labels: &mut Occupancy) -> Option<(Rect, u32)> {
    let cx = ((note.l + note.r) / 2).clamp(43, 821);
    let tag = |top| Rect {
        l: cx - 7,
        r: cx + 7,
        t: top,
        b: top + 16,
    };
    if note.b - note.t >= 20 && note.r - note.l >= 11 {
        let inner = Rect {
            l: note.l + 1,
            r: note.r,
            ..tag(note.b - 18)
        };
        if !labels.intersects(inner) {
            labels.mark(inner);
            return Some((inner, KEY_INK));
        }
    }
    for r in [tag(note.t - 18), tag(note.b + 2)] {
        if r.t > TOP && r.b <= HIT - 2 && !notes.intersects(r) && !labels.intersects(r) {
            labels.mark(r);
            return Some((r, WHITE_INK));
        }
    }
    None
}

#[derive(Default)]
pub struct Storage(RefCell<Backdrop>);

#[derive(Default)]
struct Backdrop {
    pixels: Vec<u32>,
    size: (i32, i32),
    keyboard: Option<(Mapping, u8, u8)>,
    letters: Letters,
}

pub fn paint(_dc: H, buf: &mut [u32], bounds: [i32; 4], app: &App) {
    let [_, _, width, height] = bounds;
    let keys = keyboard(app);
    let signature = Some((app.keyboard, keys.first, keys.last));
    let mut bg = app.overlay.0.borrow_mut();
    if bg.size != (width, height) || bg.keyboard != signature {
        *bg = Backdrop {
            size: (width, height),
            keyboard: signature,
            ..Default::default()
        };
    }
    let Backdrop {
        pixels, letters, ..
    } = &mut *bg;
    let mut c = HudFace {
        pixels: buf,
        width,
        height,
        scale: width as f32 / WIDTH as f32,
        scale_y: if app.placement.settings().independent_size() {
            height as f32 / HEIGHT as f32
        } else {
            width as f32 / WIDTH as f32
        },
        letters,
        palette: Palette::Neon,
        text_role: Role::Text,
    };
    if pixels.is_empty() {
        c.backdrop(keys, app.keyboard);
        pixels.extend_from_slice(c.pixels);
    } else {
        c.pixels.copy_from_slice(pixels);
    }
    c.header(app);
    c.notes(app, keys);
    if let Some(v) = &app.manual {
        let g = &v.guide;
        let n = g.chord().count() as i32;
        let rows = (n + 23) / 24;
        for row in 0..rows {
            let cols = (n - 24 * row).min(24);
            let x0 = (864 - cols * 31) / 2;
            let y = 57 + row * 28;
            c.shape(
                [(x0 - 3) as f32, (y - 2) as f32, (cols * 31 + 6) as f32, 28.],
                6.,
                flat(KEY_INK),
            );
            for (i, (p, ok)) in g.chord().skip(row as usize * 24).take(24).enumerate() {
                let x = x0 + i as i32 * 31 + 2;
                c.shape(
                    [x as f32, y as f32, 27., 24.],
                    5.,
                    flat(if ok { AQUA } else { WHITE_INK }),
                );
                c.text(
                    (x, y + 12, 27),
                    app.keyboard.label(p).unwrap_or(""),
                    16,
                    700,
                    KEY_INK,
                    1,
                );
            }
        }
    }
}

fn blend(a: u32, b: u32, t: f32) -> u32 {
    mix(a, b, (t.clamp(0., 1.) * 1024.) as i32, 1024)
}
impl HudFace<'_> {
    fn backdrop(&mut self, keys: Keyboard, mapping: Mapping) {
        // One cached pass. Straight edges and rounded corners share the
        // same alpha ramp, including the boundary of the translucent panel.
        let s = self.scale.min(self.scale_y);
        let half = WIDTH as f32 / 2.;
        let mid = HEIGHT as f32 / 2.;
        for (y, line) in self
            .pixels
            .chunks_exact_mut(self.width as usize)
            .enumerate()
        {
            let v = (y as f32 + 0.5) / self.scale_y;
            let dy = (v - mid).abs() - mid + 23.;
            let bottom = v >= 340.;
            let a = if bottom { 244 } else { 226 };
            let header = (1. - v / 112.).clamp(0., 1.).powi(2);
            let floor = ((v - 202.) / 40.).clamp(0., 1.).powi(2);
            for (x, p) in line.iter_mut().enumerate() {
                let u = (x as f32 + 0.5) / self.scale;
                let dx = (u - half).abs() - half + 23.;
                let d = 23.
                    - if dx > 0. && dy > 0. {
                        (dx * dx + dy * dy).sqrt()
                    } else {
                        dx.max(dy)
                    };
                let t = u / WIDTH as f32;
                let rim = blend(0x44e4e5, 0xa07aeb, t);
                let main = if bottom {
                    blend(0x071322, 0x0c0b20, t)
                } else if v >= 244. {
                    0x0a1121
                } else {
                    let lane = blend(0x151f34, 0x191931, t);
                    let field = blend(lane, blend(0x114854, 0x252342, t), header);
                    blend(field, 0x103544, 0.47 * floor)
                };
                let rgba = blend(
                    main,
                    rim,
                    0.67 * (1.55 - d).clamp(0., 1.) + 0.22 * (1. - d / 4.).max(0.).powi(2),
                );
                *p = over(
                    0,
                    rgba,
                    ((0.5 + d * s).clamp(0., 1.) * a as f32 + 0.5) as u32,
                );
            }
        }
        for pitch in keys.first..=keys.last {
            let key = keys.key(pitch);
            if !key.black {
                let focus = pitch % 12 == 0;
                self.shape(
                    [key.x as f32, 55., 1., 186.],
                    0.,
                    wash(0xb5d7f5, if focus { 72 } else { 35 }),
                );
                if focus {
                    self.shape(
                        [key.x as f32 + 1., 55., (key.width + 1) as f32, 186.],
                        0.,
                        wash(0x83bdff, 10),
                    );
                }
            }
        }
        self.shape([828., 55., 1., 186.], 0., wash(0xb5d7f5, 52));
        self.shape([24., 49., 816., 2.], 1., wash(0xa6c0ff, 56));
        self.shape([2., 340., 860., 1.], 0., wash(0x7d9cd4, 112));
        for black in [false, true] {
            for pitch in keys.first..=keys.last {
                if keys.key(pitch).black == black {
                    self.piano_key(keys, mapping, pitch, 0);
                }
            }
        }
        self.glow([24., 241., 816., 3.], 1.5, wash(SKY, 132), 7.);
        // A continuous, subpixel gradient across the strike line.
        let (left, right) = ((24. * s) as i32, (840. * s) as i32);
        for y in (241. * s) as i32..(244. * s).round() as i32 {
            for x in left..right {
                let i = (y * self.width + x) as usize;
                let rgb = blend(
                    0x67f5ed,
                    0x899aff,
                    (x - left) as f32 / (right - left) as f32,
                );
                self.pixels[i] = over(self.pixels[i], rgb, 243);
            }
        }
    }

    fn piano_key(&mut self, keys: Keyboard, mapping: Mapping, pitch: u8, lit: u32) {
        let k = keys.key(pitch);
        let x = k.x as f32;
        let cx = k.x + k.width / 2;
        let w = k.width as f32;
        let pressed = lit != 0;
        if k.black {
            let w = w + 0.5;
            self.glow([x - 0.5, 246., w + 1., 45.], 4., wash(0x010716, 170), 3.);
            let rim = if pressed {
                blend(lit, WHITE_INK, 0.5)
            } else {
                0x7598ab
            };
            self.shape([x - 0.5, 245., w + 1., 44.], 4., flat(rim));
            let face = if lit == CORAL {
                fade(0xa72247, 0xdb2c4b)
            } else if pressed {
                fade(blend(lit, 0x530d23, 0.31), lit)
            } else {
                fade(0x23334a, 0x050e1d)
            };
            self.shape([x, 245.6, w, 42.4], 3.7, face);
            self.shape([x + 2., 286., w - 4., 0.8], 0.4, wash(WHITE_INK, 54));
            if mapping == Mapping::Virtual && mapping.label(pitch).is_some() {
                // Separate shift marker. The actual symbol remains literal.
                let color = if pressed { WHITE_INK } else { 0xabc6df };
                let mid = cx as f32 + 0.5;
                self.shape([mid - 0.6, 253., 1.2, 8.5], 0.5, flat(color));
                for k in 0..8 {
                    let t = k as f32 * 0.5;
                    for sign in [-1., 1.] {
                        self.shape(
                            [mid + sign * t - 0.6, 252. + t, 1.2, 1.4],
                            0.6,
                            wash(color, 225),
                        );
                    }
                }
            }
        } else {
            let rim = if pressed {
                blend(lit, WHITE_INK, 0.48)
            } else {
                0xa5d6ec
            };
            self.shape([x, 245., w + 1.4, 86.], 5., flat(rim));
            let face = if lit == CORAL {
                fade(0xa72247, 0xdb2c4b)
            } else if pressed {
                fade(blend(lit, 0x351128, 0.42), lit)
            } else {
                fade(0x49647f, 0xb6d0e4)
            };
            self.shape([x + 0.7, 245.7, w, 84.3], 4.3, face);
            self.shape([x + 2.5, 327., w - 3.6, 1.1], 0.6, wash(WHITE_INK, 100));
        }
        if let Some(symbol) = mapping.label(pitch) {
            let light = (k.black && !pressed) || lit == CORAL;
            let ink = if light { WHITE_INK } else { KEY_INK };
            let pos = if k.black && mapping == Mapping::Virtual {
                274
            } else if k.black {
                267
            } else {
                304
            };
            let size = if k.black { 14 } else { 16 };
            self.text(
                (k.x, pos, k.width + 1),
                symbol,
                size,
                if light { 700 } else { 600 },
                ink,
                1,
            );
        } else if pressed {
            self.shape(
                [cx as f32 - 1.5, if k.black { 266. } else { 304. }, 3., 3.],
                1.5,
                flat(WHITE_INK),
            );
        }
    }
    fn button(&mut self, x: i32, key: &str, action: &str, width: i32) {
        let n = cap_width(key, 122);
        self.shape([x as f32, 350., n as f32, 28.], 6., wash(0x4bcedb, 182));
        self.shape(
            [x as f32 + 1., 351., (n - 2) as f32, 26.],
            5.,
            fade(0x172836, 0x0b182d),
        );
        self.text((x, 364, n), key, 14, 700, WHITE_INK, 1);
        self.text((x + n + 8, 364, width), action, 15, 600, WHITE_INK, 0);
    }
    fn header(&mut self, app: &App) {
        if app.placement.editing() {
            let opt = app.placement.settings();
            self.text((25, 25, 325), "Настройка оверлея", 19, 700, WHITE_INK, 0);
            let motion = if opt.still { "выкл." } else { "вкл." };
            self.text(
                (348, 25, 490),
                &format!(
                    "Непрозрачность  {}%      {}   Движение  {motion}",
                    (100 * u16::from(opt.opacity()) + 127) / 255,
                    app.keys.label(sc::HUD, 0x52)
                ),
                15,
                600,
                AQUA,
                2,
            );
            self.text(
                (24, 364, 475),
                "Стрелки   Сдвиг      ±   Масштаб      PgUp / PgDn   Фон",
                14,
                600,
                WHITE_INK,
                0,
            );
            self.text(
                (495, 364, 345),
                "Enter   Применить         Esc   Отмена",
                14,
                700,
                SKY,
                2,
            );
            return;
        }
        self.text((24, 25, 131), "PIANINO", 20, 500, WHITE_INK, 0);
        self.shape([158., 16., 1.5, 18.], 0.75, fade(0x719ef0, 0xbb80fd));
        let paused = matches!(app.state, Phase::Paused | Phase::CountPaused);
        let status = match app.state {
            Phase::CountIn => "Вступление",
            Phase::CountPaused | Phase::Paused => "Пауза",
            Phase::Playing => "Воспроизведение",
            Phase::Opening => "Подключение",
            Phase::Stopping => "Остановка",
            Phase::Error => "Ошибка вывода",
            Phase::Finished => "Завершено",
            Phase::Ready => "Готово",
            Phase::Stopped => "Остановлено",
        };
        if let Some(v) = &app.manual {
            let g = &v.guide;
            let (at, total) = g.progress();
            let (hits, notes, _) = g.counts();
            let detail = if g.done() {
                "Все шаги пройдены".into()
            } else if paused {
                format!("Пауза   ·   Шаг {}", at + 1)
            } else if app.countdown != 0 {
                format!("До старта   {}", app.countdown)
            } else {
                format!("Шаг {} из {total}", at + 1)
            };
            self.text((178, 25, 287), &detail, 16, 700, AQUA, 0);
            self.text(
                (466, 25, 244),
                &format!("Ноты  {hits} / {notes}"),
                15,
                700,
                WHITE_INK,
                2,
            );
        } else if let Some(t) = &app.practice {
            let session = &t.session;
            let score = session.score();
            let detail = if app.state == Phase::Playing {
                session.level().label()
            } else {
                status
            };
            self.text(
                (177, 25, 143),
                &format!("Assist · {detail}"),
                15,
                700,
                AQUA,
                0,
            );
            self.text(
                (324, 25, 69),
                &format!("{} / {}", score.results.hits(), session.total()),
                15,
                600,
                WHITE_INK,
                1,
            );
            let motion = decorative_motion(app);
            let score_flash = t.score_event.and_then(|(at, points)| {
                let remaining = score_flash_remaining(app.frame.saturating_sub(at));
                (app.state == Phase::Playing && remaining != 0).then_some((points, remaining))
            });
            self.shape([396., 7., 100., 33.], 7., flat(0x182541));
            if let Some((_, amount)) = score_flash.filter(|_| motion) {
                self.glow(
                    [396., 8., 100., 32.],
                    7.,
                    wash(SKY, u32::from(amount) / 4),
                    3.,
                );
            }
            self.text(
                (399, 18, 94),
                &format!("{} очк.", score.points),
                16,
                700,
                WHITE_INK,
                1,
            );
            let (hint, y) = score_hint(score_flash, motion);
            self.text((399, y, 94), &hint, 10, 700, SKY, 1);
            let event = t.combo_event.and_then(|(at, event)| {
                let remaining = event.remaining(app.frame.saturating_sub(at));
                (app.state == Phase::Playing && remaining != 0).then_some((event, remaining))
            });
            let (fill, foreground) = match event {
                Some((ComboEvent::Milestone, _)) => (0x655023, 0xffe59a),
                Some((ComboEvent::Reset, _)) => (0x4a253c, 0xffbac4),
                None => (0x103744, 0xa2f7ff),
            };
            if let Some((_, amount)) = event.filter(|_| motion) {
                self.glow(
                    [501., 8., 132., 32.],
                    8.,
                    wash(foreground, u32::from(amount) / 4),
                    4.,
                );
            }
            self.shape([501., 7., 132., 33.], 8., flat(fill));
            let combo = if matches!(event, Some((ComboEvent::Reset, _))) {
                "Серия сброшена".to_owned()
            } else {
                format!(
                    "Комбо {} · ×{}",
                    score.combo,
                    pianino_assist::multiplier(score.combo)
                )
            };
            self.text((505, 21, 124), &combo, 14, 700, foreground, 1);
            let (done, goal) = combo_progress(score.combo);
            for segment in 0_u64..10 {
                let x = 511. + segment as f32 * 11.5;
                let fill = (10 * done).saturating_sub(segment * goal).min(goal);
                self.shape([x, 34., 8., 2.], 1., flat(0x33445b));
                if fill > 0 {
                    self.shape(
                        [x, 34., 8. * fill as f32 / goal as f32, 2.],
                        1.,
                        flat(foreground),
                    );
                }
            }
            let next = t.cue(&app.chart, app.keyboard).unwrap_or("—");
            self.text((637, 25, 41), "Далее", 13, 600, DIM, 2);
            self.glow([683., 11., 34., 28.], 8., wash(AQUA, 56), 5.);
            self.shape([683., 11., 34., 28.], 8., fade(0x94fff6, 0x48cbe7));
            self.text((683, 25, 34), next, 17, 700, KEY_INK, 1);
        } else {
            self.text((179, 25, 388), status, 16, 600, WHITE_INK, 0);
        }
        self.text(
            (726, 25, 114),
            &format!("{} / {}", mmss(app.frame), mmss(app.duration)),
            14,
            600,
            WHITE_INK,
            2,
        );
        let progress = 816. * app.frame.min(app.duration) as f32 / app.duration.max(1) as f32;
        if progress > 0. {
            self.glow([24., 49., progress, 2.], 1., wash(AQUA, 140), 5.);
            self.shape([24., 49., progress, 2.], 1., flat(AQUA));
        }
        let mut x = 26;
        let mut hint = |c: &mut Self, i: usize, action: &str, width: i32| {
            let key = sc::name(app.keys.0[i]);
            if key.is_empty() {
                return;
            }
            let span = cap_width(&key, 122);
            if x + width + span + 16 <= 445 {
                c.button(x, &key, action, width);
                x += width + span + 16;
            }
        };
        if paused || matches!(app.state, Phase::Playing | Phase::CountIn) {
            hint(
                self,
                1,
                if paused {
                    "Продолжить"
                } else {
                    "Пауза"
                },
                if paused { 106 } else { 60 },
            );
        }
        if app.state.busy() {
            hint(self, 2, "Стоп", 46)
        } else {
            hint(self, 0, "Начать", 75)
        }
        if app.keyboard == Mapping::Virtual {
            self.text((x.max(306), 364, 151), "Shift   Чёрные", 14, 600, DIM, 1);
        }
        let hud = app.keys.label(sc::STUDIO, 0x48);
        if !hud.is_empty() && x <= 306 {
            self.text((466, 364, 171), &format!("{hud}   HUD"), 14, 600, DIM, 1);
        }
        if app.practice.is_some() || app.manual.is_some() {
            self.glow([657., 358., 12., 12.], 6., wash(CORAL, 140), 7.);
            self.shape([657., 358., 12., 12.], 6., flat(CORAL));
            self.text((678, 364, 165), "Нажатые клавиши", 15, 600, WHITE_INK, 0);
        } else {
            self.text((650, 364, 187), "Все партии", 15, 600, SKY, 2);
        }
    }
    fn notes(&mut self, app: &App, keys: Keyboard) {
        let current = app.frame;
        let range = app.placement.settings().lookahead();
        let origin = if app.placement.settings().still {
            current / range * range
        } else {
            current
        };
        let y = |t: u64| {
            HIT as f32
                - (t.saturating_sub(origin).min(range) as f32 * (HIT - TOP - 2) as f32
                    / range as f32)
        };
        let assist = app.practice.is_some() || app.manual.is_some();
        let bars = || {
            app.chart
                .hud_notes(current, origin + range, assist)
                .filter(|n| (keys.first..=keys.last).contains(&n.pitch))
                .map(|n| {
                    let k = keys.key(n.pitch);
                    let live =
                        n.start <= current && matches!(app.state, Phase::Playing | Phase::Paused);
                    let w = (k.width - 3).max(3);
                    let x = k.x + (k.width - w) / 2;
                    let top = y(n.end).min(HIT as f32 - 3.);
                    let bottom = if live {
                        HIT as f32
                    } else {
                        (y(n.start) - 1.).max(top + 3.).min(HIT as f32)
                    };
                    let r = Rect {
                        l: x,
                        t: top.floor() as i32,
                        r: x + w,
                        b: bottom.ceil() as i32,
                    };
                    (n, live, r, [x as f32, top, w as f32, bottom - top])
                })
        };
        let mut lit = [0; 128];
        if let Some(held) = app
            .practice
            .as_ref()
            .map(|t| &t.held)
            .or_else(|| app.manual.as_ref().map(|m| m.guide.held()))
        {
            for pitch in 36..=96 {
                if held.contains(pitch) {
                    lit[usize::from(pitch)] = CORAL;
                }
            }
        }
        let mut occupied = Occupancy::default();
        for (n, live, r, box_) in bars() {
            occupied.mark(r);
            let idx = usize::from(n.pitch);
            let color = [AQUA, 0xb18aff, 0x72b8ff, 0xf9ba85][usize::from(n.voice % 4)];
            if live && !assist {
                lit[idx] = color;
            }
            let face = if live && assist && lit[idx] != 0 {
                CORAL
            } else {
                color
            };
            let rad = (box_[2].min(box_[3]) * 0.48).max(1.);
            let opacity = if live {
                148
            } else {
                60 + u32::from(n.velocity) / 3
            };
            self.glow(box_, rad, wash(face, opacity), 7.);
            self.shape(
                box_,
                rad,
                fade(blend(face, WHITE_INK, 0.18), blend(face, 0x255bb8, 0.26)),
            );
        }
        let mut labels = Occupancy::default();
        if app.countdown != 0 {
            labels.mark(Rect {
                l: 378,
                r: 486,
                t: 102,
                b: 195,
            });
        }
        let mut last = [u64::MAX; 128];
        for (n, _, rect, _) in bars() {
            let i = usize::from(n.pitch);
            if last[i] == n.start {
                continue;
            }
            last[i] = n.start;
            if let Some(symbol) = app.keyboard.label(n.pitch)
                && let Some((r, ink)) = note_legend(rect, &occupied, &mut labels)
            {
                self.text((r.l, (r.t + r.b) / 2, r.r - r.l), symbol, 14, 700, ink, 1);
            }
        }
        for black in [false, true] {
            for pitch in keys.first..=keys.last {
                let k = keys.key(pitch);
                let i = usize::from(pitch);
                if k.black != black {
                    continue;
                }
                if lit[i] != 0 {
                    let x = (k.x + k.width / 2) as f32;
                    self.glow([x - 7., 238., 14., 7.], 3.5, wash(lit[i], 210), 12.);
                    self.shape([x - 7., 241., 14., 2.5], 1., flat(WHITE_INK));
                }
                if lit[i] != 0 || black && (lit[i - 1] != 0 || lit[i + 1] != 0) {
                    self.piano_key(keys, app.keyboard, pitch, lit[i]);
                }
            }
        }
        if app.countdown != 0 && app.manual.is_none() {
            self.shape([380., 104., 104., 89.], 18., flat(AQUA));
            self.shape([381., 105., 102., 87.], 17., fade(0x18354e, 0x0a1426));
            self.text(
                (381, 134, 102),
                &app.countdown.to_string(),
                36,
                700,
                WHITE_INK,
                1,
            );
            self.text((381, 172, 102), "До старта", 14, 600, AQUA, 1);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_score_feedback_preserves_points_and_event_lifetime_without_vertical_motion() {
        use pianino_neon::appearance::MotionPreference;
        let end = u64::from(pianino_preview::RATE) * 280 / 1000;
        let mut moved = false;
        for elapsed in [0, end / 3, end * 2 / 3, end - 1, end, end + 1] {
            let amount = score_flash_remaining(elapsed);
            let event = (amount != 0).then_some((125, amount));
            let animated = score_hint(event, true);
            moved |= animated.1 != 32;
            for observation in [None, Some(false), Some(true)] {
                for preference in MotionPreference::ALL {
                    let allowed = preference.allows(observation);
                    let shown = score_hint(event, allowed);
                    assert_eq!(shown.0, animated.0, "same actual points/event boundary");
                    assert_eq!(shown.0 == "СЧЁТ", amount == 0);
                    if !allowed {
                        assert_eq!(shown.1, 32, "reduction keeps text stationary");
                    }
                }
            }
        }
        assert!(moved, "ordinary motion still exercises the original offset");
    }

    #[test]
    fn assist_fits_every_mapped_key_even_for_an_extreme_accompaniment() {
        for (mapping, first, last) in [(Mapping::Virtual, 36, 96), (Mapping::Studio, 48, 84)] {
            let k = hud_keyboard(mapping, true, 0, 127);
            assert_eq!((k.first, k.last), (first, last));
            for pitch in k.first..=k.last {
                let key = k.key(pitch);
                assert!(key.width >= 12 && key.x >= 36 && key.x + key.width <= 828);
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
        let mut notes = Occupancy::default();
        let mut labels = Occupancy::default();
        let short = Rect {
            l: 36,
            t: 61,
            r: 45,
            b: 64,
        };
        let long = Rect {
            l: 100,
            t: 122,
            r: 116,
            b: 242,
        };
        notes.mark(short);
        notes.mark(long);
        let (a, short_ink) = note_legend(short, &notes, &mut labels).unwrap();
        assert!(a.t > short.b && a.l >= 36 && !notes.intersects(a));
        assert_eq!(short_ink, WHITE_INK);
        let (b, long_ink) = note_legend(long, &notes, &mut labels).unwrap();
        assert!(b.l >= long.l && b.r <= long.r && b.t >= long.t && b.b < long.b);
        assert_eq!(long_ink, KEY_INK);
        let near = Rect {
            l: 42,
            r: 52,
            ..short
        };
        assert!(note_legend(near, &notes, &mut labels).is_none());
        let edge = Rect {
            l: 821,
            r: 828,
            t: 238,
            b: 242,
        };
        notes.mark(edge);
        let (c, _) = note_legend(edge, &notes, &mut labels).unwrap();
        assert!(c.r <= 828 && c.b < edge.t);
        let fast = Rect {
            l: 101,
            r: 110,
            t: 147,
            b: 151,
        };
        assert!(note_legend(fast, &notes, &mut labels).is_none());
    }
}
