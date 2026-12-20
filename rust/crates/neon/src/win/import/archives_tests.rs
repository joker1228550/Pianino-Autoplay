//! Saved-archive ownership checks without opening a native window.
use super::*;

const MANIFEST: &str = include_str!(
    "../../../../../progress/studio-3187-20261219-j/native/draft-bridge-v2/v2-valid/archive/draft.manifest"
);

fn archive() -> Archive {
    Archive::parse_report(&Archive::report(MANIFEST.as_bytes(), None).unwrap()).unwrap()
}

fn panel() -> Panel {
    let mut panel = Panel {
        draft: true,
        epoch: 42,
        ..Panel::default()
    };
    panel.toggle_archive();
    panel.set_draft_path(PathBuf::from("C:/Музыка/Сохранённый архив"), 3);
    panel
}

#[test]
fn saved_archive_needs_only_its_selected_folder_and_never_selects_a_project() {
    let mut panel = panel();
    assert!(panel.archive_mode() && !panel.history_mode());
    assert!(panel.to.is_none() && panel.profile.is_none());
    assert!(panel.enabled(10));
    assert!(!panel.visible(4) && !panel.visible(5));
    assert!(!panel.archive_verified() && !panel.enabled(11));
    panel
        .accept_saved_archive(panel.from.clone().unwrap(), archive())
        .unwrap();
    assert!(panel.archive_verified() && panel.done && !panel.ready());
    assert!(panel.enabled(6) && panel.enabled(8) && panel.enabled(13));
    assert!(!panel.enabled(7) && !panel.enabled(14) && !panel.enabled(15));
    assert!(!panel.enabled(11));
    assert!((6..=8).chain(13..=15).all(|key| !panel.chosen(key)));
    panel.choose_draft(13);
    assert!(panel.enabled(11) && panel.chosen(13));
    assert!(panel.to.is_none());
}

#[test]
fn late_archive_cannot_install_into_another_folder_or_transfer_mode() {
    let mut panel = panel();
    let source = panel.from.clone().unwrap();
    let epoch = panel.accessibility_revision();
    panel.set_draft_path(PathBuf::from("C:/Музыка/Другой архив"), 3);
    assert_ne!(panel.accessibility_revision(), epoch);
    assert!(panel.accept_saved_archive(source, archive()).is_err());
    assert!(!panel.archive_verified() && !panel.enabled(11));
    let source = panel.from.clone().unwrap();
    panel.toggle_archive();
    assert!(!panel.archive_mode());
    assert!(panel.accept_saved_archive(source, archive()).is_err());
    assert!(panel.archive_state.is_none());
}

#[test]
fn changing_archive_or_origin_mode_revokes_metadata_and_prior_project_choice() {
    for history in [false, true] {
        let mut panel = panel();
        panel
            .accept_saved_archive(panel.from.clone().unwrap(), archive())
            .unwrap();
        panel.choose_draft(6);
        let old = panel.accessibility_revision();
        if history {
            panel.toggle_history();
            assert!(panel.history_mode() && !panel.archive_mode());
        } else {
            panel.set_draft_path(PathBuf::from("C:/Музыка/Второй архив"), 3);
        }
        assert_ne!(panel.accessibility_revision(), old);
        assert!(panel.archive_state.is_none() && !panel.archive_verified());
        assert!(!panel.enabled(11) && !panel.chosen(6));
        assert!(!panel.done && !panel.ready());
    }
}

#[test]
fn archive_keyboard_traversal_skips_hidden_destination_and_reaches_project_selection() {
    let mut panel = panel();
    panel.focus = 3;
    panel.advance_focus(false);
    assert_eq!(panel.focus, 9);
    panel
        .accept_saved_archive(panel.from.clone().unwrap(), archive())
        .unwrap();
    panel.focus = 3;
    panel.advance_focus(false);
    assert_eq!(panel.focus, 6);
    panel.advance_focus(true);
    assert_eq!(panel.focus, 3);
    panel.focus = 16;
    panel.advance_focus(false);
    assert_eq!(panel.focus, 25);
    panel.advance_focus(false);
    assert_eq!(panel.focus, 26);
}

#[test]
fn failed_recheck_revokes_saved_archive_without_falling_back_to_old_metadata() {
    let mut panel = panel();
    panel
        .accept_saved_archive(panel.from.clone().unwrap(), archive())
        .unwrap();
    panel.choose_draft(6);
    let old = panel.accessibility_revision();
    panel.error("Архив изменился".into());
    assert!(panel.failed && !panel.archive_verified());
    assert!(panel.archive_state.is_none() && !panel.done && !panel.ready());
    assert!(!panel.enabled(11) && !panel.chosen(6));
    assert!(panel.enabled(10));
    assert_ne!(panel.accessibility_revision(), old);
}

#[test]
fn saved_project_actions_require_the_exact_inspected_owner_not_only_a_reused_plan() {
    let mut panel = panel();
    panel
        .accept_saved_archive(panel.from.clone().unwrap(), archive())
        .unwrap();
    panel.archive_state = None;
    assert!(!panel.archive_verified());
    panel.choose_draft(6);
    assert!(!panel.chosen(6) && !panel.enabled(6) && !panel.enabled(11));
    assert!(panel.drafts.plan.is_some() && panel.drafts.archive.is_some());
}
