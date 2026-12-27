use super::*;

#[test]
fn history_restore_keeps_both_provider_drafts_and_requires_explicit_search() {
    let mut panel = Panel::new(true, None);
    let mut online = Query::new(SourceId::OnlineSequencer, "Earlier MIDI query").unwrap();
    online.sort = 4;
    online.period = 2;
    online.filter = 1;
    online.page = 5;
    let virtual_piano = Query::new(SourceId::VirtualPiano, "Earlier letter query").unwrap();
    panel
        .session
        .history_mut()
        .remember(online.clone())
        .unwrap();
    panel
        .session
        .history_mut()
        .remember(virtual_piano.clone())
        .unwrap();
    let history = panel.session.history().encode().unwrap();
    panel.query.search = "Unsubmitted MIDI draft".into();
    panel.change_tab(2);
    let identity = panel.history_action_identity();
    assert!(panel.restore_history());
    assert_eq!(panel.tab, 1);
    assert_eq!(panel.query, virtual_piano);
    assert_eq!(panel.focus, Hit::Search);
    assert_eq!(
        panel.drafts[SourceId::OnlineSequencer.index()].search,
        "Unsubmitted MIDI draft"
    );
    assert!(panel.pending.is_none() && panel.job.is_none() && panel.prefetch_due.is_none());
    assert_eq!(panel.rows(), 0);
    assert_eq!(panel.session.history().encode().unwrap(), history);
    panel.switch_source(SourceId::OnlineSequencer);
    assert_eq!(panel.query.search, "Unsubmitted MIDI draft");
    panel.change_tab(2);
    panel.position(1, 3);
    assert_ne!(panel.history_action_identity(), identity);
    assert!(panel.restore_history());
    assert_eq!(panel.query, online);
    assert_eq!((panel.row, panel.top), (0, 0));
    assert_eq!(panel.rows(), 0);
    assert_eq!(panel.session.history().encode().unwrap(), history);
    assert_eq!((panel.search_started, panel.prefetch_started), (0, 0));
    panel.search();
    assert_eq!(panel.pending.as_ref().unwrap().query, online);
    assert!(panel.session.view().loading);
    panel.cancel();
    panel.change_tab(2);
    panel.closing = true;
    assert!(!panel.restore_history());
}

#[test]
fn virtual_piano_enqueue_captures_its_provider_in_search_material_and_queue() {
    let mut panel = Panel::new(true, None);
    panel.change_tab(1);
    panel.switch_source(SourceId::VirtualPiano);
    panel.query.search = "fixture".into();
    let request = panel.session.begin(panel.query.clone(), 0).unwrap();
    let mut page = domain::Page::new(&panel.query);
    let item = domain::Item::new(
        SourceId::VirtualPiano,
        "https://virtualpiano.net/music-sheet/fixture-vp-one/",
        "Selected VP sheet",
    )
    .unwrap();
    page.items.push(item.clone());
    panel.session.accept(&request, Ok(page), 1).unwrap();
    panel.position(0, 1);
    panel.downloads = Arc::new(View {
        available: true,
        library_available: true,
        ..View::default()
    });
    assert!(panel.can_prepare());
    assert!(panel.can_queue());
    assert_eq!(panel.queue_item().as_ref(), Some(&item));
    panel.material.open = true;
    panel.material.item = Some(item.clone());
    assert_eq!(panel.material.provider(), Some(SourceId::VirtualPiano));
    assert_eq!(panel.queue_item().as_ref(), Some(&item));
    assert!(panel.can_queue());
    let controls = canvas::Layout::new(880, 520, 96).catalog_controls(&panel);
    assert!(
        controls
            .iter()
            .any(|c| c.hit == Hit::QueueEnqueue && c.enabled)
    );
    panel.material.open = false;
    let mut job = Job::default();
    job.id = "vp-job".into();
    job.url = item.id.clone();
    job.title = Some(item.title.clone());
    panel.downloads = Arc::new(View {
        jobs: vec![job].into(),
        ..panel.downloads.as_ref().clone()
    });
    panel.change_tab(3);
    assert!(panel.can_queue());
    assert_eq!(panel.queue_item().as_ref(), Some(&item));
    panel.stage_link();
    assert_eq!(panel.take_link().unwrap().url, item.id);
    assert!(!panel.material.open);
}

