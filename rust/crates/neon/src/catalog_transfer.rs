//! Reconstruct editor recommendations from the immutable, prepared VP card.
//! Call from a worker: HTML parsing, project decoding and bounded rebuilding
//! are deliberately separate from the UI owner's final revision check.
use crate::catalog_project::{Prepared, original, prepare_virtual_piano_with_conversion};
use crate::catalog_virtual_fetch;
use pianino_midi::project_file;
use pianino_neon::{catalog::SourceId, catalog_virtual::Converted};
use std::sync::atomic::{AtomicBool, Ordering};

// The catalog's JSON compiler admits at most 32 MiB, plus its project header.
// A larger archive is not an alternate source for this single-card operation.
const MAX_SNAPSHOT: usize = 32 * 1024 * 1024 + 1024;
const MISMATCH: &str =
    "Карточка Virtual Piano изменилась. Подготовьте материал и откройте перенос заново.";

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err("Подготовка переноса отменена.".into())
    } else {
        Ok(())
    }
}

pub(crate) fn virtual_proposal(
    prepared: &Prepared,
    requested_url: &str,
    original_digest: [u8; 32],
    cancel: &AtomicBool,
) -> Result<Converted, String> {
    check(cancel)?;
    if SourceId::VirtualPiano.page_url(requested_url)? != requested_url {
        return Err("Для переноса нужна выбранная карточка Virtual Piano.".into());
    }
    if prepared.snapshot.is_empty() || prepared.snapshot.len() > MAX_SNAPSHOT {
        return Err("Подготовленная карточка превышает допустимый размер.".into());
    }
    let (loaded, layers, active) = project_file::decode_layers(&prepared.snapshot)?;
    check(cancel)?;
    if active != 0
        || layers.iter().any(Option::is_some)
        || !loaded.project.edits().is_empty()
        || !prepared.project.edits().is_empty()
        || loaded.project.bytes() != prepared.project.bytes()
    {
        return Err(MISMATCH.into());
    }
    let source = original(&loaded.project)?.ok_or(MISMATCH)?;
    if source.provider != SourceId::VirtualPiano || source.sha256 != original_digest {
        return Err(MISMATCH.into());
    }
    // Do not trust copied Converted fields, a warning string or an internally
    // consistent project hash. Reparse the saved HTML using its captured URL,
    // including the original request URL when the provider redirected it.
    let material = catalog_virtual_fetch::parse(source.bytes, requested_url, &source.url, cancel)?;
    drop(loaded);
    let (rebuilt, converted) = prepare_virtual_piano_with_conversion(&material, cancel)?;
    if rebuilt.snapshot != prepared.snapshot
        || rebuilt.native_notes != prepared.native_notes
        || rebuilt.keyboard_notes != prepared.keyboard_notes
        || rebuilt.octave_offset != prepared.octave_offset
    {
        return Err(MISMATCH.into());
    }
    check(cancel)?;
    // Executable defaults remain explicitly marked as not suggested. The
    // editor proposal decides which recommendations its captured rules allow.
    Ok(converted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_neon::catalog_virtual;
    use std::sync::Arc;

    const HTML: &[u8] =
        include_bytes!("catalog_virtual_fetch/fixtures/virtual-piano-fixture-vp-two.html");
    const URL: &str = "https://virtualpiano.net/music-sheet/fixture-vp-two/";
    const BEFORE: &str = "https://virtualpiano.net/music-sheet/before-redirect/";

    fn card(bytes: &[u8], requested: &str) -> (catalog_virtual::Material, Prepared) {
        let material =
            catalog_virtual_fetch::parse(Arc::from(bytes), requested, URL, &AtomicBool::new(false))
                .unwrap();
        let prepared =
            crate::catalog_project::prepare_virtual_piano(&material, &AtomicBool::new(false))
                .unwrap();
        (material, prepared)
    }

    #[test]
    fn recommendations_match_reparsed_html_and_captured_redirect() {
        for requested in [URL, BEFORE] {
            let (material, prepared) = card(HTML, requested);
            let expected = catalog_virtual::convert(
                &material.raw_notation,
                material.difficulty.as_deref(),
                material.recommended_time_ms,
                material.sheet_tempo,
                &AtomicBool::new(false),
            )
            .unwrap();
            let actual = virtual_proposal(
                &prepared,
                requested,
                project_file::sha256(HTML),
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(actual, expected);
            assert!(actual.speed_suggestion_applied);
            assert_eq!((actual.normal_ms, actual.fast_ms), (500, 250));
        }
    }

    #[test]
    fn wrong_digest_request_or_provider_cannot_reuse_a_ready_card() {
        let (_, prepared) = card(HTML, URL);
        let before = prepared.snapshot.clone();
        let digest = project_file::sha256(HTML);
        for (url, hash) in [
            (URL, [0; 32]),
            (BEFORE, digest),
            ("https://onlinesequencer.net/123", digest),
        ] {
            assert!(virtual_proposal(&prepared, url, hash, &AtomicBool::new(false)).is_err());
        }
        assert_eq!(prepared.snapshot, before);
    }

    #[test]
    fn copied_timing_or_notation_cannot_override_the_original_html() {
        for replace_text in [false, true] {
            let (mut material, _) = card(HTML, URL);
            if replace_text {
                material.raw_notation = "q w e".into();
            } else {
                material.sheet_tempo = Some(777);
            }
            let prepared =
                crate::catalog_project::prepare_virtual_piano(&material, &AtomicBool::new(false))
                    .unwrap();
            assert!(
                virtual_proposal(
                    &prepared,
                    URL,
                    project_file::sha256(HTML),
                    &AtomicBool::new(false),
                )
                .is_err()
            );
        }
    }

    #[test]
    fn changed_snapshot_or_project_and_cancellation_preserve_the_source() {
        let (_, mut prepared) = card(HTML, URL);
        let digest = project_file::sha256(HTML);
        assert!(virtual_proposal(&prepared, URL, digest, &AtomicBool::new(true)).is_err());
        let at = prepared.snapshot.len() - 1;
        prepared.snapshot[at] ^= 1;
        assert!(virtual_proposal(&prepared, URL, digest, &AtomicBool::new(false)).is_err());
        prepared.snapshot[at] ^= 1;
        let (_, other) = card(HTML, BEFORE);
        prepared.project = other.project;
        assert!(virtual_proposal(&prepared, URL, digest, &AtomicBool::new(false)).is_err());
    }

    #[test]
    fn no_metadata_keeps_defaults_distinct_from_recommendations() {
        let html = std::str::from_utf8(HTML)
            .unwrap()
            .replace("<p>This is an Easy song.</p>", "")
            .replace("<span id=\"tempo\">120</span>", "");
        let (_, prepared) = card(html.as_bytes(), URL);
        let actual = virtual_proposal(
            &prepared,
            URL,
            project_file::sha256(html.as_bytes()),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(!actual.speed_suggestion_applied);
        assert_eq!(actual.bpm, 0);
        assert_eq!((actual.normal_ms, actual.fast_ms), (200, 100));
    }
}
