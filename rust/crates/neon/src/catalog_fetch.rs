//! Explicit, bounded catalog reads. Independent of document, playback and covers.
//! Only Online Sequencer and Virtual Piano have native search adapters; the
//! remaining directory entries retain their explicit browser/manual workflow.
pub(crate) mod html;
mod online;
#[cfg(test)]
mod tests;
mod virtual_piano;

use crate::{
    catalog::{Failure, Page, Query, SourceId},
    network::catalog::Response,
};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub(crate) const MAX_BYTES: usize = 6 * 1024 * 1024;
const FIXTURE_ENV: &str = "PIANINO_CATALOG_FIXTURE";
static ACTIVE: AtomicBool = AtomicBool::new(false);
static COOLDOWN: Mutex<[Option<Limit>; 2]> = Mutex::new([None, None]);

#[derive(Clone, Copy)]
enum Limit {
    Until(Instant),
    Indefinite(u64),
}
impl Limit {
    fn remaining(self, now: Instant) -> Option<u64> {
        match self {
            Self::Until(end) if end > now => {
                let remaining = end.duration_since(now);
                Some(
                    remaining
                        .as_secs()
                        .saturating_add(u64::from(remaining.subsec_nanos() != 0)),
                )
            }
            Self::Indefinite(seconds) => Some(seconds),
            Self::Until(_) => None,
        }
    }
}
struct Active<'a>(&'a AtomicBool);
impl<'a> Active<'a> {
    fn acquire(active: &'a AtomicBool) -> Result<Self, Failure> {
        active
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map(|_| Self(active))
            .map_err(|_| Failure::Busy)
    }
}
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn source_index(source: SourceId) -> Result<usize, Failure> {
    match source {
        SourceId::OnlineSequencer => Ok(0),
        SourceId::VirtualPiano => Ok(1),
        _ => Err(Failure::InvalidRequest),
    }
}
fn encoded(text: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}
fn endpoint(query: &Query) -> Result<String, Failure> {
    query.validate().map_err(|_| Failure::InvalidRequest)?;
    match query.source {
        SourceId::OnlineSequencer => query.url().map_err(|_| Failure::InvalidRequest),
        SourceId::VirtualPiano => Ok(format!(
            "https://virtualpiano.net/wp-json/wp/v2/search?search={}&subtype=music_sheet&per_page=100",
            encoded(query.search.trim())
        )),
        _ => Err(Failure::InvalidRequest),
    }
}
fn check(cancel: &AtomicBool, deadline: Instant) -> Result<(), Failure> {
    if cancel.load(Ordering::Acquire) {
        Err(Failure::Cancelled)
    } else if Instant::now() >= deadline {
        Err(Failure::Timeout)
    } else {
        Ok(())
    }
}

pub(crate) fn paged_fixture_enabled() -> bool {
    std::env::args_os().any(|arg| arg == "--ci")
        && std::env::var_os("PIANINO_CATALOG_PAGED_FIXTURE").is_some_and(|v| v == "1")
        && std::env::var_os(FIXTURE_ENV).is_some_and(|v| Path::new(&v).is_absolute())
}

fn fixture(path: &Path, query: &Query, paged: bool) -> Result<Response, Failure> {
    if !path.is_absolute() {
        return Err(Failure::InvalidRequest);
    }
    let name = match query.source {
        SourceId::OnlineSequencer if paged => {
            format!("online-sequencer-page-{}.html", query.page)
        }
        SourceId::OnlineSequencer => "online-sequencer.html".into(),
        SourceId::VirtualPiano => "virtual-piano.json".into(),
        _ => return Err(Failure::InvalidRequest),
    };
    let mut body = Vec::new();
    File::open(path.join(name))
        .map_err(|_| Failure::Offline)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut body)
        .map_err(|_| Failure::Offline)?;
    if body.len() > MAX_BYTES {
        return Err(Failure::TooLarge);
    }
    Ok(Response {
        status: 200,
        retry: None,
        body,
    })
}

fn classify(status: u16, retry: Option<Duration>) -> Result<(), Failure> {
    match status {
        200 => Ok(()),
        401 | 403 => Err(Failure::Denied(status)),
        404 => Err(Failure::NotFound),
        429 | 503 => Err(Failure::RateLimited {
            retry_after_secs: retry.map(|d| d.as_secs()),
        }),
        301 | 302 | 303 | 307 | 308 => Err(Failure::Redirect),
        other => Err(Failure::Http(other)),
    }
}

