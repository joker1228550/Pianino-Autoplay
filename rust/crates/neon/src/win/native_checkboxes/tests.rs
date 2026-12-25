use super::*;
use crate::layer::Dib;
use crate::win::{CreateWindowExW, GetModuleHandleW, ShowWindow, wide};
use std::{fs, io::Write, path::PathBuf};

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn EnableWindow(hwnd: Handle, enabled: i32) -> i32;
    fn SetFocus(hwnd: Handle) -> Handle;
    fn SetActiveWindow(hwnd: Handle) -> Handle;
}
#[link(name = "comctl32")]
unsafe extern "system" {
    fn GetWindowSubclass(hwnd: Handle, proc: Subclass, id: usize, data: *mut usize) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetTextColor(dc: Handle) -> u32;
    fn GetBkMode(dc: Handle) -> i32;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        out: u32,
        clip: u32,
        quality: u32,
        family: u32,
        face: *const u16,
    ) -> Handle;
}

struct Controls {
    parent: Handle,
    checkbox: Handle,
    ordinary_button: Handle,
    font: Handle,
    size: [i32; 2],
    _guard: std::sync::MutexGuard<'static, ()>,
}
impl Controls {
    fn new(scale: i32) -> Self {
        let guard = crate::win::NATIVE_HWND_TEST_GUARD
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let px = |value| value * scale / 96;
        let size = [px(440), px(28)];
        let parent = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Owned native checkbox fixture").as_ptr(),
                0x00cf0000,
                40,
                40,
                size[0] + 50,
                size[1] + 100,
                0,
                0,
                GetModuleHandleW(std::ptr::null()),
                0,
            )
        };
        assert_ne!(parent, 0);
        let child = |style: u32, id: usize| unsafe {
            CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                wide("Подбирать интервалы автоматически").as_ptr(),
                0x50010000 | style,
                0,
                0,
                size[0],
                size[1],
                parent,
                id,
                GetModuleHandleW(std::ptr::null()),
                0,
            )
        };
        let checkbox = child(3, 1001);
        let ordinary_button = child(0, 1002);
        assert_ne!(checkbox, 0);
        assert_ne!(ordinary_button, 0);
        let font = unsafe {
            CreateFontW(
                -px(14),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            )
        };
        assert_ne!(font, 0);
        unsafe {
            SendMessageW(checkbox, 0x30, font, 1);
            ShowWindow(ordinary_button, 0);
            ShowWindow(parent, 4);
            SetActiveWindow(parent);
            SetFocus(parent);
        }
        refresh(parent, false);
        Self {
            parent,
            checkbox,
            ordinary_button,
            font,
            size,
            _guard: guard,
        }
    }
    fn render(&self) -> Vec<u32> {
        let mut dib = Dib::new(self.size).unwrap();
        let dc = dib.context();
        let saved_color = unsafe { SetTextColor(dc, 0x123456) };
        let saved_mode = unsafe { SetBkMode(dc, 2) };
        unsafe { SendMessageW(self.checkbox, 0x318, dc, 0) };
        assert_eq!(unsafe { GetTextColor(dc) }, 0x123456);
        assert_eq!(unsafe { GetBkMode(dc) }, 2);
        unsafe {
            SetTextColor(dc, saved_color);
            SetBkMode(dc, saved_mode);
        }
        dib.pixels_mut().iter().map(|p| p & 0xffffff).collect()
    }
    fn proof(&self, scale: i32, state: &str, pixels: &[u32]) {
        let Some(root) = std::env::var_os("PIANINO_NATIVE_CHECKBOX_PROOF_DIR") else {
            return;
        };
        let root = PathBuf::from(root).join(if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        });
        fs::create_dir_all(&root).unwrap();
        let path = root.join(format!("checkbox-{scale}-{state}.bgra"));
        let mut file = fs::File::create_new(path).unwrap();
        for pixel in pixels {
            file.write_all(&pixel.to_le_bytes()).unwrap();
        }
    }
}
impl Drop for Controls {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.parent);
            DeleteObject(self.font);
        }
    }
}

