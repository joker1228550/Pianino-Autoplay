//! Explicit source-wide decoder/head over immutable context predictions.
//! This is not a whole-source Grouper inference: each retained event uses
//! its initial owner's actual local probabilities, embedding and hidden row.
//! Production recognition, tuning, thresholds and note events are unchanged.
use super::{
    Chunk, Event, INVALID, Stitched, check, event_order,
    grouper::Row,
    grouper_decode::{self, Config, LocalEvidence},
    grouper_model::Model,
    grouper_predictions::{SongPredictions, WindowPrediction},
    instruments::{COUNT, TABLE},
};
use std::{collections::BTreeSet, mem::size_of, sync::atomic::AtomicBool};

pub const SCHEMA: &str = "context-features/source-decision-v1";
const MIXED_SCHEMA: &str = "context-features/source-clock-decision-v2";
const MAX_SECONDS: usize = 128;
const MAX_CONTEXTS: usize = 8;
const MAX_ROWS: usize = 16_384;
const MAX_OWNED: usize = 8192;
const MAX_VISITS: usize = 32_768;
const MAX_TRACE_ROWS: usize = 65_536;
const CAPTURE_BYTES: usize = 64 * 1024 * 1024;
// Reserve room for owner storage and its simultaneous sorting permutation.
// The 64 MiB limit is retained diagnostic capture, not process RSS. Existing
// model/reducer/cluster workspaces and the bounded projection are additional.
const TRACE_BYTES: usize = 4 * 1024 * 1024;

/// Known-invalid requests are rejected before model loading or inference.
/// Dynamic capture/decision refusals preserve the completed ordinary baseline.
pub fn preflight(
    source_frames: usize,
    source_rate: u32,
    incompatible_parameters: bool,
) -> Result<(), &'static str> {
    if !(8000..=192000).contains(&source_rate)
        || source_frames == 0
        || MAX_SECONDS
            .checked_mul(source_rate as usize)
            .is_none_or(|n| source_frames > n)
    {
        return Err("source-limit");
    }
    if incompatible_parameters {
        return Err("incompatible-probe");
    }
    Ok(())
}

