//! Explicit signed-package acquisition, separate from install/launch consent.
//! A private staging directory is held only for this reviewed plan. The GUI
//! owns a suspended, atomically Job-bound worker of this same executable.
use super::{
    archive::{self, bad},
    download_file::PartialFile,
    download_http::{self, Client},
    download_policy::{self, MAX_PACKAGE},
    model, store,
};
use crate::{process, signed};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    time::{Duration, Instant},
};

const FILES: [&str; 4] = [
    "portable.zip.key",
    "portable.zip.pnup4",
    "portable.zip.sig",
    "portable.zip",
];
#[cfg(current_setup_test)]
const DEADLINE: Duration = Duration::from_secs(12);
#[cfg(not(current_setup_test))]
const DEADLINE: Duration = Duration::from_secs(180);

pub struct Stage {
    path: PathBuf,
    pins: Vec<File>,
    sidecars: Vec<File>,
    partial: Option<PartialFile>,
    verified: Option<signed::Verified>,
    pub source: String,
}

impl Stage {
    fn new(source: &str) -> io::Result<Self> {
        let parent = archive::absolute(&std::env::temp_dir())?;
        let mut pins = signed::pin_directory(&parent)
            .ok_or_else(|| bad("Временный каталог содержит ссылку."))?;
        let path = parent.join(format!("pianino-download-{:032x}", store::nonce()?));
        fs::create_dir(&path)?;
        let own = signed::pin_directory(&path)
            .ok_or_else(|| bad("Не удалось закрепить временный каталог."));
        match own {
            Ok(own) => pins.extend(own),
            Err(error) => {
                let _ = fs::remove_dir(&path);
                return Err(error);
            }
        }
        let mut stage = Self {
            path,
            pins,
            sidecars: Vec::new(),
            partial: None,
            verified: None,
            source: source.into(),
        };
        stage.partial = Some(PartialFile::create(&stage.path.join("portable.zip.part"))?);
        Ok(stage)
    }

    fn authenticate(&mut self) -> io::Result<signed::Verified> {
        if let Some(verified) = &self.verified {
            return Ok(verified.clone());
        }
        let mut bytes = Vec::new();
        let mut pins = Vec::new();
        for (name, limit) in FILES[..3].iter().zip([384, 1024, 384]) {
            let mut file = File::options()
                .read(true)
                .share_mode(1)
                .custom_flags(0x0020_0000)
                .open(self.path.join(name))?;
            let meta = file.metadata()?;
            if !meta.is_file()
                || meta.file_attributes() & 0x400 != 0
                || !(1..=limit).contains(&meta.len())
            {
                return Err(bad("Сохранённое подписанное описание повреждено."));
            }
            let mut raw = Vec::new();
            (&mut file).take(limit + 1).read_to_end(&mut raw)?;
            if raw.len() as u64 != meta.len() {
                return Err(bad("Изменилось подписанное описание."));
            }
            bytes.push(raw);
            pins.push(file);
        }
        let verified = signed::envelope(crate::native::ANCHOR, &bytes[0], &bytes[1], &bytes[2], 0)
            .ok_or_else(|| bad("Подпись сохранённого описания не совпала."))?;
        self.sidecars = pins;
        self.verified = Some(verified.clone());
        Ok(verified)
    }

