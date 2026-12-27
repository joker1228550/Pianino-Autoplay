//! One selected Virtual Piano page, with the pinned legacy HTML/timing inputs.
//! No browser session, MIDI download, retry loop, playback or library write.
//! Importer c532d06d…; WebClient dc5e14b0… in reference/sources.sha256.
mod entities;
mod html;
mod page;
#[cfg(test)]
mod tests;

use crate::{catalog::SourceId, network::catalog as net};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub(crate) const MAX_BYTES: usize = 6 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(25);
const FIXTURE_ENV: &str = "PIANINO_CATALOG_MATERIAL_FIXTURE";
pub(crate) const CANCELLED: &str = "Подготовка Virtual Piano отменена.";
const TOO_LARGE: &str = "Ответ Virtual Piano превышает допустимые 6 МБ.";
const OFFLINE: &str =
    "Страница Virtual Piano недоступна. Проверьте подключение и повторите загрузку.";
pub(crate) const CHALLENGE: &str = "Virtual Piano запросил проверку в браузере. Нажмите «На сайте», выполните проверку и передайте страницу в каталог.";
static ACTIVE: AtomicBool = AtomicBool::new(false);

pub(crate) use pianino_neon::catalog_virtual::Material;

struct Active;
impl Active {
    fn acquire() -> Result<Self, String> {
        ACTIVE
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map(|_| Self)
            .map_err(|_| "Дождитесь завершения предыдущей загрузки Virtual Piano.".into())
    }
}
impl Drop for Active {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Release);
    }
}

enum Source {
    Live,
    Fixture(PathBuf),
}
impl Source {
    fn choose(ci: bool, fixture: Option<PathBuf>) -> Result<Self, String> {
        match fixture {
            Some(path) if path.is_absolute() => Ok(Self::Fixture(path)),
            Some(_) => {
                Err("Папка контрольных страниц Virtual Piano должна иметь абсолютный путь.".into())
            }
            None if ci => {
                Err("Сетевой доступ Virtual Piano отключён в CI без контрольной страницы.".into())
            }
            None => Ok(Self::Live),
        }
    }
    fn get(
        &self,
        url: &str,
        deadline: Instant,
        cancel: &AtomicBool,
    ) -> Result<net::MaterialResponse, String> {
        match self {
            Self::Live => {
                net::get_virtual_piano_page(url, deadline, cancel).map_err(|e| e.label().to_owned())
            }
            Self::Fixture(path) => {
                let canonical = canonical(url)?;
                let slug = canonical.trim_end_matches('/').rsplit('/').next().unwrap();
                Ok(net::MaterialResponse {
                    status: 200,
                    retry: None,
                    location: None,
                    body: read_fixture(
                        &path.join(format!("virtual-piano-{slug}.html")),
                        deadline,
                        cancel,
                    )?,
                })
            }
        }
    }
}

fn canonical(url: &str) -> Result<String, String> {
    SourceId::VirtualPiano.page_url(url).map_err(str::to_owned)
}

fn check(cancel: &AtomicBool, deadline: Instant) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else if Instant::now() >= deadline {
        Err("Virtual Piano не ответил за 25 секунд. Повторите загрузку.".into())
    } else {
        Ok(())
    }
}

fn read_fixture(path: &Path, deadline: Instant, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    check(cancel, deadline)?;
    let metadata = path.metadata().map_err(|_| OFFLINE)?;
    if !metadata.is_file() {
        return Err("Контрольная страница Virtual Piano не является файлом.".into());
    }
    if metadata.len() > MAX_BYTES as u64 {
        return Err(TOO_LARGE.into());
    }
    let mut file = File::open(path).map_err(|_| OFFLINE)?;
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        check(cancel, deadline)?;
        let n = file.read(&mut chunk).map_err(|_| OFFLINE)?;
        if n == 0 {
            break;
        }
        if n > MAX_BYTES - bytes.len() {
            return Err(TOO_LARGE.into());
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
    check(cancel, deadline)?;
    Ok(bytes)
}

fn fixture_delay(ci: bool, fixture: bool, value: Option<&str>) -> Result<Duration, String> {
    if !ci || !fixture {
        return Ok(Duration::ZERO);
    }
    let Some(value) = value else {
        return Ok(Duration::ZERO);
    };
    let milliseconds = value
        .parse::<u64>()
        .ok()
        .filter(|ms| !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) && *ms <= 5000)
        .ok_or("Некорректная задержка контрольной страницы Virtual Piano.")?;
    Ok(Duration::from_millis(milliseconds))
}

