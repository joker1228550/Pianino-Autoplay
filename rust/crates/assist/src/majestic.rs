//! Local, reversible preparation of MIDI for the Majestic keyboard.
use std::sync::Arc;
pub mod projection;
pub mod sustain;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub struct Key {
    pub code: u8,
    pub shift: bool,
}

pub type Layout = [Option<Key>; 128];

/// Cancellation is reported at the preparation check that observed Stop.
/// A later Stop cannot change an already returned validation or build fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepareError {
    Cancelled,
    Fault(&'static str),
}

impl PrepareError {
    pub const fn message(self) -> &'static str {
        match self {
            Self::Cancelled => "Подготовка музыкальной партии отменена.",
            Self::Fault(message) => message,
        }
    }

    pub fn check_stop(stop: &std::sync::atomic::AtomicBool) -> Result<(), Self> {
        if stop.load(std::sync::atomic::Ordering::Acquire) {
            Err(Self::Cancelled)
        } else {
            Ok(())
        }
    }
}

impl From<&'static str> for PrepareError {
    fn from(message: &'static str) -> Self {
        Self::Fault(message)
    }
}

impl std::fmt::Display for PrepareError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message())
    }
}

impl std::error::Error for PrepareError {}

mod file;
mod measured;
mod provenance;
mod timing;
pub use measured::{AcousticReport, SOUND_US};
use pianino_midi::{Project, Song, legacy::ExecutionProfile};
use sustain::Reason;
pub use timing::{
    KeyDeadline, ManualTiming, Profile, Timing, TimingChoice, analyze, analyze_with_profile,
    analyze_with_timing,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tempo {
    Keep,
    AllowSlower,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clock {
    Beats,
    Onsets,
    Tails,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub clock: Clock,
    /// Input attacks in the current draft, before recovering any subdivisions.
    pub original: usize,
    pub folded: usize,
    pub merged: usize,
    pub shifted: usize,
    pub drums: usize,
    pub unavailable: usize,
    pub clipped: usize,
    /// Previously generated subdivisions collapsed for this preparation.
    /// Separate from any unsafe repeats already filtered on sheet import.
    pub restored: usize,
    pub added: usize,
    pub dense: usize,
    pub skipped_conflict: usize,
    pub grid_limited: bool,
    pub rejected: bool,
    pub speed: u16,
    /// Fixed note life measured by the owner, not keyboard hold time.
    pub acoustic: Option<AcousticReport>,
    pub before: Timing,
    pub after: Timing,
}
impl Report {
    pub fn playable(&self) -> bool {
        self.unavailable == 0 && self.after.fits()
    }
}

#[derive(Debug)]
pub struct Review {
    pub report: Report,
    pub song: Song,
    /// One group of input indices per exported attack, including generated ones.
    pub sources: Vec<Arc<[usize]>>,
    pub generated: Vec<bool>,
    repeat_reasons: Vec<Reason>,
    bytes: Vec<u8>,
    provenance: Option<provenance::Prepared>,
}
impl Review {
    /// This review was computed from this exact in-memory project snapshot
    /// and layout, and its public musical result has not been changed since.
    /// Does not authorize user acceptance, playback or OS input. A review
    /// made from a bare Song has no document provenance and returns false.
    pub fn matches_prepared_project(&self, project: &Project, layout: &Layout) -> bool {
        self.provenance
            .as_ref()
            .is_some_and(|prepared| prepared.matches(self, project, layout))
    }

    /// Indexed by the exported song, including newly generated attacks.
    /// The original attack summarizes the decisions across its whole hold.
    pub fn repeat_reason(&self, index: usize) -> &'static str {
        self.repeat_reasons
            .get(index)
            .map_or("Нота не найдена в игровой партии.", |r| r.label())
    }

    pub fn midi(&self) -> Result<&[u8], &'static str> {
        if !self.report.playable() {
            return Err("Партия требует проверки темпа и раскладки");
        }
        Ok(&self.bytes)
    }
    /// P09 keeps the encoded tempo at 100%; automatic slowing without
    /// time-stretching the vocal would invalidate musical synchronization.
    pub fn key_deadlines(&self, layout: &Layout) -> Result<Vec<KeyDeadline>, &'static str> {
        self.key_deadlines_cancellable(layout, &std::sync::atomic::AtomicBool::new(false))
    }

    pub fn key_deadlines_cancellable(
        &self,
        layout: &Layout,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Vec<KeyDeadline>, &'static str> {
        self.key_deadlines_typed(layout, stop)
            .map_err(PrepareError::message)
    }

    pub fn key_deadlines_typed(
        &self,
        layout: &Layout,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Vec<KeyDeadline>, PrepareError> {
        self.midi()?;
        if self.report.speed != 100 {
            return Err("Акапелла требует исходного темпа. Автозамедление отключено.".into());
        }
        timing::key_deadlines_typed(&self.song.notes, layout, self.report.after, stop)
    }

    /// Explicit MIDI-only route retains the reviewed encoded tempo. P09
    /// keeps its separate 100-percent guard for vocal synchronization.
    pub fn midi_only_deadlines(&self, layout: &Layout) -> Result<Vec<KeyDeadline>, &'static str> {
        self.midi_only_deadlines_cancellable(layout, &std::sync::atomic::AtomicBool::new(false))
    }

    pub fn midi_only_deadlines_cancellable(
        &self,
        layout: &Layout,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Vec<KeyDeadline>, &'static str> {
        self.midi_only_deadlines_typed(layout, stop)
            .map_err(PrepareError::message)
    }

    pub fn midi_only_deadlines_typed(
        &self,
        layout: &Layout,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Vec<KeyDeadline>, PrepareError> {
        self.midi()?;
        timing::key_deadlines_typed(&self.song.notes, layout, self.report.after, stop)
    }

    pub fn save(&self, path: &std::path::Path) -> Result<(), &'static str> {
        pianino_midi::project_file::export_midi_copy(path, self.midi()?)
    }
}

