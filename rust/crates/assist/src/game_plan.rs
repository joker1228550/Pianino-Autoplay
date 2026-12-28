//! Conservative keyboard preflight for a prepared Assist assignment.
//! Unlike the software piano, human and program notes share physical keys
//! and Shift. A successful plan is immutable data, never input authorization.
use crate::majestic::{Key, Layout};
use crate::{Level, LocalPlan, Owner, PartNote, commit_horizon_ms, fixed::Skill};
use std::{
    collections::HashSet,
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

pub const MAX_FIXED_NOTES: usize = 250_000;
pub const MAX_ADAPTIVE_NOTES: usize = 100_000;
const MAX_US: u64 = 4 * 3600 * 1_000_000;
const SHIFT: u8 = 0x2a;
const VIRTUAL_SCANS: [u8; 36] = [
    2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 30, 31, 32, 33, 34, 35,
    36, 37, 38, 44, 45, 46, 47, 48, 49, 50,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GameReport {
    pub human: usize,
    pub program: usize,
    pub unsupported: usize,
    pub short_holds: usize,
    pub key_conflicts: usize,
    pub shift_conflicts: usize,
    pub too_large: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameIssue {
    InvalidOffset,
    InvalidLookahead,
    TooManyNotes,
    InvalidAssignment,
    KeyboardConflict,
    MissingPart,
    UnsafeBoundary,
    ChangedPlan,
    InconsistentMapping,
    SkillMapping,
    Local(crate::Error),
    Cancelled,
}

/// A failed preflight never exposes a partially prepared output schedule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GamePlanError {
    pub issue: GameIssue,
    pub report: GameReport,
    pub phrase: Option<usize>,
    pub level: Option<Level>,
    pub checked_variants: usize,
}

impl GamePlanError {
    fn new(issue: GameIssue) -> Self {
        Self {
            issue,
            report: GameReport::default(),
            phrase: None,
            level: None,
            checked_variants: 0,
        }
    }

    pub fn message(&self) -> &'static str {
        match self.issue {
            GameIssue::InvalidOffset => "Проверьте временную поправку профиля: от −250 до 250 мс.",
            GameIssue::InvalidLookahead => {
                "Горизонт игровой подсказки превышает поддерживаемый предел."
            }
            GameIssue::TooManyNotes => {
                "Партия превышает лимит выбранного игрового плана. Выберите меньший фрагмент или проверяемый фиксированный вариант."
            }
            GameIssue::InvalidAssignment => {
                "В партии есть недоступная физическая клавиша или некорректная нота."
            }
            GameIssue::KeyboardConflict => {
                "Сопровождение конфликтует с физической клавишей, Shift или допустимой длительностью удержания."
            }
            GameIssue::MissingPart => {
                "Для игрового полуавтомата обе партии должны сохраняться при любом разрешённом варианте."
            }
            GameIssue::UnsafeBoundary => {
                "Между игровыми фразами недостаточно паузы для смены распределения."
            }
            GameIssue::ChangedPlan => {
                "Распределение уже изменилось. Подготовьте новый игровой план до старта."
            }
            GameIssue::InconsistentMapping => {
                "Физическая раскладка не соответствует позициям и Shift подготовленной партии человека."
            }
            GameIssue::SkillMapping => {
                "Измеренный профиль Virtual Piano не соответствует физической раскладке."
            }
            GameIssue::Local(_) => {
                "Не удалось подготовить неизменённую партию по выбранному профилю и темпу."
            }
            GameIssue::Cancelled => "Подготовка игрового полуавтомата отменена.",
        }
    }
}

impl std::fmt::Display for GamePlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}
impl std::error::Error for GamePlanError {}

/// Signed source-clock time retains the eight-millisecond Shift lead even
/// before an attack at zero. A future transport must provide that lead-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameKeyEdge {
    pub at_us: i64,
    /// Physical set-1 scan code, never a calibrated ordinal or a character.
    pub code: u8,
    pub down: bool,
    /// None denotes the program's merged left Shift interval.
    pub note_id: Option<u64>,
}

