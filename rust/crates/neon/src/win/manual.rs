//! A reversible visit from the Majestic draft. Keep the studio player,
//! edits, prepared version and A/B anchor intact until the user returns.
use super::*;
use crate::manual::Guide;
pub(crate) const ENTRY: usize = 0x808;

pub struct Visit {
    pub guide: Guide,
    player: Player,
    chart: Chart,
    duration: u64,
    back_to_game: bool,
}

pub(super) fn enter(hwnd: Handle, app: &mut App) -> Result<(), &'static str> {
    let draft = app
        .game
        .draft
        .as_ref()
        .ok_or("Сначала подготовьте партию")?;
    let guide = Guide::new(&draft.song, app.keyboard)?;
    let (mut player, duration) = game::make(app, &draft.song, 0)?;
    player.rehearse = app.player.rehearse;
    player.manual()?;
    app.manual = Some(Visit {
        guide,
        player: std::mem::replace(&mut app.player, player),
        chart: std::mem::replace(&mut app.chart, Chart::new(&draft.song)),
        duration: std::mem::replace(&mut app.duration, duration),
        back_to_game: true,
    });
    app.game.open = false;
    reset_view(hwnd, app);
    Ok(())
}

/// Prepare a manual visit from the current source without adapting it for a
/// game, changing its notes, opening an output device or starting playback.
pub(super) fn enter_source(hwnd: Handle, app: &mut App) -> Result<(), &'static str> {
    if !source::available(app)
        || app.book.is_home()
        || app.practice.is_some() && !game::assist_available(app)
    {
        return Err("Остановите исполнение и вернитесь к исходной партии.");
    }
    let song = app.book.project.song();
    let guide = Guide::new(song, app.keyboard)?;
    let (mut player, duration) = game::make(app, song, 0)?;
    player.rehearse = app.player.rehearse;
    player.manual()?;
    let chart = Chart::new(song);
    // An Assist source can contain accompaniment outside the current manual
    // keyboard. Prepare both the visit and its ordinary return player before
    // closing the old training: a refused visit must retain its score, cue,
    // review and journal exactly as they were.
    let ordinary = app
        .practice
        .as_ref()
        .map(|_| source::Take::leave_assist(app))
        .transpose()?;
    if let Some(ordinary) = ordinary {
        if let Some(training) = &mut app.practice {
            training.close_history();
        }
        ordinary.activate(app);
    }
    app.manual = Some(Visit {
        guide,
        player: std::mem::replace(&mut app.player, player),
        chart: std::mem::replace(&mut app.chart, chart),
        duration: std::mem::replace(&mut app.duration, duration),
        back_to_game: false,
    });
    reset_view(hwnd, app);
    Ok(())
}
fn reset_view(hwnd: Handle, app: &mut App) {
    app.shifts = 0;
    app.focus = None;
    app.hover = None;
    app.pressed = None;
    refresh_view(hwnd, app, true);
}
fn leave(hwnd: Handle, app: &mut App) {
    if let Some(v) = app.manual.take() {
        app.player.silence();
        app.player.action(2);
        v.player.set_volume(app.player.volume());
        app.player = v.player;
        app.chart = v.chart;
        app.duration = v.duration;
        app.game.open = v.back_to_game;
        reset_view(hwnd, app);
    }
}
pub(super) fn metric(app: &App, i: usize, pitch: u8) -> isize {
    let Some(m) = &app.manual else { return -1 };
    let g = &m.guide;
    match i {
        140 => g.progress().0 as isize,
        141 => g.progress().1 as isize,
        142 => g.counts().0 as isize,
        143 => g.counts().1 as isize,
        144 => g.counts().2 as isize,
        145 => g.held().contains(pitch) as isize,
        146 => app.frame as isize,
        147 => g.chord().count() as isize,
        148 => app.focused as isize,
        _ => -1,
    }
}
pub(super) fn down(hwnd: Handle, app: &mut App, lp: isize, shift: bool, repeat: bool) {
    if !app.focused || !app.player.accepts_input() {
        return;
    }
    let Some(m) = &mut app.manual else { return };
    if app.keyboard.held(lp, m.guide.held()).is_none()
        && let Some(pitch) = app.keyboard.pitch(lp, shift)
        && m.guide.down(pitch, repeat)
    {
        app.player.note(pitch, true);
        if m.guide.done() {
            app.player.finish_manual();
        }
        refresh_view(hwnd, app, true);
    }
}
pub(super) fn button(hwnd: Handle, app: &mut App, id: usize) {
    match id {
        0..=2 => action(hwnd, app, id),
        4 => shortcuts::tool(hwnd, app, 0x48),
        5 => leave(hwnd, app),
        _ => {}
    }
}
pub(super) fn key(hwnd: Handle, app: &mut App, k: usize, shift: bool) {
    match k {
        sc::START..=sc::STOP => action(hwnd, app, k - sc::START),
        0x48 => button(hwnd, app, 4),
        27 => leave(hwnd, app),
        9 => {
            app.focus = Some(app.focus.map_or(if shift { 5 } else { 0 }, |i| {
                (i + if shift { 5 } else { 1 }) % 6
            }));
            invalidate(hwnd);
        }
        13 | 32 => {
            if let Some(i) = app.focus {
                button(hwnd, app, i)
            }
        }
        0x25..=0x28 if app.focus == Some(3) => {
            let v = app.player.volume();
            app.player.set_volume(if matches!(k, 0x25 | 0x28) {
                v.saturating_sub(5)
            } else {
                v.saturating_add(5)
            });
            invalidate(hwnd);
        }
        _ => {}
    }
}
