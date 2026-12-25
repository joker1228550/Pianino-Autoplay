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

mod file;
mod timing;
use pianino_midi::{Project, Song, legacy::ExecutionProfile};
use sustain::{Policy as SustainPolicy, Reason};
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

#[derive(Debug, Clone)]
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
    pub before: Timing,
    pub after: Timing,
    pub sustain_policy: sustain::Policy,
    /// Diagnostic of encoded MIDI segments, not measured audio.
    pub sound_model: Option<SoundModel>,
}

/// A fixed sound does not make a short authored MIDI note two seconds.
/// Report segment mismatches without assuming how the game mixes samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SoundModel {
    pub long_segments: usize,
    pub short_segments: usize,
    pub close_authored_attacks: usize,
    pub uncovered_us: u64,
    pub excess_us: u64,
}

impl SoundModel {
    fn measure(notes: &[pianino_midi::Note], generated: &[bool], layout: &Layout) -> Self {
        let mut out = Self::default();
        let mut last = [None; 512];
        for (note, &extra) in notes.iter().zip(generated) {
            let duration = note.end_us - note.start_us;
            if duration > sustain::MEASURED_NOTE_US {
                out.long_segments += 1;
                out.uncovered_us += duration - sustain::MEASURED_NOTE_US;
            } else if duration < sustain::MEASURED_NOTE_US {
                out.short_segments += 1;
                out.excess_us += sustain::MEASURED_NOTE_US - duration;
            }
            if let Some(key) = layout[usize::from(note.pitch)] {
                let slot = usize::from(key.code) * 2 + usize::from(key.shift);
                if !extra
                    && last[slot].is_some_and(|start: u64| {
                        note.start_us.saturating_sub(start) < sustain::MEASURED_NOTE_US
                    })
                {
                    out.close_authored_attacks += 1;
                }
                last[slot] = Some(note.start_us);
            }
        }
        out
    }

    pub fn summary(self) -> String {
        format!(
            "Замер: 2 с · MIDI длиннее: {} · короче: {} · близких исходных нажатий: {}",
            self.long_segments, self.short_segments, self.close_authored_attacks
        )
    }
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
}
impl Review {
    /// Indexed by the exported song, including newly generated attacks.
    /// The original attack summarizes the decisions across its whole hold.
    pub fn repeat_reason(&self, index: usize) -> &'static str {
        self.repeat_reasons
            .get(index)
            .map_or("Нота не найдена в игровой партии.", |r| {
                r.label(self.report.sustain_policy)
            })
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
        self.midi()?;
        if self.report.speed != 100 {
            return Err("Акапелла требует исходного темпа. Автозамедление отключено.");
        }
        timing::key_deadlines(&self.song.notes, layout, self.report.after, stop)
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
        self.midi()?;
        timing::key_deadlines(&self.song.notes, layout, self.report.after, stop)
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
    prepare_policy(
        project, layout, tempo, profile, fill, choice, SustainPolicy::Legacy3179,
    )
}

/// Explicit current Studio preparation, keeping authenticated source ownership
/// but recalculating new repeats with the owner's 2000 ms sound measurement.
pub fn prepare_measured_with_timing(
    project: &Project,
    layout: &Layout,
    tempo: Tempo,
    profile: Profile,
    fill: Option<bool>,
    choice: TimingChoice,
) -> Result<Review, &'static str> {
    prepare_policy(
        project, layout, tempo, profile, fill, choice, SustainPolicy::MeasuredTwoSeconds,
    )
}

fn prepare_policy(
    project: &Project,
    layout: &Layout,
    tempo: Tempo,
    profile: Profile,
    fill: Option<bool>,
    choice: TimingChoice,
    sustain_policy: SustainPolicy,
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
    let mut review = review(
        base, layout, tempo, profile, clock, saved, (choice, sustain_policy),
    )?;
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
        (TimingChoice::Automatic, SustainPolicy::Legacy3179),
    )
}

fn review(
    source: &Song,
    layout: &Layout,
    tempo: Tempo,
    profile: Profile,
    clock: Clock,
    saved: Option<&ExecutionProfile>,
    (choice, sustain_policy): (TimingChoice, SustainPolicy),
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
        before,
        after: base,
        sustain_policy,
        sound_model: None,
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
    let (mut repeats, reasons) = if report.playable() {
        let (plan, reasons) = sustain::evaluate_policy(
            notes,
            layout,
            (report.clock == Clock::Beats).then_some(source),
            speed,
            None,
            report.clock == Clock::Tails,
            report.sustain_policy,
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
        if !repeats.is_empty() && (!after.fits() || !export.safe_repeats(layout, report.sustain_policy)) {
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
        report.sound_model = (report.sustain_policy == SustainPolicy::MeasuredTwoSeconds)
            .then(|| SoundModel::measure(&export.song.notes, &export.generated, layout));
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
