//! Explicit standalone context computation/readback. Not a queue writer,
//! never a source of trusted production checkpoint authorization.
use super::{BUSY, cancelled, publish};
use pianino_midi::project_file::sha256;
use pianino_recognition::{
    audio::SourceWav,
    dettato::{
        self, Track,
        checkpoint::{Identity, MAX_BLOCK, MAX_TOTAL, Segments},
        engine::{Engine, SegmentInfo, Stage},
    },
};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

const BAD: &str = "Неверный или неполный отдельный набор контекстов Dettato.";
const MANIFEST: &str = "context-proof.manifest";

fn identity(source: &mut SourceWav, stop: &AtomicBool) -> Result<Identity, String> {
    Identity::new(
        sha256(b"pianino-standalone-context-proof-v1"),
        source.source_sha256(stop)?,
        source.frames(),
        source.rate(),
        Some(source.rate()),
    )
}

fn ordinary(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| BAD)?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > limit {
        return Err(BAD.into());
    }
    let data = fs::read(path).map_err(|_| BAD)?;
    if data.len() as u64 != meta.len() {
        return Err(BAD.into());
    }
    Ok(data)
}

fn block_name(index: usize) -> String {
    format!("segment-{index:06}.pchk")
}

struct Reader {
    directory: PathBuf,
    identity: Identity,
}

impl Segments for Reader {
    fn read(
        &mut self,
        index: usize,
        pcm: [u8; 32],
    ) -> Result<Option<(Vec<Track>, SegmentInfo)>, String> {
        let raw = ordinary(&self.directory.join(block_name(index)), MAX_BLOCK as u64)?;
        self.identity.decode(index, pcm, &raw).map(Some)
    }

    fn save(&mut self, _: usize, _: [u8; 32], _: &[Track], _: &SegmentInfo) -> Result<(), String> {
        Err(BAD.into())
    }
}

fn slice(
    models: &Path,
    input: &Path,
    output: &Path,
    first: usize,
    end: usize,
    stop: &AtomicBool,
) -> Result<u8, String> {
    // Never mix this proof with experimental instrument/clock overrides.
    if dettato::instrument_scope::incompatible_parameters() {
        return Err("incompatible-context-proof-parameters".into());
    }
    let mut source = SourceWav::open(input, stop)?;
    let identity = identity(&mut source, stop)?;
    if first >= end || end > identity.segments() {
        return Err(BAD.into());
    }
    if output.try_exists().map_err(|_| BUSY)? {
        return Err(BUSY.into());
    }
    let engine = Engine::open(models, stop)?;
    fs::create_dir(output).map_err(|_| BUSY)?;
    publish(&output.join(MANIFEST), identity.manifest(), stop)?;
    let mut total = identity.manifest().len() as u64;
    engine.run_wav_context_slice(
        &mut source,
        first..end,
        stop,
        |p| {
            if p.stage == Stage::ChunkComplete {
                eprintln!(
                    "PN_CONTEXT_COMPUTED segment={} total={}",
                    p.segment, p.total
                );
            }
        },
        |index, pcm, tracks, info| {
            let data = identity.encode(index, pcm, tracks, info)?;
            total = total
                .checked_add(data.len() as u64)
                .filter(|n| *n <= MAX_TOTAL)
                .ok_or(BAD)?;
            publish(&output.join(block_name(index)), &data, stop)
        },
    )?;
    let final_identity = self::identity(&mut source, stop)?;
    if identity.manifest() != final_identity.manifest() {
        return Err(BAD.into());
    }
    println!(
        r#"{{"status":"contexts-computed","first":{first},"end":{end},"total":{}}}"#,
        identity.segments()
    );
    Ok(0)
}

fn assemble(
    input: &Path,
    directory: &Path,
    output: &Path,
    stop: &AtomicBool,
) -> Result<u8, String> {
    if output.try_exists().map_err(|_| BUSY)? {
        return Err(BUSY.into());
    }
    let meta = fs::symlink_metadata(directory).map_err(|_| BAD)?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(BAD.into());
    }
    let mut source = SourceWav::open(input, stop)?;
    let identity = identity(&mut source, stop)?;
    let manifest = ordinary(&directory.join(MANIFEST), 4096)?;
    if manifest != identity.manifest() {
        return Err(BAD.into());
    }
    let mut expected: std::collections::BTreeSet<_> =
        (0..identity.segments()).map(block_name).collect();
    expected.insert(MANIFEST.into());
    let mut bytes = 0u64;
    for entry in fs::read_dir(directory).map_err(|_| BAD)? {
        cancelled(stop)?;
        let entry = entry.map_err(|_| BAD)?;
        let name = entry.file_name().into_string().map_err(|_| BAD)?;
        let meta = fs::symlink_metadata(entry.path()).map_err(|_| BAD)?;
        if !expected.remove(&name)
            || !meta.is_file()
            || meta.file_type().is_symlink()
            || meta.len() > MAX_BLOCK as u64
        {
            return Err(BAD.into());
        }
        bytes = bytes
            .checked_add(meta.len())
            .filter(|n| *n <= MAX_TOTAL)
            .ok_or(BAD)?;
    }
    if !expected.is_empty() {
        return Err(BAD.into());
    }
    let count = identity.segments();
    let mut reader = Reader {
        directory: directory.to_owned(),
        identity,
    };
    let result = dettato::engine::stitch_wav_contexts(&mut source, stop, &mut reader)?;
    if self::identity(&mut source, stop)?.manifest() != manifest || result.segments.len() != count {
        return Err(BAD.into());
    }
    let Some(midi) = result.song.midi()? else {
        println!(r#"{{"status":"no_notes","notes":0,"segments":{count}}}"#);
        return Ok(3);
    };
    publish(output, &midi.transcription, stop)?;
    println!(
        r#"{{"status":"contexts-assembled","segments":{count},"notes":{},"inference_runs":0}}"#,
        result.song.notes.len()
    );
    Ok(0)
}

pub(super) fn dispatch(args: &[OsString]) -> Option<Result<u8, String>> {
    let stop = AtomicBool::new(false);
    match args.first()?.to_str()? {
        "--dettato-native-context-slice" => Some((|| {
            let [_, models, input, output, first, end] = args else {
                return Err(BAD.into());
            };
            let index = |s: &OsString| -> Result<usize, String> {
                s.to_str()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| BAD.into())
            };
            slice(
                Path::new(models),
                Path::new(input),
                Path::new(output),
                index(first)?,
                index(end)?,
                &stop,
            )
        })()),
        "--dettato-native-context-assemble" => Some(match args {
            [_, input, directory, output] => assemble(
                Path::new(input),
                Path::new(directory),
                Path::new(output),
                &stop,
            ),
            _ => Err(BAD.into()),
        }),
        _ => None,
    }
}
