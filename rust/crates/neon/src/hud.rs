//! Overlay state never owns the playback clock or changes note assignments.
use std::time::{Duration, Instant};

pub const WIDTH: i32 = 864;
pub const HEIGHT: i32 = 389;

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
    pub opacity: u8,
    pub still: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            x: 50,
            y: 45,
            zoom: 100,
            opacity: 245,
            still: false,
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
        }
    }

    pub fn from_stored(value: crate::desktop_settings::Hud) -> Self {
        Self {
            x: i32::from(value.x),
            y: i32::from(value.y),
            zoom: i32::from(value.zoom),
            opacity: value.opacity,
            still: value.still,
        }
    }

    #[cfg(any(windows, test))]
    pub fn percentages(self) -> [i32; 4] {
        [
            self.x,
            self.y,
            self.zoom,
            (100 * i32::from(self.opacity) + 127) / 255,
        ]
    }

    pub fn bounds(&self, area: [i32; 4], dpi: u32) -> Option<[i32; 4]> {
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
        self.active || self.editing()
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
            self.active = !self.active;
            return true;
        }
        if key == 0x50 && !repeated && !self.editing() {
            self.draft = Some(self.saved);
            return true;
        }
        let Some(v) = self.draft.as_mut() else {
            return false;
        };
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
                    let [x, y, w, h] = p.settings().bounds(a, dpi).unwrap();
                    assert!(x >= a[0] && y >= a[1] && x + w <= a[0] + a[2] && y + h <= a[1] + a[3]);
                }
            }
        }
        assert!(p.settings().bounds([0, 0, 120, 25], 96).is_none());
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
        assert_eq!(&p.settings().bounds(area, 96).unwrap()[2..], &[864, 389]);
        assert_eq!(&p.settings().bounds(area, 120).unwrap()[2..], &[1080, 486]);
        p.key(0x50, false);
        for _ in 0..6 {
            p.key(0xbd, false);
        }
        assert_eq!(&p.settings().bounds(area, 96).unwrap()[2..], &[604, 272]);
    }
}
