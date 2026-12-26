//! The explicit Studio mode carried into game preparation. Personal Assist
//! remains a separate measured route; neither manual vocal variant means it.
use crate::acapella::profile;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Automatic,
    Semi,
    Manual,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::Semi, Self::Manual];

    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Автоматически",
            Self::Semi => "Полуавтоматически",
            Self::Manual => "Вручную",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Semi => "semi",
            Self::Manual => "manual",
        }
    }

    /// A saved profile may retain the user's manual vocal subtype. It may
    /// never replace the mode explicitly selected on the current composition.
    pub fn p09(self, saved: profile::Mode) -> Result<profile::Mode, &'static str> {
        match self {
            Self::Automatic => Ok(profile::Mode::Automatic),
            Self::Manual => Ok(match saved {
                profile::Mode::Automatic => profile::Mode::Chords,
                manual => manual,
            }),
            Self::Semi => Err("Полуавтомат открывается через подготовку игрового Assist."),
        }
    }

    pub fn from_p09(mode: profile::Mode) -> Self {
        match mode {
            profile::Mode::Automatic => Self::Automatic,
            profile::Mode::Continuous | profile::Mode::Chords => Self::Manual,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_studio_selection_wins_over_a_saved_opposite_game_mode() {
        for saved in [
            profile::Mode::Automatic,
            profile::Mode::Continuous,
            profile::Mode::Chords,
        ] {
            assert_eq!(Mode::Automatic.p09(saved), Ok(profile::Mode::Automatic));
            assert_eq!(
                Mode::from_p09(Mode::Manual.p09(saved).unwrap()),
                Mode::Manual
            );
        }
        assert_eq!(
            Mode::Manual.p09(profile::Mode::Automatic),
            Ok(profile::Mode::Chords)
        );
        assert_eq!(
            Mode::Manual.p09(profile::Mode::Continuous),
            Ok(profile::Mode::Continuous)
        );
    }

    #[test]
    fn neither_manual_vocal_variant_can_replace_measured_personal_assist() {
        for saved in [
            profile::Mode::Automatic,
            profile::Mode::Continuous,
            profile::Mode::Chords,
        ] {
            assert!(Mode::Semi.p09(saved).is_err());
            assert_ne!(Mode::from_p09(saved), Mode::Semi);
        }
    }
}
