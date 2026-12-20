//! Explicit analysis of one verified native capture, through the real queue.
//! No alternative decoder, inline model, automatic download or guessed result.
use super::*;
use pianino_neon::audio_diagnostics::{AnalysisBinding, AnalysisSession, Report};

pub(super) fn analyze(
    root: &Path,
    expected: &str,
    run_id: &str,
    engine: &str,
    model: &Path,
) -> Result<Report> {
    id_ok(run_id)?;
    let kind = match engine {
        "dettato-native" => EngineKind::Dettato,
        "basic-pitch" => EngineKind::BasicPitch,
        _ => return Err("Выберите Dettato или Basic Pitch явно.".into()),
    };
    let capture = AnalysisSession::begin(root, expected)?;
    let queue = root.join(format!("analysis-{run_id}"));
    let output = root.join(format!("result-{run_id}"));
    let wav = root.join("capture.wav");
    init_kind(&queue, kind)?;
    let selection = Selection {
        start_us: 0,
        end_us: None,
    };
    let options = Options::for_engine(engine)?;
    let plan = {
        let queue = Queue::open(&queue)?;
        range_plan_options(&queue, &wav, selection, Some(options))?
    };
    if plan
        .spec
        .source
        .as_ref()
        .is_none_or(|s| s.hash != capture.receipt().wav)
    {
        return Err(BAD.into());
    }
    add_options(
        &queue,
        run_id,
        &wav,
        &hex(&plan.digest),
        selection,
        Some(options),
    )?;
    capture.check()?;
    match kind {
        EngineKind::BasicPitch => run(&queue, run_id, 1, model)?,
        EngineKind::Dettato => dettato_queue::run(&queue, run_id, 1, model, None)?,
    }
    capture.check()?;
    let (result_hash, outcome_hash) = {
        let queue = Queue::open(&queue)?;
        let job = queue.job(run_id)?;
        let attempt = job.current(1)?;
        let outcome = attempt.ready()?;
        job.input()?;
        (
            hex(&outcome.result),
            hex(&sha256(&outcome.encode(job.hash, 1))),
        )
    };
    result_export::export(
        &queue,
        run_id,
        1,
        &result_hash,
        &output,
        Some(&outcome_hash),
    )?;
    let receipt = read(&output.join("recognition-result.manifest"), 4096)?;
    let verified = diagnostic_result_binding(&output, &hex(&sha256(&receipt)))?;
    if verified.job_id != run_id || verified.attempt != 1 || verified.engine != engine {
        return Err(BAD.into());
    }
    let result = capture.finish(AnalysisBinding {
        engine: verified.engine,
        input_sha256: verified.input_sha256,
        input_bytes: verified.input_bytes,
        source_sha256: verified.source_sha256,
        source_bytes: verified.source_bytes,
        midi: verified.midi,
        midi_sha256: verified.midi_sha256,
        receipt: verified.receipt,
    })?;
    Ok(result.report)
}
