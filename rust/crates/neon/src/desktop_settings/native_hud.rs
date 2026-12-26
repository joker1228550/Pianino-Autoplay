//! Ordinary HUD preferences do not require an imported legacy profile.
//! These values affect presentation and the next real manual session only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub width: u8,
    pub height: u8,
    pub lookahead_ms: u16,
    pub auto_show: bool,
    pub all_keys: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            width: 100,
            height: 100,
            lookahead_ms: 3000,
            auto_show: true,
            all_keys: false,
        }
    }
}

impl Preferences {
    /// Existing PNDESK1/2 profiles retain their old explicit-only visibility.
    /// They acquire a new encoding only when one of these fields is edited.
    pub fn previous() -> Self {
        Self {
            auto_show: false,
            ..Self::default()
        }
    }

    pub(super) fn valid(self) -> bool {
        (50..=200).contains(&self.width)
            && (50..=200).contains(&self.height)
            && (2000..=8000).contains(&self.lookahead_ms)
    }

    pub(super) fn encode(self) -> [u8; 6] {
        let [low, high] = self.lookahead_ms.to_le_bytes();
        [
            self.width,
            self.height,
            low,
            high,
            u8::from(self.auto_show),
            u8::from(self.all_keys),
        ]
    }

    pub(super) fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != 6 || bytes[4] > 1 || bytes[5] > 1 {
            return None;
        }
        let value = Self {
            width: bytes[0],
            height: bytes[1],
            lookahead_ms: u16::from_le_bytes([bytes[2], bytes[3]]),
            auto_show: bytes[4] == 1,
            all_keys: bytes[5] == 1,
        };
        value.valid().then_some(value)
    }
}
