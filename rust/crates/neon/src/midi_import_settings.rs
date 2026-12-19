//! Reviewed octave defaults for a future local MIDI import.
//! The immutable MIDI remains the source; only its new arrangement is shifted.
use crate::desktop_settings::disk::{self, Errors};
use pianino_neon::legacy_settings;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const NAME: &str = "midi-import-settings.v1";
const MAGIC: &[u8; 8] = b"PNMIMP1\0";
const LIMIT: usize = 512;
const BAD: &str =
    "Файл midi-import-settings.v1 повреждён или неизвестной версии. Исходный файл сохранён.";
const IO: &str =
    "Не удалось прочитать или сохранить параметры импорта MIDI. Проверьте папку профиля.";
const CHANGED: &str =
    "Профиль или параметры уже изменились. Откройте панель снова; черновик не сохранён.";
const SOURCE_CHANGED: &str =
    "Прежние настройки изменились после просмотра. Откройте панель снова; черновик не сохранён.";
const BUSY: &str = "Параметры заняты: midi-import-settings.v1.writing. Изменения остаются в окне; проверьте папку профиля.";
const LEGACY_BAD: &str =
    "Журнал прежних настроек повреждён или неизвестной версии. Перенос значений недоступен.";
const ERRORS: Errors = Errors {
    bad: BAD,
    io: IO,
    changed: CHANGED,
    busy: BUSY,
};
const LEGACY_ERRORS: Errors = Errors {
    bad: LEGACY_BAD,
    io: IO,
    changed: SOURCE_CHANGED,
    busy: BUSY,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub automatic: bool,
    /// Whole octaves, never semitones. Kept while automatic mode is enabled.
    pub octave: i8,
}
impl Settings {
    fn encode(self) -> Result<Vec<u8>, &'static str> {
        if !(-3..=3).contains(&self.octave) {
            return Err("Выберите перенос от −3 до +3 октав.");
        }
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&[u8::from(self.automatic), (self.octave + 3) as u8]);
        Ok(bytes)
    }
    fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() != 10 || &bytes[..8] != MAGIC || bytes[8] > 1 || bytes[9] > 6 {
            return Err(BAD);
        }
        Ok(Self {
            automatic: bytes[8] == 1,
            octave: bytes[9] as i8 - 3,
        })
    }
    pub fn mode_label(self) -> &'static str {
        if self.automatic {
            "Автоматически"
        } else {
            "Вручную"
        }
    }
    pub fn octave_label(self) -> &'static str {
        match self.octave {
            -3 => "−3 октавы",
            -2 => "−2 октавы",
            -1 => "−1 октава",
            0 => "Без переноса",
            1 => "+1 октава",
            2 => "+2 октавы",
            3 => "+3 октавы",
            _ => "Проверьте перенос",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    pub automatic: bool,
    pub octave: i8,
    pub voices: usize,
}
impl Applied {
    pub fn notice(self) -> String {
        format!(
            "Импорт MIDI: {} {:+} октав; мелодических дорожек — {}. Исходник сохранён без переноса. Сохраните аранжировку как проект.",
            if self.automatic {
                "автооктава"
            } else {
                "перенос"
            },
            self.octave,
            self.voices
        )
    }
}