pub(crate) fn parse(query: &Query, bytes: &[u8]) -> Result<Page, Failure> {
    query.validate().map_err(|_| Failure::InvalidRequest)?;
    if bytes.len() > MAX_BYTES {
        return Err(Failure::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Failure::ChangedMarkup)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text).trim();
    if text.is_empty() {
        return Err(Failure::ChangedMarkup);
    }
    let starts_html = text.starts_with('<');
    if starts_html {
        let lower = text.to_ascii_lowercase();
        if lower.contains("cf-chl-widget") || lower.contains("cf-chl-") {
            return Err(Failure::BrowserRequired);
        }
    }
    // The same bounded tree serves challenge checks and catalog cards. Large
    // HTML responses used to allocate and scan this tree twice per search.
    let doc = if starts_html || query.source == SourceId::OnlineSequencer {
        Some(html::Document::parse(text)?)
    } else {
        None
    };
    if starts_html
        && doc.as_ref().is_some_and(|doc| {
            doc.nodes.iter().enumerate().any(|(i, node)| {
                if !node.name.eq_ignore_ascii_case("title") {
                    return false;
                }
                let title = doc.text(i).to_ascii_lowercase();
                [
                    "just a moment",
                    "attention required",
                    "checking your browser",
                    "verify you are human",
                    "access denied",
                ]
                .iter()
                .any(|marker| title.starts_with(marker))
            })
        })
    {
        return Err(Failure::BrowserRequired);
    }
    let page = match query.source {
        SourceId::OnlineSequencer => online::parse(query, doc.as_ref().expect("online HTML tree")),
        SourceId::VirtualPiano => virtual_piano::parse(query, text),
        _ => Err(Failure::InvalidRequest),
    }?;
    page.validate(query).map_err(|_| Failure::ChangedMarkup)?;
    Ok(page)
}

pub(crate) fn fetch(query: &Query, cancel: &AtomicBool) -> Result<Page, Failure> {
    let index = source_index(query.source)?;
    let url = endpoint(query)?;
    let timeout = Duration::from_secs(if index == 0 { 15 } else { 25 });
    let deadline = Instant::now() + timeout;
    check(cancel, deadline)?;
    if query.source == SourceId::VirtualPiano && query.search.trim().is_empty() {
        return Ok(Page::new(query));
    }
    let _active = Active::acquire(&ACTIVE)?;
    if std::env::var_os("PIANINO_CATALOG_OFFLINE").is_some_and(|v| v == "1") {
        return Err(Failure::Offline);
    }
    let fixture_root = std::env::var_os(FIXTURE_ENV).map(PathBuf::from);
    let response = if let Some(path) = fixture_root {
        let paged = paged_fixture_enabled();
        if paged && query.page > 1 {
            // A bounded CI-only delay makes cancellation during a real
            // worker observable. Ordinary/live routes never use it.
            let end = Instant::now() + Duration::from_millis(1500);
            while Instant::now() < end {
                check(cancel, deadline)?;
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        fixture(&path, query, paged)?
    } else {
        if std::env::args_os().any(|arg| arg == "--ci") {
            return Err(Failure::Offline);
        }
        if let Some(seconds) = COOLDOWN.lock().map_err(|_| Failure::Busy)?[index]
            .and_then(|limit| limit.remaining(Instant::now()))
        {
            return Err(Failure::RateLimited {
                retry_after_secs: Some(seconds),
            });
        }
        let response = crate::network::catalog::get(&url, deadline, cancel)?;
        if matches!(response.status, 429 | 503)
            && let Some(wait) = response.retry
        {
            let now = Instant::now();
            let until = now
                .checked_add(wait)
                .map(Limit::Until)
                .unwrap_or(Limit::Indefinite(wait.as_secs()));
            COOLDOWN.lock().map_err(|_| Failure::Busy)?[index] = Some(until);
        }
        response
    };
    check(cancel, deadline)?;
    classify(response.status, response.retry)?;
    let page = parse(query, &response.body)?;
    check(cancel, deadline)?;
    Ok(page)
}
