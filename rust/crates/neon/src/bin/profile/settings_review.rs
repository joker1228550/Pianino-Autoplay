//! Validated legacy envelope adapter for the shared, redacted review codec.
use crate::{
    profile_manifest::disk,
    queue::{Queue, Repeat},
    verify::{self, Schema},
};
pub(super) use legacy_settings::{LIMIT, NAME};
use pianino_midi::legacy::JsonReader;
use pianino_neon::legacy_settings::{self, Playback};
const BAD: &str = "Некорректный журнал переноса настроек.";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Review(legacy_settings::Review);

impl Review {
    pub(super) fn build(
        settings: &[u8],
        backup: bool,
        index: Option<&[u8]>,
    ) -> Result<Self, &'static str> {
        let bytes = settings.strip_prefix(b"\xef\xbb\xbf").unwrap_or(settings);
        let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
        let mut reader = JsonReader::new(text);
        let mut values = Vec::new();
        let schema = verify::settings(&mut reader, |name, value| {
            values.push((name.to_owned(), value.to_owned()));
        })?;
        reader.finish()?;
        let Schema::Settings { release, .. } = schema else {
            return Err(BAD);
        };
        let playback = if let Some(bytes) = index {
            let index = disk::index(bytes)?;
            Playback::options(&index.repeat, index.shuffle)
        } else {
            Playback::Missing
        };
        legacy_settings::Review::from_values(release, backup, playback, values).map(Self)
    }
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        legacy_settings::Review::parse(bytes).map(Self)
    }
    pub(super) fn encode(&self) -> Result<Vec<u8>, &'static str> {
        self.0.encode()
    }
    pub(super) fn summary(&self) -> String {
        self.0.summary()
    }
    pub(super) fn queue(&self) -> Result<Option<Vec<u8>>, &'static str> {
        match self.0.playback() {
            Playback::Options(repeat, shuffle) => Queue::migration_preferences(
                match repeat {
                    legacy_settings::Repeat::Off => Repeat::Off,
                    legacy_settings::Repeat::One => Repeat::One,
                    legacy_settings::Repeat::All => Repeat::All,
                },
                shuffle,
            )
            .map(Some),
            Playback::Missing | Playback::Review => Ok(None),
        }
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
        assert_eq!(review.0.playback(), Playback::Review);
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
