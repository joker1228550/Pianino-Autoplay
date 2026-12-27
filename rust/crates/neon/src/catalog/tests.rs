use super::*;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

fn query(text: &str) -> Query {
    Query::new(SourceId::OnlineSequencer, text).unwrap()
}

fn page(query: &Query, ids: &[u32]) -> Page {
    let mut page = Page::new(query);
    page.items = ids
        .iter()
        .map(|id| {
            Item::new(
                query.source,
                &format!("https://onlinesequencer.net/{id}"),
                &format!("Композиция {id}"),
            )
            .unwrap()
        })
        .collect();
    page
}

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "pianino-catalog-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self) -> PathBuf {
        self.0.join(history::FILE_NAME)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn restored_history_draft_revokes_requests_and_retains_cache_and_history_without_results() {
    let mut session = Session::default();
    let mut original = query("Original exercise");
    original.page = 3;
    original.sort = 4;
    let request = session.begin(original.clone(), 0).unwrap();
    let mut accepted = page(&original, &[318701, 318702]);
    accepted.has_more = true;
    session.accept(&request, Ok(accepted.clone()), 1).unwrap();
    session.select(Some("https://onlinesequencer.net/318702"));
    let prefetch = session.begin_prefetch(2).unwrap();
    let history = session.history().encode().unwrap();
    let vp = Query::new(SourceId::VirtualPiano, "Letter exercise").unwrap();
    session.restore_draft(vp.clone()).unwrap();
    assert_eq!(session.history().encode().unwrap(), history);
    assert_eq!(session.cache_len(), 1);
    assert!(!session.accept_prefetch(&prefetch, Ok(page(&prefetch.query, &[318703])), 3));
    assert_eq!(session.view().query, vp);
    assert!(session.view().page.is_none() && session.view().selected.is_none());
    assert!(!session.view().loading && session.view().failure.is_none());
    assert_eq!(
        session.source_view(SourceId::OnlineSequencer).page,
        Some(accepted.clone())
    );
    let late = session.begin(vp, 4).unwrap();
    let history = session.history().encode().unwrap();
    session.restore_draft(original.clone()).unwrap();
    assert!(
        !session
            .accept(&late, Ok(Page::new(&late.query)), 5)
            .unwrap()
    );
    assert_eq!(session.view().query, original);
    assert!(session.view().page.is_none() && session.view().top.is_none());
    assert!(!session.view().from_cache && !session.view().stale);
    assert_eq!(session.history().encode().unwrap(), history);
    assert_eq!(session.cache_len(), 1);
    let explicit = session.begin(original, 6).unwrap();
    assert!(session.view().loading && session.view().from_cache);
    assert_eq!(session.view().page, Some(accepted));
    assert_eq!(
        session.view().selected.as_deref(),
        Some("https://onlinesequencer.net/318702")
    );
    assert!(
        session
            .accept(&explicit, Ok(page(&explicit.query, &[318704])), 7)
            .unwrap()
    );
}

#[test]
fn invalid_restored_query_preserves_existing_search_authority_and_saved_state() {
    let mut session = Session::default();
    let request = session.begin(query("Unchanged exercise"), 0).unwrap();
    let history = session.history().encode().unwrap();
    let mut invalid = Query::new(SourceId::VirtualPiano, "Draft").unwrap();
    invalid.page = 2;
    assert!(session.restore_draft(invalid).is_err());
    assert_eq!(session.view().query, request.query);
    assert!(session.view().loading);
    assert_eq!(session.history().encode().unwrap(), history);
    assert!(
        session
            .accept(&request, Ok(page(&request.query, &[318701])), 1)
            .unwrap()
    );
}

