use super::*;
use crate::catalog_download::EnqueueOutcome;

fn view(revision: u64, ids: &[&str]) -> Arc<View> {
    Arc::new(View {
        revision,
        available: true,
        library_available: true,
        jobs: ids
            .iter()
            .map(|id| {
                let mut job = Job::default();
                job.id = (*id).into();
                job.title = Some("Same title".into());
                job
            })
            .collect(),
        ..View::default()
    })
}

fn browsing() -> Panel {
    let mut panel = Panel::new(true, None);
    panel.change_tab(3);
    panel.downloads = view(1, &["done-a", "waiting-b", "waiting-c", "waiting-d"]);
    panel.row = 2;
    panel.top = 1;
    panel.focus = Hit::Row(2);
    panel
}

fn draft(request: u64) -> Draft {
    Draft {
        item: domain::Item::new(
            SourceId::OnlineSequencer,
            "https://onlinesequencer.net/318701",
            "Fixture",
        )
        .unwrap(),
        destination: None,
        request: Some(request),
    }
}

#[test]
fn snapshot_replacement_retains_row_top_focus_and_retires_old_mouse_gesture() {
    let mut panel = browsing();
    panel.pressed = Some(Hit::Row(2));
    assert!(accept_view(
        &mut panel,
        &view(2, &["waiting-b", "waiting-c", "waiting-d"])
    ));
    assert_eq!(panel.jobs()[panel.row].id, "waiting-c");
    assert_eq!(panel.jobs()[panel.top].id, "waiting-b");
    assert_eq!(panel.focus, Hit::Row(1));
    assert_eq!(panel.pressed, None);
}

#[test]
fn status_only_updates_preserve_a_current_mouse_gesture_and_transport_focus() {
    let mut panel = browsing();
    panel.focus = Hit::QueueCancel;
    panel.pressed = Some(Hit::QueueCancel);
    let mut updated = panel.downloads.as_ref().clone();
    updated.revision += 1;
    Arc::make_mut(&mut updated.jobs)[0].state = crate::catalog_queue::State::Complete;
    assert!(accept_view(&mut panel, &Arc::new(updated)));
    assert_eq!((panel.row, panel.top), (2, 1));
    assert_eq!(panel.focus, Hit::QueueCancel);
    assert_eq!(panel.pressed, Some(Hit::QueueCancel));
    let unchanged = panel.downloads.clone();
    assert!(!accept_view(&mut panel, &unchanged));
}

#[test]
fn material_card_keeps_its_focus_while_the_underlying_queue_changes() {
    let mut panel = browsing();
    panel.material.open = true;
    panel.focus = Hit::MaterialBack;
    panel.pressed = Some(Hit::MaterialBack);
    assert!(accept_view(
        &mut panel,
        &view(2, &["waiting-b", "waiting-c", "waiting-d"])
    ));
    assert_eq!(panel.jobs()[panel.row].id, "waiting-c");
    assert_eq!(panel.jobs()[panel.top].id, "waiting-b");
    assert_eq!(panel.focus, Hit::MaterialBack);
    assert_eq!(panel.pressed, Some(Hit::MaterialBack));
    assert!(panel.material.open);
}

#[test]
fn rejected_enqueue_keeps_its_form_and_reconciles_the_underlying_queue() {
    let mut panel = browsing();
    panel.queue_draft = Some(draft(7));
    panel.focus = Hit::QueueConfirm;
    let mut updated = view(2, &["waiting-b", "waiting-c", "waiting-d"]);
    Arc::make_mut(&mut updated).last_enqueue = Some(EnqueueOutcome {
        request: 7,
        accepted: false,
        message: "Captured destination unavailable".into(),
    });
    assert!(accept_view(&mut panel, &updated));
    assert_eq!(panel.jobs()[panel.row].id, "waiting-c");
    assert_eq!(panel.jobs()[panel.top].id, "waiting-b");
    assert_eq!(panel.queue_draft.as_ref().unwrap().request, None);
    assert_eq!(panel.focus, Hit::QueueConfirm);
    assert!(panel.error);
    assert_eq!(panel.note, "Captured destination unavailable");
}

#[test]
fn accepted_enqueue_retains_its_explicit_navigation() {
    let mut panel = browsing();
    panel.change_tab(1);
    panel.row = 4;
    panel.top = 3;
    panel.queue_draft = Some(draft(7));
    panel.material.open = true;
    let mut updated = view(2, &["waiting-b", "waiting-c", "waiting-d", "new"]);
    Arc::make_mut(&mut updated).last_enqueue = Some(EnqueueOutcome {
        request: 7,
        accepted: true,
        message: "Job saved".into(),
    });
    assert!(accept_view(&mut panel, &updated));
    assert_eq!(panel.tab, 3);
    assert_eq!((panel.row, panel.top), (0, 0));
    assert_eq!(panel.focus, Hit::QueueStart);
    assert!(panel.queue_draft.is_none());
    assert!(!panel.material.open);
    assert_eq!(panel.note, "Job saved");
}

#[test]
fn accepted_enqueue_on_the_queue_retains_selection_and_its_new_button_focus() {
    let mut panel = browsing();
    panel.queue_draft = Some(draft(7));
    panel.focus = Hit::QueueConfirm;
    let mut updated = view(2, &["waiting-b", "waiting-c", "waiting-d", "new"]);
    Arc::make_mut(&mut updated).last_enqueue = Some(EnqueueOutcome {
        request: 7,
        accepted: true,
        message: "Job saved".into(),
    });
    assert!(accept_view(&mut panel, &updated));
    assert_eq!(panel.tab, 3);
    assert_eq!(panel.jobs()[panel.row].id, "waiting-c");
    assert_eq!(panel.jobs()[panel.top].id, "waiting-b");
    assert_eq!(panel.focus, Hit::QueueStart);
    assert!(panel.queue_draft.is_none());
    assert_eq!(panel.note, "Job saved");
}

#[test]
fn background_download_revision_cannot_change_another_catalog_tab() {
    let mut panel = browsing();
    panel.change_tab(1);
    panel.row = 8;
    panel.top = 6;
    panel.focus = Hit::Row(8);
    panel.pressed = Some(Hit::Row(8));
    assert!(accept_view(&mut panel, &view(2, &[])));
    assert_eq!((panel.row, panel.top), (8, 6));
    assert_eq!(panel.focus, Hit::Row(8));
    assert_eq!(panel.pressed, Some(Hit::Row(8)));
}

#[test]
fn clearing_all_rows_has_no_phantom_focused_job() {
    let mut panel = browsing();
    panel.pressed = Some(Hit::QueueCancel);
    assert!(accept_view(&mut panel, &view(2, &[])));
    assert_eq!((panel.row, panel.top), (0, 0));
    assert_eq!(panel.focus, Hit::Tab(3));
    assert_eq!(panel.pressed, None);
    assert!(panel.jobs().is_empty());
}