fn pause(delay: Duration, deadline: Instant, cancel: &AtomicBool) -> Result<(), String> {
    check(cancel, deadline)?;
    let until = Instant::now()
        .checked_add(delay)
        .ok_or("Некорректная задержка загрузки.")?;
    loop {
        check(cancel, deadline)?;
        let remaining = until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(());
        }
        std::thread::sleep(remaining.min(Duration::from_millis(15)));
    }
}

fn transfer(
    initial: &str,
    cancel: &AtomicBool,
    deadline: Instant,
    request: &mut impl FnMut(&str, Instant) -> Result<net::MaterialResponse, String>,
) -> Result<(String, Vec<u8>), String> {
    let mut url = initial.to_owned();
    for hop in 0..=5 {
        check(cancel, deadline)?;
        let reply = request(&url, deadline)?;
        check(cancel, deadline)?;
        if reply.body.len() > MAX_BYTES {
            return Err(TOO_LARGE.into());
        }
        match reply.status {
            300..=399 => {
                if hop == 5 { return Err("Слишком много перенаправлений Virtual Piano.".into()); }
                let location = reply.location.as_deref().ok_or("Virtual Piano вернул перенаправление без адреса.")?;
                url = net::virtual_piano_redirect(&url, location)
                    .map_err(|_| "Перенаправление Virtual Piano ведёт на недопустимый адрес.")?;
            }
            401 | 403 => return Err(CHALLENGE.into()),
            404 => return Err("Страница Virtual Piano не найдена (404). Возможно, её адрес изменился.".into()),
            429 => return Err("Virtual Piano временно ограничил частоту запросов. Повторите загрузку немного позже.".into()),
            200..=299 => return Ok((url, reply.body)),
            status => return Err(format!("Virtual Piano вернул HTTP {status}. Повторите загрузку позже.")),
        }
    }
    unreachable!("the sixth response cannot redirect")
}

pub(crate) fn parse(
    bytes: Arc<[u8]>,
    requested_url: &str,
    final_url: &str,
    cancel: &AtomicBool,
) -> Result<Material, String> {
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    if bytes.len() > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    if canonical(requested_url)? != requested_url {
        return Err("Нужна каноническая ссылка на композицию Virtual Piano.".into());
    }
    let requested_url = requested_url.to_owned();
    let url = net::virtual_piano_page_identity(final_url)
        .map_err(|_| "Конечный адрес Virtual Piano не соответствует странице композиции.")?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| "Virtual Piano вернул страницу с неподдерживаемой кодировкой UTF-8.")?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.trim().is_empty() {
        return Err("Virtual Piano вернул пустую страницу.".into());
    }
    let page = page::read(text, &url, cancel)?;
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    Ok(Material {
        requested_url,
        url,
        title: page.title,
        artist: page.artist,
        difficulty: page.difficulty,
        recommended_time_ms: page.recommended_time_ms,
        sheet_tempo: page.sheet_tempo,
        raw_notation: page.raw_notation,
        bytes,
    })
}

pub(crate) fn fetch(url: &str, cancel: &AtomicBool, ci: bool) -> Result<Material, String> {
    if canonical(url)? != url {
        return Err("Нужна каноническая ссылка на композицию Virtual Piano.".into());
    }
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    let _active = Active::acquire()?;
    if std::env::var_os("PIANINO_CATALOG_OFFLINE").is_some_and(|v| v == "1") {
        return Err(OFFLINE.into());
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
    let deadline = Instant::now() + TIMEOUT;
    pause(delay, deadline, cancel)?;
    let (final_url, bytes) = transfer(url, cancel, deadline, &mut |target, until| {
        source.get(target, until, cancel)
    })?;
    let result = parse(bytes.into(), url, &final_url, cancel);
    check(cancel, deadline)?;
    result
}