#[test]
fn pinned_directory_has_exact_eight_sources_and_six_midi_two_text() {
    assert_eq!(
        SOURCES.map(|source| source.key),
        [
            "online-sequencer",
            "bitmidi",
            "vgmusic",
            "mutopia",
            "kunst-der-fuge",
            "classical-archives",
            "virtual-piano",
            "tower-unite-forum",
        ]
    );
    assert_eq!(sources::find("", Format::All).len(), 8);
    assert_eq!(sources::find("", Format::Midi).len(), 6);
    assert_eq!(sources::find("", Format::TextNotes).len(), 2);
    assert_eq!(sources::find("", Format::ScorePdf)[0].id, SourceId::Mutopia);
    assert_eq!(
        sources::find("   КЛАССИКА  PDF ", Format::All)[0].id,
        SourceId::Mutopia
    );
    assert!(sources::find("нет такого каталога", Format::All).is_empty());
    assert_eq!(
        SourceId::from_id("tower-unite-forum"),
        Some(SourceId::TowerUniteForum)
    );
    assert!(SourceId::from_index(8).is_none());
    for (index, source) in SOURCES.iter().enumerate() {
        assert_eq!(source.id.index(), index);
        assert!(!source.evidence.is_empty());
        let q = Query::new(source.id, "").unwrap();
        assert_eq!(Query::from_url(source.id, &q.url().unwrap()).unwrap(), q);
    }
}

#[test]
fn manual_sources_never_receive_a_guessed_search_endpoint() {
    for source in SOURCES {
        if !source.id.supports_search() {
            let q = Query::new(source.id, "Весна & лето?").unwrap();
            assert_eq!(q.url().unwrap(), source.address);
        }
    }
    assert!(
        SourceId::Mutopia
            .source()
            .access_note
            .contains("не импортирует")
    );
    assert_eq!(
        SourceId::VgMusic.source().address,
        "https://www.vgmusic.com/"
    );
}

#[test]
fn query_roundtrip_uses_legacy_ranges_utf16_and_exact_escaping() {
    let mut q = query("  Muse + соль & piano  ");
    q.sort = 5;
    q.period = 2;
    q.filter = 2;
    q.page = 10_000;
    let url = q.url().unwrap();
    assert!(url.contains("search=Muse%20%2B%20%D1%81%D0%BE%D0%BB%D1%8C%20%26%20piano"));
    assert!(url.ends_with("&sort=5&date=2&type=2&page=10000"));
    assert_eq!(Query::from_url(SourceId::OnlineSequencer, &url).unwrap(), q);
    assert!(Query::new(SourceId::OnlineSequencer, &"🎹".repeat(100)).is_ok());
    assert!(Query::new(SourceId::OnlineSequencer, &"🎹".repeat(101)).is_err());
    assert!(Query::new(SourceId::OnlineSequencer, "one\nsecond").is_err());
}

#[test]
fn query_public_defaults_and_reset_are_distinct_and_preserve_search() {
    let mut q = Query::from_url(
        SourceId::OnlineSequencer,
        "https://onlinesequencer.net/sequences?search=The+River",
    )
    .unwrap();
    assert_eq!((q.period, q.filter), (4, 3));
    q.page = 77;
    q.sort = 4;
    q.reset_filters();
    assert_eq!(q.search, "The River");
    assert_eq!((q.sort, q.period, q.filter, q.page), (1, 4, 3, 1));
    let empty = Query::new(SourceId::OnlineSequencer, "").unwrap();
    assert_eq!((empty.sort, empty.period, empty.filter), (1, 1, 1));
    let mut vp = Query::new(SourceId::VirtualPiano, "Лето?").unwrap();
    vp.reset_filters();
    assert_eq!((vp.sort, vp.period, vp.filter, vp.page), (1, 1, 1, 1));
    assert_eq!(
        vp.url().unwrap(),
        "https://virtualpiano.net/?s=%D0%9B%D0%B5%D1%82%D0%BE%3F"
    );
    assert_eq!(
        Query::from_url(SourceId::VirtualPiano, &vp.url().unwrap()).unwrap(),
        vp
    );
}

