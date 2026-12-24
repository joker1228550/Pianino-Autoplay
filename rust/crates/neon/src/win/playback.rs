//! Capture the explicit studio listening preference at a fresh user Start.
//! Queue, live lessons, manual input and P09 own separate session contracts.
use super::*;

pub(super) fn configure(ci: bool, player: &mut Player) -> Result<(), &'static str> {
    player.set_repeat(playback_settings::defaults(ci)?.loop_enabled)
}

/// Read-only diagnostics for the owned native CI window. No phase, clock or
/// completion injection is exposed; a cycle must drain through the real worker.
pub(super) fn metric(app: &App, key: usize, selector: isize) -> isize {
    if matches!(key, 748 | 749) {
        let settings = playback_settings::defaults(app.ci);
        return if key == 748 {
            settings.map_or(-1, |value| isize::from(value.loop_enabled))
        } else {
            isize::from(settings.is_err())
        };
    }
    let player = match selector {
        0 => &app.player,
        1 => match &app.audition {
            Some((_, player)) => player,
            None => return -1,
        },
        _ => return -1,
    };
    let state = player.repeat_snapshot();
    match key {
        740 => player.read().0 as isize,
        741 => state.run_id as isize,
        742 => isize::from(state.enabled),
        743 => state.completed as isize,
        744 => isize::from(state.armed),
        745 => state.start as isize,
        746 => state.end as isize,
        747 => player.read().1 as isize,
        _ => -1,
    }
}

pub(crate) const SEEK_FOCUS: usize = 13;

pub(crate) fn control_enabled(app: &App, index: usize) -> bool {
    match index {
        0 => !app.state.busy() || app.state == Phase::Stopping,
        1 => matches!(
            app.state,
            Phase::Playing | Phase::Paused | Phase::CountIn | Phase::CountPaused
        ),
        2 => {
            app.state.busy() && app.state != Phase::Stopping
                || app.state == Phase::Ready && app.frame > 0
        }
        3 => true,
        _ => false,
    }
}

pub(crate) fn seek_visible(app: &App) -> bool {
    (super::music::quick::visible(app) || workspace::landing_transport(app))
        && app.audition.is_none()
        && !app.loading.active()
        && !app.staged()
        && app.duration > 0
        && app.player.can_seek()
}

pub(super) fn seek_to(hwnd: Handle, app: &mut App, frame: u64) -> bool {
    let accepted = match app.player.seek(frame) {
        Ok(()) => true,
        Err(error) => {
            app.hud_error = Some(error.into());
            false
        }
    };
    refresh(hwnd, app);
    invalidate(hwnd);
    accepted
}

pub(super) fn scrub(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    lp: isize,
) -> bool {
    if matches!(msg, 0x08 | 0x215) {
        if app.scrub_frame.take().is_some() {
            invalidate(hwnd);
        }
        return false;
    }
    if !matches!(msg, 0x200..=0x202) {
        return false;
    }
    let drag = app.scrub_frame.is_some();
    if !seek_visible(app) || app.pressed.is_some() {
        if drag {
            app.scrub_frame = None;
            unsafe {
                ReleaseCapture();
            }
            invalidate(hwnd);
        }
        return drag;
    }
    if !drag && msg != 0x201 {
        return false;
    }
    let x = lp as i16 as i32;
    let y = (lp >> 16) as i16 as i32;
    // A graph click uses the same owner and restrictions as transport seek.
    // Do not turn it into a bottom-slider drag or let a quick menu leak input.
    if !drag
        && !app.quick_music.more
        && app.quick_music.edit_kind().is_none()
        && let Some(frame) = layout.wave_seek_at(app, x, y)
    {
        app.focus = Some(SEEK_FOCUS);
        seek_to(hwnd, app, frame);
        return true;
    }
    let Some(frame) = layout.scrub_at(x, y, app.duration, drag) else {
        return false;
    };
    match msg {
        0x201 => {
            app.scrub_frame = Some(frame);
            app.focus = Some(SEEK_FOCUS);
            // Owned HWND, temporary capture until release/cancellation.
            unsafe {
                SetCapture(hwnd);
            }
        }
        0x202 => {
            app.scrub_frame = None;
            unsafe {
                ReleaseCapture();
            }
            seek_to(hwnd, app, frame);
        }
        _ => app.scrub_frame = Some(frame),
    }
    invalidate(hwnd);
    true
}
