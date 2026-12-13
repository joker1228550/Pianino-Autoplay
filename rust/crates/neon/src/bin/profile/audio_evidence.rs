//! Explicitly selected old game-audio take, read-only triage and a separate
//! private-attachment export domain. Never start recording or analysis.
//! A valid legacy WAV binding does not authenticate a legacy heard.mid.
use super::{
    destination, first_start, hex, probe, publication, recognition_status, revision_check,
};
use crate::{State, bundle, checked_path, state, verify};
use pianino_midi::{legacy::JsonReader, project_file::sha256};
use std::{collections::BTreeMap, fmt::Write as _, fs, path::Path};

const BAD: &str = "Звуковая проверка изменена, недоступна или не подтверждена.";
const WAV_LIMIT: u64 = 128 * 1024 * 1024;
const MIDI_LIMIT: u64 = 32 * 1024 * 1024;
const JSON_LIMIT: u64 = 16 * 1024 * 1024;
const ZIP_LIMIT: u64 = 32 * 1024 * 1024 + 4096;
const MARKER: &str = "audio-evidence.manifest";
const ZIP: &str = "audio-evidence.zip";
type Result<T> = std::result::Result<T, String>;
type Files = BTreeMap<String, Vec<u8>>;

enum Observation {
    Missing,
    Unavailable,
    Bytes(Vec<u8>),
}
impl Observation {
    fn read(path: &Path, limit: u64) -> Self {
        match state(path) {
            State::Missing => Self::Missing,
            State::File(size) if size <= limit => {
                verify::read_stable_limited(&probe(path.to_owned(), "audio-evidence"), limit)
                    .map_or(Self::Unavailable, Self::Bytes)
            }
            _ => Self::Unavailable,
        }
    }
    fn bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            _ => None,
        }
    }
    fn label(&self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Unavailable => "busy-or-unavailable",
            Self::Bytes(_) => "read",
        }
    }
    fn bind(&self, frame: &mut Vec<u8>) {
        match self {
            Self::Missing => frame.push(0),
            Self::Unavailable => frame.push(1),
            Self::Bytes(bytes) => {
                frame.push(2);
                frame.extend(sha256(bytes));
            }
        }
    }
}

#[derive(Default)]
struct Take {
    analysis: String,
    engine: String,
    audio_bytes: u64,
    audio_hash: Option<[u8; 32]>,
    duration_ms: Option<f64>,
    process_isolated: bool,
    partial: bool,
    discontinuities: u64,
    clipped: f64,
    trace_truncated: bool,
    sent_attacks: u64,
    trace_rows: usize,
    details: Option<Packets>,
}

#[derive(Default)]
struct Packets {
    frames: u64,
    count: u64,
    inserted: u64,
    overlap: u64,
    timestamp_errors: u64,
    truncated: u64,
    limit: bool,
}

