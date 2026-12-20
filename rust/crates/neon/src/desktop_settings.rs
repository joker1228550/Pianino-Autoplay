//! Local device and HUD choices. No document, playback or activation flags.
//! Independent section comparisons prevent a HUD save from losing newer audio
//! choices (and vice versa); unknown versions are retained without overwrite.
#[path = "desktop_settings/disk.rs"]
pub(crate) mod disk;
#[path = "desktop_settings/legacy.rs"]
pub mod legacy;
#[path = "desktop_settings/legacy_hud.rs"]
pub mod legacy_hud;
use pianino_output::latency::BufferProfile;
#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"PNDESK1\0";
const PROFILE_MAGIC: &[u8; 8] = b"PNDESK2\0";
const HUD_MAGIC: &[u8; 8] = b"PNDESK3\0";
const LIMIT: usize = 4096;
const BAD: &str =
    "Файл desktop-settings.v1 повреждён или неизвестной версии. Исходный файл сохранён.";
const IO: &str = "Не удалось прочитать или сохранить настройки. Проверьте доступ к папке профиля.";
const CHANGED: &str = "Настройки уже изменены. Откройте этот раздел снова; черновик не сохранён.";
const BUSY: &str = "Настройки заняты: desktop-settings.v1.writing. Изменения остаются в окне; проверьте папку профиля.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hud {
    pub x: u8,
    pub y: u8,
    pub zoom: u8,
    pub opacity: u8,
    pub still: bool,
    pub legacy: Option<legacy_hud::Preferences>,
}
impl Default for Hud {
    fn default() -> Self {
        Self {
            x: 50,
            y: 45,
            zoom: 100,
            opacity: 245,
            still: false,
            legacy: None,
        }
    }
}
impl Hud {
    fn valid(self) -> bool {
        self.x <= 100 && self.y <= 100 && (70..=150).contains(&self.zoom) && self.opacity >= 120
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub endpoint: Option<String>,
    pub volume: u8,
    pub buffer_profile: BufferProfile,
}
impl Default for Preview {
    fn default() -> Self {
        Self {
            endpoint: None,
            volume: 65,
            buffer_profile: BufferProfile::Stable,
        }
    }
}
impl Preview {
    fn valid(&self) -> bool {
        self.volume <= 100
            && self.endpoint.as_ref().is_none_or(|id| {
                !id.is_empty() && id.len() <= 2048 && !id.chars().any(char::is_control)
            })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub hud: Hud,
    pub preview: Preview,
}
impl Settings {
    fn encode(&self) -> Result<Vec<u8>, &'static str> {
        if !self.hud.valid() || !self.preview.valid() {
            return Err(BAD);
        }
        let endpoint = self.preview.endpoint.as_deref().unwrap_or("").as_bytes();
        let low = self.preview.buffer_profile == BufferProfile::LowLatency;
        let extended = self.hud.legacy.is_some();
        let mut bytes = Vec::with_capacity(75 + endpoint.len());
        // A Stable setting keeps the exact previous on-disk representation.
        // Older applications refuse the explicit v2 instead of silently
        // changing a saved LowLatency policy into their Stable default.
        bytes.extend_from_slice(if extended {
            HUD_MAGIC
        } else if low {
            PROFILE_MAGIC
        } else {
            MAGIC
        });
        bytes.extend_from_slice(&[
            self.hud.x,
            self.hud.y,
            self.hud.zoom,
            self.hud.opacity,
            u8::from(self.hud.still),
            self.preview.volume,
        ]);
        bytes.extend_from_slice(&(endpoint.len() as u16).to_le_bytes());
        if low || extended {
            bytes.push(u8::from(low));
        }
        if let Some(hud) = self.hud.legacy {
            bytes.extend_from_slice(&hud.encode());
        }
        bytes.extend_from_slice(endpoint);
        Ok(bytes)
    }
    fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() < 16 || bytes.len() > LIMIT || bytes[12] > 1 {
            return Err(BAD);
        }
        let (offset, buffer_profile, legacy) = if &bytes[..8] == MAGIC {
            (16, BufferProfile::Stable, None)
        } else if &bytes[..8] == PROFILE_MAGIC && bytes.get(16) == Some(&1) {
            (17, BufferProfile::LowLatency, None)
        } else if &bytes[..8] == HUD_MAGIC && bytes.len() >= 75 && bytes[16] <= 1 {
            (
                75,
                if bytes[16] == 1 {
                    BufferProfile::LowLatency
                } else {
                    BufferProfile::Stable
                },
                Some(legacy_hud::Preferences::decode(&bytes[17..75]).map_err(|_| BAD)?),
            )
        } else {
            return Err(BAD);
        };
        let len = usize::from(u16::from_le_bytes([bytes[14], bytes[15]]));
        if bytes.len() != offset + len {
            return Err(BAD);
        }
        let endpoint = std::str::from_utf8(&bytes[offset..]).map_err(|_| BAD)?;
        let value = Self {
            hud: Hud {
                x: bytes[8],
                y: bytes[9],
                zoom: bytes[10],
                opacity: bytes[11],
                still: bytes[12] == 1,
                legacy,
            },
            preview: Preview {
                endpoint: (!endpoint.is_empty()).then(|| endpoint.to_owned()),
                volume: bytes[13],
                buffer_profile,
            },
        };
        if !value.hud.valid() || !value.preview.valid() {
            return Err(BAD);
        }
        Ok(value)
    }
}

