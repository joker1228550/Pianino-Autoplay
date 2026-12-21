//! Explicit Basic Pitch validation host. Does not change the default engine
//! for new jobs. Never opens the output path before a complete MIDI exists.
#![forbid(unsafe_code)]
mod frontend_proof;
use pianino_recognition::{CANCELLED, Model, SAMPLE_RATE, audio, dettato, writer};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const USAGE: &str = "pianino-recognize --basic-pitch MODEL.onnx INPUT.wav NEW.mid [--cancel-file FLAG]\n\
     pianino-recognize --dettato-native MODELS INPUT.wav NEW.mid [--cancel-file FLAG]\n\
     pianino-recognize --dettato-context-labels BASELINE.mid WHOLE.mid NEW.mid [--cancel-file FLAG]\n\
     pianino-recognize --dettato-native-context-labels MODELS INPUT.wav NEW.mid [--cancel-file FLAG]\n\
     pianino-recognize --dettato-native-lossless MODELS INPUT.wav NEW.mid [--cancel-file FLAG]\n\
     pianino-recognize --dettato-native-lossless-proof MODELS INPUT.wav NEW.mid [--cancel-file FLAG]\n\
     pianino-recognize --dettato-native-trace MODELS INPUT.wav NEW.mid [--cancel-file FLAG]\n\
     pianino-recognize --dettato-native-instrument-study MODELS INPUT.wav NEW.mid [--cancel-file FLAG]\n\
     pianino-recognize --dettato-native-instrument-scope MODELS INPUT.wav NEW.mid [--cancel-file FLAG]\n\
     pianino-recognize --dettato-native-acoustic MODELS INPUT.wav NEW.mid [--cancel-file FLAG]\n\
     pianino-recognize --dettato-native-acoustic-study MODELS INPUT.wav NEW.mid [--cancel-file FLAG]\n\
     pianino-recognize --dettato-frontend-proof INPUT.wav [MODELS]\n\
     pianino-recognize --dettato-check-models MODELS\n\
     pianino-recognize --dettato-check-graph MODELS";
const BUSY: &str = "Файл уже существует или недоступен. Выберите другое имя MIDI";

fn cancelled(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

fn publish(path: &Path, bytes: &[u8], stop: &AtomicBool) -> Result<(), String> {
    cancelled(stop)?;
    let mut name = path.file_name().ok_or(BUSY)?.to_os_string();
    name.push(".partial");
    let tmp = path.with_file_name(name);
    let f = File::options()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|_| BUSY)?;
    let result = (|| {
        let mut f = f;
        for chunk in bytes.chunks(64 * 1024) {
            cancelled(stop)?;
            f.write_all(chunk).map_err(|_| "Не удалось записать MIDI")?;
        }
        f.sync_all()
            .map_err(|_| "Не удалось подтвердить сохранение MIDI")?;
        drop(f);
        cancelled(stop)?;
        // Commit only if the final name is still free.
        fs::hard_link(&tmp, path).map_err(|_| {
            "Не удалось сохранить MIDI. Проверьте имя файла, права и поддержку жёстких ссылок"
                .to_owned()
        })
    })();
    if fs::remove_file(&tmp).is_err() {
        eprintln!("Не удалось удалить временную копию MIDI");
    }
    result
}