#[test]
fn pending_start_and_running_queue_prevent_competing_manual_material_fetch() {
    let mut panel = Panel::new(true, None);
    panel.change_tab(1);
    panel.material.open = true;
    let layout = canvas::Layout::new(880, 520, 96);
    for (pending, running) in [(true, false), (false, true)] {
        panel.downloads = Arc::new(View {
            commands_pending: pending,
            running,
            ..View::default()
        });
        assert!(!panel.queue_idle());
        assert!(
            layout
                .catalog_controls(&panel)
                .iter()
                .any(|control| { control.hit == Hit::MaterialCancel && !control.enabled })
        );
    }
    panel.downloads = Arc::new(View::default());
    assert!(panel.queue_idle());
    assert!(
        layout
            .catalog_controls(&panel)
            .iter()
            .any(|control| { control.hit == Hit::MaterialCancel && control.enabled })
    );
}

#[test]
fn provider_drafts_keep_original_defaults_without_triggering_search() {
    let mut panel = Panel::new(true, None);
    assert_eq!(
        (panel.query.sort, panel.query.period, panel.query.filter),
        (1, 4, 3)
    );
    panel.change_tab(1);
    panel.type_text("Muse");
    panel.query.sort = 4;
    let original = panel.query.clone();
    panel.switch_source(SourceId::VirtualPiano);
    panel.type_text("moonlight");
    panel.switch_source(SourceId::OnlineSequencer);
    assert_eq!(panel.query, original);
    assert!(panel.session.history().entries().is_empty());
    assert!(!panel.busy());
    panel.switch_source(SourceId::VirtualPiano);
    assert_eq!(panel.query.search, "moonlight");
    assert_eq!(
        (panel.query.sort, panel.query.period, panel.query.filter),
        (1, 1, 1)
    );
}

#[test]
fn restored_query_and_selection_match_the_visible_card() {
    let mut panel = Panel::new(true, None);
    panel.change_tab(1);
    panel.query.search = "Muse".into();
    let request = panel.session.begin(panel.query.clone(), 0).unwrap();
    let mut page = domain::Page::new(&panel.query);
    for id in [318701, 318702] {
        page.items.push(
            domain::Item::new(
                SourceId::OnlineSequencer,
                &format!("https://onlinesequencer.net/{id}"),
                "Muse",
            )
            .unwrap(),
        );
    }
    panel.session.accept(&request, Ok(page), 1).unwrap();
    panel.position(1, 1);
    panel.change_tab(0);
    panel.change_tab(1);
    assert_eq!((panel.row, panel.top), (1, 1));
    assert_eq!(
        panel.session.view().selected_item().unwrap().id,
        "https://onlinesequencer.net/318702"
    );
    panel.search();
    assert_eq!((panel.row, panel.top), (1, 1));
    panel.cancel();
    assert!(panel.pending.is_none());
    panel.focus = Hit::Search;
    panel.type_text(" piano");
    assert_eq!((panel.row, panel.top), (1, 1));
    panel.char_unit(8);
    assert_eq!((panel.row, panel.top), (1, 1));
    assert_eq!(
        panel.session.view().selected_item().unwrap().id,
        "https://onlinesequencer.net/318702"
    );
}

#[test]
fn search_input_accepts_surrogate_pair_and_rejects_control_or_oversize_paste() {
    let mut panel = Panel::new(true, None);
    panel.change_tab(1);
    panel.char_unit(0xd83c);
    panel.char_unit(0xdfb9);
    assert_eq!(panel.query.search, "🎹");
    panel.type_text("\r\nnot a query");
    assert_eq!(panel.query.search, "🎹");
    panel.select_all = true;
    panel.type_text(&"я".repeat(200));
    assert_eq!(panel.query.search.encode_utf16().count(), 200);
    panel.type_text("!");
    assert_eq!(panel.query.search.encode_utf16().count(), 200);
    panel.char_unit(8);
    assert_eq!(panel.query.search.chars().count(), 199);
}

#[test]
fn cancelled_or_other_source_result_cannot_update_panel_or_history() {
    let mut panel = Panel::new(true, None);
    panel.change_tab(1);
    panel.search();
    let old = panel.pending.clone().unwrap();
    panel.cancel();
    panel.session.switch_source(SourceId::VirtualPiano);
    panel.query = panel.session.view().query.clone();
    let history = panel.session.history().encode().unwrap();
    assert!(
        !panel
            .session
            .accept(&old, Ok(domain::Page::new(&old.query)), 10)
            .unwrap()
    );
    assert!(panel.session.view().page.is_none());
    assert_eq!(panel.session.history().encode().unwrap(), history);
    assert_eq!(panel.query.source, SourceId::VirtualPiano);
}