fn integer(reader: &mut JsonReader<'_>, limit: u64) -> std::result::Result<u64, &'static str> {
    let n: u64 = reader.number()?.parse().map_err(|_| BAD)?;
    if n > limit {
        return Err(BAD);
    }
    Ok(n)
}

fn take(bytes: &[u8], id: &str) -> std::result::Result<Take, &'static str> {
    let mut value = Take::default();
    let mut reader = JsonReader::new(recognition_status::text(bytes)?);
    reader.object(
        &[
            "Schema",
            "Id",
            "State",
            "AnalysisEngine",
            "AudioBytes",
            "AudioSha256",
            "Capture",
            "SentNotes",
        ],
        |r, field| {
            match field {
                "Schema" if r.number()? == "1" => (),
                "Schema" => return Err(BAD),
                "Id" if r.string()?.eq_ignore_ascii_case(id) => (),
                "Id" => return Err(BAD),
                "State" => {
                    value.analysis = r.string()?.into_owned();
                    if !matches!(
                        value.analysis.as_str(),
                        "captured" | "analyzing" | "interrupted" | "failed" | "completed"
                    ) {
                        return Err(BAD);
                    }
                }
                "AnalysisEngine" => {
                    value.engine = r.string()?.into_owned();
                    if !matches!(value.engine.as_str(), "basic-pitch" | "dettato") {
                        return Err(BAD);
                    }
                }
                "AudioBytes" => value.audio_bytes = integer(r, WAV_LIMIT)?,
                "AudioSha256" => {
                    if !r.null() {
                        let hash = r.string()?;
                        if !hash.is_empty() {
                            value.audio_hash = Some(revision_check::hash(&hash)?);
                        }
                    }
                }
                "Capture" => {
                    if !r.null() {
                        r.object(
                            &[
                                "CapturedDurationMs",
                                "ProcessIsolated",
                                "Discontinuities",
                                "ClippedFraction",
                                "PartialCapture",
                            ],
                            |r, field| {
                                match field {
                                    "CapturedDurationMs" => {
                                        let n = r.real()?;
                                        if !(0.0..=91_000.0).contains(&n) {
                                            return Err(BAD);
                                        }
                                        value.duration_ms = Some(n);
                                    }
                                    "ProcessIsolated" => value.process_isolated = r.boolean()?,
                                    "Discontinuities" => {
                                        value.discontinuities = integer(r, 10_000_000)?
                                    }
                                    "ClippedFraction" => {
                                        value.clipped = r.real()?;
                                        if !(0.0..=1.0).contains(&value.clipped) {
                                            return Err(BAD);
                                        }
                                    }
                                    "PartialCapture" => value.partial = r.boolean()?,
                                    "TraceTruncated" => value.trace_truncated = r.boolean()?,
                                    "TotalSentAttacks" => {
                                        value.sent_attacks = integer(r, 10_000_000)?
                                    }
                                    _ => r.skip(0)?,
                                }
                                Ok(())
                            },
                        )?;
                    }
                }
                "CaptureDetails" => {
                    if !r.null() {
                        let mut packets = Packets::default();
                        r.object(&["Schema", "FramesWritten"], |r, field| {
                            match field {
                                "Schema" if r.string()? == "pianino-game-audio-capture3173-v1" => {
                                    ()
                                }
                                "Schema" => return Err(BAD),
                                "FramesWritten" => packets.frames = integer(r, 4_013_100)?,
                                "PacketCount" => packets.count = integer(r, 10_000_000)?,
                                "InsertedSilenceFrames" => {
                                    packets.inserted = integer(r, 4_013_100)?
                                }
                                "TrimmedOverlapFrames" => {
                                    packets.overlap = integer(r, 100_000_000)?
                                }
                                "TimestampErrors" => {
                                    packets.timestamp_errors = integer(r, 10_000_000)?
                                }
                                "TruncatedTailFrames" => packets.truncated = integer(r, 4_013_100)?,
                                "LimitReached" => packets.limit = r.boolean()?,
                                _ => r.skip(0)?,
                            }
                            Ok(())
                        })?;
                        value.details = Some(packets);
                    }
                }
                "SentNotes" => r.array(|r| {
                    value.trace_rows += 1;
                    if value.trace_rows > 16384 {
                        return Err(BAD);
                    }
                    r.object(&[], |r, _| r.skip(0))
                })?,
                // Error, Source, process ID/name, path, raw notes and the
                // entire old comparison are not emitted or used as authority.
                _ => r.skip(0)?,
            }
            Ok(())
        },
    )?;
    reader.finish()?;
    Ok(value)
}

struct Wave {
    frames: usize,
    leading: usize,
    trailing: usize,
    peak: u32,
    clipped: u64,
}

fn wave(bytes: &[u8]) -> std::result::Result<Wave, &'static str> {
    if bytes.len() < 44 || bytes[..44].iter().all(|&b| b == 0) {
        return Err("unfinalized");
    }
    let u32_at = |i| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    let u16_at = |i| u16::from_le_bytes(bytes[i..i + 2].try_into().unwrap());
    // The pinned GameAudioWaveWriter3173 emits this exact canonical PCM
    // format. Other RIFF formats are not silently accepted as its capture.
    if &bytes[..4] != b"RIFF"
        || &bytes[8..16] != b"WAVEfmt "
        || u32_at(16) != 16
        || u16_at(20) != 1
        || u16_at(22) != 2
        || u32_at(24) != 44100
        || u32_at(28) != 176400
        || u16_at(32) != 4
        || u16_at(34) != 16
        || &bytes[36..40] != b"data"
    {
        return Err("unsupported-or-corrupt");
    }
    let body = &bytes[44..];
    if u32_at(4) as usize != bytes.len() - 8
        || u32_at(40) as usize != body.len()
        || body.len() % 4 != 0
        || body.len() / 4 > 4_013_100
    {
        return Err("truncated-or-corrupt");
    }
    let mut first = None;
    let mut last = 0;
    let mut peak = 0;
    let mut clipped = 0;
    for (i, frame) in body.chunks_exact(4).enumerate() {
        let a = i32::from(i16::from_le_bytes([frame[0], frame[1]])).unsigned_abs();
        let b = i32::from(i16::from_le_bytes([frame[2], frame[3]])).unsigned_abs();
        let level = a.max(b);
        peak = peak.max(level);
        clipped += u64::from(a >= 32605) + u64::from(b >= 32605);
        if level != 0 {
            first.get_or_insert(i);
            last = i;
        }
    }
    let frames = body.len() / 4;
    Ok(Wave {
        frames,
        leading: first.unwrap_or(frames),
        trailing: first.map_or(frames, |_| frames - 1 - last),
        peak,
        clipped,
    })
}

