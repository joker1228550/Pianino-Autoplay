//! Explicit native pitched-stage composition for Dettato 2.0.1.
//! The input must already be retuned 16 kHz mono. Audio decoding,
//! resampling, drums and durable worker activation are separate gates.
//! No fallback to Basic Pitch or inferred model parameters.
use super::{
    INVALID, Track, assets, check, diagnostics, evidence,
    grouper::{self, Audio, Row},
    grouper_decode, grouper_model, instrument_scope, instrument_study,
    network::{self, Network},
    repair, repair_model, spectral, taps,
    transcriber::{self, Candidate, Frame, Maps},
};
use std::{path::Path, sync::atomic::AtomicBool};

const ROW_BYTES: usize = 256 * 1024 * 1024;
const MAX_NOTES: usize = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Transcriber,
    Evidence,
    Grouper,
    Complete,
}

pub struct ResultFragment {
    /// Times are restored to the original fragment's local seconds.
    pub tracks: Vec<Track>,
    pub transcribed: usize,
    pub repaired: usize,
    pub inserted: usize,
    pub dropped: usize,
    pub merged_duplicates: usize,
}

pub struct Pitched {
    network: Network,
    thresholds: transcriber::Thresholds,
    repairer: repair_model::Model,
    repair_thresholds: repair::Thresholds,
    grouper: grouper_model::Model,
    grouping: grouper::Config,
    decoding: grouper_decode::Config,
    #[cfg(feature = "frontend-research")]
    portable_tuning_research: bool,
}

fn report(stage: Stage, stop: &AtomicBool, callback: &mut impl FnMut(Stage)) -> Result<(), String> {
    check(stop)?;
    callback(stage);
    check(stop)
}

fn rows(
    maps: &[Frame],
    hidden: &taps::Tap,
    stem: &taps::Tap,
    repaired: &[repair::Repaired],
    candidates: &[Candidate],
    stop: &AtomicBool,
) -> Result<Vec<Row>, String> {
    check(stop)?;
    if repaired.len() > MAX_NOTES
        || repaired
            .len()
            .checked_mul(std::mem::size_of::<Row>())
            .is_none_or(|n| n > ROW_BYTES)
    {
        return Err("Превышен лимит признаков нот Grouper".into());
    }
    let mut out = Vec::new();
    out.try_reserve_exact(repaired.len())
        .map_err(|_| "Недостаточно памяти для Grouper")?;
    grouper::gather(maps, hidden, stem, repaired, candidates, stop, |r| {
        out.push(r);
        Ok(())
    })?;
    if out.len() != repaired.len() {
        return Err(INVALID.into());
    }
    check(stop)?;
    Ok(out)
}

impl Pitched {
    #[cfg(feature = "frontend-research")]
    pub(super) fn select_portable_research(&mut self, lane: bool, grouper: bool) {
        if lane {
            self.network.select_portable_research();
        }
        if grouper {
            self.grouper.select_portable_research();
        }
    }

    #[cfg(feature = "frontend-research")]
    pub(super) fn select_portable_tuning_research(&mut self) {
        self.portable_tuning_research = true;
    }

    #[cfg(feature = "frontend-research")]
    pub(super) fn select_historical_log_research(&mut self) {
        self.network.select_historical_log_research();
    }

    /// Accept only the exact four local model pairs. Construct all
    /// three pitched graphs; verify the drums container, not its graph.
    /// Nothing is downloaded, activated or written.
    pub fn open(root: &Path, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        assets::preflight(root, stop)?;
        let pitched = Self::load_graphs(root, stop)?;
        let drums = assets::load_pair(root, "dettato-drums", stop)?;
        drums.tensors(stop)?;
        super::drums::Config::from_json(&drums.config)?;
        super::packed::prepare(stop)?;
        check(stop)?;
        Ok(pitched)
    }

