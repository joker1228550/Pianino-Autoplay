//! Cross-computer vocal metadata. The basename is a label, never a path to
//! open; bytes and SHA-256 identify the audio selected by the recipient.
use super::{BAD, Settings};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Portable {
    pub filename: String,
    pub bytes: u64,
    pub digest: [u8; 32],
    pub settings: Settings,
}

impl Portable {
    pub fn validate(&self) -> Result<(), &'static str> {
        let name = self.filename.as_str();
        if self.bytes == 0
            || self.settings.volume > 100
            || name.is_empty()
            || name.encode_utf16().count() > 255
            || name.ends_with([' ', '.'])
            || name.chars().any(|c| {
                c.is_control() || matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
            })
        {
            return Err(BAD);
        }
        let (stem, ext) = name.rsplit_once('.').ok_or(BAD)?;
        if stem.trim().is_empty()
            || !["mp3", "wav", "flac", "ogg"]
                .iter()
                .any(|expected| ext.eq_ignore_ascii_case(expected))
        {
            return Err(BAD);
        }
        // Windows recognizes device names even before additional extensions
        // and with superscript digits. Validate on every host, not just Windows.
        let device = name
            .split('.')
            .next()
            .unwrap()
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        if matches!(
            device.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|prefix| {
            device.strip_prefix(*prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        }) {
            return Err(BAD);
        }
        Ok(())
    }
}
