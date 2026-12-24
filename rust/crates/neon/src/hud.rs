//! Overlay state never owns the playback clock or changes note assignments.
use crate::desktop_settings::legacy_hud::Preferences;
use std::time::{Duration, Instant};

pub const WIDTH: i32 = 864;
pub const HEIGHT: i32 = 389;
#[cfg(windows)]
pub const IMPORT: usize = 0x8f0;
pub const WIDTH_DOWN: usize = 0x8f1;
pub const WIDTH_UP: usize = 0x8f2;
pub const HEIGHT_DOWN: usize = 0x8f3;
pub const HEIGHT_UP: usize = 0x8f4;
pub const AHEAD_DOWN: usize = 0x8f5;
pub const AHEAD_UP: usize = 0x8f6;
pub const AUTO_SHOW: usize = 0x8f7;
pub const ALL_KEYS: usize = 0x8f8;
#[cfg(windows)]
pub const MONITOR: usize = 0x8f9;
#[cfg(windows)]
pub const RESET_POSITION: usize = 0x8fa;

/// Stable original C2–C7 range. A black endpoint reserves the following white
/// key; the ten-key reference range never follows individual live chords.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub first: u8,
    pub last: u8,
    pub whites: usize,
}
impl Range {
    pub const COMPLETE: Self = Self {
        first: 36,
        last: 96,
        whites: 36,
    };
    pub fn score(low: u8, high: u8) -> Self {
        const WHITE: [u8; 36] = [
            36, 38, 40, 41, 43, 45, 47, 48, 50, 52, 53, 55, 57, 59, 60, 62, 64, 65, 67, 69, 71, 72,
            74, 76, 77, 79, 81, 83, 84, 86, 88, 89, 91, 93, 95, 96,
        ];
        let mut first = WHITE
            .iter()
            .rposition(|p| *p <= low.clamp(36, 96))
            .unwrap_or(0);
        let last = WHITE
            .iter()
            .position(|p| *p >= high.clamp(36, 96))
            .unwrap_or(35);
        if low > high || first >= 10 && last <= 19 {
            return Self {
                first: WHITE[10],
                last: WHITE[19],
                whites: 10,
            };
        }
        let count = 10.max(last.saturating_sub(first) + 1);
        first = first.min(36 - count);
        Self {
            first: WHITE[first],
            last: WHITE[first + count - 1],
            whites: count,
        }
    }
}

pub struct CountIn {
    remaining: Duration,
    since: Option<Instant>,
}

impl CountIn {
    pub fn start(now: Instant) -> Self {
        Self {
            remaining: Duration::from_secs(3),
            since: Some(now),
        }
    }

    fn left(&self, now: Instant) -> Duration {
        match self.since {
            Some(s) => self
                .remaining
                .saturating_sub(now.saturating_duration_since(s)),
            None => self.remaining,
        }
    }

    pub fn paused(&self) -> bool {
        self.since.is_none()
    }

    pub fn seconds(&self, now: Instant) -> u8 {
        self.left(now).as_nanos().div_ceil(1_000_000_000) as u8
    }

    pub fn toggle(&mut self, now: Instant) {
        if self.paused() {
            self.since = Some(now);
        } else {
            self.remaining = self.left(now);
            self.since = None;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    // Relative positions in the space remaining after scaling.
    x: i32,
    y: i32,
    zoom: i32,
    opacity: u8,
    pub still: bool,
    legacy: Option<Preferences>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            x: 50,
            y: 45,
            zoom: 100,
            opacity: 245,
            still: false,
            legacy: None,
        }
    }
}

impl Options {
    pub fn stored(self) -> crate::desktop_settings::Hud {
        crate::desktop_settings::Hud {
            x: self.x as u8,
            y: self.y as u8,
            zoom: self.zoom as u8,
            opacity: self.opacity,
            still: self.still,
            legacy: self.legacy,
        }
    }

    pub fn from_stored(value: crate::desktop_settings::Hud) -> Self {
        Self {
            x: i32::from(value.x),
            y: i32::from(value.y),
            zoom: i32::from(value.zoom),
            opacity: value.opacity,
            still: value.still,
            legacy: value.legacy,
        }
    }