    /// Keep each raw checkpoint alive only until its owned graph is built.
    /// The caller must also validate/load the fourth (percussion) pair.
    pub(super) fn load_graphs(root: &Path, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        let (network, thresholds) = {
            let trans = assets::load_pair(root, "dettato", stop)?;
            let cfg = network::Config::from_json(&trans.config)?;
            let network = Network::load(&cfg, &trans.tensors(stop)?, stop)?;
            if network.channels() != evidence::CHANNELS {
                return Err(INVALID.into());
            }
            let thresholds = transcriber::Thresholds::from_json(&trans.config)?;
            (network, thresholds)
        };

        let (repairer, repair_thresholds) = {
            let ev = assets::load_pair(root, "dettato-evidence", stop)?;
            let cfg = repair_model::Config::from_json(&ev.config)?;
            let repairer = repair_model::Model::load(&cfg, &ev.tensors(stop)?, stop)?;
            let repair_thresholds = repair::Thresholds::from_json(&ev.config)?;
            (repairer, repair_thresholds)
        };

        let (grouper, grouping, decoding) = {
            let group = assets::load_pair(root, "dettato-grouper", stop)?;
            let cfg = grouper_model::Config::from_json(&group.config)?;
            let grouper = grouper_model::Model::load(&cfg, &group.tensors(stop)?, stop)?;
            let grouping = grouper::Config::from_json(&group.config)?;
            let decoding = grouper_decode::Config::from_json(&group.config)?;
            (grouper, grouping, decoding)
        };
        check(stop)?;
        Ok(Self {
            network,
            thresholds,
            repairer,
            repair_thresholds,
            grouper,
            grouping,
            decoding,
            #[cfg(feature = "frontend-research")]
            portable_tuning_research: false,
        })
    }

    pub(super) fn expected_credit(&self) -> bool {
        self.decoding.expected_credit()
    }

