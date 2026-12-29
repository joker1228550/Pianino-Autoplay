//! Read-only Windows appearance observation. No system setting is changed.
use super::{Palette, SystemColors, decorative_motion_allowed};
use std::{cell::Cell, ffi::c_void, mem::size_of};

#[repr(C)]
struct HighContrast {
    size: u32,
    flags: u32,
    scheme: *mut u16,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SystemParametersInfoW(action: u32, param: u32, data: *mut c_void, flags: u32) -> i32;
    fn GetSysColor(index: i32) -> u32;
}

fn rgb(colorref: u32) -> u32 {
    ((colorref & 255) << 16) | (colorref & 0xff00) | ((colorref >> 16) & 255)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    pub high_contrast: Option<bool>,
    pub colors: SystemColors,
}

pub fn read() -> Observation {
    let mut value = HighContrast {
        size: size_of::<HighContrast>() as u32,
        flags: 0,
        scheme: std::ptr::null_mut(),
    };
    // SAFETY: SPI_GETHIGHCONTRAST reads into the supplied initialized
    // HIGHCONTRASTW. Its borrowed scheme pointer is neither read nor retained.
    let ok = unsafe { SystemParametersInfoW(0x42, value.size, (&raw mut value).cast(), 0) != 0 };
    // SAFETY: documented COLOR_* values; no allocation or handle ownership.
    let color = |index| rgb(unsafe { GetSysColor(index) });
    Observation {
        high_contrast: ok.then_some(value.flags & 1 != 0),
        colors: SystemColors {
            window: color(5),
            window_text: color(8),
            button: color(15),
            button_text: color(18),
            disabled: color(17),
            highlight: color(13),
            highlight_text: color(14),
        },
    }
}

/// Read-only accessibility preference. Unknown means no decorative animation.
pub fn animations_enabled() -> bool {
    let mut enabled: i32 = 0;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes a Win32 BOOL.
    (unsafe { SystemParametersInfoW(0x1042, 0, (&raw mut enabled).cast(), 0) != 0 }) && enabled != 0
}

pub fn observe() -> Palette {
    let observation = read();
    Palette::observed(observation.high_contrast, observation.colors)
}

thread_local! {
    // The owner thread observes once at first use; no SPI call per frame.
    static CURRENT: Cell<Palette> = Cell::new(observe());
    static WINDOWS_MOTION: Cell<bool> = Cell::new(animations_enabled());
    static APPLICATION_REDUCED: Cell<bool> = const { Cell::new(false) };
}

pub fn current() -> Palette {
    CURRENT.get()
}

/// Call on WM_SETTINGCHANGE, WM_SYSCOLORCHANGE and WM_THEMECHANGED. The caller
/// invalidates its own cached surface when this returns true.
pub fn refresh() -> bool {
    let value = observe();
    let animations = animations_enabled();
    let palette_changed = CURRENT.replace(value) != value;
    let motion_changed = WINDOWS_MOTION.replace(animations) != animations;
    palette_changed || motion_changed
}

/// GUI-owner-only explicit preference; no system or HUD settings are changed.
pub fn set_application_reduced_motion(reduced: bool) {
    APPLICATION_REDUCED.set(reduced);
}

pub fn motion_allowed() -> bool {
    decorative_motion_allowed(
        APPLICATION_REDUCED.get(),
        WINDOWS_MOTION.get(),
        current().high_contrast(),
    )
}

/// The native proof's caller must first require an owned --ci window. This
/// changes only this thread's presentation snapshot, never a Windows setting.
#[doc(hidden)]
pub fn fixture(palette: Palette) {
    CURRENT.set(palette);
}

#[cfg(test)]
pub fn scoped<T>(palette: Palette, work: impl FnOnce() -> T) -> T {
    struct Restore(Palette);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.set(self.0);
        }
    }
    let _restore = Restore(CURRENT.replace(palette));
    work()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_system_colourref_conversion_and_scoped_restore() {
        assert_eq!(rgb(0x00123456), 0x563412);
        assert_eq!(rgb(0xffaabbcc), 0xccbbaa);
        let before = current();
        let _ = std::panic::catch_unwind(|| {
            scoped(Palette::Neon, || {
                assert_eq!(current(), Palette::Neon);
                panic!("fixture unwind");
            })
        });
        assert_eq!(current(), before);
    }
}