    pub fn legacy(self) -> Option<Preferences> {
        self.legacy
    }
    pub fn opacity(self) -> u8 {
        self.legacy.map_or(self.opacity, Preferences::opacity)
    }
    pub fn lookahead(self) -> u64 {
        self.legacy
            .map_or(crate::keys::HUD, Preferences::lookahead_frames)
    }

    #[cfg(any(windows, test))]
    pub fn percentages(self) -> [i32; 4] {
        if let Some(v) = self.legacy {
            return [0, 1, 4, 5].map(|i| (v.value(i) * 100.).round_ties_even() as i32);
        }
        [
            self.x,
            self.y,
            self.zoom,
            (100 * i32::from(self.opacity) + 127) / 255,
        ]
    }

    pub fn bounds(&self, area: [i32; 4], dpi: u32, white_count: usize) -> Option<[i32; 4]> {
        if let Some(v) = self.legacy {
            return v.bounds(area, white_count);
        }
        let [x, y, w, h] = area;
        if w < 360 || h < 160 {
            return None;
        }
        let width = (WIDTH * dpi.clamp(72, 384) as i32 * self.zoom / 9600)
            .clamp(352, 2048)
            .min(w - 8)
            .min((h - 8) * WIDTH / HEIGHT);
        let height = (width * HEIGHT + WIDTH / 2) / WIDTH;
        let left = x + 4 + (w - width - 8) * self.x / 100;
        let top = y + 4 + (h - height - 8) * self.y / 100;
        Some([left, top, width, height])
    }
}

#[derive(Default)]
pub struct Placement {
    pub active: bool,
    pub saved: Options,
    draft: Option<Options>,
    session: bool,
    automatic: bool,
    hidden: bool,
}

impl Placement {
    pub fn from_stored(value: crate::desktop_settings::Hud) -> Self {
        Self {
            saved: Options::from_stored(value),
            ..Self::default()
        }
    }

    pub fn draft(&mut self, value: crate::desktop_settings::Hud) {
        self.draft = Some(Options::from_stored(value));
    }
    pub fn visible(&self) -> bool {
        self.active || self.editing() || self.automatic && !self.hidden
    }

    /// Called only with a real owned manual/Assist playback phase. Capture the
    /// preference at the session boundary: importing while paused cannot show
    /// the HUD or turn a historical Enabled bit into a live command.
    pub fn session(&mut self, active: bool) -> bool {
        let was = self.visible();
        if active && !self.session {
            self.automatic = self.saved.legacy.is_some_and(Preferences::enabled);
            self.hidden = false;
        }
        if !active {
            self.automatic = false;
            self.hidden = false;
        }
        self.session = active;
        was != self.visible()
    }

    pub fn import(&mut self, value: Preferences) {
        if let Some(draft) = &mut self.draft {
            draft.legacy = Some(value);
        }
    }

    /// Move only the editable draft, in physical desktop coordinates.
    #[cfg(any(windows, test))]
    pub fn move_to(&mut self, area: [i32; 4], dpi: u32, whites: usize, point: [i32; 2]) -> bool {
        let Some(draft) = &mut self.draft else {
            return false;
        };
        let Some([_, _, width, height]) = draft.bounds(area, dpi, whites) else {
            return false;
        };
        let [x, y, w, h] = area;
        if let Some(legacy) = &mut draft.legacy {
            let cx = ((f64::from(point[0]) - f64::from(x)) / f64::from(w)).clamp(0., 1.);
            let top = ((f64::from(point[1]) - f64::from(y) - f64::from(height) / 2.)
                / f64::from(h))
            .clamp(0., 1.);
            legacy.adjust(0, cx - legacy.value(0));
            legacy.adjust(1, top - legacy.value(1));
        } else {
            let fraction = |point: i32, origin: i32, extent: i32, size: i32| {
                let free = (extent - size - 8).max(1);
                let relative = f64::from(point) - f64::from(origin) - 4. - f64::from(size) / 2.;
                (relative * 100. / f64::from(free)).round().clamp(0., 100.) as i32
            };
            draft.x = fraction(point[0], x, w, width);
            draft.y = fraction(point[1], y, h, height);
        }
        true
    }