#[test]
fn query_refuses_foreign_hosts_hidden_endpoints_invalid_parameters_and_controls() {
    for url in [
        "http://onlinesequencer.net/sequences",
        "https://onlinesequencer.net.evil.example/sequences",
        "https://onlinesequencer.net@evil.example/sequences",
        "https://user@onlinesequencer.net/sequences",
        "https://onlinesequencer.net:444/sequences",
        "https://127.0.0.1/sequences",
        "https://onlinesequencer.net/sequences?sort=6",
        "https://onlinesequencer.net/sequences?date=0",
        "https://onlinesequencer.net/sequences?type=4",
        "https://onlinesequencer.net/sequences?page=10001",
        "https://onlinesequencer.net/sequences?page=+1",
        "https://onlinesequencer.net/sequences?sort=1&sort=2",
        "https://onlinesequencer.net/sequences?auth=secret",
        "https://onlinesequencer.net/sequences?search=%0D%0AHost%3Aevil",
        "https://onlinesequencer.net/sequences?search=%FF",
        "https://onlinesequencer.net/sequences?search=%",
        "https://onlinesequencer.net/%2e%2e/sequences",
        "https://onlinesequencer.net/settings",
        "https://onlinesequencer.net/sequences#data",
    ] {
        assert!(
            Query::from_url(SourceId::OnlineSequencer, url).is_err(),
            "{url}"
        );
    }
    let mut vp = Query::new(SourceId::VirtualPiano, "test").unwrap();
    vp.page = 2;
    assert!(vp.url().is_err());
}

#[test]
fn page_id_normalization_rejects_wrong_resource_and_authority() {
    assert_eq!(
        SourceId::OnlineSequencer
            .page_url("HTTPS://www.onlinesequencer.net:443/00042/")
            .unwrap(),
        "https://onlinesequencer.net/42"
    );
    assert_eq!(
        SourceId::VirtualPiano
            .page_url("https://www.virtualpiano.net/music-sheet/test-song")
            .unwrap(),
        "https://virtualpiano.net/music-sheet/test-song/"
    );
    for path in [
        "/0",
        "/1000000000",
        "/1/2",
        "//1",
        "/1//",
        "/1?search=x",
        "/%31",
        "/sequences",
    ] {
        assert!(
            SourceId::OnlineSequencer
                .page_url(&format!("https://onlinesequencer.net{path}"))
                .is_err(),
            "{path}"
        );
    }
    for url in [
        "https://virtualpiano.net/music-sheets/",
        "https://virtualpiano.net/music-sheet/a/b",
        "https://virtualpiano.net/music-sheet/a?token=x",
        "https://virtualpiano.net.evil.example/music-sheet/a/",
        "https://virtualpiano.net/music-sheet/%2e%2e/",
    ] {
        assert!(SourceId::VirtualPiano.page_url(url).is_err(), "{url}");
    }
}

#[test]
fn history_is_last_ten_exact_query_choices_and_restores_one_page() {
    let mut history = History::default();
    for i in 0..12 {
        history.remember(query(&format!("Композиция {i}"))).unwrap();
    }
    assert_eq!(history.entries().len(), 10);
    assert_eq!(history.get(0).unwrap().search, "Композиция 11");
    assert_eq!(history.get(9).unwrap().search, "Композиция 2");
    let mut recalled = history.get(5).unwrap().clone();
    recalled.page = 8;
    history.remember(recalled.clone()).unwrap();
    assert_eq!(history.entries().len(), 10);
    assert_eq!(history.get(0), Some(&recalled));
    let mut changed = recalled;
    changed.sort = 5;
    history.remember(changed.clone()).unwrap();
    assert_eq!(history.get(0), Some(&changed));
    assert_eq!(
        History::decode(&history.encode().unwrap()).unwrap(),
        history
    );
}

#[test]
fn history_rejects_damage_unknown_source_and_trailing_data_without_partial_restore() {
    let mut history = History::default();
    history.remember(query("Точная запись")).unwrap();
    let original = history.encode().unwrap();
    for byte in 0..original.len() {
        let mut bytes = original.clone();
        bytes[byte] ^= 1;
        assert!(History::decode(&bytes).is_err());
    }
    let mut body = original[..original.len() - 32].to_vec();
    body[9] = 255;
    body.extend_from_slice(&pianino_midi::project_file::sha256(&body));
    assert!(History::decode(&body).is_err());
    let mut trailing = original[..original.len() - 32].to_vec();
    trailing.push(0);
    trailing.extend_from_slice(&pianino_midi::project_file::sha256(&trailing));
    assert!(History::decode(&trailing).is_err());
}