pub fn incompatible_parameters() -> bool {
    [
        "PIANINO_DETTATO_PARTITION_PROBE",
        "PIANINO_DETTATO_GLOBAL_PROBE",
        "PIANINO_DETTATO_PARTITION_REPLAY",
        "PIANINO_DETTATO_CONTEXT_TRACE",
    ]
    .into_iter()
    .any(|key| std::env::var(key).is_ok_and(|value| value != "0" && !value.is_empty()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Origin {
    pub segment: usize,
    pub track: usize,
    pub row: usize,
}

#[derive(Clone, Copy, Default)]
struct StitchCounts {
    raw_rows: usize,
    created: usize,
    duplicates: usize,
    continuations: usize,
    dropped: usize,
}

pub(super) struct StitchTrace {
    owners: Vec<Origin>,
    counts: StitchCounts,
    refusal: Option<&'static str>,
}

impl StitchTrace {
    pub(super) fn new() -> Self {
        Self {
            owners: Vec::new(),
            counts: StitchCounts::default(),
            refusal: None,
        }
    }

    fn refuse(&mut self, reason: &'static str) {
        self.refusal.get_or_insert(reason);
        self.owners = Vec::new();
    }

    pub(super) fn raw_row(&mut self) {
        self.counts.raw_rows += 1;
        if self.counts.raw_rows > MAX_TRACE_ROWS {
            self.refuse("trace-row-limit");
        }
    }

    pub(super) fn created(&mut self, origin: Origin) {
        self.counts.created += 1;
        if self.refusal.is_some() {
            return;
        }
        if self.owners.len() == MAX_TRACE_ROWS {
            self.refuse("trace-row-limit");
            return;
        }
        if self.owners.len() == self.owners.capacity() {
            let capacity = self
                .owners
                .capacity()
                .max(32)
                .saturating_mul(2)
                .min(MAX_TRACE_ROWS);
            if self
                .owners
                .try_reserve_exact(capacity - self.owners.len())
                .is_err()
            {
                self.refuse("capture-allocation");
                return;
            }
        }
        self.owners.push(origin);
    }

    pub(super) fn dropped(&mut self) {
        self.counts.dropped += 1;
    }

    pub(super) fn duplicate(&mut self) {
        self.counts.duplicates += 1;
    }

    pub(super) fn continuation(&mut self) {
        self.counts.continuations += 1;
    }

    pub(super) fn sort(&mut self, events: &[Event], stop: &AtomicBool) -> Result<(), String> {
        check(stop)?;
        if self.refusal.is_some() {
            return Ok(());
        }
        if events.len() != self.owners.len() || events.len() > MAX_TRACE_ROWS {
            self.refuse("lineage-not-bijective");
            return Ok(());
        }
        let mut order = Vec::new();
        let mut sorted = Vec::new();
        if order.try_reserve_exact(events.len()).is_err()
            || sorted.try_reserve_exact(events.len()).is_err()
        {
            self.refuse("capture-allocation");
            return Ok(());
        }
        order.extend(0..events.len());
        order.sort_by(|&a, &b| event_order(&events[a], &events[b]));
        for i in order {
            check(stop)?;
            sorted.push(self.owners[i]);
        }
        self.owners = sorted;
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct CapturedRow {
    meta: [f32; 12],
}

pub(super) struct Predictions {
    rows: Vec<CapturedRow>,
    prediction: SongPredictions,
    rendered: Vec<Vec<usize>>,
    ratio: f64,
}

pub(super) enum Fragment {
    Ready(Predictions),
    Refused(&'static str),
}

#[derive(Clone, Copy)]
pub(super) struct Budget {
    rows: usize,
    visits: usize,
    bytes: usize,
}

pub(super) fn capture_allowed(rows: usize, prediction: &SongPredictions, budget: Budget) -> bool {
    let visits = prediction
        .windows
        .iter()
        .try_fold(0usize, |n, w| n.checked_add(w.rows.len()));
    // Reserve the worst-case retained-row index list and track Vec headers
    // before diagnostic cloning. The immutable prediction is moved, not copied.
    let bytes = prediction_bytes(prediction).and_then(|n| {
        n.checked_add(checked_bytes(&[
            (
                rows,
                size_of::<CapturedRow>() + size_of::<usize>() + size_of::<Vec<usize>>(),
            ),
            (1, size_of::<Context>()),
        ])?)
    });
    rows <= budget.rows
        && visits.is_some_and(|n| n <= budget.visits)
        && bytes.is_some_and(|n| n <= budget.bytes)
}

fn checked_bytes(parts: &[(usize, usize)]) -> Option<usize> {
    parts.iter().try_fold(0usize, |sum, &(n, size)| {
        sum.checked_add(n.checked_mul(size)?)
    })
}

fn prediction_bytes(p: &SongPredictions) -> Option<usize> {
    let mut bytes = checked_bytes(&[
        (p.probabilities.capacity(), size_of::<[f32; COUNT]>()),
        (p.embeddings.capacity(), size_of::<f32>()),
        (p.hidden.capacity(), size_of::<u16>()),
        (p.windows.capacity(), size_of::<WindowPrediction>()),
    ])?;
    for w in &p.windows {
        bytes = bytes.checked_add(checked_bytes(&[
            (w.probabilities.capacity(), size_of::<u16>()),
            (w.embeddings.capacity(), size_of::<u16>()),
        ])?)?;
    }
    Some(bytes)
}

impl Fragment {
    pub(super) fn capture(
        rows: &[Row],
        prediction: SongPredictions,
        rendered: Vec<Vec<usize>>,
        ratio: f64,
        budget: Budget,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        check(stop)?;
        if !capture_allowed(rows.len(), &prediction, budget) {
            return Ok(Self::Refused("capture-limit"));
        }
        if !(0.9..=1.1).contains(&ratio) {
            return Ok(Self::Refused("invalid-ratio"));
        }
        let mut compact = Vec::new();
        if compact.try_reserve_exact(rows.len()).is_err() {
            return Ok(Self::Refused("capture-allocation"));
        }
        for row in rows {
            check(stop)?;
            compact.push(CapturedRow { meta: row.meta });
        }
        Ok(Self::Ready(Predictions {
            rows: compact,
            prediction,
            rendered,
            ratio,
        }))
    }
}

struct Context {
    chunk: Chunk,
    values: Predictions,
}

#[derive(Default)]
struct Retained {
    captured_rows: usize,
    windows: usize,
    window_visits: usize,
    capture_bytes: usize,
    decoder_rows: usize,
    decoder_windows: usize,
    decoder_window_visits: usize,
}

pub(super) struct Capture {
    contexts: Vec<Context>,
    retained: Retained,
    source_rate: u32,
    source_frames: usize,
    refusal: Option<&'static str>,
}

impl Capture {
    pub(super) fn new(source_frames: usize, source_rate: u32) -> Self {
        Self {
            contexts: Vec::new(),
            retained: Retained::default(),
            source_rate,
            source_frames,
            refusal: preflight(source_frames, source_rate, incompatible_parameters()).err(),
        }
    }

    pub(super) fn active(&self) -> bool {
        self.refusal.is_none()
    }

    pub(super) fn budget(&self) -> Budget {
        Budget {
            rows: MAX_ROWS.saturating_sub(self.retained.captured_rows),
            visits: MAX_VISITS.saturating_sub(self.retained.window_visits),
            bytes: (CAPTURE_BYTES - TRACE_BYTES).saturating_sub(self.retained.capture_bytes),
        }
    }

    fn refuse(&mut self, reason: &'static str) {
        self.refusal.get_or_insert(reason);
        self.contexts = Vec::new();
    }

    pub(super) fn record(
        &mut self,
        chunk: &Chunk,
        fragment: Option<Fragment>,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        if !self.active() {
            return Ok(());
        }
        let values = match fragment {
            Some(Fragment::Ready(values)) => values,
            Some(Fragment::Refused(reason)) => {
                self.refuse(reason);
                return Ok(());
            }
            None => {
                self.refuse("missing-context");
                return Ok(());
            }
        };
        if self.contexts.len() == MAX_CONTEXTS {
            self.refuse("context-limit");
            return Ok(());
        }
        // Each fragment retains its own tuning ratio. Unequal ratios are
        // projected to physical source seconds only in the explicit study.
        if !(0.9..=1.1).contains(&values.ratio) {
            self.refuse("invalid-ratio");
            return Ok(());
        }
        let visits = values
            .prediction
            .windows
            .iter()
            .try_fold(0usize, |n, w| n.checked_add(w.rows.len()));
        let row_ids = values
            .rendered
            .iter()
            .try_fold(0usize, |n, ids| n.checked_add(ids.capacity()));
        let bytes = prediction_bytes(&values.prediction).and_then(|n| {
            n.checked_add(checked_bytes(&[
                (values.rows.capacity(), size_of::<CapturedRow>()),
                (values.rendered.capacity(), size_of::<Vec<usize>>()),
                (row_ids?, size_of::<usize>()),
                (1, size_of::<Context>()),
            ])?)
        });
        let total_rows = self.retained.captured_rows.checked_add(values.rows.len());
        let total_visits = visits.and_then(|n| self.retained.window_visits.checked_add(n));
        let total_bytes = bytes.and_then(|n| self.retained.capture_bytes.checked_add(n));
        if total_rows.is_none_or(|n| n > MAX_ROWS)
            || total_visits.is_none_or(|n| n > MAX_VISITS)
            || total_bytes.is_none_or(|n| n > CAPTURE_BYTES - TRACE_BYTES)
        {
            self.refuse("capture-limit");
            return Ok(());
        }
        if self.contexts.try_reserve_exact(1).is_err() {
            self.refuse("capture-allocation");
            return Ok(());
        }
        self.retained.captured_rows = total_rows.ok_or(INVALID)?;
        self.retained.window_visits = total_visits.ok_or(INVALID)?;
        self.retained.capture_bytes = total_bytes.ok_or(INVALID)?;
        self.retained.windows += values.prediction.windows.len();
        self.contexts.push(Context {
            chunk: Chunk {
                core: chunk.core.clone(),
                context: chunk.context.clone(),
            },
            values,
        });
        Ok(())
    }
}

struct ContextReceipt {
    core: [usize; 2],
    context: [usize; 2],
    ratio: u64,
    rows: usize,
    windows: usize,
}

struct Lineage {
    origin: Origin,
    context_row: Option<usize>,
}

struct WindowReceipt {
    segment: usize,
    origin: f64,
    local_origin: f64,
    seconds: f64,
    events: Vec<usize>,
}

pub struct Study {
    pub song: Option<Stitched>,
    reason: Option<&'static str>,
    source_rate: u32,
    source_frames: usize,
    decisions: usize,
    ratio: Option<u64>,
    mixed_window_seconds: Option<f64>,
    config: String,
    retained: Retained,
    contexts: Vec<ContextReceipt>,
    lineage: Vec<Lineage>,
    windows: Vec<WindowReceipt>,
    stitch: StitchCounts,
    local_evidence: Option<Vec<LocalEvidence>>,
    frozen_fifo: Option<BTreeSet<PairingRoute>>,
}

impl Capture {
    pub(super) fn finish(
        self,
        baseline: &Stitched,
        trace: StitchTrace,
        model: &Model,
        config: Config,
        stop: &AtomicBool,
    ) -> Result<Study, String> {
        check(stop)?;
        let local = std::env::var("PIANINO_DETTATO_LOCAL_SUPPORT_REPLAY").as_deref() == Ok("1");
        let freeze = local
            && std::env::var("PIANINO_DETTATO_LOCAL_SUPPORT_FROZEN_FIFO").as_deref() == Ok("1");
        let mut study = Study {
            song: None,
            reason: self.refusal.or(trace.refusal),
            source_rate: self.source_rate,
            source_frames: self.source_frames,
            decisions: 0,
            ratio: None,
            mixed_window_seconds: None,
            config: config.scope_receipt(),
            retained: self.retained,
            contexts: Vec::new(),
            lineage: Vec::new(),
            windows: Vec::new(),
            stitch: trace.counts,
            local_evidence: local.then(Vec::new),
            frozen_fifo: freeze.then(BTreeSet::new),
        };
        if study.reason.is_some() {
            return Ok(study);
        }
        if baseline.notes.is_empty() {
            study.reason = Some("no-result");
            return Ok(study);
        }
        if freeze {
            // Do not infer release lineage inside an ambiguous original
            // writer route. Freeze every note in that route, including any
            // proposed incoming label. Other routes retain exact ownership.
            match ambiguous_routes(baseline, stop) {
                Ok(routes) => study.frozen_fifo = Some(routes),
                Err(reason) => {
                    check(stop)?;
                    study.reason = Some(reason);
                    return Ok(study);
                }
            }
        } else {
            // An ambiguous baseline cannot bind its raw event lineage to the
            // ordinary serialized MIDI. Refuse before publishing that lineage.
            match midi_pairing_check(baseline, stop) {
                Ok(PairingCheck::Preserved) => {}
                Ok(result) => {
                    if let PairingCheck::Conflict(a, b) = result {
                        eprintln!("{}", pairing_witness(a, b));
                    }
                    study.reason = Some("midi-pairing-ambiguity");
                    return Ok(study);
                }
                Err(reason) => {
                    check(stop)?;
                    study.reason = Some(reason);
                    return Ok(study);
                }
            }
        }
        if baseline.notes.len() != trace.owners.len() || self.contexts.is_empty() {
            study.reason = Some("lineage-not-bijective");
            return Ok(study);
        }
        if local {
            study.retained.capture_bytes += trace.owners.capacity() * size_of::<Origin>();
            let decisions = self.contexts.len();
            let result =
                collect_local_support(&self.contexts, model, config, stop).and_then(|support| {
                    bind_local_support(
                        &self.contexts,
                        baseline,
                        &trace.owners,
                        &support,
                        self.source_rate,
                        stop,
                    )
                });
            match result {
                Ok((lineage, evidence)) => {
                    study.decisions = decisions;
                    study.lineage = lineage;
                    let candidate = if let Some(frozen) = &study.frozen_fifo {
                        apply_local_support_frozen(baseline, &evidence, frozen, stop)
                    } else {
                        apply_local_support(baseline, &evidence, stop)
                    };
                    match candidate {
                        Ok(candidate) => study.song = Some(candidate),
                        Err(reason) => study.reason = Some(reason),
                    }
                    study.local_evidence = Some(evidence);
                }
                Err(reason) => study.reason = Some(reason),
            }
            check(stop)?;
            return Ok(study);
        }
        let projected = project(
            &self.contexts,
            baseline,
            &trace.owners,
            self.source_rate,
            stop,
        );
        let (rows, prediction, lineage, windows) = match projected {
            Ok(value) => value,
            Err(reason) => {
                check(stop)?;
                study.reason = Some(reason);
                return Ok(study);
            }
        };
        study.retained.capture_bytes += trace.owners.capacity() * size_of::<Origin>();
        study.retained.decoder_rows = rows.len();
        study.retained.decoder_windows = prediction.windows.len();
        study.retained.decoder_window_visits =
            prediction.windows.iter().map(|w| w.rows.len()).sum();
        let (ratio, mixed) = projection_clock(&self.contexts).map_err(str::to_owned)?;
        study.ratio = Some(ratio.to_bits());
        if mixed {
            study.mixed_window_seconds = Some(prediction.window_seconds);
        }
        for c in &self.contexts {
            study.contexts.push(ContextReceipt {
                core: [c.chunk.core.start, c.chunk.core.end],
                context: [c.chunk.context.start, c.chunk.context.end],
                ratio: c.values.ratio.to_bits(),
                rows: c.values.rows.len(),
                windows: c.values.prediction.windows.len(),
            });
        }
        study.lineage = lineage;
        study.windows = windows;
        // Captured local tensors no longer coexist with the global decoder's
        // distance matrices and centres. Projection remains bounded by caps.
        drop(self.contexts);
        check(stop)?;
        study.decisions = 1;
        let durations = if mixed {
            Some(study.windows.iter().map(|w| w.seconds).collect::<Vec<_>>())
        } else {
            None
        };
        let named = match grouper_decode::source_decisions_with_clock(
            model,
            &rows,
            &prediction,
            config,
            durations.as_deref(),
            stop,
        ) {
            Ok(named) => named,
            Err(_) => {
                check(stop)?;
                study.reason = Some("decoder-refused");
                return Ok(study);
            }
        };
        match apply_decisions(baseline, &rows, &named, stop) {
            Ok(song) => study.song = Some(song),
            Err(reason) => {
                check(stop)?;
                study.reason = Some(reason);
            }
        }
        Ok(study)
    }
}

fn collect_local_support(
    contexts: &[Context],
    model: &Model,
    config: Config,
    stop: &AtomicBool,
) -> Result<Vec<Vec<LocalEvidence>>, &'static str> {
    let mut support = Vec::with_capacity(contexts.len());
    for context in contexts {
        check(stop).map_err(|_| "cancelled")?;
        let rows = context
            .values
            .rows
            .iter()
            .enumerate()
            .map(|(source, row)| Row {
                source,
                meta: row.meta,
                quantized: [[0; super::evidence::CHANNELS]; 3],
                scales: [0; 3],
            })
            .collect::<Vec<_>>();
        // Use each context's original clock and tensors, not rescaled
        // global rows or a second model inference.
        support.push(
            grouper_decode::local_tracklet_support(
                model,
                &rows,
                &context.values.prediction,
                config,
                stop,
            )
            .map_err(|_| "local-decoder-refused")?,
        );
    }
    Ok(support)
}

fn bind_local_support(
    contexts: &[Context],
    baseline: &Stitched,
    owners: &[Origin],
    support: &[Vec<LocalEvidence>],
    rate: u32,
    stop: &AtomicBool,
) -> Result<(Vec<Lineage>, Vec<LocalEvidence>), &'static str> {
    if contexts.len() != support.len()
        || contexts.len() > MAX_CONTEXTS
        || baseline.notes.len() != owners.len()
        || baseline.notes.len() > MAX_TRACE_ROWS
        || !(8000..=192000).contains(&rate)
    {
        return Err("lineage-not-bijective");
    }
    let mut seen = Vec::with_capacity(contexts.len());
    for (context, evidence) in contexts.iter().zip(support) {
        if context.values.rows.len() != evidence.len() {
            return Err("lineage-not-bijective");
        }
        seen.push(vec![false; evidence.len()]);
    }
    let mut lineage = Vec::with_capacity(owners.len());
    let mut evidence = Vec::with_capacity(owners.len());
    for (event, &origin) in baseline.notes.iter().zip(owners) {
        check(stop).map_err(|_| "cancelled")?;
        let c = contexts
            .get(origin.segment)
            .ok_or("lineage-not-bijective")?;
        let start = c.chunk.core.start as f64 / f64::from(rate);
        let end = c.chunk.core.end as f64 / f64::from(rate);
        if event.note.start < start || event.note.start >= end {
            return Err("owner-outside-core");
        }
        let context_row = if event.drum {
            evidence.push(LocalEvidence::Drum);
            None
        } else {
            let row = *c
                .values
                .rendered
                .get(origin.track)
                .and_then(|ids| ids.get(origin.row))
                .ok_or("lineage-not-bijective")?;
            let original = c.values.rows.get(row).ok_or("lineage-not-bijective")?;
            let value = *support[origin.segment]
                .get(row)
                .ok_or("lineage-not-bijective")?;
            if original.meta[2] != f32::from(event.note.pitch)
                || std::mem::replace(&mut seen[origin.segment][row], true)
                || value == LocalEvidence::Drum
            {
                return Err("lineage-not-bijective");
            }
            evidence.push(value);
            Some(row)
        };
        lineage.push(Lineage {
            origin,
            context_row,
        });
    }
    check(stop).map_err(|_| "cancelled")?;
    Ok((lineage, evidence))
}

fn apply_local_support(
    baseline: &Stitched,
    evidence: &[LocalEvidence],
    stop: &AtomicBool,
) -> Result<Stitched, &'static str> {
    check(stop).map_err(|_| "cancelled")?;
    if baseline.notes.is_empty() {
        return Err("no-result");
    }
    if evidence.len() != baseline.notes.len() || !midi_pairing_preserved(baseline, stop)? {
        return Err("lineage-or-pairing-ambiguity");
    }
    let candidate = relabel_local_support(baseline, evidence, &BTreeSet::new(), stop)?;
    if !same_events(baseline, &candidate) || !midi_pairing_preserved(&candidate, stop)? {
        return Err("midi-pairing-ambiguity");
    }
    check(stop).map_err(|_| "cancelled")?;
    Ok(candidate)
}

fn route(event: &Event, program: u8) -> PairingRoute {
    (
        event.drum,
        if event.drum { 0 } else { program },
        event.note.pitch,
    )
}

fn relabel_local_support(
    baseline: &Stitched,
    evidence: &[LocalEvidence],
    frozen: &BTreeSet<PairingRoute>,
    stop: &AtomicBool,
) -> Result<Stitched, &'static str> {
    if evidence.len() != baseline.notes.len() {
        return Err("lineage-not-bijective");
    }
    let mut candidate = baseline.clone();
    for (event, value) in candidate.notes.iter_mut().zip(evidence) {
        check(stop).map_err(|_| "cancelled")?;
        if event.drum != (*value == LocalEvidence::Drum) {
            return Err("lineage-not-bijective");
        }
        if let LocalEvidence::Supported(program) = *value {
            let &(name, _, _) = TABLE
                .iter()
                .find(|&&(_, p, _)| p == program)
                .ok_or("invalid-instrument")?;
            if event.program != program
                && !frozen.contains(&route(event, event.program))
                && !frozen.contains(&route(event, program))
            {
                event.program = program;
                event.name = Some(name.into());
            }
        }
    }
    check(stop).map_err(|_| "cancelled")?;
    Ok(candidate)
}

type WireIdentity = (u16, u64, Vec<(bool, u8, u64, u64, u8)>);

fn wire_identity(song: &Stitched, stop: &AtomicBool) -> Result<WireIdentity, &'static str> {
    check(stop).map_err(|_| "cancelled")?;
    let midi = song
        .midi()
        .map_err(|_| "midi-write-refused")?
        .ok_or("no-result")?;
    let decoded = pianino_midi::parse(&midi.transcription).map_err(|_| "midi-read-refused")?;
    let mut rows = Vec::with_capacity(decoded.notes.len());
    for n in decoded.notes {
        check(stop).map_err(|_| "cancelled")?;
        rows.push((
            n.channel == 9,
            n.pitch,
            n.start_tick,
            n.end_tick,
            n.velocity,
        ));
    }
    rows.sort_unstable();
    Ok((decoded.ppq, decoded.duration_ticks, rows))
}

fn apply_local_support_frozen(
    baseline: &Stitched,
    evidence: &[LocalEvidence],
    frozen: &BTreeSet<PairingRoute>,
    stop: &AtomicBool,
) -> Result<Stitched, &'static str> {
    check(stop).map_err(|_| "cancelled")?;
    if baseline.notes.is_empty() {
        return Err("no-result");
    }
    // The caller cannot supply an incomplete or invented freeze mask.
    if ambiguous_routes(baseline, stop)? != *frozen {
        return Err("wrong-frozen-fifo-routes");
    }
    let candidate = relabel_local_support(baseline, evidence, frozen, stop)?;
    if !same_events(baseline, &candidate)
        || ambiguous_routes(&candidate, stop)? != *frozen
        || wire_identity(baseline, stop)? != wire_identity(&candidate, stop)?
    {
        return Err("serialized-interval-change");
    }
    check(stop).map_err(|_| "cancelled")?;
    Ok(candidate)
}