    #[cfg(any(windows, test))]
    pub fn reset_position(&mut self) {
        if let Some(draft) = &mut self.draft {
            draft.x = 50;
            draft.y = 45;
            if let Some(legacy) = &mut draft.legacy {
                let defaults = Preferences::default();
                legacy.adjust(0, defaults.value(0) - legacy.value(0));
                legacy.adjust(1, defaults.value(1) - legacy.value(1));
            }
        }
    }

    pub fn editing(&self) -> bool {
        self.draft.is_some()
    }

    pub fn settings(&self) -> Options {
        self.draft.unwrap_or(self.saved)
    }

    pub fn cancel(&mut self) {
        self.draft = None;
    }

    // Commands here are local to the focused owner. Previewing a position
    // must never silently enable permanent display.
    pub fn key(&mut self, key: usize, repeated: bool) -> bool {
        if key == 0x48 && !repeated {
            self.cancel();
            if self.visible() {
                self.active = false;
                self.hidden = self.session;
            } else {
                self.active = true;
                self.hidden = false;
            }
            return true;
        }
        if key == 0x50 && !repeated && !self.editing() {
            self.draft = Some(self.saved);
            return true;
        }
        let Some(v) = self.draft.as_mut() else {
            return false;
        };
        if let Some(hud) = &mut v.legacy {
            let adjustment = match key {
                0x25 => Some((0, -0.05)),
                0x27 => Some((0, 0.05)),
                0x26 => Some((1, -0.05)),
                0x28 => Some((1, 0.05)),
                0x6b | 0xbb => Some((4, 0.05)),
                0x6d | 0xbd => Some((4, -0.05)),
                0x21 => Some((5, 0.05)),
                0x22 => Some((5, -0.05)),
                WIDTH_DOWN => Some((2, -0.025)),
                WIDTH_UP => Some((2, 0.025)),
                HEIGHT_DOWN => Some((3, -0.025)),
                HEIGHT_UP => Some((3, 0.025)),
                AHEAD_DOWN => Some((6, -250.)),
                AHEAD_UP => Some((6, 250.)),
                _ => None,
            };
            if let Some((i, amount)) = adjustment {
                hud.adjust(i, amount);
                return true;
            }
            if key == AUTO_SHOW && !repeated {
                hud.toggle_enabled();
                return true;
            }
            if key == ALL_KEYS && !repeated {
                hud.toggle_all_keys();
                return true;
            }
        }
        match key {
            0x25 => v.x = (v.x - 5).max(0),
            0x27 => v.x = (v.x + 5).min(100),
            0x26 => v.y = (v.y - 5).max(0),
            0x28 => v.y = (v.y + 5).min(100),
            0x6b | 0xbb => v.zoom = (v.zoom + 5).min(150),
            0x6d | 0xbd => v.zoom = (v.zoom - 5).max(70),
            0x21 => v.opacity = v.opacity.saturating_add(10),
            0x22 => v.opacity = v.opacity.saturating_sub(10).max(120),
            0x52 if !repeated => v.still = !v.still,
            13 if !repeated => {
                self.saved = *v;
                self.cancel();
            }
            27 if !repeated => self.cancel(),
            _ => {}
        }
        true
    }
}

/// The overlay may clear only the message from its own previous failure.
/// Rendering success does not acknowledge a preference or document error.
#[derive(Default)]
pub struct LayerError(Option<String>);

impl LayerError {
    pub fn failed(&mut self, visible: &mut Option<String>, reason: String) {
        self.0 = Some(reason.clone());
        *visible = Some(reason);
    }

    pub fn redrawn(&mut self, visible: &mut Option<String>) -> bool {
        if self
            .0
            .take()
            .is_some_and(|previous| visible.as_deref() == Some(previous.as_str()))
        {
            *visible = None;
            true
        } else {
            false
        }
    }
}

/// Alpha coverage for the top-down BGRA DIB. Composite **over** the
/// previous premultiplied destination, never infer opacity from a color.
pub fn over(dst: u32, rgb: u32, a: u32) -> u32 {
    if a == 255 {
        return 0xff000000 | rgb;
    }
    let inv = 255 - a;
    let rb = (rgb & 0xff00ff) * a + (dst & 0xff00ff) * inv + 0x800080;
    let rb = ((rb + ((rb >> 8) & 0xff00ff)) >> 8) & 0xff00ff;
    let green = (((rgb >> 8) & 255) * a + ((dst >> 8) & 255) * inv + 127) / 255;
    let alpha = a + ((dst >> 24) * inv + 127) / 255;
    (alpha << 24) | rb | (green << 8)
}