pub fn prepare(project: &Project, layout: &Layout, tempo: Tempo) -> Result<Review, &'static str> {
    prepare_with_profile(project, layout, tempo, Profile::Preparation)
}

/// Use the document's saved constraints without changing its profile or
/// selecting a different layout. Only AllowSlower can propose a new tempo.
pub fn prepare_with_profile(
    project: &Project,
    layout: &Layout,
    tempo: Tempo,
    profile: Profile,
) -> Result<Review, &'static str> {
    prepare_with_tails(project, layout, tempo, profile, None)
}

/// None honors the authenticated copy's setting. Without an explicit
/// choice, new recordings follow 3.17.9. Real beats always take priority.
pub fn prepare_with_tails(
    project: &Project,
    layout: &Layout,
    tempo: Tempo,
    profile: Profile,
    fill: Option<bool>,
) -> Result<Review, &'static str> {
    prepare_with_timing(
        project,
        layout,
        tempo,
        profile,
        fill,
        TimingChoice::Automatic,
    )
}

/// A frozen choice for this review. Manual intervals never authorize an
/// automatic tempo change, even if a future automatic default permits one.
pub fn prepare_with_timing(
    project: &Project,
    layout: &Layout,
    tempo: Tempo,
    profile: Profile,
    fill: Option<bool>,
    choice: TimingChoice,
) -> Result<Review, &'static str> {
    prepare_policy(project, layout, tempo, profile, fill, choice, false)
}

/// Current Studio preparation using the owner's measured two-second note
/// lifetime. Legacy public APIs remain exact compatibility references.
pub fn prepare_measured_with_timing(
    project: &Project,
    layout: &Layout,
    tempo: Tempo,
    profile: Profile,
    fill: Option<bool>,
    choice: TimingChoice,
) -> Result<Review, &'static str> {
    prepare_policy(project, layout, tempo, profile, fill, choice, true)
}

