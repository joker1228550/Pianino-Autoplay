//! Explicit launch commands. Vocal-mode preferences never reinterpret an
//! ordinary automatic MIDI request as an observer-only manual session.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartRoute {
    Vocal,
    Automatic,
    Manual,
}

impl StartRoute {
    pub const fn command(self) -> usize {
        match self {
            Self::Vocal => 0x938,
            Self::Automatic => 0x950,
            Self::Manual => 0x954,
        }
    }

    pub const fn from_command(command: usize) -> Option<Self> {
        match command {
            0x938 => Some(Self::Vocal),
            0x950 => Some(Self::Automatic),
            0x954 => Some(Self::Manual),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_automatic_and_vocal_commands_remain_distinct() {
        assert_eq!(StartRoute::from_command(0x938), Some(StartRoute::Vocal));
        assert_eq!(StartRoute::from_command(0x950), Some(StartRoute::Automatic));
        assert_eq!(StartRoute::from_command(0x939), None); // Stop is not admission.
        assert_eq!(StartRoute::from_command(0x951), None); // A vocal preference.
    }

    #[test]
    fn manual_without_vocal_has_its_own_admission_command() {
        assert_ne!(
            StartRoute::Manual.command(),
            StartRoute::Automatic.command()
        );
        assert_eq!(
            StartRoute::from_command(StartRoute::Manual.command()),
            Some(StartRoute::Manual),
            "the manual target/Guide route must be reachable without automatic notes or a vocal binding"
        );
    }
}
