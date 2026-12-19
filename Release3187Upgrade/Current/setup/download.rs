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

fn work(source: &str, directory: &str, handle: Option<&str>) -> io::Result<()> {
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
                report(&format!("PROGRESS {percent}"))?;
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
    let result = work(source, directory, handle);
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
    error: Option<String>,
    retryable: bool,
}
impl Frames {
    fn consume(&mut self, bytes: &[u8], events: &Sender<store::Event>) -> io::Result<()> {
        self.bytes += bytes.len();
        if self.bytes > 16_384 {
            return Err(bad("Превышен предел вывода получателя."));
        }
        self.pending.extend_from_slice(bytes);
        while let Some(end) = self.pending.iter().position(|&b| b == b'\n') {
            let raw: Vec<_> = self.pending.drain(..=end).collect();
            if raw.len() > 2048 || self.ready.is_some() || self.error.is_some() {
                return Err(bad("Недопустимый кадр получателя."));
            }
            let line =
                std::str::from_utf8(&raw).map_err(|_| bad("Неверная кодировка получателя."))?;
            let fields: Vec<_> = line.strip_suffix('\n').unwrap_or("").split(' ').collect();
            let text = match fields.as_slice() {
                ["PNDOWNLOAD1", "KEY" | "MANIFEST" | "SIGNATURE"] => "Шаг 1 из 3 — получаю ключ и подписанное описание. ZIP будет запрошен только после проверки подписи.".into(),
                ["PNDOWNLOAD1", "ARCHIVE"] => "Шаг 1 из 3 — подпись проверена; получаю исходный Portable ZIP…".into(),
                ["PNDOWNLOAD1", "PROGRESS", value] => {
                    let percent = value.parse::<u32>().map_err(|_| bad("Неверный прогресс."))?;
                    if percent > 100 || percent.to_string() != *value { return Err(bad("Неверный прогресс.")); }
                    format!("Шаг 1 из 3 — получение Portable ZIP: {percent} %. Можно остановить действие; установка ещё не изменяется.")
                }
                ["PNDOWNLOAD1", "VERIFY"] => "Шаг 1 из 3 — весь файл получен; проверяю его точный размер и SHA-256…".into(),
                ["PNDOWNLOAD1", "READY", hash, length] => {
                    let length = length.parse::<u64>().map_err(|_| bad("Неверный размер получателя."))?;
                    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) || !(1..=MAX_PACKAGE).contains(&length) {
                        return Err(bad("Неверная идентичность получателя."));
                    }
                    self.ready = Some(((*hash).into(), length));
                    "Шаг 1 из 3 — повторно проверяю подпись, состав файлов и актуальное состояние установки…".into()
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

pub fn plan(
    root: &Path,
    profile: &Path,
    source: &str,
    previous: Option<Partial>,
    events: &Sender<store::Event>,
    cancel: &AtomicBool,
) -> io::Result<Outcome> {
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
            frames.consume(&child.supervisor_output()?, events)?;
            if let Some(status) = child.try_wait()? {
                loop {
                    let bytes = child.supervisor_output()?;
                    if bytes.is_empty() {
                        break;
                    }
                    frames.consume(&bytes, events)?;
                }
                if !status.success() || !frames.pending.is_empty() || frames.ready.is_none() {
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
                return Ok(Outcome::Partial(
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
    let mut plan = store::plan(root, profile, &stage.path.join(FILES[3]))?;
    let actual = &plan.package.verified;
    if frames.ready.as_ref() != Some(&(actual.package.clone(), actual.length)) {
        return Err(bad("Повторная проверка не совпала с ответом получателя."));
    }
    cancelled(cancel)?;
    plan.download = Some(stage);
    Ok(Outcome::Plan(plan))
}