type Projected = (Vec<Row>, SongPredictions, Vec<Lineage>, Vec<WindowReceipt>);

// Equal ratios preserve the old coordinate arithmetic bit-for-bit. Mixed
// contexts instead share the physical source clock (ratio 1); their window
// origins AND lengths must be converted together. Learned tensors are not
// recomputed and the physical-clock track-head result is experimental.
fn projection_clock(contexts: &[Context]) -> Result<(f64, bool), &'static str> {
    let first = contexts.first().ok_or("missing-context")?.values.ratio;
    if contexts
        .iter()
        .any(|c| !(0.9..=1.1).contains(&c.values.ratio))
    {
        return Err("invalid-ratio");
    }
    let mixed = contexts
        .iter()
        .any(|c| c.values.ratio.to_bits() != first.to_bits());
    Ok((if mixed { 1. } else { first }, mixed))
}

fn project(
    contexts: &[Context],
    baseline: &Stitched,
    owners: &[Origin],
    source_rate: u32,
    stop: &AtomicBool,
) -> Result<Projected, &'static str> {
    let check_stop = || check(stop).map_err(|_| "cancelled");
    check_stop()?;
    if baseline.notes.len() != owners.len()
        || contexts.is_empty()
        || !(8000..=192000).contains(&source_rate)
    {
        return Err("lineage-not-bijective");
    }
    let n = baseline.notes.iter().filter(|e| !e.drum).count();
    if n > MAX_OWNED {
        return Err("owned-note-limit");
    }
    let (ratio, mixed) = projection_clock(contexts)?;
    let (d, e) = contexts[0].values.prediction.dimensions();
    let seconds = contexts[0].values.prediction.window_seconds;
    if contexts.iter().any(|c| {
        c.values.prediction.dimensions() != (d, e)
            || c.values.prediction.window_seconds.to_bits() != seconds.to_bits()
    }) {
        return Err("incompatible-context-predictions");
    }
    let mut lineage = Vec::new();
    let mut selected = Vec::new();
    lineage
        .try_reserve_exact(owners.len())
        .map_err(|_| "capture-allocation")?;
    selected
        .try_reserve_exact(n)
        .map_err(|_| "capture-allocation")?;
    for (event, (&origin, note)) in owners.iter().zip(&baseline.notes).enumerate() {
        check_stop()?;
        let c = contexts
            .get(origin.segment)
            .ok_or("lineage-not-bijective")?;
        let start = c.chunk.core.start as f64 / f64::from(source_rate);
        let end = c.chunk.core.end as f64 / f64::from(source_rate);
        if note.note.start < start || note.note.start >= end {
            return Err("owner-outside-core");
        }
        let context_row = if note.drum {
            None
        } else {
            let row = *c
                .values
                .rendered
                .get(origin.track)
                .and_then(|v| v.get(origin.row))
                .ok_or("lineage-not-bijective")?;
            let captured = c.values.rows.get(row).ok_or("lineage-not-bijective")?;
            if captured.meta[2] != f32::from(note.note.pitch) {
                return Err("lineage-not-bijective");
            }
            selected.push((event, origin.segment, row));
            Some(row)
        };
        lineage.push(Lineage {
            origin,
            context_row,
        });
    }
    selected.sort_by(|&(a, sa, ra), &(b, sb, rb)| {
        (baseline.notes[a].note.start / ratio)
            .total_cmp(&(baseline.notes[b].note.start / ratio))
            .then(
                baseline.notes[a]
                    .note
                    .pitch
                    .cmp(&baseline.notes[b].note.pitch),
            )
            .then(sa.cmp(&sb))
            .then(ra.cmp(&rb))
    });
    let mut map = Vec::new();
    map.try_reserve_exact(contexts.len())
        .map_err(|_| "capture-allocation")?;
    for c in contexts {
        let mut ids = Vec::new();
        ids.try_reserve_exact(c.values.rows.len())
            .map_err(|_| "capture-allocation")?;
        ids.resize(c.values.rows.len(), None);
        map.push(ids);
    }
    let mut rows = Vec::new();
    rows.try_reserve_exact(n)
        .map_err(|_| "capture-allocation")?;
    let mut prediction =
        SongPredictions::scope_empty(n, d, e, seconds).map_err(|_| "capture-allocation")?;
    for (i, &(event, segment, row)) in selected.iter().enumerate() {
        check_stop()?;
        if map[segment][row].replace(i).is_some() {
            return Err("lineage-not-bijective");
        }
        let source = &contexts[segment].values;
        let note = &baseline.notes[event].note;
        let mut meta = source.rows[row].meta;
        meta[0] = (note.start / ratio) as f32;
        meta[1] = (note.end / ratio) as f32;
        if !meta[0].is_finite() || !meta[1].is_finite() || meta[1] <= meta[0] {
            return Err("invalid-projected-time");
        }
        // Only metadata enters the pure decoder/head. Taps are not read and
        // no Grouper network is called with these projection rows.
        rows.push(Row {
            source: event,
            meta,
            quantized: [[0; super::evidence::CHANNELS]; 3],
            scales: [0; 3],
        });
        prediction.probabilities.push(
            *source
                .prediction
                .probabilities
                .get(row)
                .ok_or("invalid-prediction")?,
        );
        prediction.embeddings.extend_from_slice(
            source
                .prediction
                .embedding(row)
                .ok_or("invalid-prediction")?,
        );
        prediction
            .hidden
            .extend_from_slice(source.prediction.hidden(row).ok_or("invalid-prediction")?);
    }
    let mut receipts = Vec::new();
    let mut covered = Vec::new();
    covered
        .try_reserve_exact(n)
        .map_err(|_| "capture-allocation")?;
    covered.resize(n, false);
    let mut visits = 0usize;
    for (segment, c) in contexts.iter().enumerate() {
        for w in &c.values.prediction.windows {
            check_stop()?;
            if w.rows.end > map[segment].len() || w.rows.start >= w.rows.end || w.rows.len() > 4096
            {
                return Err("invalid-window");
            }
            let mut ids = Vec::new();
            ids.try_reserve_exact(w.rows.len())
                .map_err(|_| "capture-allocation")?;
            ids.extend(
                w.rows
                    .clone()
                    .filter_map(|row| map[segment][row].map(|id| (row - w.rows.start, id))),
            );
            if ids.is_empty() {
                continue;
            }
            // Reorder paired observations, never the IDs alone. A genuine
            // gap or duplicate still cannot be represented by Range rows.
            ids.sort_by_key(|&(_, id)| id);
            let range = owner_range(&ids)?;
            visits = visits.checked_add(ids.len()).ok_or("window-visit-limit")?;
            if visits > MAX_VISITS {
                return Err("window-visit-limit");
            }
            if !(0.0..=25.021).contains(&w.origin) {
                return Err("invalid-window");
            }
            let start = c.chunk.context.start as f64 / f64::from(source_rate);
            let (origin, duration) = if mixed {
                (start + w.origin * c.values.ratio, seconds * c.values.ratio)
            } else {
                (start / ratio + w.origin, seconds)
            };
            let mut projected = WindowPrediction {
                origin,
                rows: range,
                probabilities: Vec::new(),
                embeddings: Vec::new(),
            };
            projected
                .probabilities
                .try_reserve_exact(ids.len() * COUNT)
                .map_err(|_| "capture-allocation")?;
            projected
                .embeddings
                .try_reserve_exact(ids.len() * e)
                .map_err(|_| "capture-allocation")?;
            let mut events = Vec::new();
            events
                .try_reserve_exact(ids.len())
                .map_err(|_| "capture-allocation")?;
            for (local, id) in ids {
                check_stop()?;
                projected.probabilities.extend_from_slice(
                    w.probabilities
                        .get(local * COUNT..(local + 1) * COUNT)
                        .ok_or("invalid-window")?,
                );
                projected.embeddings.extend_from_slice(
                    w.embeddings
                        .get(local * e..(local + 1) * e)
                        .ok_or("invalid-window")?,
                );
                covered[id] = true;
                events.push(rows[id].source);
            }
            prediction
                .windows
                .try_reserve(1)
                .map_err(|_| "capture-allocation")?;
            receipts.try_reserve(1).map_err(|_| "capture-allocation")?;
            prediction.windows.push(projected);
            receipts.push(WindowReceipt {
                segment,
                origin,
                local_origin: w.origin,
                seconds: duration,
                events,
            });
        }
    }
    if covered.iter().any(|v| !v) {
        return Err("uncovered-owned-note");
    }
    check_stop()?;
    Ok((rows, prediction, lineage, receipts))
}

