//! Offline feasibility of personal Assist on one shared game keyboard.
//!
//! The local allocator remains authoritative for musical IDs, times and
//! human assignments. Unlike a software piano, both performers share the
//! same physical keys and Shift. This gate preserves their assignments and
//! rejects collisions; it never repairs a failed plan by moving an attack.
//! No target, keyboard observation, sender, clock or live session is opened.
//! A successful plan is not permission to start game input.

use crate::majestic::{Layout, Profile, Timing};
use crate::{Level, LocalPlan, Owner, PartCounts, PartNote, commit_horizon_ms};
use std::{
    collections::HashSet,
    fmt,
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

pub const MAX_FIXED_NOTES: usize = 250_000;
pub const MAX_ADAPTIVE_NOTES: usize = 100_000;
pub const MAX_PHRASES: usize = 256;
const MAX_US: u64 = 14_400_000_000;
const SHIFT: u8 = 0x2a;
const AUTO_GUARD_US: i64 = 12_000;
const SHIFT_LEAD_US: i64 = 8_000;
const SHIFT_TAIL_US: i64 = 8_000;
const MINIMUM_HOLD_US: i64 = 15_000;
const USER_WINDOW_US: i64 = 130_000;
const USER_RELEASE_US: i64 = 20_000;
const REST_US: u64 = 1_200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Fixed(Level),
    Adaptive { ceiling: Level },
}

