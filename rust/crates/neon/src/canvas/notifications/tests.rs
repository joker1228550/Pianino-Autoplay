use super::*;
use pianino_neon::notifications::{Center, Context, Event};

fn populated() -> CenterView {
    let mut center = Center::new(Preferences {
        history_mask: 255,
        ..Preferences::default()
    });
    for i in 0..12 {
        let mut event = Event::new(
            Category::Results,
            "Библиотека",
            format!(
                "Композиция {i}: результат сохранён. Подробности остаются доступны при отключённых всплывающих сообщениях. ОченьДлинноеНазваниеБезПробеловИБезПотериСимволов{}",
                "Я".repeat(80)
            ),
        );
        event.action = Some(Action::OpenLibrary);
        center.record(
            event,
            Context {
                now_ms: i * 100,
                foreground: false,
                performing: false,
            },
        );
    }
    let mut view = CenterView::new();
    view.entries = center.entries().iter().cloned().collect();
    view.selected = view.entries.first().map(|e| e.id);
    view.unread = center.unread();
    view
}

#[test]
fn geometry_keeps_all_settings_controls_disjoint_and_four_toasts_off_transport() {
    for dpi in [96, 120, 144, 192] {
        for [w, h] in [[560, 490], [800, 620]] {
            let scale = dpi as f32 / 96.;
            let g = Geometry::panel(
                (w as f32 * scale).round() as i32,
                (h as f32 * scale).round() as i32,
                dpi,
            )
            .unwrap();
            let model = Model::Settings(SettingsView::new(Preferences::default(), true, None));
            let controls = g.controls(&model);
            assert_eq!(
                controls
                    .iter()
                    .filter(|c| matches!(c.hit, Hit::Popup(_)))
                    .count(),
                8
            );
            assert_eq!(
                controls
                    .iter()
                    .filter(|c| matches!(c.hit, Hit::History(_)))
                    .count(),
                8
            );
            for (i, control) in controls.iter().enumerate() {
                let [l, t, r, b] = g.pixels(control.rect);
                assert!(l >= 0 && t >= 0 && r <= g.width && b <= g.height);
                if control.enabled {
                    assert_eq!(g.hit(&model, (l + r) / 2, (t + b) / 2), Some(control.hit));
                }
                for other in controls.iter().skip(i + 1) {
                    let [ll, tt, rr, bb] = g.pixels(other.rect);
                    assert!(
                        l >= rr || ll >= r || t >= bb || tt >= b,
                        "{:?} overlaps {:?}",
                        control.hit,
                        other.hit
                    );
                }
            }
            assert!(g.scale >= scale - 0.002);
        }
        let owner = [-900, -200, 1100, 800];
        let main = Layout::new(owner[2], owner[3], dpi);
        for corner in Corner::ALL {
            let ([x, y, w, h], g) = Geometry::toast(dpi, owner, corner).unwrap();
            assert!(x >= owner[0] && x + w <= owner[0] + owner[2]);
            assert!(y >= owner[1] + main.px(64));
            assert!(y + h <= owner[1] + owner[3] - main.px(98));
            assert_eq!((g.w, g.h), (TOAST_WIDTH, TOAST_HEIGHT));
        }
    }
    assert!(Geometry::toast(96, [0, 0, 400, 180], Corner::TopRight).is_none());
}

#[test]
fn wrapping_preserves_long_russian_words_and_category_search() {
    let text = "ОченьДлинноеРусскоеНазваниеБезПробелов😀";
    let lines = wrap(text, |s| s.chars().count() <= 7);
    assert!(lines.iter().all(|s| s.chars().count() <= 7));
    assert_eq!(lines.join(""), text);
    assert!(matches(
        "ОБЛОЖКИ метаданные",
        Category::CoversMetadata.label()
    ));
    assert!(!matches("ошибки", Category::CoversMetadata.label()));
}

fn proof(name: &str, geometry: Geometry, dib: &mut Dib) {
    use std::{fs::OpenOptions, io::Write, path::PathBuf};
    let Some(root) = std::env::var_os("PIANINO_NOTIFICATIONS_PROOF_DIR").filter(|p| !p.is_empty())
    else {
        return;
    };
    assert!(geometry.width <= 1600 && geometry.height <= 1240);
    let root = PathBuf::from(root).join(if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    });
    std::fs::create_dir_all(&root).unwrap();
    let mut raw = Vec::new();
    for row in dib.pixels_mut().chunks_exact(geometry.width as usize) {
        raw.push(0);
        for &pixel in row {
            raw.extend([(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8]);
        }
    }
    let mut zlib = vec![0x78, 0x01];
    let count = raw.len().div_ceil(u16::MAX as usize);
    for (i, block) in raw.chunks(u16::MAX as usize).enumerate() {
        zlib.push(u8::from(i + 1 == count));
        let size = block.len() as u16;
        zlib.extend(size.to_le_bytes());
        zlib.extend((!size).to_le_bytes());
        zlib.extend(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend(((b << 16) | a).to_be_bytes());
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8; 4], body: &[u8]| {
        png.extend((body.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend(kind);
        png.extend(body);
        png.extend(pianino_midi::deflate::crc32(&png[start..]).to_be_bytes());
    };
    let mut header = Vec::from((geometry.width as u32).to_be_bytes());
    header.extend((geometry.height as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    chunk(b"IHDR", &header);
    chunk(b"IDAT", &zlib);
    chunk(b"IEND", &[]);
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(format!("{name}.png")))
        .unwrap()
        .write_all(&png)
        .unwrap();
}

#[test]
fn native_notification_painter_renders_bounded_center_settings_search_and_toast() {
    let mut painter = Painter::default();
    for (name, width, height, dpi, mut model) in [
        (
            "settings-compact-96",
            560,
            490,
            96,
            Model::Settings(SettingsView::new(Preferences::default(), true, None)),
        ),
        (
            "settings-compact-120",
            700,
            613,
            120,
            Model::Settings(SettingsView::new(Preferences::default(), true, None)),
        ),
        (
            "settings-search-96",
            800,
            620,
            96,
            Model::Settings(SettingsView {
                query: "ОБЛОЖКИ".into(),
                ..SettingsView::new(Preferences::default(), true, None)
            }),
        ),
        (
            "center-empty-96",
            560,
            490,
            96,
            Model::Center(CenterView::new()),
        ),
        (
            "center-details-96",
            800,
            620,
            96,
            Model::Center(populated()),
        ),
    ] {
        let g = Geometry::panel(width, height, dpi).unwrap();
        let mut dib = Dib::new([width, height]).unwrap();
        painter.prepare(g, &mut model);
        assert!(painter.paint(dib.context(), g, &model));
        assert_eq!(dib.pixels_mut()[0] & 0xffffff, BG);
        assert!(
            dib.pixels_mut()
                .iter()
                .filter(|p| **p & 0xffffff != BG)
                .count()
                > 1000
        );
        if let Model::Center(view) = &model
            && !view.entries.is_empty()
        {
            assert!(view.lines.len() > g.detail_rows());
        }
        proof(name, g, &mut dib);
    }
    let view = populated();
    let entry = &view.entries[0];
    let (_, g) = Geometry::toast(96, [0, 0, 880, 520], Corner::TopRight).unwrap();
    let mut dib = Dib::new([g.width, g.height]).unwrap();
    assert!(painter.toast(dib.context(), g, entry));
    assert_eq!(g.toast_hit(32, 120), Some(Hit::ToastOpen));
    assert_eq!(g.toast_hit(g.width - 24, 24), Some(Hit::ToastDismiss));
    proof("toast-96", g, &mut dib);
}
