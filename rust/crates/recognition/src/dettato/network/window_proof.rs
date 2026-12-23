//! Independent bit identity for the explicit original-model comparison.
//! No raw tensor is serialized, and no hashing is added to normal playback.
use super::super::{
    INVALID, check, parallel, taps,
    transcriber::{Frame, Maps, paired::Stats},
};
use pianino_midi::project_file::Sha256;
use std::sync::{OnceLock, atomic::AtomicBool};

fn hex(digest: [u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn maps_digest(frames: &[Frame], stop: &AtomicBool) -> Result<String, String> {
    let mut digest = Sha256::new();
    let mut bytes = [0u8; 6 * 88 * 4];
    for frame in frames {
        check(stop)?;
        for (dst, value) in bytes.chunks_exact_mut(4).zip(frame.as_flattened()) {
            dst.copy_from_slice(&value.to_bits().to_le_bytes());
        }
        digest.update(&bytes).map_err(|_| INVALID)?;
    }
    Ok(hex(digest.finish()))
}

fn tap_digest(tap: &taps::Tap, stop: &AtomicBool) -> Result<String, String> {
    let [frames, lanes, channels] = tap.shape();
    let mut bytes = [0u8; 1024];
    if channels > bytes.len() / 2 {
        return Err(INVALID.into());
    }
    let mut digest = Sha256::new();
    for frame in 0..frames {
        check(stop)?;
        for lane in 0..lanes {
            let row = tap.row_bits(frame, lane).ok_or(INVALID)?;
            let bytes = &mut bytes[..channels * 2];
            for (dst, value) in bytes.chunks_exact_mut(2).zip(row) {
                dst.copy_from_slice(&value.to_le_bytes());
            }
            digest.update(bytes).map_err(|_| INVALID)?;
        }
    }
    Ok(hex(digest.finish()))
}

pub(super) fn report(
    maps: &Maps,
    taps: &taps::Averaged,
    stats: Stats,
    cap: usize,
    stop: &AtomicBool,
) -> Result<(), String> {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED
        .get_or_init(|| std::env::var("PIANINO_DETTATO_WINDOW_REPORT").as_deref() == Ok("1"))
    {
        return Ok(());
    }
    let all = maps_digest(&maps.all, stop)?;
    let alternate = maps_digest(&maps.alternate, stop)?;
    let hidden = tap_digest(&taps.hidden, stop)?;
    let alt_hidden = tap_digest(&taps.alternate_hidden, stop)?;
    let stem = tap_digest(&taps.alternate_stem, stop)?;
    eprintln!(
        r#"{{"window_workers":true,"windows":{},"pairs":{},"inner_cap":{},"worker_cap":{cap},"owner_partition":{},"maps":["{all}","{alternate}"],"taps":["{hidden}","{alt_hidden}","{stem}"]}}"#,
        stats.windows,
        stats.pairs,
        stats.inner_cap,
        parallel::owner_partition()
    );
    check(stop)
}
