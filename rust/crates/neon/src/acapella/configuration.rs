//! Independent read-only admission of optional vocal records. A missing
//! library identity or damaged vocal configuration must not make the
//! ordinary MIDI score disappear. Never treat unreadable data as absent
//! for a save or a vocal session; the caller retains that refusal.
use super::{
    binding::{Binding, SongIdentity, Store as Bindings},
    profile::{Profile, Store as Profiles},
};
use std::path::Path;

pub const NO_LINK: &str =
    "Для вокала сначала сохраните композицию в библиотеке. Только MIDI доступно отдельно.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub profile_issue: Option<&'static str>,
    pub binding_issue: Option<&'static str>,
}

impl Access {
    pub fn profile_available(self) -> bool {
        self.profile_issue.is_none()
    }

    pub fn binding_available(self) -> bool {
        self.binding_issue.is_none()
    }

    pub fn vocal_issue(self) -> Option<&'static str> {
        self.profile_issue.or(self.binding_issue)
    }
}

pub struct SavedVocal {
    pub song: Option<SongIdentity>,
    pub profile: Option<Profile>,
    pub binding: Option<Binding>,
    pub access: Access,
}

impl SavedVocal {
    pub fn load(root: &Path, song: Option<SongIdentity>) -> Self {
        let profile = Profiles::new(root).load();
        let binding = song
            .ok_or(NO_LINK)
            .and_then(|song| Bindings::new(root).load(song));
        Self {
            song,
            access: Access {
                profile_issue: profile.as_ref().err().copied(),
                binding_issue: binding.as_ref().err().copied(),
            },
            profile: profile.ok().flatten(),
            binding: binding.ok().flatten(),
        }
    }
}

/// Only the validated saved timing value can affect an ordinary MIDI
/// session. An unreadable optional vocal profile cannot grant authority;
/// its untrusted contents are ignored and the existing 20 ms default used.
pub fn midi_lateness(saved_profile: Option<&Profile>) -> u16 {
    saved_profile.map_or_else(|| Profile::default().max_late_ms, |p| p.max_late_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::{binding::Settings, test_fs::TestDir};
    use std::{fs, sync::atomic::AtomicBool};

    fn song() -> SongIdentity {
        SongIdentity {
            id: 7,
            digest: [0x51; 32],
        }
    }

    #[test]
    fn absent_library_identity_blocks_only_vocal_binding() {
        let root = TestDir::new("unlinked-midi");
        let records = SavedVocal::load(&root.0, None);
        assert!(records.song.is_none());
        assert!(records.profile.is_none());
        assert!(records.binding.is_none());
        assert!(records.access.profile_available());
        assert_eq!(records.access.vocal_issue(), Some(NO_LINK));
        assert_eq!(midi_lateness(records.profile.as_ref()), 20);
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
    }

    #[test]
    fn corrupt_optional_records_are_never_rewritten_or_admitted_for_vocal() {
        let root = TestDir::new("vocal-admission");
        let path = root.file("voice.mp3", b"fixture source");
        let binding =
            Binding::attach(song(), path, Settings::default(), &AtomicBool::new(false)).unwrap();
        let bindings = Bindings::new(&root.0);
        bindings.save(&binding, None).unwrap();
        let profile = Profile {
            max_late_ms: 37,
            ..Profile::default()
        };
        let profiles = Profiles::new(&root.0);
        profiles.save(&profile, None).unwrap();
        let good = SavedVocal::load(&root.0, Some(song()));
        assert_eq!(good.access, Access::default());
        assert_eq!(good.binding.as_ref(), Some(&binding));
        assert_eq!(midi_lateness(good.profile.as_ref()), 37);

        let mut records = fs::read_dir(root.0.join("vocals.v1"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("pnv"));
        let record = records.next().unwrap();
        assert!(records.next().is_none());
        let lease = root.0.join("vocals.v1/.p09-writer.lease");
        assert!(fs::read(&lease).unwrap().is_empty());
        let profile_path = root.0.join("acapella.v1");
        let original_binding = fs::read(&record).unwrap();
        let original_profile = fs::read(&profile_path).unwrap();
        fs::write(&record, b"broken vocal").unwrap();
        let damaged = SavedVocal::load(&root.0, Some(song()));
        assert!(damaged.access.profile_available());
        assert!(!damaged.access.binding_available());
        assert!(damaged.binding.is_none());
        assert_eq!(midi_lateness(damaged.profile.as_ref()), 37);
        assert!(bindings.save(&binding, None).is_err());
        assert_eq!(fs::read(&record).unwrap(), b"broken vocal");

        fs::write(&record, &original_binding).unwrap();
        fs::write(&profile_path, b"broken profile").unwrap();
        let damaged = SavedVocal::load(&root.0, Some(song()));
        assert!(!damaged.access.profile_available());
        assert!(damaged.access.binding_available());
        assert_eq!(damaged.binding, Some(binding));
        assert_eq!(midi_lateness(damaged.profile.as_ref()), 20);
        assert!(profiles.save(&profile, None).is_err());
        assert_eq!(fs::read(&profile_path).unwrap(), b"broken profile");
        assert_eq!(fs::read(&record).unwrap(), original_binding);

        fs::write(&profile_path, original_profile).unwrap();
        assert!(fs::read(&lease).unwrap().is_empty());
        let recovered = SavedVocal::load(&root.0, Some(song()));
        assert_eq!(recovered.access, Access::default());
        assert_eq!(midi_lateness(recovered.profile.as_ref()), 37);
    }
}
