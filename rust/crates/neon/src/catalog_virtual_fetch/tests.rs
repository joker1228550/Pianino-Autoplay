use super::*;

const ONE: &str = "https://virtualpiano.net/music-sheet/fixture-vp-one/";
const TWO: &str = "https://virtualpiano.net/music-sheet/fixture-vp-two/";
const ONE_HTML: &[u8] = include_bytes!("fixtures/virtual-piano-fixture-vp-one.html");
const TWO_HTML: &[u8] = include_bytes!("fixtures/virtual-piano-fixture-vp-two.html");

fn parsed(text: &str) -> Result<Material, String> {
    parse(
        Arc::from(text.as_bytes()),
        ONE,
        ONE,
        &AtomicBool::new(false),
    )
}
fn response(status: u16, location: Option<&str>, body: &[u8]) -> net::MaterialResponse {
    net::MaterialResponse {
        status,
        location: location.map(str::to_owned),
        retry: None,
        body: body.into(),
    }
}
fn until() -> Instant {
    Instant::now() + Duration::from_secs(1)
}

#[test]
fn authoritative_sheet_preserves_inline_adjacency_and_real_prose_keys() {
    let result = parse(ONE_HTML.into(), ONE, ONE, &AtomicBool::new(false)).unwrap();
    assert_eq!(result.raw_notation, "[asdf] abc |  d\nyou for");
    assert_eq!(result.title.as_deref(), Some("Synthetic VP One & Test"));
    assert_eq!(result.artist.as_deref(), Some("Fixture Author"));
    assert_eq!(result.difficulty.as_deref(), Some("Intermediate"));
    assert_eq!(result.recommended_time_ms, Some(12_000));
    assert_eq!(result.sheet_tempo, Some(120));
    assert_eq!(result.bytes.as_ref(), ONE_HTML);
    assert_eq!(result.requested_url, ONE);
    assert_eq!(result.url, ONE);
    let other = parse(TWO_HTML.into(), TWO, TWO, &AtomicBool::new(false)).unwrap();
    assert_eq!(other.raw_notation, "[a s d] !@# | e");
    assert_eq!(other.recommended_time_ms, None);
    assert_eq!(other.sheet_tempo, Some(120));
}

#[test]
fn invalid_or_empty_main_score_never_selects_recommendation() {
    for main in [
        "<p class='wp-block-paragraph'>Notes: bad text.</p>",
        "",
        "<p>About this music sheet.</p>",
    ] {
        let html = format!("<div id='sheet-content'>{main}</div><pre>[asdf] qwertyuiop</pre>");
        assert!(parsed(&html).is_err(), "{html}");
    }
    assert!(
        parsed(include_str!(
            "fixtures/virtual-piano-fixture-vp-invalid.html"
        ))
        .is_err()
    );
}

#[test]
fn block_and_br_boundaries_entities_and_hidden_regions_keep_the_score() {
    let result = parsed("<div class='sheet__content'><p class='wp-block-paragraph'>a<span>b</span><span>c</span><br>d&#91;ef&#93;&nbsp;g&#x7c; h&amp;i</p><p class='wp-block-paragraph'>j<span>k</span></p><nav><p class='wp-block-paragraph'>unrelated menu words</p></nav><script>if(a<b){x='[bad]';}</script><style>.a{content:'notes'}</style></div>").unwrap();
    assert_eq!(result.raw_notation, "abc\nd[ef]\u{a0}g| h&i\njk");
    assert!(
        parsed("<div id='sheet-content'><p class='wp-block-paragraph'>&unknown; [ab]</p></div>")
            .is_err()
    );
}

#[test]
fn html4_title_entities_do_not_silently_expand_unknown_score_text() {
    let metadata =
        parsed("<h1>&Eacute;t&eacute; &mdash; Ren&eacute; &quot;A&quot;</h1><pre>[ab]</pre>")
            .unwrap();
    assert_eq!(metadata.title.as_deref(), Some("Été — René \"A\""));
    assert_eq!(
        html::entities("&#65; &#x41; &#X41; &amp; &AMP; &#-1; &#xD800;"),
        "A A A & &AMP; &#-1; &#xD800;"
    );
}

