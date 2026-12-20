//! Owner-thread admission for background version writes. The bytes may stay
//! in Versions after cancellation; only the current editor can publish a pin.
use crate::session::{Pin, Store};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp(Option<u64>);

struct OwnedPin {
    session: Store,
    pin: Pin,
}

pub(crate) struct Guard {
    revision: Option<u64>,
    rejected: usize,
    owned: Option<OwnedPin>,
}

impl Default for Guard {
    fn default() -> Self {
        Self {
            revision: Some(0),
            rejected: 0,
            owned: None,
        }
    }
}

impl Guard {
    pub(crate) fn stamp(&self) -> Stamp {
        Stamp(self.revision)
    }

    pub(crate) fn revision(&self) -> isize {
        self.revision
            .and_then(|value| isize::try_from(value).ok())
            .unwrap_or(isize::MAX)
    }

    pub(crate) fn rejected(&self) -> usize {
        self.rejected
    }

    pub(crate) fn changed(&mut self) {
        // Exhaustion refuses every future result; it never wraps back to an
        // old owner. No allocation, serialization or I/O occurs per input.
        self.revision = self.revision.and_then(|value| value.checked_add(1));
    }

    pub(crate) fn reset(&mut self) {
        self.changed();
        self.owned = None;
    }

    pub(crate) fn accepts(&mut self, stamp: Stamp) -> bool {
        let accepted = self.revision.is_some() && stamp.0 == self.revision;
        if !accepted {
            self.rejected = self.rejected.saturating_add(1);
        }
        accepted
    }

    pub(crate) fn remember(&mut self, session: &Store, pin: Pin) {
        self.owned = (session.draft() == Some(pin)).then(|| OwnedPin {
            session: session.clone(),
            pin,
        });
    }

    pub(crate) fn forget(&mut self) {
        self.owned = None;
    }

    pub(crate) fn retire(
        &mut self,
        session: Option<&mut Result<Store, String>>,
    ) -> Result<bool, String> {
        self.changed();
        let Some(owned) = self.owned.take() else {
            return Ok(false);
        };
        let Some(session) = session else {
            return Ok(false);
        };
        session
            .as_mut()
            .map_err(|error| error.clone())?
            .retire_checkpoint(&owned.session, owned.pin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf, sync::mpsc};

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("pn-checkpoint-{}-{name}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_late_real_snapshot_cannot_pin_after_cancel_replacement_or_another_edit() {
        use crate::{notes::Book, recovery};
        use std::path::Path;
        let tmp = Temp::new("late");
        let book = Book::read(
            Path::new("notes.mid"),
            include_bytes!("../../../../fixtures/neon-etude.mid"),
        )
        .unwrap();
        let bytes = book.recovery_bytes().unwrap();
        let versions = recovery::Store::new(tmp.0.join("Versions"));
        let mut session = Ok(Store::open(tmp.0.join("Music")).unwrap());
        for transition in 0..3 {
            let mut guard = Guard::default();
            let stamp = guard.stamp();
            let (send, receive) = mpsc::channel();
            let worker_store = versions.clone();
            let worker_bytes = bytes.clone();
            let worker = std::thread::spawn(move || {
                let entry = worker_store
                    .put(&worker_bytes, recovery::Reason::Idle, "Before transition")
                    .unwrap();
                send.send(entry).unwrap();
            });
            let entry = receive.recv().unwrap();
            // The actual version write is complete before any transition.
            assert_eq!(versions.load(&entry).unwrap(), bytes);
            match transition {
                0 => assert!(!guard.retire(Some(&mut session)).unwrap()),
                1 => guard.reset(),
                _ => guard.changed(),
            }
            worker.join().unwrap();
            assert!(!guard.accepts(stamp));
            assert_eq!(guard.rejected(), 1);
            assert!(session.as_ref().unwrap().draft().is_none());
            assert_eq!(versions.load(&entry).unwrap(), bytes);
            assert!(guard.accepts(guard.stamp()));
        }
    }

    #[test]
    fn cancel_retires_only_the_owned_pin_and_reset_does_not_claim_another_document() {
        let tmp = Temp::new("owner");
        let dir = tmp.0.join("Music");
        let pin = Pin {
            digest: [7; 32],
            link: None,
        };
        let mut session = Ok(Store::open(dir.clone()).unwrap());
        session.as_mut().unwrap().save(None, Some(pin)).unwrap();
        let mut guard = Guard::default();
        guard.remember(session.as_ref().unwrap(), pin);
        assert!(guard.retire(Some(&mut session)).unwrap());
        assert!(Store::open(dir.clone()).unwrap().draft().is_none());
        session.as_mut().unwrap().save(None, Some(pin)).unwrap();
        guard.remember(session.as_ref().unwrap(), pin);
        guard.reset();
        assert!(!guard.retire(Some(&mut session)).unwrap());
        assert_eq!(Store::open(dir.clone()).unwrap().draft(), Some(pin));

        guard.remember(session.as_ref().unwrap(), pin);
        let newer = Pin {
            digest: [8; 32],
            link: None,
        };
        Store::open(dir.clone())
            .unwrap()
            .save(None, Some(newer))
            .unwrap();
        assert!(guard.retire(Some(&mut session)).is_err());
        assert_eq!(Store::open(dir).unwrap().draft(), Some(newer));
    }

    #[test]
    fn reading_metrics_never_moves_the_epoch_and_exhaustion_never_reuses_it() {
        let mut guard = Guard::default();
        let original = guard.stamp();
        assert_eq!(guard.revision(), 0);
        assert_eq!(guard.rejected(), 0);
        assert_eq!(guard.stamp(), original);
        guard.revision = Some(u64::MAX);
        let last = guard.stamp();
        guard.changed();
        assert!(!guard.accepts(last));
        assert!(!guard.accepts(guard.stamp()));
        guard.changed();
        assert!(!guard.accepts(original));
    }
}
