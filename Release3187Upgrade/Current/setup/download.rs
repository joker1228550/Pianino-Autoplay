//! Explicit signed-package acquisition, separate from install/launch consent.
//! A private staging directory is held only for this reviewed plan. The GUI
//! owns a suspended, atomically Job-bound worker of this same executable.
use super::{
    archive::{self, bad},
    download_http::Client,
    download_policy::{self, MAX_PACKAGE},
    model, store,
};
use crate::{process, signed};
use std::{
    fs::{self, File},
    io::{self, Write},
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
        Ok(Self {
            path,
            pins,
            source: source.into(),
        })
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        // Package/file pins must be dropped before this owner (Plan declares
        // Stage last). Delete known files under pinned ancestors only. Never
        // recursively follow a directory left by another process or a crash.
        for name in FILES {
            let _ = fs::remove_file(self.path.join(name));
            let _ = fs::remove_file(self.path.join(format!("{name}.part")));
        }
        self.pins.clear();
        let _ = fs::remove_dir(&self.path);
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

fn work(source: &str, directory: &str) -> io::Result<()> {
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
    if fs::read_dir(&stage)?.next().is_some() {
        return Err(bad("Временный каталог не пуст."));
    }
    let client = Client::open(&url)?;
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
        store::publish(&part, &stage.join(name))?;
    }
    let key = archive::read(&stage.join(FILES[0]), 384)?;
    let manifest = archive::read(&stage.join(FILES[1]), 1024)?;
    let signature = archive::read(&stage.join(FILES[2]), 384)?;
    let verified = signed::envelope(crate::native::ANCHOR, &key, &manifest, &signature, 0)
        .ok_or_else(|| bad("Подпись или встроенный якорь не совпали. ZIP не запрашивался."))?;
    // No archive request occurs until the envelope has authenticated its
    // exact length/hash with the compile-time anchor. No extraction here.
    report("ARCHIVE")?;
    let part = stage.join("portable.zip.part");
    let mut file = File::create_new(&part)?;
    let mut previous = None;
    client.get(
        &url,
        "",
        MAX_PACKAGE,
        Some(verified.length),
        &mut file,
        |bytes, total| {
            let percent = bytes * 100 / total;
            if previous != Some(percent) {
                report(&format!("PROGRESS {percent}"))?;
                previous = Some(percent);
            }
            Ok(())
        },
    )?;
    drop(file);
    report("VERIFY")?;
    let raw = archive::read(&part, verified.length)?;
    if raw.len() as u64 != verified.length
        || signed::hex(&raw).as_deref() != Some(&verified.package)
    {
        return Err(bad("Полученный ZIP не совпал с подписанным SHA-256."));
    }
    store::publish(&part, &stage.join(FILES[3]))?;
    report(&format!("READY {} {}", verified.package, verified.length))
}

pub fn worker(source: &str, directory: &str) -> io::Result<()> {
    let result = work(source, directory);
    if let Err(error) = &result {
        let text: String = error.to_string().chars().take(180).collect();
        let encoded: String = text.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
        let _ = report(&format!("ERROR {encoded}"));
    }
    result
}

#[derive(Default)]
struct Frames {
    pending: Vec<u8>,
    bytes: usize,
    ready: Option<(String, u64)>,
    error: Option<String>,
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
                ["PNDOWNLOAD1", "ERROR", hex] => {
                    if hex.len() > 1536 || hex.len() % 2 != 0 { return Err(bad("Недопустимая ошибка получателя.")); }
                    let bytes: Result<Vec<_>, _> = hex.as_bytes().chunks_exact(2).map(|p| {
                        u8::from_str_radix(std::str::from_utf8(p).unwrap_or(""), 16)
                    }).collect();
                    let text = String::from_utf8(bytes.map_err(|_| bad("Неверная ошибка получателя."))?).map_err(|_| bad("Неверная ошибка получателя."))?;
                    if text.chars().any(char::is_control) { return Err(bad("Недопустимый текст ошибки получателя.")); }
                    self.error = Some(text);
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
    events: &Sender<store::Event>,
    cancel: &AtomicBool,
) -> io::Result<store::Plan> {
    if crate::native::ANCHOR.is_empty() {
        return Err(bad(model::UNCONFIGURED));
    }
    download_policy::parse(source).map_err(bad)?;
    cancelled(cancel)?;
    let stage = Stage::new(source)?;
    let args = [
        "--download".into(),
        source.into(),
        archive::text(&stage.path)?,
    ];
    let identity =
        signed::hex(source.as_bytes()).ok_or_else(|| bad("Не удалось закрепить источник."))?;
    let mut child = process::Process::supervisor(
        &std::env::current_exe()?,
        &stage.path,
        &args,
        &identity,
        store::nonce()?,
    )?;
    let _ = events.send(store::Event::DownloadWorker(child.pid()));
    let mut frames = Frames::default();
    let result = (|| {
        child.resume()?;
        let start = Instant::now();
        loop {
            cancelled(cancel)?;
            if start.elapsed() >= DEADLINE {
                return Err(bad(
                    "Превышено общее время получения пакета. Неполный пакет не будет использован; повторите проверку плана.",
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
    result?;
    cancelled(cancel)?;
    let mut plan = store::plan(root, profile, &stage.path.join(FILES[3]))?;
    let actual = &plan.package.verified;
    if frames.ready.as_ref() != Some(&(actual.package.clone(), actual.length)) {
        return Err(bad("Повторная проверка не совпала с ответом получателя."));
    }
    cancelled(cancel)?;
    plan.download = Some(stage);
    Ok(plan)
}