#[test]
fn history_save_is_optimistic_and_never_overwrites_newer_or_corrupt_source() {
    let temp = Temp::new();
    let (mut first, mut one) = Store::load(temp.file()).unwrap();
    let (mut stale, mut two) = Store::load(temp.file()).unwrap();
    one.remember(query("Первая запись")).unwrap();
    first.save(&one).unwrap();
    let saved = fs::read(temp.file()).unwrap();
    two.remember(query("Устаревший черновик")).unwrap();
    assert!(stale.save(&two).is_err());
    assert_eq!(fs::read(temp.file()).unwrap(), saved);
    first.save(&one).unwrap();
    assert_eq!(Store::load(temp.file()).unwrap().1, one);
    fs::write(temp.file(), b"damaged user history").unwrap();
    assert!(Store::load(temp.file()).is_err());
    assert!(first.save(&one).is_err());
    assert_eq!(fs::read(temp.file()).unwrap(), b"damaged user history");
}

#[test]
fn history_exclusive_stage_keeps_pending_writer_and_original_intact() {
    let temp = Temp::new();
    let (mut store, history) = Store::load(temp.file()).unwrap();
    store.save(&history).unwrap();
    let original = fs::read(temp.file()).unwrap();
    let stage = temp.0.join("catalog-history.bin.catalog-writing");
    fs::write(&stage, b"another writer").unwrap();
    assert!(store.save(&history).is_err());
    assert_eq!(fs::read(stage).unwrap(), b"another writer");
    assert_eq!(fs::read(temp.file()).unwrap(), original);
}

#[test]
fn new_query_cancel_and_source_switch_reject_late_success_and_failure() {
    let mut session = Session::default();
    let first = session.begin(query("Первый"), 0).unwrap();
    let second = session.begin(query("Второй"), 1).unwrap();
    assert!(
        !session
            .accept(&first, Ok(page(&first.query, &[1])), 2)
            .unwrap()
    );
    assert!(session.view().loading);
    assert_eq!(session.view().query, second.query);
    assert!(
        session
            .accept(&second, Ok(page(&second.query, &[2])), 3)
            .unwrap()
    );
    session.select(None);
    assert!(!session.accept(&first, Err(Failure::Timeout), 4).unwrap());
    assert!(session.view().failure.is_none());
    let third = session.begin(query("Третий"), 5).unwrap();
    session.cancel();
    assert!(
        !session
            .accept(&third, Ok(page(&third.query, &[3])), 6)
            .unwrap()
    );
    let fourth = session.begin(query("Четвёртый"), 7).unwrap();
    session.switch_source(SourceId::VirtualPiano);
    assert!(!session.accept(&fourth, Err(Failure::Offline), 8).unwrap());
    assert_eq!(session.view().query.source, SourceId::VirtualPiano);
    assert!(session.view().page.is_none());
}

#[test]
fn invalid_new_query_does_not_cancel_valid_request_or_change_history() {
    let mut session = Session::default();
    let request = session.begin(query("Действующий"), 0).unwrap();
    let history = session.history().clone();
    let mut invalid = query("Ошибка");
    invalid.page = 0;
    assert!(session.begin(invalid, 1).is_err());
    assert_eq!(session.history(), &history);
    assert!(
        session
            .accept(&request, Ok(page(&request.query, &[1])), 2)
            .unwrap()
    );
}