impl GameKeyEdge {
    fn order(self) -> u8 {
        match (self.note_id.is_some(), self.down) {
            (true, false) => 0,
            (false, false) => 1,
            (false, true) => 2,
            (true, true) => 3,
        }
    }
}

/// The exact already-scaled note map and physical layout admitted by this
/// preflight. LocalPlan fingering positions are not output scan codes.
#[derive(Debug)]
pub struct GameSource {
    notes: Vec<PartNote>,
    mapping: Layout,
    offset_ms: f64,
    measured: Option<Vec<u8>>,
    speed: Option<u16>,
}

impl GameSource {
    fn new(local: &LocalPlan, mapping: &Layout, offset_ms: f64) -> Self {
        Self {
            notes: local.notes().to_vec(),
            mapping: *mapping,
            offset_ms,
            measured: None,
            speed: None,
        }
    }
    pub fn notes(&self) -> &[PartNote] {
        &self.notes
    }
    pub fn mapping(&self) -> &Layout {
        &self.mapping
    }
    pub fn offset_ms(&self) -> f64 {
        self.offset_ms
    }
    pub fn skill_identity(&self) -> Option<&[u8]> {
        self.measured.as_deref()
    }
    /// The generic LocalPlan adapter receives already-scaled times and cannot
    /// infer their original tempo. Measured and exact-assignment constructors
    /// bind the explicitly supplied tempo without scaling the notes again.
    pub fn speed_percent(&self) -> Option<u16> {
        self.speed
    }
}

/// Provenance of an already-scaled Virtual Piano assignment. The offset
/// applies only to human scoring/reservations; it never retimes program notes.
#[derive(Clone, Copy, Debug)]
pub struct GameVirtualTiming {
    pub speed_percent: u16,
    pub offset_ms: f64,
}

#[derive(Debug)]
pub struct GamePhrasePlan {
    range: Range<usize>,
    owners: Vec<Owner>,
    report: GameReport,
    edges: Vec<GameKeyEdge>,
}

impl GamePhrasePlan {
    pub fn range(&self) -> Range<usize> {
        self.range.clone()
    }
    pub fn owners(&self) -> &[Owner] {
        &self.owners
    }
    pub fn report(&self) -> GameReport {
        self.report
    }
    pub fn edges(&self) -> &[GameKeyEdge] {
        &self.edges
    }
    pub fn required_lead_us(&self) -> u64 {
        self.edges
            .first()
            .map_or(0, |edge| edge.at_us.min(0).unsigned_abs())
    }
}

#[derive(Debug)]
pub struct GameFixedPlan {
    source: GameSource,
    level: Level,
    part: GamePhrasePlan,
}

#[derive(Debug)]
pub struct GameAdaptivePlan {
    source: GameSource,
    selected: Level,
    commit_ahead_ms: u32,
    variants: Vec<[GamePhrasePlan; 5]>,
    minimum_human: usize,
    minimum_program: usize,
}

fn check(stop: &AtomicBool) -> Result<(), GamePlanError> {
    if stop.load(Ordering::Relaxed) {
        Err(GamePlanError::new(GameIssue::Cancelled))
    } else {
        Ok(())
    }
}

fn admission(
    notes: usize,
    limit: usize,
    offset_ms: f64,
    stop: &AtomicBool,
) -> Result<(), GamePlanError> {
    check(stop)?;
    if !(-250.0..=250.0).contains(&offset_ms) {
        return Err(GamePlanError::new(GameIssue::InvalidOffset));
    }
    if notes > limit {
        let mut error = GamePlanError::new(GameIssue::TooManyNotes);
        error.report.too_large = true;
        return Err(error);
    }
    Ok(())
}

fn valid_code(code: u8) -> bool {
    matches!(code, 2..=11 | 16..=25 | 30..=38 | 44..=50)
}

