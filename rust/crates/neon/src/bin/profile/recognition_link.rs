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
#[path = "recognition_link/model_channel.rs"]
mod model_channel;
#[cfg(windows)]
#[path = "../../network/tls.rs"]
mod tls;

use super::{destination::Directory, hex, probe, publication};
use crate::{State, checked_path, state, verify};
use address::Address;
use link_input::{BAD, Format, Link, VIDEO, parse};
#[cfg(test)]
use pianino_midi::project_file::sha256;
use pianino_midi::project_file::{Sha256, sha256_reader};
use pianino_neon::{
    recognition_selection::{SOURCE_LIMIT, SourceGeometry},
    recognition_source,
};
#[cfg(windows)]
use std::time::{Duration, Instant};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

const LIMIT: usize = SOURCE_LIMIT;
const CANCEL: &str = "Получение исходника отменено до публикации.";
const OUTPUT: &str = "Выберите новый локальный файл с расширением исходной записи.";
const INCOMPLETE: &str = "Не удалось подтвердить полную запись исходника.";
type Result<T> = std::result::Result<T, String>;

impl Format {
    fn validate(
        self,
        path: &Path,
        bytes: usize,
        digest: [u8; 32],
        stop: &AtomicBool,
    ) -> Result<SourceGeometry> {
        cancelled(stop)?;
        let geometry = match self {
            Self::Wav => {
                let (layout, observed) = verify::with_stable_file(
                    &probe(path.to_owned(), "recognition-link-source"),
                    bytes as u64,
                    |file, size| {
                        if size != bytes as u64 {
                            return Err(INCOMPLETE);
                        }
                        let mut input = file;
                        let layout = pianino_recognition::audio::validate_native_source(
                            &mut input, size, stop,
                        )
                        .map_err(|_| "WAV не прошёл полную проверку структуры или отсчётов.")?;
                        input.seek(SeekFrom::Start(0)).map_err(|_| INCOMPLETE)?;
                        Ok((layout, sha256_reader(input, stop).map_err(|_| INCOMPLETE)?))
                    },
                )?;
                if observed != digest {
                    return Err(INCOMPLETE.into());
                }
                SourceGeometry::new(layout.rate, layout.channels, layout.frames)?
            }
            Self::Compressed(codec) => {
                let verified = recognition_source::verify_encoded_source(path, stop)?;
                if verified.bytes != bytes as u64
                    || verified.digest != digest
                    || verified.codec != codec
                {
                    return Err(INCOMPLETE.into());
                }
                SourceGeometry::new(verified.rate, verified.channels, verified.frames)?
            }
        };
        cancelled(stop)?;
        Ok(geometry)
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

fn fetch(
    address: &Address,
    stop: &AtomicBool,
    sink: http::Sink<'_>,
) -> Result<(http::Reply, usize)> {
    #[cfg(windows)]
    {
        checked_transport::get_into(
            address,
            Instant::now() + Duration::from_secs(600),
            stop,
            "audio/wav, audio/mpeg, audio/flac, audio/ogg, audio/mp4, video/mp4, application/ogg, application/octet-stream",
            LIMIT,
            "PianinoStudio/3.18.7 (explicit audio import)",
            sink,
        )
    }
    #[cfg(not(windows))]
    {
        let _ = (address, stop, sink);
        Err("Нативное сетевое получение исходника доступно только в Windows.".into())
    }
}

fn check_body(status: u16, bytes: usize) -> Result<()> {
    match status {
        200 if bytes != 0 && bytes <= LIMIT => Ok(()),
        200 => Err("Пустой исходник или размер больше 512 МиБ.".into()),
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
    fn new(parent: &Path, filename: &str) -> Result<Self> {
        for _ in 0..16 {
            let path = parent.join(format!(
                ".pianino-link-{}-{}",
                std::process::id(),
                TICKET.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => {
                    let directory = Directory::acquire(&path)?;
                    let file = path.join(filename);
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
    geometry: SourceGeometry,
}

/// Enforce the bound and cancellation even if the network adapter is
/// replaced. Hash only bytes successfully written to the private file.
struct StagedWriter<'a> {
    file: File,
    hash: Sha256,
    bytes: usize,
    limit: usize,
    stop: &'a AtomicBool,
}

impl Write for StagedWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.stop.load(Ordering::Acquire) || bytes.len() > self.limit - self.bytes {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        self.file.write_all(bytes)?;
        self.hash.update(bytes)?;
        self.bytes += bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

fn receive_label(bytes: usize, total: Option<usize>) -> String {
    let total = total.map_or_else(|| "unknown".into(), |n| n.to_string());
    format!("link-progress=receive;bytes={bytes};total={total}")
}

fn download_stream(
    raw: &str,
    target: &Path,
    stop: &AtomicBool,
    receive: impl FnOnce(&Address, &AtomicBool, http::Sink<'_>) -> Result<(http::Reply, usize)>,
    mut report: impl FnMut(&str),
) -> Result<Receipt> {
    cancelled(stop)?;
    let Link::Direct { address, format } = parse(raw)? else {
        return Err(VIDEO.into());
    };
    let target = destination(target, format)?;
    let parent = target.parent().ok_or(OUTPUT)?;
    let directory = Directory::acquire(parent)?;
    let stage = Stage::new(parent, &format!("source.{}", format.extension()))?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut output = StagedWriter {
        file: options.open(&stage.file).map_err(|_| INCOMPLETE)?,
        hash: Sha256::new(),
        bytes: 0,
        limit: LIMIT,
        stop,
    };
    let mut last = None;
    let mut known = None;
    let transfer = receive(
        &address,
        stop,
        http::Sink {
            output: &mut output,
            progress: &mut |bytes, total| {
                known = total;
                if last.is_none_or(|old: usize| bytes.saturating_sub(old) >= 256 * 1024)
                    || total == Some(bytes) && last != Some(bytes)
                {
                    report(&receive_label(bytes, total));
                    last = Some(bytes);
                }
            },
        },
    );
    // Map cancellation to the old explicit cancellation outcome, not a
    // transport or disk error. Dropping the private stage is automatic.
    cancelled(stop)?;
    let (reply, count) = transfer?;
    check_body(reply.status, count)?;
    if count != output.bytes || !reply.body.is_empty() || known.is_some_and(|n| n != count) {
        return Err(INCOMPLETE.into());
    }
    if last != Some(count) {
        report(&receive_label(count, known));
    }
    output.file.sync_all().map_err(|_| INCOMPLETE)?;
    let digest = output.hash.finish();
    drop(output.file);
    directory.check()?;
    stage.check()?;
    destination(&target, format)?;
    cancelled(stop)?;
    report(&format!("link-progress=validate;bytes={count}"));
    let validated = format.validate(&stage.file, count, digest, stop);
    cancelled(stop)?;
    let geometry = validated?;
    // Independent, stable-descriptor, bounded-memory readback of the full
    // staged file. It must match the hash of the received network stream.
    let observed = verify::with_stable_file(
        &probe(stage.file.clone(), "recognition-link-source"),
        count as u64,
        |file, size| {
            if size != count as u64 {
                return Err(INCOMPLETE);
            }
            sha256_reader(file, stop).map_err(|_| INCOMPLETE)
        },
    );
    cancelled(stop)?;
    if observed? != digest {
        return Err(INCOMPLETE.into());
    }
    directory.check()?;
    stage.check()?;
    cancelled(stop)?;
    report(&format!("link-progress=publish;bytes={count}"));
    // Same-volume atomic no-replacement commit point. No progress event
    // represents successful publication; only the canonical receipt does.
    publication::move_new(&stage.file, &target)?;
    publication::sync_dir(parent)?;
    directory.check()?;
    Ok(Receipt {
        format,
        bytes: count,
        digest,
        geometry,
    })
}

#[cfg(test)]
fn body(reply: http::Reply) -> Result<Vec<u8>> {
    check_body(reply.status, reply.body.len())?;
    Ok(reply.body)
}

#[cfg(test)]
fn download(
    raw: &str,
    target: &Path,
    stop: &AtomicBool,
    receive: impl FnOnce(&Address, &AtomicBool) -> Result<http::Reply>,
) -> Result<Receipt> {
    download_stream(
        raw,
        target,
        stop,
        |address, stop, sink| {
            let bytes = body(receive(address, stop)?)?;
            (sink.progress)(0, Some(bytes.len()));
            sink.output.write_all(&bytes).map_err(|_| INCOMPLETE)?;
            (sink.progress)(bytes.len(), Some(bytes.len()));
            Ok((http::response(200, Vec::new()), bytes.len()))
        },
        |_| {},
    )
}

fn emit_progress(line: &str) {
    eprintln!("{line}");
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
    let receipt = download_stream(raw, Path::new(&args[2]), &stop, fetch, emit_progress)?;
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

fn run_private(args: &[OsString], info: bool) -> Result<()> {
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
    let receipt = download_stream(&raw, target, &stop, fetch, emit_progress)?;
    guard.check()?;
    print_receipt(&receipt);
    if info {
        print!("{}", source_info(&receipt));
    }
    Ok(())
}

fn source_info(receipt: &Receipt) -> String {
    format!(
        "PIANINO-DOWNLOADED-SOURCE-INFO-1\nsource.bytes={}\nsource.sha256={}\nsource.rate={}\nsource.channels={}\nsource.frames={}\nactivation=none\n",
        receipt.bytes,
        hex(&receipt.digest),
        receipt.geometry.rate,
        receipt.geometry.channels,
        receipt.geometry.frames
    )
}

pub(super) fn command(args: &[OsString]) -> Option<Result<()>> {
    match args.first()?.to_str()? {
        "--recognition-link-inspect" => Some(run(args, true, false)),
        "--recognition-link-download-stdin" => Some(run_private(args, false)),
        "--recognition-link-download-stdin-info" => Some(run_private(args, true)),
        "--recognition-link-download" => Some(run(args, false, false)),
        "--recognition-link-download-cancellable" => Some(run(args, false, true)),
        "--models-channel-check" => Some(model_channel::run_check(args)),
        "--models-channel-download-stdin" => Some(model_channel::run_download(args)),
        _ => None,
    }
}

#[cfg(test)]
#[path = "recognition_link/tests.rs"]
mod tests;
