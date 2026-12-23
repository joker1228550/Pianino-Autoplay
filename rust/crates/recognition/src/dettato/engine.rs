//! Explicit experimental native Dettato engine: all four pinned graphs,
//! original-rate PCM ranges, bounded contexts and stitched SMF1 output.
//! No fallback, no automatic activation in Neon, no network or writes.
use super::{
    Chunk, INVALID, RATE, Stitched, Track, assets, check,
    checkpoint::{self, Segments},
    chunks_at_rate, diagnostics,
    drum_features::{self, Preparation},
    drum_model, drum_warning, drums, instrument_scope, instrument_study,
    pitched::{self, Pitched},
    resample,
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
    ChunkRestored,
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

/// Research policies are explicit and compiled out of the normal workspace.
#[cfg(feature = "frontend-research")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontendResearchPolicy {
    Native,
    Portable,
    LaneOnly,
    GrouperOnly,
    HistoricalLog,
}

#[cfg(feature = "frontend-research")]
impl FrontendResearchPolicy {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "--native" => Self::Native,
            "--portable" => Self::Portable,
            "--lane-only" => Self::LaneOnly,
            "--grouper-only" => Self::GrouperOnly,
            "--historical-log" => Self::HistoricalLog,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Portable => "portable",
            Self::LaneOnly => "lane-only",
            Self::GrouperOnly => "grouper-only",
            Self::HistoricalLog => "historical-log",
        }
    }

    fn branches(self) -> (bool, bool) {
        match self {
            Self::Native => (false, false),
            Self::Portable => (true, true),
            Self::LaneOnly => (true, false),
            Self::GrouperOnly => (false, true),
            Self::HistoricalLog => (false, false),
        }
    }
}

#[cfg(all(test, feature = "frontend-research"))]
#[test]
fn frontend_research_policy_keeps_the_two_branches_independent() {
    use FrontendResearchPolicy::*;
    for (mode, parts) in [
        (Native, (false, false)),
        (Portable, (true, true)),
        (LaneOnly, (true, false)),
        (GrouperOnly, (false, true)),
        (HistoricalLog, (false, false)),
    ] {
        assert_eq!(mode.branches(), parts);
        assert_eq!(
            FrontendResearchPolicy::parse(&format!("--{}", mode.name())),
            Some(mode)
        );
    }
    for bad in ["", "portable", "--auto", "--resume", "--Portable"] {
        assert_eq!(FrontendResearchPolicy::parse(bad), None);
    }
}

type ContextEvaluator<'a> = dyn FnMut(
        &Chunk,
        &[f32],
        &mut dyn FnMut(Stage),
    ) -> Result<(Vec<Track>, SegmentInfo), String>
    + 'a;

pub struct Engine {
    pitched: Pitched,
    drums: drum_model::Model,
    drum_front: drum_features::Plan,
}

