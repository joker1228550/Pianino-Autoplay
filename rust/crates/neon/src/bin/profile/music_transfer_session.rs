//! First GUI music-only creation uses the existing capture, export and importer.
//! A final receipt appears only after the retained origin and live library pass.
use super::*;
use contract::session::{Input, LOCK, NAME, Preview, Receipt};

fn marker(root: &Path, proof: &mut ReadSet) -> Result<Receipt, String> {
    let bytes = proof
        .read(&root.join(NAME), contract::session::LIMIT as u64)
        .map_err(|_| BAD)?;
    Receipt::parse(std::str::from_utf8(&bytes).map_err(|_| BAD)?)
}

fn inspect(root: &Path) -> Result<Receipt, String> {
    let root = checked_path(root)?;
    let guard = Directory::acquire(&root)?;
    let mut proof = ReadSet::default();
    proof.directory(&root).map_err(|_| BAD)?;
    let receipt = marker(&root, &mut proof)?;
    let local = root.join("Working");
    let music = local.join(PROFILE).join("Music");
    let origin = working::inspect(&music, &mut proof)?;
    if sha256(&origin.encode()?) != receipt.origin
        || origin.package != receipt.preview.package
        || origin.tracks != receipt.preview.active
        || origin.trash != receipt.preview.trash
    {
        return Err(BAD.into());
    }
    let source = local.join(PROFILE).join(working::SOURCE);
    let (manifest, _) = contract::read(&source, Some(origin.package), &mut proof)?;
    if Preview::of(&manifest, true)? != receipt.preview {
        return Err(BAD.into());
    }
    // A missing live index is damage, not a new empty library. Read the exact
    // live snapshot in the same observation set as its active/removed songs.
    // Mutable edits remain valid and need not equal the initial index.
    let index = proof
        .read(&music.join("music.pnlib"), 32 * 1024 * 1024)
        .map_err(|_| BAD)?;
    let library = crate::library::migration::Snapshot::decode(&music, &index)?;
    for song in library.active().iter().chain(library.removed()) {
        let bytes = proof.read(&song.path, 128 * 1024 * 1024).map_err(|_| BAD)?;
        if sha256(&bytes) != song.digest {
            return Err("В рабочей библиотеке изменён или потерян музыкальный файл.".into());
        }
    }
    if receipt.input == Input::Legacy {
        let (reference, _) =
            contract::read(&root.join("Source"), Some(origin.package), &mut proof)?;
        if reference != manifest {
            return Err(BAD.into());
        }
    } else if state(&root.join("Source")) != State::Missing {
        return Err(BAD.into());
    }
    // The child holds session.lock exclusively while inspecting. Metadata is
    // readable without opening the lock, and refuses links or nonempty locks.
    let lock = fs::symlink_metadata(root.join(LOCK)).map_err(|_| BAD)?;
    if !lock.is_file() || crate::redirected(&lock) || lock.len() != 0 {
        return Err(BAD.into());
    }
    proof.verify().map_err(|_| BAD)?;
    guard.check()?;
    Ok(receipt)
}

fn create(
    input: Input,
    source: &Path,
    local: Option<&Path>,
    expected: &str,
    target: &Path,
) -> Result<Receipt, String> {
    let expected_digest = mapping::digest(expected)?;
    let roots = if input == Input::Legacy {
        Some(Roots::new(
            source.to_owned(),
            local.ok_or(BAD)?.to_owned(),
            Overrides::default(),
        )?)
    } else {
        None
    };
    let before = if let Some(roots) = &roots {
        capture(roots)?.manifest
    } else {
        preview(source)?
    };
    if sha256(&before.encode()?) != expected_digest {
        return Err("Музыкальные данные изменились после предпросмотра.".into());
    }
    let exclusions = if let Some(roots) = &roots {
        vec![
            roots.app.as_path(),
            roots.local.as_path(),
            roots.playlist.as_path(),
            roots.settings.as_path(),
        ]
    } else {
        vec![source]
    };
    let mut writer = Writer::new(target, &exclusions)?;
    let package = if let Some(roots) = &roots {
        let path = writer.root.join("Source");
        if export(roots, expected, &path)? != before {
            return Err(BAD.into());
        }
        path
    } else {
        source.to_owned()
    };
    let local = writer.root.join("Working");
    let actual = import(&package, expected, &local)?;
    if actual != before {
        return Err(BAD.into());
    }
    let mut proof = ReadSet::default();
    let origin = working::inspect(&local.join(PROFILE).join("Music"), &mut proof)?;
    let receipt = Receipt {
        input,
        preview: Preview::of(&actual, true)?,
        origin: sha256(&origin.encode()?),
    };
    // A changed source cannot turn a partial directory into an approved copy.
    let after = if let Some(roots) = &roots {
        capture(roots)?.manifest
    } else {
        preview(source)?
    };
    if after != before {
        return Err("Источник изменился; рабочая копия не завершена.".into());
    }
    proof.verify().map_err(|_| BAD)?;
    writer.write(LOCK, b"")?;
    writer.write("README_MUSIC_PROFILE.txt", "Откройте эту папку через Перенос данных → Комплектные ноты → Моя музыка → Открыть готовую. Мастер проверит сохранённую музыку и откроет отдельное окно. Старые настройки не переносились. Воспроизведение и восстановление корзины выполняются только по вашей команде. После переноса всей папки повторите её выбор в мастере.\n".as_bytes())?;
    writer.write(NAME, receipt.encode()?.as_bytes())?;
    writer.check()?;
    if inspect(&writer.root)? != receipt {
        return Err(BAD.into());
    }
    Ok(receipt)
}

pub(super) fn command(args: &[OsString]) -> Option<Result<(), String>> {
    let name = args.first()?.to_str()?;
    if !matches!(
        name,
        "--create-music-profile" | "--create-legacy-music-profile" | "--inspect-music-profile"
    ) {
        return None;
    }
    Some((|| {
        let text = |at: usize| args.get(at).and_then(|s| s.to_str()).ok_or(BAD);
        let receipt = match name {
            "--create-music-profile" if args.len() == 4 => create(
                Input::Package,
                Path::new(&args[1]),
                None,
                text(2)?,
                Path::new(&args[3]),
            )?,
            "--create-legacy-music-profile" if args.len() == 5 => create(
                Input::Legacy,
                Path::new(&args[1]),
                Some(Path::new(&args[2])),
                text(3)?,
                Path::new(&args[4]),
            )?,
            "--inspect-music-profile" if args.len() == 2 => inspect(Path::new(&args[1]))?,
            _ => {
                return Err(
                    "Нужны источник, точный предпросмотр и новая папка музыкального профиля."
                        .into(),
                );
            }
        };
        print!("{}", receipt.encode()?);
        Ok(())
    })())
}

#[cfg(test)]
#[path = "music_transfer_session_tests.rs"]
mod tests;
