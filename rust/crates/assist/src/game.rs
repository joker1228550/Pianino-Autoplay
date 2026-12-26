//! Immutable keyboard feasibility for all adaptive tiers or one fixed tier.
//!
//! The reference is GameAssistKeyboardPlan3187.cs / GameAssistAdaptivePlan3187
//! in Release3187. This module sends nothing, owns no window/device/clock,
//! and neither certifies a measured profile nor arms a runtime. LocalPlan
//! remains responsible for allocation and human/human feasibility. Its notes
//! are already tempo-scaled; this gate never changes their times or owners.
//! A future owner must still enforce this plan's commitment horizon and the
//! live focus, physical input, cancellation and output-acknowledgement rules.
use crate::{Level, LocalPlan, Owner, PartNote, commit_horizon_ms};
use std::{
    collections::HashSet,
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

mod accepted;
mod key;
pub use key::{PhysicalKey, PianoKey, Projection, ProjectionError, ScanCode};

pub const MAX_NOTES: usize = 100_000;
/// The fixed route retains one verified keyboard variant per phrase. It
/// shares the established source/LocalPlan bound without enabling adaptation.
pub const MAX_FIXED_NOTES: usize = pianino_midi::MAX_NOTES;
pub const MAX_PHRASES: usize = 256;
pub const AUTO_GUARD_US: u64 = 12_000;
pub const SHIFT_LEAD_US: u64 = 8_000;
pub const SHIFT_TAIL_US: u64 = 8_000;
pub const MINIMUM_AUTO_HOLD_US: u64 = 15_000;
pub const USER_WINDOW_US: u64 = 130_000;
pub const USER_RELEASE_RESERVE_US: u64 = 20_000;
pub const MINIMUM_REST_US: u64 = 1_200_000;
const MAX_TIME_US: u64 = 4 * 60 * 60 * 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Down,
    Up,
}

/// Signed source-clock deadline: an opening shifted note at zero requires
/// Shift at -8000us. The caller must provide that preroll, never clamp it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    at_us: i64,
    key: PhysicalKey,
    action: Action,
    note_id: Option<u64>,
}

