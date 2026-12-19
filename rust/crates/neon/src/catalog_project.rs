//! Prepare a portable keyboard project from a selected catalog material.
//! Publication and playback remain the caller's explicit, separate actions.
//!
//! Pinned final sources (already identical in the verified base archive):
//! KeyboardMidiAdapter.cs 867692c65afca91ffa9efea018ce676a62beaf8eb4d211e93fc831c8f27874d2;
//! MidiImporter.cs 183dc037d82d78920ec62f9af3ec8842c452114b75f3e95015a6a24d1768790b;
//! PianoKeyboardLayout.cs a7f7541f6e2b103d0850a54df6e7b4252236253b96a9be7c47c6efcd2bc904c5.

use pianino_midi::{Project, project_file};
use pianino_neon::{catalog::SourceId, catalog_sequence::Sequence};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[path = "catalog_project/archive.rs"]
mod archive;
#[path = "catalog_project/codec.rs"]
mod codec;
#[path = "catalog_project/projection.rs"]
mod projection;
#[path = "catalog_project/virtual_piano.rs"]
mod virtual_piano;
pub(crate) fn prepare_virtual_piano(
    source: &pianino_neon::catalog_virtual::Material,
    cancel: &AtomicBool,
) -> Result<Prepared, String> {
    virtual_piano::prepare(source, cancel)
}
pub(crate) fn prepare_virtual_piano_with_conversion(
    source: &pianino_neon::catalog_virtual::Material,
    cancel: &AtomicBool,
) -> Result<(Prepared, pianino_neon::catalog_virtual::Converted), String> {
    virtual_piano::prepare_with_conversion(source, cancel)
}
#[cfg(test)]
#[path = "catalog_project/tests.rs"]
mod tests;

pub(crate) struct Prepared {
    pub project: Project,
    pub snapshot: Vec<u8>,
    pub native_notes: usize,
    pub keyboard_notes: usize,
    pub octave_offset: i8,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Original {
    pub provider: SourceId,
    pub url: String,
    pub sha256: [u8; 32],
    pub bytes: Arc<[u8]>,
}

const INVALID: &str = "Подготовленная композиция не соответствует исходным данным.";
const TOO_LARGE: &str = "Проект с исходным материалом превышает 32 МБ JSON. Исходник остаётся доступен; партия не усечена.";
const CANCELLED: &str = "Подготовка композиции отменена.";

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

/// Build and reopen the entire portable image before returning it. Native
/// events may outnumber keyboard notes after simultaneous-unison projection;
/// only the actual existing readers decide their respective downstream caps.
/// Titles live in library metadata, so renaming a site result does not change
/// this snapshot's identity for the same canonical URL and source bytes.
pub(crate) fn prepare(
    sequence: &Sequence,
    canonical_url: &str,
    cancel: &AtomicBool,
) -> Result<Prepared, String> {
    check(cancel)?;
    let url = SourceId::OnlineSequencer.page_url(canonical_url)?;
    if url != canonical_url {
        return Err("Нужна каноническая ссылка на композицию Online Sequencer.".into());
    }
    let id = url.rsplit('/').next().ok_or(INVALID)?;
    let projection = projection::build(sequence, cancel)?;
    let mut warnings: Vec<String> = sequence
        .stats
        .warnings()
        .into_iter()
        .map(|w| w.to_string())
        .collect();
    if let Some(summary) = projection.warning(sequence.notes.len()) {
        warnings.push(summary);
    }
    let bytes = codec::document(sequence, &projection, &url, id, &warnings, cancel)?;
    check(cancel)?;
    let project = Project::open(&bytes)
        .map_err(|e| format!("Не удалось открыть подготовленную клавиатурную партию: {e}"))?;
    verify(&project, sequence, &projection)?;
    check(cancel)?;
    let name = format!("online-sequencer-{id}.autoplay");
    let snapshot = project_file::encode_layers(&project, [None, None], 0, &name)?;
    drop(project);
    check(cancel)?;
    let (loaded, layers, active) = project_file::decode_layers(&snapshot)?;
    if active != 0
        || layers.iter().any(Option::is_some)
        || loaded.name != name
        || loaded.project.bytes() != bytes
    {
        return Err(INVALID.into());
    }
    verify(&loaded.project, sequence, &projection)?;
    let recovered = original(&loaded.project)?
        .ok_or("В переносимом проекте отсутствует исходный .sequence.")?;
    if recovered.url != url
        || recovered.bytes.as_ref() != sequence.original.as_ref()
        || recovered.sha256 != project_file::sha256(&sequence.original)
    {
        return Err("Исходный .sequence не прошёл проверку переносимого проекта.".into());
    }
    check(cancel)?;
    Ok(Prepared {
        project: loaded.project,
        snapshot,
        native_notes: sequence.notes.len(),
        keyboard_notes: projection.notes.len(),
        octave_offset: projection.octave,
        warnings,
    })
}

fn verify(
    project: &Project,
    source: &Sequence,
    projection: &projection::Projection,
) -> Result<(), String> {
    let sheet = project.sheet().ok_or(INVALID)?;
    if sheet.notes != projection.notes
        || sheet.notes.iter().zip(&projection.notes).any(|(a, b)| {
            a.start_ms.to_bits() != b.start_ms.to_bits()
                || a.duration_ms.to_bits() != b.duration_ms.to_bits()
        })
        || sheet.duration_ms.to_bits() != projection.duration_ms.to_bits()
        || sheet.events.len() != source.events.len()
        || project.song().notes.len() != projection.notes.len()
        || sheet.events.iter().zip(&source.events).any(|(a, b)| {
            a.time_ms.to_bits() != b.time_ms.to_bits()
                || a.status != b.status
                || a.data1 != b.data1
                || a.data2 != b.data2
                || a.track_index != -1
        })
    {
        return Err(INVALID.into());
    }
    Ok(())
}

/// Read the immutable source attachment, independently of subsequent keyboard
/// edits. The digest checks integrity, not the site's authorship or ownership.
pub(crate) fn original(project: &Project) -> Result<Option<Original>, String> {
    archive::original(project)
}