struct Inspection {
    report: String,
    audio: Observation,
    midi: Observation,
    wav_allowed: bool,
    midi_allowed: bool,
    binding: Vec<u8>,
}

impl Inspection {
    fn load(root: &Path) -> Result<Self> {
        checked_path(root)?;
        let guard = destination::Directory::acquire(root)?;
        let id = root
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(BAD)?
            .to_ascii_lowercase();
        if !recognition_status::guid(&id) {
            return Err(
                "Укажите отдельную папку звуковой проверки GUID, а не весь профиль.".into(),
            );
        }
        let metadata = Observation::read(&root.join("take.json"), JSON_LIMIT);
        let audio = Observation::read(&root.join("capture.wav"), WAV_LIMIT);
        let midi = Observation::read(&root.join("heard.mid"), MIDI_LIMIT);
        guard.check()?;
        let info = metadata.bytes().and_then(|b| take(b, &id).ok());
        let parsed = audio.bytes().map(wave);
        let bound = info.as_ref().zip(audio.bytes()).is_some_and(|(t, bytes)| {
            t.audio_bytes == bytes.len() as u64 && t.audio_hash == Some(sha256(bytes))
        });
        let matching_frames = info
            .as_ref()
            .zip(parsed.as_ref())
            .is_some_and(|(t, parsed)| {
                parsed.as_ref().is_ok_and(|w| {
                    t.duration_ms.is_some()
                        && t.details
                            .as_ref()
                            .is_none_or(|d| d.frames == w.frames as u64)
                })
            });
        let wav_allowed = bound && matching_frames;
        let midi_notes = midi
            .bytes()
            .and_then(|b| pianino_midi::parse(b).ok())
            .map(|s| s.notes.len());
        let completed = info.as_ref().is_some_and(|t| t.analysis == "completed");
        let midi_allowed = wav_allowed && completed && midi_notes.is_some_and(|n| n > 0);
        let mut report = String::from(
            "PIANINO-LEGACY-AUDIO-EVIDENCE-1\norigin=explicit-legacy-take\nlive-capture=not-observed\n",
        );
        writeln!(
            report,
            "metadata={}",
            if info.is_some() {
                "parsed-summary-only"
            } else if metadata.bytes().is_some() {
                "needs-review"
            } else {
                metadata.label()
            }
        )
        .unwrap();
        if let Some(t) = &info {
            writeln!(report,
                "analysis-recorded={}\nengine={}\nprocess-isolated={}\npartial-capture={}\ndiscontinuities={}\nreported-clipped-fraction={:.6}\ntrace-truncated={}\nsent-attacks={}\ntrace-rows={}",
                t.analysis, t.engine, t.process_isolated, t.partial, t.discontinuities, t.clipped, t.trace_truncated, t.sent_attacks, t.trace_rows).unwrap();
            if let Some(ms) = t.duration_ms {
                writeln!(report, "reported-duration-ms={ms:.3}").unwrap();
            }
            if let Some(d) = &t.details {
                writeln!(report, "recorded-packets={}\nrecorded-inserted-silence={}\nrecorded-trimmed-overlap={}\nrecorded-timestamp-errors={}\nrecorded-truncated-tail={}\nrecorded-limit-reached={}",
                    d.count,d.inserted,d.overlap,d.timestamp_errors,d.truncated,d.limit).unwrap();
            }
        }
        match parsed {
            Some(Ok(w)) => {
                writeln!(report, "wave=finalized-pcm16-stereo-44100\nframes={}\nleading-zero-frames={}\ntrailing-zero-frames={}\npeak-pcm={}\nclipped-samples={}",
                    w.frames, w.leading, w.trailing, w.peak, w.clipped).unwrap();
            }
            Some(Err(reason)) => writeln!(report, "wave={reason}").unwrap(),
            None => writeln!(report, "wave={}", audio.label()).unwrap(),
        }
        writeln!(report, "audio-binding={}\nmidi={}\nmidi-binding=not-authenticated-by-legacy-format\nwrites=none\n",
            if wav_allowed { "verified" } else { "not-verified" },
            if midi_notes.is_some() {
                if midi_allowed { "structurally-valid-unverified-result" } else { "stale-or-unbound" }
            } else if midi.bytes().is_some() { "invalid" } else { midi.label() }).unwrap();
        if let Some(n) = midi_notes {
            writeln!(report, "midi-notes={n}").unwrap();
        }
        let mut binding = Vec::new();
        for item in [&metadata, &audio, &midi] {
            item.bind(&mut binding);
        }
        Ok(Self {
            report,
            audio,
            midi,
            wav_allowed,
            midi_allowed,
            binding,
        })
    }
}