#[test]
fn fallback_is_line_based_stops_at_feedback_and_ignores_hidden_nodes() {
    let result = parsed("<nav><pre>[123456789] qwertyuiop</pre></nav><div><h1>A Song Title</h1><p>This is an Easy song.</p><pre>[Intro]\n[ab] c\n\nd e\nComments (12)\n[1234567890] qwertyuiop</pre><footer>[9999999999]</footer></div>").unwrap();
    assert_eq!(result.raw_notation, "[ab] c\n\nd e");
    assert_eq!(
        parsed("<pre>[ab] c\nComments(12)\n[1234567890] qwertyuiop</pre>")
            .unwrap()
            .raw_notation,
        "[ab] c"
    );
    assert!(
        parsed("<h1>Music Sheet</h1><p>This is an Easy song.</p><footer>[asdf]</footer>").is_err()
    );
    assert_eq!(
        parsed("<div class='music-sheet-notes'>[ab] c</div>")
            .unwrap()
            .raw_notation,
        "[ab] c"
    );
}

#[test]
fn whole_page_fallback_reuses_visible_text_with_unchanged_metadata_and_score() {
    let result = parsed("<h1>A Song Title</h1><nav>[123456789]</nav><p>This is an Easy song.</p><p>The recommended time to play this music sheet is 00:12.</p><div>[ab] c<br>d e<br>Comments (2)<br>[1234567890]</div><footer>[9999999999]</footer>").unwrap();
    assert_eq!(result.title.as_deref(), Some("A Song Title"));
    assert_eq!(result.difficulty.as_deref(), Some("Easy"));
    assert_eq!(result.recommended_time_ms, Some(12_000));
    assert_eq!(result.raw_notation, "[ab] c\nd e");
}

#[test]
fn fallback_markers_accept_mixed_single_separators_from_the_pinned_regex() {
    let check = |marker: &str| {
        let raw = format!("<div class='{marker}'>[ab]</div>");
        let flag = AtomicBool::new(false);
        let document = html::Document::parse(&raw, &flag).unwrap();
        document
            .nodes
            .iter()
            .find(|n| n.named("div"))
            .unwrap()
            .explicit_notation()
    };
    for first in ["", "-", "_", " "] {
        for second in ["", "-", "_", " "] {
            for ending in ["notes", "text"] {
                let marker = format!("prefix-music{first}sheet{second}{ending}-suffix");
                assert!(check(&marker), "{marker}");
            }
        }
        for prefix in ["music", "piano"] {
            let marker = format!("{prefix}{first}notes");
            assert!(check(&marker), "{marker}");
        }
    }
    for marker in ["notation", "sheet-notes", "sheet_notes"] {
        assert!(check(marker), "{marker}");
    }
    // The separate sheet[-_]notes branch legitimately still matches suffixes
    // like music--sheet-notes, so negative cases avoid those valid substrings.
    for marker in [
        "music--sheettext",
        "music__sheet text",
        "music  sheettext",
        "piano__notes",
        "piano  notes",
        "sheet notes",
    ] {
        assert!(!check(marker), "{marker}");
    }
}

#[test]
fn metadata_priority_matches_pinned_duration_then_tempo_inputs() {
    let score = "<div id='sheet-content'><p class='wp-block-paragraph'>[ab] c</p></div>";
    for (target, sentence, expected) in [
        ("01:05", "00:08", Some(65_000)),
        ("001:05", "00:08", Some(65_000)),
        ("000:00", "00:08", Some(8_000)),
        ("01:60", "00:08", Some(8_000)),
        ("1000:01", "00:08", Some(8_000)),
        ("invalid", "00:00", Some(0)),
        ("invalid", "123:45", None),
        ("invalid", "01:60", None),
    ] {
        let html = format!(
            "<span id='target-length'>{target}</span><p>The recommended time to play this music sheet is {sentence}.</p><span id='tempo'>120</span>{score}"
        );
        assert_eq!(
            parsed(&html).unwrap().recommended_time_ms,
            expected,
            "{target} {sentence}"
        );
    }
    for (tempo, expected) in [
        ("0", None),
        ("1999", Some(1999)),
        ("2000", None),
        ("-1", None),
        ("120 bpm", None),
        ("+120", Some(120)),
    ] {
        let html = format!("<span id='tempo'>{tempo}</span>{score}");
        assert_eq!(parsed(&html).unwrap().sheet_tempo, expected, "{tempo}");
    }
    for difficulty in ["Super Easy", "Easy", "Intermediate", "Expert"] {
        let html = format!("<p>This is an {difficulty} song.</p>{score}");
        assert_eq!(
            parsed(&html).unwrap().difficulty.as_deref(),
            Some(difficulty)
        );
    }
}