    /// Native band-limited resampling and tuning of a source PCM fragment.
    /// This is not yet the complete file/worker path. The native sinc
    /// converter is not claimed to be byte-identical to libsoxr HQ.
    pub fn run_source_pcm(
        &self,
        pcm: &[f32],
        source_rate: u32,
        stop: &AtomicBool,
        progress: impl FnMut(Stage),
    ) -> Result<(super::tuning::Tuning, ResultFragment), String> {
        self.run_source_pcm_inner(
            pcm,
            source_rate,
            stop,
            progress,
            None,
            None,
            &mut super::resample::RateCache::default(),
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_source_pcm_inner(
        &self,
        pcm: &[f32],
        source_rate: u32,
        stop: &AtomicBool,
        progress: impl FnMut(Stage),
        trace: Option<&mut Vec<diagnostics::Batch>>,
        observations: Option<&mut instrument_study::FragmentObservation>,
        rate_cache: &mut super::resample::RateCache,
        scope: Option<(
            &mut Option<instrument_scope::Fragment>,
            instrument_scope::Budget,
        )>,
    ) -> Result<(super::tuning::Tuning, ResultFragment), String> {
        #[cfg(feature = "frontend-research")]
        let prepared = if self.portable_tuning_research {
            super::resample::pitched_portable_research(pcm, source_rate, rate_cache, stop)?
        } else {
            super::resample::pitched_cached(pcm, source_rate, rate_cache, stop)?
        };
        #[cfg(not(feature = "frontend-research"))]
        let prepared = super::resample::pitched_cached(pcm, source_rate, rate_cache, stop)?;
        #[cfg(feature = "frontend-research")]
        super::combined_research::context_start(pcm, source_rate, &prepared, stop)?;
        let result = self.run_retuned_inner(
            &prepared.pcm,
            prepared.tuning.ratio,
            stop,
            progress,
            trace,
            observations,
            scope,
        )?;
        Ok((prepared.tuning, result))
    }

    /// Evaluate LaneNet once per padded window; the all-stride hidden
    /// buffer is consumed by Evidence, the alternate buffers by Grouper.
    /// No partial tracks are returned if a required stage fails.
    pub fn run_retuned(
        &self,
        pcm: &[f32],
        ratio: f64,
        stop: &AtomicBool,
        progress: impl FnMut(Stage),
    ) -> Result<ResultFragment, String> {
        self.run_retuned_inner(pcm, ratio, stop, progress, None, None, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_retuned_inner(
        &self,
        pcm: &[f32],
        ratio: f64,
        stop: &AtomicBool,
        mut progress: impl FnMut(Stage),
        mut trace: Option<&mut Vec<diagnostics::Batch>>,
        observations: Option<&mut instrument_study::FragmentObservation>,
        scope: Option<(
            &mut Option<instrument_scope::Fragment>,
            instrument_scope::Budget,
        )>,
    ) -> Result<ResultFragment, String> {
        spectral::validate_pcm(pcm, 1, stop)?;
        if !(0.9..=1.1).contains(&ratio) {
            return Err(INVALID.into());
        }
        report(Stage::Transcriber, stop, &mut progress)?;
        let (maps, taps) = self.network.maps_with_taps(pcm, stop)?;
        let Maps { all, alternate } = maps;
        let taps::Averaged {
            hidden,
            alternate_hidden,
            alternate_stem,
        } = taps;
        let notes = transcriber::candidates(&all, &self.thresholds, stop)?;
        // Feature-only, thread-local opt-in. Original probability maps and
        // note decisions stay immutable; normal builds never capture data.
        #[cfg(feature = "frontend-research")]
        transcriber::threshold_study::observe(&all, &self.thresholds, notes.len(), stop)?;
        if notes.len() > MAX_NOTES {
            return Err(INVALID.into());
        }
        let transcribed = notes.len();
        if let Some(trace) = trace.as_deref_mut() {
            trace.push(diagnostics::candidates(&notes, ratio, stop)?);
        }

        report(Stage::Evidence, stop, &mut progress)?;
        let mut repaired =
            self.repairer
                .repair(&all, &hidden, &notes, self.repair_thresholds, stop)?;
        // The upstream pitched pipeline imposes a 30 ms minimum
        // before the grouper reads the note's span.
        for note in &mut repaired {
            check(stop)?;
            note.off = note.off.max(note.on + 0.03);
        }
        if let Some(trace) = trace.as_deref_mut() {
            trace.push(diagnostics::repaired(&repaired, ratio, stop)?);
        }
        drop(all);
        drop(hidden);
        drop(notes);
        let inserted = repaired.iter().filter(|n| n.source.is_none()).count();
        let kept = repaired.len().checked_sub(inserted).ok_or(INVALID)?;
        let dropped = transcribed.checked_sub(kept).ok_or(INVALID)?;
        let repaired_count = repaired.len();
        if repaired.is_empty() {
            if let Some(trace) = trace {
                trace.push(diagnostics::grouper(&[], ratio, stop)?);
            }
            report(Stage::Complete, stop, &mut progress)?;
            if let Some((scope, budget)) = scope {
                let (d, e) = self.grouper.dimensions();
                let empty = super::grouper_predictions::SongPredictions::scope_empty(
                    0,
                    d,
                    e,
                    self.grouping.window_seconds(),
                )?;
                *scope = Some(instrument_scope::Fragment::capture(
                    &[],
                    empty,
                    Vec::new(),
                    ratio,
                    budget,
                    stop,
                )?);
            }
            return Ok(ResultFragment {
                tracks: Vec::new(),
                transcribed,
                repaired: 0,
                inserted,
                dropped,
                merged_duplicates: 0,
            });
        }

        report(Stage::Grouper, stop, &mut progress)?;
        let own = transcriber::candidates(&alternate, &self.thresholds, stop)?;
        let rows = rows(
            &alternate,
            &alternate_hidden,
            &alternate_stem,
            &repaired,
            &own,
            stop,
        )?;
        if let Some(trace) = trace {
            trace.push(diagnostics::grouper(&rows, ratio, stop)?);
        }
        // Do not hold transcriber feature maps throughout the next
        // neural network's expensive audio and note attention pass.
        drop(alternate);
        drop(alternate_hidden);
        drop(alternate_stem);
        drop(repaired);
        drop(own);
        let audio = Audio::new(pcm, stop)?;
        let predictions = self
            .grouper
            .predict_song(&audio, &rows, self.grouping, stop)?;
        let mut scope_lineage = None;
        let capture_scope = scope.as_ref().is_some_and(|(_, budget)| {
            instrument_scope::capture_allowed(rows.len(), &predictions, *budget)
        });
        let decoded = if capture_scope {
            grouper_decode::decode_scope(
                &self.grouper,
                &rows,
                &predictions,
                self.decoding,
                ratio,
                stop,
                &mut scope_lineage,
            )?
        } else if let Some(observation) = observations {
            let decoded = grouper_decode::decode_observed(
                &self.grouper,
                &rows,
                &predictions,
                self.decoding,
                ratio,
                stop,
                Some(&mut observation.tracks),
            )?;
            if let Some(replay) = &mut observation.replay {
                *replay = grouper_decode::replay_partitions(
                    &self.grouper,
                    &rows,
                    &predictions,
                    self.decoding,
                    ratio,
                    stop,
                )?;
            }
            decoded
        } else {
            grouper_decode::decode(
                &self.grouper,
                &rows,
                &predictions,
                self.decoding,
                ratio,
                stop,
            )?
        };
        if let Some((scope, budget)) = scope {
            *scope = Some(if let Some(scope_lineage) = scope_lineage {
                instrument_scope::Fragment::capture(
                    &rows,
                    predictions,
                    scope_lineage,
                    ratio,
                    budget,
                    stop,
                )?
            } else if capture_scope {
                instrument_scope::Fragment::Refused("local-lineage-refused")
            } else {
                instrument_scope::Fragment::Refused("capture-limit")
            });
        }
        report(Stage::Complete, stop, &mut progress)?;
        Ok(ResultFragment {
            tracks: decoded.tracks,
            transcribed,
            repaired: repaired_count,
            inserted,
            dropped,
            merged_duplicates: decoded.merged_duplicates,
        })
    }

    pub(super) fn finish_scope(
        &self,
        capture: instrument_scope::Capture,
        baseline: &super::Stitched,
        trace: instrument_scope::StitchTrace,
        stop: &AtomicBool,
    ) -> Result<instrument_scope::Study, String> {
        capture.finish(baseline, trace, &self.grouper, self.decoding, stop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn pinned_open_fails_without_assets_and_cancelled_progress_stops() {
        let stop = AtomicBool::new(false);
        assert!(Pitched::open(Path::new(env!("CARGO_MANIFEST_DIR")), &stop).is_err());
        let mut visited = Vec::new();
        let result = report(Stage::Transcriber, &stop, &mut |s| {
            visited.push(s);
            stop.store(true, Ordering::Release);
        });
        assert_eq!(result.unwrap_err(), crate::CANCELLED);
        assert_eq!(visited, [Stage::Transcriber]);
        assert_eq!(
            report(Stage::Evidence, &stop, &mut |_| unreachable!()).unwrap_err(),
            crate::CANCELLED
        );
    }

    #[test]
    fn alternate_voice_and_source_order_survive_stage_handoff() {
        let stop = AtomicBool::new(false);
        let maps = vec![[[0.5; 88]; 6]; 20];
        let hidden = taps::Tap::from_values(20, evidence::CHANNELS, |_, _, _| 1.).unwrap();
        let stem = taps::Tap::from_values(20, evidence::CHANNELS, |_, _, _| 2.).unwrap();
        let repaired = [
            repair::Repaired {
                on: 0.15,
                off: 0.3,
                pitch: 60,
                score: 0.9,
                source: Some(1),
            },
            repair::Repaired {
                on: 0.05,
                off: 0.2,
                pitch: 72,
                score: 0.7,
                source: None,
            },
        ];
        let own = [Candidate {
            start: 0.15,
            end: 0.3,
            pitch: 60,
            confidence: 0.8,
            slot: 2,
        }];
        let output = rows(&maps, &hidden, &stem, &repaired, &own, &stop).unwrap();
        assert_eq!(output.iter().map(|r| r.source).collect::<Vec<_>>(), [1, 0]);
        assert_eq!(output[0].meta[3], 0.);
        assert_eq!(output[1].meta[3], 1.);
        assert_eq!(output[1].quantized[2][0], 127);
        assert!(rows(&maps[..19], &hidden, &stem, &repaired, &own, &stop).is_err());
        stop.store(true, Ordering::Release);
        assert!(rows(&maps, &hidden, &stem, &repaired, &own, &stop).is_err());
    }
}