pub(super) fn inspect(root: &Path) -> Result<()> {
    print!("{}", Inspection::load(root)?.report);
    Ok(())
}

fn manifest(files: &Files) -> Vec<u8> {
    let mut text =
        String::from("PIANINO-EXPLICIT-AUDIO-EVIDENCE-1\nnetwork=none\nraw-legacy-json=excluded\n");
    for (name, bytes) in files {
        if name != "report.txt" {
            let private = matches!(name.as_str(), "capture.wav" | "heard.mid");
            writeln!(
                text,
                "file={name};{};{};private={private}",
                bytes.len(),
                hex(&sha256(bytes))
            )
            .unwrap();
        }
    }
    text.into_bytes()
}

struct Plan {
    archive: Vec<u8>,
    hash: [u8; 32],
    members: Vec<(String, usize)>,
}
impl Plan {
    fn build(root: &Path, queue: Option<&Path>, selection: &str) -> Result<Self> {
        let (wav, midi) = match selection {
            "summary" => (false, false),
            "wav" => (true, false),
            "midi-unverified" => (false, true),
            "wav,midi-unverified" => (true, true),
            _ => {
                return Err(
                    "Выберите summary, wav, midi-unverified или wav,midi-unverified.".into(),
                );
            }
        };
        let inspected = Inspection::load(root)?;
        let mut frame = b"pianino-audio-evidence-confirm-v1\0".to_vec();
        for path in std::iter::once(root).chain(queue) {
            checked_path(path)?;
            let path = super::comparable(super::directory_identity(path)?);
            let path = path.to_str().ok_or(BAD)?.as_bytes();
            frame.extend_from_slice(&(path.len() as u64).to_le_bytes());
            frame.extend_from_slice(path);
        }
        frame.extend(inspected.binding);
        let mut files = Files::from([("capture.txt".to_owned(), inspected.report.into_bytes())]);
        if let Some(queue) = queue {
            let result = recognition_status::inspect(queue)?;
            frame.extend(result.binding);
            files.insert("recognition.txt".into(), result.text.into_bytes());
        }
        if wav {
            if !inspected.wav_allowed {
                return Err("WAV не связан с подтверждённой записью.".into());
            }
            if let Observation::Bytes(bytes) = inspected.audio {
                files.insert("capture.wav".into(), bytes);
            }
        }
        if midi {
            if !inspected.midi_allowed {
                return Err(
                    "MIDI устарел, повреждён или относится к незавершённому анализу.".into(),
                );
            }
            if let Observation::Bytes(bytes) = inspected.midi {
                files.insert("heard.mid".into(), bytes);
            }
        }
        files.insert("report.txt".into(), manifest(&files));
        let archive = bundle::zip::write_audio_evidence(&files)?;
        if bundle::zip::read_audio_evidence(&archive)? != files {
            return Err(BAD.into());
        }
        frame.extend(sha256(&archive));
        let members = files
            .iter()
            .map(|(name, bytes)| (name.clone(), bytes.len()))
            .collect();
        Ok(Self {
            archive,
            hash: sha256(&frame),
            members,
        })
    }
}

pub(super) fn plan(root: &Path, queue: Option<&Path>, selection: &str) -> Result<()> {
    let plan = Plan::build(root, queue, selection)?;
    println!("PIANINO-AUDIO-EVIDENCE-PLAN-1");
    for (name, size) in &plan.members {
        println!(
            "include={name};bytes={size};private={}",
            matches!(name.as_str(), "capture.wav" | "heard.mid")
        );
    }
    println!("warning=audio-may-contain-other-applications");
    println!("warning=legacy-midi-has-no-cryptographic-capture-binding");
    println!("plan.sha256={}\nwrites=none\nnetwork=none", hex(&plan.hash));
    Ok(())
}

