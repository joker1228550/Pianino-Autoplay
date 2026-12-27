//! Render one archived channel-message stream as a new, playable SMF 0.
//! The archive has absolute times and MIDI data, with no original beat map,
//! conductor track or SMF chunks. Neither keyboard edits nor workspace track
//! presets change these messages. The archived document stays intact.
//!
//! A single track preserves cross-track order at simultaneous events. When
//! source track IDs exist, one optional sequencer-specific meta-event keeps
//! those IDs alongside the standard MIDI messages. Players can skip it.

use crate::{
    MAX_EVENTS, Project,
    legacy::{self, Event, json::reader::Reader},
    project_file,
};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

pub const CANCELLED: &str = "Подготовка MIDI архивного потока отменена";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    /// The document's active channel arrangement, on its stored clock.
    MidiEvents,
    /// The independently archived MusicWorkspace.SourceData stream.
    SourceData,
}

fn events(project: &Project, stream: Stream) -> &[Event] {
    let Some(sheet) = project.sheet() else {
        return &[];
    };
    match stream {
        Stream::MidiEvents => &sheet.events,
        Stream::SourceData => sheet
            .workspace
            .as_ref()
            .map_or(&[], |w| w.source_events.as_slice()),
    }
}

/// Number of stored channel messages. Zero means this source is unavailable.
pub fn count(project: &Project, stream: Stream) -> usize {
    events(project, stream).len()
}

// Parsed.duration_ms describes the keyboard after speed scaling, and can
// differ from the raw DurationMs even when the last channel message is early.
// Re-read only the archived document. No filename in it is ever followed.
fn duration(project: &Project, stream: Stream) -> Result<f64, &'static str> {
    if stream == Stream::SourceData {
        return project
            .sheet()
            .and_then(|s| s.workspace.as_ref())
            .map(|w| w.source_duration_ms)
            .ok_or("Нет MusicWorkspace.SourceData");
    }
    let decoded = legacy::unicode(project.bytes())?;
    let (_, body) = decoded
        .split_once(['\r', '\n'])
        .ok_or("Нет заголовка документа")?;
    let mut reader = Reader::new(body);
    let mut ms = 0.;
    reader.object(&["DurationMs"], |r, key| {
        if key == "DurationMs" {
            ms = r.real()?;
            Ok(())
        } else {
            r.skip(1)
        }
    })?;
    reader.finish()?;
    Ok(ms)
}

const PPQ: u16 = 25_000;
const CLOCK: &[u8] = &[0, 0xff, 0x51, 3, 0x07, 0xa1, 0x20]; // 500000 us/quarter

/// Our mapped archival stream uses ticks to encode elapsed milliseconds.
/// Require both the canonical clock and the validated track map. A matching
/// division by itself says nothing about a regular MIDI file's beat grid.
pub fn uses_archive_clock(project: &Project) -> bool {
    let song = project.original();
    song.format == 0
        && song.ppq == PPQ
        && project
            .bytes()
            .get(22..)
            .and_then(|b| b.strip_prefix(CLOCK))
            .is_some_and(|b| b.starts_with(&[0, 0xff, 0x7f]))
        && project.catalog().is_ok_and(|c| c.mapped)
}
const MAX_DELTA: u64 = (1 << 28) - 1;
const DAY: f64 = 86_400_000.;
const INVALID: &str = "Повреждены время или данные MIDI-сообщения";

// At 500000 microseconds per quarter this is exactly 20 us per tick.
// Round absolute positions independently so the error never accumulates.
fn tick(ms: f64) -> u64 {
    (ms * 1000. / 20.).round() as u64
}

fn vlq(out: &mut Vec<u8>, n: u64) {
    debug_assert!(n <= MAX_DELTA);
    for shift in [21, 14, 7] {
        if n >= 1 << shift {
            out.push(0x80 | ((n >> shift) as u8 & 0x7f));
        }
    }
    out.push(n as u8 & 0x7f);
}

fn delta(out: &mut Vec<u8>, mut ticks: u64) {
    while ticks > MAX_DELTA {
        vlq(out, MAX_DELTA);
        out.extend([0xff, 0x01, 0]); // Empty text splits a very long silent interval.
        ticks -= MAX_DELTA;
    }
    vlq(out, ticks);
}

pub(crate) fn smf(messages: &[Event], end_ms: f64, tracks: bool) -> Result<Vec<u8>, &'static str> {
    smf_cancellable(messages, end_ms, tracks, &|| false)
}

fn checkpoint(cancel: &impl Fn() -> bool) -> Result<(), &'static str> {
    if cancel() { Err(CANCELLED) } else { Ok(()) }
}