// Historical ties use the US virtual-key value. Keep that exact ordering
// while the returned edge uses the physical scan expected by the Rust input.
fn legacy_key(code: u8) -> u8 {
    match code {
        2..=11 => b"1234567890"[usize::from(code - 2)],
        16..=25 => b"QWERTYUIOP"[usize::from(code - 16)],
        30..=38 => b"ASDFGHJKL"[usize::from(code - 30)],
        44..=50 => b"ZXCVBNM"[usize::from(code - 44)],
        SHIFT => 0xa0,
        _ => unreachable!("validated piano scan"),
    }
}

fn mapping_aliases(
    notes: &[PartNote],
    mapping: &Layout,
    stop: &AtomicBool,
) -> Result<(), GamePlanError> {
    let mut pitches = [[None; 2]; 128];
    for (index, note) in notes.iter().enumerate() {
        if index % 1024 == 0 {
            check(stop)?;
        }
        if let Some(key) = mapping
            .get(usize::from(note.pitch))
            .copied()
            .flatten()
            .filter(|key| valid_code(key.code))
        {
            let pitch = &mut pitches[usize::from(key.code)][usize::from(key.shift)];
            if pitch.is_some_and(|prior| prior != note.pitch) {
                return Err(GamePlanError::new(GameIssue::InconsistentMapping));
            }
            *pitch = Some(note.pitch);
        }
    }
    Ok(())
}

fn skill_mapping(mapping: &Layout) -> Result<(), GamePlanError> {
    for (pitch, actual) in mapping.iter().enumerate() {
        let expected = Skill::virtual_fingering(pitch as u8).map(|input| Key {
            code: VIRTUAL_SCANS[usize::from(input.key)],
            shift: input.shift,
        });
        if *actual != expected {
            return Err(GamePlanError::new(GameIssue::SkillMapping));
        }
    }
    Ok(())
}

// A local fingering can use calibrated ordinals rather than scan codes, but
// changing their physical equality or Shift would invalidate its human-side
// chord/travel checks. Validate the entire variant, including other phrases.
fn human_mapping(
    notes: &[PartNote],
    owners: &[Owner],
    mapping: &Layout,
    stop: &AtomicBool,
) -> Result<(), GamePlanError> {
    let mut ordinal_scan = [None; 128];
    let mut scan_ordinal = [None; 128];
    for (index, (note, owner)) in notes.iter().zip(owners).enumerate() {
        if index % 1024 == 0 {
            check(stop)?;
        }
        if *owner != Owner::Human {
            continue;
        }
        let key = mapping.get(usize::from(note.pitch)).copied().flatten();
        let Some((input, key)) = note
            .input
            .zip(key)
            .filter(|(input, key)| input.key < 128 && valid_code(key.code))
        else {
            return Err(GamePlanError::new(GameIssue::InconsistentMapping));
        };
        let ordinal = usize::from(input.key);
        let scan = usize::from(key.code);
        if key.shift != input.shift
            || ordinal_scan[ordinal].is_some_and(|prior| prior != key.code)
            || scan_ordinal[scan].is_some_and(|prior| prior != input.key)
        {
            return Err(GamePlanError::new(GameIssue::InconsistentMapping));
        }
        ordinal_scan[ordinal] = Some(key.code);
        scan_ordinal[scan] = Some(input.key);
    }
    Ok(())
}

struct Reservation<'a> {
    note: &'a PartNote,
    key: Key,
    side: usize,
    begin: f64,
    end: f64,
}