impl Choice {
    pub fn level(self) -> Level {
        match self {
            Self::Fixed(level) | Self::Adaptive { ceiling: level } => level,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub choice: Choice,
    /// The exact accepted Review.report.after, including manual intervals.
    pub timing: Timing,
    /// Scoring correction reserves human input time; it never retimes MIDI.
    pub offset_us: i64,
    pub lookahead_ms: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Cancelled,
    Empty,
    TooLarge,
    AdaptiveTooLarge,
    PracticeTempo,
    InvalidTime,
    InvalidNote,
    InvalidOrder,
    DuplicateId,
    InvalidLayout,
    HumanLayout,
    InvalidTiming,
    Horizon,
    TimingBeyondHorizon,
    Unavailable,
    ShortHold,
    KeyConflict,
    ShiftConflict,
    KeyGap,
    ModifierLead,
    Burst,
    Polyphony,
    MissingHuman,
    MissingProgram,
    InvalidPhrase,
    UnsafeBoundary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rejection {
    pub reason: Reason,
    /// Zero-based phrase and exact rejected level, when applicable.
    pub phrase: Option<usize>,
    pub level: Option<Level>,
}

impl Rejection {
    fn new(reason: Reason) -> Self {
        Self {
            reason,
            phrase: None,
            level: None,
        }
    }

    fn at(mut self, phrase: usize, level: Level) -> Self {
        self.phrase = Some(phrase);
        self.level = Some(level);
        self
    }

    pub fn message(self) -> &'static str {
        match self.reason {
            Reason::Cancelled => "Подготовка игрового Assist отменена.",
            Reason::Empty => "В партии нет музыкальных атак.",
            Reason::TooLarge => "Игровая партия превышает 250 000 нот.",
            Reason::AdaptiveTooLarge => {
                "Адаптивная игра ограничена 100 000 нотами. Проверьте фиксированный уровень."
            }
            Reason::PracticeTempo => {
                "Игровой Assist не использует замедление локальной тренировки."
            }
            Reason::InvalidTime => "Проверьте время нот и поправку оценки в пределах ±250 мс.",
            Reason::InvalidNote => "Назначения не соответствуют исходным музыкальным атакам.",
            Reason::InvalidOrder => "Музыкальные атаки должны идти в исходном порядке времени.",
            Reason::DuplicateId => "У музыкальных атак повторяется идентификатор.",
            Reason::InvalidLayout => "Физическая раскладка отсутствует или неоднозначна.",
            Reason::HumanLayout => {
                "Партия человека рассчитана для другой физической раскладки. Выберите совместимый профиль."
            }
            Reason::InvalidTiming => "Профиль физических интервалов не прошёл проверку.",
            Reason::Horizon => "Игровой горизонт с запасом превышает поддерживаемые 8 500 мс.",
            Reason::TimingBeyondHorizon => {
                "Переход Shift требует подготовки раньше поддерживаемого горизонта."
            }
            Reason::Unavailable => "Не все назначения поддерживаются игровым вводом.",
            Reason::ShortHold => {
                "Длительность ноты сопровождения меньше принятого физического нажатия."
            }
            Reason::KeyConflict => {
                "Человек и сопровождение не могут безопасно разделить физическую клавишу."
            }
            Reason::ShiftConflict => "Сопровождение и партия человека конфликтуют по Shift.",
            Reason::KeyGap => "Повтор сопровождения нарушает принятый интервал отпускания клавиши.",
            Reason::ModifierLead => "Переход Shift нарушает принятый физический интервал.",
            Reason::Burst => "Группа сопровождения нарушает принятый предел или интервал нажатий.",
            Reason::Polyphony => "Сопровождение превышает 96 одновременно звучащих голосов.",
            Reason::MissingHuman => {
                "Не при всех разрешённых вариантах сохраняется партия человека. Проверьте фиксированный уровень."
            }
            Reason::MissingProgram => {
                "Не при всех разрешённых вариантах сохраняется сопровождение. Проверьте фиксированный уровень."
            }
            Reason::InvalidPhrase => "Границы фраз не дают безопасного отдыха между удержаниями.",
            Reason::UnsafeBoundary => {
                "Физические резервы или нажатия соседних вариантов фраз пересекаются."
            }
        }
    }
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for Rejection {}

/// Signed time preserves a Shift lead before musical time zero. The later
/// owner must place this plan on an explicit lead-in; it must not clamp it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEdge {
    pub at_us: i64,
    pub code: u8,
    pub down: bool,
    /// None only for a shared synthetic Shift edge. Notes keep their IDs.
    pub note_id: Option<u64>,
}

impl KeyEdge {
    fn order(self) -> u8 {
        match (self.code == SHIFT, self.down) {
            (false, false) => 0,
            (true, false) => 1,
            (true, true) => 2,
            (false, true) => 3,
        }
    }
}

#[derive(Debug)]
pub struct KeyboardPlan {
    owners: Vec<Owner>,
    counts: PartCounts,
    edges: Vec<KeyEdge>,
    reserve: (i64, i64),
}

impl KeyboardPlan {
    pub fn owners(&self) -> &[Owner] {
        &self.owners
    }
    pub fn counts(&self) -> PartCounts {
        self.counts
    }
    pub fn edges(&self) -> &[KeyEdge] {
        &self.edges
    }
}

#[derive(Debug)]
enum Plans {
    Fixed(KeyboardPlan),
    Adaptive(Vec<[KeyboardPlan; 5]>),
}

/// All fields are privately owned and immutable after a successful check.
/// A rejection returns no prefix of executable events or accepted variants.
#[derive(Debug)]
pub struct GameAssistPlan {
    notes: Vec<PartNote>,
    layout: Layout,
    settings: Settings,
    horizon_ms: u32,
    initial_owners: Vec<Owner>,
    initial_counts: PartCounts,
    minimum_parts: (usize, usize),
    phrases: Vec<Range<usize>>,
    plans: Plans,
}

impl GameAssistPlan {
    /// Use the already accepted musical version at its exact times. The
    /// LocalPlan must have no additional training slowdown, and its human
    /// fingering identity must match the separately supplied physical map.
    /// A generic unshifted local preset does not certify shifted game notes.
    pub fn prepare(
        source: &LocalPlan,
        physical_layout: &Layout,
        settings: Settings,
        cancel: &AtomicBool,
    ) -> Result<Self, Rejection> {
        prepare(
            Source {
                notes: source.notes(),
                fixed: std::array::from_fn(|i| source.fixed(Level::ALL[i])),
                phrases: source.parts(),
                speed: source.speed_percent(),
            },
            physical_layout,
            settings,
            &mut || cancel.load(Ordering::Acquire),
        )
    }

    pub fn notes(&self) -> &[PartNote] {
        &self.notes
    }
    pub fn physical_layout(&self) -> &Layout {
        &self.layout
    }
    pub fn settings(&self) -> Settings {
        self.settings
    }
    pub fn commit_horizon_ms(&self) -> u32 {
        self.horizon_ms
    }
    pub fn initial_owners(&self) -> &[Owner] {
        &self.initial_owners
    }
    pub fn initial_counts(&self) -> PartCounts {
        self.initial_counts
    }
    /// Guaranteed minimum human/program attacks over any permitted sequence.
    pub fn minimum_parts(&self) -> (usize, usize) {
        self.minimum_parts
    }
    pub fn phrases(&self) -> &[Range<usize>] {
        &self.phrases
    }
    pub fn checked_variants(&self) -> usize {
        match &self.plans {
            Plans::Fixed(_) => 1,
            Plans::Adaptive(phrases) => phrases.len() * Level::ALL.len(),
        }
    }

    pub fn fixed(&self) -> Option<&KeyboardPlan> {
        match &self.plans {
            Plans::Fixed(plan) => Some(plan),
            Plans::Adaptive(_) => None,
        }
    }

    /// Higher variants are checked before preparation succeeds, but cannot
    /// be retrieved for execution above the user's selected ceiling.
    pub fn phrase(&self, index: usize, level: Level) -> Option<&KeyboardPlan> {
        match (&self.plans, self.settings.choice) {
            (Plans::Adaptive(phrases), Choice::Adaptive { ceiling }) if level <= ceiling => {
                phrases.get(index)?.get(level as usize)
            }
            _ => None,
        }
    }
}

struct Source<'a> {
    notes: &'a [PartNote],
    fixed: [&'a [Owner]; 5],
    phrases: &'a [Range<usize>],
    speed: u16,
}

fn check(cancelled: &mut impl FnMut() -> bool) -> Result<(), Rejection> {
    if cancelled() {
        Err(Rejection::new(Reason::Cancelled))
    } else {
        Ok(())
    }
}

fn prepare(
    source: Source<'_>,
    layout: &Layout,
    settings: Settings,
    cancelled: &mut impl FnMut() -> bool,
) -> Result<GameAssistPlan, Rejection> {
    check(cancelled)?;
    if source.speed != 100 {
        return Err(Rejection::new(Reason::PracticeTempo));
    }
    if source.notes.is_empty() {
        return Err(Rejection::new(Reason::Empty));
    }
    if matches!(settings.choice, Choice::Adaptive { .. }) && source.notes.len() > MAX_ADAPTIVE_NOTES
    {
        return Err(Rejection::new(Reason::AdaptiveTooLarge));
    }
    if source.notes.len() > MAX_FIXED_NOTES {
        return Err(Rejection::new(Reason::TooLarge));
    }
    if !(-250_000..=250_000).contains(&settings.offset_us) {
        return Err(Rejection::new(Reason::InvalidTime));
    }
    settings
        .timing
        .validate()
        .map_err(|_| Rejection::new(Reason::InvalidTiming))?;
    let horizon_ms = commit_horizon_ms(Some(settings.lookahead_ms))
        .map_err(|_| Rejection::new(Reason::Horizon))?;
    if matches!(settings.choice, Choice::Adaptive { .. })
        && shift_lead(settings.timing) > i64::from(horizon_ms) * 1000
    {
        return Err(Rejection::new(Reason::TimingBeyondHorizon));
    }
    validate_source(&source, layout, cancelled)?;
    let level = settings.choice.level();
    let initial_owners = source.fixed[level as usize].to_vec();
    let initial_counts = crate::plan::count(source.notes, &initial_owners);
    let (plans, phrases, minimum_parts) = match settings.choice {
        Choice::Fixed(_) => {
            let plan = keyboard(source.notes, &initial_owners, layout, settings, cancelled)
                .map_err(|r| r.at(0, level))?;
            duet(plan.counts.human, plan.counts.piano)?;
            (
                Plans::Fixed(plan),
                std::iter::once(0..source.notes.len()).collect(),
                (initial_counts.human, initial_counts.piano),
            )
        }
        Choice::Adaptive { ceiling } => {
            validate_phrases(&source, cancelled)?;
            // A position must denote the same physical key across the
            // entire take, including separated phrases and future levels.
            for level in Level::ALL {
                validate_human(
                    source.notes,
                    source.fixed[level as usize],
                    layout,
                    cancelled,
                )
                .map_err(|mut error| {
                    error.level = Some(level);
                    error
                })?;
            }
            let mut phrases = Vec::<[KeyboardPlan; 5]>::with_capacity(source.phrases.len());
            let mut minimum = (0, 0);
            let mut last_program_event = None;
            for (index, range) in source.phrases.iter().enumerate() {
                check(cancelled)?;
                let mut variants = Vec::with_capacity(Level::ALL.len());
                for level in Level::ALL {
                    let variant = keyboard(
                        &source.notes[range.clone()],
                        &source.fixed[level as usize][range.clone()],
                        layout,
                        settings,
                        cancelled,
                    )
                    .map_err(|r| r.at(index, level))?;
                    variants.push(variant);
                }
                minimum.0 += variants[..=ceiling as usize]
                    .iter()
                    .map(|p| p.counts.human)
                    .min()
                    .unwrap_or(0);
                minimum.1 += variants[..=ceiling as usize]
                    .iter()
                    .map(|p| p.counts.piano)
                    .min()
                    .unwrap_or(0);
                let variants: [KeyboardPlan; 5] = variants
                    .try_into()
                    .map_err(|_| Rejection::new(Reason::InvalidPhrase))?;
                if let Some(previous) = phrases.last() {
                    boundary(previous, &variants, settings.timing, index, cancelled)?;
                }
                carry_program_timing(
                    &mut last_program_event,
                    &variants,
                    settings.timing,
                    index,
                    cancelled,
                )?;
                phrases.push(variants);
            }
            duet(minimum.0, minimum.1)?;
            (Plans::Adaptive(phrases), source.phrases.to_vec(), minimum)
        }
    };
    // Check after every owned result has been assembled, before publication.
    let notes = source.notes.to_vec();
    check(cancelled)?;
    Ok(GameAssistPlan {
        notes,
        layout: *layout,
        settings,
        horizon_ms,
        initial_owners,
        initial_counts,
        minimum_parts,
        phrases,
        plans,
    })
}

fn duet(human: usize, program: usize) -> Result<(), Rejection> {
    if human == 0 {
        Err(Rejection::new(Reason::MissingHuman))
    } else if program == 0 {
        Err(Rejection::new(Reason::MissingProgram))
    } else {
        Ok(())
    }
}

fn validate_source(
    source: &Source<'_>,
    layout: &Layout,
    cancelled: &mut impl FnMut() -> bool,
) -> Result<(), Rejection> {
    if source
        .fixed
        .iter()
        .any(|owners| owners.len() != source.notes.len())
    {
        return Err(Rejection::new(Reason::InvalidNote));
    }
    let mut seen = [[false; 64]; 2];
    for key in layout.iter().flatten() {
        if !matches!(key.code, 2..=13 | 16..=27 | 30..=41 | 43..=53)
            || std::mem::replace(
                &mut seen[usize::from(key.shift)][usize::from(key.code)],
                true,
            )
        {
            return Err(Rejection::new(Reason::InvalidLayout));
        }
    }
    let mut ids = HashSet::with_capacity(source.notes.len());
    let mut previous = None;
    let mut pitches = 0u128;
    for (index, note) in source.notes.iter().enumerate() {
        if index.is_multiple_of(256) {
            check(cancelled)?;
        }
        if note.start_us >= note.end_us || note.end_us > MAX_US {
            return Err(Rejection::new(Reason::InvalidTime));
        }
        if previous.is_some_and(|start| start > note.start_us) {
            return Err(Rejection::new(Reason::InvalidOrder));
        }
        if previous != Some(note.start_us) {
            pitches = 0;
        }
        if note.pitch > 127 || pitches & (1u128 << note.pitch) != 0 {
            return Err(Rejection::new(Reason::InvalidNote));
        }
        if !ids.insert(note.id) {
            return Err(Rejection::new(Reason::DuplicateId));
        }
        if layout[usize::from(note.pitch)].is_none() {
            return Err(Rejection::new(Reason::InvalidLayout));
        }
        pitches |= 1u128 << note.pitch;
        previous = Some(note.start_us);
    }
    check(cancelled)
}

fn validate_phrases(
    source: &Source<'_>,
    cancelled: &mut impl FnMut() -> bool,
) -> Result<(), Rejection> {
    if source.phrases.is_empty() || source.phrases.len() > MAX_PHRASES {
        return Err(Rejection::new(Reason::InvalidPhrase));
    }
    let mut previous_end = None;
    let mut expected = 0;
    for (index, part) in source.phrases.iter().enumerate() {
        check(cancelled)?;
        if part.start != expected || part.is_empty() || part.end > source.notes.len() {
            return Err(Rejection::new(Reason::InvalidPhrase));
        }
        if index + 1 < source.phrases.len() && part.len() < 8 {
            return Err(Rejection::new(Reason::InvalidPhrase));
        }
        if previous_end.is_some_and(|end: u64| source.notes[part.start].start_us < end + REST_US) {
            return Err(Rejection::new(Reason::InvalidPhrase));
        }
        previous_end = source.notes[part.clone()].iter().map(|n| n.end_us).max();
        expected = part.end;
    }
    if expected != source.notes.len() {
        return Err(Rejection::new(Reason::InvalidPhrase));
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Reservation {
    begin: i64,
    end: i64,
    index: usize,
    side: usize,
    code: usize,
    shift: usize,
}

fn shift_lead(timing: Timing) -> i64 {
    SHIFT_LEAD_US
        .max(i64::from(timing.modifier_lead_ms) * 1000 + i64::from(timing.headroom_ms()) * 1000)
}

fn keyboard(
    notes: &[PartNote],
    owners: &[Owner],
    layout: &Layout,
    settings: Settings,
    cancelled: &mut impl FnMut() -> bool,
) -> Result<KeyboardPlan, Rejection> {
    check(cancelled)?;
    let counts = crate::plan::count(notes, owners);
    if counts.unavailable != 0 {
        return Err(Rejection::new(Reason::Unavailable));
    }
    if counts.peak_piano > 96 {
        return Err(Rejection::new(Reason::Polyphony));
    }
    validate_human(notes, owners, layout, cancelled)?;
    let mut reservations = Vec::with_capacity(notes.len());
    let hold = MINIMUM_HOLD_US
        .max(i64::from(settings.timing.hold_ms + settings.timing.headroom_ms()) * 1000);
    let lead = shift_lead(settings.timing);
    let mut reserve = (i64::MAX, i64::MIN);
    for (index, (note, owner)) in notes.iter().zip(owners).enumerate() {
        if index.is_multiple_of(256) {
            check(cancelled)?;
        }
        let key = layout[usize::from(note.pitch)].ok_or(Rejection::new(Reason::InvalidLayout))?;
        let start = note.start_us as i64;
        let end = note.end_us as i64;
        let human = *owner == Owner::Human;
        if !human && !note.piano_supported {
            return Err(Rejection::new(Reason::Unavailable));
        }
        if !human && end - start < hold {
            return Err(Rejection::new(Reason::ShortHold));
        }
        let (begin, end) = if human {
            (
                start.min(start + settings.offset_us - USER_WINDOW_US) - USER_RELEASE_US,
                end.max(end + settings.offset_us + USER_WINDOW_US) + USER_RELEASE_US,
            )
        } else {
            (
                start
                    - if key.shift {
                        AUTO_GUARD_US.max(lead)
                    } else {
                        AUTO_GUARD_US
                    },
                end + AUTO_GUARD_US,
            )
        };
        reserve.0 = reserve.0.min(begin);
        reserve.1 = reserve.1.max(end);
        reservations.push(Reservation {
            begin,
            end,
            index,
            side: usize::from(human),
            code: usize::from(key.code),
            shift: usize::from(key.shift),
        });
    }
    check(cancelled)?;
    reservations.sort_unstable_by_key(|r| (r.begin, notes[r.index].id));
    let mut key_end = [[i64::MIN; 2]; 64];
    let mut mod_end = [[i64::MIN; 2]; 2];
    for (index, r) in reservations.iter().enumerate() {
        if index.is_multiple_of(256) {
            check(cancelled)?;
        }
        let key_conflict =
            key_end[r.code][0] > r.begin || r.side == 0 && key_end[r.code][1] > r.begin;
        let shift_conflict = if r.side == 0 {
            mod_end[1 - r.shift][0] > r.begin
                || mod_end[1][1] > r.begin
                || r.shift == 1 && mod_end[0][1] > r.begin
        } else {
            mod_end[1][0] > r.begin || r.shift == 1 && mod_end[0][0] > r.begin
        };
        if key_conflict {
            return Err(Rejection::new(Reason::KeyConflict));
        }
        if shift_conflict {
            return Err(Rejection::new(Reason::ShiftConflict));
        }
        key_end[r.code][r.side] = key_end[r.code][r.side].max(r.end);
        mod_end[r.shift][r.side] = mod_end[r.shift][r.side].max(r.end);
    }
    let mut edges = Vec::with_capacity(counts.piano * 2);
    let mut shifted: Option<(i64, i64)> = None;
    for (index, (note, owner)) in notes.iter().zip(owners).enumerate() {
        if index.is_multiple_of(256) {
            check(cancelled)?;
        }
        if *owner != Owner::Piano {
            continue;
        }
        let key = layout[usize::from(note.pitch)].ok_or(Rejection::new(Reason::InvalidLayout))?;
        edges.push(KeyEdge {
            at_us: note.start_us as i64,
            code: key.code,
            down: true,
            note_id: Some(note.id),
        });
        edges.push(KeyEdge {
            at_us: note.end_us as i64,
            code: key.code,
            down: false,
            note_id: Some(note.id),
        });
        if key.shift {
            let begin = note.start_us as i64 - lead;
            let end = note.end_us as i64 + SHIFT_TAIL_US;
            if let Some((old_begin, old_end)) = shifted {
                if begin > old_end {
                    shift_edges(&mut edges, old_begin, old_end);
                    shifted = Some((begin, end));
                } else {
                    shifted = Some((old_begin, old_end.max(end)));
                }
            } else {
                shifted = Some((begin, end));
            }
        }
    }
    if let Some((begin, end)) = shifted {
        shift_edges(&mut edges, begin, end);
    }
    check(cancelled)?;
    edges.sort_unstable_by_key(|e| (e.at_us, e.order(), e.code, e.note_id));
    verify_edges(&edges, settings.timing, cancelled)?;
    check(cancelled)?;
    Ok(KeyboardPlan {
        owners: owners.to_vec(),
        counts,
        edges,
        reserve,
    })
}

fn validate_human(
    notes: &[PartNote],
    owners: &[Owner],
    layout: &Layout,
    cancelled: &mut impl FnMut() -> bool,
) -> Result<(), Rejection> {
    // Ordinals are not scan codes, but their shared-key and Shift identity
    // must agree. Otherwise a local repeat/chord check could certify an
    // impossible human part after remapping it to the selected game layout.
    let mut code_for_position = [None; 128];
    let mut position_for_code = [None; 64];
    let mut key_end = [0; 64];
    let mut mode_end = [0; 2];
    for (index, (note, owner)) in notes.iter().zip(owners).enumerate() {
        if index.is_multiple_of(256) {
            check(cancelled)?;
        }
        if *owner != Owner::Human {
            continue;
        }
        let input = note.input.ok_or(Rejection::new(Reason::HumanLayout))?;
        let key = layout[usize::from(note.pitch)].ok_or(Rejection::new(Reason::InvalidLayout))?;
        let code = usize::from(key.code);
        let position = usize::from(input.key);
        if position >= code_for_position.len()
            || input.shift != key.shift
            || code_for_position[position].is_some_and(|old| old != key.code)
            || position_for_code[code].is_some_and(|old| old != input.key)
        {
            return Err(Rejection::new(Reason::HumanLayout));
        }
        code_for_position[position] = Some(key.code);
        position_for_code[code] = Some(input.key);
        if key_end[code] > note.start_us {
            return Err(Rejection::new(Reason::KeyConflict));
        }
        if mode_end[usize::from(!key.shift)] > note.start_us {
            return Err(Rejection::new(Reason::ShiftConflict));
        }
        key_end[code] = note.end_us;
        mode_end[usize::from(key.shift)] = mode_end[usize::from(key.shift)].max(note.end_us);
    }
    check(cancelled)
}

fn shift_edges(edges: &mut Vec<KeyEdge>, begin: i64, end: i64) {
    edges.push(KeyEdge {
        at_us: begin,
        code: SHIFT,
        down: true,
        note_id: None,
    });
    edges.push(KeyEdge {
        at_us: end,
        code: SHIFT,
        down: false,
        note_id: None,
    });
}

fn verify_edges(
    edges: &[KeyEdge],
    timing: Timing,
    cancelled: &mut impl FnMut() -> bool,
) -> Result<(), Rejection> {
    let mut held = [None::<i64>; 64];
    let mut released = [None::<i64>; 64];
    let mut modifier = None;
    let mut burst: Option<(i64, u16)> = None;
    let headroom = i64::from(timing.headroom_ms()) * 1000;
    for (index, edge) in edges.iter().enumerate() {
        if index.is_multiple_of(256) {
            check(cancelled)?;
        }
        let key = usize::from(edge.code);
        if edge.down == held[key].is_some() {
            return Err(Rejection::new(Reason::KeyConflict));
        }
        if edge.code == SHIFT {
            if held
                .iter()
                .enumerate()
                .any(|(key, at)| key != usize::from(SHIFT) && at.is_some())
            {
                return Err(Rejection::new(Reason::ShiftConflict));
            }
            modifier = Some(edge.at_us);
        } else if edge.down {
            if released[key]
                .is_some_and(|up| edge.at_us - up < i64::from(timing.key_gap_ms) * 1000 + headroom)
            {
                return Err(Rejection::new(Reason::KeyGap));
            }
            if modifier.is_some_and(|at| {
                edge.at_us - at < i64::from(timing.modifier_lead_ms) * 1000 + headroom
            }) {
                return Err(Rejection::new(Reason::ModifierLead));
            }
            let count = match burst {
                Some((at, count)) if at == edge.at_us => count + 1,
                Some((at, _))
                    if timing.mode == Profile::Reliable
                        && edge.at_us - at < i64::from(timing.burst_gap_ms) * 1000 + headroom =>
                {
                    return Err(Rejection::new(Reason::Burst));
                }
                _ => 1,
            };
            if count > timing.max_notes_per_burst {
                return Err(Rejection::new(Reason::Burst));
            }
            burst = Some((edge.at_us, count));
        } else if held[key]
            .is_some_and(|down| edge.at_us - down < i64::from(timing.hold_ms) * 1000 + headroom)
        {
            return Err(Rejection::new(Reason::ShortHold));
        }
        if edge.down {
            held[key] = Some(edge.at_us);
        } else {
            held[key] = None;
            released[key] = Some(edge.at_us);
        }
    }
    if held.iter().any(Option::is_some) {
        return Err(Rejection::new(Reason::KeyConflict));
    }
    check(cancelled)
}

fn boundary(
    previous: &[KeyboardPlan; 5],
    next: &[KeyboardPlan; 5],
    timing: Timing,
    phrase: usize,
    cancelled: &mut impl FnMut() -> bool,
) -> Result<(), Rejection> {
    // All 25 adjacent pairs are checked, even above the selected ceiling.
    // Disjoint reservations reset physical keys/modifiers before the next
    // phrase. Large manual timing settings may need more than a 1.2s rest.
    let gap = boundary_gap(timing);
    for left in previous {
        for (level, right) in next.iter().enumerate() {
            check(cancelled)?;
            let events_cross = left
                .edges
                .last()
                .zip(right.edges.first())
                .is_some_and(|(last, first)| last.at_us + gap > first.at_us);
            if left.reserve.1 > right.reserve.0 || events_cross {
                return Err(Rejection::new(Reason::UnsafeBoundary).at(phrase, Level::ALL[level]));
            }
        }
    }
    Ok(())
}

fn boundary_gap(timing: Timing) -> i64 {
    i64::from(
        timing
            .key_gap_ms
            .max(timing.modifier_lead_ms)
            .max(timing.burst_gap_ms),
    ) * 1000
        + i64::from(timing.headroom_ms()) * 1000
}

fn carry_program_timing(
    last: &mut Option<i64>,
    variants: &[KeyboardPlan; 5],
    timing: Timing,
    phrase: usize,
    cancelled: &mut impl FnMut() -> bool,
) -> Result<(), Rejection> {
    // A human-only phrase sends no program release or timing reset. The
    // latest possible event in any preceding variant remains authoritative
    // across any number of empty variants, not just the adjacent phrase.
    // A scalar maximum suffices: all accepted boundaries are chronological,
    // and every alternative is checked against that conservative bound.
    let gap = boundary_gap(timing);
    for (level, plan) in variants.iter().enumerate() {
        check(cancelled)?;
        if last
            .zip(plan.edges.first())
            .is_some_and(|(last, first)| last + gap > first.at_us)
        {
            return Err(Rejection::new(Reason::UnsafeBoundary).at(phrase, Level::ALL[level]));
        }
    }
    let next = variants
        .iter()
        .filter_map(|plan| plan.edges.last().map(|edge| edge.at_us))
        .max();
    *last = (*last).max(next);
    Ok(())
}

#[cfg(test)]
mod tests;