fn owner_range(ids: &[(usize, usize)]) -> Result<std::ops::Range<usize>, &'static str> {
    let first = ids.first().ok_or("invalid-window")?.1;
    let end = first
        .checked_add(ids.len())
        .ok_or("noncontiguous-window-owners")?;
    if ids.iter().enumerate().any(|(i, &(_, id))| id != first + i) {
        return Err("noncontiguous-window-owners");
    }
    Ok(first..end)
}

fn same_events(a: &Stitched, b: &Stitched) -> bool {
    a.duration.to_bits() == b.duration.to_bits()
        && a.duplicates == b.duplicates
        && a.continuations == b.continuations
        && a.notes.len() == b.notes.len()
        && a.notes.iter().zip(&b.notes).all(|(a, b)| {
            a.note.start.to_bits() == b.note.start.to_bits()
                && a.note.end.to_bits() == b.note.end.to_bits()
                && a.note.pitch == b.note.pitch
                && a.note.velocity == b.note.velocity
                && a.drum == b.drum
                && (!a.drum || (a.program == b.program && a.name == b.name))
        })
}

/// SMF note-off has no note ID. The writer sorts note-ons by tick, pitch
/// and velocity; the reader pairs same-key releases FIFO. End ticks must
/// therefore be nondecreasing in that order within each writer track/key.
/// Equal-tick/equal-velocity attacks are indistinguishable, so sorting their
/// ends is sufficient to preserve the complete serialized event multiset.
type PairingRoute = (bool, u8, u8);
type PairingInterval = (bool, u8, u8, u32, u8, u32);

