//! Cover metadata is requested only from the explicit cover editor, never
//! while enumerating the library. Catalog search has its separate entry.
//! No cookies, proxy credentials or profile URLs are imported by either path.
mod address;
pub(crate) mod catalog;
#[cfg(windows)]
mod checked_transport;
mod http;
mod page;
#[cfg(windows)]
mod recognition_link_input;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod tls;
#[cfg(windows)]
mod transport;

use crate::releases::{
    Candidate, Credit, Query, Search,
    requests::{Dispatcher, Error, LIMIT, TIMEOUT, Target},
};
use address::Address;
use http::Reply;
use std::{
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
const CANCEL: &str = "Запрос отменён.";
const TIME: &str = "Время ожидания истекло. Повторите запрос позже.";
const OFFLINE: &str = "Сетевые обложки отключены. Можно выбрать файл на компьютере.";
const REDIRECT: &str = "Сайт перенаправляет на другой адрес. Укажите прямую ссылку.";
const NONE: &str = "Обложка не найдена. Выберите другой вариант.";
const MAX_IMAGE: usize = 16 * 1024 * 1024;

pub(crate) enum Source {
    Live,
    Fixture(PathBuf),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Search,
    Page,
    Image,
    Catalog,
    Sequence,
}
pub(crate) enum Picture {
    Page(String),
    Direct(String),
    Release(Box<Candidate>),
}
impl Source {
    pub fn editor(ci: bool) -> Result<Self> {
        if ci {
            return std::env::var_os("PIANINO_ONLINE_FIXTURE")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(Self::Fixture)
                .ok_or_else(|| OFFLINE.into());
        }
        if std::env::var_os("PIANINO_OFFLINE_METADATA").is_some_and(|x| x == "1") {
            return Err(OFFLINE.into());
        }
        Ok(Self::Live)
    }
    fn get(
        &self,
        url: &Address,
        deadline: Instant,
        flag: &AtomicBool,
        kind: Kind,
    ) -> Result<Reply> {
        check(deadline, flag)?;
        let reply = match self {
            #[cfg(windows)]
            Self::Live => transport::get(url, deadline, flag, kind)?,
            #[cfg(not(windows))]
            Self::Live => return Err(OFFLINE.into()),
            Self::Fixture(path) => fixture(path, url, kind)?,
        };
        check(deadline, flag)?;
        Ok(reply)
    }
}

fn check(deadline: Instant, cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCEL.into())
    } else if Instant::now() >= deadline {
        Err(TIME.into())
    } else {
        Ok(())
    }
}
fn status(code: u16) -> String {
    match code {
        301 | 302 | 303 | 307 | 308 => REDIRECT.into(),
        404 => NONE.into(),
        429 | 503 => "Сервис временно ограничил запросы. Повторите позже.".into(),
        403 => "Сервис отклонил запрос.".into(),
        _ => format!("Ошибка сервиса HTTP {code}."),
    }
}
fn reason(err: Error) -> String {
    match err {
        Error::Offline => OFFLINE.into(),
        Error::Timeout => TIME.into(),
        Error::Cancelled => CANCEL.into(),
        Error::Status(n) => status(n),
        Error::Invalid(s) => s.into(),
        Error::Transport => "Ошибка подключения к MusicBrainz.".into(),
    }
}
pub(crate) fn search(
    source: &Source,
    target: Target,
    fields: &[String; 3],
    flag: &AtomicBool,
) -> Result<Search> {
    static GATE: OnceLock<Mutex<Dispatcher>> = OnceLock::new();
    let guard = GATE.get_or_init(|| Mutex::new(Dispatcher::default()));
    let mut gate = guard.lock().map_err(|_| "Поиск временно недоступен.")?;
    if flag.load(Ordering::Acquire) {
        return Err(CANCEL.into());
    }
    let query = Query {
        title: &fields[0],
        artist: if fields[1].trim().is_empty() {
            Credit::Unknown
        } else {
            Credit::Performer(&fields[1])
        },
        album: &fields[2],
    };
    let wait = gate.wait(Instant::now());
    if wait > Duration::from_millis(1100) {
        return Err(format!(
            "Сервис просит подождать ещё {} с.",
            wait.as_secs().saturating_add(1)
        ));
    }
    gate.replace(target, query).map_err(reason)?;
    let request = loop {
        if flag.load(Ordering::Acquire) {
            gate.cancel();
            return Err(CANCEL.into());
        }
        if let Some(r) = gate.dispatch(Instant::now()) {
            break r;
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    let now = Instant::now();
    let deadline = now + request.remaining(now);
    let reply = Address::new(request.url())
        .map_err(str::to_owned)
        .and_then(|addr| source.get(&addr, deadline, flag, Kind::Search));
    let mut failure = None;
    let done = match reply {
        Ok(r) => request.response(r.status, &r.body, r.retry),
        Err(e) => {
            failure = Some(e);
            request.failed(Error::Transport)
        }
    };
    if flag.load(Ordering::Acquire) {
        gate.cancel();
    }
    let result = gate.receive(Instant::now(), target, done).ok_or(CANCEL)?;
    result.map_err(|e| failure.unwrap_or_else(|| reason(e)))
}

// Source pages are opt-in. Restrict their paths to sheet/sequence pages,
// not arbitrary endpoints, query strings or user routes.
fn source_page(raw: &str) -> Result<Address> {
    const BAD_PAGE: &str = "Нужна HTTPS-ссылка на композицию Online Sequencer или Virtual Piano.";
    let url = Address::new(raw.trim()).map_err(|_| BAD_PAGE)?;
    let path = url.path.strip_suffix('/').unwrap_or(&url.path);
    let host = url.host.strip_prefix("www.").unwrap_or(&url.host);
    let allowed = match host {
        "onlinesequencer.net" => path.strip_prefix('/').is_some_and(|s| {
            !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit())
        }),
        "virtualpiano.net" => path.strip_prefix("/music-sheet/").is_some_and(|s| {
            !s.is_empty()
                && s.len() <= 512
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        }),
        _ => false,
    };
    if !allowed {
        return Err(BAD_PAGE.into());
    }
    Ok(url)
}

pub(crate) fn picture(
    source: &Source,
    picture: &Picture,
    flag: &AtomicBool,
) -> Result<(Vec<u8>, String)> {
    let deadline = Instant::now() + TIMEOUT;
    let (mut url, origin, redirects) = match picture {
        Picture::Page(raw) => {
            let page_url = source_page(raw)?;
            let r = source.get(&page_url, deadline, flag, Kind::Page)?;
            if r.status != 200 {
                return Err(status(r.status));
            }
            let image = Address::new(&page::extract(&r.body)?)?;
            (
                image,
                format!("Изображение страницы · {}", page_url.host),
                0,
            )
        }
        Picture::Direct(raw) => {
            let url = Address::new(raw.trim())?;
            let label = format!("HTTPS · {}", url.host);
            (url, label, 0)
        }
        Picture::Release(r) => {
            let label = |s: &str| s.replace("://", " ").chars().take(180).collect::<String>();
            (
                Address::new(&r.front())?,
                format!(
                    "MusicBrainz · {} · {} · {}",
                    label(&r.artist),
                    label(&r.album),
                    r.release()
                ),
                4,
            )
        }
    };
    for hop in 0..=redirects {
        let r = source.get(&url, deadline, flag, Kind::Image)?;
        match r.status {
            200 if !r.body.is_empty() && r.body.len() <= MAX_IMAGE => return Ok((r.body, origin)),
            200 => return Err(NONE.into()),
            301 | 302 | 303 | 307 | 308 if hop < redirects => {
                url = url.follow(r.location.as_deref().ok_or(REDIRECT)?)?
            }
            code => return Err(status(code)),
        }
    }
    Err(REDIRECT.into())
}

// CI does not read the system clipboard or contact servers. All transitions,
// including failed and cancelled requests, use the same parser and editor.
fn fixture(path: &std::path::Path, url: &Address, kind: Kind) -> Result<Reply> {
    if kind == Kind::Page {
        let html = if url.path == "/music-sheet/empty/" {
            "<html><head></head></html>"
        } else {
            r#"<meta property="og:image" content="https://art.example.org/cover.bmp">"#
        };
        return Ok(http::response(200, html.as_bytes().to_vec()));
    }
    if kind == Kind::Search {
        if url.host != "musicbrainz.org" {
            return Err(OFFLINE.into());
        }
        let data = include_bytes!("network/recordings.json");
        if data.len() > LIMIT {
            return Err(OFFLINE.into());
        }
        return Ok(http::response(200, data.to_vec()));
    }
    if url.host == "coverartarchive.org" {
        if url.path.contains("22222222-2222-2222-2222-222222222222") {
            std::thread::sleep(Duration::from_millis(450));
        }
        let mut r = http::response(307, Vec::new());
        r.location = Some("https://archive.org/download/fixture.bmp".into());
        return Ok(r);
    }
    if url.host == "art.example.org" {
        if url.path == "/moved.bmp" {
            let mut r = http::response(302, Vec::new());
            r.location = Some("https://archive.org/download/fixture.bmp".into());
            return Ok(r);
        }
        if url.path != "/cover.bmp" {
            return Ok(http::response(404, Vec::new()));
        }
    } else if url.host != "archive.org" {
        return Err(OFFLINE.into());
    }
    if !path.is_absolute()
        || !std::fs::symlink_metadata(path)
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_IMAGE as u64)
    {
        return Err(OFFLINE.into());
    }
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_IMAGE as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| OFFLINE)?;
    Ok(http::response(200, bytes))
}

#[cfg(windows)]
pub(crate) fn recognition_link_request(raw: &str) -> Result<(&'static str, Vec<u8>)> {
    use recognition_link_input::{Link, VIDEO, packet, parse};
    match parse(raw)? {
        Link::Direct { format, .. } => Ok((format.extension(), packet(raw)?)),
        Link::Youtube(_) => Err(VIDEO.into()),
    }
}