fn prepare_part(
    notes: &[PartNote],
    owners: &[Owner],
    mapping: &Layout,
    offset_ms: f64,
    range: Range<usize>,
    both: bool,
    stop: &AtomicBool,
) -> Result<GamePhrasePlan, GamePlanError> {
    admission(notes.len(), MAX_FIXED_NOTES, offset_ms, stop)?;
    if notes.len() != owners.len() || range.len() != notes.len() {
        return Err(GamePlanError::new(GameIssue::InvalidAssignment));
    }
    let mut report = GameReport::default();
    let mut ids = HashSet::with_capacity(notes.len());
    let mut reservations = Vec::with_capacity(notes.len());
    // A physical (scan, Shift) pair must not stand for two different pitches.
    let mut pitches = [[None; 2]; 128];
    for (index, (note, owner)) in notes.iter().zip(owners).enumerate() {
        if index % 1024 == 0 {
            check(stop)?;
        }
        if !ids.insert(note.id) || *owner == Owner::Unavailable {
            report.unsupported += 1;
            continue;
        }
        let human = *owner == Owner::Human;
        if human {
            report.human += 1;
        } else {
            report.program += 1;
        }
        let Some(key) = mapping
            .get(usize::from(note.pitch))
            .copied()
            .flatten()
            .filter(|key| valid_code(key.code))
        else {
            report.unsupported += 1;
            continue;
        };
        if note.start_us >= note.end_us || note.end_us > MAX_US {
            report.unsupported += 1;
            continue;
        }
        let pitch = &mut pitches[usize::from(key.code)][usize::from(key.shift)];
        if pitch.is_some_and(|prior| prior != note.pitch) {
            report.unsupported += 1;
            continue;
        }
        *pitch = Some(note.pitch);
        let start = note.start_us as f64 / 1000.0;
        let duration = (note.end_us - note.start_us) as f64 / 1000.0;
        // Match PerformanceNote3187.End for the conservative reservation.
        // The immutable source note and actual program edges are not retimed.
        let end = start + duration.max(1.0);
        if end > MAX_US as f64 / 1000.0 {
            report.unsupported += 1;
            continue;
        }
        if !human && duration < 15.0 {
            report.short_holds += 1;
        }
        let (begin, end) = if human {
            (
                (start + offset_ms - 130.0).min(start) - 20.0,
                (end + offset_ms + 130.0).max(end) + 20.0,
            )
        } else {
            (start - 12.0, end + 12.0)
        };
        reservations.push(Reservation {
            note,
            key,
            side: usize::from(human),
            begin,
            end,
        });
    }
    reservations
        .sort_unstable_by(|a, b| a.begin.total_cmp(&b.begin).then(a.note.id.cmp(&b.note.id)));
    let mut key_end = [[f64::NEG_INFINITY; 2]; 128];
    let mut shift_end = [[f64::NEG_INFINITY; 2]; 2];
    for (index, r) in reservations.iter().enumerate() {
        if index % 1024 == 0 {
            check(stop)?;
        }
        let side = r.side;
        let modifier = usize::from(r.key.shift);
        let key = usize::from(r.key.code);
        let conflict = if side == 0 {
            key_end[key][0] > r.begin || key_end[key][1] > r.begin
        } else {
            key_end[key][0] > r.begin
        };
        let shift = if side == 0 {
            shift_end[1 - modifier][0] > r.begin
                || shift_end[1][1] > r.begin
                || modifier == 1 && shift_end[0][1] > r.begin
        } else {
            shift_end[1][0] > r.begin || modifier == 1 && shift_end[0][0] > r.begin
        };
        report.key_conflicts += usize::from(conflict);
        report.shift_conflicts += usize::from(shift);
        key_end[key][side] = key_end[key][side].max(r.end);
        shift_end[modifier][side] = shift_end[modifier][side].max(r.end);
    }
    let issue = if report.unsupported != 0 {
        Some(GameIssue::InvalidAssignment)
    } else if report.short_holds + report.key_conflicts + report.shift_conflicts != 0 {
        Some(GameIssue::KeyboardConflict)
    } else if report.human + report.program == 0
        || both && (report.human == 0 || report.program == 0)
    {
        Some(GameIssue::MissingPart)
    } else {
        None
    };
    if let Some(issue) = issue {
        let mut error = GamePlanError::new(issue);
        error.report = report;
        return Err(error);
    }
    reservations.retain(|r| r.side == 0);
    reservations.sort_unstable_by_key(|r| (r.note.start_us, r.note.id));
    let mut edges = Vec::with_capacity(reservations.len() * 2);
    let mut shifted: Option<(i64, i64)> = None;
    let flush = |range: (i64, i64), edges: &mut Vec<GameKeyEdge>| {
        edges.push(GameKeyEdge {
            at_us: range.0,
            code: SHIFT,
            down: true,
            note_id: None,
        });
        edges.push(GameKeyEdge {
            at_us: range.1,
            code: SHIFT,
            down: false,
            note_id: None,
        });
    };
    for (index, r) in reservations.iter().enumerate() {
        if index % 1024 == 0 {
            check(stop)?;
        }
        let start = r.note.start_us as i64;
        let end = r.note.end_us as i64;
        edges.push(GameKeyEdge {
            at_us: start,
            code: r.key.code,
            down: true,
            note_id: Some(r.note.id),
        });
        edges.push(GameKeyEdge {
            at_us: end,
            code: r.key.code,
            down: false,
            note_id: Some(r.note.id),
        });
        if r.key.shift {
            let interval = (start - 8000, end + 8000);
            if let Some(previous) = shifted {
                if interval.0 > previous.1 {
                    flush(previous, &mut edges);
                    shifted = Some(interval);
                } else {
                    shifted = Some((previous.0, previous.1.max(interval.1)));
                }
            } else {
                shifted = Some(interval);
            }
        }
    }
    if let Some(shifted) = shifted {
        flush(shifted, &mut edges);
    }
    edges.sort_unstable_by_key(|edge| {
        (
            edge.at_us,
            edge.order(),
            legacy_key(edge.code),
            edge.note_id,
        )
    });
    check(stop)?;
    Ok(GamePhrasePlan {
        range,
        owners: owners.to_vec(),
        report,
        edges,
    })
}