#[test]
fn native_checkboxes_keep_button_semantics_and_flat_disabled_paint_at_four_font_scales() {
    for scale in [96, 120, 144, 192] {
        let controls = Controls::new(scale);
        let mut data = usize::MAX;
        unsafe {
            assert_eq!(
                GetWindowSubclass(controls.checkbox, checkbox_proc, SUBCLASS_ID, &mut data),
                1
            );
            assert_eq!(data, 0);
            assert_eq!(
                GetWindowSubclass(
                    controls.ordinary_button,
                    checkbox_proc,
                    SUBCLASS_ID,
                    &mut data
                ),
                0
            );
            assert_eq!(GetWindowLongPtrW(controls.checkbox, -16) as u32 & 0xf, 3);
            assert_eq!(SendMessageW(controls.checkbox, 0xf0, 0, 0), 0);
        }
        let unchecked = controls.render();
        assert_eq!(unchecked[0], BG);
        assert!(unchecked.iter().filter(|pixel| **pixel != BG).count() > 80);
        controls.proof(scale, "unchecked", &unchecked);
        // Use the real native auto-checkbox command, not a private theme setter.
        unsafe {
            SendMessageW(controls.checkbox, 0xf5, 0, 0);
            SetFocus(controls.parent);
        }
        assert_eq!(unsafe { SendMessageW(controls.checkbox, 0xf0, 0, 0) }, 1);
        let checked = controls.render();
        assert_ne!(checked, unchecked);
        controls.proof(scale, "checked", &checked);
        unsafe { SendMessageW(controls.checkbox, 0xf3, 1, 0) };
        let pressed = controls.render();
        assert_ne!(pressed, checked);
        controls.proof(scale, "pressed", &pressed);
        unsafe {
            SendMessageW(controls.checkbox, 0xf3, 0, 0);
            ShowWindow(controls.parent, 4);
            SetActiveWindow(controls.parent);
            SetFocus(controls.checkbox);
        }
        let focus = controls.render();
        assert_ne!(focus, checked);
        controls.proof(scale, "focused", &focus);
        unsafe { EnableWindow(controls.checkbox, 0) };
        let disabled = controls.render();
        assert_ne!(disabled, checked);
        assert_eq!(unsafe { SendMessageW(controls.checkbox, 0xf0, 0, 0) }, 1);
        // Classic DrawState's white embossed offset must not reappear in the
        // caption. Single-pass muted text may only blend between BG and MUTED.
        let caption_start = 40 * scale as usize / 96;
        let width = controls.size[0] as usize;
        let mut text_pixels = 0;
        for row in disabled.chunks_exact(width) {
            for &pixel in &row[caption_start..] {
                if pixel != BG {
                    text_pixels += 1;
                }
                for shift in [0, 8, 16] {
                    assert!(((pixel >> shift) & 255) <= ((MUTED >> shift) & 255));
                }
            }
        }
        assert!(text_pixels > 30);
        controls.proof(scale, "disabled", &disabled);
        unsafe {
            EnableWindow(controls.checkbox, 1);
            SetFocus(controls.parent);
        }
        assert_eq!(controls.render(), checked);
    }
}

#[test]
fn high_contrast_branch_delegates_to_the_unchanged_system_button_renderer() {
    let controls = Controls::new(96);
    unsafe { SendMessageW(controls.checkbox, 0xf1, 1, 0) };
    refresh(controls.parent, true);
    let mut data = 0;
    unsafe {
        assert_eq!(
            GetWindowSubclass(controls.checkbox, checkbox_proc, SUBCLASS_ID, &mut data),
            1
        );
        assert_eq!(data, 1);
    }
    // This tests delegation, not the OS high-contrast setting. Never change
    // that user setting as part of CI. Native paint can change HDC state, so
    // compare pixels directly rather than imposing the Neon HDC contract.
    let system_pixels = || {
        let mut dib = Dib::new(controls.size).unwrap();
        unsafe { SendMessageW(controls.checkbox, 0x318, dib.context(), 0) };
        dib.pixels_mut()
            .iter()
            .map(|p| p & 0xffffff)
            .collect::<Vec<_>>()
    };
    let delegated = system_pixels();
    unsafe {
        assert_ne!(
            RemoveWindowSubclass(controls.checkbox, checkbox_proc, SUBCLASS_ID),
            0
        )
    };
    assert_eq!(system_pixels(), delegated);
    refresh(controls.parent, false);
    assert_eq!(unsafe { SendMessageW(controls.checkbox, 0xf0, 0, 0) }, 1);
    assert_ne!(controls.render(), delegated);
}

