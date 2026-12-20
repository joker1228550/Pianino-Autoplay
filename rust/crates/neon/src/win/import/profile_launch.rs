//! A package profile has its own immutable receipt and lifetime lease.
//! It cannot fall back to the older first-start/PIANINO_COPY contract.
use super::*;
use pianino_neon::draft_profile::{REPORT_LIMIT, SessionReceipt};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    sync::atomic::{AtomicU32, Ordering},
};

const ENV: &str = "PIANINO_DRAFT_PROFILE";
const REPARSE: u32 = 0x400;
const OPEN_REPARSE: u32 = 0x00200000;
const BAD_PROFILE: &str = "Самостоятельный профиль не подтверждён. Проверьте его папку заново.";

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

pub(super) fn guarded_directory(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute()
        || path.components().any(|part| {
            matches!(
                part,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
    {
        return Err(BAD_PROFILE.into());
    }
    for parent in path.ancestors() {
        let meta = fs::symlink_metadata(parent).map_err(|_| BAD_PROFILE)?;
        if !meta.is_dir() || meta.file_attributes() & REPARSE != 0 {
            return Err(BAD_PROFILE.into());
        }
    }
    fs::canonicalize(path).map_err(|_| BAD_PROFILE.into())
}

fn read_marker(root: &Path) -> Result<SessionReceipt, String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(OPEN_REPARSE)
        .open(root.join("draft-profile.manifest"))
        .map_err(|_| BAD_PROFILE)?;
    let meta = file.metadata().map_err(|_| BAD_PROFILE)?;
    if !meta.is_file() || meta.file_attributes() & REPARSE != 0 || meta.len() > REPORT_LIMIT as u64
    {
        return Err(BAD_PROFILE.into());
    }
    let mut bytes = Vec::new();
    file.take(REPORT_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BAD_PROFILE)?;
    if bytes.len() > REPORT_LIMIT {
        return Err(BAD_PROFILE.into());
    }
    SessionReceipt::parse_report(std::str::from_utf8(&bytes).map_err(|_| BAD_PROFILE)?)
}

/// Called in the child before opening its settings, library or main window.
/// Keep the returned file alive until the entire window loop terminates.
pub(super) fn lease() -> Result<File, String> {
    let expected = std::env::var(ENV).map_err(|_| BAD_PROFILE)?;
    if !valid_hash(&expected) || std::env::var_os("PIANINO_COPY").is_some() {
        return Err(BAD_PROFILE.into());
    }
    let working_path = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(BAD_PROFILE)?);
    if !working_path.ends_with("Working") {
        return Err(BAD_PROFILE.into());
    }
    let working = guarded_directory(&working_path)?;
    let root = guarded_directory(working_path.parent().ok_or(BAD_PROFILE)?)?;
    let appdata = PathBuf::from(std::env::var_os("APPDATA").ok_or(BAD_PROFILE)?);
    if guarded_directory(&appdata)? != working || working.parent() != Some(root.as_path()) {
        return Err(BAD_PROFILE.into());
    }
    let ci = std::env::args_os().any(|arg| arg == "--ci");
    for (key, value) in std::env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if !name.starts_with("PIANINO_") || name == ENV {
            continue;
        }
        if ci
            && matches!(
                name.as_str(),
                "PIANINO_LIBRARY_DIR" | "PIANINO_RECOVERY_DIR"
            )
        {
            let expected = working.join(if name == "PIANINO_LIBRARY_DIR" {
                "PianinoStudio/NeonPreview/Music"
            } else {
                "PianinoStudio/NeonPreview/Versions"
            });
            if guarded_directory(Path::new(&value))? == guarded_directory(&expected)? {
                continue;
            }
        }
        if name == "PIANINO_RESTORE_PROJECT"
            && ci
            && Path::new(&value) == working.join("PianinoStudio/NeonPreview/Recovered.pianino")
        {
            continue;
        }
        return Err(
            "Профиль получил посторонние настройки запуска. Откройте его через мастер.".into(),
        );
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .custom_flags(OPEN_REPARSE)
        .open(root.join("session.lock"))
        .map_err(|_| "Этот профиль уже открыт или недоступен.")?;
    let meta = lock.metadata().map_err(|_| BAD_PROFILE)?;
    if !meta.is_file() || meta.len() != 0 || meta.file_attributes() & REPARSE != 0 {
        return Err(BAD_PROFILE.into());
    }
    // The read-only inspector does not acquire session.lock. Validate the
    // immutable reference and current live profile while our lease is held.
    let exe = recognition::companion()?;
    let report = recognition::invoke(
        &exe,
        &[
            "--inspect-draft-profile".into(),
            root.clone().into_os_string(),
        ],
    )?;
    let receipt = SessionReceipt::parse_report(&report)?;
    if receipt.digest() != expected || read_marker(&root)? != receipt {
        return Err(BAD_PROFILE.into());
    }
    if guarded_directory(&working_path)? != working
        || guarded_directory(working_path.parent().ok_or(BAD_PROFILE)?)? != root
    {
        return Err(BAD_PROFILE.into());
    }
    Ok(lock)
}

pub(super) fn launch(
    companion: &Path,
    studio: &Path,
    package: &Path,
    receipt: &SessionReceipt,
    ci: bool,
    child_id: &AtomicU32,
) -> Result<(), String> {
    let package = guarded_directory(package)?;
    let working = guarded_directory(&package.join("Working"))?;
    let expected = receipt.digest();
    if !valid_hash(&expected) {
        return Err(BAD_PROFILE.into());
    }
    let report = recognition::invoke(
        companion,
        &[
            "--resume-draft-profile".into(),
            package.into_os_string(),
            expected.clone().into(),
        ],
    )?;
    if SessionReceipt::parse_report(&report)? != *receipt {
        return Err(BAD_PROFILE.into());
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
        .env(ENV, expected);
    if ci {
        command
            .arg("--ci")
            .env(
                "PIANINO_LIBRARY_DIR",
                working.join("PianinoStudio/NeonPreview/Music"),
            )
            .env(
                "PIANINO_RECOVERY_DIR",
                working.join("PianinoStudio/NeonPreview/Versions"),
            )
            .env(
                "PIANINO_RESTORE_PROJECT",
                working.join("PianinoStudio/NeonPreview/Recovered.pianino"),
            );
        if let Some(bank) = std::env::var_os("PIANINO_IMPORT_BANK") {
            command.arg(bank);
        }
    }
    let mut child = command
        .spawn()
        .map_err(|_| "Не удалось открыть отдельное окно профиля.")?;
    child_id.store(child.id(), Ordering::Release);
    let outcome = child.wait();
    child_id.store(0, Ordering::Release);
    if !outcome.map_err(|_| BAD_PROFILE)?.success() {
        return Err(
            "Окно профиля завершилось с ошибкой. Проверьте папку перед повторным открытием.".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_identity_is_exact_and_separate_from_first_start() {
        assert!(valid_hash(&"a".repeat(64)));
        assert!(!valid_hash(&"A".repeat(64)));
        assert!(!valid_hash(&"a".repeat(63)));
        assert!(!valid_hash(&format!("{}\n", "a".repeat(64))));
        assert_ne!(ENV, "PIANINO_COPY");
    }
}
