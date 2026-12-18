//! Catalog-only entry to the existing checked socket and Schannel transport.
//! No cookies, ambient authorization, redirects or browser state are imported.
use super::address::Address;
use crate::catalog::{Failure, SourceId};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub(crate) struct Response {
    pub status: u16,
    pub retry: Option<Duration>,
    pub body: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MaterialKind {
    Page,
    Sequence,
}

pub(crate) struct MaterialResponse {
    pub status: u16,
    pub retry: Option<Duration>,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

/// Only the exact public item URL is accepted as an acquisition input.
pub(crate) fn item_id(url: &str) -> Result<u32, Failure> {
    let canonical = SourceId::OnlineSequencer
        .page_url(url)
        .map_err(|_| Failure::InvalidRequest)?;
    if canonical != url {
        return Err(Failure::InvalidRequest);
    }
    url.rsplit('/')
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or(Failure::InvalidRequest)
}

fn valid_revision(revision: &str) -> bool {
    (1..=64).contains(&revision.len()) && revision.bytes().all(|b| b.is_ascii_digit())
}

pub(crate) fn sequence_url(id: u32, revision: &str) -> Result<String, Failure> {
    if id == 0 || id > 999_999_999 || !valid_revision(revision) {
        return Err(Failure::InvalidRequest);
    }
    Ok(format!(
        "https://onlinesequencer.net/app/api/get_proto.php?v=2&id={id}&r={revision}"
    ))
}

pub(crate) fn sequence_revision(url: &str, id: u32) -> Result<String, Failure> {
    let address = material_address(url, id, MaterialKind::Sequence)?;
    Ok(address
        .path
        .rsplit_once("&r=")
        .expect("validated proto query")
        .1
        .into())
}

fn material_address(url: &str, id: u32, kind: MaterialKind) -> Result<Address, Failure> {
    if id == 0 || id > 999_999_999 {
        return Err(Failure::InvalidRequest);
    }
    let address = Address::new(url).map_err(|_| Failure::InvalidRequest)?;
    if !matches!(
        address.host.as_str(),
        "onlinesequencer.net" | "www.onlinesequencer.net"
    ) {
        return Err(Failure::InvalidRequest);
    }
    match kind {
        MaterialKind::Page => {
            if SourceId::OnlineSequencer.page_url(url).ok().as_deref()
                != Some(format!("https://onlinesequencer.net/{id}").as_str())
            {
                return Err(Failure::InvalidRequest);
            }
        }
        MaterialKind::Sequence => {
            let prefix = format!("/app/api/get_proto.php?v=2&id={id}&r=");
            if !address
                .path
                .strip_prefix(&prefix)
                .is_some_and(valid_revision)
            {
                return Err(Failure::InvalidRequest);
            }
        }
    }
    Ok(address)
}

/// Redirects have the same identity and endpoint checks as the initial read.
/// Relative parent paths, fragments and query extensions are never resolved.
pub(crate) fn material_redirect(
    current: &str,
    location: &str,
    id: u32,
    kind: MaterialKind,
) -> Result<String, Failure> {
    let old = material_address(current, id, kind).map_err(|_| Failure::Redirect)?;
    let next = if location.starts_with('/') && !location.starts_with("//") {
        format!("https://{}{location}", old.host)
    } else if location.starts_with('?') && kind == MaterialKind::Sequence {
        let path = old.path.split('?').next().expect("validated proto path");
        format!("https://{}{path}{location}", old.host)
    } else {
        location.to_owned()
    };
    material_address(&next, id, kind).map_err(|_| Failure::Redirect)?;
    Ok(next)
}

fn virtual_piano_address(url: &str) -> Result<Address, Failure> {
    let address = Address::new(url).map_err(|_| Failure::InvalidRequest)?;
    if !matches!(
        address.host.as_str(),
        "virtualpiano.net" | "www.virtualpiano.net"
    ) {
        return Err(Failure::InvalidRequest);
    }
    Ok(address)
}

/// A redirect may add a provider-owned query to a sheet's transport URL. Check
/// the complete address first; only then omit the query from the portable page
/// identity. The actual request continues to use the complete validated URL.
pub(crate) fn virtual_piano_page_identity(url: &str) -> Result<String, Failure> {
    let address = virtual_piano_address(url)?;
    let path = address
        .path
        .split('?')
        .next()
        .expect("validated address path");
    SourceId::VirtualPiano
        .page_url(&format!("https://{}{path}", address.host))
        .map_err(|_| Failure::InvalidRequest)
}

/// Virtual Piano may rename a sheet's slug. Keep this independent from the
/// stricter Online Sequencer item identity: every hop still stays on the exact
/// provider, uses HTTPS and passes the common public-DNS/TLS transport checks.
pub(crate) fn virtual_piano_redirect(current: &str, location: &str) -> Result<String, Failure> {
    let old = virtual_piano_address(current).map_err(|_| Failure::Redirect)?;
    if location.is_empty()
        || location.len() > 8192
        || !location.is_ascii()
        || location
            .bytes()
            .any(|b| !(33..=126).contains(&b) || b == b'\\')
    {
        return Err(Failure::Redirect);
    }
    // The legacy web client removes fragments and upgrades HTTP to HTTPS.
    // A fragment-only loop remains bounded by the caller's five-hop budget.
    let location = location.split('#').next().unwrap();
    let absolute = if location
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
    {
        location.to_owned()
    } else if location
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
    {
        let tail = &location[7..];
        let end = tail.find(['/', '?']).unwrap_or(tail.len());
        let (authority, path) = tail.split_at(end);
        let host = authority.strip_suffix(":80").unwrap_or(authority);
        if host.contains(':') {
            return Err(Failure::Redirect);
        }
        format!("https://{host}{path}")
    } else if location.starts_with("//") {
        format!("https:{location}")
    } else if location.starts_with('/') {
        format!("https://{}{location}", old.host)
    } else if location.is_empty() {
        format!("https://{}{}", old.host, old.path)
    } else if location.starts_with('?') {
        format!(
            "https://{}{}{location}",
            old.host,
            old.path.split('?').next().unwrap()
        )
    } else {
        if location
            .split('/')
            .next()
            .is_some_and(|part| part.contains(':'))
        {
            return Err(Failure::Redirect);
        }
        let base = old.path.split('?').next().unwrap();
        let directory = base.rsplit_once('/').map_or("", |(dir, _)| dir);
        format!("https://{}{directory}/{location}", old.host)
    };
    let next = virtual_piano_address(&absolute).map_err(|_| Failure::Redirect)?;
    let (path, query) = next
        .path
        .split_once('?')
        .map_or((next.path.as_str(), None), |(p, q)| (p, Some(q)));
    let trailing = path.ends_with('/') || path.ends_with("/.") || path.ends_with("/..");
    let mut segments = Vec::new();
    for part in path.split('/').skip(1) {
        match part {
            "." => {}
            ".." => {
                segments.pop();
            }
            _ => segments.push(part),
        }
    }
    let mut path = format!("/{}", segments.join("/"));
    if trailing && !path.ends_with('/') {
        path.push('/');
    }
    if let Some(query) = query {
        path.push('?');
        path.push_str(query);
    }
    let result = format!("https://{}{path}", next.host);
    virtual_piano_address(&result).map_err(|_| Failure::Redirect)?;
    Ok(result)
}

pub(crate) fn get_virtual_piano_page(
    url: &str,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<MaterialResponse, Failure> {
    let reply = request(
        virtual_piano_address(url)?,
        super::Kind::Catalog,
        deadline,
        cancel,
    )?;
    Ok(MaterialResponse {
        status: reply.status,
        retry: reply.retry,
        location: reply.location,
        body: reply.body,
    })
}

fn address(url: &str) -> Result<Address, Failure> {
    let value = Address::new(url).map_err(|_| Failure::InvalidRequest)?;
    let expected = match value.host.as_str() {
        "onlinesequencer.net" => "/sequences?",
        "virtualpiano.net" => "/wp-json/wp/v2/search?",
        _ => return Err(Failure::InvalidRequest),
    };
    if !value.path.starts_with(expected) {
        return Err(Failure::InvalidRequest);
    }
    Ok(value)
}

#[cfg(any(windows, test))]
fn transport_failure(reason: &str) -> Failure {
    match reason {
        super::CANCEL => Failure::Cancelled,
        // DNS has its own shorter deadline, before the full request deadline.
        super::TIME => Failure::Timeout,
        super::http::BIG => Failure::TooLarge,
        super::http::INVALID => Failure::ChangedMarkup,
        _ => Failure::Offline,
    }
}

pub(crate) fn get(url: &str, deadline: Instant, cancel: &AtomicBool) -> Result<Response, Failure> {
    let reply = request(address(url)?, super::Kind::Catalog, deadline, cancel)?;
    Ok(Response {
        status: reply.status,
        retry: reply.retry,
        body: reply.body,
    })
}

pub(crate) fn get_material(
    url: &str,
    id: u32,
    kind: MaterialKind,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<MaterialResponse, Failure> {
    let target = material_address(url, id, kind)?;
    let kind = match kind {
        MaterialKind::Page => super::Kind::Catalog,
        MaterialKind::Sequence => super::Kind::Sequence,
    };
    let reply = request(target, kind, deadline, cancel)?;
    Ok(MaterialResponse {
        status: reply.status,
        retry: reply.retry,
        location: reply.location,
        body: reply.body,
    })
}

fn request(
    url: Address,
    kind: super::Kind,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<super::http::Reply, Failure> {
    if cancel.load(Ordering::Acquire) {
        return Err(Failure::Cancelled);
    }
    if Instant::now() >= deadline {
        return Err(Failure::Timeout);
    }
    #[cfg(windows)]
    {
        let reply = super::transport::get(&url, deadline, cancel, kind);
        if cancel.load(Ordering::Acquire) {
            return Err(Failure::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(Failure::Timeout);
        }
        reply.map_err(|reason| transport_failure(&reason))
    }
    #[cfg(not(windows))]
    {
        let _ = (url, kind);
        Err(Failure::Offline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_piano_hops_allow_renamed_slugs_without_widening_provider_access() {
        const OLD: &str = "https://virtualpiano.net/music-sheet/old/";
        for (location, expected) in [
            (
                "/music-sheet/new/",
                "https://virtualpiano.net/music-sheet/new/",
            ),
            ("../new/", "https://virtualpiano.net/music-sheet/new/"),
            (
                "https://www.virtualpiano.net/music-sheet/new/#score",
                "https://www.virtualpiano.net/music-sheet/new/",
            ),
            (
                "http://virtualpiano.net/music-sheet/new/",
                "https://virtualpiano.net/music-sheet/new/",
            ),
            (
                "http://virtualpiano.net:80/music-sheet/new/",
                "https://virtualpiano.net/music-sheet/new/",
            ),
            (
                "//virtualpiano.net/music-sheet/new/",
                "https://virtualpiano.net/music-sheet/new/",
            ),
            ("#score", OLD),
            (
                "?check=1",
                "https://virtualpiano.net/music-sheet/old/?check=1",
            ),
        ] {
            assert_eq!(
                virtual_piano_redirect(OLD, location).unwrap(),
                expected,
                "{location}"
            );
        }
        for bad in [
            "https://evil.example/music-sheet/new/",
            "//evil.example/",
            "javascript:alert(1)",
            "https://user@virtualpiano.net/",
            "https://virtualpiano.net:444/",
            "http://virtualpiano.net:443/",
            "https://127.0.0.1/",
            "https://virtualpiano.net.evil.example/",
            "https://virtualpiano.net/a\\b",
            " /music-sheet/new/",
            "https://virtualpiano.net/\r\nInjected:header",
        ] {
            assert_eq!(
                virtual_piano_redirect(OLD, bad),
                Err(Failure::Redirect),
                "{bad}"
            );
        }
        assert!(matches!(
            get_virtual_piano_page(
                OLD,
                Instant::now() + Duration::from_secs(1),
                &AtomicBool::new(true)
            ),
            Err(Failure::Cancelled)
        ));
        assert!(matches!(
            get_virtual_piano_page(
                "https://other.example/",
                Instant::now() + Duration::from_secs(1),
                &AtomicBool::new(false)
            ),
            Err(Failure::InvalidRequest)
        ));
    }

    #[test]
    fn material_inputs_and_redirects_keep_the_captured_identity() {
        const ITEM: &str = "https://onlinesequencer.net/318701";
        const API: &str = "https://onlinesequencer.net/app/api/get_proto.php?v=2&id=318701&r=7";
        assert_eq!(item_id(ITEM), Ok(318701));
        for bad in [
            "https://www.onlinesequencer.net/318701",
            "https://onlinesequencer.net/318701/",
            "https://onlinesequencer.net/0318701",
            "https://onlinesequencer.net/318701?x=1",
            "https://onlinesequencer.net/0",
            "http://onlinesequencer.net/318701",
            "https://user@onlinesequencer.net/318701",
        ] {
            assert_eq!(item_id(bad), Err(Failure::InvalidRequest), "{bad}");
        }
        assert_eq!(sequence_url(318701, "7").unwrap(), API);
        assert_eq!(sequence_revision(API, 318701).unwrap(), "7");
        for bad in [
            "https://onlinesequencer.net/app/api/get_proto.php?v=1&id=318701&r=7",
            "https://onlinesequencer.net/app/api/get_proto.php?v=2&id=318702&r=7",
            "https://onlinesequencer.net/app/api/get_proto.php?v=2&id=318701&r=7&extra=1",
            "https://onlinesequencer.net/app/api/get_proto.php?v=2&id=318701&r=7#other",
            "https://onlinesequencer.net/app/api/get_proto.php?v=2&id=318701&r=%37",
            "https://onlinesequencer.net/app/api/get_proto.php?v=2&id=318701&r=-7",
            "https://onlinesequencer.net.evil.example/app/api/get_proto.php?v=2&id=318701&r=7",
            "https://onlinesequencer.net/app/api/../get_proto.php?v=2&id=318701&r=7",
        ] {
            assert!(
                material_address(bad, 318701, MaterialKind::Sequence).is_err(),
                "{bad}"
            );
        }
        assert_eq!(
            material_redirect(ITEM, "/318701/", 318701, MaterialKind::Page).unwrap(),
            "https://onlinesequencer.net/318701/"
        );
        assert_eq!(
            material_redirect(API, "?v=2&id=318701&r=8", 318701, MaterialKind::Sequence).unwrap(),
            sequence_url(318701, "8").unwrap()
        );
        for location in [
            "/318702",
            "https://evil.example/318701",
            "http://onlinesequencer.net/318701",
            "//onlinesequencer.net/318701",
            "/318701#login",
            "../318701",
        ] {
            assert_eq!(
                material_redirect(ITEM, location, 318701, MaterialKind::Page),
                Err(Failure::Redirect),
                "{location}"
            );
        }
        assert_eq!(
            material_redirect(API, "/318701", 318701, MaterialKind::Sequence),
            Err(Failure::Redirect)
        );
        assert!(matches!(
            get_material(
                API,
                318701,
                MaterialKind::Sequence,
                Instant::now() + Duration::from_secs(1),
                &AtomicBool::new(true)
            ),
            Err(Failure::Cancelled)
        ));
    }

    #[test]
    fn catalog_entry_never_expands_cover_or_untrusted_page_access() {
        assert_eq!(transport_failure(super::super::TIME), Failure::Timeout);
        assert_eq!(transport_failure(super::super::CANCEL), Failure::Cancelled);
        assert_eq!(
            transport_failure(super::super::http::BIG),
            Failure::TooLarge
        );
        assert_eq!(
            transport_failure(super::super::http::INVALID),
            Failure::ChangedMarkup
        );
        assert_eq!(transport_failure("DNS failed"), Failure::Offline);
        for url in [
            "https://onlinesequencer.net/sequences?search=a&page=1",
            "https://virtualpiano.net/wp-json/wp/v2/search?search=a",
        ] {
            assert!(address(url).is_ok());
        }
        for url in [
            "https://virtualpiano.net/music-sheet/title/",
            "https://onlinesequencer.net/123",
            "https://onlinesequencer.net/../sequences?search=a",
            "https://onlinesequencer.net.evil.example/sequences?search=a",
            "https://user@onlinesequencer.net/sequences?search=a",
            "https://127.0.0.1/sequences?search=a",
            "http://onlinesequencer.net/sequences?search=a",
        ] {
            assert_eq!(address(url).unwrap_err(), Failure::InvalidRequest);
        }
        let flag = AtomicBool::new(true);
        assert!(matches!(
            get(
                "https://onlinesequencer.net/sequences?search=a",
                Instant::now(),
                &flag
            ),
            Err(Failure::Cancelled)
        ));
    }
}
