//! Bounded, presentation-only transport hover transitions.
//! A private timer exists only during a transition; it never advances audio,
//! changes hit testing, sends input to the game or owns a playback session.
use super::*;
use std::time::{Duration, Instant};

const TIMER: usize = 0x4e454f4e;
#[cfg(test)]
const LENGTH: Duration = Duration::from_millis(180);
use crate::appearance_settings::MotionPolicy;

#[repr(C)]
struct MouseTrack {
    size: u32,
    flags: u32,
    hwnd: Handle,
    hover_time: u32,
}
#[link(name = "user32")]
unsafe extern "system" {
    fn TrackMouseEvent(event: *mut MouseTrack) -> i32;
}

pub(crate) struct Hover {
    enabled: bool,
    length: Duration,
    tracking: bool,
    timer: bool,
    started: Option<Instant>,
    values: [u8; 3],
    from: [u8; 3],
    target: Option<usize>,
}
impl Hover {
    pub(super) fn new(ci: bool, policy: MotionPolicy) -> Self {
        Self {
            // Existing exact-frame CI remains deterministic; opt in explicitly
            // for a native animation fixture rather than changing its oracle.
            enabled: policy != MotionPolicy::Off && allowed(ci),
            length: Duration::from_millis(policy.duration_ms().max(1)),
            tracking: false,
            timer: false,
            started: None,
            values: [0; 3],
            from: [0; 3],
            target: None,
        }
    }
    pub(crate) fn animated(&self) -> bool {
        self.enabled
    }
    pub(crate) fn value(&self, index: usize) -> u8 {
        self.values.get(index).copied().unwrap_or_default()
    }
    fn end_values(&self) -> [u8; 3] {
        std::array::from_fn(|i| if self.target == Some(i) { 100 } else { 0 })
    }
    fn advance(&mut self, now: Instant) -> bool {
        let Some(start) = self.started else {
            return false;
        };
        let t = now.saturating_duration_since(start).as_secs_f32() / self.length.as_secs_f32();
        let end = self.end_values();
        if t >= 1.0 {
            self.values = end;
            self.started = None;
            return false;
        }
        // Smoothstep gives zero velocity at both ends; no overshoot.
        let t = t.clamp(0.0, 1.0);
        let blend = t * t * (3.0 - 2.0 * t);
        self.values = std::array::from_fn(|i| {
            (f32::from(self.from[i]) + (f32::from(end[i]) - f32::from(self.from[i])) * blend)
                .round() as u8
        });
        true
    }
    fn change(&mut self, now: Instant, target: Option<usize>) -> bool {
        if self.target == target {
            return false;
        }
        self.advance(now);
        self.from = self.values;
        self.target = target;
        self.started = (self.from != self.end_values()).then_some(now);
        true
    }
    fn stop_timer(&mut self, hwnd: Handle) {
        if self.timer {
            // SAFETY: private timer on the owning UI window.
            unsafe { KillTimer(hwnd, TIMER) };
            self.timer = false;
        }
    }
    fn snap(&mut self, hwnd: Handle) {
        self.values = self.end_values();
        self.from = self.values;
        self.started = None;
        self.stop_timer(hwnd);
    }
    fn reset(&mut self, hwnd: Handle) {
        self.target = None;
        self.snap(hwnd);
    }
}

fn allowed(ci: bool) -> bool {
    (!ci || std::env::var_os("PIANINO_TEST_MOTION").is_some())
        && pianino_neon::appearance::system::animations_enabled()
}

pub(super) fn apply_policy(hwnd: Handle, app: &mut App) {
    app.motion.reset(hwnd);
    let policy = app.appearance.applied.motion;
    app.motion.enabled = policy != MotionPolicy::Off && allowed(app.ci);
    app.motion.length = Duration::from_millis(policy.duration_ms().max(1));
}

fn change(hwnd: Handle, motion: &mut Hover, target: Option<usize>) {
    if !motion.enabled || !motion.change(Instant::now(), target) {
        return;
    }
    if motion.started.is_some() && !motion.timer {
        // SAFETY: no callback or pointer crosses the timer boundary.
        motion.timer = unsafe { SetTimer(hwnd, TIMER, 16, 0) } != 0;
    }
    if !motion.timer {
        motion.snap(hwnd);
    }
    invalidate(hwnd);
}

pub(super) fn pointer(hwnd: Handle, app: &mut App, layout: &canvas::Layout, x: i32, y: i32) {
    if !app.motion.enabled || !pianino_neon::appearance::system::current().decoration() {
        return;
    }
    let target = music::quick::visible(app)
        .then(|| layout.hit(x, y))
        .flatten()
        .filter(|&i| i < 3);
    if target.is_some() && !app.motion.tracking {
        let mut event = MouseTrack {
            size: size_of::<MouseTrack>() as u32,
            flags: 2, // TME_LEAVE
            hwnd,
            hover_time: 0,
        };
        // SAFETY: the initialized TRACKMOUSEEVENT is read synchronously.
        app.motion.tracking = unsafe { TrackMouseEvent(&mut event) } != 0;
    }
    if target.is_some() && !app.motion.tracking {
        return;
    }
    change(hwnd, &mut app.motion, target);
}

pub(super) fn route(hwnd: Handle, app: &mut App, msg: u32, wp: usize) -> bool {
    if msg == 0x113 && wp == TIMER {
        if !app.motion.enabled
            || !pianino_neon::appearance::system::current().decoration()
            || !music::quick::visible(app)
        {
            app.motion.reset(hwnd);
        } else if !app.motion.advance(Instant::now()) {
            app.motion.stop_timer(hwnd);
        }
        invalidate(hwnd);
        return true;
    }
    // Clear any completed or active transport highlight when another view
    // owns the window. No old animation may reappear on returning to Studio.
    if app.motion.target.is_some() && !music::quick::visible(app) {
        app.motion.reset(hwnd);
    }
    if msg == 0x2a3 {
        app.motion.tracking = false;
        change(hwnd, &mut app.motion, None);
    }
    if matches!(msg, 0x15 | 0x1a | 0x31a) {
        apply_policy(hwnd, app);
    }
    if msg == 0x08 || (msg == 0x05 && wp == 1) {
        app.motion.reset(hwnd);
        invalidate(hwnd);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_has_exact_endpoints_and_retargets_without_a_jump() {
        let mut h = Hover::new(true, MotionPolicy::Standard);
        let now = Instant::now();
        assert!(h.change(now, Some(0)));
        assert_eq!(h.values, [0, 0, 0]);
        assert!(h.advance(now + LENGTH / 2));
        assert_eq!(h.values, [50, 0, 0]);
        assert!(h.change(now + LENGTH / 2, Some(1)));
        assert_eq!(h.values, [50, 0, 0]);
        assert!(!h.advance(now + LENGTH * 2));
        assert_eq!(h.values, [0, 100, 0]);
        assert!(h.started.is_none());
        assert!(h.change(now + LENGTH * 2, None));
        assert!(!h.advance(now + LENGTH * 3));
        assert_eq!(h.values, [0; 3]);
        assert!(!h.change(now + LENGTH * 4, None));
    }
}
