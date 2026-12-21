//! Read-only verification of explicitly known profile files. Never output
//! setting values, stored URLs, credentials, or unknown document contents.
use super::{Inventory, Probe, State, redirected, state};
use pianino_midi::{legacy::JsonReader, project_file::sha256};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::Read,
    path::Path,
};

const LIMIT: u64 = 16 * 1024 * 1024;
const SECTION: &str = "Tower_Unite_Instrument_Autoplayer.Properties.Settings";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Schema {
    Settings { release: String, values: usize },
    Migration { completed: bool, mappings: usize },
    JsonUnchecked,
    OpaqueUnchecked,
    Unsupported,
    Invalid,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Snapshot {
    pub(super) bytes: u64,
    pub(super) digest: [u8; 32],
    pub(super) schema: Schema,
}

pub(super) fn eligible(probe: &Probe) -> bool {
    matches!(
        probe.role,
        "settings-file" | "playlist-file" | "legacy-migration-journal"
    )
}

fn open(path: &Path) -> Result<File, &'static str> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // No write/delete sharing and no final-component reparse traversal.
        options.share_mode(1).custom_flags(0x00200000);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // O_NOFOLLOW | O_NONBLOCK: never wait on a substituted FIFO.
        options.custom_flags(0x20000 | 0x800);
    }
    options
        .open(path)
        .map_err(|_| "Файл занят, недоступен или перенаправлен.")
}

#[cfg(windows)]
pub(super) fn same_open_path(file: &File, expected: &Path) -> bool {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, os::windows::io::AsRawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFinalPathNameByHandleW(
            file: *mut std::ffi::c_void,
            buffer: *mut u16,
            capacity: u32,
            flags: u32,
        ) -> u32;
    }
    let mut buffer = vec![0u16; 32768];
    // SAFETY: the borrowed handle and writable UTF-16 buffer are live for
    // the call. The returned length is checked before interpreting it.
    let n =
        unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), buffer.as_mut_ptr(), 32768, 0) }
            as usize;
    if n == 0 || n >= buffer.len() {
        return false;
    }
    let actual = OsString::from_wide(&buffer[..n]);
    // The expected name was obtained from the filesystem before opening.
    // Do not compare a DOS short name to a normalized long name.
    let same = actual == expected.as_os_str();
    #[cfg(test)]
    if !same {
        eprintln!("Normalized path mismatch: {actual:?} != {expected:?}");
    }
    same
}

#[cfg(target_os = "linux")]
pub(super) fn same_open_path(file: &File, expected: &Path) -> bool {
    use std::os::fd::AsRawFd;
    fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).is_ok_and(|p| p == expected)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub(super) fn same_open_path(_: &File, _: &Path) -> bool {
    false
}

#[cfg(windows)]
pub(super) fn same_identity(a: &File, b: &File) -> bool {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(file: *mut std::ffi::c_void, info: *mut u32) -> i32;
    }
    let id = |file: &File| {
        // BY_HANDLE_FILE_INFORMATION is thirteen consecutive DWORDs,
        // including three FILETIMEs, volume serial and file index.
        let mut info = [0u32; 13];
        // SAFETY: the file handle is borrowed and the output is writable.
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) };
        (ok != 0 && (info[11] != 0 || info[12] != 0)).then_some((info[7], info[11], info[12]))
    };
    id(a).is_some_and(|x| id(b) == Some(x))
}

#[cfg(unix)]
pub(super) fn same_identity(a: &File, b: &File) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.metadata().ok().is_some_and(|a| {
        b.metadata()
            .is_ok_and(|b| a.dev() == b.dev() && a.ino() == b.ino())
    })
}

#[cfg(not(any(windows, unix)))]
pub(super) fn same_identity(_: &File, _: &File) -> bool {
    false
}

fn same_stamp(a: &Metadata, b: &Metadata) -> bool {
    if !a.is_file() || !b.is_file() || redirected(a) || redirected(b) || a.len() != b.len() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (
            a.dev(),
            a.ino(),
            a.mtime(),
            a.mtime_nsec(),
            a.ctime(),
            a.ctime_nsec(),
        ) != (
            b.dev(),
            b.ino(),
            b.mtime(),
            b.mtime_nsec(),
            b.ctime(),
            b.ctime_nsec(),
        ) {
            return false;
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if (a.creation_time(), a.last_write_time(), a.file_attributes())
            != (b.creation_time(), b.last_write_time(), b.file_attributes())
        {
            return false;
        }
    }
    a.modified()
        .ok()
        .is_some_and(|time| b.modified().ok() == Some(time))
}

