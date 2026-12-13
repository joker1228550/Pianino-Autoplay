//! A bounded, redacted disposition ledger, separate from runnable settings.
//! Transport uses the existing shortcut converter. Only repeat/shuffle
//! options can become a native *empty* queue. Timing and device preferences
//! require review because the Rust execution and calibration models differ.
use crate::{
    profile_manifest::disk,
    queue::{Queue, Repeat},
    verify::{self, Schema},
};
use pianino_midi::legacy::JsonReader;
use std::collections::BTreeMap;

pub(super) const NAME: &str = "settings-review.v1";
pub(super) const LIMIT: u64 = 16_384;
const HEADER: &str = "PIANINO-SETTINGS-REVIEW-1";
const BAD: &str = "Некорректный журнал переноса настроек.";
const SCOPE: &str = "scope=shortcuts-and-empty-queue-options";

#[derive(Clone, Copy)]
enum Kind {
    Transport,
    Historical,
    Obsolete,
    Secret,
    Private,
    Device,
    Integer(i32, i32),
    Boolean,
    KeyboardMode,
}

// Exact 3.18.4–3.18.7 Properties/Settings.settings schema. Never emit
// an unrecognized property name (it can itself contain private text).
const FIELDS: &[(&str, Kind)] = &[
    ("SettingsMigrationVersion", Kind::Historical),
    ("GetSongBpmApiKey", Kind::Secret),
    ("SpeedMultiplier", Kind::Obsolete),
    ("SingleKeyHoldMs", Kind::Integer(1, 10_000)),
    ("ChordInternalDelayMs", Kind::Integer(0, 10_000)),
    ("MaxNotesPerBurst", Kind::Integer(1, 128)),
    ("BurstGapMs", Kind::Integer(0, 10_000)),
    ("HasRunBefore", Kind::Historical),
    ("StartHotkey", Kind::Transport),
    ("StopHotkey", Kind::Transport),
    ("PauseHotkey", Kind::Transport),
    ("PauseHotkeyMigrationVersion31710", Kind::Historical),
    ("LoopEnabled", Kind::Boolean),
    ("CustomizedPauseCharacters", Kind::Private),
    ("LastSongTitle", Kind::Private),
    ("LastSongSource", Kind::Private),
    ("LastSongSourceKind", Kind::Private),
    ("CurrentPlaylistEntryPath", Kind::Private),
    ("AutoMidiOctave", Kind::Boolean),
    ("MidiOctaveOffset", Kind::Integer(-3, 3)),
    ("ApplyTempoToCustomization", Kind::Boolean),
    ("DraftNotation", Kind::Private),
    ("OutputChoice", Kind::Device),
    ("LastExternalOutputRoute", Kind::Device),
    ("MidiOutputDeviceName", Kind::Device),
    ("AutoTuneKeyboard", Kind::Boolean),
    ("KeyboardMode", Kind::KeyboardMode),
    ("TempoChangesExplicitlyAllowed", Kind::Boolean),
];

fn release_ok(s: &str) -> bool {
    matches!(
        s,
        "3.18.4"
            | "3.18.4.0"
            | "3.18.5"
            | "3.18.5.0"
            | "3.18.6"
            | "3.18.6.0"
            | "3.18.7"
            | "3.18.7.0"
    )
}

fn canonical_review(kind: Kind, value: &str) -> Option<String> {
    let value = value.trim();
    match kind {
        Kind::Integer(min, max) => value
            .parse::<i32>()
            .ok()
            .filter(|n| (min..=max).contains(n))
            .map(|n| n.to_string()),
        Kind::Boolean if value.eq_ignore_ascii_case("true") => Some("true".into()),
        Kind::Boolean if value.eq_ignore_ascii_case("false") => Some("false".into()),
        Kind::KeyboardMode if matches!(value, "ReliableInput" | "PreserveTempo") => {
            Some(value.into())
        }
        _ => None,
    }
}

fn disposition(kind: Kind, value: &str) -> String {
    match kind {
        Kind::Transport => "converted".into(),
        Kind::Historical => "historical-not-copied".into(),
        Kind::Obsolete => "obsolete-not-copied".into(),
        Kind::Secret => "excluded-secret".into(),
        Kind::Private => "deferred-private".into(),
        Kind::Device => "deferred-device".into(),
        _ => canonical_review(kind, value).map_or_else(
            || "review-invalid".into(),
            |value| format!("review:{value}"),
        ),
    }
}