impl GameFixedPlan {
    /// Admit the exact selected whole-song Virtual assignment. This validates
    /// the supplied mask; it does not call a difficulty planner or replace
    /// any owner. Notes are already on the chosen playback clock.
    ///
    /// The capacity validator is an additional conservative admission. It
    /// does not claim algorithmic equivalence with legacy fixed selection.
    /// None uses baseline capacity without inventing a measured identity.
    pub fn from_virtual_assignment(
        notes: &[PartNote],
        owners: &[Owner],
        level: Level,
        mapping: &Layout,
        skill: Option<&Skill>,
        timing: GameVirtualTiming,
        stop: &AtomicBool,
    ) -> Result<Self, GamePlanError> {
        admission(notes.len(), MAX_FIXED_NOTES, timing.offset_ms, stop)?;
        if notes.len() != owners.len()
            || !matches!(timing.speed_percent, 50 | 70 | 85 | 100)
            || notes
                .windows(2)
                .any(|pair| pair[0].start_us > pair[1].start_us)
        {
            return Err(GamePlanError::new(GameIssue::InvalidAssignment));
        }
        skill_mapping(mapping)?;
        if skill.is_some_and(|s| s.offset_ms().to_bits() != timing.offset_ms.to_bits()) {
            return Err(GamePlanError::new(GameIssue::InvalidOffset));
        }
        mapping_aliases(notes, mapping, stop)?;
        human_mapping(notes, owners, mapping, stop)?;
        let mut human = Vec::new();
        for (index, (note, owner)) in notes.iter().zip(owners).enumerate() {
            if index % 1024 == 0 {
                check(stop)?;
            }
            if *owner == Owner::Human {
                if note.input != Skill::virtual_fingering(note.pitch) {
                    return Err(GamePlanError::new(GameIssue::InconsistentMapping));
                }
                human.push(*note);
            }
        }
        let baseline = Skill::default();
        // The exact Session frame clock has already applied the tempo once.
        LocalPlan::verify_virtual_skill_part(&human, skill.unwrap_or(&baseline), 100)
            .map_err(|error| GamePlanError::new(GameIssue::Local(error)))?;
        let part = prepare_part(
            notes,
            owners,
            mapping,
            timing.offset_ms,
            0..notes.len(),
            true,
            stop,
        )?;
        check(stop)?;
        Ok(Self {
            source: GameSource {
                notes: notes.to_vec(),
                mapping: *mapping,
                offset_ms: timing.offset_ms,
                measured: skill.map(Skill::identity_bytes),
                speed: Some(timing.speed_percent),
            },
            level,
            part,
        })
    }