    fn clear_attempt(&self) -> io::Result<()> {
        for name in &FILES[..3] {
            match fs::remove_file(self.path.join(format!("{name}.part"))) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn finish(&mut self) -> io::Result<()> {
        let verified = self.authenticate()?;
        let raw = self
            .partial
            .as_mut()
            .ok_or_else(|| bad("Нет удерживаемого ZIP."))?
            .read(verified.length)?;
        if signed::hex(&raw).as_deref() != Some(&verified.package) {
            return Err(bad("Итоговый ZIP не совпал с подписанным SHA-256."));
        }
        // Publish a fresh output from the retained object. Never rename/reopen
        // its exclusive path or truncate an object discovered on disk.
        let mut output = File::create_new(self.path.join("portable.zip"))?;
        output.write_all(&raw)?;
        output.sync_all()?;
        drop(output);
        self.partial.take();
        fs::remove_file(self.path.join("portable.zip.part"))?;
        Ok(())
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        // Package/file pins must be dropped before this owner (Plan declares
        // Stage last). Delete known files under pinned ancestors only. Never
        // recursively follow a directory left by another process or a crash.
        // Release our own deny-share handles before deleting their names.
        self.partial.take();
        self.sidecars.clear();
        for name in FILES {
            let _ = fs::remove_file(self.path.join(name));
            let _ = fs::remove_file(self.path.join(format!("{name}.part")));
        }
        self.pins.clear();
        let _ = fs::remove_dir(&self.path);
    }
}

pub struct Partial {
    stage: Stage,
    root: PathBuf,
    profile: PathBuf,
    bytes: u64,
    total: u64,
}
impl Partial {
    #[cfg(current_setup_test)]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    pub fn describe(&self, reason: &str) -> String {
        format!(
            "План не разрешён\r\n\r\nПолучение прервано: {reason}\r\n\r\nСохранено {} из {} байт в этом мастере. Нажмите «Продолжить», чтобы заново проверить подпись и получить остаток. Установка не изменялась.\r\n\r\nИзменение полей или закрытие мастера удалит его частичный файл. «Остановить» отменяет получение и очищает его.",
            self.bytes, self.total
        )
    }
}

pub enum Outcome {
    Plan(store::Plan),
    Partial(Partial, String),
}

/// Authenticated original bytes, still owned by this acquisition. This does
/// not require the installation lease or authorize an installation Plan.
pub struct Acquired {
    pub package: Arc<archive::Package>,
    // Package pins must release before Stage removes its temporary files.
    stage: Stage,
}

enum Acquisition {
    Complete(Acquired),
    Partial(Partial, String),
}

/// Only the latest actual byte count is retained. The channel owner controls
/// its own bounded UI/trace cadence without slowing the download worker.
#[derive(Default)]
pub struct Progress {
    value: Mutex<Option<(u64, u64)>>,
}

impl Progress {
    fn record(&self, received: u64, total: u64) -> io::Result<()> {
        *self
            .value
            .lock()
            .map_err(|_| bad("Недоступен прогресс получения."))? = Some((received, total));
        Ok(())
    }

    pub fn snapshot(&self) -> io::Result<Option<(u64, u64)>> {
        Ok(*self
            .value
            .lock()
            .map_err(|_| bad("Недоступен прогресс получения."))?)
    }
}

fn cancelled(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(bad(
            "Получение отменено. Неполный пакет не будет использован; установка и профиль не изменялись.",
        ))
    } else {
        Ok(())
    }
}

fn report(text: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "PNDOWNLOAD1 {text}")?;
    out.flush()
}

