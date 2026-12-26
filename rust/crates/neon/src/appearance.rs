//! Appearance is presentation state only. System high contrast is observed,
//! never persisted or changed; application text scale is an explicit choice.
//! Semantic roles let each caller retain its exact ordinary Neon colour.

pub mod raster;
pub mod reflow;
#[cfg(windows)]
pub mod system;

/// Decorative movement is an explicit presentation choice. A missing Windows
/// observation is not permission to animate; functional musical signals and
/// playback time never pass through this policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum MotionPreference {
    #[default]
    System = 0,
    Reduced = 1,
}
impl MotionPreference {
    pub const ALL: [Self; 2] = [Self::System, Self::Reduced];

    pub const fn from_byte(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::System),
            1 => Some(Self::Reduced),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "Учитывать Windows",
            Self::Reduced => "Меньше движения",
        }
    }

    pub const fn allows(self, system_animation: Option<bool>) -> bool {
        matches!(self, Self::System) && matches!(system_animation, Some(true))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum TextScale {
    #[default]
    Normal = 100,
    Large = 110,
    Larger = 125,
}

impl TextScale {
    pub const ALL: [Self; 3] = [Self::Normal, Self::Large, Self::Larger];

    pub const fn from_percent(value: u8) -> Option<Self> {
        match value {
            100 => Some(Self::Normal),
            110 => Some(Self::Large),
            125 => Some(Self::Larger),
            _ => None,
        }
    }

    pub const fn percent(self) -> u8 {
        self as u8
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "100%",
            Self::Large => "110%",
            Self::Larger => "125%",
        }
    }

    /// Scale a positive font height, rounding up once. This never changes DPI,
    /// hit rectangles, the application window or an unrelated HUD zoom.
    pub fn font_height(self, pixels: u32) -> Option<u32> {
        if pixels == 0 {
            return None;
        }
        u32::try_from((u64::from(pixels) * u64::from(self.percent())).div_ceil(100)).ok()
    }
}

/// RGB (0xRRGGBB), not Windows COLORREF. This value owns no OS resources.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemColors {
    pub window: u32,
    pub window_text: u32,
    pub button: u32,
    pub button_text: u32,
    pub disabled: u32,
    pub highlight: u32,
    pub highlight_text: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Background,
    Surface,
    Border,
    Text,
    SecondaryText,
    DisabledText,
    Button,
    ButtonText,
    Selection,
    SelectionText,
    Focus,
    Accent,
    LightKey,
    DarkKey,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Palette {
    #[default]
    Neon,
    System(SystemColors),
}

const fn brightness(rgb: u32) -> u32 {
    ((rgb >> 16) & 255) * 299 + ((rgb >> 8) & 255) * 587 + (rgb & 255) * 114
}

impl Palette {
    /// An unreadable accessibility setting must not silently force Neon.
    /// The adapter supplies the actual system colours in both system cases.
    pub const fn observed(high_contrast: Option<bool>, colors: SystemColors) -> Self {
        match high_contrast {
            Some(false) => Self::Neon,
            Some(true) | None => Self::System(colors),
        }
    }

    pub const fn high_contrast(self) -> bool {
        matches!(self, Self::System(_))
    }

    pub const fn color(self, role: Role, neon: u32) -> u32 {
        match self {
            Self::Neon => neon,
            Self::System(c) => match role {
                Role::Background | Role::Surface => c.window,
                Role::Text | Role::SecondaryText | Role::Border => c.window_text,
                Role::DisabledText => c.disabled,
                Role::Button => c.button,
                Role::ButtonText => c.button_text,
                Role::Selection | Role::Focus | Role::Accent => c.highlight,
                Role::SelectionText => c.highlight_text,
                Role::LightKey | Role::DarkKey => {
                    // Keep the keyboard's physical light/dark grouping even
                    // when the system window/background polarity changes.
                    let window_light = brightness(c.window) >= brightness(c.window_text);
                    if window_light == matches!(role, Role::LightKey) {
                        c.window
                    } else {
                        c.window_text
                    }
                }
            },
        }
    }

    pub const fn decoration(self) -> bool {
        !self.high_contrast()
    }

