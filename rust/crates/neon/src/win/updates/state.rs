//! Draft lifetime for the native update page. Opening, checking and dropping
//! the page never write a preference; only Apply can publish the opened draft.
use crate::updates::{
    Activity, CheckDecision, ManagerStatus, Mode, Model, OwnerState, Reason, Snapshot, Store,
    StoreError, Trigger,
};
use std::path::{Path, PathBuf};

const NO_PROFILE: &str =
    "Папка настроек обновлений недоступна. Закройте окно и проверьте выбранный профиль.";
const PROFILE_CHANGED: &str =
    "Выбранный профиль изменился. Закройте и снова откройте обновления; ваш выбор не записан.";

#[derive(Clone, Copy)]
enum Problem {
    Store(StoreError),
    NoProfile,
    ProfileChanged,
}
impl Problem {
    fn message(self) -> &'static str {
        match self {
            Self::Store(error) => error.message(),
            Self::NoProfile => NO_PROFILE,
            Self::ProfileChanged => PROFILE_CHANGED,
        }
    }
}

pub(super) struct State {
    path: Option<PathBuf>,
    store: Option<Store>,
    current: Option<Snapshot>,
    draft: Mode,
    model: Model,
    blocked: bool,
    problem: Option<Problem>,
    notice: String,
    saved: u32,
    checked: u32,
}

impl State {
    pub(super) fn new(path: Option<PathBuf>, activity: Activity, owner: OwnerState) -> Self {
        let path = path.filter(|path| path.is_absolute());
        let store = path.clone().map(Store::new);
        let loaded = store
            .as_ref()
            .ok_or(Problem::NoProfile)
            .and_then(|store| store.load().map_err(Problem::Store));
        let (current, problem) = match loaded {
            Ok(value) => (Some(value), None),
            Err(error) => (None, Some(error)),
        };
        let draft = current.as_ref().map_or_else(Mode::default, Snapshot::mode);
        let mut model = Model::new(draft);
        model.set_context(activity, owner);
        Self {
            path,
            store,
            current,
            draft,
            model,
            blocked: problem.is_some(),
            problem,
            notice: problem.map_or_else(
                || {
                    "Выберите режим и нажмите «Применить». «Отмена» закрывает окно без записи."
                        .into()
                },
                |problem| problem.message().into(),
            ),
            saved: 0,
            checked: 0,
        }
    }

    pub(super) fn editable(&self) -> bool {
        self.current.is_some() && !self.blocked
    }

    pub(super) fn draft(&self) -> Option<Mode> {
        self.current.as_ref().map(|_| self.draft)
    }

    pub(super) fn current(&self) -> Option<Mode> {
        self.current.as_ref().map(Snapshot::mode)
    }

    pub(super) fn policy(&self) -> Option<crate::update_owner::channel::PersistedPolicy> {
        self.current.as_ref().map(Snapshot::policy)
    }

    pub(super) fn channel(&mut self, configured: bool) {
        self.model.set_channel(if configured {
            crate::updates::Channel::Inherited
        } else {
            crate::updates::Channel::Unconfigured
        });
    }

    pub(super) fn dirty(&self) -> bool {
        self.current().is_some_and(|mode| mode != self.draft)
    }

    pub(super) fn can_apply(&self) -> bool {
        self.editable()
            && self
                .current
                .as_ref()
                .is_some_and(|snapshot| !snapshot.exists() || self.dirty())
    }

    pub(super) fn select(&mut self, mode: Mode) {
        if self.editable() {
            self.draft = mode;
            self.problem = None;
            self.notice.clear();
        }
    }

    pub(super) fn apply(&mut self, current_path: Option<&Path>) -> bool {
        if !self.can_apply() {
            return false;
        }
        if current_path != self.path.as_deref() {
            self.problem = Some(Problem::ProfileChanged);
            self.blocked = true;
            self.notice = PROFILE_CHANGED.into();
            return false;
        }
        let result = self
            .store
            .as_ref()
            .zip(self.current.as_ref())
            .ok_or(StoreError::Io)
            .and_then(|(store, current)| store.save(self.draft, current));
        match result {
            Ok(current) => {
                self.current = Some(current);
                self.model.set_mode(self.draft);
                self.problem = None;
                self.notice = "Режим обновлений сохранён.".into();
                self.saved = self.saved.saturating_add(1);
                true
            }
            Err(error) => {
                self.blocked = matches!(error, StoreError::Invalid | StoreError::Changed);
                self.problem = Some(Problem::Store(error));
                self.notice = error.message().into();
                false
            }
        }
    }

