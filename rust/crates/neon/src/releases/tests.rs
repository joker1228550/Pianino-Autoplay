use super::*;
use Decision::{Automatic, Confirm, Empty};
use Reason::*;

const BASE: Query<'static> = Query {
    title: "Theme",
    artist: Credit::Performer("Artist"),
    album: "",
};
fn uuid(n: usize) -> String {
    format!("00000000-1234-1234-5678-{n:012}")
}
fn edition(id: usize, group: usize) -> String {
    format!(
        r#"{{"id":"{}","release-group":{{"id":"{}"}},"title":"Album","date":"2020","status":"Official"}}"#,
        uuid(id),
        uuid(group)
    )
}
fn track(id: usize, title: &str, artist: &str, releases: &[String]) -> String {
    format!(
        r#"{{"id":"{}","title":"{title}","artist-credit":[{{"name":"{artist}"}}],"releases":[{}]}}"#,
        uuid(id),
        releases.join(",")
    )
}
fn response(tracks: &[String]) -> String {
    format!(
        r#"{{"count":{},"recordings":[{}]}}"#,
        tracks.len(),
        tracks.join(",")
    )
}
fn sample() -> String {
    response(&[track(1, "Theme", "Artist", &[edition(2, 3)])])
}
fn choose_page(q: Query<'_>, page: &str) -> Search {
    q.decide(page.as_bytes()).unwrap()
}

#[test]
fn reproduces_3186_three_recordings_and_untrusted_metadata() {
    let page = response(&[
        track(4, "Theme", "Other Artist", &[edition(5, 5)]),
        track(6, "Theme (Remix)", "Artist", &[edition(4, 4)]),
        track(1, "Theme", "Artist", &[edition(2, 3)]),
    ]);
    let s = choose_page(BASE, &page);
    assert_eq!(s.decision, Automatic);
    assert_eq!(s.candidates.len(), 3);
    let first = &s.candidates[0];
    assert_eq!(first.recording, uuid(1));
    assert_eq!(first.group, uuid(3));
    assert_eq!(first.release(), uuid(2));
    assert_eq!(
        first.front(),
        format!("https://coverartarchive.org/release/{}/front-500", uuid(2))
    );
    for artist in [
        Credit::Unknown,
        Credit::Uploader("Artist"),
        Credit::Performer(""),
        Credit::Performer("Unknown Artist"),
        Credit::Performer("Неизвестный исполнитель"),
    ] {
        let q = Query { artist, ..BASE };
        assert!(!q.url().unwrap().contains("artist"));
        let result = choose_page(q, &page);
        assert_eq!(result.candidates.len(), 3);
        assert_eq!(result.decision, Confirm(UnknownArtist));
    }
    assert_eq!(
        choose_page(BASE, &page.replace("\"count\":3", "\"count\":100")).decision,
        Confirm(Incomplete)
    );
}

#[test]
fn identity_keeps_versions_words_and_collaboration_credit() {
    let query = Query {
        title: "  тЕМА   №1 ",
        artist: Credit::Performer("АНЯ и Лея"),
        ..BASE
    };
    let page = sample().replace("Theme", "Тема №1").replace(
        r#"{"name":"Artist"}"#,
        r#"{"name":"Аня","joinphrase":" и "},{"name":"Лея"}"#,
    );
    assert_eq!(choose_page(query, &page).decision, Automatic);
    for artist in ["Аня", "Аня Лея", "Лея и Аня"] {
        assert_eq!(
            choose_page(
                Query {
                    artist: Credit::Performer(artist),
                    ..query
                },
                &page
            )
            .decision,
            Confirm(NoExactMatch)
        );
    }
    assert_eq!(
        choose_page(query, &page.replace("№1", "№1 (Remix)")).decision,
        Confirm(NoExactMatch)
    );
}

