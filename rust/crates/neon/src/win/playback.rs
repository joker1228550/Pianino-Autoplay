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
