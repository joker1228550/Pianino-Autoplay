//! Explicit acquisition of a user-authorized, directly downloadable audio file.
//! This is not a YouTube extractor. No redirects, cookies or automatic queue
//! activation. Reuse the checked public HTTPS connection and native decoders.
#[path = "../../network/address.rs"]
#[allow(dead_code)]
mod address;
#[cfg(windows)]
#[path = "../../network/checked_transport.rs"]
mod checked_transport;
#[path = "../../network/http.rs"]
#[allow(dead_code)]
mod http;
#[path = "../../network/recognition_link_input.rs"]
mod link_input;
#[cfg(windows)]
#[path = "../../network/tls.rs"]
mod tls;

use super::{destination::Directory, hex, probe, publication};
use crate::{State, checked_path, state, verify};
use address::Address;
use link_input::{BAD, Format, Link, VIDEO, parse};
use pianino_midi::project_file::sha256;
use pianino_neon::{recognition_selection::Selection, recognition_source};
#[cfg(windows)]
use std::time::{Duration, Instant};
use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

const LIMIT: usize = 64 * 1024 * 1024;
const CANCEL: &str = "Получение исходника отменено до публикации.";
const OUTPUT: &str = "Выберите новый локальный файл с расширением исходной записи.";
const INCOMPLETE: &str = "Не удалось подтвердить полную запись исходника.";
type Result<T> = std::result::Result<T, String>;

impl Format {
    fn validate(self, path: &Path, bytes: &[u8], stop: &AtomicBool) -> Result<()> {
        cancelled(stop)?;
        match self {
            Self::Wav => {
                let mut source = pianino_recognition::audio::SourceBytes::open(bytes, stop)?;
                source.validate(stop)?;
            }
            Self::Compressed(codec) => {
                codec.verify_header(bytes)?;
                // Scan the complete native stream but retain only the first
                // frame of decoded PCM. No whole-song conversion or inference.
                let prepared = recognition_source::prepare(
                    path,
                    Selection {
                        start_us: 0,
                        end_us: Some(1),
                    },
                    stop,
                )?;
                if prepared.original != bytes || prepared.codec != codec {
                    return Err(INCOMPLETE.into());
                }
            }
        }
        cancelled(stop)
    }
}