#[test]
fn versions_never_auto_attach_even_when_the_query_includes_the_version() {
    for title in [
        "Theme (REMIX)",
        "Theme [cover]",
        "Live – Theme",
        "Theme (кавер)",
        "Theme 2020 Remaster",
        "Theme (Instrumental)",
    ] {
        assert_eq!(
            choose_page(Query { title, ..BASE }, &sample().replace("Theme", title)).decision,
            Confirm(Version)
        );
    }
    for change in [
        sample().replace("\"artist-credit\"", "\"video\":true,\"artist-credit\""),
        sample().replace(
            "\"artist-credit\"",
            "\"disambiguation\":\"studio version\",\"artist-credit\"",
        ),
        sample().replace(
            "\"release-group\":{",
            "\"release-group\":{\"secondary-types\":[\"Live\"],",
        ),
        sample().replace("Album", "Album · acoustic"),
    ] {
        assert_eq!(choose_page(BASE, &change).decision, Confirm(Version));
    }
    assert_eq!(
        choose_page(
            Query {
                title: "Deliver",
                ..BASE
            },
            &sample().replace("Theme", "Deliver")
        )
        .decision,
        Automatic
    );
}

#[test]
fn disambiguation_before_display_limit_and_after_album_filter() {
    let one = track(1, "Theme", "Artist", &[edition(2, 3)]);
    let two = track(
        4,
        "Theme",
        "Artist",
        &[edition(5, 6).replace("Album", "Album B")],
    );
    for pair in [[one.clone(), two.clone()], [two.clone(), one.clone()]] {
        assert_eq!(
            choose_page(
                Query {
                    album: "Album",
                    ..BASE
                },
                &response(&pair)
            )
            .decision,
            Confirm(MultipleRecordings)
        );
    }
    let duplicate = choose_page(BASE, &response(&[one.clone(), one]));
    assert_eq!(duplicate.decision, Confirm(Incomplete));
    assert_eq!(duplicate.candidates.len(), 1);
    let multiple = |editions: &[String]| {
        choose_page(BASE, &response(&[track(1, "Theme", "Artist", editions)]))
    };
    assert_eq!(
        multiple(&[edition(2, 3), edition(4, 5)]).decision,
        Confirm(MultipleGroups)
    );
    assert_eq!(
        multiple(&[edition(2, 3), edition(4, 3)]).decision,
        Confirm(MultipleEditions)
    );
    assert_eq!(
        multiple(&[edition(2, 3).replace("Official", "Bootleg")]).decision,
        Confirm(Unofficial)
    );
    let single = multiple(&[edition(2, 3).replace("Official", "Bootleg"), edition(5, 3)]);
    assert_eq!(single.decision, Automatic);
    assert_eq!(single.candidates[0].release(), uuid(5));
    assert_eq!(
        multiple(&[edition(2, 3), edition(2, 3)]).decision,
        Confirm(Incomplete)
    );
    assert_eq!(
        multiple(&[edition(2, 3), edition(4, 3).replace("Official", "")]).decision,
        Confirm(Incomplete)
    );
    let long = multiple(&(1..=25).map(|i| edition(i, 3)).collect::<Vec<_>>());
    assert_eq!(long.candidates.len(), 24);
    assert_eq!(long.decision, Confirm(Incomplete));
}

#[test]
fn malformed_ids_and_truncation_cannot_prove_a_unique_result() {
    let rejected = choose_page(BASE, &sample().replace(&uuid(2), "../unsafe"));
    assert!(rejected.candidates.is_empty());
    assert_eq!(rejected.decision, Confirm(Incomplete));
    assert_eq!(
        choose_page(BASE, &sample().replace(&uuid(3), "missing")).decision,
        Confirm(Incomplete)
    );
    assert_eq!(choose_page(BASE, &response(&[])).decision, Empty);
    assert_eq!(
        choose_page(
            Query {
                album: "Album B",
                ..BASE
            },
            &sample()
        )
        .decision,
        Empty
    );
    assert!(BASE.decide(b"{").is_err());
}

#[test]
fn query_uses_bounded_escaped_fields_and_never_sends_uploader() {
    let q = Query {
        title: r#"A "B" \ &?=+"#,
        album: "Я",
        artist: Credit::Uploader("someone"),
    };
    assert_eq!(
        q.url().unwrap(),
        "https://musicbrainz.org/ws/2/recording?fmt=json&limit=30&query=recording%3A%22A%20%5C%22B%5C%22%20%5C%5C%20%26%3F%3D%2B%22%20AND%20release%3A%22%D0%AF%22"
    );
    for title in ["", "  ", "x\ny", &"🎹".repeat(129)] {
        let q = Query { title, ..BASE };
        assert!(q.url().is_err());
        assert!(q.decide(sample().as_bytes()).is_err());
    }
    assert!(
        Query {
            title: &"🎹".repeat(128),
            ..BASE
        }
        .url()
        .is_ok()
    );
}
