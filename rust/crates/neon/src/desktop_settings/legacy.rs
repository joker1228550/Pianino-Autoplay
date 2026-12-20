//! Explicit import of the legacy PreviewAudioPreferences schema. The old
//! waveOut interface/capability key is retained only for review; a user must
//! choose a current WASAPI output. Reading never changes desktop preferences.
use super::disk;
use pianino_midi::legacy::JsonReader;
use std::path::{Path, PathBuf};

pub const LIMIT: usize = 64 * 1024;
const BAD: &str = "Нужен сохранённый preview-audio.json версии 1: устройство и громкость 0–100%. Исходный файл сохранён.";
const IO: &str = "Не удалось прочитать прежние настройки звука. Выберите доступный локальный файл.";
pub const CHANGED: &str =
    "Прежние настройки звука изменились или исчезли. Выберите файл заново; изменения не применены.";
const ERRORS: disk::Errors = disk::Errors {
    bad: BAD,
    io: IO,
    changed: CHANGED,
    busy: IO,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub device_key: String,
    pub device_name: String,
    pub volume: u8,
}

impl Preferences {
    /// Exact fields emitted by the legacy .NET serializer. Null strings follow
    /// its Validate contract; missing/duplicate/unknown fields are not invented.
    pub fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.is_empty() || bytes.len() > LIMIT {
            return Err(BAD);
        }
        let text = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .map_err(|_| BAD)?;
        let mut r = JsonReader::new(text);
        let mut value = Self {
            device_key: String::new(),
            device_name: String::new(),
            volume: 0,
        };
        r.object(
            &["SchemaVersion", "DeviceKey", "DeviceName", "VolumePercent"],
            |r, key| {
                match key {
                    "SchemaVersion" if r.number()? == "1" => {}
                    "SchemaVersion" => return Err(BAD),
                    "DeviceKey" | "DeviceName" => {
                        let text = if r.null() {
                            String::new()
                        } else {
                            r.string()?.into_owned()
                        };
                        let limit = if key == "DeviceKey" { 4096 } else { 512 };
                        if text.encode_utf16().count() > limit {
                            return Err(BAD);
                        }
                        if key == "DeviceKey" {
                            value.device_key = text;
                        } else {
                            value.device_name = text;
                        }
                    }
                    "VolumePercent" => {
                        value.volume = r.number()?.parse().map_err(|_| BAD)?;
                        if value.volume > 100 {
                            return Err(BAD);
                        }
                    }
                    _ => return Err(BAD),
                }
                Ok(())
            },
        )
        .map_err(|_| BAD)?;
        r.finish().map_err(|_| BAD)?;
        Ok(value)
    }

    pub fn label(&self) -> String {
        let name = if self.device_name.is_empty() {
            if self.device_key.is_empty() {
                "Windows по умолчанию"
            } else {
                "Прежнее устройство"
            }
        } else {
            &self.device_name
        };
        // The source bytes remain intact. A saved control character cannot
        // introduce a second visual line or forge a status/confirmation.
        let name: String = name
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        format!("Прежний выход: {name} · {}%", self.volume)
    }
}

#[derive(Clone, Debug)]
pub struct Review {
    path: PathBuf,
    bytes: Vec<u8>,
    preferences: Preferences,
}

impl Review {
    pub fn load(path: &Path) -> Result<Self, &'static str> {
        if !path.is_absolute() {
            return Err(IO);
        }
        let bytes = disk::read(path, LIMIT, ERRORS)?.ok_or(IO)?;
        let preferences = Preferences::parse(&bytes)?;
        Ok(Self {
            path: path.to_owned(),
            bytes,
            preferences,
        })
    }
    pub fn preferences(&self) -> &Preferences {
        &self.preferences
    }
    pub fn verify(&self) -> Result<(), &'static str> {
        if disk::read(&self.path, LIMIT, ERRORS)
            .map_err(|_| CHANGED)?
            .as_deref()
            != Some(&self.bytes)
        {
            return Err(CHANGED);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "legacy/tests.rs"]
mod tests;
