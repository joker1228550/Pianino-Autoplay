//! Transient, presentation-only feedback for a durable library import.
use crate::library::{Id, Library};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

const EFFECT: Duration = Duration::from_millis(400);

pub(super) fn snapshot(lib: &Library) -> Vec<(Id, PathBuf)> {
    lib.songs()
        .iter()
        .map(|song| (song.id, song.path.clone()))
        .collect()
}

pub(super) struct Feedback {
    ids: Vec<Id>,
    began: Instant,
}

impl Feedback {
    // Library::add sorts by ID and commits atomically. Compare only after
    // success, so a duplicate, failed prefix, or cancelled batch cannot flash.
    pub(super) fn committed(before: &[(Id, PathBuf)], lib: &Library, now: Instant) -> Option<Self> {
        let ids: Vec<_> = lib
            .songs()
            .iter()
            .filter_map(|song| {
                let changed = before
                    .binary_search_by_key(&song.id, |row| row.0)
                    .map_or(true, |i| before[i].1 != song.path);
                changed.then_some(song.id)
            })
            .collect();
        (!ids.is_empty()).then_some(Self { ids, began: now })
    }

    pub(super) fn expired(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.began) >= EFFECT
    }

    pub(super) fn accent(&self, id: Id, now: Instant) -> Option<i32> {
        if self.expired(now) || self.ids.binary_search(&id).is_err() {
            return None;
        }
        let elapsed = now.saturating_duration_since(self.began).as_millis();
        // Keep the first frame clear, then fade only the row's edge.
        Some(((EFFECT.as_millis() - elapsed) * 100 / EFFECT.as_millis()) as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_midi::project_file::sha256;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "pianino-import-feedback-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn file(&self, name: &str, bytes: &[u8]) -> (PathBuf, [u8; 32]) {
            let path = self.0.join(name);
            fs::write(&path, bytes).unwrap();
            (path, sha256(bytes))
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn import_feedback_committed_identity_and_expiry() {
        let temp = Temp::new();
        let mut lib = Library::open(temp.0.join("music")).unwrap();
        let existing = temp.file("Existing.txt", b"t y u");
        let duplicate = temp.file("Duplicate.txt", b"t y u");
        let fresh = temp.file("Fresh.txt", b"u y t");
        lib.add(vec![existing.clone()]).unwrap();
        let old_id = lib.songs()[0].id;
        let before = snapshot(&lib);
        assert_eq!(lib.add(vec![duplicate, fresh.clone()]).unwrap(), 1);
        let fresh_id = lib.songs()[1].id;
        let now = Instant::now();
        let effect = Feedback::committed(&before, &lib, now).unwrap();
        assert_eq!(effect.accent(old_id, now), None);
        assert_eq!(effect.accent(fresh_id, now), Some(100));
        assert_eq!(effect.accent(fresh_id, now + EFFECT / 2), Some(50));
        assert_eq!(effect.accent(fresh_id, now + EFFECT), None);
        assert!(effect.expired(now + EFFECT));
        let before = snapshot(&lib);
        assert_eq!(lib.add(vec![fresh.clone()]).unwrap(), 0);
        assert!(Feedback::committed(&before, &lib, now).is_none());
        lib.remove(&[fresh_id]).unwrap();
        let before = snapshot(&lib);
        assert_eq!(lib.add(vec![fresh]).unwrap(), 1);
        let effect = Feedback::committed(&before, &lib, now).unwrap();
        assert_eq!(effect.accent(fresh_id, now), Some(100));
        assert_eq!(effect.accent(old_id, now), None);
        // Reconnect an existing identity only if its old path really vanished.
        let moved = temp.file("Moved.txt", b"t y u");
        fs::remove_file(existing.0).unwrap();
        let before = snapshot(&lib);
        assert_eq!(lib.add(vec![moved]).unwrap(), 1);
        let effect = Feedback::committed(&before, &lib, now).unwrap();
        assert_eq!(effect.accent(old_id, now), Some(100));
        assert_eq!(effect.accent(fresh_id, now), None);
    }
}
