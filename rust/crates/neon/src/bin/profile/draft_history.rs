//! M1.83: explicit batch selection of verified legacy draft projects.
//! Preserve independent source archives. Never append to a live studio.
use super::*;
use crate::plan::draft_archive;
use std::{collections::BTreeSet, ffi::OsString};

const MAX_ARCHIVES: usize = 8;
const MAX_CHOICES: usize = 32;
const MAX_SELECTED_BYTES: usize = 128 * 1024 * 1024;
const HEADER: &str = "PIANINO-APPLIED-DRAFT-HISTORY-1";

#[derive(Clone, Copy)]
enum Mode<'a> {
    Plan,
    Apply {
        output: &'a Path,
        confirmation: &'a str,
        check_only: bool,
    },
}

struct Selection<'a> {
    archive: &'a Path,
    digest: Digest,
    names: Vec<&'a str>,
}

struct Request<'a> {
    native: &'a Path,
    hash: &'a str,
    offer: Option<(&'a Path, &'a str)>,
    mode: Mode<'a>,
    selections: Vec<Selection<'a>>,
}

fn arg(args: &[OsString], index: usize) -> Result<&str> {
    args.get(index)
        .and_then(|value| value.to_str())
        .ok_or_else(|| BAD.into())
}

impl<'a> Request<'a> {
    fn parse(command: &str, args: &'a [OsString]) -> Result<Self> {
        let (mode, first) = if command == "--plan-draft-history" {
            (Mode::Plan, 5)
        } else {
            let confirmation = arg(args, 6)?;
            revision_check::hash(confirmation)?;
            (
                Mode::Apply {
                    output: Path::new(args.get(5).ok_or(BAD)?),
                    confirmation,
                    check_only: command == "--check-draft-history",
                },
                7,
            )
        };
        let tail = args.get(first..).ok_or(BAD)?;
        if tail.is_empty() || tail.len() % 3 != 0 || tail.len() / 3 > MAX_ARCHIVES {
            return Err(
                "Выберите от одного до восьми архивов: каталог, SHA-256, имена проектов.".into(),
            );
        }
        let native = Path::new(args.get(1).ok_or(BAD)?);
        let hash = arg(args, 2)?;
        revision_check::hash(hash)?;
        let offer_hash = arg(args, 4)?;
        let offer = match (args.get(3).ok_or(BAD)? == "-", offer_hash == "-") {
            (true, true) => None,
            (false, false) => {
                revision_check::hash(offer_hash)?;
                Some((Path::new(&args[3]), offer_hash))
            }
            _ => return Err(BAD.into()),
        };
        let mut archives = BTreeSet::new();
        let mut count = 0;
        let mut selections = Vec::new();
        for group in tail.chunks_exact(3) {
            let digest = revision_check::hash(arg(group, 1)?)?;
            let list = arg(group, 2)?;
            if list.len() > 1024 || !archives.insert(digest) {
                return Err("Повторный архив или слишком длинный список.".into());
            }
            let mut unique = BTreeSet::new();
            let mut names = Vec::new();
            for name in list.split(',') {
                count += 1;
                if count > MAX_CHOICES
                    || draft_archive::selection_label(name).is_none()
                    || !unique.insert(name)
                {
                    return Err("Недопустимый, повторный или избыточный выбор проекта.".into());
                }
                names.push(name);
            }
            selections.push(Selection {
                archive: Path::new(&group[0]),
                digest,
                names,
            });
        }
        Ok(Self {
            native,
            hash,
            offer,
            mode,
            selections,
        })
    }

    fn sources(&self) -> Vec<&Path> {
        std::iter::once(self.native)
            .chain(self.offer.map(|(path, _)| path))
            .chain(self.selections.iter().map(|selection| selection.archive))
            .collect()
    }