fn prepare_policy(
    project: &Project,
    layout: &Layout,
    tempo: Tempo,
    profile: Profile,
    fill: Option<bool>,
    choice: TimingChoice,
    measured: bool,
) -> Result<Review, &'static str> {
    let saved = project.sheet().and_then(|s| s.profile.as_ref());
    let song = project.song();
    // Clock provenance is authenticated against the immutable source, even
    // when an edit prevents us from joining any of its repeat groups.
    let archived = project.sheet().is_some();
    let marker = if archived {
        None
    } else {
        file::repeat_map(project.bytes(), project.original())
    };
    let clock = if archived
        || marker.is_some_and(|(_, clock)| clock != Clock::Beats)
        || pianino_midi::legacy_stream::uses_archive_clock(project)
    {
        if fill.unwrap_or_else(|| marker.is_some_and(|(_, clock)| clock == Clock::Tails)) {
            Clock::Tails
        } else {
            Clock::Onsets
        }
    } else {
        Clock::Beats
    };
    let recovered = if !project.edits().is_empty() {
        None
    } else if let Some(sheet) = project.sheet() {
        sheet
            .sustain
            .as_ref()
            .and_then(|plan| file::recover_sheet(song, plan))
    } else {
        marker.and_then(|(flags, _)| file::recover(project, flags))
    };
    let (base, links) = match &recovered {
        Some((input, links)) => (input, Some(links)),
        None => (song, None),
    };
    let mut review = review(base, layout, tempo, profile, clock, saved, choice, measured)?;
    if let Some(links) = links {
        // Reuse one immutable group for the whole span, even on very long holds.
        let mut expanded = vec![None; base.notes.len()];
        for ids in &mut review.sources {
            *ids = Arc::clone(expanded[ids[0]].get_or_insert_with(|| {
                ids.iter().flat_map(|i| links[*i].iter().copied()).collect()
            }));
        }
        review.report.restored = song.notes.len() - base.notes.len();
        review.report.original = song.notes.len();
    }
    // Capture only after recovered-source groups and their report are final.
    review.provenance = Some(provenance::Prepared::new(&review, project, layout)?);
    Ok(review)
}

pub fn review_song(
    source: &Song,
    layout: &Layout,
    tempo: Tempo,
    profile: Profile,
) -> Result<Review, &'static str> {
    review(
        source,
        layout,
        tempo,
        profile,
        Clock::Beats,
        None,
        TimingChoice::Automatic,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn review(
    source: &Song,
    layout: &Layout,
    tempo: Tempo,
    profile: Profile,
    clock: Clock,
    saved: Option<&ExecutionProfile>,
    choice: TimingChoice,
    measured: bool,
) -> Result<Review, &'static str> {
    let mut projection = projection::group_only(source, layout, 100)?;
    let before = analyze_with_timing(&projection.notes, layout, 100, profile, saved, choice)?;
    if !before.fits() {
        projection = projection::project(source, layout, 100)?
    }
    if projection.notes.is_empty() {
        return Err("Нет нот для выбранной раскладки");
    }
    let notes = &projection.notes;
    let base = if before.fits() {
        before
    } else {
        analyze_with_timing(notes, layout, 100, profile, saved, choice)?
    };
    let base_report = Report {
        clock,
        original: source.notes.len(),
        folded: projection.folded,
        merged: projection.merged,
        shifted: projection.shifted,
        drums: projection.drums,
        unavailable: projection.unavailable,
        restored: 0,
        clipped: 0,
        added: 0,
        dense: 0,
        skipped_conflict: 0,
        grid_limited: false,
        rejected: false,
        speed: 100,
        acoustic: measured.then(AcousticReport::default),
        before,
        after: base,
    };
    let mut upper = if choice.automatic()
        && tempo == Tempo::AllowSlower
        && !base.fits()
        && base.collisions == 0
        && projection.unavailable == 0
    {
        timing::upper_bound(notes, layout, profile, saved)?
    } else {
        1
    };
    // Dispatch may pass only at isolated speeds. Check every remaining
    // percentage, fastest first. Require a pass on the encoded clock too.
    let (report, export, repeat_reasons) = loop {
        let mut trial = base_report.clone();
        if upper >= 2 {
            trial.speed = upper;
            upper -= 1;
            trial.after = timing::probe(notes, layout, trial.speed, profile, saved)?;
            if !trial.after.fits() {
                continue;
            }
        }
        match render(source, &projection, layout, saved, &mut trial) {
            Ok((export, reasons)) if trial.speed == 100 || trial.playable() => {
                break (trial, export, reasons);
            }
            Ok(_) => continue,
            // A slower clock cannot repair an overflowing 24-bit MIDI
            // tempo. Return the blocked original review if no speed fits.
            Err(file::TEMPO_LIMIT) if trial.speed < 100 => upper = 1,
            Err(e) => return Err(e),
        }
    };
    let groups: Vec<Arc<[usize]>> = projection.sources.into_iter().map(Arc::from).collect();
    let sources = export
        .order
        .iter()
        .map(|&i| Arc::clone(&groups[i]))
        .collect();
    Ok(Review {
        report,
        song: export.song,
        sources,
        generated: export.generated,
        repeat_reasons,
        bytes: export.bytes,
        provenance: None,
    })
}

