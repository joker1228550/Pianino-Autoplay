//! Bounded, immutable preparation input for the independent Game helper.
//! The current project is carried in its existing Pianino envelope, never
//! reopened by path. The exact Human mask is restored, not selected again.
//! Decoding admits the fixed plan or all adaptive variants before any native owner
//! exists. A payload digest is a binding for PREPARED/ARM, not input authority.
use super::{Prepared, Settings};
use crate::{acapella::input::game_supervisor::Mapping, keys};
use pianino_assist::{
    Level,
    fixed::{Assignment, Skill},
    majestic::{Key, Layout},
};
use pianino_midi::{MAX_NOTES, Project, Song, project_file};
use pianino_preview::practice::Session;
use std::{
    io::Read,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const MAGIC: &[u8; 4] = b"G9P1";
const ADAPTIVE_MAGIC: &[u8; 4] = b"G9P2";
const PREFIX: usize = 8;
const HEADER: usize = 300;
const DIGEST: usize = 32;
const BAD: &str = "Повреждена подготовка игрового Assist";
const CANCELLED: &str = "Подготовка игрового Assist отменена";

/// The project and notes use the same limits as ordinary Pianino import.
/// One bit per original melodic row binds the complete ownership mask.
pub const MAX_BYTES: usize = PREFIX
    + HEADER
    + project_file::MAX_PROJECT_BYTES
    + Skill::MAX_TRANSFER_BYTES
    + MAX_NOTES.div_ceil(8)
    + DIGEST;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Binds project, mapping, skill, complete mask, timing and document.
    pub digest: [u8; 32],
    /// Original source identity for review context; edits are additionally
    /// bound by the complete project/payload digest.
    pub source_digest: [u8; 32],
    /// Stable across repeated attempts of the same source and conditions.
    pub project_digest: [u8; 32],
    pub input_digest: [u8; 32],
    /// Exact note/owner/timing plan; independent of attempt generation.
    pub review_plan_digest: [u8; 32],
    pub document: u64,
    pub level: Level,
    pub speed: u8,
    pub original_notes: usize,
    pub human_notes: usize,
    pub accompaniment_notes: usize,
    pub expected_attacks: usize,
    pub program_edges: usize,
    /// Exact scaled original end marker, including the full rest tail.
    pub source_duration_frames: u64,
    pub adaptive: bool,
    pub phrase_count: usize,
    pub maximum_expected_attacks: usize,
    pub maximum_program_edges: usize,
}

#[derive(Clone)]
pub struct ReviewContract(Arc<ReviewContractData>);

struct ReviewContractData {
    summary: Summary,
    initial: pianino_preview::practice::ReviewPlan,
    variants: Option<Vec<[Vec<bool>; 5]>>,
    program_edges: Option<Vec<[usize; 5]>>,
}

impl ReviewContract {
    pub fn summary(&self) -> Summary {
        self.0.summary
    }