impl Edge {
    pub fn at_us(self) -> i64 {
        self.at_us
    }
    pub fn key(self) -> PhysicalKey {
        self.key
    }
    pub fn action(self) -> Action {
        self.action
    }
    /// None identifies a merged synthetic modifier interval, not note ID 0.
    pub fn note_id(self) -> Option<u64> {
        self.note_id
    }
    fn order(self) -> (i64, u8, u8, Option<u64>) {
        let kind = match (self.key, self.action) {
            (PhysicalKey::Piano(_), Action::Up) => 0,
            (PhysicalKey::LeftShift, Action::Up) => 1,
            (PhysicalKey::LeftShift, Action::Down) => 2,
            (PhysicalKey::Piano(_), Action::Down) => 3,
        };
        (self.at_us, kind, self.key.order(), self.note_id)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub human: usize,
    pub automatic: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteIssue {
    Time,
    Pitch,
    Input,
    DuplicateId,
    Order,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conflict {
    Key { key: PianoKey, previous_note: u64 },
    Shift { previous_note: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    AcceptedPlan,
    Cancelled,
    Allocation,
    InvalidOffset,
    InvalidHorizon {
        lookahead_ms: u32,
    },
    TooManyNotes {
        actual: usize,
        maximum: usize,
    },
    InvalidPhrases,
    InvalidNote {
        id: u64,
        issue: NoteIssue,
    },
    UnmappedInput {
        id: u64,
        calibration_key: Option<u8>,
    },
    UnavailableOwner {
        id: u64,
    },
    UnsupportedAutomatic {
        id: u64,
    },
    ShortAutomaticHold {
        id: u64,
        duration_us: u64,
    },
    Conflict {
        id: u64,
        conflict: Conflict,
    },
    UnsafeRest {
        previous_end_us: u64,
        next_start_us: u64,
    },
    UnsafeTransition {
        previous_phrase: usize,
        previous_tier: Level,
    },
    MissingOwners {
        minimum: Counts,
    },
}

/// No partial schedule escapes a failure. The first failing reservation is
/// deterministic; checked_variants includes the failed tier when applicable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure {
    pub phrase: Option<usize>,
    pub tier: Option<Level>,
    pub checked_variants: usize,
    pub issue: Issue,
}

#[derive(Clone, Copy, Default)]
struct Scope {
    phrase: Option<usize>,
    tier: Option<Level>,
    checked: usize,
}
impl Scope {
    fn failure(self, issue: Issue) -> Failure {
        Failure {
            phrase: self.phrase,
            tier: self.tier,
            checked_variants: self.checked,
            issue,
        }
    }
    fn check(self, cancelled: &impl Fn() -> bool) -> Result<(), Failure> {
        if cancelled() {
            Err(self.failure(Issue::Cancelled))
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Window {
    begin_ms: f64,
    end_ms: f64,
}

#[derive(Debug)]
pub struct Variant {
    owners: Box<[Owner]>,
    edges: Box<[Edge]>,
    counts: Counts,
    reserve: Window,
}
impl Variant {
    pub fn owners(&self) -> &[Owner] {
        &self.owners
    }
    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }
    pub fn counts(&self) -> Counts {
        self.counts
    }
}

#[derive(Debug)]
pub struct PreparedPhrase {
    range: Range<usize>,
    start_us: u64,
    end_us: u64,
    variants: [Option<Variant>; 5],
}
impl PreparedPhrase {
    pub fn note_range(&self) -> Range<usize> {
        self.range.clone()
    }
    pub fn start_us(&self) -> u64 {
        self.start_us
    }
    pub fn end_us(&self) -> u64 {
        self.end_us
    }
    pub fn variant(&self, tier: Level) -> Option<&Variant> {
        self.variants[tier as usize].as_ref()
    }
    /// Only tiers covered by this exact proof are available to a runtime.
    pub fn variants(&self) -> impl Iterator<Item = (Level, &Variant)> {
        Level::ALL
            .into_iter()
            .filter_map(|tier| self.variant(tier).map(|variant| (tier, variant)))
    }
}

/// All-phrase feasibility proof with immutable source/ownership and automatic
/// physical edges. Adaptive proves all five tiers; fixed proves only the
/// explicitly selected tier. There is deliberately no "play" method.
#[derive(Debug)]
pub struct Prepared {
    notes: Box<[PartNote]>,
    projection: Projection,
    phrases: Box<[PreparedPhrase]>,
    offset_ms: f64,
    horizon_ms: u32,
    minimum: Counts,
    checked_variants: usize,
    fixed_level: Option<Level>,
    accepted_timing: Option<crate::majestic::Timing>,
}
impl Prepared {
    pub fn prepare(
        source: &LocalPlan,
        projection: &Projection,
        offset_ms: f64,
        lookahead_ms: u32,
    ) -> Result<Self, Failure> {
        Self::prepare_cancellable(
            source,
            projection,
            offset_ms,
            lookahead_ms,
            &AtomicBool::new(false),
        )
    }

    pub fn prepare_cancellable(
        source: &LocalPlan,
        projection: &Projection,
        offset_ms: f64,
        lookahead_ms: u32,
        stop: &AtomicBool,
    ) -> Result<Self, Failure> {
        prepare(source, projection, offset_ms, lookahead_ms, &|| {
            stop.load(Ordering::Acquire)
        })
    }

    /// An explicit fixed selection, never an automatic fallback after an
    /// adaptive refusal. No unselected ownership or edge array is published.
    pub fn prepare_fixed_cancellable(
        source: &LocalPlan,
        projection: &Projection,
        offset_ms: f64,
        lookahead_ms: u32,
        level: Level,
        stop: &AtomicBool,
    ) -> Result<Self, Failure> {
        prepare_mode(
            source,
            projection,
            offset_ms,
            lookahead_ms,
            Some(level),
            &|| stop.load(Ordering::Acquire),
        )
    }

    pub fn notes(&self) -> &[PartNote] {
        &self.notes
    }
    pub fn projection(&self) -> &Projection {
        &self.projection
    }
    pub fn phrases(&self) -> &[PreparedPhrase] {
        &self.phrases
    }
    pub fn variant(&self, phrase: usize, tier: Level) -> Option<&Variant> {
        self.phrases
            .get(phrase)
            .and_then(|phrase| phrase.variant(tier))
    }
    pub fn fixed_level(&self) -> Option<Level> {
        self.fixed_level
    }
    pub fn offset_ms(&self) -> f64 {
        self.offset_ms
    }
    pub fn commit_horizon_ms(&self) -> u32 {
        self.horizon_ms
    }
    pub fn minimum_owners(&self) -> Counts {
        self.minimum
    }
    pub fn checked_variants(&self) -> usize {
        self.checked_variants
    }
}

fn reserved<T>(capacity: usize, scope: Scope) -> Result<Vec<T>, Failure> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(capacity)
        .map_err(|_| scope.failure(Issue::Allocation))?;
    Ok(values)
}

fn validate_notes(
    notes: &[PartNote],
    scope: Scope,
    cancelled: &impl Fn() -> bool,
) -> Result<(), Failure> {
    let mut ids = HashSet::new();
    ids.try_reserve(notes.len())
        .map_err(|_| scope.failure(Issue::Allocation))?;
    let mut previous = None;
    for (index, note) in notes.iter().enumerate() {
        if index % 1024 == 0 {
            scope.check(cancelled)?;
        }
        let issue = if note.start_us >= note.end_us || note.end_us > MAX_TIME_US {
            Some(NoteIssue::Time)
        } else if note.pitch > 127 {
            Some(NoteIssue::Pitch)
        } else if note.input.is_some_and(|input| input.key > 127) {
            Some(NoteIssue::Input)
        } else if previous.is_some_and(|start| start > note.start_us) {
            Some(NoteIssue::Order)
        } else if !ids.insert(note.id) {
            Some(NoteIssue::DuplicateId)
        } else {
            None
        };
        if let Some(issue) = issue {
            return Err(scope.failure(Issue::InvalidNote { id: note.id, issue }));
        }
        previous = Some(note.start_us);
    }
    scope.check(cancelled)
}

fn prepare(
    source: &LocalPlan,
    projection: &Projection,
    offset_ms: f64,
    lookahead_ms: u32,
    cancelled: &impl Fn() -> bool,
) -> Result<Prepared, Failure> {
    prepare_mode(source, projection, offset_ms, lookahead_ms, None, cancelled)
}

fn prepare_mode(
    source: &LocalPlan,
    projection: &Projection,
    offset_ms: f64,
    lookahead_ms: u32,
    fixed_level: Option<Level>,
    cancelled: &impl Fn() -> bool,
) -> Result<Prepared, Failure> {
    let mut scope = Scope::default();
    scope.check(cancelled)?;
    if !offset_ms.is_finite() || offset_ms.abs() > 250.0 {
        return Err(scope.failure(Issue::InvalidOffset));
    }
    let horizon_ms = commit_horizon_ms(Some(lookahead_ms))
        .map_err(|_| scope.failure(Issue::InvalidHorizon { lookahead_ms }))?;
    let notes = source.notes();
    let maximum = if fixed_level.is_some() {
        MAX_FIXED_NOTES
    } else {
        MAX_NOTES
    };
    if notes.len() > maximum {
        return Err(scope.failure(Issue::TooManyNotes {
            actual: notes.len(),
            maximum,
        }));
    }
    let parts = source.parts();
    if notes.is_empty()
        || parts.is_empty()
        || parts.len() > MAX_PHRASES
        || Level::ALL
            .iter()
            .filter(|&&level| fixed_level.is_none_or(|selected| level == selected))
            .any(|&level| source.fixed(level).len() != notes.len())
    {
        return Err(scope.failure(Issue::InvalidPhrases));
    }
    validate_notes(notes, scope, cancelled)?;
    let mut phrases: Vec<PreparedPhrase> = reserved(parts.len(), scope)?;
    let mut next = 0;
    let mut minimum = Counts::default();
    for (index, range) in parts.iter().enumerate() {
        scope.phrase = Some(index);
        scope.tier = None;
        scope.check(cancelled)?;
        if range.start != next || range.is_empty() || range.end > notes.len() {
            return Err(scope.failure(Issue::InvalidPhrases));
        }
        let part = &notes[range.clone()];
        let start_us = part[0].start_us;
        let end_us = part
            .iter()
            .map(|note| note.end_us)
            .max()
            .expect("nonempty phrase");
        if let Some(previous) = phrases.last()
            && start_us.saturating_sub(previous.end_us) < MINIMUM_REST_US
        {
            return Err(scope.failure(Issue::UnsafeRest {
                previous_end_us: previous.end_us,
                next_start_us: start_us,
            }));
        }
        let mut variants = std::array::from_fn(|_| None);
        for tier in Level::ALL
            .into_iter()
            .filter(|&tier| fixed_level.is_none_or(|selected| tier == selected))
        {
            scope.check(cancelled)?;
            scope.tier = Some(tier);
            scope.checked += 1;
            let variant = keyboard(
                part,
                &source.fixed(tier)[range.clone()],
                projection,
                offset_ms,
                scope,
                cancelled,
            )?;
            if let Some(previous) = phrases.last() {
                for (previous_tier, previous_variant) in previous.variants() {
                    if previous_variant.reserve.end_ms > variant.reserve.begin_ms {
                        return Err(scope.failure(Issue::UnsafeTransition {
                            previous_phrase: index - 1,
                            previous_tier,
                        }));
                    }
                }
            }
            variants[tier as usize] = Some(variant);
        }
        add_minimum(
            &mut minimum,
            variants.iter().flatten().map(|variant| variant.counts),
        );
        phrases.push(PreparedPhrase {
            range: range.clone(),
            start_us,
            end_us,
            variants,
        });
        next = range.end;
    }
    scope.phrase = None;
    scope.tier = None;
    scope.check(cancelled)?;
    if next != notes.len() {
        return Err(scope.failure(Issue::InvalidPhrases));
    }
    if minimum.human == 0 || minimum.automatic == 0 {
        return Err(scope.failure(Issue::MissingOwners { minimum }));
    }
    let mut retained = reserved(notes.len(), scope)?;
    retained.extend_from_slice(notes);
    scope.check(cancelled)?;
    Ok(Prepared {
        notes: retained.into_boxed_slice(),
        projection: projection.clone(),
        phrases: phrases.into_boxed_slice(),
        offset_ms,
        horizon_ms,
        minimum,
        checked_variants: scope.checked,
        fixed_level,
        accepted_timing: None,
    })
}

// Sum the per-phrase minima. This remains correct for any tier sequence,
// independently of LocalPlan's currently nested fixed variants.
fn add_minimum(total: &mut Counts, variants: impl IntoIterator<Item = Counts>) {
    let minimum = variants.into_iter().reduce(|a, b| Counts {
        human: a.human.min(b.human),
        automatic: a.automatic.min(b.automatic),
    });
    if let Some(minimum) = minimum {
        total.human += minimum.human;
        total.automatic += minimum.automatic;
    }
}

#[derive(Clone, Copy)]
struct Reservation {
    note: PartNote,
    owner: Owner,
    key: PianoKey,
    window: Window,
}
#[derive(Clone, Copy)]
struct End {
    at_ms: f64,
    id: u64,
}

fn overlapping(values: impl IntoIterator<Item = Option<End>>, begin_ms: f64) -> Option<End> {
    values
        .into_iter()
        .flatten()
        .filter(|end| end.at_ms > begin_ms)
        .max_by(|a, b| a.at_ms.total_cmp(&b.at_ms).then_with(|| b.id.cmp(&a.id)))
}
fn extend(slot: &mut Option<End>, next: End) {
    if slot.is_none_or(|old| next.at_ms > old.at_ms || next.at_ms == old.at_ms && next.id < old.id)
    {
        *slot = Some(next);
    }
}

fn keyboard(
    notes: &[PartNote],
    owners: &[Owner],
    projection: &Projection,
    offset_ms: f64,
    scope: Scope,
    cancelled: &impl Fn() -> bool,
) -> Result<Variant, Failure> {
    if notes.is_empty() || notes.len() != owners.len() {
        return Err(scope.failure(Issue::InvalidPhrases));
    }
    let mut reservations = reserved(notes.len(), scope)?;
    let mut counts = Counts::default();
    let mut reserve = Window {
        begin_ms: f64::INFINITY,
        end_ms: f64::NEG_INFINITY,
    };
    for (index, (&note, &owner)) in notes.iter().zip(owners).enumerate() {
        if index % 1024 == 0 {
            scope.check(cancelled)?;
        }
        let key = note
            .input
            .and_then(|input| projection.key(input.key))
            .ok_or_else(|| {
                scope.failure(Issue::UnmappedInput {
                    id: note.id,
                    calibration_key: note.input.map(|input| input.key),
                })
            })?;
        let user = match owner {
            Owner::Human => {
                counts.human += 1;
                true
            }
            Owner::Piano => {
                counts.automatic += 1;
                false
            }
            Owner::Unavailable => {
                return Err(scope.failure(Issue::UnavailableOwner { id: note.id }));
            }
        };
        if !user && !note.piano_supported {
            return Err(scope.failure(Issue::UnsupportedAutomatic { id: note.id }));
        }
        if !user && note.end_us - note.start_us < MINIMUM_AUTO_HOLD_US {
            return Err(scope.failure(Issue::ShortAutomaticHold {
                id: note.id,
                duration_us: note.end_us - note.start_us,
            }));
        }
        let (start, end) = (note.start_us as f64 / 1000.0, note.end_us as f64 / 1000.0);
        let window = if user {
            Window {
                begin_ms: start.min(start + offset_ms - USER_WINDOW_US as f64 / 1000.0)
                    - USER_RELEASE_RESERVE_US as f64 / 1000.0,
                end_ms: end.max(end + offset_ms + USER_WINDOW_US as f64 / 1000.0)
                    + USER_RELEASE_RESERVE_US as f64 / 1000.0,
            }
        } else {
            Window {
                begin_ms: start - AUTO_GUARD_US as f64 / 1000.0,
                end_ms: end + AUTO_GUARD_US as f64 / 1000.0,
            }
        };
        reserve.begin_ms = reserve.begin_ms.min(window.begin_ms);
        reserve.end_ms = reserve.end_ms.max(window.end_ms);
        reservations.push(Reservation {
            note,
            owner,
            key,
            window,
        });
    }
    scope.check(cancelled)?;
    reservations.sort_unstable_by(|a, b| {
        a.window
            .begin_ms
            .total_cmp(&b.window.begin_ms)
            .then_with(|| a.note.id.cmp(&b.note.id))
    });
    scope.check(cancelled)?;
    let mut key_end = [[None; 2]; 128];
    let mut modifier_end = [[None; 2]; 2];
    for (index, reservation) in reservations.iter().enumerate() {
        if index % 1024 == 0 {
            scope.check(cancelled)?;
        }
        let side = usize::from(reservation.owner == Owner::Human);
        let modifier = usize::from(reservation.note.input.expect("projected input").shift);
        let begin = reservation.window.begin_ms;
        let physical = usize::from(reservation.key.scan_code().code());
        let key_prior = if side == 0 {
            key_end[physical]
        } else {
            [key_end[physical][0], None]
        };
        if let Some(previous) = overlapping(key_prior, begin) {
            return Err(scope.failure(Issue::Conflict {
                id: reservation.note.id,
                conflict: Conflict::Key {
                    key: reservation.key,
                    previous_note: previous.id,
                },
            }));
        }
        let shift_prior = if side == 0 {
            [
                modifier_end[1 - modifier][0],
                modifier_end[1][1],
                (modifier == 1).then_some(modifier_end[0][1]).flatten(),
            ]
        } else {
            [
                modifier_end[1][0],
                (modifier == 1).then_some(modifier_end[0][0]).flatten(),
                None,
            ]
        };
        if let Some(previous) = overlapping(shift_prior, begin) {
            return Err(scope.failure(Issue::Conflict {
                id: reservation.note.id,
                conflict: Conflict::Shift {
                    previous_note: previous.id,
                },
            }));
        }
        let end = End {
            at_ms: reservation.window.end_ms,
            id: reservation.note.id,
        };
        extend(&mut key_end[physical][side], end);
        extend(&mut modifier_end[modifier][side], end);
    }
    reservations.retain(|reservation| reservation.owner == Owner::Piano);
    scope.check(cancelled)?;
    reservations
        .sort_unstable_by_key(|reservation| (reservation.note.start_us, reservation.note.id));
    scope.check(cancelled)?;
    let mut edges = reserved(counts.automatic * 4, scope)?;
    let mut shifted = None::<(i64, i64)>;
    for (index, reservation) in reservations.iter().enumerate() {
        if index % 1024 == 0 {
            scope.check(cancelled)?;
        }
        let note = reservation.note;
        let key = PhysicalKey::Piano(reservation.key);
        edges.push(Edge {
            at_us: note.start_us as i64,
            key,
            action: Action::Down,
            note_id: Some(note.id),
        });
        edges.push(Edge {
            at_us: note.end_us as i64,
            key,
            action: Action::Up,
            note_id: Some(note.id),
        });
        if !note.input.expect("projected input").shift {
            continue;
        }
        let begin = note.start_us as i64 - SHIFT_LEAD_US as i64;
        let end = note.end_us as i64 + SHIFT_TAIL_US as i64;
        if shifted.is_some_and(|(_, previous_end)| begin > previous_end) {
            flush_shift(&mut edges, shifted.take());
        }
        shifted = Some(
            shifted.map_or((begin, end), |(previous_begin, previous_end)| {
                (previous_begin, previous_end.max(end))
            }),
        );
    }
    flush_shift(&mut edges, shifted);
    scope.check(cancelled)?;
    edges.sort_unstable_by_key(|edge| edge.order());
    scope.check(cancelled)?;
    let mut retained = reserved(owners.len(), scope)?;
    retained.extend_from_slice(owners);
    Ok(Variant {
        owners: retained.into_boxed_slice(),
        edges: edges.into_boxed_slice(),
        counts,
        reserve,
    })
}

fn flush_shift(edges: &mut Vec<Edge>, shifted: Option<(i64, i64)>) {
    if let Some((begin, end)) = shifted {
        edges.push(Edge {
            at_us: begin,
            key: PhysicalKey::LeftShift,
            action: Action::Down,
            note_id: None,
        });
        edges.push(Edge {
            at_us: end,
            key: PhysicalKey::LeftShift,
            action: Action::Up,
            note_id: None,
        });
    }
}

#[cfg(test)]
mod tests;