const ERRORS: disk::Errors = disk::Errors {
    bad: BAD,
    io: IO,
    changed: CHANGED,
    busy: BUSY,
};
fn read(path: &Path) -> Result<Option<Vec<u8>>, &'static str> {
    disk::read(path, LIMIT, ERRORS)
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    path: PathBuf,
    pub settings: Settings,
    exists: bool,
}

#[derive(Clone, Debug)]
pub struct Store {
    path: PathBuf,
}
impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
    pub fn load(&self) -> Result<Snapshot, &'static str> {
        let bytes = read(&self.path)?;
        let settings = bytes
            .as_deref()
            .map(Settings::decode)
            .transpose()?
            .unwrap_or_default();
        Ok(Snapshot {
            path: self.path.clone(),
            settings,
            exists: bytes.is_some(),
        })
    }
    pub fn save_hud(&self, next: Hud, expected: &Snapshot) -> Result<Snapshot, &'static str> {
        self.save_hud_review(next, expected, None)
    }
    pub fn save_hud_review(
        &self,
        next: Hud,
        expected: &Snapshot,
        source: Option<&legacy_hud::Review>,
    ) -> Result<Snapshot, &'static str> {
        self.save_guarded(
            expected,
            |current| {
                if current.hud != expected.settings.hud {
                    return Err(CHANGED);
                }
                current.hud = next;
                Ok(())
            },
            || source.map_or(Ok(()), legacy_hud::Review::verify),
        )
    }
    pub fn save_preview(
        &self,
        next: Preview,
        expected: &Snapshot,
    ) -> Result<Snapshot, &'static str> {
        self.save_preview_review(next, expected, None)
    }
    /// A legacy preview is only a source of explicitly reviewed preferences.
    /// Its waveOut key never becomes the current WASAPI endpoint identity.
    pub fn save_preview_review(
        &self,
        next: Preview,
        expected: &Snapshot,
        source: Option<&legacy::Review>,
    ) -> Result<Snapshot, &'static str> {
        self.save_guarded(
            expected,
            |current| {
                if current.preview != expected.settings.preview {
                    return Err(CHANGED);
                }
                current.preview = next;
                Ok(())
            },
            || source.map_or(Ok(()), legacy::Review::verify),
        )
    }
    fn save_guarded(
        &self,
        expected: &Snapshot,
        change: impl FnOnce(&mut Settings) -> Result<(), &'static str>,
        guard: impl Fn() -> Result<(), &'static str>,
    ) -> Result<Snapshot, &'static str> {
        if expected.path != self.path {
            return Err(CHANGED);
        }
        disk::publish(
            &self.path,
            LIMIT,
            ERRORS,
            |before| {
                if expected.exists && before.is_none() {
                    return Err(CHANGED);
                }
                let mut settings = before
                    .map(Settings::decode)
                    .transpose()?
                    .unwrap_or_default();
                change(&mut settings)?;
                let bytes = settings.encode()?;
                Ok((
                    bytes,
                    Snapshot {
                        path: self.path.clone(),
                        settings,
                        exists: true,
                    },
                ))
            },
            guard,
        )
    }
}

#[cfg(test)]
#[path = "desktop_settings/tests.rs"]
mod tests;