fn work(
    source: &str,
    directory: &str,
    handle: Option<&str>,
    metadata_only: bool,
) -> io::Result<()> {
    // The helper is a separate entrypoint. A caller cannot bypass the GUI
    // guard by invoking --supervise --download in an ordinary shipped kit.
    if crate::native::ANCHOR.is_empty() {
        return Err(bad(model::UNCONFIGURED));
    }
    let url = download_policy::parse(source).map_err(bad)?;
    let stage = archive::absolute(Path::new(directory))?;
    let parent = archive::absolute(&std::env::temp_dir())?;
    let name = stage.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let nonce = name.strip_prefix("pianino-download-").unwrap_or("");
    if stage.parent() != Some(parent.as_path())
        || nonce.len() != 32
        || !nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || stage != Path::new(directory)
    {
        return Err(bad(
            "Получение разрешено только в собственный временный каталог.",
        ));
    }
    let _pins =
        signed::pin_directory(&stage).ok_or_else(|| bad("Временный каталог содержит ссылку."))?;
    let handle =
        handle.ok_or_else(|| bad("Получатель требует удерживаемый файл своего мастера."))?;
    let mut output = PartialFile::inherited(handle, &stage.join("portable.zip.part"))?;
    let offset = output.length()?;
    if metadata_only && offset != 0 {
        return Err(bad("Проверка описания требует нового пустого получателя."));
    }
    let previous = if offset > 0 {
        Some(
            FILES[..3]
                .iter()
                .zip([384, 1024, 384])
                .map(|(name, limit)| archive::read(&stage.join(name), limit))
                .collect::<io::Result<Vec<_>>>()?,
        )
    } else {
        None
    };
    let expected: Vec<&str> = if previous.is_some() {
        vec!["portable.zip.part", FILES[0], FILES[1], FILES[2]]
    } else {
        vec!["portable.zip.part"]
    };
    let mut actual = Vec::new();
    for entry in fs::read_dir(&stage)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| bad("Неизвестный файл получения."))?;
        if !expected.contains(&name.as_str()) {
            return Err(bad("Посторонний файл во временном каталоге."));
        }
        actual.push(name);
    }
    if actual.len() != expected.len() {
        return Err(bad("Неполный собственный каталог получения."));
    }
    let client = Client::open(&url)?;
    let mut fresh = Vec::new();
    for (phase, suffix, maximum, exact, name) in [
        ("KEY", ".key", 384, Some(384), FILES[0]),
        ("MANIFEST", ".pnup4", 1024, None, FILES[1]),
        ("SIGNATURE", ".sig", 384, Some(384), FILES[2]),
    ] {
        report(phase)?;
        let part = stage.join(format!("{name}.part"));
        let mut file = File::create_new(&part)?;
        client.get(&url, suffix, maximum, exact, &mut file, |_, _| Ok(()))?;
        drop(file);
        fresh.push(archive::read(&part, maximum)?);
        if previous.is_none() {
            store::publish(&part, &stage.join(name))?;
        }
    }
    let verified = signed::envelope(crate::native::ANCHOR, &fresh[0], &fresh[1], &fresh[2], 0)
        .ok_or_else(|| bad("Подпись или встроенный якорь не совпали. ZIP не запрашивался."))?;
    if let Some(previous) = previous {
        if previous != fresh {
            return Err(bad(
                "Подписанное описание изменилось. Продолжение запрещено; ZIP не запрашивался.",
            ));
        }
        for name in &FILES[..3] {
            fs::remove_file(stage.join(format!("{name}.part")))?;
        }
    }
    if metadata_only {
        // An authenticated notification must never make an archive request.
        return report(&format!("OFFER {} {}", verified.package, verified.length));
    }
    if output.length()? != offset || offset >= verified.length {
        return Err(bad(
            "Размер удерживаемого префикса не подходит подписанному ZIP.",
        ));
    }
    // No archive request occurs until the envelope has authenticated its
    // exact length/hash with the compile-time anchor. No extraction here.
    report("ARCHIVE")?;
    let mut previous = None;
    client.archive(
        &url,
        verified.length,
        offset,
        output.writer()?,
        |bytes, total| {
            let percent = bytes * 100 / total;
            if previous != Some(percent) {
                report(&format!("PROGRESS {bytes} {total}"))?;
                previous = Some(percent);
            }
            Ok(())
        },
    )?;
    report("VERIFY")?;
    let raw = output.read(verified.length)?;
    if raw.len() as u64 != verified.length
        || signed::hex(&raw).as_deref() != Some(&verified.package)
    {
        return Err(bad("Полученный ZIP не совпал с подписанным SHA-256."));
    }
    report(&format!("READY {} {}", verified.package, verified.length))
}

pub fn worker(source: &str, directory: &str, handle: Option<&str>) -> io::Result<()> {
    run_worker(source, directory, handle, false)
}

pub fn metadata_worker(source: &str, directory: &str, handle: Option<&str>) -> io::Result<()> {
    run_worker(source, directory, handle, true)
}

fn run_worker(
    source: &str,
    directory: &str,
    handle: Option<&str>,
    metadata_only: bool,
) -> io::Result<()> {
    let result = work(source, directory, handle, metadata_only);
    if let Err(error) = &result {
        let text: String = error.to_string().chars().take(180).collect();
        let encoded: String = text.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
        let kind = if download_http::retryable(error) {
            "RETRY"
        } else {
            "ERROR"
        };
        let _ = report(&format!("{kind} {encoded}"));
    }
    result
}