#[derive(Debug, PartialEq, Eq)]
enum PairingCheck {
    Preserved,
    Invalid,
    Conflict(PairingInterval, PairingInterval),
}

fn pairing_witness(a: PairingInterval, b: PairingInterval) -> String {
    format!(
        r#"{{"instrument_scope_pairing":"baseline-fifo-conflict-v1","drum":{},"program":{},"pitch":{},"first":[{},{},{}],"second":[{},{},{}]}}"#,
        a.0, a.1, a.2, a.3, a.5, a.4, b.3, b.5, b.4
    )
}

fn midi_pairing_preserved(song: &Stitched, stop: &AtomicBool) -> Result<bool, &'static str> {
    Ok(midi_pairing_check(song, stop)? == PairingCheck::Preserved)
}

fn pairing_intervals(
    song: &Stitched,
    stop: &AtomicBool,
) -> Result<Option<Vec<PairingInterval>>, &'static str> {
    check(stop).map_err(|_| "cancelled")?;
    if song.notes.len() > MAX_TRACE_ROWS || !(0.0..=1800.).contains(&song.duration) {
        return Ok(None);
    }
    let tick = |seconds: f64| {
        (seconds * f64::from(crate::writer::TICKS_PER_SECOND)).round_ties_even() as u32
    };
    let final_tick = tick(song.duration);
    let mut intervals = Vec::new();
    intervals
        .try_reserve_exact(song.notes.len())
        .map_err(|_| "capture-allocation")?;
    for event in &song.notes {
        check(stop).map_err(|_| "cancelled")?;
        let n = event.note;
        if !(0.0 <= n.start && n.start < n.end && n.end <= song.duration)
            || n.pitch > 127
            || !(1..=127).contains(&n.velocity)
        {
            return Ok(None);
        }
        let begin = tick(n.start);
        let minimum = begin.checked_add(1).ok_or("midi-pairing-ambiguity")?;
        let end = tick(n.end).max(minimum).min(final_tick);
        if end <= begin {
            return Ok(None);
        }
        let program = if event.drum { 0 } else { event.program };
        intervals.push((event.drum, program, n.pitch, begin, n.velocity, end));
    }
    intervals.sort_unstable();
    check(stop).map_err(|_| "cancelled")?;
    Ok(Some(intervals))
}