#[test]
fn cache_restores_selection_and_top_by_identity_and_marks_stale_on_failure() {
    let mut session = Session::default();
    let request = session.begin(query("Первый"), 100).unwrap();
    session
        .accept(&request, Ok(page(&request.query, &[1, 2, 3])), 101)
        .unwrap();
    assert!(session.select(Some("https://onlinesequencer.net/3")));
    assert!(session.set_top(Some("https://onlinesequencer.net/2")));
    assert!(!session.select(Some("https://onlinesequencer.net/404")));
    let second = session.begin(query("Другой"), 102).unwrap();
    session
        .accept(&second, Ok(page(&second.query, &[4])), 103)
        .unwrap();
    let retry = session
        .begin(request.query.clone(), 101 + browse::CACHE_LIFETIME_MS)
        .unwrap();
    assert_eq!(
        session.view().selected.as_deref(),
        Some("https://onlinesequencer.net/3")
    );
    assert_eq!(
        session.view().top.as_deref(),
        Some("https://onlinesequencer.net/2")
    );
    assert!(session.view().from_cache && session.view().stale);
    session
        .accept(&retry, Err(Failure::Offline), 700_000)
        .unwrap();
    assert_eq!(
        session.view().selected_item().unwrap().title,
        "Композиция 3"
    );
    assert!(session.view().stale);
    let refresh = session.begin(request.query.clone(), 700_001).unwrap();
    session
        .accept(&refresh, Ok(page(&refresh.query, &[3, 2, 5])), 700_002)
        .unwrap();
    assert_eq!(
        session.view().selected.as_deref(),
        Some("https://onlinesequencer.net/3")
    );
    assert_eq!(
        session.view().top.as_deref(),
        Some("https://onlinesequencer.net/2")
    );
    assert!(!session.view().from_cache || !session.view().stale);
}

#[test]
fn cache_is_bounded_and_backwards_clock_never_claims_freshness() {
    let mut session = Session::default();
    for i in 1..=25 {
        let request = session.begin(query(&format!("Номер {i}")), 100).unwrap();
        session
            .accept(&request, Ok(page(&request.query, &[i])), 200)
            .unwrap();
    }
    assert_eq!(session.cache_len(), browse::MAX_PAGES);
    session.begin(query("Номер 1"), 300).unwrap();
    assert!(session.view().page.is_none());
    session.begin(query("Номер 25"), 100).unwrap();
    assert!(session.view().stale);
    assert_eq!(session.view().cache_age_ms, None);
}

#[test]
fn fresh_navigation_reuses_page_without_request_and_rejects_late_replies() {
    let mut session = Session::default();
    let first = session.begin(query("Cached navigation"), 100).unwrap();
    session
        .accept(&first, Ok(page(&first.query, &[1, 2, 3])), 101)
        .unwrap();
    session.select(Some("https://onlinesequencer.net/3"));
    session.set_top(Some("https://onlinesequencer.net/2"));
    let mut next_query = first.query.clone();
    next_query.page = 2;
    let pending = session.begin(next_query.clone(), 102).unwrap();
    let mut normalized = first.query.clone();
    normalized.search = format!("  {}  ", normalized.search);
    assert!(session.restore_cached(normalized, 103).unwrap());
    assert_eq!(session.view().query, first.query);
    assert_eq!(session.view().page, Some(page(&first.query, &[1, 2, 3])));
    assert_eq!(
        session.view().selected.as_deref(),
        Some("https://onlinesequencer.net/3")
    );
    assert_eq!(
        session.view().top.as_deref(),
        Some("https://onlinesequencer.net/2")
    );
    assert!(!session.view().loading);
    assert!(session.view().from_cache && !session.view().stale);
    assert_eq!(session.view().cache_age_ms, Some(2));
    assert!(session.view().failure.is_none());
    assert!(
        !session
            .accept(&pending, Ok(page(&next_query, &[4])), 104)
            .unwrap()
    );
    assert!(
        !session
            .accept(&pending, Err(Failure::Offline), 105)
            .unwrap()
    );
    assert_eq!(session.view().query, first.query);
    assert_eq!(session.cache_len(), 1);
    let saved = session.history().view(SourceId::OnlineSequencer).unwrap();
    assert_eq!(saved.query, first.query);
    assert_eq!(saved.selected, session.view().selected);
    assert_eq!(saved.top, session.view().top);

    // An explicit Go/Refresh still starts a new generation even while fresh.
    let refresh = session.begin(first.query.clone(), 106).unwrap();
    assert!(refresh.generation > pending.generation);
    assert!(session.view().loading);
    assert!(
        session
            .accept(&refresh, Ok(page(&refresh.query, &[7])), 107)
            .unwrap()
    );
    assert_eq!(
        session.view().selected_item().unwrap().id,
        "https://onlinesequencer.net/7"
    );
}