    fn run(&self) -> Result<()> {
        let paths = self.sources();
        let mut guards = Vec::with_capacity(paths.len());
        for (index, path) in paths.iter().enumerate() {
            checked_path(path)?;
            for other in &paths[..index] {
                first_start::outside_lab(path, other)?;
            }
            if let Mode::Apply { output, .. } = self.mode {
                first_start::isolated(output)?;
                first_start::outside_lab(path, output)?;
            }
            guards.push(destination::Directory::acquire(path)?);
        }
        let mut app = match self.offer {
            Some((path, hash)) => Application::load(self.native, self.hash, path, hash)?,
            None => Application::without_offer(self.native, self.hash)?,
        };
        let mut receipt = format!(
            "{HEADER}\nnative.sha256={}\noffer.sha256={}\nsession={}\n",
            hex(&app.native_digest),
            opt_hash(app.offer_digest),
            app.session.text()
        );
        let mut total = 0usize;
        for manual in &app.manuals {
            total = total.checked_add(manual.bytes.len()).ok_or(BAD)?;
            writeln!(receipt, "manual.sha256={}", hex(&sha256(&manual.bytes))).unwrap();
        }
        let mut ordinal = 0;
        for selection in &self.selections {
            let hash = hex(&selection.digest);
            let projects = draft_archive::selected(selection.archive, &hash, &selection.names)?;
            for (name, bytes) in selection.names.iter().zip(projects) {
                total = total.checked_add(bytes.len()).ok_or(BAD)?;
                if total > MAX_SELECTED_BYTES {
                    return Err("Выбранные проекты превышают 128 МиБ. Сократите пакет.".into());
                }
                ordinal += 1;
                let label = draft_archive::selection_label(name).ok_or(BAD)?;
                let title = format!("Перенос {ordinal:02} · {label}");
                // Keep distinct historical identities even if musical bytes
                // match. A duplicate identity within the plan is forbidden.
                writeln!(
                    receipt,
                    "selection={ordinal:02};{hash};{name};{}",
                    hex(&sha256(&bytes))
                )
                .unwrap();
                app.manuals.push(Manual { title, bytes });
            }
        }
        receipt.push_str("startup=empty-studio\nactivation=none\nscope=initial-copy-only\n");
        let receipt = receipt.into_bytes();
        let digest = sha256(&receipt);
        let recheck = || {
            native::check(self.native, self.hash)?;
            if let Some((path, hash)) = self.offer {
                check(path, hash)?;
            }
            for selection in &self.selections {
                draft_archive::check(selection.archive, &hex(&selection.digest))?;
            }
            for guard in &guards {
                guard.check()?;
            }
            Ok(())
        };
        match self.mode {
            Mode::Plan => {
                recheck()?;
                print!("{}", std::str::from_utf8(&receipt).map_err(|_| BAD)?);
                println!("История SHA-256: {}", hex(&digest));
                println!("Только выбор ручных версий, без записи и запуска.");
                Ok(())
            }
            Mode::Apply {
                output,
                confirmation,
                check_only,
            } => {
                if revision_check::hash(confirmation)? != digest {
                    return Err("Выбор или архив изменился; повторите план.".into());
                }
                publish(&app, self.native, output, &receipt, recheck, check_only)?;
                println!("История SHA-256: {}", hex(&digest));
                println!("Ручные версии готовы. Автоматического открытия нет.");
                Ok(())
            }
        }
    }
}

pub(in crate::plan) fn command(args: &[OsString]) -> Option<Result<()>> {
    let command = args.first()?.to_str()?;
    if !matches!(
        command,
        "--plan-draft-history" | "--apply-draft-history" | "--check-draft-history"
    ) {
        return None;
    }
    Some(Request::parse(command, args).and_then(|request| request.run()))
}

/// Narrow adapter to the established initial-copy publisher. The caller has
/// captured all selected archive bytes and the immutable outer proposal.
/// This creates manual versions only; it cannot select a song or recovery
/// offer, append to a running profile, or launch the application.
pub(in crate::plan) fn publish_profile(
    native_path: &Path,
    native_hash: &str,
    output: &Path,
    plan: &pianino_neon::draft_profile::Plan,
    projects: &[Vec<u8>],
    recheck: impl Fn() -> Result<()>,
) -> Result<Digest> {
    plan.encode()?;
    if projects.len() != plan.selections.len() {
        return Err(BAD.into());
    }
    let mut app = Application::without_offer(native_path, native_hash)?;
    let receipt = plan.applied_manifest(revision_check::hash(native_hash)?)?;
    let mut archives = Vec::new();
    for (selection, bytes) in plan.selections.iter().zip(projects) {
        if bytes.len() as u64 != selection.bytes || sha256(bytes) != selection.project {
            return Err(BAD.into());
        }
        // This validates the same recovery container accepted by Versions,
        // including a text-only draft with an uncompiled editor state.
        Book::recover_copy(Path::new(&selection.member), bytes)?;
        let ordinal =
            if let Some(index) = archives.iter().position(|hash| *hash == selection.archive) {
                index + 1
            } else {
                archives.push(selection.archive);
                archives.len()
            };
        let title = format!("Архив {ordinal:02} · {}", selection.label());
        app.manuals.push(Manual {
            title,
            bytes: bytes.clone(),
        });
    }
    publish(&app, native_path, output, &receipt, recheck, false)?;
    Ok(sha256(&receipt))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn selection_is_explicit_and_bounded_without_reading_any_path() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let input = args(&[
            "--plan-draft-history",
            "native",
            &a,
            "-",
            "-",
            "archive",
            &b,
            "primary.pianino,backup-midi.pianino",
        ]);
        let request = Request::parse("--plan-draft-history", &input).unwrap();
        assert!(request.offer.is_none());
        assert_eq!(
            request.selections[0].names,
            ["primary.pianino", "backup-midi.pianino"]
        );
        for invalid in [
            "",
            "primary.json",
            "../primary.pianino",
            "primary.pianino,primary.pianino",
            "primary.pianino,",
        ] {
            let mut changed = input.clone();
            changed[7] = invalid.into();
            assert!(Request::parse("--plan-draft-history", &changed).is_err());
        }
        let mut repeated = input.clone();
        repeated.extend(args(&["other-archive", &b, "backup.pianino"]));
        assert!(Request::parse("--plan-draft-history", &repeated).is_err());
        let mut half_offer = input;
        half_offer[3] = "offer".into();
        assert!(Request::parse("--plan-draft-history", &half_offer).is_err());
    }
}
