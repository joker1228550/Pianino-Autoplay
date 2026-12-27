//! Explicit saved-take files, independent of any current transport or input.
//! A filename is a choice, never authority to replace the source document.
use pianino_midi::{MAX_FILE_BYTES, take::Take};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

const LAST_NAME: u32 = 999;

/// Find a free adjacent recording name without inferring which older take
/// the user meant to open. Occupied slots, including dangling symlinks and
/// directories, stay occupied. The eventual Take::save reserves the name.
pub fn next_path(source: &Path) -> Result<PathBuf, String> {
    for number in 1..=LAST_NAME {
        let path = if number == 1 {
            source.with_extension("take.mid")
        } else {
            source.with_extension(format!("take-{number}.mid"))
        };
        match fs::symlink_metadata(&path) {
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(path),
            Err(error) => return Err(format!("Не удалось проверить имя дубля. {error}")),
        }
    }
    Err("Нет свободного имени для дубля рядом с композицией".into())
}

/// Decode the selected file completely before its owner replaces a previous
/// take. Source identity and the original order, dynamics, releases, pedal,
/// and interrupted flag are enforced by the existing recorded-take format.
pub fn read(path: &Path, source_sha: [u8; 32]) -> Result<Take, String> {
    let file = File::open(path).map_err(|error| format!("Не удалось открыть дубль. {error}"))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("Не удалось проверить файл дубля. {error}"))?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES as u64 {
        return Err("Недопустимый размер файла дубля".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Не удалось прочитать дубль. {error}"))?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err("Файл дубля изменён во время чтения".into());
    }
    Take::decode(&bytes, source_sha).map_err(str::to_owned)
}

#[cfg(test)]
#[path = "rehearsal_take/tests.rs"]
mod tests;
