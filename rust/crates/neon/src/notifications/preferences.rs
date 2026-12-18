//! Update only the six notification properties in the existing UI profile.
//! Foreign values retain their validated raw JSON, including nested data.
use super::{Corner, Preferences};
use pianino_midi::legacy::JsonReader;
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const LEGACY_UI_FILE: &str = "neon-ui3180.json";
pub const LEGACY_UI_LIMIT: usize = 8192;
const BAD: &str = "Файл настроек уведомлений повреждён. Исходный профиль сохранён.";
const IO: &str = "Не удалось прочитать или сохранить настройки уведомлений.";
const CHANGED: &str =
    "Настройки уведомлений уже изменены. Откройте их снова; черновик не сохранён.";
const BUSY: &str = "Сохранение настроек уведомлений уже выполняется. Черновик не изменён.";

const NAMES: [&str; 6] = [
    "NoticePopupMask3187",
    "NoticeHistoryMask3187",
    "NoticeCorner3187",
    "NoticeSeconds3187",
    "NoticeSound3187",
    "NoticeQuietDuringPlayback3187",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Value {
    Integer(i32),
    Boolean(bool),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Owned([Option<Value>; 6]);

impl Owned {
    fn integer(&self, at: usize, fallback: i32) -> i32 {
        match self.0[at] {
            Some(Value::Integer(value)) => value,
            _ => fallback,
        }
    }

    fn boolean(&self, at: usize, fallback: bool) -> bool {
        match self.0[at] {
            Some(Value::Boolean(value)) => value,
            _ => fallback,
        }
    }

    fn preferences(&self) -> Preferences {
        Preferences {
            // Legacy masks are signed int properties. Only the eight
            // documented category bits belong to this version of the UI.
            popup_mask: self.integer(0, 7) as u8,
            history_mask: self.integer(1, 135) as u8,
            corner: Corner::legacy(self.integer(2, 0)),
            seconds: self.integer(3, 5).clamp(2, 15) as u8,
            sound: self.boolean(4, false),
            quiet_during_playback: self.boolean(5, true),
        }
        .normalized()
    }

    fn changed(&self, next: Preferences) -> Self {
        let next = next.normalized();
        Self([
            Some(Value::Integer(
                (self.integer(0, 7) & !255) | i32::from(next.popup_mask),
            )),
            Some(Value::Integer(
                (self.integer(1, 135) & !255) | i32::from(next.history_mask),
            )),
            Some(Value::Integer(next.corner as i32)),
            Some(Value::Integer(i32::from(next.seconds))),
            Some(Value::Boolean(next.sound)),
            Some(Value::Boolean(next.quiet_during_playback)),
        ])
    }
}

#[derive(Default)]
struct Document {
    owned: Owned,
    fields: Vec<(String, String)>,
}

impl Document {
    fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.is_empty() || bytes.len() > LEGACY_UI_LIMIT {
            return Err(BAD);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut reader = JsonReader::new(text);
        let mut document = Self::default();
        reader
            .object(&[], |reader, key| {
                let raw = reader.raw_value()?;
                if let Some(at) = NAMES.iter().position(|name| *name == key) {
                    let mut value = JsonReader::new(raw);
                    document.owned.0[at] = Some(if at < 4 {
                        Value::Integer(value.number()?.parse::<i32>().map_err(|_| BAD)?)
                    } else {
                        Value::Boolean(value.boolean()?)
                    });
                    value.finish()?;
                }
                document.fields.push((key.into(), raw.into()));
                Ok(())
            })
            .map_err(|_| BAD)?;
        reader.finish().map_err(|_| BAD)?;
        Ok(document)
    }

    fn encode(&self, next: Preferences) -> Result<Vec<u8>, &'static str> {
        let owned = self.owned.changed(next);
        let mut text = String::from("{\n");
        let mut seen = [false; 6];
        let mut first = true;
        for (key, value) in &self.fields {
            let replacement = NAMES.iter().position(|name| *name == key);
            field(&mut text, &mut first, key);
            if let Some(at) = replacement {
                seen[at] = true;
                write_value(&mut text, owned.0[at].unwrap());
            } else {
                text.push_str(value);
            }
        }
        for (at, name) in NAMES.into_iter().enumerate().filter(|(at, _)| !seen[*at]) {
            field(&mut text, &mut first, name);
            write_value(&mut text, owned.0[at].unwrap());
        }
        text.push_str("\n}\n");
        if text.len() > LEGACY_UI_LIMIT {
            return Err("Профиль интерфейса слишком велик. Исходный файл и черновик сохранены.");
        }
        Ok(text.into_bytes())
    }
}

/// Validate a bounded legacy UI document without rewriting its bytes. The
/// detached profile migration carries this exact document, including its
/// optional BOM, foreign values and future mask bits, into a new copy only.
pub fn validate_legacy_preferences(bytes: &[u8]) -> Result<Preferences, &'static str> {
    Document::parse(bytes).map(|document| document.owned.preferences())
}

