//! Catalog-only entry to the existing checked socket and Schannel transport.
//! No cookies, ambient authorization, redirects or browser state are imported.
use super::address::Address;
use crate::catalog::Failure;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub(crate) struct Response {
    pub status: u16,
    pub retry: Option<Duration>,
    pub body: Vec<u8>,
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
    let url = address(url)?;
    if cancel.load(Ordering::Acquire) {
        return Err(Failure::Cancelled);
    }
    if Instant::now() >= deadline {
        return Err(Failure::Timeout);
    }
    #[cfg(windows)]
    {
        let reply = super::transport::get(&url, deadline, cancel, super::Kind::Catalog);
        if cancel.load(Ordering::Acquire) {
            return Err(Failure::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(Failure::Timeout);
        }
        let reply = reply.map_err(|reason| transport_failure(&reason))?;
        Ok(Response {
            status: reply.status,
            retry: reply.retry,
            body: reply.body,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Err(Failure::Offline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
