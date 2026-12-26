//! Read-only Windows appearance observation. No system setting is changed.
use super::{Palette, SystemColors};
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
    pub client_area_animation: Option<bool>,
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
    let mut animation = 0_i32;
    // SAFETY: SPI_GETCLIENTAREAANIMATION reads a BOOL through pvParam. Both
    // uiParam and flags are zero; this never changes the Windows preference.
    let animation_ok =
        unsafe { SystemParametersInfoW(0x1042, 0, (&raw mut animation).cast(), 0) != 0 };
    // SAFETY: documented COLOR_* values; no allocation or handle ownership.
    let color = |index| rgb(unsafe { GetSysColor(index) });
    Observation {
        high_contrast: ok.then_some(value.flags & 1 != 0),
        client_area_animation: animation_ok.then_some(animation != 0),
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

pub fn observe() -> Palette {
    let observation = read();
    Palette::observed(observation.high_contrast, observation.colors)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Observed {
    palette: Palette,
    animation: Option<bool>,
}
impl From<Observation> for Observed {
    fn from(value: Observation) -> Self {
        Self {
            palette: Palette::observed(value.high_contrast, value.colors),
            animation: value.client_area_animation,
        }
    }
}

thread_local! {
    // The owner thread observes once at first use; no SPI call per frame.
    static CURRENT: Cell<Observed> = Cell::new(read().into());
}

pub fn current() -> Palette {
    CURRENT.get().palette
}

pub fn client_area_animation() -> Option<bool> {
    CURRENT.get().animation
}

fn publish(observation: Observation) -> bool {
    let value = observation.into();
    CURRENT.replace(value) != value
}

/// Call on WM_SETTINGCHANGE, WM_SYSCOLORCHANGE and WM_THEMECHANGED. The caller
/// invalidates its own cached surface when this returns true.
pub fn refresh() -> bool {
    publish(read())
}

/// The native proof's caller must first require an owned --ci window. This
/// changes only this thread's presentation snapshot, never a Windows setting.
#[doc(hidden)]
pub fn fixture(palette: Palette) {
    CURRENT.set(Observed {
        palette,
        ..CURRENT.get()
    });
}

#[cfg(test)]
fn scoped_observation<T>(value: Observed, work: impl FnOnce() -> T) -> T {
    struct Restore(Observed);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.set(self.0);
        }
    }
    let _restore = Restore(CURRENT.replace(value));
    work()
}

#[cfg(test)]
pub fn scoped<T>(palette: Palette, work: impl FnOnce() -> T) -> T {
    scoped_observation(
        Observed {
            palette,
            ..CURRENT.get()
        },
        work,
    )
}

#[cfg(test)]
pub fn scoped_animation<T>(animation: Option<bool>, work: impl FnOnce() -> T) -> T {
    scoped_observation(
        Observed {
            animation,
            ..CURRENT.get()
        },
        work,
    )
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

    #[test]
    fn appearance_animation_refresh_detects_preference_and_failed_read_without_palette_change() {
        let original = CURRENT.get();
        let observation = read();
        scoped_observation(observation.into(), || {
            for animation in [Some(true), Some(false), None, Some(true)] {
                let before = CURRENT.get();
                let changed = publish(Observation {
                    client_area_animation: animation,
                    ..observation
                });
                assert_eq!(changed, before.animation != animation);
                assert_eq!(current(), before.palette);
                assert_eq!(client_area_animation(), animation);
                assert!(!publish(Observation {
                    client_area_animation: animation,
                    ..observation
                }));
            }
        });
        assert_eq!(CURRENT.get(), original);
        let _ = std::panic::catch_unwind(|| {
            scoped_animation(None, || panic!("restore failed observation"));
        });
        assert_eq!(CURRENT.get(), original);
    }
}
