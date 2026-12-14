//! Explicit experimental native Dettato engine: all four pinned graphs,
//! original-rate PCM ranges, bounded contexts and stitched SMF1 output.
//! No fallback, no automatic activation in Neon, no network or writes.
use super::{
    Chunk, INVALID, RATE, Stitched, Track, assets, check, chunks_at_rate,
    drum_features::{self, Preparation},
    drum_model, drum_warning, drums,
    pitched::{self, Pitched},
    resample, stitch_at_rate,
};
use crate::audio::SourceWav;
use std::{ops::Range, path::Path, sync::atomic::AtomicBool};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Read,
    Transcriber,
    Evidence,
    Grouper,
    Drums,
    ChunkComplete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// One-based segment index, completion only at ChunkComplete.
    pub segment: usize,
    pub total: usize,
    pub stage: Stage,
}

#[derive(Debug)]
pub struct SegmentInfo {
    pub core: Range<usize>,
    pub context: Range<usize>,
    pub tuning_cents: f64,
    pub transcribed: usize,
    pub repaired: usize,
    pub inserted: usize,
    pub dropped: usize,
    pub merged_duplicates: usize,
    pub drum_hits: usize,
    pub drum_model: Option<drums::ModelKind>,
    pub router: Option<f64>,
}

pub struct ResultSong {
    pub song: Stitched,
    pub segments: Vec<SegmentInfo>,
    pub source_rate: u32,
    pub original_rate: Option<u32>,
    pub drum_warning: Option<&'static str>,
}

pub struct Engine {
    pitched: Pitched,
    drums: drum_model::Model,
    drum_front: drum_features::Plan,
}

impl Engine {
    /// Construct models once from the same verified byte strings.
    pub fn open(root: &Path, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        let pairs = assets::load(root, stop)?;
        let pitched = Pitched::from_pairs(&pairs, stop)?;
        let d = pairs
            .iter()
            .find(|p| p.id == "dettato-drums")
            .ok_or(INVALID)?;
        let cfg = drum_model::Config::from_json(&d.config)?;
        let drums = drum_model::Model::load(&cfg, &d.tensors(stop)?, stop)?;
        drop(pairs);
        let drum_front = drum_features::Plan::new(stop)?;
        check(stop)?;
        Ok(Self {
            pitched,
            drums,
            drum_front,
        })
    }

    /// A direct WAV has known source rate. For a previously converted
    /// recording use run_ranges and supply its original rate separately.
    pub fn run_wav(
        &self,
        source: &mut SourceWav,
        stop: &AtomicBool,
        progress: impl FnMut(Progress),
    ) -> Result<ResultSong, String> {
        let rate = source.rate();
        self.run_ranges(
            source.frames(),
            rate,
            Some(rate),
            stop,
            |range| source.read_range(range, stop),
            progress,
        )
    }

    /// The original sample clock determines duration and ownership;
    /// every chunk reads only its real context. Original rate controls
    /// drum eligibility independently of the stored PCM sampling rate.
    pub fn run_ranges(
        &self,
        samples: usize,
        rate: u32,
        original_rate: Option<u32>,
        stop: &AtomicBool,
        read: impl FnMut(Range<usize>) -> Result<Vec<f32>, String>,
        progress: impl FnMut(Progress),
    ) -> Result<ResultSong, String> {
        process(
            samples,
            rate,
            original_rate,
            stop,
            read,
            progress,
            |chunk, pcm, emit| {
                let (tuning, result) = self.pitched.run_source_pcm(pcm, rate, stop, |stage| {
                    let stage = match stage {
                        pitched::Stage::Transcriber => Stage::Transcriber,
                        pitched::Stage::Evidence => Stage::Evidence,
                        pitched::Stage::Grouper => Stage::Grouper,
                        pitched::Stage::Complete => return,
                    };
                    emit(stage);
                })?;
                let mut tracks = result.tracks;
                let mut info = SegmentInfo {
                    core: chunk.core.clone(),
                    context: chunk.context.clone(),
                    tuning_cents: tuning.cents,
                    transcribed: result.transcribed,
                    repaired: result.repaired,
                    inserted: result.inserted,
                    dropped: result.dropped,
                    merged_duplicates: result.merged_duplicates,
                    drum_hits: 0,
                    drum_model: None,
                    router: None,
                };
                if source_drum_warning(rate, original_rate).is_none() {
                    check(stop)?;
                    emit(Stage::Drums);
                    check(stop)?;
                    // Only the pitched branch uses tuning. Percussion stays
                    // on the original time axis, with its own level gain.
                    let converted;
                    let high = if rate as usize == RATE {
                        pcm
                    } else {
                        converted = resample::convert(pcm, f64::from(rate), RATE as f64, stop)?;
                        &converted
                    };
                    match self.drum_front.prepare(high, original_rate, stop)? {
                        Preparation::Ready(features) => {
                            let decoded = self.drums.predict(&features, stop)?;
                            info.drum_model = Some(decoded.which);
                            info.router = Some(decoded.router);
                            if let Some(track) = decoded.track {
                                info.drum_hits = track.notes.len();
                                tracks.push(track);
                            }
                        }
                        Preparation::Short => {}
                        Preparation::Skipped(_) => return Err(INVALID.into()),
                    }
                }
                check(stop)?;
                Ok((tracks, info))
            },
        )
    }
}

fn source_drum_warning(rate: u32, original_rate: Option<u32>) -> Option<&'static str> {
    drum_warning(original_rate).or_else(|| {
        (rate < 40_000).then_some(
            "Ударные пропущены. Текущая копия записи не содержит исходных высоких частот.",
        )
    })
}

