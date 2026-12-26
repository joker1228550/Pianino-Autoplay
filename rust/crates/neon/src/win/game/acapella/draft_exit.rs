//! Explicit G02/G03 draft resolution on return to Studio. Each Save keeps
//! its existing compare-and-swap publication and its own saved baseline.
//! Cancelling this view neither writes nor abandons the current drafts.
use super::*;

const ORDER: &[usize] = &[SAVE_TRACK, SAVE_PROFILE, EXIT_DISCARD, EXIT_KEEP];

impl Panel {
    pub(crate) fn exit_pending(&self) -> bool {
        self.exit_pending
    }

    fn profile_edited(&self) -> bool {
        self.vocal_access.profile_available()
            && &self.profile
                != self
                    .saved_profile
                    .as_ref()
                    .unwrap_or(self.initial_profile.as_ref())
    }

    fn draft_changes(&self) -> bool {
        self.track_changed() || self.profile_edited()
    }

    pub(crate) fn exit_lines(&self) -> [String; 4] {
        [
            format!("Композиция: {}", self.title),
            format!(
                "Привязка вокала: {}",
                if self.track_changed() {
                    "есть несохранённые изменения"
                } else {
                    "нет несохранённых изменений"
                }
            ),
            format!(
                "Устройства и управление: {}",
                if self.profile_edited() {
                    "есть несохранённые изменения"
                } else {
                    "нет несохранённых изменений"
                }
            ),
            "Каждая кнопка сохраняет свою часть. Уже сохранённые изменения останутся.".into(),
        ]
    }

    pub(super) fn exit_button_enabled(&self, key: usize) -> bool {
        if !self.exit_pending || self.window_close.waiting || self.has_work() {
            return false;
        }
        match key {
            SAVE_TRACK => self.track_changed(),
            SAVE_PROFILE => self.profile_edited(),
            EXIT_DISCARD | EXIT_KEEP => true,
            _ => false,
        }
    }

    pub(super) fn exit_focus(&self) -> Option<usize> {
        self.exit_button_enabled(self.focus)
            .then_some(self.focus)
            .or_else(|| self.exit_button_enabled(EXIT_KEEP).then_some(EXIT_KEEP))
    }

    pub(super) fn exit_tab(&mut self, reverse: bool) {
        let Some(focus) = self.exit_focus() else {
            return;
        };
        let current = ORDER.iter().position(|&key| key == focus).unwrap_or(3);
        let direction = if reverse { ORDER.len() - 1 } else { 1 };
        for offset in 1..=ORDER.len() {
            let key = ORDER[(current + offset * direction) % ORDER.len()];
            if self.exit_button_enabled(key) {
                self.focus = key;
                break;
            }
        }
    }

    pub(super) fn request_draft_exit(&mut self) -> bool {
        if !self.draft_changes() {
            return true;
        }
        self.exit_pending = true;
        self.ui_owner = PANEL_OWNER.fetch_add(1, Ordering::Relaxed);
        self.focus = EXIT_KEEP;
        self.notice(
            "Сохраните нужные изменения либо явно отбросьте оставшийся черновик.",
            false,
        );
        false
    }

