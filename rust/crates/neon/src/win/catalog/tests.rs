use super::*;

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
        for tab in 0..5 {
            panel.tab = tab.min(3);
            panel.material.open = tab == 4;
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