#[test]
fn shared_native_button_keeps_neon_palette_and_smooth_corners() {
    for (width, height) in [(92, 26), (115, 33), (138, 39), (184, 52), (368, 104)] {
        let mut ordinary = vec![BG; (width * height) as usize];
        let mut focused = ordinary.clone();
        let colors = [BG, SURFACE, CYAN];
        button_layers(&mut ordinary, (width, height), [SURFACE, CYAN], false);
        button_layers(&mut focused, (width, height), [SURFACE, CYAN], true);
        assert_eq!(ordinary[0], BG);
        assert_eq!(ordinary[(height / 2 * width + width / 2) as usize], SURFACE);
        assert_eq!(focused[(height / 2 * width + width / 2) as usize], SURFACE);
        assert!(ordinary.iter().any(|p| !colors.contains(p)));
        assert!(ordinary.contains(&CYAN));
        assert_ne!(ordinary, focused);
        assert_eq!(ordinary[(width * height - 1) as usize], BG);
    }
}

#[test]
fn native_dropdown_preserves_selection_keyboard_popup_and_system_fallback() {
    for scale in [96, 120, 144, 192] {
        let controls = Controls::new(scale);
        let px = |v: i32| v * scale / 96;
        let combo = unsafe {
            ShowWindow(controls.checkbox, 0);
            CreateWindowExW(
                0,
                wide("COMBOBOX").as_ptr(),
                wide("").as_ptr(),
                0x50210003,
                0,
                0,
                px(160),
                px(180),
                controls.parent,
                1003,
                GetModuleHandleW(std::ptr::null()),
                0,
            )
        };
        assert_ne!(combo, 0);
        unsafe {
            SendMessageW(combo, 0x30, controls.font, 1);
            for label in ["-1 октава", "Без переноса", "+1 октава"] {
                assert!(SendMessageW(combo, 0x143, 0, wide(label).as_ptr() as isize) >= 0);
            }
            assert_eq!(SendMessageW(combo, 0x14e, 1, 0), 1);
        }
        refresh(controls.parent, false);
        let mut data = usize::MAX;
        unsafe {
            assert_eq!(
                GetWindowSubclass(combo, combo_proc, COMBO_SUBCLASS_ID, &mut data),
                1
            );
            assert_eq!(data, 0);
        }
        let (rect, info) = combo_geometry(combo).expect("actual dropdown geometry");
        let render = || {
            let mut dib = Dib::new([rect.r, rect.b]).unwrap();
            let dc = dib.context();
            unsafe {
                SetTextColor(dc, 0x123456);
                SetBkMode(dc, 2);
                SendMessageW(combo, 0x318, dc, 0);
            }
            assert_eq!(unsafe { GetTextColor(dc) }, 0x123456);
            assert_eq!(unsafe { GetBkMode(dc) }, 2);
            dib.pixels_mut()
                .iter()
                .map(|v| v & 0xffffff)
                .collect::<Vec<_>>()
        };
        let normal = render();
        let arrow = |image: &[u32]| {
            (info.button.t..info.button.b)
                .flat_map(|y| {
                    let left = (y * rect.r + info.button.l) as usize;
                    let right = (y * rect.r + info.button.r) as usize;
                    image[left..right].iter().copied()
                })
                .collect::<Vec<_>>()
        };
        let icon = arrow(&normal);
        assert!(icon.contains(&CYAN));
        assert!(icon.contains(&SURFACE));
        assert!(!icon.contains(&0xffffff));
        assert!(
            icon.iter()
                .any(|v| ![BG, BORDER, SURFACE, CYAN].contains(v))
        );
        unsafe {
            SetFocus(combo);
            SendMessageW(combo, 0x100, 0x28, 1);
            SendMessageW(combo, 0x101, 0x28, 1);
        }
        assert_eq!(unsafe { SendMessageW(combo, 0x147, 0, 0) }, 2);
        assert_ne!(render(), normal);
        unsafe { SendMessageW(combo, 0x14f, 1, 0) };
        assert_ne!(unsafe { SendMessageW(combo, 0x157, 0, 0) }, 0);
        assert_ne!(arrow(&render()), icon);
        unsafe {
            SendMessageW(combo, 0x14f, 0, 0);
            EnableWindow(combo, 0);
        }
        assert_eq!(unsafe { SendMessageW(combo, 0x157, 0, 0) }, 0);
        assert_eq!(unsafe { SendMessageW(combo, 0x147, 0, 0) }, 2);
        let disabled = render();
        assert!(!arrow(&disabled).contains(&CYAN));
        assert!(arrow(&disabled).contains(&MUTED));
        refresh(controls.parent, true);
        let system = || {
            let mut dib = Dib::new([rect.r, rect.b]).unwrap();
            unsafe { SendMessageW(combo, 0x318, dib.context(), 0) };
            dib.pixels_mut()
                .iter()
                .map(|v| v & 0xffffff)
                .collect::<Vec<_>>()
        };
        let delegated = system();
        unsafe {
            assert_ne!(
                RemoveWindowSubclass(combo, combo_proc, COMBO_SUBCLASS_ID),
                0
            )
        };
        assert_eq!(system(), delegated);
    }
}

