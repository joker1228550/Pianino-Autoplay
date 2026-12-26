//! Preparation for local Assist. Input is a list of unique musical attacks
//! after tempo-map conversion and unison folding. The software piano has no
//! physical key conflicts with the player. This does not authorize game input.
use crate::{
    Adaptive, Capacity, Error, Level, Outcome, Phrase, Results, Review, Transition,
    commit_horizon_ms, safe_rest,
};
use std::collections::{HashSet, VecDeque};
use std::ops::Range;

mod measured;
#[cfg(test)]
mod measured_tests;
pub use measured::MeasuredProfile;

const GROUP: u64 = 12_000;
const WINDOW: u64 = 1_012_000;
const MAX_US: u64 = 4 * 3600 * 1_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Fingering {
    /// Index in the calibrated keyboard layout, in 0..128.
    pub key: u8,
    pub shift: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PartNote {
    pub id: u64,
    pub pitch: u8,
    pub start_us: u64,
    pub end_us: u64,
    pub input: Option<Fingering>,
    pub melody: bool,
    pub piano_supported: bool,
}

#[derive(Clone, Debug)]
pub struct PartProfile {
    pub notes_per_second: f64,
    pub held_keys: u32,
    pub repeat_ms: f64,
    pub lowest: u8,
    pub highest: u8,
    /// Minimum travel time per physical position between attack groups.
    pub travel_us: u32,
    pub shift_us: u32,
    /// A chord must be a subset of a measured rollover mask.
    pub chords: Vec<u128>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Owner {
    Human,
    Piano,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PartCounts {
    pub human: usize,
    pub piano: usize,
    pub unavailable: usize,
    /// Saturates at 97. The playback preflight also checks release tails.
    pub peak_piano: usize,
    pub peak_density: usize,
    pub peak_chord: usize,
}

impl PartCounts {
    pub fn playable(self) -> bool {
        self.human > 0 && self.piano > 0 && self.unavailable == 0 && self.peak_piano <= 96
    }

    // Only combine complete ranges separated by split()'s safe rest.
    // All held notes end, and all rolling density/chord windows reset.
    fn combine(self, other: Self) -> Self {
        Self {
            human: self.human + other.human,
            piano: self.piano + other.piano,
            unavailable: self.unavailable + other.unavailable,
            peak_piano: self.peak_piano.max(other.peak_piano),
            peak_density: self.peak_density.max(other.peak_density),
            peak_chord: self.peak_chord.max(other.peak_chord),
        }
    }
}

pub(super) fn count(notes: &[PartNote], owners: &[Owner]) -> PartCounts {
    let mut out = PartCounts::default();
    let mut tails = Vec::new();
    let mut attacks = VecDeque::new();
    let mut chord = VecDeque::new();
    for (n, owner) in notes.iter().zip(owners) {
        match owner {
            Owner::Human => {
                out.human += 1;
                let t = n.start_us;
                attacks.push_back(t);
                chord.push_back(t);
                while t - attacks[0] >= WINDOW {
                    attacks.pop_front();
                }
                while t - chord[0] > GROUP {
                    chord.pop_front();
                }
                out.peak_density = out.peak_density.max(attacks.len());
                out.peak_chord = out.peak_chord.max(chord.len());
            }
            Owner::Piano => {
                out.piano += 1;
                // 97 already fails preflight, even if many more overlap.
                if out.peak_piano <= 96 {
                    tails.retain(|&end| end > n.start_us);
                    tails.push(n.end_us);
                    out.peak_piano = out.peak_piano.max(tails.len());
                }
            }
            Owner::Unavailable => out.unavailable += 1,
        }
    }
    out
}

fn split(notes: &[PartNote], repeat_ms: f64) -> Vec<Range<usize>> {
    let mut segments = Vec::new();
    let mut first = 0;
    let mut end = 0;
    for (i, n) in notes.iter().enumerate() {
        let rest = n.start_us.saturating_sub(end) as f64 / 1000.0;
        if segments.len() < 255 && safe_rest(i - first, rest, repeat_ms) {
            segments.push(first..i);
            first = i;
        }
        end = end.max(n.end_us);
    }
    segments.push(first..notes.len());
    segments
}

fn prepare_notes(
    source: &[PartNote],
    measured: Option<&MeasuredProfile>,
    speed_percent: u16,
    whole_song: bool,
) -> Result<Vec<PartNote>, Error> {
    if source.is_empty() || source.len() > 250_000 {
        return Err(Error::InvalidNote);
    }
    if !matches!(speed_percent, 50 | 70 | 85 | 100) {
        return Err(Error::InvalidTime);
    }
    let mut notes = source.to_vec();
    let mut ids = HashSet::with_capacity(notes.len());
    let speed = u64::from(speed_percent);
    let scale = |us: u64| (us * 100 + speed / 2) / speed;
    let mut simultaneous = 0u128;
    let mut previous = None;
    for n in &mut notes {
        if let Some(measured) = measured {
            n.input = measured.fingering(n.pitch);
        }
        if n.start_us >= n.end_us || n.end_us > MAX_US || (whole_song && scale(n.end_us) > MAX_US) {
            return Err(Error::InvalidTime);
        }
        if previous.is_some_and(|t| t > n.start_us) {
            return Err(Error::InvalidOrder);
        }
        if previous != Some(n.start_us) {
            simultaneous = 0;
        }
        if n.pitch > 127
            || n.input.is_some_and(|k| k.key > 127)
            || !ids.insert(n.id)
            || simultaneous & (1u128 << n.pitch) != 0
        {
            return Err(Error::InvalidNote);
        }
        simultaneous |= 1u128 << n.pitch;
        previous = Some(n.start_us);
        n.start_us = scale(n.start_us);
        n.end_us = scale(n.end_us);
    }
    Ok(notes)
}

fn variant(
    notes: &[PartNote],
    profile: &PartProfile,
    measured: Option<&MeasuredProfile>,
    cap: Capacity,
    upper: Option<&[Owner]>,
    duet: bool,
) -> Vec<Owner> {
    let lead_reservations = measured
        .filter(|_| duet)
        .map(|profile| measured_lead_reservations(notes, profile));
    let mut owners: Vec<_> = notes
        .iter()
        .map(|n| {
            if n.piano_supported {
                Owner::Piano
            } else {
                Owner::Unavailable
            }
        })
        .collect();
    let mut starts = VecDeque::<u64>::new();
    let mut last = [None::<u64>; 128];
    let mut held = Vec::<(Fingering, u64)>::new();
    let mut previous = None::<(Fingering, u64)>;
    let mut group = Vec::new();
    let mut selected = Vec::with_capacity(10);
    let mut i = 0;
    while i < notes.len() {
        let anchor = notes[i].start_us;
        // Use the earliest onset to conservatively budget the entire group.
        while starts.front().is_some_and(|&t| anchor - t >= WINDOW) {
            starts.pop_front();
        }
        held.retain(|&(_, end)| end > anchor);
        group.clear();
        while i < notes.len() && notes[i].start_us - anchor <= GROUP {
            let n = notes[i];
            if let Some(input) = n.input {
                if (profile.lowest..=profile.highest).contains(&n.pitch)
                    && upper.is_none_or(|plan| plan[i] == Owner::Human)
                {
                    let jump = previous.map_or(0, |(p, _)| p.key.abs_diff(input.key));
                    group.push((!n.melody, jump, n.id, i, input));
                }
            }
            i += 1;
        }
        group.sort_unstable_by_key(|&(backing, jump, id, _, _)| (backing, jump, id));
        let mut latest = previous;
        selected.clear();
        for &(_, _, _, idx, input) in &group {
            if lead_reservations.as_ref().is_some_and(|reserved| {
                let (overlaps_lead, incompatible) = reserved[idx];
                incompatible || (overlaps_lead && cap.held_keys < 2)
            }) {
                continue;
            }
            if starts.len() + selected.len() >= cap.density as usize
                || held.len() >= cap.held_keys as usize
            {
                break;
            }
            let n = notes[idx];
            let t = n.start_us;
            // A measured travel limit describes physical positions, not
            // elapsed microseconds. The first accepted key of a group must
            // be reachable; the remaining keys require their measured chord.
            if selected.is_empty()
                && measured.is_some_and(|m| {
                    previous.is_some_and(|(p, _)| p.key.abs_diff(input.key) > m.max_travel)
                })
            {
                continue;
            }
            if last[usize::from(input.key)]
                .is_some_and(|p| t.abs_diff(p) < (cap.repeat_ms * 1000.0).ceil() as u64)
            {
                continue;
            }
            if previous.is_some_and(|(p, at)| {
                let travel = u64::from(p.key.abs_diff(input.key)) * u64::from(profile.travel_us);
                let shift = if p.shift == input.shift {
                    0
                } else {
                    u64::from(profile.shift_us)
                };
                t - at < travel.max(shift)
            }) {
                continue;
            }
            if held
                .iter()
                .any(|(p, _)| p.key == input.key || p.shift != input.shift)
            {
                continue;
            }
            let mask = held
                .iter()
                .fold(1u128 << input.key, |m, (p, _)| m | (1u128 << p.key));
            let chords = measured
                .filter(|_| input.shift)
                .map_or(profile.chords.as_slice(), |m| m.shifted_chords.as_slice());
            if !held.is_empty() && !chords.iter().any(|&c| mask & c == mask) {
                continue;
            }
            owners[idx] = Owner::Human;
            last[usize::from(input.key)] = Some(t);
            held.push((input, n.end_us));
            selected.push(t);
            if latest.is_none_or(|(_, at)| t > at) {
                latest = Some((input, t));
            }
        }
        previous = latest;
        selected.sort_unstable();
        starts.extend(selected.iter().copied());
    }
    // Keep both participants for a sparse joint performance when possible.
    if duet && owners.len() > 1 && owners.iter().all(|&o| o == Owner::Human) {
        if let Some(index) = notes
            .iter()
            .rposition(|n| n.piano_supported && !n.melody)
            .or_else(|| notes.iter().rposition(|n| n.piano_supported))
        {
            owners[index] = Owner::Piano;
        }
    }
    owners
}

/// A playable leading bass must not occupy the only verified hand position
/// for an entire later melody. Reserve that lower hold for accompaniment
/// when the measured profile cannot combine it with an overlapping upper
/// line. A confirmed compatible chord stays available at levels allowing
/// two held keys. This preparation never changes already shown assignments.
fn measured_lead_reservations(notes: &[PartNote], profile: &MeasuredProfile) -> Vec<(bool, bool)> {
    let mut groups = Vec::new();
    let mut first = 0;
    while first < notes.len() {
        let mut end = first + 1;
        while end < notes.len() && notes[end].start_us - notes[first].start_us <= GROUP {
            end += 1;
        }
        groups.push(first..end);
        first = end;
    }
    // Keep two later onsets per pitch so a sustained lower voice yields to
    // an actual line. One short overlap remains governed by chronological
    // allocation, including the measured Shift/chord exclusion rules.
    let mut next = [[None::<usize>; 2]; 128];
    let mut reserved = vec![(false, false); notes.len()];
    for group in groups.into_iter().rev() {
        for index in group.clone() {
            let note = notes[index];
            let Some(input) = note.input else { continue };
            let mut first_onset = None::<u64>;
            let mut multiple_onsets = false;
            let mut incompatible = false;
            for &later in next
                .iter()
                .skip(usize::from(note.pitch) + 1)
                .flatten()
                .flatten()
            {
                let later = notes[later];
                if later.start_us >= note.end_us {
                    continue;
                }
                let key = later.input.unwrap();
                if let Some(first) = first_onset {
                    multiple_onsets |= first.abs_diff(later.start_us) > GROUP;
                } else {
                    first_onset = Some(later.start_us);
                }
                let distance = input.key.abs_diff(key.key);
                incompatible |= input.shift != key.shift
                    || input.key == key.key
                    || distance > profile.max_travel
                    || !profile.covers_mask(input.shift, (1u128 << input.key) | (1u128 << key.key));
            }
            if multiple_onsets {
                reserved[index] = (true, incompatible);
            }
        }
        let mut inserted = [false; 128];
        for index in group {
            let note = notes[index];
            let pitch = usize::from(note.pitch);
            if note.melody && note.input.is_some() && !inserted[pitch] {
                next[pitch] = [Some(index), next[pitch][0]];
                inserted[pitch] = true;
            }
        }
    }
    reserved
}

// The index is immutable for a prepared take. At most 256 phrases,
// five levels, and one suffix entry per phrase. No note arrays are copied
// while considering a transition. The full count() remains the oracle.
struct PhraseIndex {
    end: Vec<u64>,
    counts: [Vec<PartCounts>; 5],
    suffix: [Vec<PartCounts>; 5],
}

impl PhraseIndex {
    fn new(notes: &[PartNote], parts: &[Range<usize>], fixed: &[Vec<Owner>; 5]) -> Self {
        let end = parts
            .iter()
            .map(|part| notes[part.clone()].iter().map(|n| n.end_us).max().unwrap())
            .collect();
        let counts = std::array::from_fn(|level| {
            parts
                .iter()
                .map(|part| count(&notes[part.clone()], &fixed[level][part.clone()]))
                .collect::<Vec<_>>()
        });
        let suffix = std::array::from_fn(|level| {
            let mut rows = vec![PartCounts::default(); parts.len() + 1];
            for i in (0..parts.len()).rev() {
                rows[i] = counts[level][i].combine(rows[i + 1]);
            }
            rows
        });
        Self {
            end,
            counts,
            suffix,
        }
    }

    fn proposed(&self, levels: &[Level], from: usize, level: Level) -> PartCounts {
        let before = levels[..from]
            .iter()
            .enumerate()
            .fold(PartCounts::default(), |total, (index, &level)| {
                total.combine(self.counts[level as usize][index])
            });
        before.combine(self.suffix[level as usize][from])
    }
}

/// Five variants prepared together. Lower levels can only remove player
/// attacks from the immediately higher plan. No timing is edited at runtime.
pub struct LocalPlan {
    notes: Vec<PartNote>,
    speed_percent: u16,
    fixed: [Vec<Owner>; 5],
    parts: Vec<Range<usize>>,
    levels: Vec<Level>,
    owners: Vec<Owner>,
    index: PhraseIndex,
    travel: Option<measured::TravelIndex>,
    current_counts: PartCounts,
    control: Adaptive,
    visible_us: u64,
    paused: bool,
    reviewed: usize,
}

impl LocalPlan {
    pub fn prepare(
        source: &[PartNote],
        profile: &PartProfile,
        speed_percent: u16,
        selected: Option<Level>,
    ) -> Result<Self, Error> {
        Self::prepare_profile(source, profile, None, speed_percent, selected, true)
    }

    /// Prepare the local player/accompaniment plan using a compatible
    /// measured keyboard profile. The original input fingerings cannot
    /// override the measured layout, and out-of-layout notes stay in piano.
    pub fn prepare_measured(
        source: &[PartNote],
        profile: &MeasuredProfile,
        speed_percent: u16,
        selected: Option<Level>,
    ) -> Result<Self, Error> {
        Self::prepare_profile(
            source,
            profile.profile(),
            Some(profile),
            speed_percent,
            selected,
            true,
        )
    }

    pub fn prepare_measured_skill(
        source: &[PartNote],
        skill: &crate::fixed::Skill,
        speed_percent: u16,
        selected: Option<Level>,
    ) -> Result<Self, Error> {
        if source
            .iter()
            .any(|note| note.input != crate::fixed::Skill::fingering(note.pitch))
        {
            return Err(Error::InvalidNote);
        }
        let profile = skill.local_profile(&crate::fixed::Skill::record_layout())?;
        Self::prepare_measured(source, &profile, speed_percent, selected)
    }

    pub fn measured_part_playable(
        source: &[PartNote],
        skill: &crate::fixed::Skill,
        speed_percent: u16,
    ) -> Result<bool, Error> {
        let profile = skill.local_profile(&crate::fixed::Skill::record_layout())?;
        let assigned = vec![true; source.len()];
        Ok(profile
            .validate_assignment(source, &assigned, speed_percent)
            .is_ok())
    }

    fn prepare_profile(
        source: &[PartNote],
        profile: &PartProfile,
        measured: Option<&MeasuredProfile>,
        speed_percent: u16,
        selected: Option<Level>,
        duet: bool,
    ) -> Result<Self, Error> {
        if source.is_empty() || source.len() > 250_000 {
            return Err(Error::InvalidNote);
        }
        // Every allowed boundary must reset all inter-key travel budgets.
        if profile.highest > 127
            || profile.lowest > profile.highest
            || u64::from(profile.travel_us) * 127 > 1_200_000
            || profile.shift_us > 1_200_000
        {
            return Err(Error::InvalidProfile);
        }
        let notes = prepare_notes(source, measured, speed_percent, true)?;
        let mut fixed: [Vec<Owner>; 5] = std::array::from_fn(|_| Vec::new());
        for level in Level::ALL.into_iter().rev() {
            let cap = level.limits(
                profile.notes_per_second,
                profile.held_keys,
                profile.repeat_ms,
            )?;
            let upper = level.next().map(|l| fixed[l as usize].as_slice());
            fixed[level as usize] = variant(&notes, profile, measured, cap, upper, duet);
        }
        let parts = split(&notes, profile.repeat_ms);
        let initial = selected.unwrap_or_default();
        let index = PhraseIndex::new(&notes, &parts, &fixed);
        let travel = measured
            .filter(|profile| duet && profile.max_travel < 35)
            .map(|profile| measured::TravelIndex::new(&notes, &parts, &fixed, profile.max_travel));
        let current_counts = index.suffix[initial as usize][0];
        Ok(Self {
            notes,
            speed_percent,
            owners: fixed[initial as usize].clone(),
            fixed,
            levels: vec![initial; parts.len()],
            parts,
            index,
            travel,
            current_counts,
            control: Adaptive::new(initial),
            visible_us: 0,
            paused: false,
            reviewed: 0,
        })
    }

    pub fn notes(&self) -> &[PartNote] {
        &self.notes
    }

    /// A game preflight must not silently reuse a slowed local exercise.
    pub fn speed_percent(&self) -> u16 {
        self.speed_percent
    }

    pub fn owners(&self) -> &[Owner] {
        &self.owners
    }

    pub fn fixed(&self, level: Level) -> &[Owner] {
        &self.fixed[level as usize]
    }

    pub fn parts(&self) -> &[Range<usize>] {
        &self.parts
    }

    pub fn levels(&self) -> &[Level] {
        &self.levels
    }

    pub fn counts(&self) -> PartCounts {
        self.current_counts
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.control.set_paused(paused);
    }

    /// Review completed phrases in order. Results must belong to the actual
    /// human part, unless a device loss invalidated this phrase.
    pub fn review(
        &mut self,
        index: usize,
        results: Results,
        interrupted: bool,
        now_us: u64,
    ) -> Result<Review, Error> {
        if index < self.reviewed {
            return Ok(Review::AlreadyReviewed);
        }
        if index != self.reviewed || index >= self.parts.len() {
            return Err(Error::InvalidOrder);
        }
        let n = self.index.counts[self.levels[index] as usize][index].human;
        if !interrupted && results.expected() != n as u64 {
            return Err(Error::InvalidNote);
        }
        let end = self.index.end[index];
        if now_us <= end + 380_000 {
            return Ok(Review::Waiting);
        }
        let mut phrase = Phrase::new(
            index as u64,
            self.levels[index],
            end as f64 / 1000.0,
            results,
        );
        phrase.interrupted = interrupted;
        let r = self.control.review(phrase, now_us as f64 / 1000.0)?;
        if r != Review::Waiting {
            self.reviewed += 1;
            self.visible_us = self.visible_us.max(now_us);
        }
        Ok(r)
    }

    /// Call when the look-ahead changes, and again after each review.
    /// Once visible, an attack stays committed even if the view is shortened.
    pub fn adapt(&mut self, now_us: u64, shown_through_us: u64) -> Transition {
        if self.paused {
            return Transition::AlreadyVisible;
        }
        let horizon = u64::from(commit_horizon_ms(None).unwrap()) * 1000;
        self.visible_us = self
            .visible_us
            .max(now_us.saturating_add(horizon))
            .max(shown_through_us);
        let Some(next) = self.control.pending() else {
            return Transition::SamePlan;
        };
        let mut blocked = Transition::NoRest;
        for (index, part) in self.parts.iter().enumerate().skip(self.reviewed.max(1)) {
            if self.notes[part.start].start_us <= self.visible_us {
                blocked = Transition::AlreadyVisible;
                continue;
            }
            let proposed = self.fixed(next);
            let range = part.clone();
            if proposed[range.clone()] == self.owners[range.clone()] {
                blocked = Transition::SamePlan;
                continue;
            }
            let before = self.index.counts[self.levels[index] as usize][index];
            let after = self.index.counts[next as usize][index];
            if next > self.control.current()
                && after.peak_density > before.peak_density
                && after.peak_chord > before.peak_chord
            {
                blocked = Transition::DensityAndChordIncrease;
                continue;
            }
            let from = part.start;
            let counts = self.index.proposed(&self.levels, index, next);
            if !counts.playable() {
                return Transition::Unsafe;
            }
            if self
                .travel
                .as_ref()
                .is_some_and(|travel| !travel.accepts(&self.levels, index, next))
            {
                blocked = Transition::Unsafe;
                continue;
            }
            self.levels[index..].fill(self.control.commit(Transition::Safe));
            self.owners[from..].copy_from_slice(&self.fixed[next as usize][from..]);
            self.current_counts = counts;
            return Transition::Safe;
        }
        blocked
    }

    /// Also used by a short piece, where two complete attempts replace
    /// two independent phrases but the safety check must stay identical.
    pub fn next_transition(&self) -> Transition {
        let mut transition = Transition::Unsafe;
        if self.reviewed == self.parts.len() && self.counts().playable() {
            if let Some(level) = self.control.ceiling().next() {
                let next = self.fixed(level);
                transition = if next == self.fixed(self.control.ceiling()) {
                    Transition::SamePlan
                } else if self.index.suffix[level as usize][0].playable() {
                    Transition::Safe
                } else {
                    Transition::Unsafe
                };
            }
        }
        transition
    }

    pub fn finish(&mut self, outcome: Outcome) -> Option<Level> {
        self.control.finish(outcome, self.next_transition())
    }
}

#[cfg(test)]
mod phrase_index_tests {
    use super::*;

    fn source(phrases: usize, per_phrase: usize, rest: u64) -> Vec<PartNote> {
        (0..phrases * per_phrase)
            .map(|i| {
                let pitch = [60, 64, 67, 65, 62][i % 5];
                let start = (i / per_phrase) as u64 * (per_phrase as u64 * 40_000 + rest)
                    + (i % per_phrase) as u64 * 40_000;
                PartNote {
                    id: i as u64,
                    pitch,
                    start_us: start,
                    end_us: start + 20_000,
                    input: Some(Fingering {
                        key: pitch,
                        shift: false,
                    }),
                    melody: true,
                    piano_supported: true,
                }
            })
            .collect()
    }

    fn profile() -> PartProfile {
        PartProfile {
            notes_per_second: 12.,
            held_keys: 4,
            repeat_ms: 90.,
            lowest: 36,
            highest: 96,
            travel_us: 0,
            shift_us: 0,
            chords: vec![u128::MAX],
        }
    }

    fn verify_index(plan: &LocalPlan) {
        assert_eq!(plan.counts(), count(&plan.notes, &plan.owners));
        for level in Level::ALL {
            assert_eq!(
                plan.index.suffix[level as usize][0],
                count(&plan.notes, plan.fixed(level))
            );
            for (i, range) in plan.parts.iter().enumerate() {
                assert_eq!(
                    plan.index.counts[level as usize][i],
                    count(
                        &plan.notes[range.clone()],
                        &plan.fixed(level)[range.clone()]
                    )
                );
            }
        }
    }

    #[test]
    fn indexed_phrase_counts_match_full_scan_at_all_safe_rest_boundaries() {
        for (phrases, per_phrase, rest) in [(8, 150, 0), (8, 150, 1_180_000), (8, 150, 8_000_000)] {
            for speed in [50, 70, 85, 100] {
                let mut plan = LocalPlan::prepare(
                    &source(phrases, per_phrase, rest),
                    &profile(),
                    speed,
                    Some(Level::Expert),
                )
                .unwrap();
                verify_index(&plan);
                let original = plan.notes().to_vec();
                for i in 0..plan.parts.len() {
                    let n = plan.index.counts[plan.levels[i] as usize][i].human as u32;
                    let now = plan.index.end[i] + 381_000;
                    let result = if i % 6 < 2 {
                        Results::new(0, 0, 0, n, 0)
                    } else {
                        Results::new(n, 0, 0, 0, 0)
                    };
                    plan.review(i, result, false, now).unwrap();
                    let old = plan.owners.clone();
                    let decision = plan.adapt(now, now);
                    let fixed = plan
                        .notes
                        .partition_point(|n| n.start_us <= plan.visible_us);
                    assert_eq!(&old[..fixed], &plan.owners[..fixed]);
                    if decision != Transition::Safe {
                        assert_eq!(old, plan.owners);
                    }
                    assert_eq!(plan.counts(), count(&plan.notes, &plan.owners));
                    assert_eq!(plan.notes, original);
                }
            }
        }
    }

    #[test]
    fn indexed_maximum_note_count_and_capped_phrase_suffix_match_oracle() {
        let notes = source(500, 500, 1_200_000);
        let plan = LocalPlan::prepare(&notes, &profile(), 100, Some(Level::Expert)).unwrap();
        assert_eq!(plan.notes.len(), 250_000);
        assert_eq!(plan.parts.len(), 256);
        verify_index(&plan);
        let mut levels = plan.levels.clone();
        for (i, level) in levels.iter_mut().enumerate() {
            *level = Level::ALL[i % 5];
        }
        let mut expected = plan.owners.clone();
        for (i, range) in plan.parts.iter().enumerate() {
            expected[range.clone()].copy_from_slice(&plan.fixed(levels[i])[range.clone()]);
        }
        for boundary in [0, 1, 128, 255, 256] {
            for level in Level::ALL {
                let mut candidate = expected.clone();
                if let Some(part) = plan.parts.get(boundary) {
                    candidate[part.start..].copy_from_slice(&plan.fixed(level)[part.start..]);
                }
                assert_eq!(
                    plan.index.proposed(&levels, boundary, level),
                    count(&plan.notes, &candidate)
                );
            }
        }
    }

    #[test]
    #[ignore = "explicit long-plan component timing"]
    fn measured_indexed_phrase_budgets_250000() {
        use std::{hint::black_box, time::Instant};
        let raw = source(500, 500, 1_200_000);
        let start = Instant::now();
        let plan = LocalPlan::prepare(&raw, &profile(), 100, Some(Level::Expert)).unwrap();
        let prepare_ns = start.elapsed().as_nanos();
        let mut reference_ns = Vec::new();
        let mut indexed_ns = Vec::new();
        for trial in 0..6 {
            let mut expected = None;
            let order = if trial % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            };
            for indexed in order {
                let start = Instant::now();
                let mut values = Vec::new();
                for i in 0..128 {
                    let boundary = i % plan.parts.len();
                    let level = Level::ALL[i % 5];
                    let value = if indexed {
                        plan.index.proposed(&plan.levels, boundary, level)
                    } else {
                        let from = plan.parts[boundary].start;
                        let mut candidate = plan.owners.clone();
                        candidate[from..].copy_from_slice(&plan.fixed(level)[from..]);
                        count(&plan.notes, &candidate)
                    };
                    values.push(black_box(value));
                }
                let elapsed = start.elapsed().as_nanos();
                if indexed {
                    indexed_ns.push(elapsed);
                } else {
                    reference_ns.push(elapsed);
                }
                if let Some(reference) = expected.take() {
                    assert_eq!(reference, values);
                } else {
                    expected = Some(values);
                }
            }
        }
        println!(
            "PN_ASSIST_INDEXED_RESULT notes=250000 phrases=256 comparisons=128 prepare_ns={prepare_ns} reference_ns={reference_ns:?} indexed_ns={indexed_ns:?}"
        );
    }
}
