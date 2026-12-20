//! P04 · The two reaction trials are independent. Only a confirmed profile
//! contributes a single signed offset to scoring. Never derive a correction
//! from the performance being scored or from the software loop fixture.
use pianino_midi::project_file::sha256;
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) mod audio;
#[cfg(test)]
mod signal;
#[cfg(test)]
mod tests;

pub const MIN_TRIALS: usize = 12;
const MAX_TRIALS: usize = 4096;
const MAX_BYTES: u64 = 128 * 1024;
const SCHEMA: &[u8; 8] = b"PNCAL001";
const INVALID: &str = "Профиль калибровки повреждён или имеет другую версию";
const IO: &str = "Нет доступа к файлу калибровки";
const INCOMPLETE: &str = "Не удалось проверить оборудование или раскладку";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub input: String,
    pub device: String,
    pub layout: String,
    pub output: String,
    pub rate: u32,
    pub buffer: u32,
    pub display: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Screen,
    Sound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stats {
    pub median_us: i64,
    pub mad_us: i64,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub config: Config,
    pub screen: Stats,
    pub sound: Stats,
    pub method: Method,
    pub timestamp: u64,
}

fn median_pair(samples: &mut [i64]) -> i64 {
    samples.sort_unstable();
    samples[(samples.len() - 1) / 2] + samples[samples.len() / 2]
}

/// Input is a trial's signed tap minus stimulus deltas, in microseconds.
/// Validate before rounding, including half-microsecond median boundaries.
/// Broken samples must be retried rather than silently trimming slow taps.
pub fn stats(samples: &[i64]) -> Result<Stats, String> {
    if !(MIN_TRIALS..=MAX_TRIALS).contains(&samples.len()) {
        return Err("Нужно хотя бы 12 откликов".into());
    }
    if samples.iter().any(|s| s.unsigned_abs() > 1_000_000) {
        return Err("Отклик вне интервала. Повторите тест".into());
    }
    let mut data = samples.to_vec();
    let twice_center = median_pair(&mut data);
    if twice_center.abs() > 500_000 {
        return Err("Смещение больше 250 мс. Повторите тест".into());
    }
    for delta in &mut data {
        *delta = (2 * *delta - twice_center).abs();
    }
    let four_mad = median_pair(&mut data);
    if four_mad > 400_000 {
        return Err("Разброс больше 100 мс. Повторите тест".into());
    }
    Ok(Stats {
        median_us: (twice_center + twice_center.signum()) / 2,
        mad_us: (four_mad + 2) / 4,
        count: samples.len(),
    })
}

impl Config {
    fn validate(&self) -> Result<(), String> {
        if !(1..=768_000).contains(&self.rate)
            || !(1..=1_000_000).contains(&self.buffer)
            || self
                .fields()
                .iter()
                .any(|s| s.trim().is_empty() || s.len() > 4096 || s.chars().any(char::is_control))
        {
            return Err(INCOMPLETE.into());
        }
        Ok(())
    }

    fn fields(&self) -> [&str; 5] {
        [
            &self.input,
            &self.device,
            &self.layout,
            &self.output,
            &self.display,
        ]
    }

    // Compare a digest of the complete, length-prefixed configuration.
    // No raw device identifiers in paths or persisted trial results.
    fn key(&self) -> [u8; 32] {
        let mut data = Vec::new();
        data.extend(self.rate.to_le_bytes());
        data.extend(self.buffer.to_le_bytes());
        for field in self.fields() {
            data.extend((field.len() as u64).to_le_bytes());
            data.extend(field.as_bytes());
        }
        sha256(&data)
    }

    fn path_in(&self, folder: &Path) -> PathBuf {
        let key: String = self.key().iter().map(|b| format!("{b:02x}")).collect();
        folder.join(format!("p04-{key}.bin"))
    }
}

fn app_folder() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(IO)?;
    Ok(base.join("PianinoStudio").join("NeonPreview"))
}

pub fn has_profiles() -> bool {
    app_folder()
        .and_then(|folder| fs::read_dir(folder).map_err(|_| IO.to_owned()))
        .is_ok_and(|mut files| {
            files.any(|entry| {
                entry.is_ok_and(|f| {
                    let name = f.file_name();
                    let name = name.to_string_lossy();
                    name.starts_with("p04-") && name.ends_with(".bin")
                })
            })
        })
}

