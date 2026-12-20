//! Full's first-profile handoff. No executable or profile path comes from
//! the unsigned selector. The exact signed companion runs in an owned Job.
use super::{archive, initial_contract as contract, store};
use crate::{process::Process, signed};
use archive::bad;
use std::{
    fs::{self, File},
    io::{self, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    time::{Duration, Instant},
};

pub(super) struct Initial {
    spec: contract::Spec,
    manifest: Vec<u8>,
    archive: Vec<u8>,
    create: bool,
    _pins: Vec<File>,
}

pub(super) fn selected(path: &Path) -> bool {
    path.extension()
        .is_some_and(|value| value.eq_ignore_ascii_case("pnfull"))
}

pub(super) fn portable(selector: &Path) -> io::Result<PathBuf> {
    if selector
        .file_name()
        .is_none_or(|name| name != contract::SELECTOR)
    {
        return Err(bad("Выберите Pianino_Full.pnfull из полного комплекта."));
    }
    Ok(selector
        .parent()
        .ok_or_else(|| bad("Нет папки Full."))?
        .join(contract::PORTABLE))
}

fn music(profile: &Path) -> PathBuf {
    profile.join("PianinoStudio/NeonPreview/Music")
}

fn present(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && meta.file_attributes() & 0x400 == 0 => Ok(true),
        Ok(_) => Err(bad("Music должна быть обычной папкой без перенаправления.")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub(super) fn inspect(
    selector: &Path,
    package: &archive::Package,
    profile: &Path,
) -> io::Result<Initial> {
    let selector = archive::absolute(selector)?;
    let root = selector.parent().ok_or_else(|| bad("Нет папки Full."))?;
    let resources = root.join(contract::RESOURCES);
    let mut pins =
        signed::pin_directory(&resources).ok_or_else(|| bad("Нет обычной папки ресурсов Full."))?;
    let names: std::collections::BTreeSet<_> = fs::read_dir(&resources)?
        .map(|entry| entry.map(|v| v.file_name()))
        .collect::<io::Result<_>>()?;
    if names
        != std::collections::BTreeSet::from([contract::MANIFEST.into(), contract::ARCHIVE.into()])
    {
        return Err(bad("В Full нет точного комплекта начальной музыки."));
    }
    for (path, limit) in [
        (&selector, contract::MAX_SELECTOR),
        (
            &resources.join(contract::MANIFEST),
            contract::MAX_MANIFEST as u64,
        ),
        (
            &resources.join(contract::ARCHIVE),
            contract::MAX_ARCHIVE as u64,
        ),
    ] {
        pins.push(archive::open(path, limit)?);
    }
    let spec =
        contract::Spec::parse(&archive::read(&selector, contract::MAX_SELECTOR)?).map_err(bad)?;
    if spec.portable != package.verified.package {
        return Err(bad("Full относится к другому Portable."));
    }
    spec.matches_build(&package.members["build.json"])
        .map_err(bad)?;
    let manifest = archive::read(
        &resources.join(contract::MANIFEST),
        contract::MAX_MANIFEST as u64,
    )?;
    let archive = archive::read(
        &resources.join(contract::ARCHIVE),
        contract::MAX_ARCHIVE as u64,
    )?;
    if manifest.len() != spec.manifest_bytes
        || signed::hex(&manifest).as_ref() != Some(&spec.manifest)
        || archive.len() != spec.archive_bytes
        || signed::hex(&archive).as_ref() != Some(&spec.archive)
    {
        return Err(bad(
            "Начальная музыка не совпадает с подписанным комплектом.",
        ));
    }
    spec.matches_manifest(&manifest).map_err(bad)?;
    let target = music(profile);
    let create = !present(&target)?;
    // Pin the deepest existing profile directory, preventing replacement of
    // existing Music while consent is displayed. Missing children are checked
    // again by the companion at the atomic publication boundary.
    let mut existing = target.as_path();
    while !existing.exists() {
        existing = existing
            .parent()
            .ok_or_else(|| bad("Нет родителя профиля."))?;
    }
    pins.extend(
        signed::pin_directory(existing).ok_or_else(|| bad("Профиль содержит перенаправление."))?,
    );
    Ok(Initial {
        spec,
        manifest,
        archive,
        create,
        _pins: pins,
    })
}

impl Initial {
    pub(super) fn describe(&self) -> String {
        if self.create {
            let retained = self.spec.personal.as_ref().map_or_else(String::new, |personal| {
                format!(" Сохранённая корзина: {} записей; метаданные: {} файлов. Восстановление корзины выполняется отдельно по вашей команде.",
                    personal.trash, personal.metadata_files)
            });
            format!(
                "\r\nНачальная музыка Full · партий: {}. После вашего подтверждения будет создана новая библиотека Music; существующие настройки сохранятся.{} Музыка не запускается автоматически.\r\n",
                self.spec.tracks, retained
            )
        } else {
            "\r\nВ выбранном профиле уже есть Music. Она сохранится без добавления начального комплекта и без замены файлов.\r\n".into()
        }
    }

    pub(super) fn apply(
        &self,
        root: &Path,
        profile: &Path,
        package: &archive::Package,
        events: &Sender<store::Event>,
        cancel: &AtomicBool,
    ) -> io::Result<()> {
        let target = music(profile);
        if present(&target)? == self.create {
            return Err(bad(
                "Библиотека изменилась после просмотра. Проверьте план ещё раз.",
            ));
        }
        if !self.create {
            let _ = events.send(store::Event::Text(
                "Существующая библиотека Music сохранена без изменений.".into(),
            ));
            return Ok(());
        }
        if cancel.load(Ordering::Acquire) {
            return Err(bad("Создание начальной музыки отменено."));
        }
        let work = root.join("work");
        let retained = root
            .join("packages")
            .join(&package.verified.package)
            .join("initial-music");
        let mut pins = store::mkdir(&retained)?;
        store::put(&retained.join(contract::MANIFEST), &self.manifest, &work)?;
        store::put(&retained.join(contract::ARCHIVE), &self.archive, &work)?;
        for path in [
            profile.join("PianinoStudio"),
            profile.join("PianinoStudio/NeonPreview"),
        ] {
            pins.extend(store::mkdir(&path)?);
        }
        let (verified, release_pins) = archive::pinned(root, &package.verified.package)?;
        if verified != package.verified {
            return Err(bad("Изменилась версия для первого импорта."));
        }
        pins.extend(release_pins);
        let executable = root
            .join("releases")
            .join(&package.verified.package)
            .join("pianino-profile.exe");
        let args = [
            "--install-initial-library".into(),
            archive::text(&retained)?,
            archive::text(&target)?,
            self.spec.manifest.clone(),
        ];
        let mut child = Process::companion(
            &executable,
            profile,
            &args,
            &package.verified.package,
            store::nonce()?,
        )?;
        let mut log = None;
        for index in 0..4096 {
            match File::create_new(
                root.join("logs")
                    .join(format!("{index:08}-initial-music.log")),
            ) {
                Ok(file) => {
                    log = Some(file);
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error),
            }
        }
        let mut log = log.ok_or_else(|| bad("Достигнут предел журнала начальной музыки."))?;
        writeln!(log, "PNINITIAL-COMMAND1 {}", child.pid())?;
        log.flush()?;
        let _ = events.send(store::Event::Text(format!(
            "Создаю начальную библиотеку Full: {} партий…",
            self.spec.tracks
        )));
        child.resume()?;
        let until = Instant::now() + Duration::from_secs(120);
        let mut output = Vec::new();
        let status = loop {
            if cancel.load(Ordering::Acquire) || Instant::now() >= until {
                return Err(bad(
                    "Создание начальной библиотеки остановлено. Готовая библиотека не заменяется; повтор требует нового плана.",
                ));
            }
            let chunk = child.supervisor_output()?;
            if output.len() + chunk.len() > 4096 {
                return Err(bad("Превышен вывод подготовки библиотеки."));
            }
            log.write_all(&chunk)?;
            output.extend(chunk);
            if let Some(status) = child.try_wait()? {
                loop {
                    let chunk = child.supervisor_output()?;
                    if chunk.is_empty() {
                        break;
                    }
                    if output.len() + chunk.len() > 4096 {
                        return Err(bad("Превышен вывод подготовки библиотеки."));
                    }
                    log.write_all(&chunk)?;
                    output.extend(chunk);
                }
                break status;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        writeln!(log, "PNINITIAL-EXIT1 {}", status.code().unwrap_or(-1))?;
        log.sync_all()?;
        if !status.success()
            || !child.exited_job_inactive()?
            || output != self.spec.report()
            || !present(&target)?
        {
            return Err(bad(
                "Начальная музыка не прошла проверку. Studio не запущена; проверьте журнал и повторно откройте план.",
            ));
        }
        let _ = events.send(store::Event::Text(format!(
            "Начальная библиотека создана: {} партий. Запускаю Studio для проверки готовности…",
            self.spec.tracks
        )));
        Ok(())
    }
}
