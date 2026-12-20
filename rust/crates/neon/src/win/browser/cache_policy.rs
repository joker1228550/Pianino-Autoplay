//! Completion accounting for the one supported browser maintenance operation.
//! This module does not inspect or delete Chromium files. A successful COM
//! method return means accepted, never completed; only the matching callback
//! with S_OK confirms the disk-cache operation.

pub const DISK_CACHE: i32 = 1 << 8;

/// ProfileName is a display label, not an identity boundary. WebView2 permits
/// the empty name for its default profile. The caller separately pins the live
/// ProfilePath inside the selected provider's UDF before offering any action.
pub fn profile_label(name: &str, in_private: i32) -> Result<&str, &'static str> {
    if in_private != 0 {
        return Err("Runtime не подтвердил обычный режим профиля.");
    }
    if name.chars().any(char::is_control) {
        return Err("Runtime вернул имя профиля с управляющими символами.");
    }
    Ok(if name.is_empty() {
        "профиль по умолчанию"
    } else {
        name
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: u64,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Status {
    pub pending: bool,
    pub requests: u32,
    pub succeeded: u32,
    pub failed: u32,
    pub last_hresult: Option<i32>,
}

#[derive(Default)]
pub struct Tracker {
    next: u64,
    request: Option<Request>,
    status: Status,
}

impl Tracker {
    pub fn status(&self) -> Status {
        self.status
    }

    pub fn begin(&mut self, generation: u64, idle: bool) -> Result<Request, &'static str> {
        if !idle || self.request.is_some() {
            return Err("Дождитесь завершения загрузки, чтения и очистки кэша этого сайта.");
        }
        let id = self
            .next
            .checked_add(1)
            .ok_or("Исчерпан номер очистки кэша.")?;
        let request = Request { id, generation };
        self.next = id;
        self.request = Some(request);
        self.status.pending = true;
        self.status.requests = self.status.requests.saturating_add(1);
        self.status.last_hresult = None;
        Ok(request)
    }

    /// False means a late, duplicate or foreign completion; it has no effect.
    pub fn complete(&mut self, request: Request, hresult: i32) -> bool {
        if self.request != Some(request) {
            return false;
        }
        self.request = None;
        self.status.pending = false;
        self.status.last_hresult = Some(hresult);
        if hresult == 0 {
            self.status.succeeded = self.status.succeeded.saturating_add(1);
        } else {
            self.status.failed = self.status.failed.saturating_add(1);
        }
        true
    }

    /// A dead browser or forced owner teardown has no confirmed result. It is
    /// not converted to S_OK, an invented HRESULT, or a freed-byte estimate.
    pub fn interrupted(&mut self) -> bool {
        if self.request.take().is_none() {
            return false;
        }
        self.status.pending = false;
        self.status.failed = self.status.failed.saturating_add(1);
        self.status.last_hresult = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_profile_can_be_labelled_without_discarding_metadata_guards() {
        assert_eq!(profile_label("", 0), Ok("профиль по умолчанию"));
        assert_eq!(profile_label("Default", 0), Ok("Default"));
        assert_eq!(profile_label("My Profile (2)", 0), Ok("My Profile (2)"));
        for flag in [-1, 1, 2, i32::MAX] {
            assert!(profile_label("", flag).is_err());
            assert!(profile_label("Default", flag).is_err());
        }
        for name in ["Default\nInjected", "Default\r", "\0", "\u{7f}"] {
            assert!(profile_label(name, 0).is_err());
        }
    }

    #[test]
    fn acceptance_is_not_completion_and_busy_cannot_replace_request() {
        let mut tracker = Tracker::default();
        assert!(tracker.begin(1, false).is_err());
        assert_eq!(tracker.status().requests, 0);
        let first = tracker.begin(1, true).unwrap();
        assert!(tracker.status().pending);
        assert_eq!(tracker.status().succeeded, 0);
        assert!(tracker.begin(1, true).is_err());
        assert_eq!(tracker.status().requests, 1);
        assert!(tracker.complete(first, 0));
        assert_eq!(tracker.status().succeeded, 1);
        assert!(!tracker.status().pending);
    }

    #[test]
    fn aborted_and_nonzero_completions_never_claim_success() {
        for hresult in [0x80004004u32 as i32, 0x80070005u32 as i32, 1] {
            let mut tracker = Tracker::default();
            let request = tracker.begin(7, true).unwrap();
            assert!(tracker.complete(request, hresult));
            let result = tracker.status();
            assert!(!result.pending);
            assert_eq!(result.succeeded, 0);
            assert_eq!(result.failed, 1);
            assert_eq!(result.last_hresult, Some(hresult));
        }
    }

    #[test]
    fn duplicate_foreign_and_late_callbacks_cannot_complete_another_operation() {
        let mut tracker = Tracker::default();
        let first = tracker.begin(9, true).unwrap();
        assert!(!tracker.complete(
            Request {
                generation: 10,
                ..first
            },
            0
        ));
        assert!(tracker.status().pending);
        assert!(tracker.interrupted());
        let second = tracker.begin(10, true).unwrap();
        assert!(!tracker.complete(first, 0));
        assert!(tracker.status().pending);
        assert!(tracker.complete(second, 0));
        assert!(!tracker.complete(second, 0));
        assert_eq!(tracker.status().succeeded, 1);
        assert_eq!(tracker.status().failed, 1);
    }

    #[test]
    fn interruption_has_no_fabricated_runtime_result_and_can_retry() {
        let mut tracker = Tracker::default();
        let first = tracker.begin(1, true).unwrap();
        assert!(tracker.interrupted());
        assert!(!tracker.interrupted());
        assert_eq!(tracker.status().last_hresult, None);
        assert!(!tracker.complete(first, 0));
        let next = tracker.begin(2, true).unwrap();
        assert!(tracker.complete(next, 0));
        assert_eq!(tracker.status().requests, 2);
    }

    #[test]
    fn exhausted_ids_refuse_without_pending_or_success() {
        let mut tracker = Tracker {
            next: u64::MAX,
            ..Tracker::default()
        };
        assert!(tracker.begin(1, true).is_err());
        assert!(!tracker.status().pending);
        assert_eq!(tracker.status().requests, 0);
    }

    #[test]
    fn selected_kind_excludes_all_site_and_personal_data_bits() {
        assert_eq!(DISK_CACHE, 256);
        // FILE_SYSTEMS, INDEXED_DB, LOCAL_STORAGE, WEB_SQL, CACHE_STORAGE,
        // ALL_DOM_STORAGE, COOKIES, ALL_SITE, DOWNLOAD_HISTORY, AUTOFILL,
        // PASSWORDS, BROWSING_HISTORY, SETTINGS, ALL_PROFILE and SERVICE_WORKERS
        // are distinct. Values are pinned to SDK 1.0.4402.50 WebView2.h.
        let protected = (0..=15)
            .filter(|bit| *bit != 8)
            .fold(0, |bits, bit| bits | (1 << bit));
        assert_eq!(DISK_CACHE & protected, 0);
    }
}