// Same boundary-choice rule as MidiImporter.ComputeAutoOctaveOffset and the
// pinned catalog projector. This chooses a whole-song octave only. The track
// mixer does not fold notes, merge attacks or rebuild a legacy keyboard sheet.
fn auto_octave(minimum: i32, maximum: i32) -> i8 {
    let (mut best, mut clipping) = (0i32, i32::MAX);
    for shift in -3i32..=3 {
        let loss = (36 - (minimum + shift * 12)).max(0) + ((maximum + shift * 12) - 96).max(0);
        if loss < clipping || (loss == clipping && shift.abs() < best.abs()) {
            best = shift;
            clipping = loss;
        }
    }
    best as i8
}
impl Settings {
    /// Apply once to a newly decoded SMF. A saved arrangement is never rebased.
    /// Project::set_mix preflights the complete result before an atomic undo step.
    pub fn arrange(self, project: &mut pianino_midi::Project) -> Result<Option<Applied>, String> {
        self.encode()?;
        if !project.bytes().starts_with(b"MThd")
            || project.sheet().is_some()
            || !project.edits().is_empty()
            || !project.mix().is_empty()
            || project.revision() != 0
        {
            return Err("Параметры импорта применимы только к новому исходному MIDI.".into());
        }
        // A profile absent on disk preserves the previous Rust opening behavior.
        if self == Self::default() {
            return Ok(None);
        }
        let mut pitches = project
            .original()
            .notes
            .iter()
            .filter(|n| n.channel != 9)
            .map(|n| i32::from(n.pitch));
        let first = pitches
            .next()
            .ok_or("В MIDI нет мелодических нот для переноса.")?;
        let (minimum, maximum) = pitches.fold((first, first), |(low, high), pitch| {
            (low.min(pitch), high.max(pitch))
        });
        let octave = if self.automatic {
            auto_octave(minimum, maximum)
        } else {
            self.octave
        };
        let voices: Vec<_> = project
            .catalog()?
            .voices
            .iter()
            .filter(|voice| !voice.drums)
            .map(|voice| voice.id)
            .collect();
        let mut mixer = project.mix().clone();
        for &voice in &voices {
            mixer.current.set_octave(voice, octave)?;
        }
        project.set_mix(mixer).map_err(|why| {
            format!("Не удалось применить октаву нового MIDI. {why}. Измените параметры импорта и откройте файл снова.")
        })?;
        Ok(Some(Applied {
            automatic: self.automatic,
            octave,
            voices: voices.len(),
        }))
    }
}

fn identity(path: &Path) -> Result<PathBuf, &'static str> {
    let mut at = path;
    let mut missing = Vec::new();
    loop {
        match fs::canonicalize(at) {
            Ok(mut resolved) => {
                for part in missing.iter().rev() {
                    resolved.push(part);
                }
                return Ok(resolved);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                missing.push(at.file_name().ok_or(IO)?.to_os_string());
                at = at.parent().ok_or(IO)?;
            }
            Err(_) => return Err(IO),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    path: PathBuf,
    parent: PathBuf,
    bytes: Option<Vec<u8>>,
    pub settings: Settings,
}
#[derive(Clone, Debug)]
pub struct Store {
    path: PathBuf,
}
impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn load(&self) -> Result<Snapshot, &'static str> {
        if !self.path.is_absolute() {
            return Err(IO);
        }
        let parent = identity(self.path.parent().ok_or(IO)?)?;
        let bytes = disk::read(&self.path, LIMIT, ERRORS)?;
        let settings = bytes
            .as_deref()
            .map(Settings::decode)
            .transpose()?
            .unwrap_or_default();
        Ok(Snapshot {
            path: self.path.clone(),
            parent,
            bytes,
            settings,
        })
    }
    pub fn legacy(&self) -> Result<Option<Legacy>, &'static str> {
        let path = self.path.with_file_name(legacy_settings::NAME);
        let Some(bytes) = disk::read(&path, legacy_settings::LIMIT as usize, LEGACY_ERRORS)? else {
            return Ok(None);
        };
        let review = legacy_settings::Review::parse(&bytes).map_err(|_| LEGACY_BAD)?;
        Ok(Some(Legacy {
            path,
            bytes,
            review,
        }))
    }
    pub fn save(
        &self,
        settings: Settings,
        expected: &Snapshot,
        source: Option<&Legacy>,
    ) -> Result<Snapshot, &'static str> {
        if self.path != expected.path {
            return Err(CHANGED);
        }
        disk::publish(
            &self.path,
            LIMIT,
            ERRORS,
            |before| {
                if before != expected.bytes.as_deref() {
                    return Err(CHANGED);
                }
                if let Some(bytes) = before {
                    Settings::decode(bytes)?;
                }
                let bytes = settings.encode()?;
                Ok((
                    bytes.clone(),
                    Snapshot {
                        path: self.path.clone(),
                        parent: expected.parent.clone(),
                        bytes: Some(bytes),
                        settings,
                    },
                ))
            },
            || {
                if identity(self.path.parent().ok_or(IO)?)? != expected.parent {
                    return Err(CHANGED);
                }
                if let Some(source) = source {
                    if source.path != self.path.with_file_name(legacy_settings::NAME) {
                        return Err(SOURCE_CHANGED);
                    }
                    source.check()?;
                }
                Ok(())
            },
        )
    }
}

