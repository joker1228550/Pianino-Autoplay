use super::*;
use crate::win::data::fixture;

#[test]
fn compact_and_wide_data_geometry_separates_review_confirmation_and_list() {
    for dpi in [96, 120, 144, 192] {
        for (w, h, visible) in [(850, 500, 2), (864, 520, 3), (880, 520, 3), (1280, 720, 10)] {
            let size = |value| value * dpi as i32 / 96;
            let layout = Layout::new(size(w), size(h), dpi);
            assert_eq!(layout.data_visible_rows(), visible);
            let panel = fixture(Mode::LegacyPortable, Stage::Confirm);
            let controls = [
                Hit::Native,
                Hit::Legacy,
                Hit::Path,
                Hit::Contents,
                Hit::Related,
                Hit::Search,
                Hit::Up,
                Hit::Down,
                Hit::Back,
                Hit::Cancel,
                Hit::Confirm,
                Hit::Primary,
            ];
            for (i, &hit) in controls.iter().enumerate() {
                let [l, t, width, height] = layout.data_rect(hit);
                assert!(l >= 0 && t >= 64 && l + width <= w && t + height <= h);
                let actual =
                    layout.data_hit(&panel, layout.px(l + width / 2), layout.px(t + height / 2));
                assert_eq!(actual, panel.enabled(hit, visible).then_some(hit));
                for &other in controls.iter().skip(i + 1) {
                    let [x, y, ow, oh] = layout.data_rect(other);
                    assert!(
                        l >= x + ow || x >= l + width || t >= y + oh || y >= t + height,
                        "{hit:?} overlaps {other:?}"
                    );
                }
            }
            assert!(TABLE_TOP + visible as i32 * ROW <= h - 196);
            let [x, y, width, height] = layout.data_rect(Hit::Primary);
            assert_eq!(
                layout.data_hit(&panel, layout.px(x + width / 2), layout.px(y + height / 2)),
                None
            );
            for row in 0..2 {
                assert_eq!(
                    layout.data_hit(
                        &panel,
                        layout.px(160),
                        layout.px(TABLE_TOP + row * ROW + 14)
                    ),
                    Some(Hit::Row(row as usize))
                );
            }
        }
    }
}

#[test]
fn native_data_renderer_covers_long_paths_review_partial_and_error_without_overlap() {
    for (w, h, dpi, mode, stage) in [
        (850, 500, 96, Mode::LegacyPortable, Stage::Confirm),
        (880, 520, 96, Mode::Native, Stage::Idle),
        (880, 520, 96, Mode::LegacyPortable, Stage::Review),
        (1100, 650, 120, Mode::LegacyPortable, Stage::Confirm),
        (1280, 720, 96, Mode::LegacyPortable, Stage::Result),
        (880, 520, 96, Mode::LegacyPortable, Stage::Error),
    ] {
        let layout = Layout::new(w, h, dpi);
        let mut surface = Surface::new((w, h)).expect("shared native DIB");
        let panel = fixture(mode, stage);
        {
            let mut canvas = Canvas {
                dc: surface.bitmap.context(),
                layout: &layout,
                bitmap: &mut surface.bitmap,
                letters: &mut surface.letters,
                palette: Palette::Neon,
            };
            canvas.bar(0, 0, layout.w, layout.h, BG);
            canvas.data(&panel);
            if let Some(error) = &panel.error {
                let text =
                    format!("{error} Повторный запуск возможен только после нового расчёта.");
                let wrapped = canvas.data_error_lines(&text, layout.w - 80);
                assert!(
                    wrapped.len() <= 4,
                    "bounded error must be readable without a hidden tail"
                );
                // Wrapping normalizes whitespace; every word, including the
                // final recovery instruction, must remain in the same order.
                let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
                assert_eq!(wrapped.join(" "), normalized);
            }
        }
        let pixels = surface.bitmap.pixels_mut();
        assert!(
            pixels
                .iter()
                .filter(|&&pixel| pixel & 0xffffff != BG)
                .count()
                > 15_000
        );
        assert!(
            pixels
                .iter()
                .filter(|&&pixel| pixel & 0xffffff == CYAN)
                .count()
                > 100
        );
        let footer = (layout.px(layout.h - 58) as usize) * w as usize;
        assert!(
            pixels[footer..]
                .iter()
                .filter(|&&pixel| pixel & 0xffffff != BG)
                .count()
                > 1000
        );
    }
}

#[test]
fn linked_data_actions_share_visible_compact_geometry_and_never_hit_hidden_rows() {
    for dpi in [96, 120, 144, 192] {
        for (w, h) in [(850, 500), (880, 520), (1280, 720)] {
            let layout = Layout::new(w * dpi as i32 / 96, h * dpi as i32 / 96, dpi);
            for menu in [Menu::Related, Menu::Browser] {
                let mut panel = fixture(Mode::LegacyPortable, Stage::Idle);
                panel.menu = menu;
                for &hit in menu.actions().iter().chain(std::iter::once(&Hit::Back)) {
                    let rect = layout.accessible_data_rect(hit, 0);
                    assert!(rect.x >= 0. && rect.y >= layout.px(64) as f64);
                    assert_eq!(
                        layout.data_hit(
                            &panel,
                            (rect.x + rect.width / 2.) as i32,
                            (rect.y + rect.height / 2.) as i32
                        ),
                        Some(hit)
                    );
                    assert!(rect.y + rect.height <= layout.px(h) as f64);
                }
                assert!(!panel.enabled(Hit::List, layout.data_visible_rows()));
                assert!(!panel.enabled(Hit::Confirm, layout.data_visible_rows()));
                assert!(!panel.enabled(Hit::Primary, layout.data_visible_rows()));
            }
        }
    }
}