impl Engine {
    /// Construct all models from verified bytes, one raw pair at a time.
    pub fn open(root: &Path, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        assets::preflight(root, stop)?;
        let pitched = Pitched::load_graphs(root, stop)?;
        let drums = {
            let d = assets::load_pair(root, "dettato-drums", stop)?;
            let cfg = drum_model::Config::from_json(&d.config)?;
            drum_model::Model::load(&cfg, &d.tensors(stop)?, stop)?
        };
        let drum_front = drum_features::Plan::new(stop)?;
        super::packed::prepare(stop)?;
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

    /// Consume a newly opened engine for a bounded, direct, read-only
    /// arithmetic A/B. No modified engine can be returned to a queue or
    /// checkpoint caller. Both modes use the same actual padded graphs.
    #[cfg(feature = "frontend-research")]
    pub fn run_wav_frontend_research(
        mut self,
        policy: FrontendResearchPolicy,
        source: &mut SourceWav,
        stop: &AtomicBool,
        progress: impl FnMut(Progress),
    ) -> Result<(ResultSong, Vec<diagnostics::Batch>), String> {
        let rate = source.rate();
        let samples = source.frames();
        if samples > 32 * rate as usize {
            return Err("Исследование Dettato принимает запись до 32 секунд".into());
        }
        let count = chunks_at_rate(samples, rate as usize)?.len();
        let (lane, grouper) = policy.branches();
        self.pitched.select_portable_research(lane, grouper);
        if policy == FrontendResearchPolicy::HistoricalLog {
            self.pitched.select_historical_log_research();
        }
        let mut trace = Vec::with_capacity(3 * count);
        let result = self.run_ranges_inner(
            samples,
            rate,
            Some(rate),
            stop,
            |range| source.read_range(range, stop),
            progress,
            None,
            Some(&mut trace),
            None,
            None,
            None,
            None,
        )?;
        if trace.len() != 3 * count || result.segments.len() != count {
            return Err(INVALID.into());
        }
        Ok((result, trace))
    }

    /// Explicit diagnostic path for one context only. No durable cache
    /// and no trace collection in ordinary recognition.
    pub fn run_wav_traced(
        &self,
        source: &mut SourceWav,
        stop: &AtomicBool,
        progress: impl FnMut(Progress),
    ) -> Result<(ResultSong, Vec<diagnostics::Batch>), String> {
        self.run_wav_traced_with_drums(source, stop, progress)
            .map(|(result, trace, _)| (result, trace))
    }

    pub fn run_wav_traced_with_drums(
        &self,
        source: &mut SourceWav,
        stop: &AtomicBool,
        progress: impl FnMut(Progress),
    ) -> Result<
        (
            ResultSong,
            Vec<diagnostics::Batch>,
            Option<drums::BranchStudy>,
        ),
        String,
    > {
        let rate = source.rate();
        let samples = source.frames();
        if samples > 16 * rate as usize {
            return Err("Диагностика Dettato принимает запись до 16 секунд".into());
        }
        let mut trace = Vec::with_capacity(3);
        let mut drum_branches = None;
        let result = self.run_ranges_inner(
            samples,
            rate,
            Some(rate),
            stop,
            |range| source.read_range(range, stop),
            progress,
            None,
            Some(&mut trace),
            Some(&mut drum_branches),
            None,
            None,
            None,
        )?;
        if trace.len() != 3 || result.segments.len() != 1 {
            return Err(INVALID.into());
        }
        Ok((result, trace, drum_branches))
    }

    /// Explicit, bounded diagnostic. Compute baseline once, collect the
    /// local learned track evidence, and return a separate candidate.
    /// Neither ordinary inference nor the durable queue uses this path.
    pub fn run_wav_instrument_study(
        &self,
        source: &mut SourceWav,
        stop: &AtomicBool,
        progress: impl FnMut(Progress),
    ) -> Result<(ResultSong, instrument_study::Study), String> {
        let rate = source.rate();
        let samples = source.frames();
        if samples <= 16 * rate as usize || samples > instrument_study::MAX_SECONDS * rate as usize
        {
            return Err("Диагностика инструментов принимает запись от 16 до 128 секунд".into());
        }
        let replay = std::env::var("PIANINO_DETTATO_PARTITION_REPLAY").as_deref() == Ok("1");
        if replay && std::env::var("PIANINO_DETTATO_PARTITION_PROBE").as_deref() == Ok("1") {
            return Err("Нельзя совмещать повторное декодирование и независимый probe".into());
        }
        let mut capture = instrument_study::StudyCapture::new(replay);
        let result = self.run_ranges_inner(
            samples,
            rate,
            Some(rate),
            stop,
            |range| source.read_range(range, stop),
            progress,
            None,
            None,
            None,
            Some(&mut capture),
            None,
            None,
        )?;
        if capture.contexts.len() != result.segments.len() {
            return Err(INVALID.into());
        }
        let mut study = instrument_study::reconcile(
            &result.song,
            &capture.contexts,
            rate as usize,
            self.pitched.expected_credit(),
            stop,
        )?;
        if let Some(contexts) = capture.replay {
            study.partition_replay =
                instrument_study::stitch_replays(samples, rate as usize, contexts, stop)?;
        }
        Ok((result, study))
    }

    /// Baseline is the ordinary bounded engine pass. A refused source-wide
    /// decision never substitutes a local label or withholds that baseline.
    pub fn run_wav_instrument_scope(
        &self,
        source: &mut SourceWav,
        stop: &AtomicBool,
        progress: impl FnMut(Progress),
    ) -> Result<(ResultSong, instrument_scope::Study), String> {
        let rate = source.rate();
        let samples = source.frames();
        instrument_scope::preflight(samples, rate, instrument_scope::incompatible_parameters())?;
        let mut capture = instrument_scope::Capture::new(samples, rate);
        let mut trace = instrument_scope::StitchTrace::new();
        let result = self.run_ranges_inner(
            samples,
            rate,
            Some(rate),
            stop,
            |range| source.read_range(range, stop),
            progress,
            None,
            None,
            None,
            None,
            Some(&mut capture),
            Some(&mut trace),
        )?;
        let study = self
            .pitched
            .finish_scope(capture, &result.song, trace, stop)?;
        Ok((result, study))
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
        self.run_ranges_cached(samples, rate, original_rate, stop, read, progress, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run_ranges_cached(
        &self,
        samples: usize,
        rate: u32,
        original_rate: Option<u32>,
        stop: &AtomicBool,
        read: impl FnMut(Range<usize>) -> Result<Vec<f32>, String>,
        progress: impl FnMut(Progress),
        cache: Option<&mut dyn Segments>,
    ) -> Result<ResultSong, String> {
        self.run_ranges_inner(
            samples,
            rate,
            original_rate,
            stop,
            read,
            progress,
            cache,
            None,
            None,
            None,
            None,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_ranges_inner(
        &self,
        samples: usize,
        rate: u32,
        original_rate: Option<u32>,
        stop: &AtomicBool,
        read: impl FnMut(Range<usize>) -> Result<Vec<f32>, String>,
        progress: impl FnMut(Progress),
        cache: Option<&mut dyn Segments>,
        trace: Option<&mut Vec<diagnostics::Batch>>,
        drum_branches: Option<&mut Option<drums::BranchStudy>>,
        instrument_contexts: Option<&mut instrument_study::StudyCapture>,
        scope: Option<&mut instrument_scope::Capture>,
        stitch_trace: Option<&mut instrument_scope::StitchTrace>,
    ) -> Result<ResultSong, String> {
        self.with_context_evaluator(
            rate,
            original_rate,
            stop,
            trace,
            drum_branches,
            instrument_contexts,
            scope,
            |evaluate| {
                process_cached_observed(
                    samples,
                    rate,
                    original_rate,
                    stop,
                    read,
                    progress,
                    cache,
                    evaluate,
                    stitch_trace,
                )
            },
        )
    }

    // The ordinary stitcher and explicit proof partitions share this
    // exact evaluator, rate caches and original four-graph path.
    #[allow(clippy::too_many_arguments)]
    fn with_context_evaluator<T>(
        &self,
        rate: u32,
        original_rate: Option<u32>,
        stop: &AtomicBool,
        mut trace: Option<&mut Vec<diagnostics::Batch>>,
        mut drum_branches: Option<&mut Option<drums::BranchStudy>>,
        mut instrument_contexts: Option<&mut instrument_study::StudyCapture>,
        mut scope: Option<&mut instrument_scope::Capture>,
        run: impl FnOnce(&mut ContextEvaluator<'_>) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut pitched_rate = resample::RateCache::default();
        let mut drum_rate = resample::RateCache::default();
        run(&mut |chunk, pcm, emit| {
                let notify = |stage| {
                    let stage = match stage {
                        pitched::Stage::Transcriber => Stage::Transcriber,
                        pitched::Stage::Evidence => Stage::Evidence,
                        pitched::Stage::Grouper => Stage::Grouper,
                        pitched::Stage::Complete => return,
                    };
                    emit(stage);
                };
                let replay = instrument_contexts
                    .as_ref()
                    .is_some_and(|c| c.replay.is_some());
                let mut observations = instrument_study::FragmentObservation::new(replay);
                let mut scoped_fragment = None;
                let scope_budget = scope
                    .as_ref()
                    .filter(|capture| capture.active())
                    .map(|capture| capture.budget());
                if instrument_contexts.is_some() {
                    instrument_study::trace_source_context(chunk, pcm, rate, stop)?;
                }
                let (tuning, result) = self.pitched.run_source_pcm_inner(
                    pcm,
                    rate,
                    stop,
                    notify,
                    trace.as_deref_mut(),
                    instrument_contexts.is_some().then_some(&mut observations),
                    &mut pitched_rate,
                    scope_budget.map(|budget| (&mut scoped_fragment, budget)),
                )?;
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
                        converted = drum_rate.convert(pcm, f64::from(rate), RATE as f64, stop)?;
                        &converted
                    };
                    match self.drum_front.prepare(high, original_rate, stop)? {
                        Preparation::Ready(features) => {
                            let mut decoded = if drum_branches.is_some() {
                                self.drums.predict_mode(&features, true, stop)?
                            } else {
                                self.drums.predict(&features, stop)?
                            };
                            if let Some(out) = drum_branches.as_deref_mut() {
                                *out = decoded.branches.take();
                            }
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
                if let Some(capture) = instrument_contexts.as_deref_mut() {
                    capture.record(chunk, observations, &tracks, stop)?;
                }
                if let Some(capture) = scope.as_deref_mut() {
                    capture.record(chunk, scoped_fragment, stop)?;
                }
                check(stop)?;
                Ok((tracks, info))
        })
    }

    /// Explicit read-only inference partition. Indices are zero-based
    /// positions in the FULL original source, never re-segmented excerpts.
    /// The caller owns an isolated result store, not a production queue.
    pub fn run_wav_context_slice(
        &self,
        source: &mut SourceWav,
        range: Range<usize>,
        stop: &AtomicBool,
        progress: impl FnMut(Progress),
        save: impl FnMut(usize, [u8; 32], &[Track], &SegmentInfo) -> Result<(), String>,
    ) -> Result<(), String> {
        let rate = source.rate();
        let samples = source.frames();
        self.with_context_evaluator(
            rate,
            Some(rate),
            stop,
            None,
            None,
            None,
            None,
            |evaluate| {
                process_context_slice(
                    samples,
                    rate,
                    range,
                    stop,
                    |window| source.read_range(window, stop),
                    progress,
                    save,
                    evaluate,
                )
            },
        )
    }
}

/// Assemble a complete previously computed context set using the exact
/// ordinary stitcher. Missing or changed blocks cannot invoke inference
/// or produce a partial result in this explicit offline proof path.
pub fn stitch_wav_contexts(
    source: &mut SourceWav,
    stop: &AtomicBool,
    cache: &mut dyn Segments,
) -> Result<ResultSong, String> {
    let rate = source.rate();
    process_cached_observed(
        source.frames(),
        rate,
        Some(rate),
        stop,
        |range| source.read_range(range, stop),
        |_| {},
        Some(cache),
        |_, _, _| Err("Неполный набор исходных контекстов Dettato.".into()),
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn process_context_slice(
    samples: usize,
    rate: u32,
    range: Range<usize>,
    stop: &AtomicBool,
    mut read: impl FnMut(Range<usize>) -> Result<Vec<f32>, String>,
    mut progress: impl FnMut(Progress),
    mut save: impl FnMut(usize, [u8; 32], &[Track], &SegmentInfo) -> Result<(), String>,
    evaluate: &mut ContextEvaluator<'_>,
) -> Result<(), String> {
    check(stop)?;
    let chunks = chunks_at_rate(samples, rate as usize)?;
    let total = chunks.len();
    if range.start >= range.end || range.end > total {
        return Err(INVALID.into());
    }
    for index in range {
        check(stop)?;
        let chunk = &chunks[index];
        let mut emit = |stage| {
            progress(Progress {
                segment: index + 1,
                total,
                stage,
            });
        };
        emit(Stage::Read);
        let pcm = read(chunk.context.clone())?;
        if pcm.len() != chunk.context.len() {
            return Err(INVALID.into());
        }
        super::spectral::validate_pcm_limit(&pcm, 1, 25 * rate as usize, stop)?;
        let digest = checkpoint::pcm_digest(&pcm, stop)?;
        let (tracks, info) = evaluate(chunk, &pcm, &mut emit)?;
        check(stop)?;
        if info.core != chunk.core
            || info.context != chunk.context
            || !info.tuning_cents.is_finite()
        {
            return Err(INVALID.into());
        }
        save(index, digest, &tracks, &info)?;
        check(stop)?;
        emit(Stage::ChunkComplete);
    }
    Ok(())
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
#[cfg(test)]
fn process(
    samples: usize,
    rate: u32,
    original_rate: Option<u32>,
    stop: &AtomicBool,
    read: impl FnMut(Range<usize>) -> Result<Vec<f32>, String>,
    progress: impl FnMut(Progress),
    evaluate: impl FnMut(
        &Chunk,
        &[f32],
        &mut dyn FnMut(Stage),
    ) -> Result<(Vec<Track>, SegmentInfo), String>,
) -> Result<ResultSong, String> {
    process_cached(
        samples,
        rate,
        original_rate,
        stop,
        read,
        progress,
        None,
        evaluate,
    )
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn process_cached(
    samples: usize,
    rate: u32,
    original_rate: Option<u32>,
    stop: &AtomicBool,
    read: impl FnMut(Range<usize>) -> Result<Vec<f32>, String>,
    progress: impl FnMut(Progress),
    cache: Option<&mut dyn Segments>,
    evaluate: impl FnMut(
        &Chunk,
        &[f32],
        &mut dyn FnMut(Stage),
    ) -> Result<(Vec<Track>, SegmentInfo), String>,
) -> Result<ResultSong, String> {
    process_cached_observed(
        samples,
        rate,
        original_rate,
        stop,
        read,
        progress,
        cache,
        evaluate,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn process_cached_observed(
    samples: usize,
    rate: u32,
    original_rate: Option<u32>,
    stop: &AtomicBool,
    mut read: impl FnMut(Range<usize>) -> Result<Vec<f32>, String>,
    mut progress: impl FnMut(Progress),
    mut cache: Option<&mut dyn Segments>,
    mut evaluate: impl FnMut(
        &Chunk,
        &[f32],
        &mut dyn FnMut(Stage),
    ) -> Result<(Vec<Track>, SegmentInfo), String>,
    trace: Option<&mut instrument_scope::StitchTrace>,
) -> Result<ResultSong, String> {
    check(stop)?;
    if original_rate.is_some_and(|r| !(8000..=192000).contains(&r)) {
        return Err(INVALID.into());
    }
    let total = chunks_at_rate(samples, rate as usize)?.len();
    let mut segments = Vec::with_capacity(total);
    let song = super::stitch_at_rate_observed(
        samples,
        rate as usize,
        stop,
        |chunk| {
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
            let digest = if cache.is_some() {
                checkpoint::pcm_digest(&pcm, stop)?
            } else {
                [0; 32]
            };
            let saved = match cache.as_mut() {
                Some(store) => store.read(segment - 1, digest)?,
                None => None,
            };
            let restored = saved.is_some();
            let (tracks, info) = match saved {
                Some(value) => value,
                None => evaluate(chunk, &pcm, &mut emit)?,
            };
            check(stop)?;
            if info.core != chunk.core
                || info.context != chunk.context
                || !info.tuning_cents.is_finite()
            {
                return Err(INVALID.into());
            }
            if !restored && let Some(store) = cache.as_mut() {
                store.save(segment - 1, digest, &tracks, &info)?;
            }
            check(stop)?;
            segments.push(info);
            if restored {
                emit(Stage::ChunkRestored);
            }
            emit(Stage::ChunkComplete);
            check(stop)?;
            Ok(tracks)
        },
        trace,
    )?;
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
    fn independent_context_slices_keep_full_geometry_and_refuse_missing_or_cancelled_work() {
        use super::checkpoint::Identity;
        use std::collections::BTreeMap;
        let stop = AtomicBool::new(false);
        let rate = 8000u32;
        let samples = 35 * rate as usize;
        let identity = Identity::new([1; 32], [2; 32], samples, rate, Some(rate)).unwrap();
        let mut blocks = BTreeMap::new();
        let mut actual = Vec::new();
        let read = |range: Range<usize>| Ok(vec![0.25f32; range.len()]);
        let mut evaluate = |chunk: &Chunk, pcm: &[f32], _: &mut dyn FnMut(Stage)| {
            assert_eq!(pcm.len(), chunk.context.len());
            Ok((Vec::new(), receipt(chunk)))
        };
        for range in [2..3, 0..2] {
            process_context_slice(
                samples,
                rate,
                range,
                &stop,
                read,
                |p| {
                    if p.stage == Stage::ChunkComplete {
                        actual.push(p.segment);
                    }
                },
                |index, digest, tracks, info| {
                    let bytes = identity.encode(index, digest, tracks, info)?;
                    assert!(blocks.insert(index, bytes).is_none());
                    Ok(())
                },
                &mut evaluate,
            )
            .unwrap();
        }
        assert_eq!(actual, [3, 1, 2]);
        let chunks = chunks_at_rate(samples, rate as usize).unwrap();
        for (index, chunk) in chunks.iter().enumerate() {
            let pcm = read(chunk.context.clone()).unwrap();
            let digest = checkpoint::pcm_digest(&pcm, &stop).unwrap();
            let (_, info) = identity.decode(index, digest, &blocks[&index]).unwrap();
            assert_eq!(info.core, chunk.core);
            assert_eq!(info.context, chunk.context);
            assert!(identity.decode(index, [0; 32], &blocks[&index]).is_err());
        }
        for range in [0..0, 3..4] {
            assert!(
                process_context_slice(
                    samples, rate, range, &stop, read, |_| {},
                    |_, _, _, _| panic!("invalid range may not publish"),
                    &mut evaluate,
                )
                .is_err()
            );
        }
        stop.store(true, Ordering::Release);
        assert!(
            process_context_slice(
                samples, rate, 0..1, &stop, read, |_| {},
                |_, _, _, _| panic!("cancelled partition may not publish"),
                &mut evaluate,
            )
            .is_err()
        );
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
    fn full_duration_uses_only_bounded_contexts_and_stitches_deterministically() {
        let stop = AtomicBool::new(false);
        let rate = 8000u32;
        let samples = 1800 * rate as usize;
        let mut ranges = Vec::new();
        let mut finished = Vec::new();
        let out = process(
            samples,
            rate,
            Some(rate),
            &stop,
            |r| {
                assert!(r.len() <= 24 * rate as usize);
                let len = r.len();
                ranges.push(r);
                Ok(vec![0.; len])
            },
            |p| {
                if p.stage == Stage::ChunkComplete {
                    finished.push(p.segment);
                }
            },
            |c, pcm, emit| {
                assert_eq!(pcm.len(), c.context.len());
                emit(Stage::Transcriber);
                let start = (c.core.start - c.context.start) as f64 / f64::from(rate);
                Ok((
                    vec![Track {
                        program: 0,
                        drum: false,
                        name: None,
                        notes: vec![[start + 0.25, start + 0.75, 60., 80.]],
                    }],
                    receipt(c),
                ))
            },
        )
        .unwrap();
        assert_eq!(out.segments.len(), 113);
        assert_eq!(finished, (1..=113).collect::<Vec<_>>());
        assert_eq!(ranges.len(), 113);
        assert_eq!(ranges.first().unwrap().start, 0);
        assert_eq!(ranges.last().unwrap().end, samples);
        assert_eq!(out.song.duration, 1800.);
        assert_eq!(out.song.notes.len(), 113);
        for (i, event) in out.song.notes.iter().enumerate() {
            assert_eq!(event.note.start, i as f64 * 16. + 0.25);
            assert_eq!(event.note.end, i as f64 * 16. + 0.75);
        }
        let midi = out.song.midi().unwrap().unwrap();
        assert_eq!(&midi.transcription[..4], b"MThd");
        assert_eq!(
            out.song.midi().unwrap().unwrap().transcription,
            midi.transcription
        );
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

    #[test]
    fn cached_segments_restore_exact_stitch_and_reject_changed_pcm() {
        use super::checkpoint::{Identity, Segments};
        use std::collections::BTreeMap;

        struct Cache {
            id: Identity,
            blocks: BTreeMap<usize, Vec<u8>>,
        }
        impl Segments for Cache {
            fn read(
                &mut self,
                i: usize,
                pcm: [u8; 32],
            ) -> Result<Option<(Vec<Track>, SegmentInfo)>, String> {
                self.blocks
                    .get(&i)
                    .map(|data| self.id.decode(i, pcm, data))
                    .transpose()
            }
            fn save(
                &mut self,
                i: usize,
                pcm: [u8; 32],
                tracks: &[Track],
                info: &SegmentInfo,
            ) -> Result<(), String> {
                if self.blocks.contains_key(&i) {
                    return Err(INVALID.into());
                }
                self.blocks.insert(i, self.id.encode(i, pcm, tracks, info)?);
                Ok(())
            }
        }
        let stop = AtomicBool::new(false);
        let rate = 8000;
        let samples = 32 * rate as usize + 1;
        let mut cache = Cache {
            id: Identity::new([1; 32], [2; 32], samples, rate, Some(rate)).unwrap(),
            blocks: BTreeMap::new(),
        };
        let evaluate = |c: &Chunk, _: &[f32], _: &mut dyn FnMut(Stage)| {
            let on = if c.core.start == 0 { 15.98 } else { 3.98 };
            Ok((
                vec![Track {
                    program: 0,
                    drum: false,
                    name: Some("Piano".into()),
                    notes: vec![[on, on + 0.2, 60., 80.]],
                }],
                receipt(c),
            ))
        };
        let run = process_cached(
            samples,
            rate,
            Some(rate),
            &stop,
            |r| Ok(vec![0.; r.len()]),
            |p| {
                if p.segment == 2 && p.stage == Stage::ChunkComplete {
                    stop.store(true, Ordering::Release);
                }
            },
            Some(&mut cache),
            evaluate,
        );
        assert_eq!(run.err().as_deref(), Some(crate::CANCELLED));
        assert_eq!(cache.blocks.len(), 2);
        stop.store(false, Ordering::Release);
        let mut called = Vec::new();
        let mut restored = Vec::new();
        let resumed = process_cached(
            samples,
            rate,
            Some(rate),
            &stop,
            |r| Ok(vec![0.; r.len()]),
            |p| {
                if p.stage == Stage::ChunkRestored {
                    restored.push(p.segment);
                }
            },
            Some(&mut cache),
            |c, pcm, emit| {
                called.push(c.core.start);
                evaluate(c, pcm, emit)
            },
        )
        .unwrap();
        let fresh = process(
            samples,
            rate,
            Some(rate),
            &stop,
            |r| Ok(vec![0.; r.len()]),
            |_| {},
            evaluate,
        )
        .unwrap();
        assert_eq!(called, [32 * rate as usize]);
        assert_eq!(restored, [1, 2]);
        assert_eq!(resumed.song.notes, fresh.song.notes);
        assert_eq!(
            resumed.song.midi().unwrap().unwrap().transcription,
            fresh.song.midi().unwrap().unwrap().transcription
        );
        assert!(
            process_cached(
                samples,
                rate,
                Some(rate),
                &stop,
                |r| Ok(vec![0.5; r.len()]),
                |_| {},
                Some(&mut cache),
                |_, _, _| unreachable!()
            )
            .is_err()
        );
        let data = cache.blocks.get_mut(&0).unwrap();
        *data.last_mut().unwrap() ^= 1;
        assert!(
            process_cached(
                samples,
                rate,
                Some(rate),
                &stop,
                |r| Ok(vec![0.; r.len()]),
                |_| {},
                Some(&mut cache),
                |_, _, _| unreachable!()
            )
            .is_err()
        );
    }
}