    pub fn from_local(
        local: &LocalPlan,
        level: Level,
        mapping: &Layout,
        offset_ms: f64,
    ) -> Result<Self, GamePlanError> {
        Self::from_local_cancellable(local, level, mapping, offset_ms, &AtomicBool::new(false))
    }
    pub fn from_local_cancellable(
        local: &LocalPlan,
        level: Level,
        mapping: &Layout,
        offset_ms: f64,
        stop: &AtomicBool,
    ) -> Result<Self, GamePlanError> {
        admission(local.notes().len(), MAX_FIXED_NOTES, offset_ms, stop)?;
        mapping_aliases(local.notes(), mapping, stop)?;
        human_mapping(local.notes(), local.fixed(level), mapping, stop)?;
        let part = prepare_part(
            local.notes(),
            local.fixed(level),
            mapping,
            offset_ms,
            0..local.notes().len(),
            true,
            stop,
        )?;
        Ok(Self {
            source: GameSource::new(local, mapping, offset_ms),
            level,
            part,
        })
    }
    pub fn with_virtual_skill(
        notes: &[PartNote],
        skill: &Skill,
        speed: u16,
        level: Level,
        mapping: &Layout,
    ) -> Result<Self, GamePlanError> {
        Self::with_virtual_skill_cancellable(
            notes,
            skill,
            speed,
            level,
            mapping,
            &AtomicBool::new(false),
        )
    }
    pub fn with_virtual_skill_cancellable(
        notes: &[PartNote],
        skill: &Skill,
        speed: u16,
        level: Level,
        mapping: &Layout,
        stop: &AtomicBool,
    ) -> Result<Self, GamePlanError> {
        admission(notes.len(), MAX_FIXED_NOTES, skill.offset_ms(), stop)?;
        skill_mapping(mapping)?;
        let local = LocalPlan::prepare_with_virtual_skill(notes, skill, speed, Some(level))
            .map_err(|error| GamePlanError::new(GameIssue::Local(error)))?;
        let mut plan =
            Self::from_local_cancellable(&local, level, mapping, skill.offset_ms(), stop)?;
        plan.source.measured = Some(skill.identity_bytes());
        plan.source.speed = Some(speed);
        Ok(plan)
    }
    pub fn source(&self) -> &GameSource {
        &self.source
    }
    pub fn level(&self) -> Level {
        self.level
    }
    pub fn part(&self) -> &GamePhrasePlan {
        &self.part
    }
    pub fn required_lead_us(&self) -> u64 {
        self.part.required_lead_us()
    }
}

