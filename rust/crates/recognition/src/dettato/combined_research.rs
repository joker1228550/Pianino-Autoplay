//! Bounded feature-only receipts from the actual consumed research engine.
//! No checkpoint is stored or exposed; only the canonical in-memory payload
//! hash, actual padded feature hashes and source/retuned clocks are retained.
use super::{
    Chunk, INVALID, Track, check, checkpoint, engine::SegmentInfo, frontend::Features,
    resample::Retuned,
};
use pianino_midi::project_file::sha256;
use std::{cell::RefCell, sync::atomic::AtomicBool};

const MAX_WINDOWS: usize = 32;

struct Context {
    source: [u8; 32],
    source_frames: usize,
    retuned: [u8; 32],
    retuned_frames: usize,
    tuning: [u64; 4],
    lane: Vec<String>,
    grouper: Vec<String>,
}

struct Capture {
    identity: checkpoint::Identity,
    current: Option<Context>,
    rows: Vec<String>,
}

thread_local! {
    static CAPTURE: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|v| format!("{v:02x}")).collect()
}

pub struct Guard {
    finished: bool,
}

impl Guard {
    pub fn begin(frames: usize, rate: u32, source_sha: [u8; 32]) -> Result<Self, String> {
        // Only the short 16 kHz pitched study; percussion and a second
        // source format are separate research cohorts.
        if rate != 16_000 || frames == 0 || frames > rate as usize * 20 {
            return Err("Исследование комбинированной математики: до 20 секунд, 16 кГц".into());
        }
        CAPTURE.with(|slot| {
            let mut slot = slot.try_borrow_mut().map_err(|_| INVALID)?;
            if slot.is_some() {
                return Err(INVALID.into());
            }
            let identity =
                checkpoint::Identity::new([0x34; 32], source_sha, frames, rate, Some(rate))?;
            *slot = Some(Capture {
                identity,
                current: None,
                rows: Vec::new(),
            });
            Ok(Self { finished: false })
        })
    }

    pub fn finish(mut self, segments: usize) -> Result<String, String> {
        let capture = CAPTURE.with(|slot| slot.borrow_mut().take().ok_or(INVALID))?;
        self.finished = true;
        if capture.current.is_some()
            || capture.rows.len() != segments
            || segments != capture.identity.segments()
        {
            return Err(INVALID.into());
        }
        Ok(format!("[{}]", capture.rows.join(",")))
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if !self.finished {
            CAPTURE.with(|slot| {
                slot.borrow_mut().take();
            });
        }
    }
}

pub(super) fn context_start(
    source: &[f32],
    rate: u32,
    prepared: &Retuned,
    stop: &AtomicBool,
) -> Result<(), String> {
    CAPTURE.with(|slot| {
        let mut slot = slot.try_borrow_mut().map_err(|_| INVALID)?;
        let Some(capture) = slot.as_mut() else {
            return Ok(());
        };
        if rate != 16_000 || capture.current.is_some() || capture.rows.len() >= 2 {
            return Err(INVALID.into());
        }
        check(stop)?;
        let tuning = prepared.tuning;
        capture.current = Some(Context {
            source: checkpoint::pcm_digest(source, stop)?,
            source_frames: source.len(),
            retuned: checkpoint::pcm_digest(&prepared.pcm, stop)?,
            retuned_frames: prepared.pcm.len(),
            tuning: [tuning.cents, tuning.strength, tuning.shift, tuning.ratio].map(f64::to_bits),
            lane: Vec::new(),
            grouper: Vec::new(),
        });
        Ok(())
    })
}

pub(super) fn features(
    lane: bool,
    input: &[f32],
    output: &Features,
    stop: &AtomicBool,
) -> Result<(), String> {
    CAPTURE.with(|slot| {
        let mut slot = slot.try_borrow_mut().map_err(|_| INVALID)?;
        let Some(capture) = slot.as_mut() else {
            return Ok(());
        };
        let context = capture.current.as_mut().ok_or(INVALID)?;
        let rows = if lane {
            &mut context.lane
        } else {
            &mut context.grouper
        };
        if rows.len() >= MAX_WINDOWS {
            return Err(INVALID.into());
        }
        let pcm = hex(&checkpoint::pcm_digest(input, stop)?);
        let power = hex(&checkpoint::pcm_digest(output.extended_power(), stop)?);
        let log = hex(&checkpoint::pcm_digest(output.log_power(), stop)?);
        rows.push(format!(
            r#"{{"window":{},"frames":{},"channels":{},"extended_bins":{},"pcm_frames":{},"pcm_sha256":"{pcm}","linear_sha256":"{power}","log_sha256":"{log}"}}"#,
            rows.len() + 1,
            output.frames,
            output.channels,
            output.extended_bins,
            input.len()
        ));
        Ok(())
    })
}

pub(super) fn context_finish(
    chunk: &Chunk,
    tracks: &[Track],
    info: &SegmentInfo,
    stop: &AtomicBool,
) -> Result<(), String> {
    CAPTURE.with(|slot| {
        let mut slot = slot.try_borrow_mut().map_err(|_| INVALID)?;
        let Some(capture) = slot.as_mut() else {
            return Ok(());
        };
        let current = capture.current.take().ok_or(INVALID)?;
        if current.source_frames != chunk.context.len()
            || current.lane.is_empty()
            || current.grouper.is_empty()
        {
            return Err(INVALID.into());
        }
        // Historical PNDTCHK1 serialization is used in memory only, never
        // as a reusable checkpoint or a research CPU identity grant.
        let bytes =
            capture
                .identity
                .encode_cancellable(capture.rows.len(), current.source, tracks, info, stop)?;
        if bytes.len() < 116 || &bytes[..8] != b"PNDTCHK1" {
            return Err(INVALID.into());
        }
        let payload = sha256(&bytes[108..]);
        if bytes[76..108] != payload {
            return Err(INVALID.into());
        }
        let excluding_cents = sha256(&bytes[116..]);
        let [a, b, c, d] = current.tuning;
        capture.rows.push(format!(
            r#"{{"segment":{},"core":[{},{}],"context":[{},{}],"source_frames":{},"source_pcm_sha256":"{}","retuned_frames":{},"retuned_pcm_sha256":"{}","tuning_bits":["{a:016x}","{b:016x}","{c:016x}","{d:016x}"],"lane":[{}],"grouper":[{}],"payload_bytes":{},"payload_sha256":"{}","payload_without_cents_sha256":"{}"}}"#,
            capture.rows.len()+1,
            chunk.core.start,
            chunk.core.end,
            chunk.context.start,
            chunk.context.end,
            current.source_frames,
            hex(&current.source),
            current.retuned_frames,
            hex(&current.retuned),
            current.lane.join(","),
            current.grouper.join(","),
            bytes.len()-108,
            hex(&payload),
            hex(&excluding_cents),
        ));
        Ok(())
    })
}