#[derive(Default)]
struct Frames {
    pending: Vec<u8>,
    bytes: usize,
    ready: Option<(String, u64)>,
    offer: Option<(String, u64)>,
    error: Option<String>,
    retryable: bool,
    progress: Option<(u64, u64)>,
}
impl Frames {
    fn consume(
        &mut self,
        bytes: &[u8],
        events: &Sender<store::Event>,
        progress: Option<&Progress>,
    ) -> io::Result<()> {
        self.bytes += bytes.len();
        if self.bytes > 16_384 {
            return Err(bad("Превышен предел вывода получателя."));
        }
        self.pending.extend_from_slice(bytes);
        while let Some(end) = self.pending.iter().position(|&b| b == b'\n') {
            let raw: Vec<_> = self.pending.drain(..=end).collect();
            if raw.len() > 2048
                || self.ready.is_some()
                || self.offer.is_some()
                || self.error.is_some()
            {
                return Err(bad("Недопустимый кадр получателя."));
            }
            let line =
                std::str::from_utf8(&raw).map_err(|_| bad("Неверная кодировка получателя."))?;
            let fields: Vec<_> = line.strip_suffix('\n').unwrap_or("").split(' ').collect();
            let text = match fields.as_slice() {
                ["PNDOWNLOAD1", "KEY" | "MANIFEST" | "SIGNATURE"] => "Шаг 1 из 3 — получаю ключ и подписанное описание. ZIP будет запрошен только после проверки подписи.".into(),
                ["PNDOWNLOAD1", "ARCHIVE"] => "Шаг 1 из 3 — подпись проверена; получаю исходный Portable ZIP…".into(),
                ["PNDOWNLOAD1", "PROGRESS", received, total] => {
                    let count = received.parse::<u64>().map_err(|_| bad("Неверный прогресс."))?;
                    let size = total.parse::<u64>().map_err(|_| bad("Неверный прогресс."))?;
                    if count.to_string() != *received || size.to_string() != *total
                        || !(1..=MAX_PACKAGE).contains(&size) || count > size
                        || self.progress.is_some_and(|(old, previous)| count < old || size != previous)
                    { return Err(bad("Неверный прогресс.")); }
                    self.progress = Some((count, size));
                    if let Some(progress) = progress { progress.record(count, size)?; }
                    let percent = count * 100 / size;
                    format!("Шаг 1 из 3 — получение Portable ZIP: {percent} %. Можно остановить действие; установка ещё не изменяется.")
                }
                ["PNDOWNLOAD1", "VERIFY"] => "Шаг 1 из 3 — весь файл получен; проверяю его точный размер и SHA-256…".into(),
                ["PNDOWNLOAD1", kind @ ("READY" | "OFFER"), hash, length] => {
                    let length = length.parse::<u64>().map_err(|_| bad("Неверный размер получателя."))?;
                    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) || !(1..=MAX_PACKAGE).contains(&length) {
                        return Err(bad("Неверная идентичность получателя."));
                    }
                    if *kind == "OFFER" {
                        self.offer = Some(((*hash).into(), length));
                        "Подписанное описание проверено. ZIP не загружался.".into()
                    } else {
                        self.ready = Some(((*hash).into(), length));
                        "Шаг 1 из 3 — повторно проверяю подпись, состав файлов и актуальное состояние установки…".into()
                    }
                }
                ["PNDOWNLOAD1", kind @ ("ERROR" | "RETRY"), hex] => {
                    if hex.len() > 1536 || hex.len() % 2 != 0 { return Err(bad("Недопустимая ошибка получателя.")); }
                    let bytes: Result<Vec<_>, _> = hex.as_bytes().chunks_exact(2).map(|p| {
                        u8::from_str_radix(std::str::from_utf8(p).unwrap_or(""), 16)
                    }).collect();
                    let text = String::from_utf8(bytes.map_err(|_| bad("Неверная ошибка получателя."))?).map_err(|_| bad("Неверная ошибка получателя."))?;
                    if text.chars().any(char::is_control) { return Err(bad("Недопустимый текст ошибки получателя.")); }
                    self.error = Some(text);
                    self.retryable = *kind == "RETRY";
                    continue;
                }
                _ => return Err(bad("Неизвестный кадр получателя.")),
            };
            let _ = events.send(store::Event::Text(text));
        }
        if self.pending.len() > 2048 {
            return Err(bad("Незавершённый кадр получателя превышает предел."));
        }
        Ok(())
    }
}