fn render(
    source: &Song,
    projection: &projection::Projection,
    layout: &Layout,
    saved: Option<&ExecutionProfile>,
    report: &mut Report,
) -> Result<(file::Export, Vec<Reason>), &'static str> {
    let notes = &projection.notes;
    let speed = report.speed;
    let profile = report.after.mode;
    // Use the encoded real-time tempo map, including rounding at an
    // explicitly approved lower speed. The baseline contains only authored
    // projection attacks and is never written to the source document.
    let baseline = if report.acoustic.is_some() {
        Some(file::encode(source, projection, &[], speed, report.clock)?)
    } else {
        None
    };
    let (mut repeats, reasons) = if let Some(base) = baseline.as_ref().filter(|_| report.playable())
    {
        let (plan, reasons) = measured::evaluate(source, base, layout)?;
        report.dense = plan.skipped_dense;
        report.skipped_conflict = plan.skipped_conflict;
        report.grid_limited = plan.grid_limited;
        (plan.repeats, reasons)
    } else if report.playable() {
        let (plan, reasons) = sustain::evaluate_mode(
            notes,
            layout,
            (report.clock == Clock::Beats).then_some(source),
            speed,
            None,
            report.clock == Clock::Tails,
        )?;
        report.dense = plan.skipped_dense;
        report.skipped_conflict = plan.skipped_conflict;
        report.grid_limited = plan.grid_limited;
        (plan.repeats, reasons)
    } else {
        let why = if report.unavailable > 0 || report.after.collisions > 0 {
            Reason::Layout
        } else {
            Reason::Overload
        };
        (Vec::new(), vec![why; notes.len()])
    };
    let mut rejected = None;
    loop {
        let export = match file::encode(source, projection, &repeats, speed, report.clock) {
            Ok(v) => v,
            Err(_) if !repeats.is_empty() => {
                repeats.clear();
                rejected = Some(Reason::RejectedCopy);
                continue;
            }
            Err(e) => return Err(e),
        };
        // Re-check the actual encoded times, including tempo rounding.
        let after = analyze_with_timing(
            &export.song.notes,
            layout,
            100,
            profile,
            saved,
            report.after.choice,
        )?;
        if !repeats.is_empty()
            && (!after.fits() || !export.safe_repeats(layout, report.acoustic.is_some()))
        {
            repeats.clear();
            rejected = Some(if after.fits() {
                Reason::RejectedSpacing
            } else {
                Reason::RejectedTiming
            });
            continue;
        }
        report.rejected = rejected.is_some();
        report.after = after;
        report.added = repeats.len();
        report.clipped = export.clipped;
        if let Some(baseline) = &baseline {
            report.acoustic = Some(measured::coverage(baseline, &export, layout)?);
        }
        // A global retry only removed proposed repetitions. Keep the
        // specific reason for unrelated notes (e.g. a short melody note).
        let repeat_reasons = export
            .order
            .iter()
            .zip(&export.generated)
            .map(|(&i, &generated)| match reasons[i] {
                _ if generated => Reason::Generated,
                r @ (Reason::Added | Reason::PartDense | Reason::PartConflict) => {
                    rejected.unwrap_or(r)
                }
                other => other,
            })
            .collect();
        return Ok((export, repeat_reasons));
    }
}