fn ambiguous_routes(
    song: &Stitched,
    stop: &AtomicBool,
) -> Result<BTreeSet<PairingRoute>, &'static str> {
    let intervals = pairing_intervals(song, stop)?.ok_or("invalid-pairing-interval")?;
    let mut frozen = BTreeSet::new();
    for pair in intervals.windows(2) {
        check(stop).map_err(|_| "cancelled")?;
        let (a, b) = (pair[0], pair[1]);
        if (a.0, a.1, a.2) == (b.0, b.1, b.2) && a.5 > b.5 {
            frozen.insert((a.0, a.1, a.2));
        }
    }
    Ok(frozen)
}

fn midi_pairing_check(song: &Stitched, stop: &AtomicBool) -> Result<PairingCheck, &'static str> {
    let Some(intervals) = pairing_intervals(song, stop)? else {
        return Ok(PairingCheck::Invalid);
    };
    for pair in intervals.windows(2) {
        check(stop).map_err(|_| "cancelled")?;
        let (a, b) = (pair[0], pair[1]);
        if (a.0, a.1, a.2) == (b.0, b.1, b.2) && a.5 > b.5 {
            return Ok(PairingCheck::Conflict(a, b));
        }
    }
    check(stop).map_err(|_| "cancelled")?;
    Ok(PairingCheck::Preserved)
}

