//! Top-level browser scope and fixture identities. Subresources never acquire
//! application privileges; only a completed provider material page can export.
use crate::{catalog::SourceId, network::catalog as network};

pub(super) const URL_LIMIT: usize = 8192;
#[derive(Clone)]
pub(super) struct Policy {
    pub provider: SourceId,
    fixture: Option<String>,
}

impl Policy {
    fn host(&self) -> &'static str {
        match self.provider {
            SourceId::OnlineSequencer => "onlinesequencer.net",
            SourceId::VirtualPiano => "virtualpiano.net",
            _ => unreachable!("provider checked at construction"),
        }
    }
    pub fn new(provider: SourceId) -> Result<Self, String> {
        if !matches!(provider, SourceId::OnlineSequencer | SourceId::VirtualPiano) {
            return Err("Для этого поставщика встроенный сайт недоступен.".into());
        }
        Ok(Self {
            provider,
            fixture: None,
        })
    }
    pub fn fixture(provider: SourceId, origin: &str, ci: bool) -> Result<Self, String> {
        let port = origin
            .strip_prefix("http://127.0.0.1:")
            .filter(|port| {
                !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit())
            })
            .and_then(|port| port.parse::<u16>().ok())
            .filter(|port| *port != 0);
        if !ci || !std::env::args_os().any(|a| a == "--ci") || port.is_none() {
            return Err("Локальные страницы браузера доступны только явному CI-стенду.".into());
        }
        let mut policy = Self::new(provider)?;
        policy.fixture = Some(origin.to_owned());
        Ok(policy)
    }
    pub fn allowed(&self, url: &str) -> bool {
        self.canonical_transport(url).is_ok()
    }

    pub fn navigate_target(&self, input: &str) -> Result<String, String> {
        if let Some(origin) = &self.fixture {
            if self.canonical_transport(input).is_ok() {
                return Ok(input.into());
            }
            let canonical = Self::new(self.provider)?.canonical_transport(input)?;
            let prefix = format!("https://{}", self.host());
            let path = canonical
                .strip_prefix(&prefix)
                .ok_or("Некорректный адрес контрольного сайта.")?;
            Ok(format!("{origin}{path}"))
        } else {
            self.canonical_transport(input)?;
            Ok(input.to_owned())
        }
    }

    pub fn canonical_transport(&self, url: &str) -> Result<String, String> {
        if url.len() > URL_LIMIT
            || !url.is_ascii()
            || url
                .bytes()
                .any(|b| b <= 32 || b >= 127 || b"\\\"<>".contains(&b))
        {
            return Err("Недопустимый адрес страницы.".into());
        }
        if let Some(origin) = &self.fixture {
            let tail = url
                .strip_prefix(origin)
                .filter(|tail| tail.starts_with('/'))
                .ok_or("Адрес вышел за пределы контрольного сайта.")?;
            return Ok(format!("https://{}{tail}", self.host()));
        }
        let rest = url
            .strip_prefix("https://")
            .ok_or("Встроенный сайт принимает только HTTPS-ссылки своего поставщика.")?;
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..end];
        let host = authority.strip_suffix(":443").unwrap_or(authority);
        if host != self.host() && host != format!("www.{}", self.host()) {
            return Err("Страница другого поставщика не открывается в этом профиле.".into());
        }
        let suffix = &rest[end..];
        let separator = if suffix.starts_with('/') { "" } else { "/" };
        Ok(format!("https://{}{separator}{suffix}", self.host()))
    }

    pub fn material(&self, url: &str) -> Result<String, String> {
        let canonical = self.canonical_transport(url)?;
        let without_fragment = canonical.split('#').next().unwrap_or(&canonical);
        match self.provider {
            SourceId::OnlineSequencer => self
                .provider
                .page_url(without_fragment)
                .map_err(str::to_owned),
            SourceId::VirtualPiano => network::virtual_piano_page_identity(without_fragment)
                .map_err(|_| "Откройте отдельную партитуру Virtual Piano.".into()),
            _ => unreachable!("provider checked at construction"),
        }
    }

    pub fn sequence(&self, page: &str, requested: &str) -> Result<(String, String), String> {
        if self.provider != SourceId::OnlineSequencer {
            return Err("Эта страница не содержит Online Sequencer .sequence.".into());
        }
        let id = network::item_id(&self.material(page)?)
            .map_err(|_| "Не подтверждён ID композиции Online Sequencer.")?;
        let revision = network::sequence_revision(requested, id)
            .map_err(|_| "Ссылка .sequence не соответствует открытой композиции.".to_owned())?;
        let canonical =
            network::sequence_url(id, &revision).map_err(|_| "Некорректная ревизия .sequence.")?;
        let path = canonical
            .strip_prefix("https://onlinesequencer.net")
            .ok_or("Некорректный адрес .sequence.")?;
        let observed = if let Some(origin) = &self.fixture {
            format!("{origin}{path}")
        } else {
            let rest = page
                .strip_prefix("https://")
                .ok_or("Страница .sequence требует HTTPS.")?;
            let host = rest
                .split(['/', '?', '#'])
                .next()
                .ok_or("Некорректный адрес страницы.")?;
            format!("https://{host}{path}")
        };
        self.canonical_transport(&observed)?;
        Ok((canonical, observed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_scope_requires_exact_https_provider() {
        let policy = Policy::new(SourceId::OnlineSequencer).unwrap();
        for url in [
            "https://onlinesequencer.net",
            "https://onlinesequencer.net/sequences?sort=1",
            "https://www.onlinesequencer.net:443/318701#notes",
        ] {
            assert!(policy.allowed(url), "{url}");
        }
        for url in [
            "http://onlinesequencer.net/318701",
            "https://onlinesequencer.net.evil.test/318701",
            "https://onlinesequencer.net@evil.test/318701",
            "https://evil.test@onlinesequencer.net/318701",
            "https://onlinesequencer.net:444/318701",
            "https://onlinesequencer.net\\@evil.test/318701",
            "https://virtualpiano.net/music-sheet/fixture/",
            "file:///C:/private.html",
            "javascript:alert(1)",
            "ms-settings:about",
            "https://onlinesequencer.net/318701\n",
        ] {
            assert!(!policy.allowed(url), "{url}");
        }
        assert!(Policy::new(SourceId::BitMidi).is_err());
    }

    #[test]
    fn material_identity_canonicalizes_only_provider_owned_variations() {
        let online = Policy::new(SourceId::OnlineSequencer).unwrap();
        assert_eq!(
            online
                .material("https://www.onlinesequencer.net:443/318701/#notes")
                .unwrap(),
            "https://onlinesequencer.net/318701"
        );
        assert!(
            online
                .material("https://onlinesequencer.net/318701?other=318702")
                .is_err()
        );
        assert!(
            online
                .material("https://onlinesequencer.net/sequences")
                .is_err()
        );
        let virtual_piano = Policy::new(SourceId::VirtualPiano).unwrap();
        assert_eq!(
            virtual_piano
                .material("https://www.virtualpiano.net/music-sheet/fixture/?check=done#notes")
                .unwrap(),
            "https://virtualpiano.net/music-sheet/fixture/"
        );
        assert!(
            virtual_piano
                .material("https://virtualpiano.net/music-sheet/../private/")
                .is_err()
        );
    }

    #[test]
    fn sequence_request_keeps_exact_item_revision_and_browser_origin() {
        let policy = Policy::new(SourceId::OnlineSequencer).unwrap();
        let page = "https://www.onlinesequencer.net:443/318701#notes";
        let canonical = "https://onlinesequencer.net/app/api/get_proto.php?v=2&id=318701&r=7";
        let (identity, actual) = policy.sequence(page, canonical).unwrap();
        assert_eq!(identity, canonical);
        assert_eq!(
            actual,
            "https://www.onlinesequencer.net:443/app/api/get_proto.php?v=2&id=318701&r=7"
        );
        for url in [
            canonical.replace("318701", "318702"),
            canonical.replace("r=7", "r=other"),
            canonical.replace("v=2", "v=1"),
            canonical.replace("onlinesequencer.net", "evil.test"),
            format!("{canonical}&extra=1"),
            format!("{canonical}#fragment"),
        ] {
            assert!(policy.sequence(page, &url).is_err(), "{url}");
        }
        assert!(
            Policy::new(SourceId::VirtualPiano)
                .unwrap()
                .sequence("https://virtualpiano.net/music-sheet/fixture/", canonical)
                .is_err()
        );
    }

    #[test]
    fn fixture_mapping_preserves_actual_origin_and_requires_explicit_entry_gate() {
        let origin = "http://127.0.0.1:54321";
        assert!(Policy::fixture(SourceId::OnlineSequencer, origin, false).is_err());
        for invalid in [
            "http://localhost:54321",
            "http://127.0.0.1:0",
            "http://127.0.0.1:54321/",
            "https://127.0.0.1:54321",
            "http://127.0.0.1:65536",
        ] {
            assert!(Policy::fixture(SourceId::OnlineSequencer, invalid, true).is_err());
        }
        // Only this module's test can construct a fixture without --ci. The
        // public host entry point always calls the checked constructor above.
        let policy = Policy {
            provider: SourceId::OnlineSequencer,
            fixture: Some(origin.into()),
        };
        let actual = policy
            .navigate_target("https://onlinesequencer.net/318701")
            .unwrap();
        assert_eq!(actual, "http://127.0.0.1:54321/318701");
        assert_eq!(
            policy.material(&actual).unwrap(),
            "https://onlinesequencer.net/318701"
        );
        assert!(!policy.allowed("https://onlinesequencer.net/318701"));
        assert!(!policy.allowed("http://127.0.0.1:543210/318701"));
        assert!(!policy.allowed("http://127.0.0.1:54321@evil.test/318701"));
        let sequence = policy
            .sequence(
                &actual,
                "https://onlinesequencer.net/app/api/get_proto.php?v=2&id=318701&r=7",
            )
            .unwrap();
        assert_eq!(
            sequence.1,
            "http://127.0.0.1:54321/app/api/get_proto.php?v=2&id=318701&r=7"
        );
    }
}