#[test]
fn cache_navigation_miss_invalid_expired_or_backwards_keeps_current_work() {
    let mut session = Session::default();
    let cached = session.begin(query("Cached"), 100).unwrap();
    session
        .accept(&cached, Ok(page(&cached.query, &[1])), 200)
        .unwrap();
    let pending = session.begin(query("Pending"), 201).unwrap();
    let history = session.history().clone();
    let mut wrong_page = cached.query.clone();
    wrong_page.page = 2;
    let mut wrong_filter = cached.query.clone();
    wrong_filter.filter = wrong_filter.filter % 3 + 1;
    for (query, now) in [
        (query("Absent"), 202),
        (wrong_page, 202),
        (wrong_filter, 202),
        (Query::new(SourceId::VirtualPiano, "Cached").unwrap(), 202),
        (cached.query.clone(), 199),
        (cached.query.clone(), 200 + browse::CACHE_LIFETIME_MS),
    ] {
        assert!(!session.restore_cached(query, now).unwrap());
        assert!(session.view().loading);
        assert_eq!(session.view().query, pending.query);
        assert_eq!(session.history(), &history);
    }
    let mut invalid = cached.query.clone();
    invalid.page = 0;
    assert!(session.restore_cached(invalid, 202).is_err());
    assert_eq!(session.history(), &history);
    assert!(
        session
            .accept(&pending, Ok(page(&pending.query, &[2])), 203)
            .unwrap()
    );
    // Only a network success, never cache navigation, renews freshness.
    assert!(
        session
            .restore_cached(cached.query.clone(), 200 + browse::CACHE_LIFETIME_MS - 1)
            .unwrap()
    );
    assert!(
        !session
            .restore_cached(cached.query.clone(), 200 + browse::CACHE_LIFETIME_MS)
            .unwrap()
    );
    let stale = session
        .begin(cached.query.clone(), 200 + browse::CACHE_LIFETIME_MS)
        .unwrap();
    assert!(session.view().stale && session.view().loading);
    session
        .accept(
            &stale,
            Err(Failure::Offline),
            201 + browse::CACHE_LIFETIME_MS,
        )
        .unwrap();
    assert_eq!(session.view().page, Some(page(&cached.query, &[1])));
    assert!(session.view().from_cache && session.view().stale);
}

#[test]
fn cached_navigation_promotes_lru_without_renewing_page_age() {
    let mut session = Session::default();
    for id in 1..=browse::MAX_PAGES as u32 {
        let request = session.begin(query(&format!("Page {id}")), 100).unwrap();
        session
            .accept(&request, Ok(page(&request.query, &[id])), 101)
            .unwrap();
    }
    assert!(session.restore_cached(query("Page 1"), 102).unwrap());
    let next = session.begin(query("New page"), 103).unwrap();
    session
        .accept(&next, Ok(page(&next.query, &[999])), 104)
        .unwrap();
    assert_eq!(session.cache_len(), browse::MAX_PAGES);
    assert!(!session.restore_cached(query("Page 2"), 105).unwrap());
    assert!(session.restore_cached(query("Page 1"), 105).unwrap());
    assert_eq!(session.view().cache_age_ms, Some(4));
}

#[test]
fn persisted_view_reuses_ids_after_restart_without_starting_search() {
    let mut session = Session::default();
    let request = session.begin(query("Сохранённый"), 1).unwrap();
    session
        .accept(&request, Ok(page(&request.query, &[1, 2, 3])), 2)
        .unwrap();
    session.select(Some("https://onlinesequencer.net/3"));
    session.set_top(Some("https://onlinesequencer.net/2"));
    let bytes = session.history().encode().unwrap();
    let mut restored = Session::with_history(History::decode(&bytes).unwrap());
    assert!(!restored.view().loading);
    assert!(restored.view().page.is_none());
    assert_eq!(restored.view().query, request.query);
    let retry = restored.begin(restored.view().query.clone(), 3).unwrap();
    restored
        .accept(&retry, Ok(page(&retry.query, &[2, 3, 1])), 4)
        .unwrap();
    assert_eq!(
        restored.view().selected.as_deref(),
        Some("https://onlinesequencer.net/3")
    );
    assert_eq!(
        restored.view().top.as_deref(),
        Some("https://onlinesequencer.net/2")
    );
}