#[test]
fn disabled_provider_controls_cannot_be_selected_by_tab() {
    let mut panel = Panel::new(true, None);
    panel.change_tab(1);
    panel.session.switch_source(SourceId::VirtualPiano);
    panel.query = panel.session.view().query.clone();
    let layout = canvas::Layout::new(880, 660, 96);
    let controls = layout.catalog_controls(&panel);
    for hit in [Hit::Sort, Hit::Period, Hit::Filter] {
        assert!(controls.iter().any(|c| c.hit == hit && !c.enabled));
    }
    assert!(
        controls
            .iter()
            .filter(|c| c.enabled)
            .all(|c| !matches!(c.hit, Hit::Sort | Hit::Period | Hit::Filter))
    );
}

#[test]
fn compact_catalog_controls_keep_disjoint_hit_rectangles_at_supported_scales() {
    let mut panel = Panel::new(true, None);
    for (w, h, dpi) in [
        (850, 500, 96),
        (880, 520, 96),
        (720, 450, 96),
        (1280, 720, 144),
    ] {
        let layout = canvas::Layout::new(w, h, dpi);
        let (logical_width, logical_height) = layout.logical_point(w, h);
        for tab in 0..6 {
            panel.tab = tab.min(3);
            panel.material.open = tab == 4;
            panel.queue_draft = (tab == 5).then(|| downloads::Draft {
                item: domain::Item::new(
                    SourceId::OnlineSequencer,
                    "https://onlinesequencer.net/318701",
                    "Captured title",
                )
                .unwrap(),
                destination: None,
                request: None,
            });
            let controls = layout.catalog_controls(&panel);
            for (i, a) in controls.iter().enumerate() {
                let [x, y, width, height] = a.rect;
                assert!(
                    x >= 0
                        && y >= 0
                        && width > 0
                        && height > 0
                        && x + width <= logical_width + 1
                        && y + height <= logical_height + 1
                );
                for b in controls.iter().skip(i + 1) {
                    let [bx, by, bw, bh] = b.rect;
                    assert!(
                        x + width <= bx || bx + bw <= x || y + height <= by || by + bh <= y,
                        "overlapping {:?} and {:?} at {w}x{h}, tab {tab}",
                        a.hit,
                        b.hit
                    );
                }
            }
        }
    }
}

#[test]
fn queue_draft_keeps_captured_item_and_ignores_hidden_search_input() {
    let mut panel = Panel::new(true, None);
    panel.change_tab(1);
    panel.query.search = "Original search".into();
    let item = domain::Item::new(
        SourceId::OnlineSequencer,
        "https://onlinesequencer.net/318701",
        "Captured title",
    )
    .unwrap();
    panel.queue_draft = Some(downloads::Draft {
        item: item.clone(),
        destination: None,
        request: None,
    });
    panel.focus = Hit::Search;
    panel.select_all = true;
    panel.type_text("replacement");
    panel.char_unit(8);
    panel.char_unit(0x41);
    assert_eq!(panel.query.search, "Original search");
    assert_eq!(panel.queue_draft.as_ref().unwrap().item, item);
    let layout = canvas::Layout::new(880, 520, 96);
    assert!(layout.catalog_controls(&panel).iter().all(|c| {
        matches!(
            c.hit,
            Hit::Stop | Hit::QueueDestination | Hit::QueueDraftCancel | Hit::QueueConfirm
        )
    }));
}

#[test]
fn prepared_job_can_retry_but_published_result_cannot_cancel() {
    let mut panel = Panel::new(true, None);
    panel.change_tab(3);
    let mut job = Job::default();
    job.id = "captured-job".into();
    job.state = crate::catalog_queue::State::Downloading;
    let mut view = View {
        available: true,
        library_available: true,
        jobs: vec![job].into(),
        error: true,
        ..View::default()
    };
    let layout = canvas::Layout::new(880, 520, 96);
    for (stage, cancel, retry) in [
        (Stage::Prepared, true, true),
        (Stage::ReceiptPending, false, true),
        (Stage::Publishing, false, false),
    ] {
        view.active = Some(crate::catalog_download::Active {
            id: "captured-job".into(),
            stage,
            cancel_requested: false,
            published_id: (stage == Stage::ReceiptPending).then_some(1),
        });
        panel.downloads = Arc::new(view.clone());
        let controls = layout.catalog_controls(&panel);
        assert_eq!(
            controls
                .iter()
                .find(|c| c.hit == Hit::QueueCancel)
                .unwrap()
                .enabled,
            cancel
        );
        assert_eq!(
            controls
                .iter()
                .find(|c| c.hit == Hit::QueueRetry)
                .unwrap()
                .enabled,
            retry
        );
    }
    view.commands_pending = true;
    panel.downloads = Arc::new(view);
    assert!(
        layout
            .catalog_controls(&panel)
            .iter()
            .filter(|c| { matches!(c.hit, Hit::QueueRetry | Hit::QueueClear | Hit::QueueStart) })
            .all(|c| !c.enabled)
    );
    let mut pending_cancel = panel.downloads.as_ref().clone();
    pending_cancel.active.as_mut().unwrap().stage = Stage::Fetching;
    panel.downloads = Arc::new(pending_cancel);
    assert!(
        layout
            .catalog_controls(&panel)
            .iter()
            .find(|c| c.hit == Hit::QueueCancel)
            .unwrap()
            .enabled
    );
}

