//! Local device and HUD choices. No document, playback or activation flags.
//! Independent section comparisons prevent a HUD save from losing newer audio
//! choices (and vice versa); unknown versions are retained without overwrite.
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAGIC: &[u8; 8] = b"PNDESK1\0";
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
}
impl Default for Hud {
    fn default() -> Self {
        Self {
            x: 50,
            y: 45,
            zoom: 100,
            opacity: 245,
            still: false,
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
}
impl Default for Preview {
    fn default() -> Self {
        Self {
            endpoint: None,
            volume: 65,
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
        let mut bytes = Vec::with_capacity(16 + endpoint.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&[
            self.hud.x,
            self.hud.y,
            self.hud.zoom,
            self.hud.opacity,
            u8::from(self.hud.still),
            self.preview.volume,
        ]);
        bytes.extend_from_slice(&(endpoint.len() as u16).to_le_bytes());
        bytes.extend_from_slice(endpoint);
        Ok(bytes)
    }
    fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() < 16 || bytes.len() > LIMIT || &bytes[..8] != MAGIC || bytes[12] > 1 {
            return Err(BAD);
        }
        let len = usize::from(u16::from_le_bytes([bytes[14], bytes[15]]));
        if bytes.len() != 16 + len {
            return Err(BAD);
        }
        let endpoint = std::str::from_utf8(&bytes[16..]).map_err(|_| BAD)?;
        let value = Self {
            hud: Hud {
                x: bytes[8],
                y: bytes[9],
                zoom: bytes[10],
                opacity: bytes[11],
                still: bytes[12] == 1,
            },
            preview: Preview {
                endpoint: (!endpoint.is_empty()).then(|| endpoint.to_owned()),
                volume: bytes[13],
            },
        };
        if !value.hud.valid() || !value.preview.valid() {
            return Err(BAD);
        }
        Ok(value)
    }
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, &'static str> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(IO),
    };
    if !metadata.is_file() || metadata.len() > LIMIT as u64 {
        return Err(BAD);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(BAD);
        }
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| IO)?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| IO)?;
    if bytes.len() > LIMIT {
        return Err(BAD);
    }
    Ok(Some(bytes))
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
        self.save(expected, |current| {
            if current.hud != expected.settings.hud {
                return Err(CHANGED);
            }
            current.hud = next;
            Ok(())
        })
    }
    pub fn save_preview(
        &self,
        next: Preview,
        expected: &Snapshot,
    ) -> Result<Snapshot, &'static str> {
        self.save(expected, |current| {
            if current.preview != expected.settings.preview {
                return Err(CHANGED);
            }
            current.preview = next;
            Ok(())
        })
    }
    fn save(
        &self,
        expected: &Snapshot,
        change: impl FnOnce(&mut Settings) -> Result<(), &'static str>,
    ) -> Result<Snapshot, &'static str> {
        if expected.path != self.path {
            return Err(CHANGED);
        }
        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or(IO)?;
        fs::create_dir_all(parent).map_err(|_| IO)?;
        let mut stage = self.path.as_os_str().to_owned();
        stage.push(".writing");
        let stage = PathBuf::from(stage);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&stage)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    BUSY
                } else {
                    IO
                }
            })?;
        let result = (|| {
            let before = read(&self.path)?;
            if expected.exists && before.is_none() {
                return Err(CHANGED);
            }
            let mut settings = before
                .as_deref()
                .map(Settings::decode)
                .transpose()?
                .unwrap_or_default();
            change(&mut settings)?;
            let bytes = settings.encode()?;
            file.write_all(&bytes)
                .and_then(|()| file.sync_all())
                .map_err(|_| IO)?;
            drop(file);
            if read(&self.path)? != before {
                return Err(CHANGED);
            }
            fs::rename(&stage, &self.path).map_err(|_| IO)?;
            Ok(Snapshot {
                path: self.path.clone(),
                settings,
                exists: true,
            })
        })();
        if result.is_err() {
            let _ = fs::remove_file(stage);
        }
        result
    }
}

#[cfg(test)]
#[path = "desktop_settings/tests.rs"]
mod tests;