fn receipt(archive: &[u8]) -> Vec<u8> {
    format!(
        "PIANINO-AUDIO-EVIDENCE-EXPORT-1\narchive.bytes={}\narchive.sha256={}\nnetwork=none\n",
        archive.len(),
        hex(&sha256(archive))
    )
    .into_bytes()
}

fn verify_output(output: &Path, marked: bool, expected: &[u8]) -> Result<()> {
    let dir = destination::Directory::acquire(output)?;
    let archive =
        verify::read_stable_limited(&probe(output.join(ZIP), "audio-evidence-zip"), ZIP_LIMIT)?;
    let files = bundle::zip::read_audio_evidence(&archive)?;
    if !files.contains_key("capture.txt")
        || files.get("report.txt") != Some(&manifest(&files))
        || bundle::zip::write_audio_evidence(&files)? != archive
        || receipt(&archive) != expected
    {
        return Err(BAD.into());
    }
    let mut inventory = destination::Files::default();
    inventory.record(ZIP, &archive)?;
    if marked {
        inventory.record(MARKER, expected)?;
    }
    inventory.confirm_with(&dir, None, None)?;
    Ok(())
}

pub(super) fn export(
    root: &Path,
    queue: Option<&Path>,
    selection: &str,
    expected: &str,
    output: &Path,
) -> Result<()> {
    first_start::isolated(output)?;
    first_start::outside_lab(root, output)?;
    if let Some(queue) = queue {
        first_start::outside_lab(queue, output)?;
    }
    if state(output) != State::Missing {
        return Err(BAD.into());
    }
    let source = destination::Directory::acquire(root)?;
    let prepared = Plan::build(root, queue, selection)?;
    if prepared.hash != revision_check::hash(expected)? {
        return Err("План звуковых материалов изменился.".into());
    }
    let parent = destination::Directory::acquire(output.parent().ok_or(BAD)?)?;
    fs::create_dir(output).map_err(|_| BAD)?;
    let dir = destination::Directory::acquire(output)?;
    bundle::create(&output.join(ZIP), &prepared.archive)?;
    let marker = receipt(&prepared.archive);
    verify_output(output, false, &marker)?;
    if Plan::build(root, queue, selection)?.hash != prepared.hash {
        return Err(BAD.into());
    }
    source.check()?;
    parent.check()?;
    publication::ready(&dir, output, MARKER, &marker)?;
    verify_output(output, true, &marker)?;
    println!(
        "Отчёт SHA-256: {}\nСохранено локально; отправки не было.",
        hex(&sha256(&marker))
    );
    Ok(())
}

pub(super) fn check(output: &Path, expected: &str) -> Result<()> {
    checked_path(output)?;
    let marker =
        verify::read_stable_limited(&probe(output.join(MARKER), "audio-evidence-marker"), 4096)?;
    if sha256(&marker) != revision_check::hash(expected)? {
        return Err(BAD.into());
    }
    verify_output(output, true, &marker)?;
    println!("Архив звуковых материалов проверен.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_wave_detects_partial_header_and_exact_zero_edges() {
        let mut bytes = b"RIFF".to_vec();
        bytes.extend(48u32.to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(44100u32.to_le_bytes());
        bytes.extend(176400u32.to_le_bytes());
        bytes.extend(4u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(12u32.to_le_bytes());
        bytes.extend([0, 0, 0, 0, 255, 127, 0, 128, 0, 0, 0, 0]);
        let w = wave(&bytes).unwrap();
        assert_eq!(
            (w.frames, w.leading, w.trailing, w.peak, w.clipped),
            (3, 1, 1, 32768, 2)
        );
        assert_eq!(wave(&bytes[..55]).err(), Some("truncated-or-corrupt"));
        assert_eq!(wave(&[0; 44]).err(), Some("unfinalized"));
    }
    #[test]
    fn audio_attachment_zip_does_not_expand_the_redacted_domain() {
        let mut files = Files::from([
            ("capture.txt".into(), b"summary".to_vec()),
            ("capture.wav".into(), b"private".to_vec()),
        ]);
        files.insert("report.txt".into(), manifest(&files));
        let archive = bundle::zip::write_audio_evidence(&files).unwrap();
        assert!(bundle::zip::read_diagnostics(&archive).is_err());
        assert!(bundle::zip::write_diagnostics(&files).is_err());
        assert_eq!(bundle::zip::read_audio_evidence(&archive).unwrap(), files);
        files.insert("take.json".into(), b"private".to_vec());
        assert!(bundle::zip::write_audio_evidence(&files).is_err());
    }
}