#[test]
fn challenges_are_not_imported_even_if_they_contain_fake_score_elements() {
    assert!(
        parsed(include_str!(
            "fixtures/virtual-piano-fixture-vp-challenge.html"
        ))
        .unwrap_err()
        .contains("проверку в браузере")
    );
    for title in [
        "Just a moment...",
        "ATTENTION REQUIRED!",
        "Checking your browser",
        "Verify you are human",
        "Access denied",
    ] {
        let html = format!(
            "<title>{title}</title><div id='sheet-content'><p class='wp-block-paragraph'>[ab]</p></div>"
        );
        assert!(parsed(&html).unwrap_err().contains("проверку в браузере"));
    }
    assert!(parsed("<title>Access deniedness</title><pre>[ab]</pre>").is_ok());
}

#[test]
fn page_size_utf8_complexity_and_cancellation_are_bounded() {
    assert_eq!(
        parse(
            vec![b'a'; MAX_BYTES + 1].into(),
            ONE,
            ONE,
            &AtomicBool::new(false)
        )
        .unwrap_err(),
        TOO_LARGE
    );
    assert!(parse(vec![0xff].into(), ONE, ONE, &AtomicBool::new(false)).is_err());
    assert!(parsed("\u{feff}  ").is_err());
    assert_eq!(
        parse(ONE_HTML.into(), ONE, ONE, &AtomicBool::new(true)).unwrap_err(),
        CANCELLED
    );
    assert!(
        parsed(&format!(
            "{}[ab]{}",
            "<div>".repeat(130),
            "</div>".repeat(130)
        ))
        .is_err()
    );
    assert!(parsed(&format!("{}<pre>[ab]</pre>", "<br>".repeat(32_768))).is_err());
    let attributes = (0..129).map(|i| format!("a{i}='x' ")).collect::<String>();
    assert!(parsed(&format!("<pre {attributes}>[ab]</pre>")).is_err());
    // Individually small nested candidates must also respect the aggregate
    // render budget; a hostile page cannot request a full rescan per ancestor.
    let repeated = format!(
        "{}{}{}",
        "<pre>".repeat(28),
        "a".repeat(1024 * 1024),
        "</pre>".repeat(28)
    );
    assert!(parsed(&repeated).is_err());
    assert!(parsed("<script>unfinished").is_err());
}

#[test]
fn redirects_keep_provider_allow_renamed_slug_and_share_one_deadline() {
    let flag = AtomicBool::new(false);
    let deadline = until();
    let mut seen = Vec::new();
    let result = transfer(ONE, &flag, deadline, &mut |url, passed| {
        assert_eq!(deadline, passed);
        seen.push(url.to_owned());
        Ok(if seen.len() == 1 {
            response(301, Some("/music-sheet/fixture-vp-two/"), &[])
        } else {
            response(200, None, TWO_HTML)
        })
    })
    .unwrap();
    assert_eq!(seen, [ONE, TWO]);
    assert_eq!(result.0, TWO);
    assert_eq!(
        parse(result.1.into(), ONE, &result.0, &flag)
            .unwrap()
            .requested_url,
        ONE
    );
    let mut count = 0;
    assert!(
        transfer(ONE, &flag, until(), &mut |_, _| {
            count += 1;
            Ok(response(302, Some(TWO), &[]))
        })
        .unwrap_err()
        .contains("Слишком много")
    );
    assert_eq!(count, 6);
    for location in [
        "https://other.example/music-sheet/a/",
        "https://virtualpiano.net.evil.example/a",
        "https://user@virtualpiano.net/a",
        "https://127.0.0.1/a",
    ] {
        assert!(
            transfer(ONE, &flag, until(), &mut |_, _| Ok(response(
                302,
                Some(location),
                &[]
            )))
            .is_err()
        );
    }
}

