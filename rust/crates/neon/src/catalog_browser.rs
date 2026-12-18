//! Bounded content conversion shared by the native browser and ordinary catalog.
//! It accepts no commands, filenames, destinations or playback instructions from
//! a page. Browser transport identity is checked again at the UI boundary.
use crate::{catalog::SourceId, catalog_material, catalog_virtual_fetch};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const CHALLENGE: &str = "Сайт запросил проверку. Выполните её на странице и нажмите «Прочитать».";

#[derive(Clone)]
pub(crate) enum Material {
    Online(catalog_material::Material),
    Virtual(catalog_virtual_fetch::Material),
}
impl Material {
    pub fn source(&self) -> SourceId {
        match self {
            Self::Online(_) => SourceId::OnlineSequencer,
            Self::Virtual(_) => SourceId::VirtualPiano,
        }
    }
    pub fn url(&self) -> &str {
        match self {
            Self::Online(value) => &value.url,
            Self::Virtual(value) => &value.url,
        }
    }
    pub fn title(&self) -> &str {
        match self {
            Self::Online(value) => value.title.as_deref().unwrap_or("Online Sequencer"),
            Self::Virtual(value) => value.title.as_deref().unwrap_or("Virtual Piano"),
        }
    }
    pub fn bytes(&self) -> &Arc<[u8]> {
        match self {
            Self::Online(value) => &value.bytes,
            Self::Virtual(value) => &value.bytes,
        }
    }
}

pub(crate) enum Page {
    Sequence {
        url: String,
        title: Option<String>,
        api: String,
    },
    Virtual(catalog_virtual_fetch::Material),
}

pub(crate) fn page(
    provider: SourceId,
    initial_url: &str,
    final_url: &str,
    status: u16,
    bytes: Arc<[u8]>,
    cancel: &AtomicBool,
) -> Result<Page, String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Передача страницы отменена.".into());
    }
    if status != 200 {
        return Err(format!("Сайт вернул HTTP {status}. Страница не передана."));
    }
    if bytes.is_empty() || bytes.len() > catalog_material::MAX_PAGE_BYTES {
        return Err("Пустая или слишком большая страница. Допустимо до 6 МБ.".into());
    }
    let initial = provider.page_url(initial_url).map_err(str::to_owned)?;
    let final_id = provider.page_url(final_url).map_err(str::to_owned)?;
    if initial != initial_url
        || final_id != final_url
        || (provider == SourceId::OnlineSequencer && initial != final_id)
    {
        return Err(
            "Во время передачи изменилась композиция. Откройте нужную страницу снова.".into(),
        );
    }
    match provider {
        SourceId::OnlineSequencer => {
            let (title, api) =
                catalog_material::browser_page(final_url, &bytes, cancel).map_err(|error| {
                    match error {
                        crate::catalog::Failure::BrowserRequired => CHALLENGE.to_owned(),
                        _ => error.label().to_owned(),
                    }
                })?;
            Ok(Page::Sequence {
                url: final_id,
                title,
                api,
            })
        }
        SourceId::VirtualPiano => {
            // The ordinary VP client already accepts a renamed sheet on the
            // same site. Preserve its original request and visible final URL;
            // the native transfer button will prepare the final sheet item.
            let target = crate::network::catalog::virtual_piano_redirect(initial_url, final_url)
                .map_err(|error| error.label().to_owned())?;
            if target != final_url {
                return Err("Адрес Virtual Piano изменился во время чтения.".into());
            }
            catalog_virtual_fetch::parse(bytes, initial_url, final_url, cancel)
                .map(Page::Virtual)
                .map_err(|error| {
                    if error == catalog_virtual_fetch::CHALLENGE {
                        CHALLENGE.to_owned()
                    } else {
                        error
                    }
                })
        }
        _ => Err("Встроенная передача для этого источника не подключена.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_page_requires_exact_material_identity_and_success_status() {
        let flag = AtomicBool::new(false);
        let body: Arc<[u8]> = Arc::from(&b"<html><head><title>Fixture - Online Sequencer</title></head><body><a href='/app/api/get_proto.php?v=2&id=318701&r=7'>Source</a></body></html>"[..]);
        let url = "https://onlinesequencer.net/318701";
        let parse = |initial, final_url, status| {
            page(
                SourceId::OnlineSequencer,
                initial,
                final_url,
                status,
                body.clone(),
                &flag,
            )
        };
        assert!(
            matches!(parse(url, url, 200).unwrap(), Page::Sequence { api, .. } if api == "https://onlinesequencer.net/app/api/get_proto.php?v=2&id=318701&r=7")
        );
        for status in [0, 204, 301, 401, 403, 429, 503] {
            assert!(parse(url, url, status).is_err());
        }
        assert!(parse(url, "https://onlinesequencer.net/318702", 200).is_err());
        assert!(parse(url, "https://example.org/318701", 200).is_err());
        flag.store(true, Ordering::Release);
        assert!(parse(url, url, 200).is_err());
    }
    #[test]
    fn challenge_or_wrong_proto_cannot_become_ready_material() {
        let flag = AtomicBool::new(false);
        let url = "https://onlinesequencer.net/318701";
        for html in [
            "<html><title>Just a moment</title><a href='/app/api/get_proto.php?v=2&id=318701&r=7'>Download</a></html>",
            "<html><a href='/app/api/get_proto.php?v=2&id=318702&r=7'>Other</a></html>",
        ] {
            assert!(
                page(
                    SourceId::OnlineSequencer,
                    url,
                    url,
                    200,
                    Arc::from(html.as_bytes()),
                    &flag
                )
                .is_err()
            );
        }
        assert!(
            catalog_material::browser_sequence(
                url.into(),
                None,
                Arc::from(&b"<html>blocked</html>"[..])
            )
            .is_err()
        );
    }
    #[test]
    fn virtual_piano_renamed_sheet_keeps_request_and_visible_final_identity() {
        let flag = AtomicBool::new(false);
        let initial = "https://virtualpiano.net/music-sheet/old-name/";
        let target = "https://virtualpiano.net/music-sheet/new-name/";
        let html: Arc<[u8]> = Arc::from(&b"<html><head><title>Fixture</title></head><body><div id=\"sheet-content\"><p class=\"wp-block-paragraph\">[as] d</p></div></body></html>"[..]);
        let Page::Virtual(material) = page(
            SourceId::VirtualPiano,
            initial,
            target,
            200,
            html.clone(),
            &flag,
        )
        .unwrap() else {
            panic!("wrong provider");
        };
        assert_eq!(material.requested_url, initial);
        assert_eq!(material.url, target);
        assert_eq!(material.raw_notation, "[as] d");
        assert!(
            page(
                SourceId::VirtualPiano,
                initial,
                "https://example.org/music-sheet/new-name/",
                200,
                html,
                &flag
            )
            .is_err()
        );
    }
}
