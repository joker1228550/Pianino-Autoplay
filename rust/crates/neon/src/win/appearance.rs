//! System colour changes affect presentation, never the current document or
//! transport. The bounded fixture message is available only in an owned --ci
//! window; it cannot set or save an operating-system preference.
use super::*;
use crate::appearance_settings::Action;
use pianino_neon::appearance::{Palette, Role, SystemColors, system};
use std::cell::Cell;

pub(super) const CI: u32 = 0x8168;
thread_local! { static FIXTURE: Cell<u8> = const { Cell::new(0) }; }

const DARK: SystemColors = SystemColors {
    window: 0x000000,
    window_text: 0xffffff,
    button: 0x000000,
    button_text: 0xffffff,
    disabled: 0x808080,
    highlight: 0xffff00,
    highlight_text: 0x000000,
};
const LIGHT: SystemColors = SystemColors {
    window: 0xffffff,
    window_text: 0x000000,
    button: 0xffffff,
    button_text: 0x000000,
    disabled: 0x555555,
    highlight: 0x000080,
    highlight_text: 0xffffff,
};

fn color(colors: SystemColors, index: usize) -> isize {
    [
        colors.window,
        colors.window_text,
        colors.button,
        colors.button_text,
        colors.disabled,
        colors.highlight,
        colors.highlight_text,
    ][index] as isize
}

pub(super) fn select(hwnd: Handle, app: &mut App, action: Action) {
    match app.appearance.choose(action) {
        Ok(saved) => {
            if saved {
                app.cache = canvas::Cache::default();
                if let Some(panel) = &mut app.preferences {
                    panel.notice = format!(
                        "Оформление сохранено: текст {}, навигация — {}, движение — {}, клавиатура — {}",
                        app.appearance.applied.text_scale.label(),
                        app.appearance.applied.navigation.label(),
                        app.appearance.applied.motion.label(),
                        app.appearance.applied.keyboard.label()
                    );
                }
            }
        }
        Err(error) => {
            if let Some(panel) = &mut app.appearance.panel {
                panel.notice = error.into();
            }
        }
    }
    invalidate(hwnd);
}

fn input(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    app.appearance.panel.as_ref()?;
    match msg {
        0x100 => {
            accessibility::product_focus();
            match wp {
                0x1b => select(hwnd, app, Action::Cancel),
                9 => {
                    // SAFETY: modifier state of this focused window's event.
                    app.appearance.advance(unsafe { GetKeyState(16) < 0 });
                    invalidate(hwnd);
                }
                13 | 32 => {
                    let action = app.appearance.panel.as_ref()?.focus;
                    select(hwnd, app, action);
                }
                0x25 | 0x27 => {
                    if let Some(action) = app.appearance.panel.as_ref()?.focus.adjacent(wp == 0x25)
                    {
                        select(hwnd, app, action);
                    }
                }
                _ => {}
            }
            Some(0)
        }
        0x201 => {
            accessibility::product_focus();
            let x = (lp as u16) as i16 as i32;
            let y = ((lp >> 16) as u16) as i16 as i32;
            if let Some(action) = app_layout(hwnd, app).appearance_hit(x, y) {
                select(hwnd, app, action);
            }
            Some(0)
        }
        0x101..=0x103 | 0x200 | 0x202..=0x20e => Some(0),
        _ => None,
    }
}

pub(super) fn route(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    if matches!(msg, 0x15 | 0x1a | 0x31a) {
        // WM_SETTINGCHANGE can have NULL lParam. Re-read every appearance
        // parameter used here without dereferencing or filtering that pointer.
        FIXTURE.set(0);
        if system::refresh() {
            app.cache = canvas::Cache::default();
        }
        invalidate(hwnd);
        // Allow other native/default handlers to consume their own settings.
        return None;
    }
    if msg != CI || !app.ci {
        return input(hwnd, app, msg, wp, lp);
    }
    Some(match wp {
        0 => 1,
        1 if !app.state.busy() => {
            let palette = match lp {
                0 => system::observe(),
                1 => Palette::System(DARK),
                2 => Palette::System(LIGHT),
                _ => return Some(-1),
            };
            system::fixture(palette);
            FIXTURE.set(lp as u8);
            app.cache = canvas::Cache::default();
            invalidate(hwnd);
            1
        }
        2 => isize::from(FIXTURE.get()),
        3 => isize::from(system::current().high_contrast()),
        10..=16 => {
            let palette = system::current();
            let roles = [
                Role::Background,
                Role::Text,
                Role::Button,
                Role::ButtonText,
                Role::DisabledText,
                Role::Selection,
                Role::SelectionText,
            ];
            let neon = [
                canvas::BG,
                canvas::WHITE,
                canvas::SURFACE,
                canvas::WHITE,
                canvas::MUTED,
                canvas::CYAN,
                canvas::BG,
            ];
            palette.color(roles[wp - 10], neon[wp - 10]) as isize
        }
        20 => system::read().high_contrast.map_or(-1, isize::from),
        21..=27 => color(system::read().colors, wp - 21),
        31 => isize::from(app.appearance.applied.text_scale.percent()),
        32 => isize::from(app_layout(hwnd, app).text_percent()),
        33 => isize::from(app_layout(hwnd, app).text_scope()),
        34 => app
            .appearance
            .panel
            .as_ref()
            .map_or(0, |p| isize::from(p.editor.draft.text_scale.percent())),
        35 => isize::from(app.appearance.panel.is_some()),
        36 => isize::from(
            app.appearance
                .panel
                .as_ref()
                .is_some_and(|p| p.editor.dirty()),
        ),
        37 => isize::from(
            app.appearance.applied.navigation == crate::appearance_settings::Navigation::Compact,
        ),
        38 => app.appearance.panel.as_ref().map_or(-1, |panel| {
            isize::from(
                panel.editor.draft.navigation == crate::appearance_settings::Navigation::Compact,
            )
        }),
        40 => isize::from(
            app.cache
                .write_text_layout(&app_layout(hwnd, app))
                .is_some(),
        ),
        41 => app.appearance.applied.motion as isize,
        42 => app
            .appearance
            .panel
            .as_ref()
            .map_or(-1, |panel| panel.editor.draft.motion as isize),
        43 => system::client_area_animation().map_or(-1, isize::from),
        44 => isize::from(canvas::overlay::decorative_motion(app)),
        45 => system::read().client_area_animation.map_or(-1, isize::from),
        _ => -1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn appearance_fixture_palettes_keep_background_text_and_selection_distinct() {
        for palette in [DARK, LIGHT] {
            assert_ne!(palette.window, palette.window_text);
            assert_ne!(palette.window, palette.highlight);
            assert_ne!(palette.highlight, palette.highlight_text);
            assert_ne!(palette.window, palette.disabled);
        }
    }
}
