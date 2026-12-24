//! Bounded presentation-only hover transitions for transport and Workspace controls.
//! A private timer exists only during a transition; it never advances audio,
//! changes hit testing, sends input to the game or owns a playback session.
use super::*;
use std::time::{Duration, Instant};

const TIMER: usize = 0x4e454f4e;
const TRANSPORT: usize = 3;
use workspace::{StudioAction, import_page, score};

const SCORE: usize = TRANSPORT + workspace::Page::ALL.len();
const STUDIO: usize = SCORE + score::Action::ALL.len();
const LANDING: usize = STUDIO + StudioAction::HOVER_COUNT;
const SLOTS: usize = LANDING + import_page::Action::HOVER_COUNT;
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
    values: [u8; SLOTS],
    from: [u8; SLOTS],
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
            values: [0; SLOTS],
            from: [0; SLOTS],
            target: None,
        }
    }
    pub(crate) fn animated(&self) -> bool {
        self.enabled
    }
    pub(crate) fn value(&self, index: usize) -> u8 {
        self.values.get(index).copied().unwrap_or_default()
    }
    pub(crate) fn rail_value(&self, page: workspace::Page) -> u8 {
        self.value(TRANSPORT + page.index())
    }
    pub(crate) fn score_value(&self, action: score::Action) -> u8 {
        self.value(SCORE + action as usize)
    }

    pub(crate) fn studio_value(&self, action: StudioAction) -> u8 {
        self.value(STUDIO + action.hover_index())
    }

    pub(crate) fn landing_value(&self, action: import_page::Action) -> u8 {
        self.value(LANDING + action as usize)
    }

    fn end_values(&self) -> [u8; SLOTS] {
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
    if !motion.change(Instant::now(), target) {
        return;
    }
    if !motion.enabled || !pianino_neon::appearance::system::current().decoration() {
        motion.snap(hwnd);
        invalidate(hwnd);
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

fn track(hwnd: Handle, motion: &mut Hover, target: Option<usize>) {
    if target.is_some() && !motion.tracking {
        let mut event = MouseTrack {
            size: size_of::<MouseTrack>() as u32,
            flags: 2, // TME_LEAVE
            hwnd,
            hover_time: 0,
        };
        // SAFETY: TrackMouseEvent reads the local structure synchronously.
        motion.tracking = unsafe { TrackMouseEvent(&mut event) } != 0;
    }
    if target.is_some() && !motion.tracking {
        return;
    }
    change(hwnd, motion, target);
}

pub(super) fn pointer(hwnd: Handle, app: &mut App, layout: &canvas::Layout, x: i32, y: i32) {
    if !app.motion.enabled || !pianino_neon::appearance::system::current().decoration() {
        return;
    }
    let target = if let Some(focus) = app.workspace_import {
        layout
            .workspace_import_hit(focus, x, y)
            .filter(|&action| import_page::available(app, action))
            .map(|action| LANDING + action as usize)
            .or_else(|| {
                workspace::landing_transport(app)
                    .then(|| layout.hit(x, y))
                    .flatten()
                    .filter(|&index| index < TRANSPORT && playback::control_enabled(app, index))
            })
    } else if app.quick_music.more || app.quick_music.edit_kind().is_some() {
        None
    } else {
        layout
            .score_bar(app)
            .then(|| layout.score_action_hit(x, y))
            .flatten()
            .filter(|&action| score::enabled(app, action))
            .map(|action| SCORE + action as usize)
            .or_else(|| {
                layout
                    .studio_action_hit(app, x, y)
                    .filter(|&action| workspace::studio_action_enabled(app, action))
                    .map(|action| STUDIO + action.hover_index())
            })
            .or_else(|| {
                (music::quick::visible(app) && !app.workspace_assist.modal())
                    .then(|| layout.hit(x, y))
                    .flatten()
                    .filter(|&i| i < TRANSPORT)
            })
    };
    track(hwnd, &mut app.motion, target);
}

pub(super) fn rail_pointer(
    hwnd: Handle,
    app: &mut App,
    page: Option<workspace::Page>,
    in_rail: bool,
) {
    if in_rail {
        track(hwnd, &mut app.motion, page.map(|p| TRANSPORT + p.index()));
    } else if app
        .motion
        .target
        .is_some_and(|i| (TRANSPORT..SCORE).contains(&i))
    {
        change(hwnd, &mut app.motion, None);
    }
}

fn valid_target(hwnd: Handle, app: &App) -> bool {
    let layout = client_layout(hwnd);
    let rail = workspace::enabled(hwnd) && layout.sidebar_px() > 0;
    let transport = workspace::landing_transport(app)
        || music::quick::visible(app)
            && !app.workspace_assist.modal()
            && !app.quick_music.more
            && app.quick_music.edit_kind().is_none();
    match app.motion.target {
        Some(i) if i < TRANSPORT => transport,
        Some(i) if i < SCORE => rail,
        Some(i) if i < STUDIO => {
            layout.score_bar(app)
                && score::Action::ALL
                    .get(i - SCORE)
                    .is_some_and(|&action| score::enabled(app, action))
        }
        Some(i) if i < LANDING => {
            layout.studio_strip(app)
                && StudioAction::from_hover_index(i - STUDIO)
                    .is_some_and(|action| workspace::studio_action_enabled(app, action))
        }
        Some(i) if i < SLOTS => {
            rail && app.workspace_import.is_some_and(|focus| {
                focus.actions().iter().copied().any(|action| {
                    LANDING + action as usize == i && import_page::available(app, action)
                })
            })
        }
        Some(_) => false,
        None => rail || transport,
    }
}

pub(super) fn route(hwnd: Handle, app: &mut App, msg: u32, wp: usize) -> bool {
    if msg == 0x113 && wp == TIMER {
        if !app.motion.enabled
            || !pianino_neon::appearance::system::current().decoration()
            || !valid_target(hwnd, app)
        {
            app.motion.reset(hwnd);
        } else if !app.motion.advance(Instant::now()) {
            app.motion.stop_timer(hwnd);
        }
        invalidate(hwnd);
        return true;
    }
    // Clear completed or active highlights when their command disappears.
    // No old animation may reappear on returning to the previous view.
    if app.motion.target.is_some() && !valid_target(hwnd, app) {
        app.motion.reset(hwnd);
        invalidate(hwnd);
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
        assert_eq!(h.values, [0; SLOTS]);
        assert!(h.advance(now + LENGTH / 2));
        assert_eq!(&h.values[..TRANSPORT], &[50, 0, 0]);
        assert!(h.change(now + LENGTH / 2, Some(1)));
        assert_eq!(&h.values[..TRANSPORT], &[50, 0, 0]);
        assert!(!h.advance(now + LENGTH * 2));
        assert_eq!(&h.values[..TRANSPORT], &[0, 100, 0]);
        assert!(h.started.is_none());
        assert!(h.change(now + LENGTH * 2, None));
        assert!(!h.advance(now + LENGTH * 3));
        assert_eq!(h.values, [0; SLOTS]);
        assert!(!h.change(now + LENGTH * 4, None));
    }
    #[test]
    fn all_workspace_controls_have_disjoint_bounded_slots() {
        let mut slots = std::collections::BTreeSet::new();
        slots.extend(0..TRANSPORT);
        for page in workspace::Page::ALL {
            assert!(slots.insert(TRANSPORT + page.index()));
        }
        for action in score::Action::ALL {
            assert!(slots.insert(SCORE + action as usize));
        }
        for index in 0..StudioAction::HOVER_COUNT {
            let action = StudioAction::from_hover_index(index).unwrap();
            assert_eq!(action.hover_index(), index);
            assert!(slots.insert(STUDIO + index));
        }
        assert!(StudioAction::from_hover_index(StudioAction::HOVER_COUNT).is_none());
        for focus in [
            import_page::Action::MidiFile,
            import_page::Action::Sound,
            import_page::Action::Assist,
            import_page::Action::Instructions,
            import_page::Action::RecognitionQueue,
            import_page::Action::OverlayEdit,
        ] {
            for &action in focus.actions() {
                assert!(slots.insert(LANDING + action as usize));
            }
        }
        assert_eq!(
            slots.into_iter().collect::<Vec<_>>(),
            (0..SLOTS).collect::<Vec<_>>()
        );
    }

    #[test]
    fn score_studio_and_landing_share_one_bounded_transition() {
        let mut h = Hover::new(true, MotionPolicy::Standard);
        let now = Instant::now();
        let score = score::Action::Wave;
        let studio = StudioAction::VocalFile;
        let landing = import_page::Action::OverlayToggle;
        assert!(h.change(now, Some(SCORE + score as usize)));
        assert!(h.advance(now + LENGTH / 2));
        assert_eq!(h.score_value(score), 50);
        assert!(h.change(now + LENGTH / 2, Some(STUDIO + studio.hover_index())));
        assert!(h.advance(now + LENGTH));
        assert_eq!(h.score_value(score), 25);
        assert_eq!(h.studio_value(studio), 50);
        assert!(h.change(now + LENGTH, Some(LANDING + landing as usize)));
        assert!(!h.advance(now + LENGTH * 2));
        assert_eq!(h.landing_value(landing), 100);
        assert_eq!(h.studio_value(studio), 0);
        assert_eq!(h.score_value(score), 0);
        assert!(h.started.is_none());
        assert!(h.change(now + LENGTH * 2, None));
        assert!(!h.advance(now + LENGTH * 3));
        assert_eq!(h.values, [0; SLOTS]);
    }

    #[test]
    fn rail_and_transport_share_one_bounded_transition() {
        let mut h = Hover::new(true, MotionPolicy::Standard);
        let now = Instant::now();
        let page = workspace::Page::Overlay;
        let slot = TRANSPORT + page.index();
        assert!(h.change(now, Some(slot)));
        assert!(h.advance(now + LENGTH / 2));
        assert_eq!(h.rail_value(page), 50);
        assert_eq!(h.value(0), 0);
        assert!(h.change(now + LENGTH / 2, Some(0)));
        assert_eq!(h.rail_value(page), 50);
        assert!(!h.advance(now + LENGTH * 2));
        assert_eq!(h.rail_value(page), 0);
        assert_eq!(h.value(0), 100);
        assert!(h.started.is_none());
    }
}
