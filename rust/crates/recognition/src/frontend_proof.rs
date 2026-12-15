//! Explicit bounded, read-only frontend comparison. No weights, inference,
//! MIDI output or changes to the production decoder. Unpadded source contexts
//! are diagnostic controls, not the exact padded neural network windows.
use pianino_recognition::{
    audio,
    dettato::{assets, checkpoint, chunks_at_rate, frontend, resample},
};
use std::{path::Path, sync::atomic::AtomicBool};

fn hash(values: &[f32], stop: &AtomicBool) -> Result<String, String> {
    Ok(checkpoint::pcm_digest(values, stop)?
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect())
}

fn context(
    pcm: &[f32],
    rate: u32,
    lane: &frontend::Plan,
    grouper: &frontend::Plan,
    stop: &AtomicBool,
) -> Result<String, String> {
    let source = hash(pcm, stop)?;
    let mono = resample::convert(pcm, f64::from(rate), 16000., stop)?;
    let mono_sha = hash(&mono, stop)?;
    // Same production pitched path, with a same-rate copy after the
    // explicit first conversion, so tuning and retuning are not duplicated.
    let prepared = resample::pitched(&mono, 16000, stop)?;
    let tune = prepared.tuning;
    let retuned = hash(&prepared.pcm, stop)?;
    let (lane_shape, lane_log, lane_power) = {
        let f = lane.compute(&prepared.pcm, stop)?;
        (
            [f.channels, f.frames, f.extended_bins],
            hash(f.log_power(), stop)?,
            hash(f.extended_power(), stop)?,
        )
    };
    let (grouper_shape, grouper_log, grouper_power) = {
        let f = grouper.compute_grouper(&prepared.pcm, stop)?;
        (
            [f.channels, f.frames, f.extended_bins],
            hash(f.log_power(), stop)?,
            hash(f.extended_power(), stop)?,
        )
    };
    Ok(format!(
        r#""source_pcm":"{source}","mono_pcm":"{mono_sha}","mono_frames":{},"tuning_bits":["{:016x}","{:016x}","{:016x}","{:016x}"],"retuned_pcm":"{retuned}","retuned_frames":{},"lane_shape":{:?},"lane_log":"{lane_log}","lane_power":"{lane_power}","grouper_shape":{:?},"grouper_log":"{grouper_log}","grouper_power":"{grouper_power}""#,
        mono.len(),
        tune.cents.to_bits(),
        tune.strength.to_bits(),
        tune.shift.to_bits(),
        tune.ratio.to_bits(),
        prepared.pcm.len(),
        lane_shape,
        grouper_shape
    ))
}

pub(super) fn run(input: &Path, models: Option<&Path>) -> Result<u8, String> {
    let stop = AtomicBool::new(false);
    let mut source = audio::SourceWav::open(input, &stop)?;
    let rate = source.rate();
    let frames = source.frames();
    if frames < rate as usize / 10 || frames > 32 * rate as usize {
        return Err("Диагностика принимает запись от 0,1 до 32 секунд".into());
    }
    let (cfg, config) = if let Some(root) = models {
        (
            frontend::Config::from_json(&assets::load_config(root, "dettato", &stop)?)?,
            "pinned-lanenet-context",
        )
    } else {
        (frontend::Config::default(), "default-context")
    };
    let lane = frontend::Plan::new(&cfg)?;
    let grouper = frontend::Plan::new(&frontend::Config::default())?;
    let mut rows = Vec::new();
    for chunk in chunks_at_rate(frames, rate as usize)? {
        let pcm = source.read_range(chunk.context.clone(), &stop)?;
        let proof = context(&pcm, rate, &lane, &grouper, &stop)?;
        rows.push(format!(
            r#"{{"core":[{},{}],"context":[{},{}],{proof}}}"#,
            chunk.core.start, chunk.core.end, chunk.context.start, chunk.context.end
        ));
    }
    println!(
        r#"{{"schema":"pianino-dettato-frontend-proof-v1","source_rate":{rate},"source_frames":{frames},"config":"{config}","contexts":[{}],"inference":false,"writes":false}}"#,
        rows.join(",")
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontend_context_is_repeatable_and_cancelled_without_weights() {
        let stop = AtomicBool::new(false);
        let lane = frontend::Plan::new(&frontend::Config::default()).unwrap();
        let pcm: Vec<_> = (0..16000)
            .map(|i| (i % 127) as f32 / 127. - 0.5)
            .collect();
        let first = context(&pcm, 16000, &lane, &lane, &stop).unwrap();
        assert_eq!(first, context(&pcm, 16000, &lane, &lane, &stop).unwrap());
        let mut changed = pcm;
        changed[17] = 0.75;
        assert_ne!(
            first,
            context(&changed, 16000, &lane, &lane, &stop).unwrap()
        );
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(context(&changed, 16000, &lane, &lane, &stop).is_err());
    }
}
