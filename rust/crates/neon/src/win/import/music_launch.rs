//! The musical copy owns its lifetime lock before any profile is opened.
use super::*;
use crate::music_transfer::session::{ENV, LOCK, NAME, Receipt};
use std::{
    fs::{self, File, OpenOptions},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};

fn inspect(companion: &Path, package: &Path, stop: &AtomicBool) -> Result<Receipt, String> {
    Receipt::parse(&super::music::invoke(
        companion,
        &[
            "--inspect-music-profile".into(),
            package.as_os_str().to_owned(),
        ],
        stop,
        false,
    )?)
}

pub(super) fn lease() -> Result<File, String> {
    let expected = std::env::var(ENV).map_err(|_| BAD)?;
    if expected.len() != 64
        || !expected
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || std::env::var_os("PIANINO_COPY").is_some()
        || std::env::var_os("PIANINO_DRAFT_PROFILE").is_some()
    {
        return Err(BAD.into());
    }
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(BAD)?);
    let working = profile_launch::guarded_directory(&path)?;
    if !working.ends_with("Working") {
        return Err(BAD.into());
    }
    let package = profile_launch::guarded_directory(working.parent().ok_or(BAD)?)?;
    let roaming = PathBuf::from(std::env::var_os("APPDATA").ok_or(BAD)?);
    if profile_launch::guarded_directory(&roaming)? != working {
        return Err(BAD.into());
    }
    let ci = std::env::args_os().any(|arg| arg == "--ci");
    for (key, value) in std::env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if !name.starts_with("PIANINO_") || name == ENV {
            continue;
        }
        if ci
            && name == "PIANINO_LIBRARY_DIR"
            && profile_launch::guarded_directory(Path::new(&value))?
                == working.join("PianinoStudio/NeonPreview/Music")
        {
            continue;
        }
        return Err(
            "Музыкальная копия получила посторонние параметры. Откройте её через мастер.".into(),
        );
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .custom_flags(0x00200000)
        .open(package.join(LOCK))
        .map_err(|_| "Эта музыкальная копия уже открыта или недоступна.")?;
    let meta = lock.metadata().map_err(|_| BAD)?;
    if !meta.is_file() || meta.len() != 0 || meta.file_attributes() & 0x400 != 0 {
        return Err(BAD.into());
    }
    let receipt = inspect(
        &recognition::companion()?,
        &package,
        &AtomicBool::new(false),
    )?;
    if receipt.digest()? != expected
        || profile_launch::guarded_directory(&path)? != working
        || profile_launch::guarded_directory(working.parent().ok_or(BAD)?)? != package
    {
        return Err(BAD.into());
    }
    Ok(lock)
}

pub(super) fn launch(
    companion: &Path,
    studio: &Path,
    package: &Path,
    receipt: &Receipt,
    ci: bool,
    child_id: &AtomicU32,
    stop: &AtomicBool,
) -> Result<(), String> {
    let package = profile_launch::guarded_directory(package)?;
    let working = profile_launch::guarded_directory(&package.join("Working"))?;
    let marker = fs::symlink_metadata(package.join(NAME)).map_err(|_| BAD)?;
    if !marker.is_file()
        || marker.file_attributes() & 0x400 != 0
        || inspect(companion, &package, stop)? != *receipt
    {
        return Err(BAD.into());
    }
    if stop.load(Ordering::Acquire) {
        return Err("Открытие музыкальной копии отменено.".into());
    }
    let mut command = std::process::Command::new(studio);
    for (key, _) in std::env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("PIANINO_")
        {
            command.env_remove(key);
        }
    }
    command
        .env("LOCALAPPDATA", &working)
        .env("APPDATA", &working)
        .env(ENV, receipt.digest()?);
    if ci {
        command.arg("--ci").env(
            "PIANINO_LIBRARY_DIR",
            working.join("PianinoStudio/NeonPreview/Music"),
        );
        if let Some(bank) = std::env::var_os("PIANINO_IMPORT_BANK") {
            command.arg(bank);
        }
    }
    let mut child = command
        .spawn()
        .map_err(|_| "Не удалось открыть музыкальную копию.")?;
    child_id.store(child.id(), Ordering::Release);
    let outcome = child.wait();
    child_id.store(0, Ordering::Release);
    if !outcome.map_err(|_| BAD)?.success() {
        return Err(
            "Окно музыкальной копии завершилось с ошибкой. Повторите проверку папки.".into(),
        );
    }
    Ok(())
}
