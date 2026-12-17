//! Physical Set-1 scan codes, with E0 represented in the high byte.
//! A narrow allowlist prevents layout/Num Lock changes from bypassing P09.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicalKey(pub u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceKey(PhysicalKey);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyError {
    LetterOrDigit,
    ReservedOrUnsupported,
    Conflict,
}

impl VoiceKey {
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
        // Only known non-musical single keys. F12 is reserved by Windows
        // for debugging; the other function keys still need conflict checks.
        if !matches!(
            code,
            0x3b..=0x44 | 0x57 | 0xe047 | 0xe049 | 0xe04f | 0xe051 | 0xe052
        ) {
            return Err(KeyError::ReservedOrUnsupported);
        }
        if key == interaction || occupied.contains(&key) {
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
        assert_eq!(
            VoiceKey::validate(f8, f8, &[]),
            Err(KeyError::Conflict)
        );
        assert_eq!(VoiceKey::validate(f8, E, &[]).unwrap().physical(), f8);
    }

    #[test]
    fn modifiers_system_keys_and_unknown_codes_are_rejected() {
        for code in [
            0, 0x01, 0x1d, 0x2a, 0x36, 0x38, 0x39, 0x58, 0xe01d, 0xe038, 0xe05b, 0xffff,
        ] {
            assert_eq!(
                VoiceKey::validate(PhysicalKey(code), E, &[]),
                Err(KeyError::ReservedOrUnsupported)
            );
        }
    }
}
