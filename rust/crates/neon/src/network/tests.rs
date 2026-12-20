use super::*;
use crate::releases::{Decision, Reason};
use std::sync::atomic::AtomicBool;

#[test]
fn simulated_search_and_direct_link_obey_real_rules() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/t10-chords.mid");
    let src = Source::Fixture(path.clone());
    let flag = AtomicBool::new(false);
    let target = Target {
        id: 1,
        digest: [5; 32],
    };
    let fields = ["01 Этюд".to_owned(), String::new(), String::new()];
    let page = search(&src, target, &fields, &flag).unwrap();
    assert_eq!(page.candidates.len(), 2);
    assert_eq!(page.decision, Decision::Confirm(Reason::UnknownArtist));
    let mut fields = fields;
    fields[1] = "Piano".into();
    let page = search(&src, target, &fields, &flag).unwrap();
    assert_eq!(page.decision, Decision::Automatic);
    let art = Picture::Release(Box::new(page.candidates[0].clone()));
    let (data, label) = picture(&src, &art, &flag).unwrap();
    assert!(label.contains(page.candidates[0].release()));
    assert_eq!(data, std::fs::read(path).unwrap());
    for (name, error) in [("moved.bmp", REDIRECT), ("absent.bmp", NONE)] {
        assert_eq!(
            picture(
                &src,
                &Picture::Direct(format!("https://art.example.org/{name}")),
                &flag
            )
            .unwrap_err(),
            error
        );
    }
    let link = Picture::Direct("https://art.example.org/cover.bmp".into());
    assert_eq!(
        picture(&src, &link, &flag).unwrap().1,
        "HTTPS · art.example.org"
    );
    flag.store(true, Ordering::Release);
    assert_eq!(picture(&src, &art, &flag).unwrap_err(), CANCEL);
    assert_eq!(search(&src, target, &fields, &flag).unwrap_err(), CANCEL);
}

#[cfg(windows)]
#[test]
#[ignore = "Optional public reference, no user data. Run separately from offline checks."]
fn public_reference() {
    let fields = [
        "Enjoy the Silence".to_string(),
        "Depeche Mode".to_string(),
        String::new(),
    ];
    let cancelled = AtomicBool::new(false);
    let result = search(
        &Source::Live,
        Target {
            id: 0,
            digest: [0; 32],
        },
        &fields,
        &cancelled,
    );
    let Ok(page) = result else {
        println!("M1_LIVE_UNAVAILABLE search {}", result.unwrap_err());
        return;
    };
    println!(
        "M1_LIVE_RESULTS rows={} decision={:?}",
        page.candidates.len(),
        page.decision
    );
    for item in page
        .candidates
        .iter()
        .filter(|c| c.exact_title && c.exact_artist && c.official)
        .take(2)
    {
        match picture(
            &Source::Live,
            &Picture::Release(Box::new(item.clone())),
            &cancelled,
        ) {
            Ok((bytes, _)) => {
                let png = crate::win::music::codec::normalize(&bytes).expect("valid release image");
                let image = crate::win::music::codec::thumbnail(&png).unwrap();
                let (w, h, _) = image.data();
                println!(
                    "M1_LIVE_FRONT release={} bytes={} png={} tile={w}x{h}",
                    item.release(),
                    bytes.len(),
                    png.len()
                );
                return;
            }
            Err(reason) => println!("M1_LIVE_UNAVAILABLE cover {reason}"),
        }
    }
    println!("M1_LIVE_UNAVAILABLE no confirmed front image");
}

#[test]
fn only_composition_pages_can_supply_art() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/t10-chords.mid");
    let src = Source::Fixture(path.clone());
    let flag = AtomicBool::new(false);
    let download = |page: &str| picture(&src, &Picture::Page(page.into()), &flag);
    for (name, slug) in [
        ("onlinesequencer.net", "318601"),
        ("virtualpiano.net", "music-sheet/title-2/"),
    ] {
        for prefix in ["", "www."] {
            let (bytes, origin) = download(&format!("https://{prefix}{name}/{slug}")).unwrap();
            assert_eq!(bytes, std::fs::read(&path).unwrap());
            assert_eq!(origin, format!("Изображение страницы · {prefix}{name}"));
        }
    }
    for invalid in [
        "https://virtualpiano.net/",
        "https://virtualpiano.net/music-sheet/../login",
        "https://virtualpiano.net/music-sheet/%2F",
        "https://onlinesequencer.net.evil.org/1",
        "https://user@onlinesequencer.net/1",
        "http://onlinesequencer.net/1",
        "https://onlinesequencer.net/1?q=x",
        "https://onlinesequencer.net/1//",
    ] {
        assert!(source_page(invalid).is_err());
    }
    assert!(download("https://virtualpiano.net/music-sheet/empty/").is_err());
    flag.store(true, Ordering::Release);
    assert_eq!(
        download("https://onlinesequencer.net/1").unwrap_err(),
        CANCEL
    );
}

#[cfg(windows)]
#[test]
#[ignore = "Optional provider page probe, only public fixed links."]
fn public_page_reference() {
    let cancelled = AtomicBool::new(false);
    for (host, url) in [
        ("onlinesequencer.net", "https://onlinesequencer.net/318601"),
        (
            "virtualpiano.net",
            "https://virtualpiano.net/music-sheet/twinkle-twinkle-little-star/",
        ),
    ] {
        let result = picture(&Source::Live, &Picture::Page(url.into()), &cancelled).and_then(
            |(bytes, origin)| {
                let png = crate::win::music::codec::normalize(&bytes)?;
                let image = crate::win::music::codec::thumbnail(&png)?;
                let (w, h, _) = image.data();
                assert_eq!(origin, format!("Изображение страницы · {host}"));
                Ok((bytes.len(), png.len(), w, h))
            },
        );
        match result {
            Ok((bytes, png, w, h)) => {
                println!("M1_PAGE_FRONT {host} bytes={bytes} png={png} tile={w}x{h}");
            }
            Err(reason) => println!("M1_PAGE_UNAVAILABLE {host} {reason}"),
        }
    }
}