fn valid_disposition(kind: Kind, text: &str) -> bool {
    if text == "absent" {
        return true;
    }
    match kind {
        Kind::Integer(..) | Kind::Boolean | Kind::KeyboardMode => {
            text == "review-invalid"
                || text
                    .strip_prefix("review:")
                    .is_some_and(|value| canonical_review(kind, value).as_deref() == Some(value))
        }
        _ => disposition(kind, "") == text,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Playback {
    Missing,
    Review,
    Options(Repeat, bool),
}

impl Playback {
    fn from_index(index: Option<&[u8]>) -> Result<Self, &'static str> {
        let Some(bytes) = index else {
            return Ok(Self::Missing);
        };
        let index = disk::index(bytes)?;
        let repeat = match index.repeat.as_str() {
            "None" => Repeat::Off,
            "One" => Repeat::One,
            "All" => Repeat::All,
            _ => return Ok(Self::Review),
        };
        Ok(Self::Options(repeat, index.shuffle))
    }

    fn text(self) -> String {
        match self {
            Self::Missing => "absent".into(),
            Self::Review => "review-invalid".into(),
            Self::Options(repeat, shuffle) => format!(
                "{};shuffle={}",
                match repeat {
                    Repeat::Off => "None",
                    Repeat::One => "One",
                    Repeat::All => "All",
                },
                u8::from(shuffle)
            ),
        }
    }

    fn parse(value: &str) -> Result<Self, &'static str> {
        if value == "absent" {
            return Ok(Self::Missing);
        }
        if value == "review-invalid" {
            return Ok(Self::Review);
        }
        let (repeat, shuffle) = value.split_once(";shuffle=").ok_or(BAD)?;
        let repeat = match repeat {
            "None" => Repeat::Off,
            "One" => Repeat::One,
            "All" => Repeat::All,
            _ => return Err(BAD),
        };
        let shuffle = match shuffle {
            "0" => false,
            "1" => true,
            _ => return Err(BAD),
        };
        Ok(Self::Options(repeat, shuffle))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Review {
    release: String,
    backup: bool,
    unknown: usize,
    playback: Playback,
    fields: Vec<String>,
}

impl Review {
    pub(super) fn build(
        settings: &[u8],
        backup: bool,
        index: Option<&[u8]>,
    ) -> Result<Self, &'static str> {
        let bytes = settings.strip_prefix(b"\xef\xbb\xbf").unwrap_or(settings);
        let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
        let mut reader = JsonReader::new(text);
        let mut known = BTreeMap::new();
        let mut unknown = 0;
        let schema = verify::settings(&mut reader, |name, value| {
            if let Some((key, kind)) = FIELDS.iter().find(|(key, _)| *key == name) {
                known.insert(*key, disposition(*kind, value));
            } else {
                unknown += 1;
            }
        })?;
        reader.finish()?;
        let Schema::Settings { release, .. } = schema else {
            return Err(BAD);
        };
        let result = Self {
            release,
            backup,
            unknown,
            playback: Playback::from_index(index)?,
            fields: FIELDS
                .iter()
                .map(|(name, _)| known.remove(name).unwrap_or_else(|| "absent".into()))
                .collect(),
        };
        let bytes = result.encode()?;
        if Self::parse(&bytes)? != result {
            return Err(BAD);
        }
        Ok(result)
    }

    pub(super) fn encode(&self) -> Result<Vec<u8>, &'static str> {
        if self.fields.len() != FIELDS.len()
            || !release_ok(&self.release)
            || self.unknown + self.fields.iter().filter(|s| *s != "absent").count() > 128
        {
            return Err(BAD);
        }
        let mut text = format!(
            "{HEADER}\n{SCOPE}\nrelease={}\nbackup={}\nunknown={}\nplayback={}\n",
            self.release,
            u8::from(self.backup),
            self.unknown,
            self.playback.text()
        );
        use std::fmt::Write;
        for ((name, kind), value) in FIELDS.iter().zip(&self.fields) {
            if !valid_disposition(*kind, value) {
                return Err(BAD);
            }
            writeln!(text, "{name}={value}").unwrap();
        }
        text.push_str("active-jobs=excluded\n");
        text.push_str("remaining-profile-data=deferred\n");
        if text.len() as u64 > LIMIT {
            return Err(BAD);
        }
        Ok(text.into_bytes())
    }

    pub(super) fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() as u64 > LIMIT {
            return Err(BAD);
        }
        let mut lines = std::str::from_utf8(bytes).map_err(|_| BAD)?.lines();
        if lines.next() != Some(HEADER) || lines.next() != Some(SCOPE) {
            return Err(BAD);
        }
        fn field<'a>(line: Option<&'a str>, prefix: &str) -> Result<&'a str, &'static str> {
            line.and_then(|s| s.strip_prefix(prefix)).ok_or(BAD)
        }
        let release = field(lines.next(), "release=")?.to_owned();
        let backup = match field(lines.next(), "backup=")? {
            "0" => false,
            "1" => true,
            _ => return Err(BAD),
        };
        let unknown: usize = field(lines.next(), "unknown=")?.parse().map_err(|_| BAD)?;
        if unknown > 128 {
            return Err(BAD);
        }
        let playback = Playback::parse(field(lines.next(), "playback=")?)?;
        let fields = FIELDS
            .iter()
            .map(|(name, _)| field(lines.next(), &format!("{name}=")).map(str::to_owned))
            .collect::<Result<Vec<_>, _>>()?;
        let result = Self {
            release,
            backup,
            unknown,
            playback,
            fields,
        };
        if result.encode()? != bytes {
            return Err(BAD);
        }
        Ok(result)
    }

    pub(super) fn queue(&self) -> Result<Option<Vec<u8>>, &'static str> {
        match self.playback {
            Playback::Options(repeat, shuffle) => {
                Queue::migration_preferences(repeat, shuffle).map(Some)
            }
            Playback::Missing | Playback::Review => Ok(None),
        }
    }

    pub(super) fn summary(&self) -> String {
        format!(
            "Сведения настроек: playback={}; неизвестно={}; безопасные предложения={}; требуют проверки={}",
            self.playback.text(),
            self.unknown,
            self.fields
                .iter()
                .filter(|v| v.starts_with("review:"))
                .count(),
            self.fields
                .iter()
                .filter(|v| *v == "review-invalid")
                .count()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(values: &str) -> String {
        format!(
            r#"{{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings","Release":"3.18.7.0","Values":{values}}}"#
        )
    }

    #[test]
    fn redacts_private_values_and_retains_only_bounded_scalar_proposals() {
        let data = settings(
            r#"{"SingleKeyHoldMs":" 025 ","ChordInternalDelayMs":"-1","AutoMidiOctave":"TRUE","MidiOctaveOffset":"-3","KeyboardMode":"ReliableInput","GetSongBpmApiKey":"SECRET","DraftNotation":"PRIVATE_NOTES","LastSongSource":"PRIVATE_PATH","MidiOutputDeviceName":"DEVICE_ID","PRIVATE_UNKNOWN_KEY":"VALUE"}"#,
        );
        let index =
            br#"{"Version":1,"Entries":[],"LegacyImported":true,"Repeat":"One","Shuffle":true}"#;
        let review = Review::build(data.as_bytes(), true, Some(index)).unwrap();
        let raw = review.encode().unwrap();
        let text = std::str::from_utf8(&raw).unwrap();
        for secret in [
            "SECRET",
            "PRIVATE_NOTES",
            "PRIVATE_PATH",
            "DEVICE_ID",
            "PRIVATE_UNKNOWN_KEY",
            "VALUE",
        ] {
            assert!(!text.contains(secret));
        }
        assert!(text.contains("SingleKeyHoldMs=review:25\n"));
        assert!(text.contains("ChordInternalDelayMs=review-invalid\n"));
        assert!(text.contains("AutoMidiOctave=review:true\n"));
        assert!(text.contains("MidiOctaveOffset=review:-3\n"));
        assert!(text.contains("KeyboardMode=review:ReliableInput\n"));
        assert!(text.contains("unknown=1\n"));
        assert_eq!(Review::parse(&raw).unwrap(), review);
        assert_eq!(
            review.queue().unwrap().unwrap(),
            Queue::migration_preferences(Repeat::One, true).unwrap()
        );
        let invalid = text.replace("review:25", "review:25000");
        assert!(Review::parse(invalid.as_bytes()).is_err());
        let invalid = text.replace("review:25", "review:025");
        assert!(Review::parse(invalid.as_bytes()).is_err());
    }

    #[test]
    fn unknown_playback_policy_is_deferred_and_no_queue_is_inferred() {
        let data = settings("{}");
        let index =
            br#"{"Version":1,"Entries":[],"LegacyImported":true,"Repeat":"Future","Shuffle":true}"#;
        let review = Review::build(data.as_bytes(), false, Some(index)).unwrap();
        assert_eq!(review.playback, Playback::Review);
        assert!(review.queue().unwrap().is_none());
        assert!(
            Review::build(data.as_bytes(), false, None)
                .unwrap()
                .queue()
                .unwrap()
                .is_none()
        );
    }
}
