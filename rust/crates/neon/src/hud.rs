//! Overlay state never owns the playback clock or changes note assignments.
use crate::desktop_settings::legacy_hud::Preferences;
use crate::desktop_settings::native_hud::Preferences as NativePreferences;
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
pub const RESET_POSITION: usize = 0x8f9;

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
    native: Option<NativePreferences>,
}

impl Default for Options {
    fn default() -> Self {
        Self::from_stored(crate::desktop_settings::Hud::default())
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
            native: self.native,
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
            native: value.native,
        }
    }

    pub fn legacy(self) -> Option<Preferences> {
        self.legacy
    }
    pub fn opacity(self) -> u8 {
        self.legacy.map_or(self.opacity, Preferences::opacity)
    }
    pub fn lookahead(self) -> u64 {
        self.legacy.map_or_else(
            || {
                u64::from(self.native_preferences().lookahead_ms) * u64::from(pianino_preview::RATE)
                    / 1000
            },
            Preferences::lookahead_frames,
        )
    }

    pub fn native_preferences(self) -> NativePreferences {
        self.native.unwrap_or_else(NativePreferences::previous)
    }

    pub fn auto_show(self) -> bool {
        self.legacy
            .map_or_else(|| self.native_preferences().auto_show, Preferences::enabled)
    }

    pub fn all_keys(self) -> bool {
        self.legacy
            .map_or_else(|| self.native_preferences().all_keys, Preferences::all_keys)
    }

    #[cfg(windows)]
    pub fn score_range(self) -> bool {
        self.legacy.is_some() || self.native.is_some()
    }

    #[cfg(windows)]
    pub fn independent_size(self) -> bool {
        self.legacy.is_some() || self.native.is_some()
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
        let mut width = (WIDTH * dpi.clamp(72, 384) as i32 * self.zoom / 9600)
            .clamp(352, 2048)
            .min(w - 8)
            .min((h - 8) * WIDTH / HEIGHT);
        let mut height = (width * HEIGHT + WIDTH / 2) / WIDTH;
        if let Some(native) = self.native {
            // At 100% preserve the original fitted rectangle exactly. Each
            // dimension may then change independently, within this viewport.
            width = (width * i32::from(native.width) / 100)
                .clamp(352.min(width), 2048)
                .min(w - 8);
            height = (height * i32::from(native.height) / 100)
                .clamp(156.min(height), 1024)
                .min(h - 8);
        }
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
            self.automatic = self.saved.auto_show();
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
            draft.native = None;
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
        if key == RESET_POSITION && !repeated {
            if let Some(legacy) = &mut v.legacy {
                legacy.reset_position();
            } else {
                v.x = 50;
                v.y = 45;
            }
            return true;
        }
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
        } else if matches!(
            key,
            WIDTH_DOWN | WIDTH_UP | HEIGHT_DOWN | HEIGHT_UP | AHEAD_DOWN | AHEAD_UP
        ) || !repeated && matches!(key, AUTO_SHOW | ALL_KEYS)
        {
            let hud = v.native.get_or_insert_with(NativePreferences::previous);
            match key {
                WIDTH_DOWN => hud.width = hud.width.saturating_sub(5).max(50),
                WIDTH_UP => hud.width = hud.width.saturating_add(5).min(200),
                HEIGHT_DOWN => hud.height = hud.height.saturating_sub(5).max(50),
                HEIGHT_UP => hud.height = hud.height.saturating_add(5).min(200),
                AHEAD_DOWN => hud.lookahead_ms = hud.lookahead_ms.saturating_sub(250).max(2000),
                AHEAD_UP => hud.lookahead_ms = hud.lookahead_ms.saturating_add(250).min(8000),
                AUTO_SHOW => hud.auto_show = !hud.auto_show,
                ALL_KEYS => hud.all_keys = !hud.all_keys,
                _ => unreachable!("bounded native HUD action"),
            }
            return true;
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
            native: None,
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
        let mut p = Placement::from_stored(crate::desktop_settings::Hud {
            native: None,
            ..Default::default()
        });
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
            native: None,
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

    #[test]
    fn fresh_hud_edits_every_native_preference_without_import_and_cancel_restores_all() {
        let mut p = Placement::default();
        let original = p.settings();
        assert!(original.legacy().is_none());
        assert!(original.auto_show());
        assert!(!p.visible());
        p.key(0x50, false);
        let before = p.settings().bounds([0, 0, 1920, 1080], 96, 10).unwrap();
        for key in [
            WIDTH_UP,
            HEIGHT_DOWN,
            AHEAD_UP,
            AUTO_SHOW,
            ALL_KEYS,
            0x25,
            0x28,
        ] {
            p.key(key, false);
        }
        let after = p.settings().bounds([0, 0, 1920, 1080], 96, 10).unwrap();
        assert!(after[2] > before[2] && after[3] < before[3]);
        assert_eq!(p.settings().lookahead(), 3250 * 44_100 / 1000);
        assert!(!p.settings().auto_show() && p.settings().all_keys());
        assert_eq!(p.settings().percentages()[..2], [45, 50]);
        let native = p.settings().native_preferences();
        p.key(RESET_POSITION, false);
        assert_eq!(p.settings().percentages()[..2], [50, 45]);
        assert_eq!(p.settings().native_preferences(), native);
        assert_eq!(p.saved, original);
        p.key(27, false);
        assert_eq!(p.settings(), original);
        assert!(!p.visible());
    }

    #[test]
    fn native_auto_show_uses_saved_next_session_choice_and_preserves_explicit_hide() {
        let mut p = Placement::default();
        assert!(p.session(true));
        assert!(p.visible() && !p.active);
        p.key(0x48, false);
        assert!(!p.visible());
        assert!(!p.session(true));
        assert!(!p.visible());
        p.session(false);
        p.session(true);
        assert!(p.visible());
        p.key(0x50, false);
        p.key(AUTO_SHOW, false);
        p.key(13, false);
        assert!(!p.saved.auto_show());
        assert!(p.visible()); // Save is a next-session preference.
        p.session(false);
        p.session(true);
        assert!(!p.visible());
        p.key(0x48, false);
        p.session(false);
        assert!(p.visible() && p.active); // Explicit visibility is independent.
    }

    #[test]
    fn old_modern_hud_gets_new_controls_without_changing_its_saved_default() {
        let old = crate::desktop_settings::Hud {
            native: None,
            ..Default::default()
        };
        let mut p = Placement::from_stored(old);
        assert!(!p.saved.auto_show());
        assert_eq!(p.saved.lookahead(), crate::keys::HUD);
        p.key(0x50, false);
        p.key(ALL_KEYS, false);
        assert!(p.settings().all_keys());
        assert!(!p.settings().auto_show());
        assert!(p.settings().legacy().is_none());
        assert_eq!(p.saved.stored(), old);
        p.key(27, false);
        assert_eq!(p.settings().stored(), old);
        p.key(0x50, false);
        p.key(AHEAD_UP, false);
        p.key(13, false);
        assert!(p.saved.stored().native.is_some());
        assert!(!p.saved.auto_show());
        assert_eq!(p.saved.lookahead(), 3250 * 44_100 / 1000);
    }

    #[test]
    fn native_dimensions_are_bounded_and_factory_geometry_matches_previous_profiles() {
        let previous = Options::from_stored(crate::desktop_settings::Hud {
            native: None,
            ..Default::default()
        });
        for area in [
            [0, 0, 360, 160],
            [20, 40, 880, 520],
            [-1920, -50, 1920, 1080],
        ] {
            for dpi in [72, 96, 120, 144, 192, 384] {
                assert_eq!(
                    Options::default().bounds(area, dpi, 10),
                    previous.bounds(area, dpi, 10)
                );
                for width in [50, 100, 200] {
                    for height in [50, 100, 200] {
                        let options = Options::from_stored(crate::desktop_settings::Hud {
                            native: Some(NativePreferences {
                                width,
                                height,
                                ..NativePreferences::default()
                            }),
                            ..Default::default()
                        });
                        let [x, y, w, h] = options.bounds(area, dpi, 10).unwrap();
                        assert!(w > 0 && h > 0 && x >= area[0] && y >= area[1]);
                        assert!(x + w <= area[0] + area[2] && y + h <= area[1] + area[3]);
                    }
                }
            }
        }
        let mut p = Placement::default();
        p.key(0x50, false);
        for key in [
            WIDTH_DOWN,
            HEIGHT_DOWN,
            AHEAD_DOWN,
            WIDTH_UP,
            HEIGHT_UP,
            AHEAD_UP,
        ] {
            for _ in 0..100 {
                p.key(key, true);
            }
            assert!(p.settings().native_preferences().width >= 50);
            assert!(p.settings().native_preferences().height >= 50);
            assert!((2000..=8000).contains(&p.settings().native_preferences().lookahead_ms));
        }
        assert_eq!(p.settings().native_preferences().width, 200);
        assert_eq!(p.settings().native_preferences().height, 200);
        assert_eq!(p.settings().native_preferences().lookahead_ms, 8000);
    }
}
