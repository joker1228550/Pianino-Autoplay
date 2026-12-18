use super::*;

fn online() -> Query {
    Query::new(SourceId::OnlineSequencer, "fixture").unwrap()
}
fn virtual_piano() -> Query {
    Query::new(SourceId::VirtualPiano, "fixture").unwrap()
}

#[test]
fn reference_cards_keep_independent_exact_and_unknown_metrics() {
    let bytes = include_bytes!("fixtures/online-sequencer.html");
    let page = parse(&online(), bytes).unwrap();
    assert_eq!(page.items.len(), 2);
    assert!(page.has_more);
    assert_eq!(page.items[0].id, "https://onlinesequencer.net/318701");
    assert_eq!(page.items[0].title, "Fixture Etude & Echo");
    assert_eq!(page.items[0].author.as_deref(), Some("Fixture Author"));
    assert_eq!(page.items[0].metadata.duration.as_deref(), Some("1:23"));
    assert_eq!(page.items[0].metadata.notes, Some(1234));
    assert_eq!(page.items[0].metadata.plays, Some(0));
    assert_eq!(page.items[0].metadata.downloads, Some(4567));
    assert_eq!(page.items[1].metadata.notes, Some(88));
    assert_eq!(page.items[1].metadata.plays, None);
    assert_eq!(page.items[1].metadata.downloads, None);
    assert_eq!(page.items[1].metadata.duration, None);
    assert_eq!(page.items[1].author, None);
}

#[test]
fn hidden_template_and_disabled_pagination_never_add_rows_or_pages() {
    for extra in [
        "<!-- <div class='sequence-card'><a href='/99'>Hidden</a></div><a rel='next' href='/sequences?page=2'>next</a> -->",
        "<script>var html=\"<div class='sequence-card'><a href='/99'>Hidden</a></div>\";</script>",
        "<template><div class='sequence-card'><a href='/99'>Hidden</a></div><a rel='next' href='/sequences?page=2'>next</a></template>",
        "<div hidden><div class='sequence-card'><a href='/99'>Hidden</a></div><a rel='next' href='/sequences?page=2'>next</a></div>",
        "<div class='pagination'><li class='disabled'><a href='/sequences?page=2'>next</a></li></div>",
        "<div class='pagination' style='display: none !important'><a href='/sequences?page=2'>next</a></div>",
        "<a rel='next' href='https://evil.example/sequences?page=2'>next</a>",
    ] {
        let html = format!("<div class='sequences-list'>No sequences found</div>{extra}");
        let page = parse(&online(), html.as_bytes()).unwrap();
        assert!(page.items.is_empty(), "{extra}");
        assert!(!page.has_more, "{extra}");
    }
}

#[test]
fn stale_markup_denial_and_legitimate_empty_are_distinct() {
    for html in [
        "",
        "<main>No results</main>",
        "<div class='sequence-card'><span>Loading</span></div>",
        "<div class='sequences-list'></div>",
        "<div class='sequences-list'><span>Loading...</span></div>",
        "<div class='sequences-list'><article><a href='/other'>Changed row</a></article></div>",
    ] {
        assert_eq!(
            parse(&online(), html.as_bytes()),
            Err(Failure::ChangedMarkup)
        );
    }
    assert!(
        parse(
            &online(),
            b"<div id='sequences-list'>No results found</div>"
        )
        .unwrap()
        .items
        .is_empty()
    );
    for html in [
        "<title>Just a moment...</title>",
        "<title>Verify you are human</title>",
        "<div id='cf-chl-widget'></div>",
    ] {
        assert_eq!(
            parse(&online(), html.as_bytes()),
            Err(Failure::BrowserRequired)
        );
    }
    assert_eq!(classify(403, None), Err(Failure::Denied(403)));
    assert_eq!(classify(404, None), Err(Failure::NotFound));
    assert_eq!(
        classify(429, Some(Duration::from_secs(37))),
        Err(Failure::RateLimited {
            retry_after_secs: Some(37)
        })
    );
    assert_eq!(classify(302, None), Err(Failure::Redirect));
    assert_eq!(classify(500, None), Err(Failure::Http(500)));
}

#[test]
fn virtual_piano_live_derived_schema_preserves_empty_and_rejects_foreign_links() {
    let page = parse(
        &virtual_piano(),
        include_bytes!("fixtures/virtual-piano.json"),
    )
    .unwrap();
    assert_eq!(page.items.len(), 2);
    assert!(!page.has_more);
    assert!(
        page.items
            .iter()
            .all(|i| i.id.starts_with("https://virtualpiano.net/music-sheet/"))
    );
    assert!(page.items.iter().all(|i| i.metadata == Default::default()));
    assert!(parse(&virtual_piano(), b"[]").unwrap().items.is_empty());
    let hostile = br#"[{"title":"Foreign","url":"https://evil.example/music-sheet/a/"}]"#;
    assert_eq!(
        parse(&virtual_piano(), hostile),
        Err(Failure::ChangedMarkup)
    );
    assert_eq!(parse(&virtual_piano(), b"{}"), Err(Failure::ChangedMarkup));
    assert_eq!(
        parse(&virtual_piano(), b"[] trailing"),
        Err(Failure::ChangedMarkup)
    );
    assert_eq!(
        parse(
            &virtual_piano(),
            br#"[{"title":"A","title":"B","url":"https://virtualpiano.net/music-sheet/a/"}]"#
        ),
        Err(Failure::ChangedMarkup)
    );
}