#[test]
fn independent_sources_retain_their_query_and_card() {
    let mut session = Session::default();
    let os = session.begin(query("MIDI"), 1).unwrap();
    session.accept(&os, Ok(page(&os.query, &[42])), 2).unwrap();
    let vp = session
        .begin(Query::new(SourceId::VirtualPiano, "Буквы").unwrap(), 3)
        .unwrap();
    let mut results = Page::new(&vp.query);
    results.items.push(
        Item::new(
            SourceId::VirtualPiano,
            "https://virtualpiano.net/music-sheet/river/",
            "River",
        )
        .unwrap(),
    );
    session.accept(&vp, Ok(results), 4).unwrap();
    session.switch_source(SourceId::OnlineSequencer);
    assert_eq!(session.view().query, os.query);
    assert_eq!(
        session.view().selected_item().unwrap().id,
        "https://onlinesequencer.net/42"
    );
    session.switch_source(SourceId::VirtualPiano);
    assert_eq!(session.view().selected_item().unwrap().title, "River");
    assert!(!session.view().loading);
}

#[test]
fn malformed_page_never_enters_cache_and_unknown_metrics_are_not_zero() {
    let q = query("Метаданные");
    let mut results = page(&q, &[1]);
    assert_eq!(results.items[0].metadata, Metadata::default());
    results.items[0].metadata.plays = Some(0);
    assert_ne!(
        results.items[0].metadata.plays,
        results.items[0].metadata.notes
    );
    results.items.push(results.items[0].clone());
    let mut session = Session::default();
    let request = session.begin(q, 0).unwrap();
    assert!(session.accept(&request, Ok(results), 1).is_err());
    assert_eq!(session.cache_len(), 0);
    assert!(!session.view().loading);
    assert_eq!(session.view().failure, Some(Failure::ChangedMarkup));
    let mut huge = page(&request.query, &(1..=501).collect::<Vec<_>>());
    assert!(huge.validate(&request.query).is_err());
    huge.items.truncate(1);
    huge.source = SourceId::VirtualPiano;
    assert!(huge.validate(&request.query).is_err());
}

#[test]
fn adjacent_prefetch_is_passive_exact_and_never_chains_without_navigation() {
    let mut session = Session::default();
    let first = session.begin(query("Muse"), 100).unwrap();
    let mut shown = page(&first.query, &[1, 2, 3]);
    shown.has_more = true;
    assert!(session.accept(&first, Ok(shown.clone()), 101).unwrap());
    assert!(session.select(Some("https://onlinesequencer.net/3")));
    assert!(session.set_top(Some("https://onlinesequencer.net/2")));
    let history = session.history().encode().unwrap();
    let next = session.begin_prefetch(102).unwrap();
    assert_eq!(next.generation, first.generation);
    assert_eq!(next.query.page, 2);
    assert!(next.query.same_search(&first.query));
    assert!(session.begin_prefetch(103).is_none());
    let mut prefetched = page(&next.query, &[4, 5]);
    prefetched.has_more = true;
    assert!(session.accept_prefetch(&next, Ok(prefetched.clone()), 104));
    assert_eq!(session.view().page.as_ref(), Some(&shown));
    assert_eq!(
        session.view().selected.as_deref(),
        Some("https://onlinesequencer.net/3")
    );
    assert_eq!(
        session.view().top.as_deref(),
        Some("https://onlinesequencer.net/2")
    );
    assert_eq!(session.history().encode().unwrap(), history);
    assert!(!session.view().loading && session.view().failure.is_none());
    assert!(session.begin_prefetch(105).is_none());
    assert_eq!(session.cache_len(), 2);
    assert!(session.restore_cached(next.query.clone(), 106).unwrap());
    assert_eq!(session.view().page, Some(prefetched));
    assert_eq!(session.view().cache_age_ms, Some(2));
    assert_eq!(session.history().entries(), &[next.query.clone()]);
    let third = session.begin_prefetch(107).unwrap();
    assert_eq!(third.query.page, 3);
    assert!(third.generation > first.generation);
    assert!(!session.accept_prefetch(&next, Err(Failure::Offline), 108));
    assert!(!session.accept_prefetch(&third, Err(Failure::Offline), 109));
    assert!(session.view().failure.is_none());
    assert!(session.begin_prefetch(110).is_none());
}

