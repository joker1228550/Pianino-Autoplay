//! Pinned US set-1 physical positions. Calibration identifiers, virtual-key
//! codes and scan codes are separate inputs; equality uses one scan identity.

const KEYS: [(u8, u8); 36] = [
    (b'1', 0x02),
    (b'2', 0x03),
    (b'3', 0x04),
    (b'4', 0x05),
    (b'5', 0x06),
    (b'6', 0x07),
    (b'7', 0x08),
    (b'8', 0x09),
    (b'9', 0x0a),
    (b'0', 0x0b),
    (b'Q', 0x10),
    (b'W', 0x11),
    (b'E', 0x12),
    (b'R', 0x13),
    (b'T', 0x14),
    (b'Y', 0x15),
    (b'U', 0x16),
    (b'I', 0x17),
    (b'O', 0x18),
    (b'P', 0x19),
    (b'A', 0x1e),
    (b'S', 0x1f),
    (b'D', 0x20),
    (b'F', 0x21),
    (b'G', 0x22),
    (b'H', 0x23),
    (b'J', 0x24),
    (b'K', 0x25),
    (b'L', 0x26),
    (b'Z', 0x2c),
    (b'X', 0x2d),
    (b'C', 0x2e),
    (b'V', 0x2f),
    (b'B', 0x30),
    (b'N', 0x31),
    (b'M', 0x32),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScanCode(u8);

impl ScanCode {
    /// Set-1 make code, never a Windows virtual-key number. These pinned
    /// letter/digit/left-Shift positions do not use the extended prefix.
    pub fn code(self) -> u8 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PianoKey(ScanCode);

impl PianoKey {
    pub fn from_scan_code(code: u8) -> Option<Self> {
        KEYS.iter()
            .any(|&(_, scan)| scan == code)
            .then_some(Self(ScanCode(code)))
    }

    /// Checked conversion for the legacy ASCII digit / upper-case VK map.
    /// It cannot reinterpret a virtual-key byte as a scan-code byte.
    pub fn from_legacy_vk(code: u8) -> Option<Self> {
        KEYS.iter()
            .find(|&&(vk, _)| vk == code)
            .map(|&(_, scan)| Self(ScanCode(scan)))
    }

    pub fn scan_code(self) -> ScanCode {
        self.0
    }

    pub(super) fn legacy_vk(self) -> u8 {
        KEYS.iter()
            .find(|&&(_, scan)| scan == self.0.0)
            .expect("validated piano key")
            .0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhysicalKey {
    Piano(PianoKey),
    LeftShift,
}

impl PhysicalKey {
    pub fn scan_code(self) -> ScanCode {
        match self {
            Self::Piano(key) => key.scan_code(),
            Self::LeftShift => ScanCode(0x2a),
        }
    }

    pub(super) fn order(self) -> u8 {
        match self {
            Self::Piano(key) => key.legacy_vk(),
            Self::LeftShift => 0xa0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectionError {
    AliasedPhysicalKey {
        first: u8,
        second: u8,
        key: PianoKey,
    },
}

/// Explicit map from PartNote.input.key to a canonical physical position.
/// A measured piano61 plan uses a white-key ordinal (0..35). Profile files
/// record VK codes separately, and this map resolves the plan to scan codes.
/// Other local sources may use their own indices; no default/cast is inferred.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Projection {
    keys: [Option<PianoKey>; 128],
}

impl Projection {
    pub fn new(keys: [Option<PianoKey>; 128]) -> Result<Self, ProjectionError> {
        let mut used = [None; 128];
        for (index, key) in keys.iter().enumerate() {
            if let Some(key) = key {
                let slot = &mut used[usize::from(key.scan_code().code())];
                if let Some(first) = *slot {
                    return Err(ProjectionError::AliasedPhysicalKey {
                        first,
                        second: index as u8,
                        key: *key,
                    });
                }
                *slot = Some(index as u8);
            }
        }
        Ok(Self { keys })
    }

    pub fn key(&self, calibration_key: u8) -> Option<PianoKey> {
        self.keys
            .get(usize::from(calibration_key))
            .copied()
            .flatten()
    }
}