fn write_value(text: &mut String, value: Value) {
    match value {
        Value::Integer(value) => text.push_str(&value.to_string()),
        Value::Boolean(value) => text.push_str(if value { "true" } else { "false" }),
    }
}

fn field(text: &mut String, first: &mut bool, key: &str) {
    if !*first {
        text.push_str(",\n");
    }
    *first = false;
    text.push_str("  \"");
    for character in key.chars() {
        match character {
            '\\' => text.push_str("\\\\"),
            '"' => text.push_str("\\\""),
            '\u{0}'..='\u{1f}' => {
                use std::fmt::Write;
                write!(text, "\\u{:04x}", u32::from(character)).unwrap();
            }
            _ => text.push(character),
        }
    }
    text.push_str("\": ");
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, &'static str> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(IO),
    };
    if !metadata.is_file() || metadata.len() > LEGACY_UI_LIMIT as u64 {
        return Err(BAD);
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| IO)?
        .take(LEGACY_UI_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| IO)?;
    if bytes.len() > LEGACY_UI_LIMIT {
        return Err(BAD);
    }
    Ok(Some(bytes))
}

fn stage_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".notifications-writing");
    name.into()
}

/// A compare token for this exact preference file. The foreign JSON is
/// deliberately reread on Save so newer unrelated settings can be merged.
#[derive(Clone, Debug)]
pub struct PreferenceSnapshot {
    path: PathBuf,
    owned: Owned,
    preferences: Preferences,
    exists: bool,
}

impl PreferenceSnapshot {
    pub fn preferences(&self) -> Preferences {
        self.preferences
    }

    pub fn exists(&self) -> bool {
        self.exists
    }
}

#[derive(Clone, Debug)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load(&self) -> Result<PreferenceSnapshot, &'static str> {
        let bytes = read(&self.path)?;
        let document = bytes
            .as_deref()
            .map(Document::parse)
            .transpose()?
            .unwrap_or_default();
        Ok(self.snapshot(document.owned, bytes.is_some()))
    }

    fn snapshot(&self, owned: Owned, exists: bool) -> PreferenceSnapshot {
        PreferenceSnapshot {
            path: self.path.clone(),
            preferences: owned.preferences(),
            owned,
            exists,
        }
    }

    /// Cooperative saves share an exclusive staging name. Compare all six
    /// owned properties; merge current foreign properties and recheck the
    /// exact source bytes immediately before the atomic replacement.
    pub fn save(
        &self,
        next: Preferences,
        expected: &PreferenceSnapshot,
    ) -> Result<PreferenceSnapshot, &'static str> {
        if expected.path != self.path {
            return Err(CHANGED);
        }
        let parent = self.path.parent().ok_or(IO)?;
        fs::create_dir_all(parent).map_err(|_| IO)?;
        let stage = stage_path(&self.path);
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&stage)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    BUSY
                } else {
                    IO
                }
            })?;
        let result = (|| {
            let before = read(&self.path)?;
            let document = before
                .as_deref()
                .map(Document::parse)
                .transpose()?
                .unwrap_or_default();
            if document.owned != expected.owned || expected.exists && before.is_none() {
                return Err(CHANGED);
            }
            let bytes = document.encode(next)?;
            let parsed = Document::parse(&bytes)?;
            if before.as_deref() == Some(bytes.as_slice()) {
                drop(output);
                fs::remove_file(&stage).map_err(|_| IO)?;
                return Ok(self.snapshot(parsed.owned, true));
            }
            output
                .write_all(&bytes)
                .and_then(|()| output.sync_all())
                .map_err(|_| IO)?;
            drop(output);
            if read(&self.path)? != before {
                return Err(CHANGED);
            }
            fs::rename(&stage, &self.path).map_err(|_| IO)?;
            Ok(self.snapshot(parsed.owned, true))
        })();
        if result.is_err() {
            let _ = fs::remove_file(stage);
        }
        result
    }
}