fn apply_decisions(
    baseline: &Stitched,
    rows: &[Row],
    named: &[(usize, Vec<usize>)],
    stop: &AtomicBool,
) -> Result<Stitched, &'static str> {
    check(stop).map_err(|_| "cancelled")?;
    if baseline.notes.is_empty() {
        // The ordinary writer deliberately has no SMF for an empty result.
        // Do not describe an absent serialization as a successful candidate.
        return Err("no-result");
    }
    if !midi_pairing_preserved(baseline, stop)? {
        return Err("midi-pairing-ambiguity");
    }
    let mut assigned = Vec::new();
    assigned
        .try_reserve_exact(baseline.notes.len())
        .map_err(|_| "capture-allocation")?;
    assigned.resize(baseline.notes.len(), false);
    let mut candidate = Stitched {
        notes: Vec::new(),
        duration: baseline.duration,
        duplicates: baseline.duplicates,
        continuations: baseline.continuations,
    };
    candidate
        .notes
        .try_reserve_exact(baseline.notes.len())
        .map_err(|_| "capture-allocation")?;
    candidate.notes.extend(baseline.notes.iter().cloned());
    for (instrument, ids) in named {
        let &(name, program, _) = TABLE.get(*instrument).ok_or("invalid-instrument")?;
        let name: std::sync::Arc<str> = name.into();
        if ids.is_empty() {
            return Err("lineage-not-bijective");
        }
        for &row in ids {
            check(stop).map_err(|_| "cancelled")?;
            let event = rows.get(row).ok_or("lineage-not-bijective")?.source;
            let note = candidate
                .notes
                .get_mut(event)
                .ok_or("lineage-not-bijective")?;
            if note.drum || std::mem::replace(&mut assigned[event], true) {
                return Err("lineage-not-bijective");
            }
            note.program = program;
            note.name = Some(name.clone());
        }
    }
    if baseline
        .notes
        .iter()
        .zip(assigned)
        .any(|(event, assigned)| assigned == event.drum)
        || !same_events(baseline, &candidate)
    {
        return Err("lineage-not-bijective");
    }
    if !midi_pairing_preserved(&candidate, stop)? {
        return Err("midi-pairing-ambiguity");
    }
    Ok(candidate)
}