impl GameAdaptivePlan {
    /// Admit every variant from the exact local planner without allocating a
    /// second party. `notes` are the same folded attacks on the canonical
    /// playback frame clock; their times have already been scaled once.
    pub fn from_virtual_local(
        local: &LocalPlan,
        notes: &[PartNote],
        mapping: &Layout,
        skill: Option<&Skill>,
        timing: GameVirtualTiming,
        stop: &AtomicBool,
    ) -> Result<Self, GamePlanError> {
        admission(notes.len(), MAX_ADAPTIVE_NOTES, timing.offset_ms, stop)?;
        if local.notes().len() != notes.len()
            || local
                .notes()
                .iter()
                .zip(notes)
                .any(|(old, new)| old.id != new.id || old.pitch != new.pitch)
        {
            return Err(GamePlanError::new(GameIssue::ChangedPlan));
        }
        let selected = *local
            .levels()
            .first()
            .ok_or_else(|| GamePlanError::new(GameIssue::MissingPart))?;
        if local.levels().iter().any(|&level| level != selected)
            || local.owners() != local.fixed(selected)
        {
            return Err(GamePlanError::new(GameIssue::ChangedPlan));
        }
        let mut source = None;
        // Whole-song capacity and cross-phrase physical conflicts are checked
        // for all five variants before exposing any fragment to the sender.
        for level in Level::ALL {
            let checked = GameFixedPlan::from_virtual_assignment(
                notes,
                local.fixed(level),
                level,
                mapping,
                skill,
                timing,
                stop,
            )?;
            if level == selected {
                source = Some(checked.source);
            }
        }
        let mut variants = Vec::new();
        variants
            .try_reserve_exact(local.parts().len())
            .map_err(|_| GamePlanError::new(GameIssue::TooManyNotes))?;
        let mut previous_end = None;
        let mut checked = 0;
        let (mut minimum_human, mut minimum_program) = (0, 0);
        for (phrase, range) in local.parts().iter().enumerate() {
            check(stop)?;
            let part_notes = &notes[range.clone()];
            let start = part_notes
                .first()
                .ok_or_else(|| GamePlanError::new(GameIssue::InvalidAssignment))?
                .start_us;
            let end = part_notes
                .iter()
                .map(|note| note.end_us.max(note.start_us + 1000))
                .max()
                .ok_or_else(|| GamePlanError::new(GameIssue::InvalidAssignment))?;
            if previous_end.is_some_and(|end| start.saturating_sub(end) < 1_200_000) {
                let mut error = GamePlanError::new(GameIssue::UnsafeBoundary);
                error.phrase = Some(phrase);
                error.checked_variants = checked;
                return Err(error);
            }
            previous_end = Some(end);
            let mut parts = Vec::with_capacity(5);
            for level in Level::ALL {
                checked += 1;
                parts.push(
                    prepare_part(
                        part_notes,
                        &local.fixed(level)[range.clone()],
                        mapping,
                        timing.offset_ms,
                        range.clone(),
                        false,
                        stop,
                    )
                    .map_err(|mut error| {
                        error.phrase = Some(phrase);
                        error.level = Some(level);
                        error.checked_variants = checked;
                        error
                    })?,
                );
            }
            minimum_human += parts.iter().map(|part| part.report.human).min().unwrap();
            minimum_program += parts.iter().map(|part| part.report.program).min().unwrap();
            variants.push(parts.try_into().expect("five admitted variants"));
        }
        if minimum_human == 0 || minimum_program == 0 {
            return Err(GamePlanError::new(GameIssue::MissingPart));
        }
        check(stop)?;
        Ok(Self {
            source: source.ok_or_else(|| GamePlanError::new(GameIssue::MissingPart))?,
            selected,
            commit_ahead_ms: commit_horizon_ms(None)
                .map_err(|_| GamePlanError::new(GameIssue::InvalidLookahead))?,
            variants,
            minimum_human,
            minimum_program,
        })
    }