fn smf_cancellable(
    messages: &[Event],
    end_ms: f64,
    tracks: bool,
    cancel: &impl Fn() -> bool,
) -> Result<Vec<u8>, &'static str> {
    checkpoint(cancel)?;
    if messages.is_empty() || messages.len() > MAX_EVENTS || !(0.0..=DAY).contains(&end_ms) {
        return Err(INVALID);
    }
    let mut bytes = Vec::with_capacity(40 + messages.len() * 6);
    bytes.extend(b"MThd\0\0\0\x06\0\0\0\x01");
    bytes.extend(PPQ.to_be_bytes());
    bytes.extend(b"MTrk\0\0\0\0");
    bytes.extend(CLOCK);
    if tracks || messages.iter().any(|e| e.track_index != -1) {
        // Non-commercial ID, schema and two 7-bit bytes (MSB first) per
        // channel event, in order. Zero means unspecified, n+1 means track n.
        let tag = b"\x7dPNTR01";
        bytes.extend([0, 0xff, 0x7f]);
        vlq(&mut bytes, (tag.len() + 2 * messages.len()) as u64);
        bytes.extend(tag);
        for event in messages {
            checkpoint(cancel)?;
            if !(-1..=9999).contains(&event.track_index) {
                return Err(INVALID);
            }
            let code = event.track_index + 1;
            bytes.extend([(code >> 7) as u8, (code & 127) as u8]);
        }
    }
    let mut last_ms = 0.;
    let mut cursor = 0;
    for e in messages {
        checkpoint(cancel)?;
        let one = matches!(e.status >> 4, 12 | 13);
        if !(last_ms..=DAY).contains(&e.time_ms)
            || e.time_ms > end_ms + 0.001
            || !(0x80..=0xef).contains(&e.status)
            || e.data1 > 127
            || e.data2 > 127
            || (one && e.data2 != 0)
        {
            return Err(INVALID);
        }
        let at = tick(e.time_ms);
        delta(&mut bytes, at - cursor);
        bytes.extend([e.status, e.data1]);
        if !one {
            bytes.push(e.data2);
        }
        cursor = at;
        last_ms = e.time_ms;
    }
    // Legacy documents allow the last event to exceed DurationMs by 1 us.
    delta(&mut bytes, tick(end_ms).saturating_sub(cursor));
    bytes.extend([0xff, 0x2f, 0]);
    let size = (bytes.len() - 22) as u32;
    bytes[18..22].copy_from_slice(&size.to_be_bytes());

    checkpoint(cancel)?;
    // Use the same structural and pairing policy as Project::new. Refuse
    // orphan releases and missing ends instead of manufacturing MIDI data.
    crate::parse(&bytes).map_err(|error| match error.reason {
        "note off without note on" => "В MIDI-потоке есть отпускание без нажатия",
        "unterminated note" => "В MIDI-потоке есть нота без отпускания",
        _ => "Поток не проходит проверку формата и ограничений MIDI",
    })?;
    checkpoint(cancel)?;
    Ok(bytes)
}

/// Return a newly encoded Standard MIDI File for one archived stream.
/// No channel filtering, transposition, remapping or playback speed is applied.
pub fn encode(project: &Project, stream: Stream) -> Result<Vec<u8>, String> {
    encode_cancellable(project, stream, &AtomicBool::new(false))
}

/// The same immutable encoding, with cancellation before source decoding,
/// during channel/track-map writing and around final format validation.
pub fn encode_cancellable(
    project: &Project,
    stream: Stream,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, String> {
    let cancelled = || cancel.load(Ordering::Acquire);
    checkpoint(&cancelled)?;
    let messages = events(project, stream);
    if messages.is_empty() {
        return Err(match stream {
            Stream::MidiEvents => "В документе нет MIDI-событий MidiEvents",
            Stream::SourceData => "В документе нет исходного потока MusicWorkspace.SourceData",
        }
        .into());
    }
    let end = duration(project, stream)?;
    checkpoint(&cancelled)?;
    smf_cancellable(messages, end, false, &cancelled).map_err(Into::into)
}

/// A working copy for the track editor. Include the track map even when
/// only the channel fallback was stored. Normal MIDI export is unchanged.
pub fn encode_tracks(project: &Project, stream: Stream) -> Result<Vec<u8>, String> {
    smf(events(project, stream), duration(project, stream)?, true).map_err(Into::into)
}

/// Write a verified .mid at a new path, without replacing an existing file.
pub fn save(path: &Path, project: &Project, stream: Stream) -> Result<(), String> {
    let bytes = encode(project, stream)?;
    project_file::publish(path, &bytes, None).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn cancellation_during_stream_encoding_never_returns_partial_midi() {
        let messages = [
            Event {
                time_ms: 0.,
                status: 0x90,
                data1: 60,
                data2: 70,
                track_index: 3,
            },
            Event {
                time_ms: 100.,
                status: 0x80,
                data1: 60,
                data2: 17,
                track_index: 3,
            },
        ];
        let calls = Cell::new(0);
        let expected = smf_cancellable(&messages, 120., false, &|| {
            calls.set(calls.get() + 1);
            false
        })
        .unwrap();
        assert_eq!(expected, smf(&messages, 120., false).unwrap());
        let total = calls.get();
        assert!(total >= 7);
        for stop in 1..=total {
            calls.set(0);
            assert_eq!(
                smf_cancellable(&messages, 120., false, &|| {
                    calls.set(calls.get() + 1);
                    calls.get() == stop
                }),
                Err(CANCELLED)
            );
            assert_eq!(calls.get(), stop);
        }
    }
}