fn legacy_button_tile(
    pixels: &mut Vec<u32>,
    size: (i32, i32),
    colors: [u32; 3],
    focus: bool,
) {
    let count = (size.0 * size.1) as usize;
    pixels.resize(count, colors[0]);
    // Retain both clears from the immediately preceding native renderer.
    pixels.fill(colors[0]);
    pixels.fill(colors[0]);
    button_layers(pixels, size, [colors[1], colors[2]], focus);
}

fn current_button_tile(
    pixels: &mut Vec<u32>,
    size: (i32, i32),
    colors: [u32; 3],
    focus: bool,
) {
    assert!(reset_tile(pixels, (size.0 * size.1) as usize, colors[0]));
    button_layers(pixels, size, [colors[1], colors[2]], focus);
}

#[test]
fn native_tile_reuse_clears_every_pixel_and_keeps_exact_rounded_layers() {
    let mut old = Vec::new();
    let mut new = Vec::new();
    for i in 0..128 {
        let size = [(92, 26), (880, 64), (115, 33), (368, 104), (24, 16)][i % 5];
        let colors = [
            [BG, SURFACE, CYAN],
            [SURFACE, BG, MUTED],
            [BORDER, CYAN, SURFACE],
        ][i % 3];
        // Alternating grow/shrink, backing colors and focus; start from
        // poisoned contents to make stale corners and alpha bytes visible.
        old.fill(0xdeadbeef);
        new.fill(0xdeadbeef);
        legacy_button_tile(&mut old, size, colors, i % 2 == 0);
        current_button_tile(&mut new, size, colors, i % 2 == 0);
        assert_eq!(new, old);
        assert_eq!(new[0], colors[0]);
    }
    let mut scratch = vec![0xdeadbeef; 64];
    for (size, color) in [(16, BG), (256, CYAN), (1, MUTED), (512, SURFACE)] {
        assert!(reset_tile(&mut scratch, size, color));
        assert_eq!(scratch, vec![color; size]);
        scratch.fill(0xdeadbeef);
    }
}

#[test]
#[ignore = "paired release-mode component measurement, not a latency gate"]
fn measure_native_tile_clear_pairs() {
    use std::{hint::black_box, time::Instant};
    let run = |size, previous: bool| {
        let mut pixels = Vec::new();
        let start = Instant::now();
        for i in 0..120 {
            let colors = if i % 2 == 0 {
                [BG, SURFACE, CYAN]
            } else {
                [SURFACE, BG, MUTED]
            };
            if previous {
                legacy_button_tile(&mut pixels, size, colors, i % 3 == 0);
            } else {
                current_button_tile(&mut pixels, size, colors, i % 3 == 0);
            }
            black_box(&pixels);
        }
        (start.elapsed().as_nanos(), pixels)
    };
    for size in [(160, 28), (440, 32), (880, 64)] {
        for pair in 0..5 {
            let (old, new) = if pair % 2 == 0 {
                (run(size, true), run(size, false))
            } else {
                let new = run(size, false);
                (run(size, true), new)
            };
            assert_eq!(old.1, new.1);
            println!(
                "PN_NATIVE_TILE_PAIR width={} height={} pair={} old_ns={} new_ns={} exact=true",
                size.0, size.1, pair, old.0, new.0
            );
        }
    }
}