    pub fn from_local(
        local: &LocalPlan,
        mapping: &Layout,
        offset_ms: f64,
        lookahead_ms: u32,
    ) -> Result<Self, GamePlanError> {
        Self::from_local_cancellable(
            local,
            mapping,
            offset_ms,
            lookahead_ms,
            &AtomicBool::new(false),
        )
    }
    pub fn from_local_cancellable(
        local: &LocalPlan,
        mapping: &Layout,
        offset_ms: f64,
        lookahead_ms: u32,
        stop: &AtomicBool,
    ) -> Result<Self, GamePlanError> {
        admission(local.notes().len(), MAX_ADAPTIVE_NOTES, offset_ms, stop)?;
        mapping_aliases(local.notes(), mapping, stop)?;
        let horizon = commit_horizon_ms(Some(lookahead_ms))
            .map_err(|_| GamePlanError::new(GameIssue::InvalidLookahead))?;
        let selected = local
            .levels()
            .first()
            .copied()
            .ok_or_else(|| GamePlanError::new(GameIssue::MissingPart))?;
        if local.levels().iter().any(|&level| level != selected)
            || local.owners() != local.fixed(selected)
        {
            return Err(GamePlanError::new(GameIssue::ChangedPlan));
        }
        for level in Level::ALL {
            human_mapping(local.notes(), local.fixed(level), mapping, stop)?;
        }
        let mut variants = Vec::with_capacity(local.parts().len());
        let mut checked = 0;
        let mut previous_end = None;
        let (mut minimum_human, mut minimum_program) = (0, 0);
        for (phrase, range) in local.parts().iter().enumerate() {
            check(stop)?;
            let notes = &local.notes()[range.clone()];
            let start = notes
                .first()
                .ok_or_else(|| GamePlanError::new(GameIssue::InvalidAssignment))?
                .start_us;
            let end = notes
                .iter()
                .map(|note| note.end_us.max(note.start_us + 1000))
                .max()
                .unwrap();
            if previous_end.is_some_and(|end| start.saturating_sub(end) < 1_200_000) {
                let mut error = GamePlanError::new(GameIssue::UnsafeBoundary);
                error.phrase = Some(phrase);
                error.checked_variants = checked;
                return Err(error);
            }
            previous_end = Some(end);
            let mut parts = Vec::with_capacity(5);
            for level in Level::ALL {
                checked += 1;
                let part = prepare_part(
                    notes,
                    &local.fixed(level)[range.clone()],
                    mapping,
                    offset_ms,
                    range.clone(),
                    false,
                    stop,
                )
                .map_err(|mut error| {
                    error.phrase = Some(phrase);
                    error.level = Some(level);
                    error.checked_variants = checked;
                    error
                })?;
                parts.push(part);
            }
            minimum_human += parts.iter().map(|part| part.report.human).min().unwrap();
            minimum_program += parts.iter().map(|part| part.report.program).min().unwrap();
            variants.push(parts.try_into().expect("all five levels checked"));
        }
        check(stop)?;
        if minimum_human == 0 || minimum_program == 0 {
            let mut error = GamePlanError::new(GameIssue::MissingPart);
            error.report.human = minimum_human;
            error.report.program = minimum_program;
            error.checked_variants = checked;
            return Err(error);
        }
        Ok(Self {
            source: GameSource::new(local, mapping, offset_ms),
            selected,
            commit_ahead_ms: horizon,
            variants,
            minimum_human,
            minimum_program,
        })
    }
    pub fn with_virtual_skill(
        notes: &[PartNote],
        skill: &Skill,
        speed: u16,
        selected: Level,
        mapping: &Layout,
        lookahead_ms: u32,
    ) -> Result<Self, GamePlanError> {
        Self::with_virtual_skill_cancellable(
            notes,
            skill,
            speed,
            selected,
            mapping,
            lookahead_ms,
            &AtomicBool::new(false),
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub fn with_virtual_skill_cancellable(
        notes: &[PartNote],
        skill: &Skill,
        speed: u16,
        selected: Level,
        mapping: &Layout,
        lookahead_ms: u32,
        stop: &AtomicBool,
    ) -> Result<Self, GamePlanError> {
        admission(notes.len(), MAX_ADAPTIVE_NOTES, skill.offset_ms(), stop)?;
        skill_mapping(mapping)?;
        commit_horizon_ms(Some(lookahead_ms))
            .map_err(|_| GamePlanError::new(GameIssue::InvalidLookahead))?;
        let local = LocalPlan::prepare_with_virtual_skill(notes, skill, speed, Some(selected))
            .map_err(|error| GamePlanError::new(GameIssue::Local(error)))?;
        let mut plan =
            Self::from_local_cancellable(&local, mapping, skill.offset_ms(), lookahead_ms, stop)?;
        plan.source.measured = Some(skill.identity_bytes());
        plan.source.speed = Some(speed);
        Ok(plan)
    }
    pub fn source(&self) -> &GameSource {
        &self.source
    }
    pub fn selected(&self) -> Level {
        self.selected
    }
    pub fn commit_ahead_ms(&self) -> u32 {
        self.commit_ahead_ms
    }
    pub fn phrase_count(&self) -> usize {
        self.variants.len()
    }
    pub fn checked_variants(&self) -> usize {
        self.variants.len() * 5
    }
    pub fn minimum_owners(&self) -> (usize, usize) {
        (self.minimum_human, self.minimum_program)
    }
    pub fn required_lead_us(&self) -> u64 {
        self.variants
            .iter()
            .flat_map(|parts| parts.iter())
            .map(GamePhrasePlan::required_lead_us)
            .max()
            .unwrap_or(0)
    }
    pub fn phrase(&self, index: usize, level: Level) -> Option<&GamePhrasePlan> {
        self.variants.get(index).map(|parts| &parts[level as usize])
    }
}

#[cfg(test)]
mod tests;
