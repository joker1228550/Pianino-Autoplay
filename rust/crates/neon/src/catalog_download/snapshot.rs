//! Validate the saved result against its captured job, without fetching or
//! consulting fixtures, environment variables, the browser or library paths.
use super::provider;
use crate::{catalog_download::intent::MAX_SNAPSHOT, catalog_project, catalog_virtual_fetch};
use pianino_midi::project_file;
use pianino_neon::catalog::SourceId;
use std::sync::atomic::{AtomicBool, Ordering};

const MISMATCH: &str = "Исходник проекта принадлежит другому заданию.";
const CHANGED: &str = "Проект очереди имеет неизвестные изменения или слои.";

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err("Проверка подготовленного задания отменена.".into())
    } else {
        Ok(())
    }
}

pub(crate) fn validate(snapshot: &[u8], url: &str) -> Result<(), String> {
    validate_with_cancel(snapshot, url, &AtomicBool::new(false))
}

pub(crate) fn validate_with_cancel(
    snapshot: &[u8],
    url: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    check(cancel)?;
    let expected = provider(url)?;
    if snapshot.len() > MAX_SNAPSHOT {
        return Err("Подготовленный проект превышает допустимый размер.".into());
    }
    let (loaded, layers, active) = project_file::decode_layers(snapshot)?;
    check(cancel)?;
    if active != 0 || layers.iter().any(Option::is_some) || !loaded.project.edits().is_empty() {
        return Err(CHANGED.into());
    }
    // original() validates canonical provider/URL, bounded attachment bytes,
    // base64 and the digest before any saved material is used again.
    let original = catalog_project::original(&loaded.project)?
        .ok_or("Подготовленный проект не содержит исходного материала.")?;
    if original.provider != expected {
        return Err(MISMATCH.into());
    }
    check(cancel)?;
    match expected {
        SourceId::OnlineSequencer => {
            let id = url.rsplit('/').next().ok_or(MISMATCH)?;
            if original.url != url {
                return Err(MISMATCH.into());
            }
            if loaded.name != format!("online-sequencer-{id}.autoplay") {
                return Err(CHANGED.into());
            }
        }
        SourceId::VirtualPiano => {
            // A page may redirect to another canonical slug. Regenerate only
            // from its immutable HTML (at most 6 MiB), using the captured job
            // as RequestedUrl and the verified attachment as the final URL.
            // Exact bytes bind the name, notes, timings and all metadata to
            // those inputs. A self-consistent outer hash alone is not enough.
            let material =
                catalog_virtual_fetch::parse(original.bytes, url, &original.url, cancel)?;
            drop(loaded);
            let prepared = catalog_project::prepare_virtual_piano(&material, cancel)?;
            if prepared.snapshot != snapshot {
                return Err("Сохранённый проект Virtual Piano не соответствует исходной странице и захваченному заданию.".into());
            }
        }
        _ => return Err(MISMATCH.into()),
    }
    check(cancel)
}