#[derive(Debug)]
pub struct Legacy {
    path: PathBuf,
    bytes: Vec<u8>,
    review: legacy_settings::Review,
}
impl Legacy {
    pub fn release(&self) -> &str {
        self.review.release()
    }
    pub fn backup(&self) -> bool {
        self.review.backup()
    }
    fn automatic(&self) -> Option<bool> {
        match self.review.value("AutoMidiOctave")? {
            "review:true" => Some(true),
            "review:false" => Some(false),
            _ => None,
        }
    }
    fn octave(&self) -> Option<i8> {
        self.review
            .value("MidiOctaveOffset")?
            .strip_prefix("review:")?
            .parse::<i8>()
            .ok()
            .filter(|value| (-3..=3).contains(value))
    }
    pub fn available(&self) -> bool {
        self.automatic().is_some() || self.octave().is_some()
    }
    fn unknown_label(&self, field: &str) -> &'static str {
        if self.review.value(field) == Some("absent") {
            "Нет в прежнем профиле"
        } else {
            "Прежнее значение требует проверки"
        }
    }
    pub fn mode_label(&self) -> &'static str {
        self.automatic().map_or_else(
            || self.unknown_label("AutoMidiOctave"),
            |automatic| {
                Settings {
                    automatic,
                    ..Settings::default()
                }
                .mode_label()
            },
        )
    }
    pub fn octave_label(&self) -> &'static str {
        self.octave().map_or_else(
            || self.unknown_label("MidiOctaveOffset"),
            |octave| {
                Settings {
                    octave,
                    ..Settings::default()
                }
                .octave_label()
            },
        )
    }
    fn check(&self) -> Result<(), &'static str> {
        if disk::read(&self.path, legacy_settings::LIMIT as usize, LEGACY_ERRORS)?.as_deref()
            != Some(self.bytes.as_slice())
        {
            return Err(SOURCE_CHANGED);
        }
        Ok(())
    }
    pub fn apply(&self, current: Settings) -> Result<Settings, &'static str> {
        self.check()?;
        if !self.available() {
            return Err("В прежнем профиле нет применимых параметров импорта MIDI.");
        }
        Ok(Settings {
            automatic: self.automatic().unwrap_or(current.automatic),
            octave: self.octave().unwrap_or(current.octave),
        })
    }
}

pub struct Editor {
    pub store: Store,
    pub current: Snapshot,
    pub draft: Settings,
    pub legacy: Option<Legacy>,
    pub notice: String,
    pub from_legacy: bool,
}
impl Editor {
    pub fn new(store: Store) -> Result<Self, &'static str> {
        let current = store.load()?;
        let (legacy, notice) = match store.legacy() {
            Ok(value) => (value, String::new()),
            Err(error) => (None, error.into()),
        };
        Ok(Self {
            store,
            draft: current.settings,
            current,
            legacy,
            notice,
            from_legacy: false,
        })
    }
    pub fn import(&mut self) -> Result<(), &'static str> {
        self.draft = self
            .legacy
            .as_ref()
            .ok_or("В этом профиле нет прежних настроек.")?
            .apply(self.draft)?;
        self.from_legacy = true;
        self.notice =
            "Прежние значения перенесены в черновик. Для записи нажмите «Сохранить».".into();
        Ok(())
    }
    pub fn reset(&mut self) {
        self.draft = Settings::default();
        self.from_legacy = false;
        self.notice =
            "Черновик сброшен: ручной выбор, без переноса. Для записи нажмите «Сохранить».".into();
    }
    pub fn save(&mut self, current_path: &Path) -> Result<(), &'static str> {
        if current_path != self.store.path() {
            return Err(CHANGED);
        }
        self.current = self.store.save(
            self.draft,
            &self.current,
            self.from_legacy.then_some(self.legacy.as_ref()).flatten(),
        )?;
        self.from_legacy = false;
        self.notice =
            "Сохранено. Параметры действуют только при новом импорте MIDI; открытая композиция не меняется."
                .into();
        Ok(())
    }
}

#[cfg(test)]
#[path = "midi_import_settings/tests.rs"]
mod tests;