    pub(super) fn exit_command(&mut self, hwnd: Handle, ci: bool, command: usize) -> bool {
        if command == 9 {
            self.exit_tab(false);
            return false;
        }
        let command = match command {
            BACK => EXIT_KEEP,
            13 => self.exit_focus().unwrap_or(EXIT_KEEP),
            command => command,
        };
        if !self.exit_button_enabled(command) {
            return false;
        }
        self.focus = command;
        // A retained Save/Discard provider must not apply to another visit,
        // or to the remaining draft after one of two separate saves.
        self.ui_owner = PANEL_OWNER.fetch_add(1, Ordering::Relaxed);
        match command {
            EXIT_KEEP => {
                self.exit_pending = false;
                self.focus = BACK;
                self.notice(
                    "Настройка продолжается. Черновики сохранены в этом окне.",
                    false,
                );
                false
            }
            EXIT_DISCARD => {
                self.binding.clone_from(&self.saved_binding);
                self.profile = self
                    .saved_profile
                    .as_ref()
                    .unwrap_or(self.initial_profile.as_ref())
                    .clone();
                self.exit_pending = false;
                true
            }
            SAVE_TRACK | SAVE_PROFILE => {
                if let Err(error) = self.action(hwnd, ci, command) {
                    self.notice(error, true);
                    return false;
                }
                if !self.draft_changes() {
                    self.exit_pending = false;
                    return true;
                }
                self.focus = EXIT_KEEP;
                self.notice(
                    "Эта часть сохранена. Решите, сохранить или отбросить оставшиеся изменения.",
                    false,
                );
                false
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Fixture {
        root: PathBuf,
        panel: Panel,
    }

    impl Fixture {
        fn new(saved_profile: bool) -> Self {
            let root = std::env::temp_dir().join(format!(
                "pianino-g02-draft-{}-{}",
                std::process::id(),
                PANEL_OWNER.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            let audio = root.join("local.mp3");
            fs::write(
                &audio,
                include_bytes!("../../../../../../fixtures/p09/synthetic.mp3"),
            )
            .unwrap();
            let song = SongIdentity {
                id: 43,
                digest: [43; 32],
            };
            let binding =
                Binding::attach(song, audio, Settings::default(), &AtomicBool::new(false)).unwrap();
            Bindings::new(&root).save(&binding, None).unwrap();
            if saved_profile {
                Profiles::new(&root)
                    .save(&Profile::default(), None)
                    .unwrap();
            }
            let project = pianino_midi::Project::open(include_bytes!(
                "../../../../../../fixtures/t10-chords.mid"
            ))
            .unwrap();
            let review = Arc::new(
                pianino_assist::majestic::prepare(
                    &project,
                    &keys::Mapping::Virtual.preparation(),
                    pianino_assist::majestic::Tempo::Keep,
                )
                .unwrap(),
            );
            let panel = Panel::open_at(
                root.clone(),
                Some((song.id, song.digest)),
                "Local test".into(),
                review,
                keys::Mapping::Virtual,
                [0x71, 0x72, 0x73],
                workspace::Mode::Automatic,
            )
            .unwrap();
            Self { root, panel }
        }

        fn both_edits(&mut self) {
            assert!(!self.panel.command(0, true, VOLUME_DOWN));
            assert!(!self.panel.command(0, true, AUTO_E));
            assert!(self.panel.track_changed());
            assert!(self.panel.profile_edited());
        }

        fn saved(&self) -> (Option<Binding>, Option<Profile>) {
            (
                self.panel.bindings.load(self.panel.song.unwrap()).unwrap(),
                self.panel.profiles.load().unwrap(),
            )
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn untouched_fresh_and_saved_profiles_return_without_writes_or_prompt() {
        for saved in [false, true] {
            let mut f = Fixture::new(saved);
            let before = f.saved();
            assert!(f.panel.command(0, true, BACK));
            assert!(!f.panel.exit_pending());
            assert_eq!(f.saved(), before);
            assert!(!f.panel.live_active());
        }
    }

    #[test]
    fn back_and_escape_preserve_both_unsaved_drafts_until_explicit_discard() {
        let mut f = Fixture::new(true);
        let before = f.saved();
        f.both_edits();
        let drafts = (f.panel.binding.clone(), f.panel.profile.clone());
        let original_owner = f.panel.ui_owner;
        assert!(!f.panel.command(0, true, BACK));
        assert!(f.panel.exit_pending());
        assert_ne!(f.panel.ui_owner, original_owner);
        assert_eq!(f.panel.focused(), Some(EXIT_KEEP));
        for key in [PREVIEW, ARM, TARGET, SHOW_LIVE, VOLUME_DOWN] {
            assert!(!f.panel.button_enabled(key));
            assert!(!f.panel.command(0, true, key));
        }
        assert_eq!(f.saved(), before);
        assert!(!f.panel.command(0, true, BACK));
        assert!(!f.panel.exit_pending());
        assert_eq!((f.panel.binding.clone(), f.panel.profile.clone()), drafts);
        assert!(!f.panel.command(0, true, BACK));
        assert!(f.panel.command(0, true, EXIT_DISCARD));
        assert_eq!(f.saved(), before);
        assert_eq!(f.panel.binding, before.0);
        assert_eq!(Some(f.panel.profile.clone()), before.1);
    }

    #[test]
    fn binding_save_then_discard_keeps_saved_binding_and_previous_profile() {
        let mut f = Fixture::new(true);
        let before = f.saved();
        f.both_edits();
        let binding = f.panel.binding.clone();
        assert!(!f.panel.command(0, true, BACK));
        let owner = f.panel.ui_owner;
        assert!(!f.panel.command(0, true, SAVE_TRACK));
        assert_ne!(f.panel.ui_owner, owner);
        assert!(f.panel.exit_pending());
        assert!(!f.panel.button_enabled(SAVE_TRACK));
        assert!(f.panel.button_enabled(SAVE_PROFILE));
        assert_eq!(f.saved(), (binding.clone(), before.1.clone()));
        assert!(f.panel.command(0, true, EXIT_DISCARD));
        assert_eq!(f.saved(), (binding, before.1));
        assert!(f.panel.take_applied_mode().is_none());
    }

    #[test]
    fn profile_save_then_binding_save_retains_independent_baselines_and_mode_handoff() {
        let mut f = Fixture::new(false);
        let before = f.saved();
        f.both_edits();
        let binding = f.panel.binding.clone();
        let profile = f.panel.profile.clone();
        assert!(!f.panel.command(0, true, BACK));
        assert_eq!(f.panel.saving_mode(SAVE_PROFILE), Some(profile.mode));
        assert!(!f.panel.command(0, true, SAVE_PROFILE));
        assert_eq!(f.panel.take_applied_mode(), Some(profile.mode));
        assert_eq!(f.saved(), (before.0, Some(profile.clone())));
        assert!(!f.panel.button_enabled(SAVE_PROFILE));
        assert!(f.panel.command(0, true, SAVE_TRACK));
        assert!(!f.panel.exit_pending());
        assert_eq!(f.saved(), (binding, Some(profile)));
        assert!(!f.panel.live_active());
    }

    #[test]
    fn conflicting_save_keeps_prompt_and_draft_without_reverting_prior_success() {
        let mut f = Fixture::new(true);
        let (_, old_profile) = f.saved();
        f.both_edits();
        assert!(!f.panel.command(0, true, BACK));
        assert!(!f.panel.command(0, true, SAVE_TRACK));
        let stored_binding = f.saved().0;
        let mut competing = old_profile.clone().unwrap();
        competing.max_late_ms += 1;
        f.panel
            .profiles
            .save(&competing, old_profile.as_ref())
            .unwrap();
        let draft = f.panel.profile.clone();
        assert!(!f.panel.command(0, true, SAVE_PROFILE));
        assert!(f.panel.error);
        assert!(f.panel.exit_pending());
        assert_eq!(f.panel.profile, draft);
        assert_eq!(f.saved(), (stored_binding.clone(), Some(competing.clone())));
        assert!(f.panel.command(0, true, EXIT_DISCARD));
        assert_eq!(f.saved(), (stored_binding, Some(competing)));
    }

    #[test]
    fn draft_exit_keyboard_skips_saved_parts_and_return_keeps_draft() {
        let mut f = Fixture::new(true);
        assert!(!f.panel.command(0, true, VOLUME_DOWN));
        assert!(!f.panel.command(0, true, BACK));
        assert_eq!(f.panel.focused(), Some(EXIT_KEEP));
        f.panel.tab(false);
        assert_eq!(f.panel.focused(), Some(SAVE_TRACK));
        f.panel.tab(false);
        assert_eq!(f.panel.focused(), Some(EXIT_DISCARD));
        f.panel.tab(true);
        assert_eq!(f.panel.focused(), Some(SAVE_TRACK));
        f.panel.tab(true);
        assert_eq!(f.panel.focused(), Some(EXIT_KEEP));
        assert!(!f.panel.command(0, true, 13));
        assert!(!f.panel.exit_pending());
        assert!(f.panel.track_changed());
    }

    #[test]
    fn removal_defaults_to_cancel_and_preserves_unsaved_binding_and_profile() {
        for cancel in [BACK, 13, REMOVE_CANCEL] {
            let mut f = Fixture::new(true);
            let saved = f.saved();
            f.both_edits();
            let draft = f.panel.binding.clone();
            let profile = f.panel.profile.clone();
            let source = draft.as_ref().unwrap().path();
            let audio = fs::read(source).unwrap();
            let owner = f.panel.ui_owner;
            assert!(!f.panel.command(0, true, REMOVE));
            assert!(f.panel.removal_pending());
            assert_ne!(owner, f.panel.ui_owner);
            assert_eq!(f.panel.focused(), Some(REMOVE_CANCEL));
            assert!(f.panel.removal_lines()[0].contains("Local test"));
            assert!(f.panel.removal_lines()[1].contains("local.mp3"));
            for key in [
                SAVE_TRACK,
                SAVE_PROFILE,
                PREVIEW,
                ARM,
                SHOW_TRACKS,
                VOLUME_UP,
            ] {
                assert!(!f.panel.button_enabled(key));
                assert!(!f.panel.command(0, true, key));
            }
            assert!(!f.panel.command(0, true, cancel));
            assert!(!f.panel.removal_pending());
            assert_eq!(f.panel.focused(), Some(REMOVE));
            assert_eq!(f.panel.binding, draft);
            assert_eq!(f.panel.profile, profile);
            assert_eq!(f.saved(), saved);
            assert_eq!(fs::read(source).unwrap(), audio);
            assert!(!f.panel.command(0, true, REMOVE_CONFIRM));
            assert_eq!(f.panel.binding, draft);
        }
    }

    #[test]
    fn confirmed_removal_is_only_a_draft_until_explicit_save_and_can_be_discarded() {
        let mut f = Fixture::new(true);
        let saved = f.saved();
        let source = saved.0.as_ref().unwrap().path();
        let audio = fs::read(source).unwrap();
        assert!(!f.panel.command(0, true, REMOVE));
        let owner = f.panel.ui_owner;
        f.panel.tab(true);
        assert_eq!(f.panel.focused(), Some(REMOVE_CONFIRM));
        assert!(!f.panel.command(0, true, 13));
        assert_ne!(owner, f.panel.ui_owner);
        assert!(!f.panel.removal_pending());
        assert_eq!(f.panel.focused(), Some(SAVE_TRACK));
        assert!(f.panel.binding.is_none() && f.panel.track_changed());
        assert!(!f.panel.button_enabled(REMOVE));
        assert_eq!(f.saved(), saved);
        assert!(!f.panel.command(0, true, BACK));
        assert!(f.panel.exit_pending());
        assert!(f.panel.command(0, true, EXIT_DISCARD));
        assert_eq!(f.panel.binding, saved.0);
        assert_eq!(f.saved(), saved);
        assert_eq!(fs::read(source).unwrap(), audio);
    }

    #[test]
    fn confirmed_saved_removal_preserves_source_audio_and_independent_profile() {
        let mut f = Fixture::new(true);
        let saved = f.saved();
        let source = saved.0.as_ref().unwrap().path();
        let audio = fs::read(source).unwrap();
        assert!(!f.panel.command(0, true, REMOVE));
        assert!(!f.panel.command(0, true, REMOVE_CONFIRM));
        assert!(!f.panel.command(0, true, SAVE_TRACK));
        assert_eq!(f.saved(), (None, saved.1));
        assert!(!f.panel.track_changed());
        assert_eq!(fs::read(source).unwrap(), audio);
        assert!(f.panel.command(0, true, BACK));
        assert!(!f.panel.exit_pending());
    }

    #[test]
    fn confirmed_removal_cannot_delete_a_binding_updated_by_another_owner() {
        let mut f = Fixture::new(true);
        let saved = f.saved();
        let mut competing = saved.0.clone().unwrap();
        competing.settings.volume = 73;
        assert!(!f.panel.command(0, true, REMOVE));
        assert!(!f.panel.command(0, true, REMOVE_CONFIRM));
        f.panel.bindings.save(&competing, saved.0.as_ref()).unwrap();
        assert!(!f.panel.command(0, true, SAVE_TRACK));
        assert!(f.panel.error && f.panel.track_changed());
        assert_eq!(f.saved(), (Some(competing.clone()), saved.1.clone()));
        assert!(!f.panel.command(0, true, BACK));
        assert!(f.panel.command(0, true, EXIT_DISCARD));
        assert_eq!(f.saved(), (Some(competing), saved.1));
    }
}