    /// A final archive may choose only an admitted variant for each original
    /// phrase. Identities, windows, timings, ceiling and folded-note geometry
    /// stay exact. A score or a matching total alone never authenticates it.
    pub fn validate_review_plan(
        &self,
        plan: &pianino_preview::practice::ReviewPlan,
    ) -> Result<(), &'static str> {
        plan.validate()?;
        let initial = &self.0.initial;
        if self.0.variants.is_none() {
            return if plan == initial { Ok(()) } else { Err(BAD) };
        }
        if plan.source_duration != initial.source_duration
            || plan.range != initial.range
            || plan.speed != initial.speed
            || plan.ceiling != initial.ceiling
            || plan.level > initial.ceiling
            || plan.mode != initial.mode
            || plan.virtual_keys != initial.virtual_keys
            || plan.hints != initial.hints
            || plan.offset_ms.to_bits() != initial.offset_ms.to_bits()
            || plan.timing_identity != initial.timing_identity
            || plan.mapping != initial.mapping
            || plan.windows != initial.windows
            || plan.targets.len() != initial.targets.len()
            || plan.phrases.len() != initial.phrases.len()
        {
            return Err(BAD);
        }
        for (target, original) in plan.targets.iter().zip(&initial.targets) {
            if target.id != original.id
                || target.pitch != original.pitch
                || target.start != original.start
                || target.end != original.end
            {
                return Err(BAD);
            }
        }
        let variants = self.0.variants.as_ref().ok_or(BAD)?;
        for (index, (phrase, original)) in plan.phrases.iter().zip(&initial.phrases).enumerate() {
            if phrase.start != original.start
                || phrase.end != original.end
                || phrase.level > plan.ceiling
            {
                return Err(BAD);
            }
            if (index == 0
                || pianino_preview::scaled_frame(
                    initial.targets[phrase.start as usize].start,
                    initial.speed,
                ) <= u64::from(pianino_preview::RATE) * 17 / 4)
                && phrase.level != original.level
            {
                return Err(BAD);
            }
            let expected = &variants[index][phrase.level as usize];
            let actual = &plan.targets[phrase.start as usize..phrase.end as usize];
            if actual.len() != expected.len()
                || actual
                    .iter()
                    .zip(expected)
                    .any(|(note, owner)| note.human != *owner)
            {
                return Err(BAD);
            }
        }
        if !plan.phrases.iter().any(|phrase| phrase.level == plan.level) {
            return Err(BAD);
        }
        Ok(())
    }

    pub fn expected_attacks(
        &self,
        plan: &pianino_preview::practice::ReviewPlan,
    ) -> Result<usize, &'static str> {
        self.validate_review_plan(plan)?;
        Ok(plan.targets.iter().filter(|target| target.human).count())
    }

    pub fn program_edges(
        &self,
        plan: &pianino_preview::practice::ReviewPlan,
    ) -> Result<usize, &'static str> {
        self.validate_review_plan(plan)?;
        Ok(self
            .0
            .program_edges
            .as_ref()
            .map_or(self.0.summary.program_edges, |counts| {
                plan.phrases
                    .iter()
                    .enumerate()
                    .map(|(i, phrase)| counts[i][phrase.level as usize])
                    .sum()
            }))
    }

    /// Independent native readers receive concrete admitted phrase variants,
    /// not inferred masks or counters. This helper exists only in the proof
    /// binary and cannot enable a runtime output route.
    #[cfg(test)]
    pub(crate) fn fixture_allowed_plans(&self) -> Vec<pianino_preview::practice::ReviewPlan> {
        let Some(variants) = &self.0.variants else {
            return vec![self.0.initial.clone()];
        };
        Level::ALL[..=self.0.initial.ceiling as usize]
            .iter()
            .map(|&level| {
                let mut plan = self.0.initial.clone();
                for (index, phrase) in plan.phrases.iter_mut().enumerate() {
                    if index == 0
                        || pianino_preview::scaled_frame(
                            plan.targets[phrase.start as usize].start,
                            plan.speed,
                        ) <= u64::from(pianino_preview::RATE) * 17 / 4
                    {
                        continue;
                    }
                    phrase.level = level;
                    for (target, &human) in plan.targets[phrase.start as usize..phrase.end as usize]
                        .iter_mut()
                        .zip(&variants[index][level as usize])
                    {
                        target.human = human;
                    }
                }
                plan.level = plan.phrases.last().unwrap().level;
                self.validate_review_plan(&plan)
                    .expect("checked variant fixture");
                plan
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn fixture_program_edges(&self) -> Option<Vec<[usize; 5]>> {
        self.0.program_edges.clone()
    }
}

/// Contains an already admitted fresh plan. It has no OS handles, output,
/// profile writes, live capture or permission to start a game performance.
pub struct Payload {
    bytes: Vec<u8>,
    prepared: Prepared,
    summary: Summary,
    review: ReviewContract,
}

fn cancelled(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

fn melodic(project: &Project) -> Song {
    let mut song = project.song().clone();
    // Exactly the current ordinary Assist source projection. Keep tempo,
    // controls, merged event order and the complete original rest tail.
    song.notes.retain(|note| note.channel != 9);
    song
}

fn mapping_bytes(layout: &Layout) -> Result<[u8; 256], String> {
    Mapping::new(layout).map_err(|error| error.to_string())?;
    let mut bytes = [0; 256];
    for (pitch, key) in layout.iter().enumerate() {
        if let Some(key) = key {
            bytes[pitch * 2] = key.code;
            bytes[pitch * 2 + 1] = u8::from(key.shift);
        }
    }
    Ok(bytes)
}

fn decode_mapping(bytes: &[u8]) -> Result<Layout, String> {
    if bytes.len() != 256 {
        return Err(BAD.into());
    }
    let mut layout = [None; 128];
    for (pitch, pair) in bytes.chunks_exact(2).enumerate() {
        if pair == [0, 0] {
            continue;
        }
        if pair[0] == 0 || pair[1] > 1 {
            return Err(BAD.into());
        }
        layout[pitch] = Some(Key {
            code: pair[0],
            shift: pair[1] == 1,
        });
    }
    Mapping::new(&layout).map_err(|error| error.to_string())?;
    Ok(layout)
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Beginner => "beginner",
        Level::Easy => "easy",
        Level::Medium => "medium",
        Level::Hard => "hard",
        Level::Expert => "expert",
    }
}

fn restore_session(
    song: &Song,
    level: Level,
    speed: u8,
    skill: Option<&Skill>,
    hints: bool,
    mask: &[u8],
    stop: &AtomicBool,
) -> Result<Session, String> {
    let mut session = match skill {
        Some(skill) => Session::with_virtual_skill(song, level_name(level), speed, skill),
        None => Session::new(song, level_name(level), speed),
    }?;
    let record_keys = keys::Mapping::Virtual.record_keys();
    let mut assignment = Vec::new();
    assignment
        .try_reserve_exact(song.notes.len())
        .map_err(|_| "Недостаточно памяти для исходной партии игрового Assist")?;
    for (index, note) in song.notes.iter().enumerate() {
        if index % 1024 == 0 {
            cancelled(stop)?;
        }
        let (key, modifier, key_position) = record_keys[usize::from(note.pitch)]
            .ok_or("Нет клавиши для исходной ноты игрового Assist")?;
        let human = mask[index / 8] & (1 << (index % 8)) != 0;
        assignment.push(Assignment {
            id: index as i64 + 1,
            pitch: i32::from(note.pitch),
            key,
            modifier,
            key_position,
            start_ms: note.start_us as f64 / 1000.0,
            duration_ms: note.end_us.saturating_sub(note.start_us) as f64 / 1000.0,
            owner: i32::from(!human),
            auto_supported: true,
        });
    }
    // This validates the exact original-order mask, including folded
    // unisons. Neither the local nor the game allocator is invoked here.
    session.restart_virtual(speed, &assignment)?;
    session.set_hints(hints);
    Ok(session)
}

impl Payload {
    /// Snapshot the exact prepared source/take without changing the caller.
    /// Hints are an explicit next-start display preference; musical settings
    /// and the measured Skill come from the supplied immutable Session.
    pub fn capture(
        project: &Project,
        session: &Session,
        layout: &Layout,
        settings: Settings,
        hints: bool,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        cancelled(stop)?;
        let song = melodic(project);
        let adaptive = !session.fixed_song();
        // Every mutable branch is frozen and checked before serializing.
        if adaptive {
            session.prepare_game_adaptive_virtual(&song, layout, settings.timing, stop)?;
        } else {
            session.prepare_game_fixed_virtual(&song, layout, settings.timing, stop)?;
        }
        let mapping = mapping_bytes(layout)?;
        let project = project_file::encode_layers(project, [None, None], 0, "game-assist-source")?;
        let skill = session
            .virtual_skill()
            .map(Skill::encode_transfer)
            .unwrap_or_default();
        let count = session.assigned().len();
        let mask_len = count.div_ceil(8);
        let body_len = HEADER + project.len() + skill.len() + mask_len + DIGEST;
        if !(2..=MAX_NOTES).contains(&count) || PREFIX + body_len > MAX_BYTES {
            return Err(BAD.into());
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(PREFIX + body_len)
            .map_err(|_| "Недостаточно памяти для подготовки игрового Assist")?;
        bytes.extend(if adaptive { ADAPTIVE_MAGIC } else { MAGIC });
        bytes.extend((body_len as u32).to_le_bytes());
        bytes.extend(settings.document.to_le_bytes());
        bytes.extend(settings.timing.0.to_bits().to_le_bytes());
        bytes.extend(settings.timing.1.to_le_bytes());
        bytes.extend(settings.source_lead_ms.to_le_bytes());
        bytes.extend(settings.max_late_ms.to_le_bytes());
        bytes.extend([
            session.ceiling() as u8,
            session.speed(),
            u8::from(hints),
            u8::from(adaptive),
        ]);
        for size in [project.len(), skill.len(), count] {
            bytes.extend((size as u32).to_le_bytes());
        }
        bytes.extend(mapping);
        bytes.extend(project);
        bytes.extend(skill);
        let start = bytes.len();
        bytes.resize(start + mask_len, 0);
        for (index, &human) in session.assigned().iter().enumerate() {
            if human {
                bytes[start + index / 8] |= 1 << (index % 8);
            }
        }
        bytes.extend(project_file::sha256(&bytes));
        Self::decode_owned(bytes, stop)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The admitted physical mapping, including every unmapped pitch.
    /// The helper transport binds this same value before explicit ARM.
    pub fn mapping(&self) -> Layout {
        self.prepared.layout
    }

    /// Transfer only the immutable admitted input. Consuming the local
    /// preparation cannot create capture or an output lease in the parent.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn summary(&self) -> Summary {
        self.summary
    }

    pub fn review_contract(&self) -> ReviewContract {
        self.review.clone()
    }

    pub fn validate_review_plan(
        &self,
        plan: &pianino_preview::practice::ReviewPlan,
    ) -> Result<(), &'static str> {
        self.review.validate_review_plan(plan)
    }

    pub fn settings(&self) -> Settings {
        self.prepared.settings
    }

    /// The exact already admitted fixed assignment used by the helper.
    /// Read-only guidance must not allocate a second, potentially different party.
    pub fn fixed_plan(&self) -> &pianino_preview::practice::PreparedGameFixed {
        &self.prepared.fixed
    }

    /// This moves an already validated fresh Session/plan into the native
    /// coordinator. Native::arm still requires exact retained capabilities
    /// and a separate explicit start authorization.
    pub fn into_prepared(self) -> Prepared {
        self.prepared
    }

    pub fn decode(bytes: &[u8], stop: &AtomicBool) -> Result<Self, String> {
        cancelled(stop)?;
        if bytes.len() > MAX_BYTES {
            return Err(BAD.into());
        }
        let mut owned = Vec::new();
        owned
            .try_reserve_exact(bytes.len())
            .map_err(|_| "Недостаточно памяти для подготовки игрового Assist")?;
        owned.extend_from_slice(bytes);
        Self::decode_owned(owned, stop)
    }

    /// A pipe reader can read exactly one preparation without consuming its
    /// later ARM message. Reject the outer size before allocating the body.
    pub fn read(reader: &mut impl Read, stop: &AtomicBool) -> Result<Self, String> {
        cancelled(stop)?;
        let mut prefix = [0; PREFIX];
        reader.read_exact(&mut prefix).map_err(|_| BAD)?;
        let size = u32::from_le_bytes(prefix[4..].try_into().unwrap()) as usize;
        if (&prefix[..4] != MAGIC && &prefix[..4] != ADAPTIVE_MAGIC)
            || !(HEADER + DIGEST..=MAX_BYTES - PREFIX).contains(&size)
        {
            return Err(BAD.into());
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(PREFIX + size)
            .map_err(|_| "Недостаточно памяти для подготовки игрового Assist")?;
        bytes.extend(prefix);
        bytes.resize(PREFIX + size, 0);
        reader.read_exact(&mut bytes[PREFIX..]).map_err(|_| BAD)?;
        Self::decode_owned(bytes, stop)
    }

    fn decode_owned(bytes: Vec<u8>, stop: &AtomicBool) -> Result<Self, String> {
        cancelled(stop)?;
        if !(PREFIX + HEADER + DIGEST..=MAX_BYTES).contains(&bytes.len())
            || (&bytes[..4] != MAGIC && &bytes[..4] != ADAPTIVE_MAGIC)
            || u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize != bytes.len() - PREFIX
        {
            return Err(BAD.into());
        }
        let (signed, digest) = bytes.split_last_chunk::<DIGEST>().ok_or(BAD)?;
        let adaptive = &bytes[..4] == ADAPTIVE_MAGIC;
        if project_file::sha256(signed) != *digest {
            return Err("Подготовка игрового Assist изменилась при передаче".into());
        }
        let h = &signed[PREFIX..PREFIX + HEADER];
        let word = |at| u32::from_le_bytes(h[at..at + 4].try_into().unwrap()) as usize;
        let long = |at| u64::from_le_bytes(h[at..at + 8].try_into().unwrap());
        let short = |at| u16::from_le_bytes(h[at..at + 2].try_into().unwrap());
        let settings = Settings {
            document: long(0),
            timing: (f64::from_bits(long(8)), long(16)),
            source_lead_ms: short(24),
            max_late_ms: short(26),
        };
        if settings.document == 0
            || !(-250.0..=250.0).contains(&settings.timing.0)
            || !matches!(h[29], 50 | 70 | 85 | 100)
            || h[30] > 1
            || h[31] != u8::from(adaptive)
        {
            return Err(BAD.into());
        }
        let level = *Level::ALL.get(usize::from(h[28])).ok_or(BAD)?;
        let (speed, hints) = (h[29], h[30] == 1);
        let (project_len, skill_len, count) = (word(32), word(36), word(40));
        if project_len > project_file::MAX_PROJECT_BYTES
            || skill_len > Skill::MAX_TRANSFER_BYTES
            || !(2..=MAX_NOTES).contains(&count)
            || PREFIX + HEADER + project_len + skill_len + count.div_ceil(8) != signed.len()
        {
            return Err(BAD.into());
        }
        let layout = decode_mapping(&h[44..])?;
        let data = &signed[PREFIX + HEADER..];
        let (project_bytes, remaining) = data.split_at(project_len);
        // Only one concrete project is admitted. A pending operation,
        // loose text draft or a different active stream needs an explicit
        // product preparation before it can become this source snapshot.
        let project = project_file::decode(project_bytes)?.project;
        cancelled(stop)?;
        let song = Arc::new(melodic(&project));
        if song.notes.len() != count {
            return Err("Число исходных нот игрового Assist изменилось".into());
        }
        let (skill_bytes, mask) = remaining.split_at(skill_len);
        let skill = if skill_bytes.is_empty() {
            None
        } else {
            Some(Skill::decode_transfer(skill_bytes)?)
        };
        let used = count % 8;
        if used != 0 && mask[mask.len() - 1] >> used != 0 {
            return Err(BAD.into());
        }
        let session = if adaptive {
            let mut session =
                Session::new_virtual_adaptive(&song, level_name(level), speed, skill.as_ref())?;
            session.set_hints(hints);
            if session
                .assigned()
                .iter()
                .enumerate()
                .any(|(i, human)| *human != (mask[i / 8] & (1 << (i % 8)) != 0))
            {
                return Err(BAD.into());
            }
            session
        } else {
            restore_session(&song, level, speed, skill.as_ref(), hints, mask, stop)?
        };
        let human_notes = session.assigned().iter().filter(|&&human| human).count();
        let expected_attacks = session.total();
        let mut review_plan = session.review_plan(&song, settings.timing)?;
        review_plan.mode = if adaptive {
            pianino_preview::practice::ReviewMode::GameAdaptive
        } else {
            pianino_preview::practice::ReviewMode::GameFixed
        };
        let review_plan_digest = crate::review_archive::plan_identity(&review_plan)?;
        let project_digest = project_file::sha256(&project_file::encode_layers(
            &project,
            [None, None],
            0,
            "review",
        )?);
        let mut input = b"Pianino.GameAttemptInput.v1\0".to_vec();
        input.extend(&h[44..]);
        input.extend(settings.timing.0.to_bits().to_le_bytes());
        input.extend(settings.timing.1.to_le_bytes());
        input.extend(settings.source_lead_ms.to_le_bytes());
        input.extend(settings.max_late_ms.to_le_bytes());
        input.extend((skill_bytes.len() as u32).to_le_bytes());
        input.extend(skill_bytes);
        let input_digest = project_file::sha256(&input);
        let prepared = Prepared::new(session, song, &layout, settings, stop)
            .map_err(|rejected| rejected.error)?;
        let variants = prepared.fixed.adaptive_plan().map(|plan| {
            (0..plan.phrase_count())
                .map(|i| {
                    std::array::from_fn(|level| {
                        plan.phrase(i, Level::ALL[level])
                            .unwrap()
                            .owners()
                            .iter()
                            .map(|owner| *owner == pianino_assist::Owner::Human)
                            .collect()
                    })
                })
                .collect::<Vec<[Vec<bool>; 5]>>()
        });
        let program_edges = prepared.fixed.adaptive_plan().map(|plan| {
            (0..plan.phrase_count())
                .map(|i| {
                    std::array::from_fn(|level| {
                        plan.phrase(i, Level::ALL[level]).unwrap().edges().len()
                    })
                })
                .collect::<Vec<[usize; 5]>>()
        });
        let maximum_expected_attacks = variants.as_ref().map_or(expected_attacks, |variants| {
            variants
                .iter()
                .map(|parts| {
                    parts[..=level as usize]
                        .iter()
                        .map(|part| part.iter().filter(|human| **human).count())
                        .max()
                        .unwrap()
                })
                .sum()
        });
        let summary = Summary {
            digest: *digest,
            source_digest: project_file::sha256(project.bytes()),
            project_digest,
            input_digest,
            review_plan_digest,
            document: settings.document,
            level,
            speed,
            original_notes: count,
            human_notes,
            accompaniment_notes: count - human_notes,
            expected_attacks,
            program_edges: prepared.program_edges(),
            source_duration_frames: prepared.fixed.source_duration_frames(),
            adaptive,
            phrase_count: review_plan.phrases.len(),
            maximum_expected_attacks,
            maximum_program_edges: prepared.maximum_program_edges(),
        };
        let review = ReviewContract(Arc::new(ReviewContractData {
            summary,
            initial: review_plan,
            variants,
            program_edges,
        }));
        Ok(Self {
            bytes,
            prepared,
            summary,
            review,
        })
    }
}

#[cfg(test)]
mod tests;
