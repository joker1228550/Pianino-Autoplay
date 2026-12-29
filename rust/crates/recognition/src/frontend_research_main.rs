//! Opt-in internal arithmetic A/B host. No files, queue, network, or
//! default dispatch. The MIDI bytes live only in the explicit local stdout
//! receipt; the acceptance harness discards them after independent parsing.
#![forbid(unsafe_code)]
use pianino_midi::project_file::sha256;
use pianino_recognition::{
    audio::SourceWav,
    dettato::{
        Stitched, combined_research, cpu_kernel_receipt,
        diagnostics::{Batch, Phase},
        engine::{Engine, FrontendResearchPolicy},
        transcriber::threshold_study::CaptureGuard,
    },
};
use std::{path::Path, sync::atomic::AtomicBool};

#[path = "tick_risk_study.rs"]
mod tick_risk_study;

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

// Explicit short synthetic attribution only. These are the existing
// source-clock diagnostic rows, not a new decoder or note filter.
fn detailed_trace_row(batch: &Batch, segment: usize) -> Result<String, String> {
    if batch.rows.len() > 128 {
        return Err("Исследование октав ограничено 128 строками на этап".into());
    }
    let mut rows = Vec::with_capacity(batch.rows.len());
    for (index, row) in batch.rows.iter().enumerate() {
        let source = row.source.map_or_else(|| "null".into(), |n| n.to_string());
        let slot = row.slot.map_or_else(|| "null".into(), |n| n.to_string());
        let velocity = row
            .velocity_proxy
            .map_or_else(|| "null".into(), |n| n.to_string());
        rows.push(format!(
            r#"{{"index":{index},"source":{source},"pitch":{},"slot":{slot},"velocity_proxy":{velocity},"on_bits":"{:016x}","off_bits":"{:016x}","confidence_bits":"{:08x}"}}"#,
            row.pitch,
            row.on.to_bits(),
            row.off.to_bits(),
            row.confidence.to_bits()
        ));
    }
    Ok(format!(
        r#"{{"segment":{segment},"phase":"{}","rows":[{}]}}"#,
        batch.phase.name(),
        rows.join(",")
    ))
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
    if args.len() == 1 && args[0] == "--octave-lineage-capability" {
        println!(
            "PIANINO_OCTAVE_LINEAGE_V1;policy=native-combined;rows=bounded;filter=none;writes=none"
        );
        return Ok(());
    }
    if args.len() == 1 && args[0] == "--combined-capability" {
        println!(
            "PIANINO_COMBINED_MATH_V1;policies=native-combined,portable-combined;dispatch=none;checkpoint=none;writes=none"
        );
        return Ok(());
    }
    if args.len() == 1 && args[0] == "--tick-risk-capability" {
        println!(
            "PIANINO_TICK_RISK_V1;policy=historical-log;writer=unchanged;source=original;notes=aggregate;dispatch=none;checkpoint=none;writes=none"
        );
        return Ok(());
    }
    if args.len() == 1 && args[0] == "--threshold-capability" {
        println!(
            "PIANINO_THRESHOLD_RESEARCH_V2;policies=native,historical-log;maps=read-only;output=aggregate;dispatch=none;checkpoint=none;writes=none"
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
            "pianino-frontend-research --native|--portable|--lane-only|--grouper-only|--historical-log|--native-combined|--portable-combined|--octave-lineage MODELS INPUT.wav"
                .into(),
        );
    };
    let routing = mode == "--historical-log-route";
    let octave_lineage = mode == "--octave-lineage";
    let (selected, survey, tick_risk) = match mode.to_str() {
        Some("--native-threshold") => (FrontendResearchPolicy::Native, true, false),
        Some("--octave-lineage") => (FrontendResearchPolicy::NativeCombined, false, false),
        Some("--historical-log-threshold") => (FrontendResearchPolicy::HistoricalLog, true, false),
        Some("--historical-log-tick" | "--historical-log-route") => {
            (FrontendResearchPolicy::HistoricalLog, false, true)
        }
        other => (
            other
                .and_then(FrontendResearchPolicy::parse)
                .ok_or("Неизвестный режим исследования")?,
            false,
            false,
        ),
    };
    let policy = selected.name();
    let stop = AtomicBool::new(false);
    let mut source = SourceWav::open(Path::new(input), &stop)?;
    let rate = source.rate();
    let frames = source.frames();
    if frames > 32 * rate as usize {
        return Err("Исследование Dettato принимает запись до 32 секунд".into());
    }
    let combined_capture = if selected.combined() {
        let metadata = std::fs::metadata(Path::new(input)).map_err(|e| e.to_string())?;
        if !metadata.is_file() || metadata.len() > 4 * 1024 * 1024 {
            return Err("Слишком большой источник исследовательской записи".into());
        }
        let source_bytes = std::fs::read(Path::new(input)).map_err(|e| e.to_string())?;
        if source_bytes.len() as u64 != metadata.len() {
            return Err("Источник исследования изменился".into());
        }
        Some(combined_research::Guard::begin(
            frames,
            rate,
            sha256(&source_bytes),
        )?)
    } else {
        None
    };
    let engine = Engine::open(Path::new(models), &stop)?;
    let collector = if survey {
        Some(CaptureGuard::begin()?)
    } else {
        None
    };
    let routes = routing
        .then(pianino_recognition::dettato::grouper_decode::route_study::Guard::begin)
        .transpose()?;
    let kernel = cpu_kernel_receipt();
    if kernel.name != "wide" || kernel.mode != "forced" {
        return Err("Исследование требует фиксированный Wide".into());
    }
    let (result, trace) = engine.run_wav_frontend_research(selected, &mut source, &stop, |_| {})?;
    let combined_contexts = combined_capture
        .map(|capture| capture.finish(result.segments.len()))
        .transpose()?;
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
    let (schema, research) = if tick_risk {
        let receipt = tick_risk_study::Survey::collect(&result.song)?;
        (
            "pianino-dettato-frontend-inference-tick-v2",
            format!(r#","tick_risk":{}"#, receipt.json()),
        )
    } else if let Some(collector) = collector {
        let studies = collector.finish()?;
        if studies.len() != result.segments.len() {
            return Err("Не совпадает количество сегментов исследования порогов".into());
        }
        let rows = studies
            .iter()
            .enumerate()
            .map(|(i, row)| format!(r#"{{"segment":{},"survey":{}}}"#, i + 1, row.json()))
            .collect::<Vec<_>>();
        (
            "pianino-dettato-frontend-inference-threshold-v2",
            format!(
                r#","threshold_study":{{"schema":"pianino-dettato-threshold-v1","segments":[{}],"raw_probability_maps_retained":false,"notes_modified":false,"thresholds_modified":false,"new_decoding":false}}"#,
                rows.join(",")
            ),
        )
    } else if let Some(contexts) = combined_contexts {
        if octave_lineage {
            let details = trace
                .iter()
                .enumerate()
                .map(|(i, batch)| detailed_trace_row(batch, i / 3 + 1))
                .collect::<Result<Vec<_>, _>>()?;
            (
                "pianino-dettato-octave-lineage-v1",
                format!(
                    r#","combined_contexts":{contexts},"portable_tuning":false,"lineage_rows":[{}],"note_filter":false"#,
                    details.join(",")
                ),
            )
        } else {
            (
                "pianino-dettato-combined-inference-v1",
                format!(
                    r#","combined_contexts":{contexts},"portable_tuning":{}"#,
                    selected == FrontendResearchPolicy::PortableCombined
                ),
            )
        }
    } else {
        ("pianino-dettato-frontend-inference-v1", String::new())
    };
    let research = if let Some(routes) = routes {
        let segments = routes.finish(result.segments.len())?;
        format!(r#"{research},"routing":{segments}"#)
    } else {
        research
    };
    println!(
        r#"{{"schema":"{schema}","policy":"{policy}","frames":{frames},"rate":{rate},"segments":{},"notes":{},"dense_kernel":"wide","trace":[{}],"stitched":{stitched},"midi_sha256":"{}","midi_hex":"{}","checkpoint":false,"writes":false,"activation":false{research}}}"#,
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