// Injectable boundary for verification with deterministic local fixtures.
// The production closure above always calls all eligible actual graphs.
fn process(
    samples: usize,
    rate: u32,
    original_rate: Option<u32>,
    stop: &AtomicBool,
    mut read: impl FnMut(Range<usize>) -> Result<Vec<f32>, String>,
    mut progress: impl FnMut(Progress),
    mut evaluate: impl FnMut(
        &Chunk,
        &[f32],
        &mut dyn FnMut(Stage),
    ) -> Result<(Vec<Track>, SegmentInfo), String>,
) -> Result<ResultSong, String> {
    check(stop)?;
    if original_rate.is_some_and(|r| !(8000..=192000).contains(&r)) {
        return Err(INVALID.into());
    }
    let total = chunks_at_rate(samples, rate as usize)?.len();
    let mut segments = Vec::with_capacity(total);
    let song = stitch_at_rate(samples, rate as usize, stop, |chunk| {
        let segment = segments.len() + 1;
        let mut emit = |stage| {
            progress(Progress {
                segment,
                total,
                stage,
            })
        };
        emit(Stage::Read);
        check(stop)?;
        let pcm = read(chunk.context.clone())?;
        if pcm.len() != chunk.context.len() {
            return Err(INVALID.into());
        }
        super::spectral::validate_pcm_limit(&pcm, 1, 25 * rate as usize, stop)?;
        let (tracks, info) = evaluate(chunk, &pcm, &mut emit)?;
        check(stop)?;
        if info.core != chunk.core
            || info.context != chunk.context
            || !info.tuning_cents.is_finite()
        {
            return Err(INVALID.into());
        }
        segments.push(info);
        emit(Stage::ChunkComplete);
        check(stop)?;
        Ok(tracks)
    })?;
    check(stop)?;
    Ok(ResultSong {
        song,
        segments,
        source_rate: rate,
        original_rate,
        drum_warning: source_drum_warning(rate, original_rate),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn receipt(c: &Chunk) -> SegmentInfo {
        SegmentInfo {
            core: c.core.clone(),
            context: c.context.clone(),
            tuning_cents: 0.,
            transcribed: 0,
            repaired: 0,
            inserted: 0,
            dropped: 0,
            merged_duplicates: 0,
            drum_hits: 0,
            drum_model: None,
            router: None,
        }
    }

    #[test]
    fn source_clock_exact_tail_context_ownership_and_midi() {
        let stop = AtomicBool::new(false);
        let rate = 48000u32;
        let n = 16 * rate as usize + 1;
        let mut ranges = Vec::new();
        let mut progress = Vec::new();
        let out = process(
            n,
            rate,
            Some(48000),
            &stop,
            |r| {
                let len = r.len();
                ranges.push(r);
                Ok(vec![0.; len])
            },
            |p| progress.push(p),
            |c, pcm, emit| {
                assert_eq!(pcm.len(), c.context.len());
                emit(Stage::Transcriber);
                let note = if c.core.start == 0 {
                    vec![[15.98, 16.1, 60., 80.]]
                } else {
                    vec![[3.98, 4.1, 60., 90.]]
                };
                Ok((
                    vec![Track {
                        program: 0,
                        drum: false,
                        name: None,
                        notes: note,
                    }],
                    receipt(c),
                ))
            },
        )
        .unwrap();
        assert_eq!(ranges, [0..n, 12 * rate as usize..n]);
        assert_eq!(out.segments.len(), 2);
        assert_eq!(out.song.duration, n as f64 / f64::from(rate));
        assert_eq!(out.song.notes.len(), 1);
        assert!(out.song.notes[0].note.end <= out.song.duration);
        assert_eq!(out.song.notes[0].note.pitch, 60);
        assert_eq!(
            progress.last().unwrap(),
            &Progress {
                segment: 2,
                total: 2,
                stage: Stage::ChunkComplete
            }
        );
        let midi = out.song.midi().unwrap().unwrap();
        assert_eq!(&midi.transcription[8..10], &[0, 1]);
    }

    #[test]
    fn bad_ranges_and_cancellation_fail_closed() {
        let stop = AtomicBool::new(false);
        assert!(
            process(
                10,
                44100,
                None,
                &stop,
                |_| Ok(vec![0.; 9]),
                |_| {},
                |_, _, _| unreachable!()
            )
            .is_err()
        );
        let result = process(
            10,
            44100,
            None,
            &stop,
            |r| Ok(vec![0.; r.len()]),
            |p| {
                if p.stage == Stage::ChunkComplete {
                    stop.store(true, Ordering::Release);
                }
            },
            |c, _, _| Ok((Vec::new(), receipt(c))),
        );
        assert_eq!(result.err().as_deref(), Some(crate::CANCELLED));
        stop.store(false, Ordering::Release);
        let out = process(
            10,
            22050,
            None,
            &stop,
            |r| Ok(vec![0.; r.len()]),
            |_| {},
            |c, _, _| Ok((Vec::new(), receipt(c))),
        )
        .unwrap();
        assert!(out.drum_warning.is_some());
        assert!(out.song.midi().unwrap().is_none());
        assert!(source_drum_warning(22050, Some(48000)).is_some());
        assert!(source_drum_warning(48000, Some(22050)).is_some());
        assert!(source_drum_warning(48000, Some(48000)).is_none());
        assert!(Engine::open(Path::new(env!("CARGO_MANIFEST_DIR")), &stop).is_err());
    }
}
