//! Window bridge for read-only library row information. A single application
//! lane survives library visits; paints and UIA only consume its bounded cache.
use super::{Panel, covers};
use crate::{
    canvas::Layout,
    library_rows::{ReaderLane, Source},
    win::{App, Handle, KillTimer, SetTimer, invalidate},
};

pub(crate) const TIMER: usize = 61;

fn arm(hwnd: Handle, panel: &mut Panel, delay: u32) -> bool {
    if panel.row_information_timer == delay {
        return true;
    }
    // SAFETY: only this owner-thread bridge uses timer 61 on this HWND.
    unsafe {
        if delay == 0 {
            KillTimer(hwnd, TIMER);
        } else if SetTimer(hwnd, TIMER, delay, 0) == 0 {
            panel.row_information.hide();
            panel.row_information_timer = 0;
            KillTimer(hwnd, TIMER);
            return false;
        }
    }
    panel.row_information_timer = delay;
    true
}

fn drive(hwnd: Handle, panel: &mut Panel, lane: &mut ReaderLane) {
    // A receiver always has a real completion pump before it is submitted.
    let delay = panel.row_information.timer_delay();
    if !arm(hwnd, panel, delay) {
        invalidate(hwnd);
        return;
    }
    if panel.row_information.schedule(lane) {
        let _ = arm(hwnd, panel, panel.row_information.timer_delay());
        invalidate(hwnd);
    }
}

pub(crate) fn sync(hwnd: Handle, app: &mut App, layout: &Layout) {
    let Some(panel) = app.music.as_mut() else {
        // SAFETY: destroying/closing the library retires all its row receivers.
        unsafe { KillTimer(hwnd, TIMER) };
        return;
    };
    if !covers::list(panel) || panel.context.is_some() {
        panel.row_information.hide();
        let _ = arm(hwnd, panel, 0);
        return;
    }
    let count = layout.music_count();
    let first = panel.view.first_row(count);
    let sources = (first..first.saturating_add(count))
        .filter_map(|index| panel.view.song(&panel.lib, index))
        .map(Source::from)
        .collect::<Vec<_>>();
    let (path, revision) = panel.lib.view_stamp();
    panel
        .row_information
        .page((path.to_owned(), revision), sources);
    drive(hwnd, panel, &mut app.row_information_lane);
}

pub(crate) fn tick(hwnd: Handle, app: &mut App, layout: &Layout) {
    if let Some(panel) = app.music.as_mut()
        && panel.row_information.poll()
    {
        invalidate(hwnd);
    }
    sync(hwnd, app, layout);
}
