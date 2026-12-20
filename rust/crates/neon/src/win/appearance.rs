//! System colour changes affect presentation, never the current document or
//! transport. The bounded fixture message is available only in an owned --ci
//! window; it cannot set or save an operating-system preference.
use super::*;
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

pub(super) fn route(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    if matches!(msg, 0x15 | 0x1a | 0x31a) {
        FIXTURE.set(0);
        if system::refresh() {
            app.cache = canvas::Cache::default();
        }
        invalidate(hwnd);
        // Allow other native/default handlers to consume their own settings.
        return None;
    }
    if msg != CI || !app.ci {
        return None;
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