#[test]
fn redirected_page_query_is_retained_in_transport_but_not_portable_identity() {
    const FINAL: &str =
        "https://www.virtualpiano.net/music-sheet/fixture-vp-two/?check=1&next=%2Fmusic-sheet%2F";
    let flag = AtomicBool::new(false);
    let mut seen = Vec::new();
    let (final_url, bytes) = transfer(ONE, &flag, until(), &mut |url, _| {
        seen.push(url.to_owned());
        Ok(if seen.len() == 1 {
            response(302, Some(FINAL), &[])
        } else {
            response(200, None, TWO_HTML)
        })
    })
    .unwrap();
    assert_eq!(seen, [ONE, FINAL]);
    assert_eq!(final_url, FINAL);
    let material = parse(bytes.into(), ONE, &final_url, &flag).unwrap();
    assert_eq!(material.requested_url, ONE);
    assert_eq!(material.url, TWO);
    assert_eq!(material.raw_notation, "[a s d] !@# | e");
    assert_eq!(material.bytes.as_ref(), TWO_HTML);
    assert!(parse(TWO_HTML.into(), &format!("{ONE}?check=1"), FINAL, &flag).is_err());
    for invalid in [
        "https://evil.example/music-sheet/fixture-vp-two/?check=1",
        "https://user@virtualpiano.net/music-sheet/fixture-vp-two/?check=1",
        "https://virtualpiano.net:444/music-sheet/fixture-vp-two/?check=1",
        "http://virtualpiano.net/music-sheet/fixture-vp-two/?check=1",
        "https://virtualpiano.net/music-sheet/fixture-vp-two/?check=\r\nInjected:header",
        "https://virtualpiano.net/music-sheet/fixture-vp-two/?check=with space",
        "https://virtualpiano.net/music-sheet/fixture-vp-two/?check=\"quoted\"",
        "https://virtualpiano.net/music-sheet/fixture-vp-two/?check=%xy",
        "https://virtualpiano.net/music-sheet/fixture-vp-two/?check=1#fragment",
        "https://virtualpiano.net/search/?check=1",
    ] {
        assert!(
            parse(TWO_HTML.into(), ONE, invalid, &flag).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn transfer_does_not_retry_denial_limit_or_error_and_checks_after_io() {
    for status in [401, 403, 404, 429, 500, 503] {
        let mut count = 0;
        let result = transfer(ONE, &AtomicBool::new(false), until(), &mut |_, _| {
            count += 1;
            Ok(response(status, None, &[]))
        });
        assert!(result.is_err());
        assert_eq!(count, 1);
    }
    let flag = AtomicBool::new(false);
    assert_eq!(
        transfer(ONE, &flag, until(), &mut |_, _| {
            flag.store(true, Ordering::Release);
            Ok(response(200, None, ONE_HTML))
        })
        .unwrap_err(),
        CANCELLED
    );
    let mut called = false;
    assert!(
        transfer(ONE, &AtomicBool::new(false), Instant::now(), &mut |_, _| {
            called = true;
            Ok(response(200, None, ONE_HTML))
        })
        .is_err()
    );
    assert!(!called);
    assert_eq!(
        transfer(ONE, &AtomicBool::new(false), until(), &mut |_, _| Ok(
            response(200, None, &vec![0; MAX_BYTES + 1])
        ))
        .unwrap_err(),
        TOO_LARGE
    );
}

#[test]
fn fixture_selection_and_delay_are_ci_guarded_without_live_fallback() {
    assert!(Source::choose(true, None).is_err());
    assert!(Source::choose(false, Some("relative".into())).is_err());
    assert!(matches!(Source::choose(false, None).unwrap(), Source::Live));
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/catalog_virtual_fetch/fixtures");
    let source = Source::choose(true, Some(path)).unwrap();
    assert_eq!(
        source
            .get(ONE, until(), &AtomicBool::new(false))
            .unwrap()
            .body,
        ONE_HTML
    );
    assert!(
        source
            .get(
                "https://virtualpiano.net/music-sheet/nonexistent/",
                until(),
                &AtomicBool::new(false)
            )
            .is_err()
    );
    assert_eq!(
        fixture_delay(false, true, Some("invalid")).unwrap(),
        Duration::ZERO
    );
    assert_eq!(
        fixture_delay(true, false, Some("invalid")).unwrap(),
        Duration::ZERO
    );
    assert_eq!(
        fixture_delay(true, true, Some("5000")).unwrap(),
        Duration::from_secs(5)
    );
    for invalid in ["5001", "-1", " 1", "1.0", "", "+1"] {
        assert!(fixture_delay(true, true, Some(invalid)).is_err());
    }
    assert_eq!(
        pause(Duration::from_secs(5), until(), &AtomicBool::new(true)).unwrap_err(),
        CANCELLED
    );
}
