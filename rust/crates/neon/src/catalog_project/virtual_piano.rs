//! Text sheets use the existing historical SongDocument keyboard compiler.
//! They have no native MIDI clock: the stored delays are explicit estimates.
use super::{INVALID, Prepared, TOO_LARGE, check, codec::Json, original};
use pianino_midi::{Project, project_file};
use pianino_neon::catalog_virtual::Material;
use pianino_neon::{catalog::SourceId, catalog_virtual};
use std::{fmt::Write, sync::atomic::AtomicBool};

pub(crate) fn prepare(source: &Material, cancel: &AtomicBool) -> Result<Prepared, String> {
    prepare_with_conversion(source, cancel).map(|(prepared, _)| prepared)
}

pub(super) fn prepare_with_conversion(
    source: &Material,
    cancel: &AtomicBool,
) -> Result<(Prepared, catalog_virtual::Converted), String> {
    check(cancel)?;
    for url in [&source.requested_url, &source.url] {
        if SourceId::VirtualPiano.page_url(url)? != *url {
            return Err("Нужна каноническая ссылка на страницу Virtual Piano.".into());
        }
    }
    if source.bytes.is_empty() || source.bytes.len() > catalog_virtual::MAX_BYTES {
        return Err("Исходная страница Virtual Piano пуста или превышает 6 МБ.".into());
    }
    let converted = catalog_virtual::convert(
        &source.raw_notation,
        source.difficulty.as_deref(),
        source.recommended_time_ms,
        source.sheet_tempo,
        cancel,
    )
    .map_err(|e| e.to_string())?;
    let mut warnings = vec![
        "Тайминги буквенных нот Virtual Piano приблизительные: индивидуальные длительности нот на странице не заданы.".into(),
        format!(
            "{} · обычный шаг {} мс, быстрый {} мс; паузы {}/{}/{} мс.",
            converted.delay_source, converted.normal_ms, converted.fast_ms,
            converted.short_ms, converted.long_ms, converted.extended_ms
        ),
    ];
    if !converted.speed_suggestion_applied {
        warnings.push(catalog_virtual::DEFAULT_WARNING.into());
    }
    if source.requested_url != source.url {
        warnings.push(format!("Страница перенесена: {}", source.url));
    }
    if converted.stats.skipped != 0 {
        warnings.push(format!(
            "При преобразовании пропущено посторонних символов: {}.",
            converted.stats.skipped
        ));
    }
    let slug = source
        .url
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .ok_or(INVALID)?;
    let name = format!("virtual-piano-{slug}.autoplay");
    let mut out = Json {
        text: String::new(),
    };
    out.raw("Version: 3.2\n{\"Format\":\"3.2\",\"Notes\":")?;
    out.quoted(&converted.notation)?;
    write!(out, ",\"NormalDelayMs\":{},\"FastDelayMs\":{},\"SingleKeyHoldMs\":25,\"ChordInternalDelayMs\":8,\"MaxNotesPerBurst\":5,\"BurstGapMs\":15,\"Delays\":[{{\"Character\":\";\",\"Milliseconds\":{}}},{{\"Character\":\":\",\"Milliseconds\":{}}},{{\"Character\":\",\",\"Milliseconds\":{}}}],\"Mappings\":[],\"TimingReferenceNormalMs\":{},\"TimedNotes\":[],\"MidiEvents\":[],\"DurationMs\":0,\"KeyboardSkippedNoteCount\":0,\"KeyboardOctaveOffset\":0,\"KeyboardAdaptationVersion\":0,\"MidiImportWarnings\":[",
        converted.normal_ms, converted.fast_ms, converted.short_ms, converted.long_ms,
        converted.extended_ms, converted.normal_ms).map_err(|_| TOO_LARGE)?;
    for (i, warning) in warnings.iter().enumerate() {
        if i != 0 {
            out.raw(",")?;
        }
        out.quoted(warning)?;
    }
    out.raw("],\"MusicWorkspace\":null,\"ExecutionProfile\":null,\"MajesticSustain\":null,\"PianinoVirtualPiano\":{\"Version\":1,\"Timing\":\"estimated\",\"RequestedUrl\":")?;
    out.quoted(&source.requested_url)?;
    for (key, value) in [
        ("Title", source.title.as_deref()),
        ("Artist", source.artist.as_deref()),
        ("Difficulty", source.difficulty.as_deref()),
    ] {
        out.raw(",")?;
        out.quoted(key)?;
        out.raw(":")?;
        if let Some(value) = value {
            out.quoted(value)?;
        } else {
            out.raw("null")?;
        }
    }
    out.raw(",\"RawNotation\":")?;
    out.quoted(&source.raw_notation)?;
    out.raw("},\"PianinoCatalogSource\":{\"Version\":1,\"Provider\":\"virtual-piano\",\"Url\":")?;
    out.quoted(&source.url)?;
    out.raw(",\"Sha256\":\"")?;
    let digest = project_file::sha256(&source.bytes);
    for byte in digest {
        write!(out, "{byte:02x}").map_err(|_| TOO_LARGE)?;
    }
    out.raw("\",\"Data\":")?;
    out.base64(&source.bytes, cancel)?;
    out.raw("}}\n")?;
    check(cancel)?;
    let project = Project::open(out.text.as_bytes())
        .map_err(|e| format!("Не удалось подготовить буквенные ноты Virtual Piano: {e}"))?;
    let sheet = project.sheet().ok_or(INVALID)?;
    if sheet.notes.is_empty() || !sheet.events.is_empty() {
        return Err(INVALID.into());
    }
    check(cancel)?;
    let snapshot = project_file::encode_layers(&project, [None, None], 0, &name)?;
    check(cancel)?;
    let (loaded, layers, active) = project_file::decode_layers(&snapshot)?;
    let recovered = original(&loaded.project)?.ok_or(INVALID)?;
    let reopened = loaded.project.sheet().ok_or(INVALID)?;
    if loaded.name != name
        || active != 0
        || layers.iter().any(Option::is_some)
        || loaded.project.bytes() != project.bytes()
        || reopened.notes != sheet.notes
        || reopened.duration_ms.to_bits() != sheet.duration_ms.to_bits()
        || !reopened.events.is_empty()
        || recovered.provider != SourceId::VirtualPiano
        || recovered.url != source.url
        || recovered.sha256 != digest
        || recovered.bytes.as_ref() != source.bytes.as_ref()
    {
        return Err(INVALID.into());
    }
    check(cancel)?;
    let notes = reopened.notes.len();
    Ok((
        Prepared {
            project: loaded.project,
            snapshot,
            native_notes: notes,
            keyboard_notes: notes,
            octave_offset: 0,
            warnings,
        },
        converted,
    ))
}

#[cfg(test)]
#[path = "virtual_piano_tests.rs"]
mod tests;