pub(super) fn read_stable(probe: &Probe) -> Result<Vec<u8>, &'static str> {
    read_stable_limited(probe, LIMIT)
}

// The larger limit is used only to read back our newly created archive.
pub(super) fn read_stable_limited(probe: &Probe, limit: u64) -> Result<Vec<u8>, &'static str> {
    with_stable_file(probe, limit, |file, expected| {
        let mut bytes = Vec::with_capacity(expected as usize);
        file.take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Не удалось прочитать файл.")?;
        if bytes.len() as u64 != expected {
            return Err("Открытый файл изменился во время проверки.");
        }
        Ok(bytes)
    })
}

/// Same stable descriptor checks, without mandatory full-file allocation.
pub(super) fn with_stable_file<T>(
    probe: &Probe,
    limit: u64,
    inspect: impl FnOnce(&File, u64) -> Result<T, &'static str>,
) -> Result<T, &'static str> {
    let State::File(expected) = probe.state else {
        return Err("Это не доступный обычный файл.");
    };
    if expected > limit {
        return Err("Превышен предел проверки файла.");
    }
    if state(&probe.path) != probe.state {
        return Err("Метаданные изменились после обнаружения.");
    }
    let canonical = fs::canonicalize(&probe.path).map_err(|_| "Не удалось проверить путь.")?;
    if state(&probe.path) != probe.state {
        return Err("Путь изменился до открытия.");
    }
    let file = open(&probe.path)?;
    let opened = file
        .metadata()
        .map_err(|_| "Не удалось проверить дескриптор.")?;
    if !opened.is_file() || redirected(&opened) || opened.len() != expected {
        return Err("Размер или тип открытого файла изменился.");
    }
    if !same_open_path(&file, &canonical) {
        return Err("Открытый дескриптор не совпал с нормализованным путём.");
    }
    let value = inspect(&file, expected)?;
    let after = file.metadata().map_err(|_| "Дескриптор недоступен.")?;
    if !same_stamp(&opened, &after) {
        return Err("Открытый файл изменился во время проверки.");
    }
    if state(&probe.path) != probe.state
        || fs::canonicalize(&probe.path).ok().as_ref() != Some(&canonical)
        || !same_open_path(&file, &canonical)
    {
        return Err("Путь изменился во время проверки.");
    }
    // Reopen without following the final component and compare actual file
    // identities, not a potentially stale directory-entry timestamp.
    let again = open(&probe.path)?;
    let second = again.metadata().map_err(|_| "Путь недоступен.")?;
    if !same_identity(&file, &again)
        || !same_stamp(&after, &second)
        || !same_open_path(&again, &canonical)
        || state(&probe.path) != probe.state
    {
        return Err("Файл по проверенному пути был заменён.");
    }
    Ok(value)
}

pub(super) fn settings(
    r: &mut JsonReader<'_>,
    mut visit: impl FnMut(&str, &str),
) -> Result<Schema, &'static str> {
    let mut format = false;
    let mut application = false;
    let mut release = String::new();
    let mut values = 0;
    r.object(&["Format", "Application", "Release", "Values"], |r, key| {
        match key {
            "Format" => format = r.number()? == "1",
            "Application" => application = r.string()? == SECTION,
            "Release" => {
                let v = r.string()?;
                if v.len() > 32 {
                    return Err("Некорректная версия.");
                }
                release = v.into_owned();
            }
            "Values" => r.object(&[], |r, name| {
                values += 1;
                if values > 128 || name.is_empty() || name.encode_utf16().count() > 128 {
                    return Err("Некорректные имена настроек.");
                }
                let value = r.string()?;
                visit(name, &value);
                Ok(())
            })?,
            _ => r.skip(1)?,
        }
        Ok(())
    })?;
    if !application {
        return Ok(Schema::Invalid);
    }
    if !format
        || !matches!(
            release.as_str(),
            "3.18.4"
                | "3.18.4.0"
                | "3.18.5"
                | "3.18.5.0"
                | "3.18.6"
                | "3.18.6.0"
                | "3.18.7"
                | "3.18.7.0"
        )
    {
        return Ok(Schema::Unsupported);
    }
    Ok(Schema::Settings { release, values })
}

