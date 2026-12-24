//! Physical Set-1 scan codes, with E0 represented in the high byte.
//! A narrow allowlist prevents layout/Num Lock changes from bypassing P09.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicalKey(pub u16);

/// Physical left Alt (Set-1 0x38), distinct from right Alt / AltGr.
pub const DEFAULT_VOICE_KEY: PhysicalKey = PhysicalKey(0x38);

/// Exactly the physical keys admitted for voice. The menu and validator
/// share this list; letters, digits, numeric keypad and system keys never appear.
pub const VOICE_CHOICES: &[u16] = &[
    0x38, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57, 0xe047, 0xe049, 0xe04f,
    0xe051, 0xe052,
];

/// Interaction is separate from voice. Only physical keys already
/// supported by the runtime ledger; ordinary piano keys may be used
/// again as notes after seating, never concurrently with interaction.
pub const INTERACTION_CHOICES: &[u16] = &[
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15,
    0x16, 0x17, 0x18, 0x19, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x2c, 0x2d, 0x2e,
    0x2f, 0x30, 0x31, 0x32, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57,
    0xe047, 0xe049, 0xe04f, 0xe051, 0xe052,
];

pub fn interaction_allowed(key: PhysicalKey) -> bool {
    INTERACTION_CHOICES.contains(&key.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceKey(PhysicalKey);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyError {
    LetterOrDigit,
    ReservedOrUnsupported,
    Conflict,
}

impl Default for VoiceKey {
    fn default() -> Self {
        Self(DEFAULT_VOICE_KEY)
    }
}

impl VoiceKey {
    pub fn is_left_alt(self) -> bool {
        self.0 == DEFAULT_VOICE_KEY
    }

    /// A held left Alt must not form an OS shortcut with another
    /// configured action. In particular, never dispatch Alt+F4 or Alt+Tab.
    /// This is a preflight guard, not a global interception of user input.
    pub fn allows_action_key(self, key: PhysicalKey) -> bool {
        !self.is_left_alt() || !matches!(key.0, 0x01 | 0x0f | 0x1c | 0x39 | 0x3e | 0xe01c | 0xe037)
    }

    /// Include all active shortcut bases, music keys, modifiers and reserved
    /// keys in occupied, regardless of the modifier or the current UI scope.
    /// Call again when the bindings change and before every new session.
    pub fn validate(
        key: PhysicalKey,
        interaction: PhysicalKey,
        occupied: &[PhysicalKey],
    ) -> Result<Self, KeyError> {
        let code = key.0;
        if matches!(
            code,
            0x02..=0x0b | 0x10..=0x19 | 0x1e..=0x26 | 0x2c..=0x32
                | 0x47..=0x49 | 0x4b..=0x4d | 0x4f..=0x52
        ) {
            return Err(KeyError::LetterOrDigit);
        }
        // Left Alt is the owner's explicit exception. Other modifiers,
        // including right Alt/AltGr and both Shift keys, remain forbidden.
        // F12 is reserved by Windows for debugging.
        if !VOICE_CHOICES.contains(&code) {
            return Err(KeyError::ReservedOrUnsupported);
        }
        if key == interaction
            || occupied.contains(&key)
            || !Self(key).allows_action_key(interaction)
        {
            return Err(KeyError::Conflict);
        }
        Ok(Self(key))
    }

    pub fn physical(self) -> PhysicalKey {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: PhysicalKey = PhysicalKey(0x12);

    #[test]
    fn all_letter_and_digit_positions_including_m_and_numpad_are_rejected() {
        for code in (0x02..=0x0b)
            .chain(0x10..=0x19)
            .chain(0x1e..=0x26)
            .chain(0x2c..=0x32)
            .chain([0x47, 0x48, 0x49, 0x4b, 0x4c, 0x4d, 0x4f, 0x50, 0x51, 0x52])
        {
            assert_eq!(
                VoiceKey::validate(PhysicalKey(code), E, &[]),
                Err(KeyError::LetterOrDigit)
            );
        }
    }

    #[test]
    fn extended_navigation_is_not_the_numeric_keypad() {
        for code in [0xe047, 0xe049, 0xe04f, 0xe051, 0xe052] {
            assert!(VoiceKey::validate(PhysicalKey(code), E, &[]).is_ok());
            assert!(VoiceKey::validate(PhysicalKey(code & 0xff), E, &[]).is_err());
        }
    }

    #[test]
    fn shortcut_and_interaction_conflicts_are_not_allowed() {
        let occupied = [PhysicalKey(0x3c), PhysicalKey(0x3d), PhysicalKey(0x3e)];
        for key in occupied {
            assert_eq!(
                VoiceKey::validate(key, E, &occupied),
                Err(KeyError::Conflict)
            );
        }
        let f8 = PhysicalKey(0x42);
        assert_eq!(VoiceKey::validate(f8, f8, &[]), Err(KeyError::Conflict));
        assert_eq!(VoiceKey::validate(f8, E, &[]).unwrap().physical(), f8);
    }

    #[test]
    fn default_is_physical_left_alt_only_and_conflicts_are_rechecked() {
        let voice = VoiceKey::default();
        assert_eq!(voice.physical(), PhysicalKey(0x38));
        assert_eq!(VoiceKey::validate(DEFAULT_VOICE_KEY, E, &[]), Ok(voice));
        assert_eq!(
            VoiceKey::validate(DEFAULT_VOICE_KEY, E, &[DEFAULT_VOICE_KEY]),
            Err(KeyError::Conflict)
        );
        assert_eq!(
            VoiceKey::validate(DEFAULT_VOICE_KEY, PhysicalKey(0x3e), &[]),
            Err(KeyError::Conflict)
        );
        for code in [0x01, 0x0f, 0x1c, 0x39, 0x3e, 0xe01c, 0xe037] {
            assert!(!voice.allows_action_key(PhysicalKey(code)));
        }
        assert!(voice.allows_action_key(E));
        assert!(voice.allows_action_key(PhysicalKey(0x3c)));
        assert!(voice.allows_action_key(PhysicalKey(0x40)));
    }

    #[test]
    fn modifiers_system_keys_and_unknown_codes_are_rejected() {
        for code in [
            0, 0x01, 0x1d, 0x2a, 0x36, 0x39, 0x58, 0xe01d, 0xe038, 0xe05b, 0xffff,
        ] {
            assert_eq!(
                VoiceKey::validate(PhysicalKey(code), E, &[]),
                Err(KeyError::ReservedOrUnsupported)
            );
        }
    }
}