    pub(super) fn check_now(&mut self) -> CheckDecision {
        let result = self.model.check_request(Trigger::Manual);
        self.checked = self.checked.saturating_add(1);
        self.notice = match result {
            CheckDecision::Blocked(reason) => reason.message().into(),
            CheckDecision::NotScheduled => Reason::ChannelUnconfigured.message().into(),
            CheckDecision::RequestOwner => "Ожидаем ответ связанного мастера…".into(),
        };
        result
    }

    pub(super) fn sync(&mut self, activity: Activity, owner: OwnerState) -> bool {
        let before = self.model.manager_status();
        self.model.set_context(activity, owner);
        before != self.model.manager_status()
    }

    pub(super) fn current_label(&self) -> String {
        self.current().map_or_else(
            || "Сохранённый режим: недоступен".into(),
            |mode| {
                let prefix = if self.blocked {
                    "При открытии"
                } else {
                    "Сохранённый режим"
                };
                format!("{prefix}: {}", mode.label())
            },
        )
    }

    pub(super) fn help(&self) -> &'static str {
        self.problem
            .map_or_else(|| self.draft.description(), Problem::message)
    }

    pub(super) fn notice(&self) -> &str {
        &self.notice
    }

    pub(super) fn manager_status(&self) -> ManagerStatus {
        self.model.manager_status()
    }

    pub(super) fn owner_notice(&mut self, message: &str) {
        self.notice = message.into();
    }

    pub(super) fn automatic_decision(&self) -> CheckDecision {
        self.model.check_request(Trigger::Automatic)
    }

    pub(super) fn error(&self) -> bool {
        self.problem.is_some()
    }

    pub(super) fn saved(&self) -> u32 {
        self.saved
    }

    pub(super) fn checked(&self) -> u32 {
        self.checked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::SETTINGS_FILE;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "pianino-update-page-{}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
        fn path(&self) -> PathBuf {
            self.0.join(SETTINGS_FILE)
        }
        fn page(&self) -> State {
            State::new(Some(self.path()), Activity::Idle, OwnerState::Absent)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn opening_checking_and_cancelled_drafts_never_create_preferences() {
        let temp = Temp::new();
        let mut page = temp.page();
        assert_eq!(page.current(), Some(Mode::NotifyOnly));
        assert!(page.can_apply());
        assert!(!page.dirty());
        page.select(Mode::Automatic);
        assert!(page.dirty());
        assert_eq!(
            page.check_now(),
            CheckDecision::Blocked(Reason::ChannelUnconfigured)
        );
        assert_eq!(page.checked(), 1);
        assert_eq!(page.saved(), 0);
        drop(page);
        assert!(!temp.path().exists());
        assert_eq!(temp.page().draft(), Some(Mode::NotifyOnly));
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 0);
    }

    #[test]
    fn apply_updates_only_the_persisted_policy_and_cancel_keeps_the_last_save() {
        let temp = Temp::new();
        let mut page = temp.page();
        page.select(Mode::Off);
        assert_eq!(
            page.automatic_decision(),
            CheckDecision::Blocked(Reason::ChannelUnconfigured)
        );
        assert!(page.apply(Some(&temp.path())));
        assert_eq!(page.automatic_decision(), CheckDecision::NotScheduled);
        assert_eq!(page.saved(), 1);
        assert_eq!(page.notice(), "Режим обновлений сохранён.");
        assert!(!page.can_apply());
        assert!(!page.dirty());
        assert_eq!(page.current_label(), "Сохранённый режим: Не проверять");
        page.select(Mode::Automatic);
        assert_eq!(page.automatic_decision(), CheckDecision::NotScheduled);
        drop(page);
        let mut reopened = temp.page();
        assert_eq!(reopened.current(), Some(Mode::Off));
        assert_eq!(reopened.saved(), 0);
        assert_eq!(
            reopened.check_now(),
            CheckDecision::Blocked(Reason::ChannelUnconfigured)
        );
        assert_eq!(reopened.notice(), Reason::ChannelUnconfigured.message());
    }

    #[test]
    fn unknown_file_is_read_only_and_manual_check_retains_its_explanation() {
        let temp = Temp::new();
        let original = b"PNUPREF2\x00unknown future fields";
        fs::write(temp.path(), original).unwrap();
        let mut page = temp.page();
        assert!(!page.editable());
        assert!(!page.can_apply());
        assert_eq!(page.current(), None);
        assert_eq!(page.draft(), None);
        assert!(page.error());
        assert_eq!(page.help(), StoreError::Invalid.message());
        page.select(Mode::Off);
        assert!(!page.apply(Some(&temp.path())));
        page.check_now();
        assert_eq!(page.help(), StoreError::Invalid.message());
        assert_eq!(page.notice(), Reason::ChannelUnconfigured.message());
        assert_eq!(page.saved(), 0);
        drop(page);
        assert_eq!(fs::read(temp.path()).unwrap(), original);
    }

    #[test]
    fn conflicting_save_keeps_the_draft_and_requires_reopen_without_overwriting() {
        let temp = Temp::new();
        let store = Store::new(temp.path());
        let first = store.load().unwrap();
        store.save(Mode::Off, &first).unwrap();
        let mut page = temp.page();
        page.select(Mode::NotifyOnly);
        let external = store.load().unwrap();
        store.save(Mode::Automatic, &external).unwrap();
        let changed = fs::read(temp.path()).unwrap();
        assert!(!page.apply(Some(&temp.path())));
        assert!(!page.editable());
        assert!(!page.can_apply());
        assert!(page.dirty());
        assert_eq!(page.draft(), Some(Mode::NotifyOnly));
        assert_eq!(page.current(), Some(Mode::Off));
        assert_eq!(page.current_label(), "При открытии: Не проверять");
        assert_eq!(page.help(), StoreError::Changed.message());
        assert_eq!(page.saved(), 0);
        page.select(Mode::Off);
        assert_eq!(page.draft(), Some(Mode::NotifyOnly));
        assert!(!page.apply(Some(&temp.path())));
        drop(page);
        assert_eq!(fs::read(temp.path()).unwrap(), changed);
        assert_eq!(temp.page().current(), Some(Mode::Automatic));
    }

    #[test]
    fn changed_profile_never_publishes_to_either_profile() {
        let before = Temp::new();
        let after = Temp::new();
        let mut page = before.page();
        page.select(Mode::Automatic);
        assert!(!page.apply(Some(&after.path())));
        assert_eq!(page.help(), PROFILE_CHANGED);
        assert!(!page.editable());
        assert!(!before.path().exists());
        assert!(!after.path().exists());
        let absent = State::new(None, Activity::Idle, OwnerState::Absent);
        assert_eq!(absent.current(), None);
        assert!(!absent.can_apply());
        assert_eq!(absent.help(), NO_PROFILE);
    }

    #[test]
    fn owner_status_refresh_never_changes_the_draft_or_writes_settings() {
        let temp = Temp::new();
        let mut page = temp.page();
        page.select(Mode::Automatic);
        assert_eq!(
            page.manager_status(),
            ManagerStatus::Blocked(Reason::OwnerAbsent)
        );
        assert!(page.sync(Activity::Busy, OwnerState::Absent));
        assert_eq!(page.manager_status(), ManagerStatus::Blocked(Reason::Busy));
        assert!(!page.sync(Activity::Busy, OwnerState::Unavailable));
        assert!(page.sync(Activity::Idle, OwnerState::Unavailable));
        assert_eq!(
            page.manager_status(),
            ManagerStatus::Blocked(Reason::ManagerUnavailable)
        );
        assert_eq!(page.draft(), Some(Mode::Automatic));
        assert_eq!(page.current(), Some(Mode::NotifyOnly));
        assert!(!temp.path().exists());
    }
}