impl Study {
    fn local_receipt(
        &self,
        baseline: &Stitched,
        midi_hex: Option<&str>,
        evidence: &[LocalEvidence],
    ) -> String {
        let status = if self.song.is_some() {
            "candidate"
        } else {
            "refused"
        };
        let reason = self
            .reason
            .map_or_else(|| "null".to_owned(), |r| format!("\"{r}\""));
        let hex = midi_hex.map_or_else(|| "null".to_owned(), |s| format!("\"{s}\""));
        let version = if self.frozen_fifo.is_some() {
            "v2"
        } else {
            "v1"
        };
        let frozen = self
            .frozen_fifo
            .as_ref()
            .map_or_else(String::new, |routes| {
                let list = routes
                    .iter()
                    .map(|(drum, program, pitch)| format!("[{drum},{program},{pitch}]"))
                    .collect::<Vec<_>>()
                    .join(",");
                format!(r#","frozen_fifo_routes":[{list}]"#)
            });
        let mut counts = [0usize; 5];
        let mut changed = 0usize;
        let rows = self.lineage.iter().zip(evidence).enumerate().map(|(event, (l, value))| {
            let old = &baseline.notes[event];
            let program = self.song.as_ref().map_or(old.program, |s| s.notes[event].program);
            changed += usize::from(old.program != program);
            let (index, kind, proposal) = match value {
                LocalEvidence::Unsupported => (0, "unsupported", None),
                LocalEvidence::Remainder => (1, "remainder", None),
                LocalEvidence::Supported(p) => (2, "supported", Some(*p)),
                LocalEvidence::PolicyConflict(p) => (3, "policy-conflict", Some(*p)),
                LocalEvidence::Drum => (4, "drum", None),
            };
            counts[index] += 1;
            let proposal = proposal.map_or_else(|| "null".to_owned(), |p| p.to_string());
            let row = l.context_row.map_or_else(|| "null".to_owned(), |n| n.to_string());
            format!(r#"{{"event":{event},"segment":{},"track":{},"row":{},"context_row":{row},"onset":{},"offset":{},"pitch":{},"velocity":{},"drum":{},"baseline_program":{},"candidate_program":{program},"evidence":"{kind}","proposal":{proposal}}}"#,
                l.origin.segment, l.origin.track, l.origin.row, old.note.start, old.note.end,
                old.note.pitch, old.note.velocity, old.drum, old.program)
        }).collect::<Vec<_>>().join(",");
        format!(
            r#"{{"local_supported_owners":"{version}","status":"{status}","reason":{reason},"source_rate":{},"source_frames":{},"contexts":{},"baseline_notes":{},"lineage":[{rows}],"unsupported":{},"remainder":{},"supported":{},"policy_conflict":{},"drums":{},"changed_notes":{changed},"identity_preserved":{},"midi_hex":{hex}{frozen}}}"#,
            self.source_rate,
            self.source_frames,
            self.decisions,
            baseline.notes.len(),
            counts[0],
            counts[1],
            counts[2],
            counts[3],
            counts[4],
            self.song
                .as_ref()
                .is_some_and(|candidate| same_events(baseline, candidate))
        )
    }

    pub fn refuse_output(&mut self) {
        self.reason = Some("candidate-output-limit");
        self.song = None;
    }

    pub fn receipt(&self, baseline: &Stitched, midi_hex: Option<&str>) -> String {
        if let Some(evidence) = &self.local_evidence {
            return self.local_receipt(baseline, midi_hex, evidence);
        }
        let status = if self.song.is_some() {
            "candidate"
        } else {
            "refused"
        };
        let reason = self
            .reason
            .map_or_else(|| "null".to_owned(), |r| format!("\"{r}\""));
        let ratio = self
            .ratio
            .map_or_else(|| "null".to_owned(), |r| format!("\"{r:016x}\""));
        let contexts = self.contexts.iter().enumerate().map(|(segment, c)| format!(
            r#"{{"segment":{segment},"core":{:?},"context":{:?},"ratio_bits":"{:016x}","rows":{},"windows":{}}}"#,
            c.core, c.context, c.ratio, c.rows, c.windows)).collect::<Vec<_>>().join(",");
        let lineage = self.lineage.iter().enumerate().map(|(event, l)| {
            let old = &baseline.notes[event];
            let program = self.song.as_ref().map_or(old.program, |s| s.notes[event].program);
            let context_row = l.context_row.map_or_else(|| "null".to_owned(), |n| n.to_string());
            format!(r#"{{"event":{event},"segment":{},"track":{},"row":{},"context_row":{context_row},"onset":{},"offset":{},"pitch":{},"velocity":{},"drum":{},"baseline_program":{},"candidate_program":{program}}}"#,
                l.origin.segment,l.origin.track,l.origin.row,old.note.start,old.note.end,old.note.pitch,old.note.velocity,old.drum,old.program)
        }).collect::<Vec<_>>().join(",");
        let windows = self
            .windows
            .iter()
            .map(|w| {
                if self.mixed_window_seconds.is_some() {
                    format!(
                        r#"{{"segment":{},"origin":{},"local_origin":{},"seconds":{},"events":{:?}}}"#,
                        w.segment, w.origin, w.local_origin, w.seconds, w.events
                    )
                } else {
                    format!(
                        r#"{{"segment":{},"origin":{},"events":{:?}}}"#,
                        w.segment, w.origin, w.events
                    )
                }
            })
            .collect::<Vec<_>>()
            .join(",");
        let changed = self.song.as_ref().map_or(0, |s| {
            baseline
                .notes
                .iter()
                .zip(&s.notes)
                .filter(|(a, b)| a.program != b.program)
                .count()
        });
        let drums = baseline.notes.iter().filter(|n| n.drum).count();
        let hex = midi_hex.map_or_else(|| "null".to_owned(), |s| format!("\"{s}\""));
        let r = &self.retained;
        let s = &self.stitch;
        let schema = if self.mixed_window_seconds.is_some() {
            MIXED_SCHEMA
        } else {
            SCHEMA
        };
        let clock = self
            .mixed_window_seconds
            .map_or_else(String::new, |seconds| {
                format!(r#","base_window_seconds":{seconds}"#)
            });
        format!(
            r#"{{"instrument_scope":"{schema}","status":"{status}","reason":{reason},"feature_scope":"context","decision_scope":"source","source_rate":{},"source_frames":{},"source_decisions":{},"ratio_bits":{ratio}{clock},"decoder_config":{},"limits":{{"seconds":{MAX_SECONDS},"contexts":{MAX_CONTEXTS},"captured_rows":{MAX_ROWS},"owned_notes":{MAX_OWNED},"window_visits":{MAX_VISITS},"trace_rows":{MAX_TRACE_ROWS},"capture_bytes":{CAPTURE_BYTES}}},"retained":{{"contexts":{},"captured_rows":{},"windows":{},"window_visits":{},"capture_bytes":{},"decoder_rows":{},"decoder_windows":{},"decoder_window_visits":{}}},"contexts":[{contexts}],"lineage":[{lineage}],"windows":[{windows}],"stitch":{{"raw_rows":{},"created":{},"duplicates":{},"continuations":{},"dropped":{}}},"changed_notes":{changed},"drum_notes":{drums},"identity_preserved":{},"midi_hex":{hex}}}"#,
            self.source_rate,
            self.source_frames,
            self.decisions,
            self.config,
            self.contexts.len(),
            r.captured_rows,
            r.windows,
            r.window_visits,
            r.capture_bytes,
            r.decoder_rows,
            r.decoder_windows,
            r.decoder_window_visits,
            s.raw_rows,
            s.created,
            s.duplicates,
            s.continuations,
            s.dropped,
            self.song
                .as_ref()
                .is_some_and(|candidate| same_events(baseline, candidate))
        )
    }
}

#[cfg(test)]
mod tests;
