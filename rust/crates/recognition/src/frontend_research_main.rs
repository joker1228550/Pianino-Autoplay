//! Opt-in internal arithmetic A/B host. No files, queue, network, or
//! default dispatch. The MIDI bytes live only in the explicit local stdout
//! receipt; the acceptance harness discards them after independent parsing.
#![forbid(unsafe_code)]
use pianino_midi::project_file::sha256;
use pianino_recognition::{
    audio::SourceWav,
    dettato::{
        Stitched, cpu_kernel_receipt,
        diagnostics::{Batch, Phase},
        engine::{Engine, FrontendResearchPolicy},
    },
};
use std::{path::Path, sync::atomic::AtomicBool};

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(2 * bytes.len());
    for &b in bytes {
        out.push(char::from(DIGITS[usize::from(b >> 4)]));
        out.push(char::from(DIGITS[usize::from(b & 15)]));
    }
    out
}

fn hash(bytes: &[u8]) -> String {
    hex(&sha256(bytes))
}

fn trace_row(batch: &Batch, segment: usize) -> String {
    let mut identity = Vec::new();
    let mut onsets = Vec::new();
    let mut offsets = Vec::new();
    let mut confidence = Vec::new();
    for row in &batch.rows {
        identity.extend(row.source.map_or(u64::MAX, |n| n as u64).to_le_bytes());
        identity.extend([
            row.pitch,
            row.slot.unwrap_or(255),
            row.velocity_proxy.unwrap_or(255),
        ]);
        onsets.extend(row.on.to_bits().to_le_bytes());
        offsets.extend(row.off.to_bits().to_le_bytes());
        confidence.extend(row.confidence.to_bits().to_le_bytes());
    }
    format!(
        r#"{{"segment":{segment},"phase":"{}","count":{},"lineage":"{}","onsets":"{}","offsets":"{}","confidence":"{}"}}"#,
        batch.phase.name(),
        batch.rows.len(),
        hash(&identity),
        hash(&onsets),
        hash(&offsets),
        hash(&confidence)
    )
}

fn stitched_row(song: &Stitched) -> String {
    let mut identity = Vec::new();
    let mut onsets = Vec::new();
    let mut offsets = Vec::new();
    for event in &song.notes {
        identity.extend([
            event.program,
            u8::from(event.drum),
            event.note.pitch,
            event.note.velocity,
        ]);
        onsets.extend(event.note.start.to_bits().to_le_bytes());
        offsets.extend(event.note.end.to_bits().to_le_bytes());
    }
    format!(
        r#"{{"count":{},"lineage":"{}","onsets":"{}","offsets":"{}"}}"#,
        song.notes.len(),
        hash(&identity),
        hash(&onsets),
        hash(&offsets)
    )
}

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--capability" {
        println!("PIANINO_FRONTEND_RESEARCH_V1;dispatch=none;checkpoint=none;writes=none");
        return Ok(());
    }
    if args.len() == 1 && args[0] == "--research-policies" {
        println!(
            "PIANINO_FRONTEND_RESEARCH_V2;policies=native,portable,lane-only,grouper-only;dispatch=none;checkpoint=none;writes=none"
        );
        return Ok(());
    }
    if args.len() == 1 && args[0] == "--historical-log-capability" {
        println!(
            "PIANINO_HISTORICAL_LOG_V1;lane=table-split;grouper=native;dispatch=none;checkpoint=none;writes=none"
        );
        return Ok(());
    }
    let [mode, models, input] = args.as_slice() else {
        return Err(
            "pianino-frontend-research --native|--portable|--lane-only|--grouper-only|--historical-log MODELS INPUT.wav"
                .into(),
        );
    };
    let selected = mode
        .to_str()
        .and_then(FrontendResearchPolicy::parse)
        .ok_or("Неизвестный режим исследования")?;
    let policy = selected.name();
    let stop = AtomicBool::new(false);
    let mut source = SourceWav::open(Path::new(input), &stop)?;
    let rate = source.rate();
    let frames = source.frames();
    if frames > 32 * rate as usize {
        return Err("Исследование Dettato принимает запись до 32 секунд".into());
    }
    let engine = Engine::open(Path::new(models), &stop)?;
    let kernel = cpu_kernel_receipt();
    if kernel.name != "wide" || kernel.mode != "forced" {
        return Err("Исследование требует фиксированный Wide".into());
    }
    let (result, trace) = engine.run_wav_frontend_research(selected, &mut source, &stop, |_| {})?;
    let mut rows = Vec::new();
    for (i, info) in result.segments.iter().enumerate() {
        let batches = &trace[i * 3..i * 3 + 3];
        if [batches[0].phase, batches[1].phase, batches[2].phase]
            != [Phase::Transcriber, Phase::Evidence, Phase::GrouperInput]
            || batches[0].rows.len() != info.transcribed
            || batches[1].rows.len() != info.repaired
            || batches[2].rows.len() != info.repaired
        {
            return Err("Неполная диагностика сегмента".into());
        }
        for batch in batches {
            rows.push(trace_row(batch, i + 1));
        }
    }
    let midi = result
        .song
        .midi()?
        .ok_or("В контрольной записи не найдены ноты")?
        .transcription;
    if midi.len() > 16 * 1024 * 1024 {
        return Err("Превышен лимит MIDI исследования".into());
    }
    let stitched = stitched_row(&result.song);
    println!(
        r#"{{"schema":"pianino-dettato-frontend-inference-v1","policy":"{policy}","frames":{frames},"rate":{rate},"segments":{},"notes":{},"dense_kernel":"wide","trace":[{}],"stitched":{stitched},"midi_sha256":"{}","midi_hex":"{}","checkpoint":false,"writes":false,"activation":false}}"#,
        result.segments.len(),
        result.song.notes.len(),
        rows.join(","),
        hash(&midi),
        hex(&midi)
    );
    Ok(())
}

fn main() -> Result<(), String> {
    run()
}