impl Profile {
    pub fn draft(
        config: Config,
        screen: &[i64],
        sound: &[i64],
        method: Method,
    ) -> Result<Self, String> {
        config.validate()?;
        Ok(Self {
            config,
            screen: stats(screen)?,
            sound: stats(sound)?,
            method,
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| "Проверьте системную дату")?
                .as_secs(),
        })
    }

    pub fn offset_us(&self) -> i64 {
        match self.method {
            Method::Screen => self.screen.median_us,
            Method::Sound => self.sound.median_us,
        }
    }

    /// Separate comparisons across calibration revisions. Zero is the
    /// uncalibrated default. File verification always uses all 256 bits.
    pub fn identity(&self) -> u64 {
        let hash = sha256(&self.payload());
        u64::from_le_bytes(hash[..8].try_into().unwrap()).max(1)
    }

    fn validate(&self) -> Result<(), String> {
        self.config.validate()?;
        if self.timestamp == 0
            || [self.screen, self.sound].iter().any(|s| {
                !(MIN_TRIALS..=MAX_TRIALS).contains(&s.count)
                    || s.median_us.unsigned_abs() > 250_000
                    || !(0..=100_000).contains(&s.mad_us)
            })
        {
            return Err(INVALID.into());
        }
        Ok(())
    }

    fn payload(&self) -> Vec<u8> {
        let mut data = SCHEMA.to_vec();
        data.extend(self.config.key());
        data.extend(self.timestamp.to_le_bytes());
        data.push(match self.method {
            Method::Screen => 0,
            Method::Sound => 1,
        });
        for s in [self.screen, self.sound] {
            data.extend(s.median_us.to_le_bytes());
            data.extend(s.mad_us.to_le_bytes());
            data.extend((s.count as u32).to_le_bytes());
        }
        data
    }

    fn decode(config: &Config, bytes: &[u8]) -> Result<Self, String> {
        let (payload, hash) = bytes.split_last_chunk::<32>().ok_or(INVALID)?;
        if sha256(payload) != *hash {
            return Err(INVALID.into());
        }
        let mut data = payload;
        fn take<const N: usize>(data: &mut &[u8]) -> Result<[u8; N], &'static str> {
            let (field, tail) = data.split_first_chunk::<N>().ok_or(INVALID)?;
            *data = tail;
            Ok(*field)
        }
        if take(&mut data)? != *SCHEMA || take(&mut data)? != config.key() {
            return Err(INVALID.into());
        }
        let timestamp = u64::from_le_bytes(take(&mut data)?);
        let method = match take(&mut data)? {
            [0] => Method::Screen,
            [1] => Method::Sound,
            _ => return Err(INVALID.into()),
        };
        let mut trial = || -> Result<Stats, String> {
            Ok(Stats {
                median_us: i64::from_le_bytes(take(&mut data)?),
                mad_us: i64::from_le_bytes(take(&mut data)?),
                count: u32::from_le_bytes(take(&mut data)?) as usize,
            })
        };
        let profile = Self {
            config: config.clone(),
            screen: trial()?,
            sound: trial()?,
            method,
            timestamp,
        };
        if !data.is_empty() {
            return Err(INVALID.into());
        }
        profile.validate()?;
        Ok(profile)
    }

    pub fn load(config: &Config) -> Result<Option<Self>, String> {
        Self::load_in(config, &app_folder()?)
    }

    fn load_in(config: &Config, folder: &Path) -> Result<Option<Self>, String> {
        config.validate()?;
        let path = config.path_in(folder);
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(IO.into()),
        };
        if !meta.is_file() || meta.len() > MAX_BYTES {
            return Err(INVALID.into());
        }
        let mut data = Vec::with_capacity(meta.len() as usize);
        File::open(path)
            .map_err(|_| IO)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut data)
            .map_err(|_| IO)?;
        if data.len() as u64 != meta.len() {
            return Err(INVALID.into());
        }
        Self::decode(config, &data).map(Some)
    }

    /// Only call after explicit confirmation. A separate file per config
    /// permits returning to the old keyboard/output without destroying it.
    pub fn save(&self) -> Result<(), String> {
        self.save_in(&app_folder()?)
    }

    fn save_in(&self, folder: &Path) -> Result<(), String> {
        self.validate()?;
        let mut data = self.payload();
        data.extend(sha256(&data));
        fs::create_dir_all(folder).map_err(|_| IO)?;
        let path = self.config.path_in(folder);
        let stage = path.with_extension("writing");
        let mut file = File::create_new(&stage).map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists => "Запись профиля уже начата или прервана",
            _ => IO,
        })?;
        let written = file.write_all(&data).and_then(|()| file.sync_all());
        drop(file);
        let publish = || -> Result<(), String> {
            written.map_err(|_| IO)?;
            if let Some(old) = Self::load_in(&self.config, folder)? {
                if old.timestamp > self.timestamp {
                    return Err("Уже сохранена более новая калибровка".into());
                }
                fs::rename(&stage, &path).map_err(|_| IO)?;
            } else {
                fs::hard_link(&stage, &path).map_err(|_| IO)?;
                let _ = fs::remove_file(&stage);
            }
            Ok(())
        };
        let result = publish();
        if result.is_err() {
            let _ = fs::remove_file(stage);
        }
        result
    }
}