fn migration(r: &mut JsonReader<'_>) -> Result<Schema, &'static str> {
    let mut schema = false;
    let mut completed = false;
    let mut mappings = 0;
    r.object(
        &[
            "SchemaVersion",
            "ApplicationDirectory",
            "Completed",
            "Mappings",
        ],
        |r, key| {
            match key {
                "SchemaVersion" => schema = r.number()? == "1",
                "ApplicationDirectory" => {
                    if r.string()?.is_empty() {
                        return Err("Нет каталога приложения.");
                    }
                }
                "Completed" => completed = r.boolean()?,
                "Mappings" => r.array(|r| {
                    mappings += 1;
                    if mappings > 100_000 {
                        return Err("Слишком много путей.");
                    }
                    r.object(&["SourceRoot", "TargetRelative"], |r, field| {
                        if matches!(field, "SourceRoot" | "TargetRelative") {
                            r.string()?;
                        } else {
                            r.skip(3)?;
                        }
                        Ok(())
                    })
                })?,
                _ => r.skip(1)?,
            }
            Ok(())
        },
    )?;
    Ok(if schema {
        Schema::Migration {
            completed,
            mappings,
        }
    } else {
        Schema::Unsupported
    })
}

pub(super) fn classify(probe: &Probe, bytes: &[u8]) -> Schema {
    let Some(name) = probe.path.file_name().and_then(|n| n.to_str()) else {
        return Schema::Invalid;
    };
    let name = name.strip_suffix(".bak").unwrap_or(name);
    if !name.ends_with(".json") {
        return Schema::OpaqueUnchecked;
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Schema::Invalid;
    };
    let mut reader = JsonReader::new(text);
    let parsed = match name {
        "settings.json" => settings(&mut reader, |_, _| {}),
        "storage-migration3174.json" => migration(&mut reader),
        _ => reader.skip(0).map(|_| Schema::JsonUnchecked),
    };
    match parsed {
        Ok(schema) if reader.finish().is_ok() => schema,
        _ => Schema::Invalid,
    }
}

pub(super) fn inspect(probe: &Probe) -> Result<Snapshot, &'static str> {
    let bytes = read_stable(probe)?;
    Ok(Snapshot {
        bytes: bytes.len() as u64,
        digest: sha256(&bytes),
        schema: classify(probe, &bytes),
    })
}