fn acquire_inner(
    root: &Path,
    profile: &Path,
    source: &str,
    previous: Option<Partial>,
    events: &Sender<store::Event>,
    cancel: &AtomicBool,
    progress: Option<&Progress>,
) -> io::Result<Acquisition> {
    if crate::native::ANCHOR.is_empty() {
        return Err(bad(model::UNCONFIGURED));
    }
    download_policy::parse(source).map_err(bad)?;
    cancelled(cancel)?;
    let mut stage = if let Some(previous) = previous {
        if previous.stage.source != source || previous.root != root || previous.profile != profile {
            return Err(bad(
                "Поля изменились. Продолжение прежнего получения отменено.",
            ));
        }
        if previous
            .stage
            .partial
            .as_ref()
            .ok_or_else(|| bad("Нет удерживаемого префикса."))?
            .length()?
            != previous.bytes
        {
            return Err(bad("Размер сохранённого префикса изменился."));
        }
        previous.stage
    } else {
        Stage::new(source)?
    };
    stage.clear_attempt()?;
    let args = [
        "--download".into(),
        source.into(),
        archive::text(&stage.path)?,
    ];
    let identity =
        signed::hex(source.as_bytes()).ok_or_else(|| bad("Не удалось закрепить источник."))?;
    let mut child = process::Process::supervisor_with_file(
        &std::env::current_exe()?,
        &stage.path,
        &args,
        &identity,
        store::nonce()?,
        stage
            .partial
            .as_ref()
            .ok_or_else(|| bad("Нет собственного файла получения."))?
            .handle(),
    )?;
    let _ = events.send(store::Event::DownloadWorker(child.pid()));
    let mut frames = Frames::default();
    let mut timed_out = false;
    let result = (|| {
        child.resume()?;
        let start = Instant::now();
        loop {
            cancelled(cancel)?;
            if start.elapsed() >= DEADLINE {
                timed_out = true;
                return Err(bad(
                    "Превышено общее время получения пакета. Установка не изменялась.",
                ));
            }
            frames.consume(&child.supervisor_output()?, events, progress)?;
            if let Some(status) = child.try_wait()? {
                loop {
                    let bytes = child.supervisor_output()?;
                    if bytes.is_empty() {
                        break;
                    }
                    frames.consume(&bytes, events, progress)?;
                }
                if !status.success()
                    || !frames.pending.is_empty()
                    || frames.ready.is_none()
                    || frames.offer.is_some()
                {
                    return Err(bad(frames.error.take().unwrap_or_else(|| {
                        "Получатель завершился без проверенного пакета.".into()
                    })));
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        Ok(())
    })();
    // Drop closes only the owned Job, waits for the retained child handle, and
    // then cleanup can remove partials. Never close pending WinHTTP cross-thread.
    drop(child);
    let _ = events.send(store::Event::DownloadWorker(0));
    if let Err(error) = result {
        if !cancel.load(Ordering::Acquire) && (timed_out || frames.retryable) {
            // A retry is attached only to this living wizard's exclusive
            // object and independently authenticated, pinned sidecars.
            if let Ok(verified) = stage.authenticate()
                && let Some(file) = stage.partial.as_mut()
                && let Ok(bytes) = file.length()
                && bytes > 0
                && bytes < verified.length
                && file.prefix().unwrap_or(false)
            {
                return Ok(Acquisition::Partial(
                    Partial {
                        stage,
                        root: root.into(),
                        profile: profile.into(),
                        bytes,
                        total: verified.length,
                    },
                    error.to_string(),
                ));
            }
        }
        return Err(error);
    }
    cancelled(cancel)?;
    stage.finish()?;
    let package = Arc::new(archive::inspect(&stage.path.join(FILES[3]))?);
    let actual = &package.verified;
    if frames.ready.as_ref() != Some(&(actual.package.clone(), actual.length)) {
        return Err(bad("Повторная проверка не совпала с ответом получателя."));
    }
    cancelled(cancel)?;
    Ok(Acquisition::Complete(Acquired { package, stage }))
}

pub fn plan(
    root: &Path,
    profile: &Path,
    source: &str,
    previous: Option<Partial>,
    events: &Sender<store::Event>,
    cancel: &AtomicBool,
) -> io::Result<Outcome> {
    match acquire_inner(root, profile, source, previous, events, cancel, None)? {
        Acquisition::Complete(Acquired { package, stage }) => {
            let mut plan = store::plan_verified(root, profile, package)?;
            cancelled(cancel)?;
            plan.download = Some(stage);
            Ok(Outcome::Plan(plan))
        }
        Acquisition::Partial(partial, reason) => Ok(Outcome::Partial(partial, reason)),
    }
}

/// The live owner already holds the installation lease. Background acquisition
/// retains trusted bytes only; normal plan/lease/journal checks run after exit.
pub fn acquire(
    root: &Path,
    profile: &Path,
    source: &str,
    events: &Sender<store::Event>,
    cancel: &AtomicBool,
    progress: &Progress,
) -> io::Result<Acquired> {
    match acquire_inner(root, profile, source, None, events, cancel, Some(progress))? {
        Acquisition::Complete(acquired) => Ok(acquired),
        Acquisition::Partial(_, reason) => Err(bad(reason)),
    }
}

/// Download and independently authenticate only the three bounded sidecars.
/// Its atomically Job-bound helper follows the same transport and deadline as
/// full acquisition. No package bytes or installation files are requested.
pub fn probe(
    source: &str,
    events: &Sender<store::Event>,
    cancel: &AtomicBool,
) -> io::Result<signed::Verified> {
    if crate::native::ANCHOR.is_empty() {
        return Err(bad(model::UNCONFIGURED));
    }
    download_policy::parse(source).map_err(bad)?;
    cancelled(cancel)?;
    let mut stage = Stage::new(source)?;
    let args = [
        "--download-metadata".into(),
        source.into(),
        archive::text(&stage.path)?,
    ];
    let identity =
        signed::hex(source.as_bytes()).ok_or_else(|| bad("Не удалось закрепить источник."))?;
    let mut child = process::Process::supervisor_with_file(
        &std::env::current_exe()?,
        &stage.path,
        &args,
        &identity,
        store::nonce()?,
        stage.partial.as_ref().unwrap().handle(),
    )?;
    let _ = events.send(store::Event::DownloadWorker(child.pid()));
    let mut frames = Frames::default();
    let result = (|| {
        child.resume()?;
        let start = Instant::now();
        loop {
            cancelled(cancel)?;
            if start.elapsed() >= DEADLINE {
                return Err(bad("Превышено время проверки подписанного описания."));
            }
            frames.consume(&child.supervisor_output()?, events, None)?;
            if let Some(status) = child.try_wait()? {
                loop {
                    let bytes = child.supervisor_output()?;
                    if bytes.is_empty() {
                        break;
                    }
                    frames.consume(&bytes, events, None)?;
                }
                if !status.success()
                    || !frames.pending.is_empty()
                    || frames.offer.is_none()
                    || frames.ready.is_some()
                    || frames.progress.is_some()
                {
                    return Err(bad(frames.error.take().unwrap_or_else(|| {
                        "Проверка завершилась без доверенного описания.".into()
                    })));
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        Ok(())
    })();
    drop(child);
    let _ = events.send(store::Event::DownloadWorker(0));
    result?;
    cancelled(cancel)?;
    let verified = stage.authenticate()?;
    if frames.offer != Some((verified.package.clone(), verified.length))
        || stage.partial.as_ref().unwrap().length()? != 0
        || stage.path.join(FILES[3]).exists()
    {
        return Err(bad("Проверенное описание не совпало с ответом получателя."));
    }
    Ok(verified)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_progress_requires_actual_bounded_monotonic_byte_counts() {
        let (events, _receiver) = std::sync::mpsc::channel();
        let progress = Progress::default();
        let mut frames = Frames::default();
        frames
            .consume(
                b"PNDOWNLOAD1 PROGRESS 65536 1000000\n",
                &events,
                Some(&progress),
            )
            .unwrap();
        assert_eq!(progress.snapshot().unwrap(), Some((65536, 1_000_000)));
        frames
            .consume(
                b"PNDOWNLOAD1 PROGRESS 900000 1000000\n",
                &events,
                Some(&progress),
            )
            .unwrap();
        assert_eq!(progress.snapshot().unwrap(), Some((900_000, 1_000_000)));

        for invalid in [
            "PNDOWNLOAD1 PROGRESS 90\n".to_owned(),
            "PNDOWNLOAD1 PROGRESS 0001 1000000\n".to_owned(),
            "PNDOWNLOAD1 PROGRESS 1 0\n".to_owned(),
            "PNDOWNLOAD1 PROGRESS 1000001 1000000\n".to_owned(),
            format!("PNDOWNLOAD1 PROGRESS 1 {}\n", MAX_PACKAGE + 1),
        ] {
            assert!(
                Frames::default()
                    .consume(invalid.as_bytes(), &events, Some(&progress))
                    .is_err()
            );
            assert_eq!(progress.snapshot().unwrap(), Some((900_000, 1_000_000)));
        }
        assert!(
            frames
                .consume(
                    b"PNDOWNLOAD1 PROGRESS 899999 1000000\n",
                    &events,
                    Some(&progress)
                )
                .is_err()
        );
        assert!(
            frames
                .consume(
                    b"PNDOWNLOAD1 PROGRESS 900000 1000001\n",
                    &events,
                    Some(&progress)
                )
                .is_err()
        );
        assert_eq!(progress.snapshot().unwrap(), Some((900_000, 1_000_000)));
    }
}