fn task(model: &Path, input: &Path, output: &Path, stop: &AtomicBool) -> Result<u8, String> {
    cancelled(stop)?;
    let model = Model::open(model)?;
    let pcm = audio::read_wav(input, stop)?;
    let notes = model.recognize(&pcm, stop, |i, n| {
        eprintln!(r#"{{"stage":"inference","done":{i},"total":{n}}}"#)
    })?;
    cancelled(stop)?;
    if notes.is_empty() {
        println!(r#"{{"status":"no_notes","notes":0}}"#);
        return Ok(3);
    }
    let midi = writer::basic(&notes, pcm.len() as f64 / SAMPLE_RATE as f64)?;
    if pianino_midi::parse(&midi).map(|s| s.notes.len()) != Ok(notes.len()) {
        return Err("Ошибка проверки результата MIDI".into());
    }
    publish(output, &midi, stop)?;
    println!(
        r#"{{"status":"completed","engine":"basic-pitch","samples":{},"notes":{}}}"#,
        pcm.len(),
        notes.len()
    );
    Ok(0)
}
/// Explicit retained-output experiment. Inputs are ordinary native SMFs,
/// not an instruction to reclassify or overwrite the user's source files.
fn context_labels_task(
    baseline: &Path,
    whole: &Path,
    output: &Path,
    stop: &AtomicBool,
) -> Result<u8, String> {
    let read = |path: &Path| -> Result<Vec<u8>, String> {
        cancelled(stop)?;
        let meta = fs::symlink_metadata(path).map_err(|_| "Нет исходного MIDI")?;
        if !meta.is_file() || meta.len() > dettato::context_labels::MAX_BYTES as u64 {
            return Err("Недопустимый исходный MIDI исследования".into());
        }
        let mut file = File::open(path).map_err(|_| "Нет исходного MIDI")?;
        let mut data = Vec::new();
        let mut chunk = [0u8; 64 * 1024];
        loop {
            cancelled(stop)?;
            let n = file
                .read(&mut chunk)
                .map_err(|_| "Не удалось прочитать MIDI")?;
            if n == 0 {
                break;
            }
            if n > dettato::context_labels::MAX_BYTES - data.len() {
                return Err("Превышен размер исходного MIDI".into());
            }
            data.extend_from_slice(&chunk[..n]);
        }
        cancelled(stop)?;
        Ok(data)
    };
    let original = read(baseline)?;
    let donor = read(whole)?;
    let result = dettato::context_labels::project(&original, &donor, stop)?;
    cancelled(stop)?;
    publish(output, &result.midi, stop)?;
    println!(
        r#"{{"status":"completed","engine":"dettato-context-labels-v1","notes":{},"matched":{},"unmatched":{},"ambiguous":{},"offset_rejected":{},"changed":{},"blocked_pitches":{:?},"geometry_exact":true}}"#,
        result.notes,
        result.matched,
        result.unmatched,
        result.ambiguous,
        result.offset_rejected,
        result.changed,
        result.blocked_pitches
    );
    Ok(0)
}

/// Native composition-to-MIDI experiment with a single source snapshot
/// and graph load. Never publish the baseline or donor as a second file.
fn native_context_labels_task(
    model: &Path,
    input: &Path,
    output: &Path,
    stop: &AtomicBool,
) -> Result<u8, String> {
    cancelled(stop)?;
    let started = Instant::now();
    let mut source = audio::SourceWav::open(input, stop)?;
    let frames = source.frames();
    let rate = source.rate();
    dettato::whole_context_at_rate(frames, rate as usize)?;
    if frames <= 16 * rate as usize || dettato::instrument_scope::incompatible_parameters() {
        return Err("incompatible-context-pair".into());
    }
    let pcm = source.read_range(0..frames, stop)?;
    let mut hash = pianino_midi::project_file::Sha256::new();
    for block in pcm.chunks(4096) {
        cancelled(stop)?;
        for sample in block {
            hash.update(&sample.to_le_bytes()).map_err(|e| e.to_string())?;
        }
    }
    let pcm_sha: String = hash
        .finish()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let engine = dettato::engine::Engine::open(model, stop)?;
    let (ordinary, whole) = engine.run_context_label_pair(&pcm, rate, stop, |whole, p| {
        eprintln!(
            r#"{{"context_pair_progress":"v1","whole":{whole},"segment":{},"total":{},"stage":"{:?}","elapsed_ms":{}}}"#,
            p.segment,
            p.total,
            p.stage,
            started.elapsed().as_millis()
        );
    })?;
    cancelled(stop)?;
    let Some(baseline) = ordinary.song.midi()? else {
        println!(r#"{{"status":"no_notes","engine":"dettato-native-context-labels-v1","notes":0}}"#);
        return Ok(3);
    };
    let Some(donor) = whole.song.midi()? else {
        return Err("Нет инструментальных данных полного контекста".into());
    };
    let candidate = dettato::context_labels::project(
        &baseline.transcription,
        &donor.transcription,
        stop,
    )?;
    let a = diagnostic_midi_hex(Some(&baseline.transcription), stop)?;
    let b = diagnostic_midi_hex(Some(&donor.transcription), stop)?;
    let geometry = |segments: &[dettato::engine::SegmentInfo]| {
        segments
            .iter()
            .map(|x| {
                format!(
                    r#"{{"core":[{},{}],"context":[{},{}]}}"#,
                    x.core.start, x.core.end, x.context.start, x.context.end
                )
            })
            .collect::<Vec<_>>()
            .join(",")
    };
    eprintln!(
        r#"{{"context_pair":"native-v1","source_frames":{frames},"source_rate":{rate},"pcm_sha256":"{pcm_sha}","model_loads":1,"ordinary_geometry":[{}],"whole_geometry":[{}],"baseline_hex":"{a}","donor_hex":"{b}"}}"#,
        geometry(&ordinary.segments),
        geometry(&whole.segments)
    );
    cancelled(stop)?;
    publish(output, &candidate.midi, stop)?;
    println!(
        r#"{{"status":"completed","engine":"dettato-native-context-labels-v1","notes":{},"matched":{},"unmatched":{},"ambiguous":{},"offset_rejected":{},"changed":{},"blocked_pitches":{:?},"geometry_exact":true}}"#,
        candidate.notes,
        candidate.matched,
        candidate.unmatched,
        candidate.ambiguous,
        candidate.offset_rejected,
        candidate.changed,
        candidate.blocked_pitches
    );
    Ok(0)
}

fn dettato_task(
    model: &Path,
    input: &Path,
    output: &Path,
    stop: &AtomicBool,
) -> Result<u8, String> {
    dettato_task_inner(model, input, output, stop, false, AcousticMode::None, false)
}

fn dettato_lossless_task(
    model: &Path,
    input: &Path,
    output: &Path,
    stop: &AtomicBool,
) -> Result<u8, String> {
    dettato_task_mode(
        model,
        input,
        output,
        stop,
        false,
        AcousticMode::None,
        false,
        false,
        true,
        false,
    )
}

fn dettato_lossless_proof_task(
    model: &Path,
    input: &Path,
    output: &Path,
    stop: &AtomicBool,
) -> Result<u8, String> {
    dettato_task_mode(
        model,
        input,
        output,
        stop,
        false,
        AcousticMode::None,
        false,
        false,
        true,
        true,
    )
}

fn dettato_trace_task(
    model: &Path,
    input: &Path,
    output: &Path,
    stop: &AtomicBool,
) -> Result<u8, String> {
    dettato_task_inner(model, input, output, stop, true, AcousticMode::None, false)
}

fn dettato_instrument_study_task(
    model: &Path,
    input: &Path,
    output: &Path,
    stop: &AtomicBool,
) -> Result<u8, String> {
    dettato_task_inner(model, input, output, stop, false, AcousticMode::None, true)
}

fn dettato_instrument_scope_task(
    model: &Path,
    input: &Path,
    output: &Path,
    stop: &AtomicBool,
) -> Result<u8, String> {
    dettato_task_mode(
        model,
        input,
        output,
        stop,
        false,
        AcousticMode::None,
        false,
        true,
        false,
        false,
    )
}

fn dettato_acoustic_task(
    model: &Path,
    input: &Path,
    output: &Path,
    stop: &AtomicBool,
) -> Result<u8, String> {
    dettato_task_inner(model, input, output, stop, false, AcousticMode::V1, false)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AcousticMode {
    None,
    V1,
    Study,
}

fn dettato_acoustic_study_task(
    model: &Path,
    input: &Path,
    output: &Path,
    stop: &AtomicBool,
) -> Result<u8, String> {
    dettato_task_inner(model, input, output, stop, true, AcousticMode::Study, false)
}

/// The diagnostic transport contains exact SMF bytes, not reconstructed
/// events. It is explicit, bounded, local stderr; only the baseline MIDI
/// is published to the requested path. No extra source or output path.
fn study_variant(
    original: &dettato::Stitched,
    proposals: &[dettato::acoustic::Proposal],
    variant: &str,
    velocity: bool,
    duration: bool,
    elapsed_ms: u128,
    stop: &AtomicBool,
) -> Result<(), String> {
    let mut song = original.clone();
    let summary = dettato::acoustic::apply(&mut song, proposals, velocity, duration, stop)?;
    let midi = song.midi()?.map(|m| m.transcription);
    let hex = diagnostic_midi_hex(midi.as_deref(), stop)?;
    cancelled(stop)?;
    eprintln!(
        r#"{{"acoustic_study":"{variant}","acoustic_receipt":"relative-envelope-v1","examined":{},"eligible_attacks":{},"velocity_changed":{},"offset_changed":{},"elapsed_ms":{elapsed_ms},"absolute_velocity":false,"midi_hex":"{hex}"}}"#,
        summary.examined,
        summary.eligible_attacks,
        summary.velocity_changed,
        summary.offset_changed
    );
    Ok(())
}

fn diagnostic_midi_hex(bytes: Option<&[u8]>, stop: &AtomicBool) -> Result<String, String> {
    let mut hex = String::new();
    if let Some(bytes) = bytes {
        use std::fmt::Write as _;
        if bytes.len() > 512 * 1024 {
            return Err("Превышен лимит диагностического MIDI".into());
        }
        hex.reserve(bytes.len() * 2);
        for chunk in bytes.chunks(4096) {
            cancelled(stop)?;
            for byte in chunk {
                write!(&mut hex, "{byte:02x}").map_err(|_| "Ошибка диагностики MIDI")?;
            }
        }
    }
    cancelled(stop)?;
    Ok(hex)
}

fn diagnostic_drum_midi(
    hits: Vec<[f64; 4]>,
    frames: usize,
    rate: usize,
    stop: &AtomicBool,
) -> Result<(usize, String), String> {
    let mut hits = Some(hits);
    let drums = dettato::stitch_at_rate(frames, rate, stop, |_| {
        Ok(vec![dettato::Track {
            program: 0,
            drum: true,
            name: Some("Drums".into()),
            notes: hits.take().ok_or("Лишний сегмент диагностики ударных")?,
        }])
    })?;
    let midi = drums.midi()?.map(|m| m.transcription);
    Ok((
        drums.notes.len(),
        diagnostic_midi_hex(midi.as_deref(), stop)?,
    ))
}

fn dettato_task_inner(
    model: &Path,
    input: &Path,
    output: &Path,
    stop: &AtomicBool,
    trace: bool,
    acoustic: AcousticMode,
    instrument_study: bool,
) -> Result<u8, String> {
    dettato_task_mode(
        model,
        input,
        output,
        stop,
        trace,
        acoustic,
        instrument_study,
        false,
        false,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn dettato_task_mode(
    model: &Path,
    input: &Path,
    output: &Path,
    stop: &AtomicBool,
    trace: bool,
    acoustic: AcousticMode,
    instrument_study: bool,
    instrument_scope: bool,
    lossless: bool,
    lossless_proof: bool,
) -> Result<u8, String> {
    cancelled(stop)?;
    let started = Instant::now();
    let mut source = audio::SourceWav::open(input, stop)?;
    if instrument_scope {
        dettato::instrument_scope::preflight(
            source.frames(),
            source.rate(),
            dettato::instrument_scope::incompatible_parameters(),
        )?;
    }
    if lossless && dettato::instrument_scope::incompatible_parameters() {
        return Err("incompatible-probe".into());
    }
    if (trace || acoustic != AcousticMode::None) && source.frames() > 16 * source.rate() as usize {
        return Err("Диагностика Dettato принимает запись до 16 секунд".into());
    }
    let engine = dettato::engine::Engine::open(model, stop)?;
    let loaded = started.elapsed().as_millis();
    let kernel = dettato::cpu_kernel_receipt();
    let ns = |value: Option<u128>| value.map_or_else(|| "null".to_owned(), |n| n.to_string());
    eprintln!(
        r#"{{"stage":"models_ready","elapsed_ms":{loaded},"worker_cap":{},"gru_batch":{},"conv_panel":{},"attention_panel":{},"lane_fused":{},"lane_plan":{},"lane_panel":{},"note_panel":{},"tap_fused":{},"stem_stream":{},"grid_release":{},"profile_stream":{},"cluster_parallel":{},"repair_parallel":{},"dense_kernel":"{}","kernel_mode":"{}","wide_median_ns":{},"split_median_ns":{}}}"#,
        dettato::cpu_worker_cap(),
        dettato::cpu_gru_batch(),
        dettato::cpu_conv_panel(),
        dettato::cpu_attention_panel(),
        dettato::cpu_lane_fused(),
        dettato::cpu_lane_plan(),
        dettato::cpu_lane_panel(),
        dettato::cpu_note_panel(),
        dettato::cpu_tap_fused(),
        dettato::cpu_stem_stream(),
        dettato::cpu_grid_release(),
        dettato::cpu_profile_stream(),
        dettato::cpu_cluster_parallel(),
        dettato::cpu_repair_parallel(),
        kernel.name,
        kernel.mode,
        ns(kernel.wide_median_ns),
        ns(kernel.split_median_ns)
    );
    let progress = |p: dettato::engine::Progress| {
        use dettato::engine::Stage;
        let stage = match p.stage {
            Stage::Read => "read",
            Stage::Transcriber => "transcriber",
            Stage::Evidence => "evidence",
            Stage::Grouper => "grouper",
            Stage::Drums => "drums",
            Stage::ChunkComplete => "chunk_complete",
            Stage::ChunkRestored => "chunk_restored",
        };
        eprintln!(
            r#"{{"stage":"{stage}","segment":{},"total":{},"elapsed_ms":{}}}"#,
            p.segment,
            p.total,
            started.elapsed().as_millis()
        );
    };
    let mut result = if instrument_scope {
        let (result, mut study) = engine.run_wav_instrument_scope(&mut source, stop, progress)?;
        let hex = match study
            .song
            .as_ref()
            .map(|song| song.midi())
            .transpose()
            .and_then(|midi| {
                diagnostic_midi_hex(
                    midi.flatten().as_ref().map(|m| m.transcription.as_slice()),
                    stop,
                )
            }) {
            Ok(hex) if study.song.is_some() => Some(hex),
            Ok(_) => None,
            Err(_) => {
                cancelled(stop)?;
                study.refuse_output();
                None
            }
        };
        eprintln!("{}", study.receipt(&result.song, hex.as_deref()));
        result
    } else if instrument_study {
        let (result, study) = engine.run_wav_instrument_study(&mut source, stop, progress)?;
        let midi = study.song.midi()?.map(|m| m.transcription);
        let hex = diagnostic_midi_hex(midi.as_deref(), stop)?;
        eprintln!(
            r#"{{"instrument_study":"linked-local-posterior-v2","linked_edges":{},"linked_components":{},"relabeled_components":{},"changed_notes":{},"abstained_components":{},"collision_rejected":{},"local_partition_rejected":{},"notes":{},"midi_hex":"{hex}"}}"#,
            study.linked_edges,
            study.linked_components,
            study.relabeled_components,
            study.changed_notes,
            study.abstained_components,
            study.collision_rejected,
            study.local_partition_rejected,
            study.song.notes.len()
        );
        for variant in study.partition_replay {
            cancelled(stop)?;
            let midi = variant.song.midi()?.map(|m| m.transcription);
            let hex = diagnostic_midi_hex(midi.as_deref(), stop)?;
            eprintln!(
                r#"{{"partition_replay":"shared-predictions-v2","min_notes":{},"policy":"{}","notes":{},"midi_hex":"{hex}"}}"#,
                variant.min_notes,
                if variant.min_notes == 30 {
                    "distinct-evidence-v1"
                } else {
                    "fixed-minimum"
                },
                variant.song.notes.len()
            );
        }
        result
    } else if trace {
        let (result, batches, branches) =
            engine.run_wav_traced_with_drums(&mut source, stop, progress)?;
        if let Some(branches) = branches {
            for (kind, name, hits) in [
                (dettato::drums::ModelKind::Kit, "kit", branches.kit),
                (
                    dettato::drums::ModelKind::Orchestral,
                    "orchestral",
                    branches.orchestral,
                ),
            ] {
                cancelled(stop)?;
                let (count, hex) =
                    diagnostic_drum_midi(hits, source.frames(), source.rate() as usize, stop)?;
                eprintln!(
                    r#"{{"drum_branch":"{name}","selected":{},"notes":{count},"midi_hex":"{hex}"}}"#,
                    branches.selected == kind
                );
            }
            for (margin, hits) in [5, 10, 15].into_iter().zip(branches.filtered) {
                cancelled(stop)?;
                let (count, hex) =
                    diagnostic_drum_midi(hits, source.frames(), source.rate() as usize, stop)?;
                eprintln!(
                    r#"{{"drum_confidence":"selected-margin-v1","margin_percent":{margin},"notes":{count},"midi_hex":"{hex}"}}"#
                );
            }
        }
        let option =
            |value: Option<usize>| value.map_or_else(|| "null".to_owned(), |n| n.to_string());
        for batch in batches {
            cancelled(stop)?;
            let stage = batch.phase.name();
            eprintln!(
                r#"{{"note_trace":"{stage}","count":{},"clock":"source-seconds"}}"#,
                batch.rows.len()
            );
            for (index, row) in batch.rows.iter().enumerate() {
                cancelled(stop)?;
                eprintln!(
                    r#"{{"note_trace_row":"{stage}","index":{index},"source":{},"on":{},"off":{},"pitch":{},"confidence":{},"slot":{},"velocity_proxy":{}}}"#,
                    option(row.source),
                    row.on,
                    row.off,
                    row.pitch,
                    row.confidence,
                    option(row.slot.map(usize::from)),
                    option(row.velocity_proxy.map(usize::from))
                );
            }
        }
        result
    } else {
        engine.run_wav(&mut source, stop, progress)?
    };
    eprintln!(
        r#"{{"stage":"stitched","elapsed_ms":{}}}"#,
        started.elapsed().as_millis()
    );
    for (index, info) in result.segments.iter().enumerate() {
        let model = match info.drum_model {
            None => "null",
            Some(dettato::drums::ModelKind::Kit) => "\"kit\"",
            Some(dettato::drums::ModelKind::Orchestral) => "\"orchestral\"",
        };
        let router = info
            .router
            .map_or_else(|| "null".to_owned(), |v| v.to_string());
        eprintln!(
            r#"{{"segment_info":{},"core":[{},{}],"context":[{},{}],"tuning_cents":{},"transcribed":{},"repaired":{},"inserted":{},"dropped":{},"merged_duplicates":{},"drum_hits":{},"drum_model":{model},"router":{router}}}"#,
            index + 1,
            info.core.start,
            info.core.end,
            info.context.start,
            info.context.end,
            info.tuning_cents,
            info.transcribed,
            info.repaired,
            info.inserted,
            info.dropped,
            info.merged_duplicates,
            info.drum_hits
        );
    }
    eprintln!(
        r#"{{"stitch_info":"source-samples-v1","frames":{},"rate":{},"segments":{},"duplicates":{},"continuations":{},"notes":{}}}"#,
        source.frames(),
        result.source_rate,
        result.segments.len(),
        result.song.duplicates,
        result.song.continuations,
        result.song.notes.len()
    );
    if let Some(warning) = result.drum_warning {
        eprintln!("{warning}");
    }
    let engine_name = if lossless_proof {
        "dettato-native-lossless-proof"
    } else if lossless {
        "dettato-native-lossless"
    } else if acoustic == AcousticMode::V1 {
        "dettato-native-acoustic"
    } else {
        "dettato-native"
    };
    if acoustic != AcousticMode::None {
        cancelled(stop)?;
        if result.segments.len() != 1 {
            return Err("Диагностика Dettato принимает один сегмент".into());
        }
        let start = Instant::now();
        let rate = source.rate();
        let pcm = source.read_range(0..source.frames(), stop)?;
        let cents = result.segments[0].tuning_cents;
        if acoustic == AcousticMode::Study {
            let study = dettato::acoustic::propose_study(&pcm, rate, cents, &result.song, stop)?;
            let elapsed = start.elapsed().as_millis();
            let counts = study
                .decisions
                .counts()
                .map(|(name, count)| format!(r#""{name}":{count}"#))
                .collect::<Vec<_>>()
                .join(",");
            eprintln!(r#"{{"acoustic_decisions":"release-v4","counts":{{{counts}}}}}"#);
            for (name, proposals, velocity, duration) in [
                ("v1", &study.v1, true, true),
                ("velocity_only", &study.v1, true, false),
                ("release_v2", &study.v2, false, true),
                ("combined_v2", &study.v2, true, true),
                ("release_v3", &study.v3, false, true),
                ("combined_v3", &study.v3, true, true),
                ("release_v4", &study.v4, false, true),
                ("combined_v4", &study.v4, true, true),
            ] {
                study_variant(
                    &result.song,
                    proposals,
                    name,
                    velocity,
                    duration,
                    elapsed,
                    stop,
                )?;
            }
        } else {
            let proposals = dettato::acoustic::propose(&pcm, rate, cents, &result.song, stop)?;
            let summary = dettato::acoustic::apply(&mut result.song, &proposals, true, true, stop)?;
            eprintln!(
                r#"{{"acoustic_receipt":"relative-envelope-v1","examined":{},"eligible_attacks":{},"velocity_changed":{},"offset_changed":{},"elapsed_ms":{},"absolute_velocity":false}}"#,
                summary.examined,
                summary.eligible_attacks,
                summary.velocity_changed,
                summary.offset_changed,
                start.elapsed().as_millis()
            );
        }
    }
    // Explicit proof only: both archives come from this single inference.
    // Keep raw intended intervals, not an attempted reconstruction from MIDI.
    if lossless_proof {
        cancelled(stop)?;
        let ordinary = result.song.midi()?;
        let hex = diagnostic_midi_hex(
            ordinary.as_ref().map(|midi| midi.transcription.as_slice()),
            stop,
        )?;
        eprintln!(
            r#"{{"fifo_proof":"raw-intervals-v1","count":{},"duration":{},"ordinary_hex":"{hex}"}}"#,
            result.song.notes.len(),
            result.song.duration
        );
        for (index, row) in result.song.notes.iter().enumerate() {
            cancelled(stop)?;
            eprintln!(
                r#"{{"fifo_row":{index},"drum":{},"program":{},"pitch":{},"on":{},"off":{},"velocity":{}}}"#,
                row.drum,
                row.program,
                row.note.pitch,
                row.note.start,
                row.note.end,
                row.note.velocity
            );
        }
    }
    let midi = if lossless {
        result.song.midi_lossless(stop)?
    } else {
        result.song.midi()?
    };
    let Some(midi) = midi else {
        println!(r#"{{"status":"no_notes","engine":"{engine_name}","notes":0}}"#);
        return Ok(3);
    };
    // Preserve the complete instrument/port SMF; the existing writer
    // may provide a separate piano projection for Studio later.
    if midi.transcription.get(..4) != Some(b"MThd")
        || midi.transcription.get(8..10) != Some(&[0, 1])
    {
        return Err("Ошибка проверки результата MIDI Dettato".into());
    }
    publish(output, &midi.transcription, stop)?;
    println!(
        r#"{{"status":"completed","engine":"{engine_name}","source_rate":{},"segments":{},"notes":{}}}"#,
        result.source_rate,
        result.segments.len(),
        result.song.notes.len()
    );
    Ok(0)
}

fn run() -> Result<u8, String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args
        .first()
        .is_some_and(|arg| arg == "--dettato-frontend-proof")
    {
        return match args.as_slice() {
            [_, input] => frontend_proof::run(Path::new(input), None),
            [_, input, models] => frontend_proof::run(Path::new(input), Some(Path::new(models))),
            _ => Err(USAGE.into()),
        };
    }
    if let [command, root] = args.as_slice()
        && (command == "--dettato-check-models" || command == "--dettato-check-graph")
    {
        let graph = command == "--dettato-check-graph";
        let cancel = AtomicBool::new(false);
        let root = Path::new(root);
        dettato::assets::preflight(root, &cancel)?;
        // Only issue a receipt after all four verified pairs parse. Retain
        // just counts, not the raw checkpoint buffers or temporary graphs.
        let ids = dettato::assets::ids();
        let mut counts = Vec::with_capacity(ids.len());
        for id in ids {
            let model = dettato::assets::load_pair(root, id, &cancel)?;
            let index = model.tensors(&cancel)?;
            if graph && model.id == "dettato" {
                let cfg = dettato::network::Config::from_json(&model.config)?;
                dettato::transcriber::Thresholds::from_json(&model.config)?;
                // Every configured LaneNet parameter must exist with the
                // correct shape. Do not run the network or write files.
                dettato::network::Network::load(&cfg, &index, &cancel)?;
            } else if graph && model.id == "dettato-evidence" {
                let cfg = dettato::repair_model::Config::from_json(&model.config)?;
                dettato::repair::Thresholds::from_json(&model.config)?;
                dettato::repair_model::Model::load(&cfg, &index, &cancel)?;
            } else if graph && model.id == "dettato-grouper" {
                let cfg = dettato::grouper_model::Config::from_json(&model.config)?;
                dettato::grouper::Config::from_json(&model.config)?;
                dettato::grouper_decode::Config::from_json(&model.config)?;
                dettato::grouper_model::Model::load(&cfg, &index, &cancel)?;
            } else if graph && model.id == "dettato-drums" {
                let cfg = dettato::drum_model::Config::from_json(&model.config)?;
                dettato::drum_model::Model::load(&cfg, &index, &cancel)?;
            }
            counts.push((model.id, index.tensor_count(), index.data_bytes()));
        }
        for (id, tensors, bytes) in counts {
            println!("model={id};tensors={tensors};data.bytes={bytes}");
        }
        if graph {
            println!("status=verified-dettato-four-graphs;inference=none;writes=none");
        } else {
            println!("status=verified-dettato-containers;inference=none;writes=none");
        }
        return Ok(0);
    }
    if !(args.len() == 4 || args.len() == 6 && args[4] == "--cancel-file") {
        return Err(USAGE.into());
    }
    let run_task = if args[0] == "--basic-pitch" {
        task as fn(&Path, &Path, &Path, &AtomicBool) -> Result<u8, String>
    } else if args[0] == "--dettato-native-context-labels" {
        native_context_labels_task
    } else if args[0] == "--dettato-context-labels" {
        context_labels_task
    } else if args[0] == "--dettato-native" {
        dettato_task
    } else if args[0] == "--dettato-native-lossless" {
        dettato_lossless_task
    } else if args[0] == "--dettato-native-lossless-proof" {
        dettato_lossless_proof_task
    } else if args[0] == "--dettato-native-trace" {
        dettato_trace_task
    } else if args[0] == "--dettato-native-instrument-study" {
        dettato_instrument_study_task
    } else if args[0] == "--dettato-native-instrument-scope" {
        dettato_instrument_scope_task
    } else if args[0] == "--dettato-native-acoustic" {
        dettato_acoustic_task
    } else if args[0] == "--dettato-native-acoustic-study" {
        dettato_acoustic_study_task
    } else {
        return Err(USAGE.into());
    };
    let (model, input, output) = (
        Path::new(&args[1]),
        Path::new(&args[2]),
        Path::new(&args[3]),
    );
    let ext = output.extension().and_then(|s| s.to_str()).unwrap_or("");
    if !(ext.eq_ignore_ascii_case("mid") || ext.eq_ignore_ascii_case("midi")) {
        return Err(USAGE.into());
    }
    if output.try_exists().map_err(|_| BUSY)? {
        return Err(BUSY.into());
    }
    let stop = AtomicBool::new(false);
    let Some(flag) = args.get(5).map(PathBuf::from) else {
        return run_task(model, input, output, &stop);
    };
    if flag.try_exists().unwrap_or(true) {
        return Err(CANCELLED.into());
    }
    let (finish, rx) = mpsc::channel();
    std::thread::scope(|scope| {
        let cancel = &stop;
        scope.spawn(move || {
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                rx.recv_timeout(Duration::from_millis(15))
            {
                if flag.try_exists().unwrap_or(true) {
                    cancel.store(true, Ordering::Release);
                    break;
                }
            }
        });
        let result = run_task(model, input, output, &stop);
        let _ = finish.send(());
        result
    })
}
fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(s) if s == CANCELLED => {
            println!(r#"{{"status":"cancelled"}}"#);
            ExitCode::from(130)
        }
        Err(s) => {
            eprintln!("{s}");
            println!(r#"{{"status":"error"}}"#);
            ExitCode::FAILURE
        }
    }
}