fn cancelled(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Acquire) {
        Err(CANCEL.into())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn check(deadline: Instant, stop: &AtomicBool) -> Result<()> {
    cancelled(stop)?;
    if Instant::now() >= deadline {
        return Err("Истекло время получения исходника.".into());
    }
    Ok(())
}

fn fetch(address: &Address, stop: &AtomicBool) -> Result<http::Reply> {
    #[cfg(windows)]
    {
        checked_transport::get(
            address,
            Instant::now() + Duration::from_secs(120),
            stop,
            "audio/wav, audio/mpeg, audio/flac, audio/ogg, audio/mp4, video/mp4, application/ogg, application/octet-stream",
            LIMIT,
            "PianinoStudio/3.18.7 (explicit audio import)",
        )
    }
    #[cfg(not(windows))]
    {
        let _ = (address, stop);
        Err("Нативное сетевое получение исходника доступно только в Windows.".into())
    }
}

fn body(reply: http::Reply) -> Result<Vec<u8>> {
    match reply.status {
        200 if !reply.body.is_empty() && reply.body.len() <= LIMIT => Ok(reply.body),
        200 => Err("Пустой исходник или размер больше 64 МиБ.".into()),
        301 | 302 | 303 | 307 | 308 => {
            Err("Перенаправление запрещено. Укажите прямой адрес аудиофайла.".into())
        }
        206 => Err("Сервер вернул только часть записи.".into()),
        401 | 403 => Err("Сервис не разрешил получить исходник.".into()),
        404 | 410 => Err("Запись недоступна или удалена.".into()),
        429 | 503 => Err("Сервис временно ограничил запросы. Повторите позже.".into()),
        _ => Err("Сервис не вернул полную запись.".into()),
    }
}

fn destination(target: &Path, format: Format) -> Result<PathBuf> {
    let target = checked_path(target)?;
    if target
        .extension()
        .and_then(|value| value.to_str())
        .and_then(Format::from_extension)
        != Some(format)
        || state(&target) != State::Missing
        || target.parent().is_none()
    {
        return Err(OUTPUT.into());
    }
    Ok(target)
}

// A sibling staging directory is created exclusively, never reused. A hard
// exit can leave that private incomplete attempt, but not a partial target.
// Normal failure and cancellation remove only our own single staged file.
static TICKET: AtomicU64 = AtomicU64::new(0);

struct Stage {
    path: PathBuf,
    file: PathBuf,
    directory: Option<Directory>,
}

impl Stage {
    fn new(parent: &Path, format: Format) -> Result<Self> {
        for _ in 0..16 {
            let path = parent.join(format!(
                ".pianino-link-{}-{}",
                std::process::id(),
                TICKET.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => {
                    let directory = Directory::acquire(&path)?;
                    let file = path.join(format!("source.{}", format.extension()));
                    return Ok(Self {
                        path,
                        file,
                        directory: Some(directory),
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(INCOMPLETE.into()),
            }
        }
        Err(INCOMPLETE.into())
    }

    fn check(&self) -> Result<()> {
        self.directory.as_ref().ok_or(INCOMPLETE)?.check()?;
        Ok(())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if self.check().is_ok() {
            let _ = fs::remove_file(&self.file);
            drop(self.directory.take());
            let _ = fs::remove_dir(&self.path);
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Receipt {
    format: Format,
    bytes: usize,
    digest: [u8; 32],
}

fn download(
    raw: &str,
    target: &Path,
    stop: &AtomicBool,
    receive: impl FnOnce(&Address, &AtomicBool) -> Result<http::Reply>,
) -> Result<Receipt> {
    cancelled(stop)?;
    let Link::Direct { address, format } = parse(raw)? else {
        return Err(VIDEO.into());
    };
    let target = destination(target, format)?;
    let parent = target.parent().ok_or(OUTPUT)?;
    let directory = Directory::acquire(parent)?;
    let bytes = body(receive(&address, stop)?)?;
    cancelled(stop)?;
    directory.check()?;
    destination(&target, format)?;
    let stage = Stage::new(parent, format)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&stage.file).map_err(|_| INCOMPLETE)?;
    for block in bytes.chunks(64 * 1024) {
        cancelled(stop)?;
        file.write_all(block).map_err(|_| INCOMPLETE)?;
    }
    file.sync_all().map_err(|_| INCOMPLETE)?;
    drop(file);
    stage.check()?;
    format.validate(&stage.file, &bytes, stop)?;
    let readback = verify::read_stable_limited(
        &probe(stage.file.clone(), "recognition-link-source"),
        bytes.len() as u64,
    )?;
    if readback != bytes {
        return Err(INCOMPLETE.into());
    }
    let receipt = Receipt {
        format,
        bytes: bytes.len(),
        digest: sha256(&bytes),
    };
    directory.check()?;
    stage.check()?;
    cancelled(stop)?;
    // The commit point is a same-volume atomic, no-replacement move.
    publication::move_new(&stage.file, &target)?;
    publication::sync_dir(parent)?;
    directory.check()?;
    Ok(receipt)
}

fn authorize(mut input: impl Read) -> Result<()> {
    let mut start = [0u8];
    if input.read_exact(&mut start).is_err() || start != *b"S" {
        return Err(CANCEL.into());
    }
    Ok(())
}

fn watch_cancel(mut input: impl Read, stop: &AtomicBool) {
    let mut byte = [0u8];
    loop {
        match input.read(&mut byte) {
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            _ => break,
        }
    }
    stop.store(true, Ordering::Release);
}

fn run(args: &[OsString], inspect: bool, cooperative: bool) -> Result<()> {
    let expected = if inspect { 2 } else { 3 };
    if args.len() != expected {
        return Err("Неверное число аргументов получения аудио.".into());
    }
    let raw = args[1].to_str().ok_or(BAD)?;
    if inspect {
        match parse(raw)? {
            Link::Direct { format, .. } => {
                println!(
                    "status=direct-audio\nformat={}\nmax-bytes={LIMIT}\nwrites=none",
                    format.extension()
                );
            }
            Link::Youtube(id) => {
                println!("status=youtube-unavailable\nvideo.id={id}\nwrites=none");
            }
        }
        return Ok(());
    }
    let stop = Arc::new(AtomicBool::new(false));
    if cooperative {
        authorize(std::io::stdin())?;
        let observed = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("recognition-link-cancel".into())
            .spawn(move || watch_cancel(std::io::stdin(), &observed))
            .map_err(|_| CANCEL)?;
    }
    let receipt = download(raw, Path::new(&args[2]), &stop, fetch)?;
    print_receipt(&receipt);
    Ok(())
}

fn print_receipt(receipt: &Receipt) {
    // Never print a URL, query token, local filename or audio contents.
    println!(
        "status=downloaded\nformat={}\nbytes={}\nsha256={}\nreadback=verified\nactivation=none",
        receipt.format.extension(),
        receipt.bytes,
        hex(&receipt.digest)
    );
}

fn outside_queue(root: &Path, target: &Path) -> Result<()> {
    let root = super::comparable(super::directory_identity(root)?);
    let target = checked_path(target)?;
    let parent = target.parent().ok_or(OUTPUT)?;
    let target = super::comparable(
        super::directory_identity(parent)?.join(target.file_name().ok_or(OUTPUT)?),
    );
    if target.starts_with(&root) {
        return Err("Сохраните исходник вне служебной папки очереди.".into());
    }
    Ok(())
}

fn run_private(args: &[OsString]) -> Result<()> {
    if args.len() != 3 {
        return Err("Неверное число аргументов получения аудио.".into());
    }
    let root = checked_path(Path::new(&args[1]))?;
    let guard = Directory::acquire(&root)?;
    let target = Path::new(&args[2]);
    outside_queue(&root, target)?;
    let raw = link_input::read_packet(std::io::stdin())?;
    let stop = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&stop);
    std::thread::Builder::new()
        .name("recognition-link-private-cancel".into())
        .spawn(move || watch_cancel(std::io::stdin(), &observed))
        .map_err(|_| CANCEL)?;
    guard.check()?;
    let receipt = download(&raw, target, &stop, fetch)?;
    guard.check()?;
    print_receipt(&receipt);
    Ok(())
}

pub(super) fn command(args: &[OsString]) -> Option<Result<()>> {
    match args.first()?.to_str()? {
        "--recognition-link-inspect" => Some(run(args, true, false)),
        "--recognition-link-download-stdin" => Some(run_private(args)),
        "--recognition-link-download" => Some(run(args, false, false)),
        "--recognition-link-download-cancellable" => Some(run(args, false, true)),
        _ => None,
    }
}

#[cfg(test)]
#[path = "recognition_link/tests.rs"]
mod tests;