pub(super) fn report(inventory: &Inventory) -> bool {
    let mut failed = false;
    let mut total = 0u64;
    for probe in inventory.probes.iter().filter(|p| eligible(p)) {
        if probe.state == State::Missing {
            continue;
        }
        let result = if let State::File(size) = probe.state {
            if total.saturating_add(size) > 128 * 1024 * 1024 {
                Err("Превышен общий предел чтения 128 МиБ.")
            } else {
                total += size;
                inspect(probe)
            }
        } else {
            Err("Файл недоступен или перенаправлен.")
        };
        match result {
            Ok(s) => {
                use std::fmt::Write;
                let mut hash = String::with_capacity(64);
                for byte in s.digest {
                    write!(hash, "{byte:02x}").unwrap();
                }
                println!(
                    "Проверка\t{:?}\t{}\t{}\t{:?}",
                    probe.path, s.bytes, hash, s.schema
                );
                failed |= matches!(
                    s.schema,
                    Schema::Invalid
                        | Schema::Unsupported
                        | Schema::Migration {
                            completed: false,
                            ..
                        }
                );
            }
            Err(reason) => {
                failed = true;
                println!("Отказ\t{:?}\t{reason}", probe.path);
            }
        }
    }
    failed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "pianino-profile-verify-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            Self(root)
        }

        fn probe(&self, name: &str, bytes: &[u8]) -> Probe {
            let path = self.0.join(name);
            fs::write(&path, bytes).unwrap();
            Probe {
                role: "settings-file",
                state: state(&path),
                path,
            }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn snapshot(release: &str, values: &str) -> String {
        format!(
            r#"{{"Format":1,"Application":"{SECTION}","Release":"{release}","Values":{values}}}"#
        )
    }

    #[test]
    fn four_release_envelopes_are_recognized_without_exposing_values() {
        let f = Fixture::new();
        for release in ["3.18.4.0", "3.18.5.0", "3.18.6.0", "3.18.7.0"] {
            let data = snapshot(release, r#"{"KeyA":"F2","UnknownFutureField":"keep 🎹"}"#);
            let p = f.probe("settings.json", data.as_bytes());
            let verified = inspect(&p).unwrap();
            assert_eq!(verified.digest, sha256(data.as_bytes()));
            assert_eq!(verified.bytes, data.len() as u64);
            assert_eq!(
                verified.schema,
                Schema::Settings {
                    release: release.into(),
                    values: 2
                }
            );
            assert_eq!(fs::read(&p.path).unwrap(), data.as_bytes());
            assert!(!format!("{verified:?}").contains("keep"));
        }
    }

    #[test]
    fn rejects_wrong_schema_duplicate_and_non_string_values() {
        let f = Fixture::new();
        for values in [
            r#"{"X":1}"#,
            r#"{"X":"a","X":"b"}"#,
            r#"{"X":null}"#,
            r#"{"":"x"}"#,
        ] {
            let data = snapshot("3.18.7.0", values);
            let p = f.probe("settings.json.bak", data.as_bytes());
            assert_eq!(inspect(&p).unwrap().schema, Schema::Invalid);
        }
        let data = snapshot("3.19.0", "{}");
        let p = f.probe("settings.json", data.as_bytes());
        assert_eq!(inspect(&p).unwrap().schema, Schema::Unsupported);
        let p = f.probe("settings.json", b"{");
        assert_eq!(inspect(&p).unwrap().schema, Schema::Invalid);
    }

    #[test]
    fn incomplete_journal_and_unknown_json_are_distinguished() {
        let f = Fixture::new();
        let p = f.probe("storage-migration3174.json",
            br#"{"SchemaVersion":1,"ApplicationDirectory":"C:\\App","Completed":false,"Mappings":[{"SourceRoot":"D:\\old","TargetRelative":"UserData"}]}"#);
        assert_eq!(
            inspect(&p).unwrap().schema,
            Schema::Migration {
                completed: false,
                mappings: 1
            }
        );
        let p = f.probe("library.json", br#"{"Songs":[],"Future":{"X":1}}"#);
        assert_eq!(inspect(&p).unwrap().schema, Schema::JsonUnchecked);
        let p = f.probe("lastsession.autoplay", b"not decoded");
        assert_eq!(inspect(&p).unwrap().schema, Schema::OpaqueUnchecked);
    }

    #[test]
    fn changed_length_and_oversize_are_rejected_before_hashing() {
        let f = Fixture::new();
        let p = f.probe("settings.json", b"{}");
        fs::write(&p.path, b"changed").unwrap();
        assert!(inspect(&p).is_err());
        let mut p = f.probe("settings.json", b"");
        File::options()
            .write(true)
            .open(&p.path)
            .unwrap()
            .set_len(LIMIT + 1)
            .unwrap();
        p.state = state(&p.path);
        assert!(inspect(&p).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn write_lease_blocks_verification() {
        use std::os::windows::fs::OpenOptionsExt;
        let f = Fixture::new();
        let p = f.probe("settings.json", b"{}");
        let writer = OpenOptions::new()
            .write(true)
            .share_mode(1)
            .open(&p.path)
            .unwrap();
        assert!(inspect(&p).is_err());
        drop(writer);
        assert_eq!(inspect(&p).unwrap().schema, Schema::Invalid);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn substituted_symlink_does_not_get_read() {
        use std::os::unix::fs::symlink;
        let f = Fixture::new();
        let p = f.probe("settings.json", b"{}");
        let other = f.0.join("outside");
        fs::write(&other, b"secret").unwrap();
        fs::remove_file(&p.path).unwrap();
        symlink(&other, &p.path).unwrap();
        assert!(inspect(&p).is_err());
        assert_eq!(fs::read(&other).unwrap(), b"secret");
    }
}