#[test]
fn cancelled_or_malformed_prefetch_cannot_replace_cache_history_or_new_query() {
    for mode in ["cancel", "search", "source", "invalid"] {
        let mut session = Session::default();
        let first = session.begin(query("Original"), 10).unwrap();
        let mut shown = page(&first.query, &[1, 2]);
        shown.has_more = true;
        session.accept(&first, Ok(shown), 11).unwrap();
        let next = session.begin_prefetch(12).unwrap();
        match mode {
            "cancel" => session.cancel(),
            "search" => {
                session.begin(query("New query"), 13).unwrap();
            }
            "source" => session.switch_source(SourceId::VirtualPiano),
            _ => {}
        }
        let before = session.history().encode().unwrap();
        let before_page = session.view().page.clone();
        let before_query = session.view().query.clone();
        let mut reply = page(&next.query, &[4]);
        if mode == "invalid" {
            reply.number = 9;
        }
        assert!(!session.accept_prefetch(&next, Ok(reply), 14));
        assert_eq!(session.cache_len(), 1);
        assert_eq!(session.history().encode().unwrap(), before);
        assert_eq!(session.view().page, before_page);
        assert_eq!(session.view().query, before_query);
    }
}

#[test]
fn prefetch_preserves_global_cache_bound_and_does_not_renew_existing_age() {
    let mut session = Session::default();
    for n in 0..browse::MAX_PAGES {
        let request = session
            .begin(query(&format!("Query {n}")), n as u64)
            .unwrap();
        session
            .accept(&request, Ok(page(&request.query, &[1])), n as u64)
            .unwrap();
    }
    let request = session.begin(query("Final"), 100).unwrap();
    let mut shown = page(&request.query, &[2]);
    shown.has_more = true;
    session.accept(&request, Ok(shown), 101).unwrap();
    let next = session.begin_prefetch(102).unwrap();
    session.accept_prefetch(&next, Ok(page(&next.query, &[3])), 103);
    assert_eq!(session.cache_len(), browse::MAX_PAGES);
    assert!(session.restore_cached(request.query.clone(), 104).unwrap());
    assert!(session.begin_prefetch(105).is_none());
    assert!(session.restore_cached(next.query.clone(), 106).unwrap());
    assert_eq!(session.view().cache_age_ms, Some(3));
    let vp = Query::new(SourceId::VirtualPiano, "Piano").unwrap();
    let request = session.begin(vp.clone(), 107).unwrap();
    session.accept(&request, Ok(Page::new(&vp)), 108).unwrap();
    assert!(session.begin_prefetch(109).is_none());
}

#[test]
fn explicit_next_promotes_only_the_exact_live_prefetch_generation() {
    let mut session = Session::default();
    let first = session.begin(query("Original"), 10).unwrap();
    let mut shown = page(&first.query, &[1, 2]);
    shown.has_more = true;
    session.accept(&first, Ok(shown), 11).unwrap();
    let next = session.begin_prefetch(12).unwrap();
    let mut wrong = next.query.clone();
    wrong.sort = 2;
    let before = session.history().encode().unwrap();
    assert!(
        session
            .promote_prefetch(&next, &wrong, 13)
            .unwrap()
            .is_none()
    );
    assert_eq!(session.history().encode().unwrap(), before);
    let visible = session
        .promote_prefetch(&next, &next.query, 14)
        .unwrap()
        .unwrap();
    assert!(visible.generation > next.generation);
    assert_eq!(visible.query, next.query);
    assert!(session.view().loading);
    assert_eq!(session.history().entries(), &[visible.query.clone()]);
    assert!(!session.accept_prefetch(&next, Ok(page(&next.query, &[3])), 15));
    assert!(
        !session
            .accept(&next, Ok(page(&next.query, &[3])), 16)
            .unwrap()
    );
    assert!(
        session
            .accept(&visible, Ok(page(&visible.query, &[3])), 17)
            .unwrap()
    );
    assert_eq!(
        session.view().selected_item().unwrap().id,
        "https://onlinesequencer.net/3"
    );
}