#[cfg(test)]
#[path = "hud/oracle_tests.rs"]
mod oracle_tests;

#[cfg(test)]
mod legacy_tests {
    use super::*;
    fn imported() -> crate::desktop_settings::Hud {
        crate::desktop_settings::Hud {
            legacy: Some(Preferences::default()),
            ..Default::default()
        }
    }
    #[test]
    fn original_range_is_stable_for_the_score_and_reserves_black_endpoint() {
        assert_eq!(
            Range::score(60, 64),
            Range {
                first: 53,
                last: 69,
                whites: 10
            }
        );
        assert_eq!(Range::score(36, 96), Range::COMPLETE);
        let black = Range::score(84, 94);
        assert_eq!(black.last, 96);
        assert_eq!(black.whites, 10);
        assert!(black.first <= 84 && black.last >= 94);
        assert_eq!(Range::score(255, 0), Range::score(60, 64));
    }
    #[test]
    fn imported_auto_show_waits_for_session_and_hide_survives_pause_until_next_start() {
        let mut p = Placement::from_stored(imported());
        assert!(!p.visible());
        assert!(!p.active);
        assert!(p.session(true));
        assert!(p.visible());
        assert!(!p.active);
        p.key(0x48, false);
        assert!(!p.visible());
        assert!(!p.session(true));
        assert!(!p.visible()); // Pause is still this session.
        assert!(!p.session(false));
        assert!(!p.visible());
        assert!(p.session(true));
        assert!(p.visible());
        assert!(p.session(false));
        assert!(!p.visible());
        p.key(0x48, false);
        assert!(p.active);
        p.session(true);
        p.session(false);
        assert!(p.visible()); // Explicit pin is independent.
    }
    #[test]
    fn import_during_session_and_cancel_never_create_an_automatic_pin() {
        let mut p = Placement::default();
        p.session(true);
        p.key(0x50, false);
        p.import(Preferences::default());
        assert!(p.visible());
        p.key(27, false);
        assert!(!p.visible());
        assert!(p.saved.legacy().is_none());
        p.key(0x50, false);
        p.import(Preferences::default());
        p.key(13, false);
        assert!(!p.visible());
        assert!(!p.active);
        assert!(p.saved.legacy().is_some());
        p.session(true);
        assert!(!p.visible());
        p.session(false);
        p.session(true);
        assert!(p.visible());
    }
    #[test]
    fn every_extended_control_changes_the_actual_geometry_range_or_timing() {
        let mut p = Placement::from_stored(imported());
        p.key(0x50, false);
        let before = p.settings().bounds([0, 0, 1673, 940], 96, 10).unwrap();
        p.key(WIDTH_UP, false);
        p.key(HEIGHT_DOWN, false);
        let after = p.settings().bounds([0, 0, 1673, 940], 96, 10).unwrap();
        assert!(after[2] > before[2] && after[3] < before[3]);
        let frames = p.settings().lookahead();
        p.key(AHEAD_UP, false);
        assert!(p.settings().lookahead() > frames);
        p.key(ALL_KEYS, false);
        assert!(p.settings().legacy().unwrap().all_keys());
        p.key(AUTO_SHOW, false);
        assert!(!p.settings().legacy().unwrap().enabled());
        for _ in 0..20 {
            p.key(0x22, false);
        }
        assert_eq!(p.settings().opacity(), 64);
        p.key(27, false);
        assert_eq!(p.saved.stored(), imported());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn successful_redraw_keeps_refused_settings_and_editable_draft() {
        use crate::desktop_settings::{Hud, Store};
        use std::fs;

        struct Folder(std::path::PathBuf);
        impl Drop for Folder {
            fn drop(&mut self) {
                fs::remove_dir_all(&self.0).unwrap();
            }
        }
        let path = std::env::temp_dir().join(format!(
            "pianino-hud-save-redraw-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        fs::create_dir(&path).unwrap();
        let folder = Folder(path);
        let file = folder.0.join("desktop-settings.v1");
        let store = Store::new(file.clone());
        let saved = store
            .save_hud(
                Hud {
                    x: 55,
                    ..Hud::default()
                },
                &store.load().unwrap(),
            )
            .unwrap();
        let original = fs::read(&file).unwrap();
        let mut placement = Placement::from_stored(saved.settings.hud);
        placement.key(0x50, false);
        placement.key(0x27, false);
        fs::write(
            folder.0.join("desktop-settings.v1.writing"),
            b"other writer",
        )
        .unwrap();
        let reason = store
            .save_hud(placement.settings().stored(), &saved)
            .unwrap_err()
            .to_owned();
        let mut visible = Some(reason.clone());
        let mut layer = LayerError::default();
        for _ in 0..3 {
            assert!(!layer.redrawn(&mut visible));
            assert_eq!(visible.as_deref(), Some(reason.as_str()));
            assert!(placement.editing());
            assert_eq!(placement.settings().stored().x, 60);
            assert_eq!(placement.saved.stored().x, 55);
            assert_eq!(fs::read(&file).unwrap(), original);
        }
        layer.failed(&mut visible, "overlay unavailable".into());
        assert!(layer.redrawn(&mut visible));
        assert!(visible.is_none());
        layer.failed(&mut visible, "overlay unavailable".into());
        visible = Some(reason.clone());
        assert!(!layer.redrawn(&mut visible));
        assert_eq!(visible, Some(reason));
    }

    #[test]
    fn restored_settings_never_activate_hud_and_cancel_keeps_them() {
        let stored = crate::desktop_settings::Hud {
            x: 15,
            y: 90,
            zoom: 75,
            opacity: 155,
            still: true,
            legacy: None,
        };
        let mut placement = Placement::from_stored(stored);
        assert!(!placement.active);
        assert!(!placement.editing());
        assert_eq!(placement.saved.stored(), stored);
        placement.draft(crate::desktop_settings::Hud::default());
        placement.key(0x27, false);
        placement.key(27, false);
        assert!(!placement.active);
        assert_eq!(placement.saved.stored(), stored);
        assert_eq!(placement.settings().stored(), stored);
    }

    #[test]
    fn exact_three_seconds_and_arbitrarily_long_pause() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut c = CountIn::start(start);
        assert_eq!(c.seconds(at(999)), 3);
        assert_eq!(c.seconds(at(1000)), 2);
        c.toggle(at(1200));
        assert!(c.paused());
        assert_eq!(c.seconds(at(100_000)), 2);
        c.toggle(at(100_000));
        assert_eq!(c.seconds(at(101_799)), 1);
        assert_eq!(c.seconds(at(101_800)), 0);
    }

    #[test]
    fn preview_cancel_and_restore_do_not_change_visibility_preference() {
        let mut p = Placement::default();
        let base = p.settings();
        assert!(!p.visible());
        assert!(p.key(0x50, false));
        assert!(p.key(0x27, false));
        assert!(p.visible());
        assert_ne!(p.settings(), base);
        assert!(p.key(27, false));
        assert_eq!(p.settings(), base);
        assert!(!p.visible());
        for key in [0x50, 0x52, 0x22, 13] {
            p.key(key, false);
        }
        assert!(!p.visible());
        assert!(p.saved.still && p.saved.opacity < base.opacity);
        assert!(p.key(0x48, false));
        assert!(p.visible());
        assert!(!p.key(0x48, true));
        assert!(p.visible());
    }

    #[test]
    fn note_and_navigation_keys_keep_hud_visibility_and_escape_cancels_only_the_draft() {
        let mut p = Placement::default();
        for active in [false, true] {
            p.active = active;
            for key in [0x56, 0x23, 27] {
                // V, End, Escape
                assert!(!p.key(key, false));
                assert_eq!(p.visible(), active);
                assert!(!p.editing());
            }
            let original = p.settings();
            assert!(p.key(0x50, false));
            assert!(p.key(0x27, false));
            assert_ne!(p.settings(), original);
            assert!(p.key(27, false));
            assert_eq!(p.settings(), original);
            assert_eq!(p.visible(), active);
        }
    }

    #[test]
    fn settings_stay_inside_visible_area_when_monitor_changes() {
        let mut p = Placement::default();
        p.key(0x50, false);
        for key in [0x25, 0x26, 0x6b, 0x27, 0x28, 0x6d, 0x21, 0x22] {
            for _ in 0..40 {
                p.key(key, true);
            }
            assert!(p.settings().opacity >= 120);
            for dpi in [96, 120, 144, 192, 384] {
                for a in [
                    [-1920, 12, 1750, 930],
                    [65, -761, 730, 550],
                    [0, 0, 360, 160],
                ] {
                    let [x, y, w, h] = p.settings().bounds(a, dpi, 36).unwrap();
                    assert!(x >= a[0] && y >= a[1] && x + w <= a[0] + a[2] && y + h <= a[1] + a[3]);
                }
            }
        }
        assert!(p.settings().bounds([0, 0, 120, 25], 96, 36).is_none());
    }

    #[test]
    fn rounded_edges_respect_alpha_and_survive_composition() {
        for rgb in [0, 0x111126, 0x080b19, 0xff0099, 0x53e6e9, 0xffffff] {
            for a in 0..=255 {
                let v = over(0, rgb, a);
                assert_eq!(v >> 24, a);
                for shift in [0, 8, 16] {
                    assert_eq!((v >> shift) & 255, (((rgb >> shift) & 255) * a + 127) / 255);
                }
                assert_eq!(over(v, 0, 0), v);
                let top = over(v, 0xffffff, 255 - a);
                assert!(
                    [0, 8, 16]
                        .iter()
                        .all(|shift| ((top >> shift) & 255) <= top >> 24)
                );
            }
        }
    }

    #[test]
    fn editor_percentages_follow_the_same_draft_as_key_commands() {
        let mut p = Placement::default();
        let start = p.settings().percentages();
        assert_eq!(start, [50, 45, 100, 96]);
        for k in [0x50, 0x25, 0x28, 0xbd, 0x22] {
            assert!(p.key(k, false));
        }
        assert_eq!(p.settings().percentages(), [45, 50, 95, 92]);
        assert_eq!(p.saved.percentages(), start);
        for k in [0x27, 0x26, 0xbb, 0x21, 13] {
            assert!(p.key(k, false));
        }
        assert_eq!(p.saved.percentages(), start);
    }

    #[test]
    fn old_neon_keyboard_retains_its_aspect_ratio() {
        let mut p = Placement::default();
        let area = [0, 0, 1920, 1080];
        assert_eq!(
            &p.settings().bounds(area, 96, 36).unwrap()[2..],
            &[864, 389]
        );
        assert_eq!(
            &p.settings().bounds(area, 120, 36).unwrap()[2..],
            &[1080, 486]
        );
        p.key(0x50, false);
        for _ in 0..6 {
            p.key(0xbd, false);
        }
        assert_eq!(
            &p.settings().bounds(area, 96, 36).unwrap()[2..],
            &[604, 272]
        );
    }
}

#[cfg(test)]
mod display_position_tests {
    use super::*;
    #[test]
    fn drag_uses_signed_work_area_and_keeps_cancelled_geometry() {
        let mut p = Placement::default();
        let before = p.saved.stored();
        let area = [-1920, -240, 1920, 1040];
        assert!(!p.move_to(area, 120, 36, [-960, 280]));
        p.draft(before);
        assert!(p.move_to(area, 120, 36, [-960, 280]));
        let b = p.settings().bounds(area, 120, 36).unwrap();
        assert!((b[0] + b[2] / 2 + 960).abs() <= 12);
        assert!((b[1] + b[3] / 2 - 280).abs() <= 12);
        assert!(p.move_to(area, 144, 36, [-1920, -240]));
        let b = p.settings().bounds(area, 144, 36).unwrap();
        assert_eq!([b[0], b[1]], [-1916, -236]);
        p.cancel();
        assert_eq!(p.settings().stored(), before);
        p.draft(before);
        p.move_to(area, 120, 36, [-1920, -240]);
        p.reset_position();
        assert_eq!(p.settings().stored(), before);
    }
}
