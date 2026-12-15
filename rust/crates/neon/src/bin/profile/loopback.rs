//! Explicit local take only. No automatic capture, analysis, or upload.
use std::{ffi::OsString, path::Path};

pub(super) fn command(args: &[OsString]) -> Option<Result<(), String>> {
    if args.first()?.to_str()? != "--capture-loopback" {
        return None;
    }
    let [_, path, seconds] = args else {
        return Some(Err("Укажите новую папку GUID и длительность 1–30 с.".into()));
    };
    let duration = seconds.to_str().and_then(|v| v.parse::<u32>().ok());
    let Some(n @ 1..=30) = duration else {
        return Some(Err("Запись ограничена 1–30 секундами.".into()));
    };
    Some(record(Path::new(path), n))
}

#[cfg(not(windows))]
fn record(_: &Path, _: u32) -> Result<(), String> {
    Err("Запись общего выхода требует Windows.".into())
}

#[cfg(windows)]
fn record(path: &Path, seconds: u32) -> Result<(), String> {
    use super::{destination::Directory, recognition_status};
    use crate::{State, checked_path, state};
    use pianino_output::wasapi::capture;
    use std::{fs::OpenOptions, io::Write};

    let root = checked_path(path)?;
    let id = root.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if !recognition_status::guid(id) || state(&root) != State::Missing {
        return Err("Нужна новая папка из 32 строчных шестнадцатеричных знаков.".into());
    }
    let parent = Directory::acquire(root.parent().ok_or("Нет родительского каталога.")?)?;
    let mut output = None;
    let take = capture::interactive(id, seconds, || {
        parent.check()?;
        capture::create_private(&root)?;
        output = Some(Directory::acquire(&root)?);
        Ok(())
    })?;
    parent.check()?;
    let guard = output.ok_or("Нет каталога записи.")?;
    let save = |name: &str, bytes: &[u8]| -> Result<(), String> {
        guard.check()?;
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(root.join(name))
            .map_err(|e| e.to_string())?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|e| e.to_string())?;
        guard.check()?;
        Ok(())
    };
    save("capture.wav", &take.wav)?;
    save("take.json", take.metadata.as_bytes())?;
    eprintln!("Сохранены capture.wav и take.json. Распознавание не запускалось.");
    if take.silent {
        eprintln!("Пакеты получены, но запись содержит только тишину.");
    }
    if take.partial {
        return Err("Сохранена неполная запись. Проверьте сведения о пакетах.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_command_or_duration_cannot_start_capture() {
        let mut args = vec![OsString::from("--capture-loopback")];
        assert!(command(&args).unwrap().is_err());
        args.push("test".into());
        for invalid in ["0", "-1", "31", "unlimited"] {
            args.truncate(2);
            args.push(invalid.into());
            assert!(command(&args).unwrap().is_err());
        }
        assert!(command(&["--inspect-audio-take".into()]).is_none());
    }
}