#[test]
fn queue_confirmation_waits_for_its_own_durable_outcome_and_preserves_rejected_draft() {
    let mut panel = Panel::new(true, None);
    panel.change_tab(1);
    panel.queue_draft = Some(downloads::Draft {
        item: domain::Item::new(
            SourceId::OnlineSequencer,
            "https://onlinesequencer.net/318701",
            "Captured title",
        )
        .unwrap(),
        destination: Some(7),
        request: Some(4),
    });
    let mut view = View {
        last_enqueue: Some(crate::catalog_download::EnqueueOutcome {
            request: 3,
            accepted: true,
            message: "Earlier job saved".into(),
        }),
        ..View::default()
    };
    assert!(!downloads::accept_draft_result(&mut panel, &view));
    assert_eq!(panel.queue_draft.as_ref().unwrap().request, Some(4));
    view.last_enqueue = Some(crate::catalog_download::EnqueueOutcome {
        request: 4,
        accepted: false,
        message: "Target collection was removed".into(),
    });
    assert!(downloads::accept_draft_result(&mut panel, &view));
    let draft = panel.queue_draft.as_mut().unwrap();
    assert_eq!(draft.item.id, "https://onlinesequencer.net/318701");
    assert_eq!(draft.destination, Some(7));
    assert_eq!(draft.request, None);
    draft.request = Some(5);
    assert_eq!(panel.tab, 1);
    assert!(panel.error);
    view.last_enqueue = Some(crate::catalog_download::EnqueueOutcome {
        request: 5,
        accepted: true,
        message: "Job saved".into(),
    });
    assert!(downloads::accept_draft_result(&mut panel, &view));
    assert!(panel.queue_draft.is_none());
    assert_eq!(panel.tab, 3);
    assert!(!panel.error);
}

#[test]
fn passive_catalog_owner_keeps_navigation_and_selection_available() {
    let mut panel = Panel::new(true, None);
    panel.change_tab(1);
    panel.query.search = "Muse".into();
    let request = panel.session.begin(panel.query.clone(), 0).unwrap();
    let mut shown = domain::Page::new(&request.query);
    shown.has_more = true;
    shown.items.push(
        domain::Item::new(
            SourceId::OnlineSequencer,
            "https://onlinesequencer.net/318701",
            "Current",
        )
        .unwrap(),
    );
    panel.session.accept(&request, Ok(shown), 1).unwrap();
    panel.restore_position();
    let next = panel.session.begin_prefetch(2).unwrap();
    let mut reply = domain::Page::new(&next.query);
    reply.items.push(
        domain::Item::new(
            SourceId::OnlineSequencer,
            "https://onlinesequencer.net/318702",
            "Next",
        )
        .unwrap(),
    );
    panel.job = Some(worker::Search {
        request: next,
        prefetch: true,
        cancel: Arc::new(AtomicBool::new(false)),
        work: std::thread::spawn(move || Ok(reply)),
    });
    let layout = canvas::Layout::new(880, 520, 96);
    assert!(!panel.busy());
    assert!(panel.polls());
    assert!(
        layout
            .catalog_controls(&panel)
            .iter()
            .any(|c| c.hit == Hit::Next && c.enabled)
    );
    let history = panel.session.history().encode().unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    while panel.job.is_some() {
        assert!(Instant::now() < deadline);
        panel.tick();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(panel.session.history().encode().unwrap(), history);
    assert_eq!(panel.session.view().query.page, 1);
    assert_eq!(panel.session.cache_len(), 2);
    assert!(!panel.polls());
    // Normal navigation adopts the exact passive page without a new fetch.
    panel.query.page = 2;
    panel.navigate();
    assert!(!panel.busy());
    assert!(panel.session.view().from_cache);
    assert_eq!(panel.session.view().selected_item().unwrap().title, "Next");
}
