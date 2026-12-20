//! State-only ownership/selection checks. No window or helper is executed.
use super::*;
use pianino_neon::draft_transfer::Plan;

fn index(kind: IndexKind) -> Index {
    let rows = (0..4)
        .map(|id| {
            format!(
                r#"{{"Id":"{id:032x}","DocumentKey":"{}","Signature":"{}","Bytes":17}}"#,
                "A".repeat(64),
                "B".repeat(64),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    Index::from_bytes(kind, format!("[{rows}]").as_bytes()).unwrap()
}

fn panel() -> Panel {
    let mut panel = Panel {
        draft: true,
        history: true,
        from: Some(PathBuf::from("old-history")),
        to: Some(PathBuf::from("archives")),
        epoch: 61,
        ..Panel::default()
    };
    panel
        .accept_history_index(index(IndexKind::Primary))
        .unwrap();
    panel
}

// The state owns Plan as an opaque verified result. Protocol identity is tested
// separately by Plan::parse_history; this real existing manifest is sufficient
// to exercise clearing the proposal and archive capabilities here.
fn proposal() -> Plan {
    let manifest = include_str!(
        "../../../../../progress/studio-3187-20261219-j/native/draft-bridge-v2/v2-valid/archive/draft.manifest"
    );
    let digest = hex(&pianino_midi::project_file::sha256(manifest.as_bytes()));
    Plan::parse(&format!(
        "{manifest}Черновики SHA-256: {digest}\nТолько предложение. Источник не изменён.\n"
    ))
    .unwrap()
}

#[test]
fn history_list_needs_explicit_selection_and_paging_never_reuses_a_row_number() {
    let mut panel = panel();
    assert!(panel.history_browsing());
    assert!(panel.history_state.selected.is_none());
    assert!(!panel.enabled(10) && !panel.visible(11));
    panel.choose_history_entry(19);
    let first = panel.history_state.capture().unwrap();
    assert_eq!(first.entry.id, format!("{:032x}", 0));
    assert!(panel.enabled(10));
    let before = panel.accessibility_revision();
    panel.page_history(23);
    assert_ne!(panel.accessibility_revision(), before);
    assert!(panel.history_state.selected.is_none());
    assert!(!panel.enabled(10) && !panel.chosen(19));
    assert!(panel.visible(19) && !panel.visible(20));
    panel.choose_history_entry(19);
    assert_eq!(
        panel.history_state.capture().unwrap().entry.id,
        format!("{:032x}", 3)
    );
    assert_ne!(panel.history_state.capture().unwrap(), first);
    panel.page_history(22);
    assert!(panel.history_state.selected.is_none());
    assert!(!panel.enabled(22) && panel.enabled(23));
}

#[test]
fn history_selection_survives_reordering_by_id_but_rejects_a_changed_index_or_row() {
    let mut panel = panel();
    panel.choose_history_entry(19);
    let selected = panel.history_state.capture().unwrap();
    panel
        .history_state
        .index
        .as_mut()
        .unwrap()
        .entries
        .swap(0, 1);
    assert_eq!(panel.history_state.selected_position(), Some(1));
    assert_eq!(panel.history_state.capture().unwrap(), selected);
    panel.history_state.index.as_mut().unwrap().digest[0] ^= 1;
    assert!(panel.history_state.capture().is_err());
    panel.history_state.index.as_mut().unwrap().digest[0] ^= 1;
    panel.history_state.index.as_mut().unwrap().entries[1].bytes += 1;
    assert!(panel.history_state.capture().is_err());
    panel.history_state.index.as_mut().unwrap().entries[1].bytes -= 1;
    panel.history_state.kind = IndexKind::Backup;
    assert!(panel.history_state.capture().is_err());
}

#[test]
fn history_index_switch_and_mode_switch_revoke_all_prior_choices() {
    let mut panel = panel();
    panel.choose_history_entry(20);
    panel.drafts.plan = Some(proposal());
    let before = panel.accessibility_revision();
    panel.choose_history_index(18);
    assert_ne!(panel.accessibility_revision(), before);
    assert_eq!(panel.history_state.kind, IndexKind::Backup);
    assert!(panel.history_state.index.is_none() && panel.history_state.selected.is_none());
    assert!(panel.drafts.plan.is_none() && !panel.ready());
    assert!(panel.chosen(18) && !panel.chosen(17));
    assert!(panel.enabled(10));
    let before = panel.accessibility_revision();
    panel.toggle_history();
    assert_ne!(panel.accessibility_revision(), before);
    assert!(!panel.history_mode() && panel.draft);
    assert!(panel.from.is_none());
    assert!(!panel.visible(17) && !panel.visible(19));
}

#[test]
fn history_return_from_archive_keeps_identity_and_page_but_revokes_opening() {
    let mut panel = panel();
    panel.page_history(23);
    panel.choose_history_entry(19);
    let selected = panel.history_state.capture().unwrap();
    panel.drafts.plan = Some(proposal());
    panel.drafts.archive = Some(PathBuf::from("verified-archive"));
    panel.done = true;
    let before = panel.accessibility_revision();
    panel.back_history();
    assert_ne!(panel.accessibility_revision(), before);
    assert_eq!(panel.history_state.capture().unwrap(), selected);
    assert_eq!(panel.history_state.page, 1);
    assert_eq!(panel.focus, 19);
    assert!(panel.history_browsing() && !panel.done && !panel.ready());
    assert!(panel.drafts.plan.is_none() && panel.drafts.archive.is_none());
    assert!(!panel.visible(11) && !panel.enabled(11));
    assert!((6..=8).chain(13..=15).all(|key| !panel.enabled(key)));
}

#[test]
fn history_folder_changes_revoke_proposal_and_source_changes_clear_the_list() {
    let mut panel = panel();
    panel.choose_history_entry(20);
    let selected = panel.history_state.capture().unwrap();
    panel.drafts.plan = Some(proposal());
    panel.set_draft_path(PathBuf::from("other-archives"), 5);
    assert_eq!(panel.history_state.capture().unwrap(), selected);
    assert!(panel.drafts.plan.is_none() && panel.drafts.archive.is_none());
    panel.drafts.plan = Some(proposal());
    panel.set_draft_path(PathBuf::from("other-history"), 3);
    assert!(panel.history_state.index.is_none() && panel.history_state.selected.is_none());
    assert!(panel.drafts.plan.is_none() && !panel.ready());
    assert_eq!(panel.history_state.page, 0);
}

#[test]
fn history_listing_is_available_before_destination_and_empty_index_is_not_a_plan() {
    let mut panel = Panel {
        draft: true,
        history: true,
        from: Some(PathBuf::from("old-history")),
        ..Panel::default()
    };
    assert!(panel.enabled(10) && panel.enabled(24));
    panel
        .accept_history_index(index(IndexKind::Primary))
        .unwrap();
    panel.choose_history_entry(19);
    assert!(!panel.enabled(10));
    panel.to = Some(PathBuf::from("archives"));
    assert!(panel.enabled(10));
    panel
        .accept_history_index(Index::from_bytes(IndexKind::Primary, b"[]").unwrap())
        .unwrap();
    assert_eq!(panel.history_state.count(), 0);
    assert!(panel.history_state.index.is_some() && panel.history_state.selected.is_none());
    assert!(!panel.enabled(10) && !panel.ready());
    assert!(panel.note.contains("нет версий"));
    assert!(
        panel
            .accept_history_index(index(IndexKind::Backup))
            .is_err()
    );
    assert_eq!(panel.history_state.kind, IndexKind::Primary);
    assert_eq!(panel.history_state.count(), 0);
}

#[test]
fn history_tab_order_follows_index_and_rows_before_confirmation() {
    let mut panel = panel();
    panel.choose_history_entry(19);
    panel.focus = 3;
    for expected in [5, 17, 18, 24, 19, 20, 21, 23, 9, 10, 0] {
        panel.advance_focus(false);
        assert_eq!(panel.focus, expected);
    }
    for expected in [10, 9, 23, 21, 20, 19, 24, 18, 17, 5, 3] {
        panel.advance_focus(true);
        assert_eq!(panel.focus, expected);
    }
    panel.history = false;
    panel.focus = 3;
    panel.advance_focus(false);
    assert_eq!(panel.focus, 5);
}
