//! Acquire one Online Sequencer source without decoding, playback or publication.
//! The immutable URL and original bytes belong to the request that selected it.
//! Reference WebClient d6198e54… and Importer 4903b658… match sources.sha256.
mod page;
#[cfg(test)]
mod tests;
mod transfer;

use crate::{
    catalog::Failure,
    catalog_fetch::html,
    network::catalog::{self as net, MaterialKind, MaterialResponse},
};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub(crate) const MAX_PAGE_BYTES: usize = 6 * 1024 * 1024;
pub(crate) const MAX_SEQUENCE_BYTES: usize = 32 * 1024 * 1024;
const FIXTURE_ENV: &str = "PIANINO_CATALOG_MATERIAL_FIXTURE";
const TOTAL_TIMEOUT: Duration = Duration::from_secs(60);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static COOLDOWN: Mutex<Option<transfer::Cooldown>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Material {
    pub url: String,
    pub title: Option<String>,
    pub bytes: Arc<[u8]>,
}

/// Reuse the ordinary bounded page parser for a page captured by WebView2.
/// Transport status/origin/navigation are checked by the browser owner before
/// calling this helper; the same-ID proto URL is still derived independently.
pub(crate) fn browser_page(
    url: &str,
    bytes: &[u8],
    cancel: &AtomicBool,
) -> Result<(Option<String>, String), Failure> {
    let id = net::item_id(url)?;
    let page = page::read(id, bytes, cancel)?;
    Ok((page.title, page.sequence_url))
}

pub(crate) fn browser_sequence(
    url: String,
    title: Option<String>,
    bytes: Arc<[u8]>,
) -> Result<Material, Failure> {
    net::item_id(&url)?;
    page::sequence_body(&bytes)?;
    Ok(Material { url, title, bytes })
}

struct Active<'a>(&'a AtomicBool);
impl<'a> Active<'a> {
    fn acquire(flag: &'a AtomicBool) -> Result<Self, Failure> {
        flag.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map(|_| Self(flag))
            .map_err(|_| Failure::Busy)
    }
}
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

enum Source {
    Live,
    Fixture(PathBuf),
}
impl Source {
    fn choose(ci: bool, fixture: Option<PathBuf>) -> Result<Self, Failure> {
        match fixture {
            Some(path) if path.is_absolute() => Ok(Self::Fixture(path)),
            Some(_) => Err(Failure::InvalidRequest),
            None if ci => Err(Failure::Offline),
            None => Ok(Self::Live),
        }
    }
    fn get(
        &self,
        id: u32,
        url: &str,
        kind: MaterialKind,
        deadline: Instant,
        cancel: &AtomicBool,
    ) -> Result<MaterialResponse, Failure> {
        match self {
            Self::Live => net::get_material(url, id, kind, deadline, cancel),
            Self::Fixture(path) => {
                let name = match kind {
                    MaterialKind::Page => format!("online-sequencer-{id}.html"),
                    MaterialKind::Sequence => {
                        let revision = net::sequence_revision(url, id)?;
                        format!("online-sequencer-{id}-r{revision}.sequence")
                    }
                };
                Ok(MaterialResponse {
                    status: 200,
                    retry: None,
                    location: None,
                    body: read_fixture(&path.join(name), limit(kind), deadline, cancel)?,
                })
            }
        }
    }
}

fn limit(kind: MaterialKind) -> usize {
    match kind {
        MaterialKind::Page => MAX_PAGE_BYTES,
        MaterialKind::Sequence => MAX_SEQUENCE_BYTES,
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

fn read_fixture(
    path: &Path,
    maximum: usize,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, Failure> {
    check(cancel, deadline)?;
    let metadata = path.metadata().map_err(|_| Failure::Offline)?;
    if !metadata.is_file() {
        return Err(Failure::InvalidRequest);
    }
    if metadata.len() > maximum as u64 {
        return Err(Failure::TooLarge);
    }
    let mut file = File::open(path).map_err(|_| Failure::Offline)?;
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        check(cancel, deadline)?;
        let n = file.read(&mut chunk).map_err(|_| Failure::Offline)?;
        if n == 0 {
            break;
        }
        if n > maximum - bytes.len() {
            return Err(Failure::TooLarge);
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
    check(cancel, deadline)?;
    Ok(bytes)
}

fn fixture_delay(ci: bool, fixture: bool, value: Option<&str>) -> Result<Duration, Failure> {
    if !ci || !fixture {
        return Ok(Duration::ZERO);
    }
    let Some(value) = value else {
        return Ok(Duration::ZERO);
    };
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Failure::InvalidRequest);
    }
    let milliseconds = value.parse::<u64>().map_err(|_| Failure::InvalidRequest)?;
    if milliseconds > 5000 {
        return Err(Failure::InvalidRequest);
    }
    Ok(Duration::from_millis(milliseconds))
}

fn acquire(
    source: &Source,
    url: &str,
    cancel: &AtomicBool,
    delay: Duration,
) -> Result<Material, Failure> {
    let id = net::item_id(url)?;
    let deadline = Instant::now() + TOTAL_TIMEOUT;
    check(cancel, deadline)?;
    let live = matches!(source, Source::Live);
    let local_cooldown = Mutex::new(None);
    let transfer = transfer::Transfer {
        id,
        cancel,
        deadline,
        retry: live,
        cooldown: if live { &COOLDOWN } else { &local_cooldown },
    };
    transfer.admit()?;
    transfer.pause(delay)?;
    let mut request = |target: &str, kind, until| source.get(id, target, kind, until, cancel);
    let mut pause = |wait| transfer.pause(wait);
    let body = transfer.stage(url, MaterialKind::Page, &mut request, &mut pause)?;
    let page = page::read(id, &body, cancel);
    check(cancel, deadline)?;
    let page = page?;
    drop(body);
    let bytes = transfer.stage(
        &page.sequence_url,
        MaterialKind::Sequence,
        &mut request,
        &mut pause,
    )?;
    let valid = page::sequence_body(&bytes);
    check(cancel, deadline)?;
    valid?;
    let bytes = bytes.into();
    check(cancel, deadline)?;
    Ok(Material {
        url: url.into(),
        title: page.title,
        bytes,
    })
}

pub(crate) fn fetch(url: &str, cancel: &AtomicBool, ci: bool) -> Result<Material, Failure> {
    net::item_id(url)?;
    if cancel.load(Ordering::Acquire) {
        return Err(Failure::Cancelled);
    }
    let _active = Active::acquire(&ACTIVE)?;
    if std::env::var_os("PIANINO_CATALOG_OFFLINE").is_some_and(|v| v == "1") {
        return Err(Failure::Offline);
    }
    let ci = ci || std::env::args_os().any(|s| s == "--ci");
    let source = Source::choose(ci, std::env::var_os(FIXTURE_ENV).map(PathBuf::from))?;
    let delay = fixture_delay(
        ci,
        matches!(source, Source::Fixture(_)),
        std::env::var("PIANINO_CATALOG_MATERIAL_DELAY_MS")
            .ok()
            .as_deref(),
    )?;
    acquire(&source, url, cancel, delay)
}
