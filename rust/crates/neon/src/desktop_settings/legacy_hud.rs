//! Reviewed preferences from the pinned 3.18.7 manual overlay. These are
//! geometry and next-session choices, never a command to start or pin a HUD.
use super::disk;
use pianino_midi::legacy::JsonReader;
use std::path::{Path, PathBuf};

pub const LIMIT: usize = 16 * 1024;
const BAD: &str = "Нужен сохранённый manual-overlay31710.json: прежняя схема или Version 2. Исходный файл сохранён.";
const IO: &str = "Не удалось прочитать прежние настройки HUD. Выберите доступный локальный файл.";
pub const CHANGED: &str =
    "Прежние настройки HUD изменились или исчезли. Выберите файл заново; изменения не применены.";
const ERRORS: disk::Errors = disk::Errors {
    bad: BAD,
    io: IO,
    changed: CHANGED,
    busy: IO,
};
pub const NAMES: [&str; 7] = [
    "CenterX",
    "Top",
    "Width",
    "Height",
    "Scale",
    "Opacity",
    "LookAheadMs",
];
const DEFAULTS: [f64; 7] = [
    757. / 1673.,
    80. / 940.,
    744. / 1673.,
    337. / 940.,
    1.,
    0.78,
    4000.,
];
const MIN: [f64; 7] = [0., 0., 0.25, 0.18, 0.7, 0.25, 2000.];
const MAX: [f64; 7] = [1., 1., 0.9, 0.75, 1.4, 0.95, 8000.];
pub const ENCODED: usize = 58;

/// Private fields keep every double finite and bounded, so equality is
/// reflexive. Fractional legacy preferences survive storage without rounding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preferences {
    values: [f64; 7],
    enabled: bool,
    all_keys: bool,
}
impl Eq for Preferences {}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            values: DEFAULTS,
            enabled: true,
            all_keys: false,
        }
    }
}
impl Preferences {
    pub fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.is_empty() || bytes.len() > LIMIT {
            return Err(BAD);
        }
        let text = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .map_err(|_| BAD)?;
        let mut reader = JsonReader::new(text);
        let mut value = Self::default();
        let mut version = false;
        let mut all_keys = false;
        reader
            .object(
                &[
                    "Enabled",
                    "CenterX",
                    "Top",
                    "Width",
                    "Height",
                    "Scale",
                    "Opacity",
                    "LookAheadMs",
                ],
                |r, key| {
                    match key {
                        "Version" => {
                            if r.number()? != "2" {
                                return Err(BAD);
                            }
                            version = true;
                        }
                        "Enabled" => value.enabled = r.boolean()?,
                        "AllKeys" => {
                            value.all_keys = r.boolean()?;
                            all_keys = true;
                        }
                        _ => {
                            let i = NAMES.iter().position(|name| *name == key).ok_or(BAD)?;
                            value.values[i] = r.real()?;
                        }
                    }
                    Ok(())
                },
            )
            .map_err(|_| BAD)?;
        reader.finish().map_err(|_| BAD)?;
        if version && !all_keys {
            return Err(BAD);
        }
        if !version {
            // Exactly the original Load migration: only old factory values,
            // not a user's custom anchor/dimensions or auto-show preference.
            for (i, before) in [(0, 0.45), (1, 0.085), (2, 0.45), (3, 0.36), (5, 0.9)] {
                if value.values[i] == before {
                    value.values[i] = DEFAULTS[i];
                }
            }
        }
        for (i, v) in value.values.iter_mut().enumerate() {
            *v = v.clamp(MIN[i], MAX[i]);
        }
        Ok(value)
    }
    pub fn value(self, index: usize) -> f64 {
        self.values[index]
    }
    pub fn enabled(self) -> bool {
        self.enabled
    }
    pub fn all_keys(self) -> bool {
        self.all_keys
    }
    pub fn toggle_enabled(&mut self) {
        self.enabled = !self.enabled;
    }
    pub fn toggle_all_keys(&mut self) {
        self.all_keys = !self.all_keys;
    }
    pub fn reset_position(&mut self) {
        self.values[0] = DEFAULTS[0];
        self.values[1] = DEFAULTS[1];
    }
    pub fn adjust(&mut self, index: usize, amount: f64) {
        if index < self.values.len() && amount.is_finite() {
            self.values[index] = (self.values[index] + amount).clamp(MIN[index], MAX[index]);
        }
    }
    pub fn opacity(self) -> u8 {
        (self.values[5] * 255.).round_ties_even() as u8
    }
    pub fn lookahead_frames(self) -> u64 {
        (self.values[6] * f64::from(pianino_preview::RATE) / 1000.).round_ties_even() as u64
    }
    pub fn encode(self) -> [u8; ENCODED] {
        let mut out = [0; ENCODED];
        out[0] = u8::from(self.enabled);
        out[1] = u8::from(self.all_keys);
        for (i, v) in self.values.iter().enumerate() {
            out[2 + i * 8..10 + i * 8].copy_from_slice(&v.to_le_bytes());
        }
        out
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() != ENCODED || bytes[0] > 1 || bytes[1] > 1 {
            return Err(BAD);
        }
        let mut value = Self {
            enabled: bytes[0] == 1,
            all_keys: bytes[1] == 1,
            ..Self::default()
        };
        for (i, v) in value.values.iter_mut().enumerate() {
            *v = f64::from_le_bytes(bytes[2 + i * 8..10 + i * 8].try_into().map_err(|_| BAD)?);
            if !v.is_finite() || !(MIN[i]..=MAX[i]).contains(v) {
                return Err(BAD);
            }
        }
        Ok(value)
    }
    /// Original viewport-relative proportions and round-to-even. The caller
    /// supplies its owned viewport; this function never selects another window.
    pub fn bounds(self, area: [i32; 4], white_count: usize) -> Option<[i32; 4]> {
        let [x, y, w, h] = area;
        if w <= 0 || h <= 0 {
            return None;
        }
        let factor = (f64::from(w) / 1673.).min(f64::from(h) / 940.) * self.values[4];
        let margin = 8.min(w.min(h) / 20);
        let width_factor = if white_count <= 10 {
            1.
        } else {
            1. + (white_count.min(36) - 10) as f64 * (1600. / 854. - 1.) / 26.
        };
        let width = self.values[2] * 1673. * factor * width_factor;
        let height = self.values[3] * 940. * factor;
        let shrink = 1f64
            .min((f64::from(w) * 0.9).min(f64::from(w - 2 * margin)) / width.max(1.))
            .min(f64::from(h - 2 * margin) / height.max(1.));
        let rw = (width * shrink).round_ties_even().max(1.) as i32;
        let rh = (height * shrink).round_ties_even().max(1.) as i32;
        let left = (f64::from(w) * self.values[0] - width * shrink / 2.).round_ties_even() as i32;
        let top = (f64::from(h) * self.values[1]).round_ties_even() as i32;
        Some([
            x.checked_add(left.clamp(margin, (w - rw - margin).max(margin)))?,
            y.checked_add(top.clamp(margin, (h - rh - margin).max(margin)))?,
            rw,
            rh,
        ])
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
    pub fn preferences(&self) -> Preferences {
        self.preferences
    }
    pub fn identity(&self) -> String {
        pianino_midi::project_file::sha256(&self.bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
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
#[path = "legacy_hud/tests.rs"]
mod tests;