#[test]
fn query_encoding_body_budget_and_active_request_guard_are_bounded() {
    let query = Query::new(SourceId::VirtualPiano, "тема &+?#").unwrap();
    let address = endpoint(&query).unwrap();
    assert!(address.contains("%D1%82%D0%B5%D0%BC%D0%B0%20%26%2B%3F%23"));
    assert!(address.ends_with("&subtype=music_sheet&per_page=100"));
    assert_eq!(
        parse(&online(), &vec![b' '; MAX_BYTES + 1]),
        Err(Failure::TooLarge)
    );
    let active = AtomicBool::new(false);
    let owned = Active::acquire(&active).unwrap();
    assert!(matches!(Active::acquire(&active), Err(Failure::Busy)));
    drop(owned);
    assert!(Active::acquire(&active).is_ok());
    let flag = AtomicBool::new(true);
    assert_eq!(fetch(&online(), &flag), Err(Failure::Cancelled));
    let now = Instant::now();
    assert_eq!(Limit::Until(now).remaining(now), None);
    assert_eq!(
        Limit::Until(now + Duration::from_secs(10)).remaining(now),
        Some(10)
    );
    assert_eq!(Limit::Indefinite(u64::MAX).remaining(now), Some(u64::MAX));
}

#[test]
fn quoted_attributes_and_utf8_are_text_not_spurious_elements() {
    let text = "<div class='sequences-list'><div class='sequence-card' title=\"<a href='/99'>Bad</a>\"><div class='sequence-title'><a href='/123'>Тема <i>эхо</i> &amp; &#x266b;</a></div></div></div>";
    let page = parse(&online(), text.as_bytes()).unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "https://onlinesequencer.net/123");
    assert_eq!(page.items[0].title, "Тема эхо & ♫");
    // A maximum-size response containing bare ampersands must stay a
    // bounded text scan rather than search the whole suffix per character.
    let bare = "&".repeat(MAX_BYTES);
    assert_eq!(html::plain(&bare, 1024), "&".repeat(1024));
    assert_eq!(html::entities("&нет; &#x266b; &amp;"), "&нет; ♫ &");
}

fn bounded_catalog_page() -> String {
    use std::fmt::Write;
    let mut html = String::from("<html><head><title>Catalog</title></head><body><nav>");
    // Unrelated page furniture is deliberately before the cards. A card's
    // title and metadata must not repeatedly scan or consume these siblings.
    for id in 1..=256 {
        let _ = write!(html, "<a href='/{}'>Navigation {id}</a>", id + 800_000);
    }
    html.push_str("</nav><main class='sequences-list'>");
    for id in 1..=64 {
        let _ = write!(
            html,
            "<article class='sequence-card'><div class='sequence-title'><a href='/{}'>Fixture {id} &amp; echo</a></div><div class='sequence-author'><a href='/members/author'>Author {id}</a></div><span class='sequence-details-item' title='Notes'>32</span><span class='sequence-details-item' title='Plays'>0</span><span class='sequence-details-item' title='Duration'>1:02</span></article>",
            id + 318_700
        );
    }
    html.push_str("</main><footer><a href='/999999'>Unrelated footer</a></footer></body></html>");
    html
}

#[test]
fn bounded_page_furniture_never_becomes_a_card_title_or_metric() {
    let page = parse(&online(), bounded_catalog_page().as_bytes()).unwrap();
    assert_eq!(page.items.len(), 64);
    assert!(!page.has_more);
    assert_eq!(page.unreadable, 0);
    for (at, item) in page.items.iter().enumerate() {
        assert_eq!(
            item.id,
            format!("https://onlinesequencer.net/{}", at + 318_701)
        );
        assert_eq!(item.title, format!("Fixture {} & echo", at + 1));
        assert_eq!(item.author, Some(format!("Author {}", at + 1)));
        assert_eq!(item.metadata.notes, Some(32));
        assert_eq!(item.metadata.plays, Some(0));
        assert_eq!(item.metadata.duration.as_deref(), Some("1:02"));
        assert_eq!(item.metadata.downloads, None);
    }
}

#[test]
fn scoped_nodes_stop_at_void_and_implicitly_closed_element_boundaries() {
    for raw in [
        "<main><article><div><a href='/1'>First</a><br></div></article><article><a href='/2'>Second</a></article></main>",
        "<main><article><div><a href='/1'>First</a></article><article><a href='/2'>Second</a></main>",
        "<main><article><script>let fake = '<a href=\"/9\">Hidden</a>';</script><a href='/1'>First</a></article><hr><a href='/2'>Other</a></main>",
    ] {
        let doc = html::Document::parse(raw).unwrap();
        for parent in 0..doc.nodes.len() {
            let old_scope: Vec<_> = (0..doc.nodes.len())
                .filter(|child| doc.inside(*child, parent))
                .collect();
            let bounded: Vec<_> = doc.descendants(parent).map(|(index, _)| index).collect();
            assert_eq!(bounded, old_scope, "{} at {parent}", doc.nodes[parent].name);
        }
    }
}

#[test]
#[ignore = "bounded local parser measurement; no network, playlist or timing gate"]
fn measured_bounded_catalog_parse() {
    let html = bounded_catalog_page();
    let query = online();
    let expected = parse(&query, html.as_bytes()).unwrap();
    assert_eq!(expected.items.len(), 64);
    let mut samples = Vec::new();
    const ROUNDS: u32 = 40;
    for _ in 0..9 {
        let start = Instant::now();
        for _ in 0..ROUNDS {
            let page = parse(&query, std::hint::black_box(html.as_bytes())).unwrap();
            assert_eq!(page, expected);
            std::hint::black_box(page);
        }
        samples.push(start.elapsed() / ROUNDS);
    }
    samples.sort();
    println!(
        "CATALOG_PARSE_MEASURE bytes={} cards=64 batches=9 parses_per_batch={ROUNDS} median_ns={} min_ns={} max_ns={} network_requests=0",
        html.len(),
        samples[4].as_nanos(),
        samples[0].as_nanos(),
        samples[8].as_nanos()
    );
}