    /// Forced-colour text uses the matching system foreground on the actual
    /// backing surface. This also covers glyphs on selected rows and piano
    /// keys without assuming a black or white high-contrast theme. Images are
    /// never recoloured; this operation applies only to newly painted glyphs.
    pub const fn text_on(self, role: Role, neon: u32, backing: u32) -> u32 {
        match self {
            Self::Neon => neon,
            Self::System(c) => {
                if matches!(role, Role::DisabledText) {
                    return c.disabled;
                }
                let backing = backing & 0xffffff;
                if matches!(role, Role::ButtonText) && backing == c.button {
                    c.button_text
                } else if matches!(role, Role::SelectionText) && backing == c.highlight {
                    c.highlight_text
                } else if backing == c.window {
                    c.window_text
                } else if backing == c.highlight {
                    c.highlight_text
                } else if backing == c.button {
                    c.button_text
                } else if backing == c.window_text {
                    c.window
                } else {
                    self.color(role, neon)
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Appearance {
    pub palette: Palette,
    pub text_scale: TextScale,
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn appearance_default_preserves_every_neon_callers_colour() {
        let roles = [
            Role::Background,
            Role::Surface,
            Role::Border,
            Role::Text,
            Role::SecondaryText,
            Role::DisabledText,
            Role::Button,
            Role::ButtonText,
            Role::Selection,
            Role::SelectionText,
            Role::Focus,
            Role::Accent,
            Role::LightKey,
            Role::DarkKey,
        ];
        assert_eq!(Appearance::default().text_scale, TextScale::Normal);
        for role in roles {
            for color in [0, 0xffffff, 0x080914, 0x14162b, 0x44ffdf, 0x09182a] {
                assert_eq!(
                    Palette::observed(Some(false), DARK).color(role, color),
                    color
                );
            }
        }
        assert!(Palette::Neon.decoration());
    }

    #[test]
    fn appearance_observes_system_roles_and_does_not_assume_dark_background() {
        for c in [DARK, LIGHT] {
            for state in [Some(true), None] {
                let p = Palette::observed(state, c);
                assert_eq!(p.color(Role::Surface, 0x14162b), c.window);
                assert_eq!(p.color(Role::SecondaryText, 0xa7afd0), c.window_text);
                assert_eq!(p.color(Role::DisabledText, 0xa7afd0), c.disabled);
                assert_eq!(p.color(Role::Selection, 0x44ffdf), c.highlight);
                assert_eq!(p.color(Role::SelectionText, 0x09182a), c.highlight_text);
                assert_eq!(p.color(Role::Button, 0x14162b), c.button);
                assert_eq!(p.color(Role::ButtonText, 0xf3f6ff), c.button_text);
                assert!(!p.decoration());
                assert_eq!(p.text_on(Role::Text, 0x09182a, c.window), c.window_text);
                assert_eq!(
                    p.text_on(Role::Text, 0xf3f6ff, c.highlight),
                    c.highlight_text
                );
                assert_eq!(p.text_on(Role::Text, 0xf3f6ff, c.window_text), c.window);
                assert_eq!(
                    p.text_on(Role::DisabledText, 0x9099b9, c.window),
                    c.disabled
                );
            }
        }
        assert_ne!(Palette::System(DARK), Palette::System(LIGHT));
        let shared_background = Palette::System(SystemColors {
            button_text: 0x00ff00,
            ..DARK
        });
        assert_eq!(shared_background.text_on(Role::ButtonText, 0, 0), 0x00ff00);
        assert_eq!(
            shared_background.text_on(Role::Text, 0, 0),
            DARK.window_text
        );
    }

    #[test]
    fn appearance_text_scale_is_exact_bounded_and_independent_from_dpi() {
        assert_eq!(TextScale::ALL.map(|x| x.percent()), [100, 110, 125]);
        assert_eq!(
            TextScale::ALL.map(|x| x.font_height(16)),
            [Some(16), Some(18), Some(20)]
        );
        assert_eq!(TextScale::Large.font_height(15), Some(17));
        assert_eq!(TextScale::Normal.font_height(u32::MAX), Some(u32::MAX));
        assert_eq!(TextScale::Larger.font_height(u32::MAX), None);
        for n in 0..=u8::MAX {
            assert_eq!(
                TextScale::from_percent(n).is_some(),
                [100, 110, 125].contains(&n)
            );
        }
        assert_eq!(TextScale::Normal.font_height(0), None);
    }

    #[test]
    fn appearance_motion_requires_explicit_system_permission_and_never_overrides_reduction() {
        assert_eq!(MotionPreference::default(), MotionPreference::System);
        for observation in [None, Some(false), Some(true)] {
            assert_eq!(
                MotionPreference::System.allows(observation),
                observation == Some(true)
            );
            assert!(!MotionPreference::Reduced.allows(observation));
        }
        for value in 0..=u8::MAX {
            assert_eq!(MotionPreference::from_byte(value).is_some(), value <= 1);
        }
    }
}
