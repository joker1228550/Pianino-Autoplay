//! Observations from the private performance pipe cannot construct native
//! capture, FinalReceipt, a live Session or a completed local ranking.
use super::*;
use crate::acapella::{
    continuous_cue::CuePosition,
    game_performance_live::guide::{Cue, Guide},
};
use crate::acapella::{game_performance::Closed, scheduler::TimingStats};
use crate::review_archive::{self, Context as ReviewContext, Detail};
use pianino_assist::{Level, Results, Score};
use pianino_preview::{
    RATE,
    practice::{MAX_REVIEW_PREROLL_FRAMES, ReviewOutcome, Session},
};
use std::{
    io::{Read, Write},
    sync::Arc,
};

const MAGIC: &[u8; 4] = b"G9F4";
const HEADER: usize = 16;
const MAX_BODY: usize = 2048;
const MAX_TEXT: usize = 512;
/// Optional game review is bounded independently of the small control frames.
pub(super) const MAX_GAME_REVIEW: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Binding {
    pub descriptor: Descriptor,
    pub summary: Summary,
}

impl Binding {
    pub fn new(descriptor: Descriptor, summary: Summary) -> Result<Self, Error> {
        let n = summary.original_notes;
        if summary.document == 0
            || [
                summary.digest,
                summary.source_digest,
                summary.project_digest,
                summary.input_digest,
                summary.review_plan_digest,
            ]
            .contains(&[0; 32])
            || !(2..=pianino_midi::MAX_NOTES).contains(&n)
            || summary.human_notes == 0
            || summary.accompaniment_notes == 0
            || summary.human_notes.checked_add(summary.accompaniment_notes) != Some(n)
            || summary.expected_attacks == 0
            || summary.expected_attacks > summary.human_notes
            || !(2..=4 * pianino_midi::MAX_NOTES).contains(&summary.program_edges)
            || summary.phrase_count == 0
            || summary.phrase_count > n
            || summary.maximum_expected_attacks < summary.expected_attacks
            || summary.maximum_expected_attacks > n
            || summary.maximum_program_edges < summary.program_edges
            || summary.maximum_program_edges > 4 * pianino_midi::MAX_NOTES
            || (!summary.adaptive
                && (summary.phrase_count != 1
                    || summary.maximum_expected_attacks != summary.expected_attacks
                    || summary.maximum_program_edges != summary.program_edges))
            || !matches!(summary.speed, 50 | 70 | 85 | 100)
            || summary.source_duration_frames == 0
            || summary.source_duration_frames > u64::from(RATE) * 4 * 3600
        {
            return Err(Error::Frame);
        }
        Ok(Self {
            descriptor,
            summary,
        })
    }

    fn encode(&self, bytes: &mut Vec<u8>) {
        let d = &self.descriptor;
        bytes.extend(d.generation.id().to_le_bytes());
        bytes.extend(d.target.window_id().to_le_bytes());
        bytes.extend(d.target.process_id().to_le_bytes());
        bytes.extend(d.target.thread_id().to_le_bytes());
        bytes.extend(d.mapping.0);
        bytes.extend(self.summary.digest);
        bytes.extend(self.summary.source_digest);
        bytes.extend(self.summary.project_digest);
        bytes.extend(self.summary.input_digest);
        bytes.extend(self.summary.review_plan_digest);
        bytes.extend(self.summary.document.to_le_bytes());
        bytes.extend([
            self.summary.level as u8,
            self.summary.speed,
            u8::from(self.summary.adaptive),
            0,
        ]);
        for count in [
            self.summary.original_notes,
            self.summary.human_notes,
            self.summary.accompaniment_notes,
            self.summary.expected_attacks,
            self.summary.program_edges,
        ] {
            bytes.extend((count as u32).to_le_bytes());
        }
        bytes.extend(self.summary.source_duration_frames.to_le_bytes());
        for count in [
            self.summary.phrase_count,
            self.summary.maximum_expected_attacks,
            self.summary.maximum_program_edges,
        ] {
            bytes.extend((count as u32).to_le_bytes());
        }
    }

    fn decode(r: &mut Reader<'_>) -> Result<Self, Error> {
        let descriptor = Descriptor {
            generation: LaunchGeneration::checked(r.long()?)?,
            target: super::super::protocol::TargetIdentity::new(r.long()?, r.word()?, r.word()?)?,
            mapping: Mapping::decode(&r.take::<256>()?)?,
        };
        let (digest, source_digest) = (r.take()?, r.take()?);
        let (project_digest, input_digest, review_plan_digest) = (r.take()?, r.take()?, r.take()?);
        let document = r.long()?;
        let [level, speed, adaptive, reserved] = r.take()?;
        if adaptive > 1 || reserved != 0 {
            return Err(Error::Frame);
        }
        Self::new(
            descriptor,
            Summary {
                digest,
                source_digest,
                project_digest,
                input_digest,
                review_plan_digest,
                document,
                level: *Level::ALL.get(usize::from(level)).ok_or(Error::Frame)?,
                speed,
                original_notes: r.count()?,
                human_notes: r.count()?,
                accompaniment_notes: r.count()?,
                expected_attacks: r.count()?,
                program_edges: r.count()?,
                source_duration_frames: r.long()?,
                adaptive: adaptive != 0,
                phrase_count: r.count()?,
                maximum_expected_attacks: r.count()?,
                maximum_program_edges: r.count()?,
            },
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    generation: u64,
    document: u64,
    digest: [u8; 32],
}
impl Identity {
    fn new(binding: &Binding) -> Self {
        Self {
            generation: binding.descriptor.generation.id(),
            document: binding.summary.document,
            digest: binding.summary.digest,
        }
    }
    fn encode(self, bytes: &mut Vec<u8>) {
        bytes.extend(self.generation.to_le_bytes());
        bytes.extend(self.document.to_le_bytes());
        bytes.extend(self.digest);
    }
    fn decode(r: &mut Reader<'_>) -> Result<Self, Error> {
        let result = Self {
            generation: r.long()?,
            document: r.long()?,
            digest: r.take()?,
        };
        if result.generation == 0 || result.document == 0 {
            return Err(Error::Identity);
        }
        Ok(result)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Cause {
    Completed = 1,
    Cancelled,
    ParentExited,
    Watchdog,
    InputClosed,
    OutputClosed,
    Protocol,
    Coordinator,
}
impl Cause {
    fn decode(value: u8) -> Result<Self, Error> {
        Ok(match value {
            1 => Self::Completed,
            2 => Self::Cancelled,
            3 => Self::ParentExited,
            4 => Self::Watchdog,
            5 => Self::InputClosed,
            6 => Self::OutputClosed,
            7 => Self::Protocol,
            8 => Self::Coordinator,
            _ => return Err(Error::Frame),
        })
    }
}

/// Resolved musical score only. It does not carry raw physical input or
/// claim that the game rendered/accepted an output event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    identity: Identity,
    sequence: u64,
    musical_frame: Option<i64>,
    score: Score,
    expected_attacks: usize,
    admitted_horizon: u64,
    cue: Option<Cue>,
}
impl Progress {
    pub fn generation(self) -> u64 {
        self.identity.generation
    }
    pub fn document(self) -> u64 {
        self.identity.document
    }
    pub fn sequence(self) -> u64 {
        self.sequence
    }
    pub fn score(self) -> Score {
        self.score
    }
    /// Last source position committed by the child scorer. The consumer
    /// may display this observation, but must never extrapolate it using
    /// its own wall clock. None means the child has not admitted a frame.
    pub fn musical_frame(self) -> Option<i64> {
        self.musical_frame
    }

    pub fn expected_attacks(self) -> usize {
        self.expected_attacks
    }

    pub fn admitted_horizon(self) -> u64 {
        self.admitted_horizon
    }

    pub fn guide_cue(self) -> Option<Cue> {
        self.cue
    }

    #[cfg(test)]
    pub(super) fn new(
        binding: &Binding,
        sequence: u64,
        musical_frame: Option<i64>,
        score: Score,
    ) -> Result<Self, Error> {
        let result = Self {
            identity: Identity::new(binding),
            sequence,
            musical_frame,
            score,
            expected_attacks: binding.summary.expected_attacks,
            admitted_horizon: 0,
            cue: None,
        };
        result.check(binding)?;
        Ok(result)
    }

    pub(super) fn from_session(
        binding: &Binding,
        sequence: u64,
        session: &Session,
        guide: &mut Guide,
    ) -> Result<Self, Error> {
        let (admitted_horizon, cue) = guide.observe(session).map_err(|_| Error::Identity)?;
        let result = Self {
            identity: Identity::new(binding),
            sequence,
            musical_frame: session.committed_source_frame(),
            score: session.score(),
            expected_attacks: session.total(),
            admitted_horizon,
            cue,
        };
        result.check(binding)?;
        Ok(result)
    }
    pub(super) fn check(&self, binding: &Binding) -> Result<(), Error> {
        if self.identity != Identity::new(binding) || self.sequence == 0 {
            return Err(Error::Identity);
        }
        if let Some(frame) = self.musical_frame {
            // The admitted profile allows at most 250ms timing correction,
            // a 130ms grading window and a bounded release tail. A one-second
            // envelope covers these tails without granting UI clock authority.
            if (frame < 0 && frame.unsigned_abs() > MAX_REVIEW_PREROLL_FRAMES)
                || (frame >= 0
                    && frame as u64 > binding.summary.source_duration_frames + u64::from(RATE))
            {
                return Err(Error::Clock);
            }
        } else if self.score != Score::default() {
            return Err(Error::Clock);
        }
        if self.expected_attacks == 0
            || self.expected_attacks > binding.summary.maximum_expected_attacks
            || (!binding.summary.adaptive
                && self.expected_attacks != binding.summary.expected_attacks)
            || self.admitted_horizon > binding.summary.source_duration_frames
            || (binding.summary.adaptive
                && self.admitted_horizon
                    > self.musical_frame.unwrap_or(0).max(0) as u64 + u64::from(RATE) * 17 / 4 + 5)
        {
            return Err(Error::Frame);
        }
        if let Some(cue) = self.cue {
            let frame = self.musical_frame.ok_or(Error::Clock)?;
            if cue.total == 0
                || cue.total > self.expected_attacks
                || cue.ordinal > cue.total
                || cue.pitches >> 61 != 0
                || self.admitted_horizon == 0
            {
                return Err(Error::Frame);
            }
            match cue.position {
                CuePosition::BeforeMidi | CuePosition::Current | CuePosition::Upcoming => {
                    if cue.ordinal >= cue.total
                        || cue.pitches == 0
                        || cue.onset >= cue.end
                        || cue.end > binding.summary.source_duration_frames
                        || cue.onset >= self.admitted_horizon
                    {
                        return Err(Error::Frame);
                    }
                    let valid = match cue.position {
                        CuePosition::BeforeMidi => frame < 0 && cue.ordinal == 0,
                        CuePosition::Current => {
                            frame >= 0 && cue.onset <= frame as u64 && (frame as u64) < cue.end
                        }
                        CuePosition::Upcoming => frame >= 0 && cue.onset > frame as u64,
                        _ => false,
                    };
                    if !valid {
                        return Err(Error::Clock);
                    }
                }
                CuePosition::Rest | CuePosition::Completed => {
                    if frame < 0
                        || cue.pitches != 0
                        || cue.onset != 0
                        || cue.end != 0
                        || (cue.position == CuePosition::Completed
                            && (frame < binding.summary.source_duration_frames as i64
                                || cue.ordinal != cue.total))
                        || (cue.position == CuePosition::Rest
                            && frame >= binding.summary.source_duration_frames as i64)
                    {
                        return Err(Error::Clock);
                    }
                }
            }
        }
        valid_score(self.score, self.expected_attacks)
    }
    fn encode(self, bytes: &mut Vec<u8>) {
        self.identity.encode(bytes);
        bytes.extend(self.sequence.to_le_bytes());
        bytes.extend(self.musical_frame.unwrap_or(i64::MIN).to_le_bytes());
        score_bytes(self.score, bytes);
        bytes.extend((self.expected_attacks as u32).to_le_bytes());
        bytes.extend(self.admitted_horizon.to_le_bytes());
        let kind = self.cue.map_or(0, |cue| match cue.position {
            CuePosition::BeforeMidi => 1,
            CuePosition::Current => 2,
            CuePosition::Upcoming => 3,
            CuePosition::Rest => 4,
            CuePosition::Completed => 5,
        });
        bytes.extend([kind, 0, 0, 0]);
        bytes.extend((self.cue.map_or(0, |cue| cue.ordinal) as u32).to_le_bytes());
        bytes.extend((self.cue.map_or(0, |cue| cue.total) as u32).to_le_bytes());
        bytes.extend(self.cue.map_or(0, |cue| cue.pitches).to_le_bytes());
        bytes.extend(self.cue.map_or(0, |cue| cue.onset).to_le_bytes());
        bytes.extend(self.cue.map_or(0, |cue| cue.end).to_le_bytes());
    }
    fn decode(r: &mut Reader<'_>) -> Result<Self, Error> {
        let identity = Identity::decode(r)?;
        let sequence = r.long()?;
        let frame = i64::from_le_bytes(r.take()?);
        let score = read_score(r)?;
        let expected_attacks = r.count()?;
        let admitted_horizon = r.long()?;
        let [kind, a, b, c] = r.take()?;
        let (ordinal, total) = (r.count()?, r.count()?);
        let (pitches, onset, end) = (r.long()?, r.long()?, r.long()?);
        if a != 0
            || b != 0
            || c != 0
            || kind > 5
            || (kind == 0 && (ordinal != 0 || total != 0 || pitches != 0 || onset != 0 || end != 0))
        {
            return Err(Error::Frame);
        }
        let cue = (kind != 0).then_some(Cue {
            position: match kind {
                1 => CuePosition::BeforeMidi,
                2 => CuePosition::Current,
                3 => CuePosition::Upcoming,
                4 => CuePosition::Rest,
                _ => CuePosition::Completed,
            },
            ordinal,
            total,
            pitches,
            onset,
            end,
        });
        Ok(Self {
            identity,
            sequence,
            musical_frame: (frame != i64::MIN).then_some(frame),
            score,
            expected_attacks,
            admitted_horizon,
            cue,
        })
    }
}

/// A terminal observation, distinct from native FinalReceipt. Optional
/// PNREVIEW3/4 bytes contain the actual child journal after confirmed cleanup.
/// A summary alone never becomes a detailed review or local score record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    progress: Progress,
    epoch: u64,
    cause: Cause,
    completed: bool,
    remaining: u64,
    lease_clean: bool,
    storage_error: bool,
    scheduler: TimingStats,
    detail_captured: bool,
    failure: Option<String>,
    archive_error: Option<String>,
    detail: Option<Arc<Vec<u8>>>,
}
impl Finished {
    pub fn progress(&self) -> Progress {
        self.progress
    }
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    pub fn cause(&self) -> Cause {
        self.cause
    }
    pub fn outcome(&self) -> ReviewOutcome {
        if self.completed {
            ReviewOutcome::Completed
        } else {
            ReviewOutcome::Interrupted
        }
    }
    pub fn possible_owned(&self) -> u64 {
        self.remaining
    }
    pub fn program_clean(&self) -> bool {
        self.remaining == 0
    }
    pub fn lease_clean(&self) -> bool {
        self.lease_clean
    }
    pub fn storage_error(&self) -> bool {
        self.storage_error
    }
    pub fn scheduler(&self) -> TimingStats {
        self.scheduler
    }
    pub fn detail_captured(&self) -> bool {
        self.detail_captured
    }
    pub fn detail_available(&self) -> bool {
        self.detail.is_some()
    }
    pub fn detail_bytes(&self) -> Option<&[u8]> {
        self.detail.as_deref().map(Vec::as_slice)
    }
    /// Re-validate immutable data before publication. This never reconstructs
    /// a live Session, native capture capability or input permission.
    pub fn review(&self) -> Result<Option<Detail>, &'static str> {
        self.detail_bytes().map(Detail::decode).transpose()
    }
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }
    pub fn archive_error(&self) -> Option<&str> {
        self.archive_error.as_deref()
    }

    pub(super) fn from_closed(
        binding: &Binding,
        sequence: u64,
        cause: Cause,
        closed: &Closed,
    ) -> Result<Self, Error> {
        if closed.take.context.document() != binding.summary.document
            || closed.output.generation() != binding.descriptor.generation.id()
        {
            return Err(Error::Identity);
        }
        let error = closed
            .failure
            .clone()
            .or_else(|| closed.take.error.as_ref().map(ToString::to_string));
        let mut result = Self {
            progress: Progress {
                identity: Identity::new(binding),
                sequence,
                musical_frame: closed.take.session.committed_source_frame(),
                score: closed.take.session.score(),
                expected_attacks: closed.take.session.total(),
                admitted_horizon: if binding.summary.adaptive {
                    closed
                        .take
                        .session
                        .game_frozen_until_frame()
                        .min(binding.summary.source_duration_frames)
                } else {
                    binding.summary.source_duration_frames
                },
                cue: None,
            },
            epoch: closed.output.token().epoch(),
            cause,
            completed: closed.take.outcome == ReviewOutcome::Completed,
            remaining: closed.output.possible_owned(),
            lease_clean: closed.output.lease_clean(),
            storage_error: closed.output.storage_error().is_some(),
            scheduler: closed.scheduler,
            detail_captured: closed.take.snapshot.is_some(),
            failure: error.as_deref().map(bounded_text).transpose()?,
            archive_error: closed.take.archive_error.map(bounded_text).transpose()?,
            detail: None,
        };
        // A partial result is saveable only after the same owner confirmed
        // cleanup. Failed cleanup retains the counters and diagnostic alone.
        if result.program_clean() && result.lease_clean && !result.storage_error {
            if let Some(mut snapshot) = closed.take.snapshot.clone() {
                snapshot.plan.mode = if binding.summary.adaptive {
                    pianino_preview::practice::ReviewMode::GameAdaptive
                } else {
                    pianino_preview::practice::ReviewMode::GameFixed
                };
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                let detail = Detail {
                    id: now,
                    created_ms: (now / 1_000_000).min(u128::from(u64::MAX)) as u64,
                    title: "Игровой Assist".into(),
                    context: ReviewContext {
                        source_digest: binding.summary.source_digest,
                        project_digest: binding.summary.project_digest,
                        input_digest: binding.summary.input_digest,
                    },
                    snapshot,
                };
                match detail.encode() {
                    Ok(bytes) if bytes.len() <= MAX_GAME_REVIEW => {
                        result.detail = Some(Arc::new(bytes))
                    }
                    Ok(_) => {
                        result.archive_error =
                            Some("Подробный игровой разбор превышает предел 8 МиБ.".into())
                    }
                    Err(error) => result.archive_error = Some(error.into()),
                }
            }
        }
        result.check(binding)?;
        Ok(result)
    }
    pub(super) fn check(&self, binding: &Binding) -> Result<(), Error> {
        self.progress.check(binding)?;
        let stats = self.scheduler;
        let allowed = (0..64)
            .filter(|&code| binding.descriptor.mapping.contains(code, None))
            .fold(0u64, |mask, code| mask | (1u64 << code));
        if self.epoch == 0
            || stats.total < 2
            || stats.total > binding.summary.maximum_program_edges
            || (!binding.summary.adaptive && stats.total != binding.summary.program_edges)
            || stats.processed > stats.total
            || stats.delivered > stats.total
            || stats.skipped != 0
            || stats.restored != 0
            || self.remaining & !allowed != 0
            || (self.remaining != 0 && (self.lease_clean || self.storage_error))
            || (self.storage_error && self.lease_clean)
            || (self.detail_captured
                && self.program_clean()
                && self.lease_clean
                && !self.storage_error
                && self.archive_error.is_none()
                && self.detail.is_none())
            || (self.completed
                && (self.cause != Cause::Completed
                    || !self.program_clean()
                    || !self.lease_clean
                    || self.storage_error
                    || self.failure.is_some()
                    || stats.processed != stats.total
                    || stats.delivered != stats.total
                    || stats.deadline_failed
                    || self
                        .progress
                        .musical_frame()
                        .is_none_or(|frame| frame < binding.summary.source_duration_frames as i64)
                    || self.progress.score.results.expected()
                        != self.progress.expected_attacks as u64))
            || (!self.completed && self.cause == Cause::Completed)
        {
            return Err(Error::Frame);
        }
        if let Some(bytes) = &self.detail {
            if bytes.len() > MAX_GAME_REVIEW
                || !self.detail_captured
                || self.archive_error.is_some()
                || !self.program_clean()
                || !self.lease_clean
                || self.storage_error
            {
                return Err(Error::Frame);
            }
            let detail = Detail::decode(bytes).map_err(|_| Error::Frame)?;
            if detail.context
                != (ReviewContext {
                    source_digest: binding.summary.source_digest,
                    project_digest: binding.summary.project_digest,
                    input_digest: binding.summary.input_digest,
                })
                || detail.snapshot.plan.mode
                    != if binding.summary.adaptive {
                        pianino_preview::practice::ReviewMode::GameAdaptive
                    } else {
                        pianino_preview::practice::ReviewMode::GameFixed
                    }
                || detail.snapshot.score != self.progress.score
                || detail.snapshot.outcome != self.outcome()
                || detail.snapshot.reached_source_frame() != self.progress.musical_frame()
                || detail
                    .snapshot
                    .plan
                    .targets
                    .iter()
                    .filter(|n| n.human)
                    .count()
                    != self.progress.expected_attacks
                || (!binding.summary.adaptive
                    && review_archive::plan_identity(&detail.snapshot.plan)
                        .map_err(|_| Error::Frame)?
                        != binding.summary.review_plan_digest)
            {
                return Err(Error::Identity);
            }
        }
        Ok(())
    }
    fn encode(&self, bytes: &mut Vec<u8>) {
        self.progress.encode(bytes);
        bytes.extend(self.epoch.to_le_bytes());
        bytes.extend([
            self.cause as u8,
            u8::from(self.completed),
            u8::from(self.lease_clean),
            u8::from(self.storage_error),
            u8::from(self.detail_captured),
            u8::from(self.scheduler.deadline_failed),
            0,
            0,
        ]);
        for value in [
            self.remaining,
            self.scheduler.total as u64,
            self.scheduler.processed as u64,
            self.scheduler.delivered as u64,
            self.scheduler.skipped as u64,
            self.scheduler.restored as u64,
            self.scheduler.max_due_lag_frames,
        ] {
            bytes.extend(value.to_le_bytes());
        }
        write_text(self.failure.as_deref(), bytes);
        write_text(self.archive_error.as_deref(), bytes);
        let detail = self.detail_bytes().unwrap_or_default();
        bytes.extend((detail.len() as u32).to_le_bytes());
        bytes.extend(detail);
    }
    fn decode(r: &mut Reader<'_>) -> Result<Self, Error> {
        let (progress, epoch) = (Progress::decode(r)?, r.long()?);
        let flags = r.take::<8>()?;
        if flags[1..6].iter().any(|&v| v > 1) || flags[6..] != [0, 0] {
            return Err(Error::Frame);
        }
        let mut result = Self {
            progress,
            epoch,
            cause: Cause::decode(flags[0])?,
            completed: flags[1] == 1,
            lease_clean: flags[2] == 1,
            storage_error: flags[3] == 1,
            detail_captured: flags[4] == 1,
            remaining: r.long()?,
            scheduler: TimingStats {
                total: r.long_count()?,
                processed: r.long_count()?,
                delivered: r.long_count()?,
                skipped: r.long_count()?,
                restored: r.long_count()?,
                max_due_lag_frames: r.long()?,
                deadline_failed: flags[5] == 1,
            },
            failure: r.text()?,
            archive_error: r.text()?,
            detail: None,
        };
        let size = r.word()? as usize;
        if size > MAX_GAME_REVIEW || size != r.0.len() {
            return Err(Error::Capacity);
        }
        if size != 0 {
            result.detail = Some(Arc::new(r.0.to_vec()));
            r.0 = &[];
        }
        Ok(result)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Rejected {
    pub binding: Binding,
    pub message: String,
    pub lease_clean: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Message {
    Prepared(Binding),
    Arm(Binding),
    Armed(Binding),
    Progress(Progress),
    Finished(Finished),
    Rejected(Rejected),
}
impl Message {
    pub fn encode(&self) -> Vec<u8> {
        let mut body = Vec::new();
        let kind = match self {
            Self::Prepared(value) => {
                value.encode(&mut body);
                1
            }
            Self::Arm(value) => {
                value.encode(&mut body);
                2
            }
            Self::Armed(value) => {
                value.encode(&mut body);
                3
            }
            Self::Progress(value) => {
                value.encode(&mut body);
                4
            }
            Self::Finished(value) => {
                value.encode(&mut body);
                5
            }
            Self::Rejected(value) => {
                value.binding.encode(&mut body);
                body.push(
                    value
                        .lease_clean
                        .map_or(0, |clean| if clean { 2 } else { 1 }),
                );
                write_text(Some(&value.message), &mut body);
                6
            }
        };
        let mut bytes = vec![0; HEADER];
        bytes[..4].copy_from_slice(MAGIC);
        bytes[4..8].copy_from_slice(&(body.len() as u32).to_le_bytes());
        bytes[8] = kind;
        bytes.extend(body);
        bytes
    }
    pub fn write(&self, writer: &mut impl Write) -> Result<(), Error> {
        writer
            .write_all(&self.encode())
            .and_then(|()| writer.flush())
            .map_err(|_| Error::Disconnected)
    }
    pub fn read(reader: &mut impl Read) -> Result<Self, Error> {
        let mut header = [0; HEADER];
        reader
            .read_exact(&mut header)
            .map_err(|_| Error::Disconnected)?;
        if &header[..4] != MAGIC
            || !(1..=6).contains(&header[8])
            || header[9..].iter().any(|&v| v != 0)
        {
            return Err(Error::Frame);
        }
        let size = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        let limit = if header[8] == 5 {
            MAX_BODY + MAX_GAME_REVIEW
        } else {
            MAX_BODY
        };
        if !(1..=limit).contains(&size) {
            return Err(Error::Capacity);
        }
        let mut bytes = vec![0; size];
        reader
            .read_exact(&mut bytes)
            .map_err(|_| Error::Disconnected)?;
        let mut r = Reader(&bytes);
        let message = match header[8] {
            1 => Self::Prepared(Binding::decode(&mut r)?),
            2 => Self::Arm(Binding::decode(&mut r)?),
            3 => Self::Armed(Binding::decode(&mut r)?),
            4 => Self::Progress(Progress::decode(&mut r)?),
            5 => Self::Finished(Finished::decode(&mut r)?),
            6 => {
                let binding = Binding::decode(&mut r)?;
                let lease_clean = match r.take::<1>()?[0] {
                    0 => None,
                    1 => Some(false),
                    2 => Some(true),
                    _ => return Err(Error::Frame),
                };
                Self::Rejected(Rejected {
                    binding,
                    lease_clean,
                    message: r.text()?.ok_or(Error::Frame)?,
                })
            }
            _ => unreachable!("kind checked before allocation"),
        };
        if !r.0.is_empty() {
            return Err(Error::Frame);
        }
        Ok(message)
    }
}

pub(super) fn valid_score(score: Score, expected: usize) -> Result<(), Error> {
    let r = score.results;
    let weight = 100 * u64::from(r.perfect) + 75 * u64::from(r.great) + 50 * u64::from(r.good);
    if r.expected() > expected as u64
        || score.combo > score.best_combo
        || score.best_combo > r.hits()
        || score.points < 0
        || !(weight..=4 * weight).contains(&(score.points as u64))
    {
        return Err(Error::Frame);
    }
    Ok(())
}
fn score_bytes(score: Score, bytes: &mut Vec<u8>) {
    bytes.extend(score.points.to_le_bytes());
    bytes.extend(score.combo.to_le_bytes());
    bytes.extend(score.best_combo.to_le_bytes());
    let r = score.results;
    for count in [r.perfect, r.great, r.good, r.miss, r.wrong] {
        bytes.extend(count.to_le_bytes());
    }
}
fn read_score(r: &mut Reader<'_>) -> Result<Score, Error> {
    Ok(Score {
        points: i64::from_le_bytes(r.take()?),
        combo: r.long()?,
        best_combo: r.long()?,
        results: Results::new(r.word()?, r.word()?, r.word()?, r.word()?, r.word()?),
    })
}
pub(super) fn bounded_text(value: &str) -> Result<String, Error> {
    if value.is_empty() || value.contains('\0') {
        return Err(Error::Frame);
    }
    let mut end = value.len().min(MAX_TEXT);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    Ok(value[..end].to_owned())
}
fn write_text(value: Option<&str>, bytes: &mut Vec<u8>) {
    let value = value.unwrap_or("");
    bytes.extend((value.len() as u16).to_le_bytes());
    bytes.extend(value.as_bytes());
}
struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let (value, rest) = self.0.split_first_chunk::<N>().ok_or(Error::Frame)?;
        self.0 = rest;
        Ok(*value)
    }
    fn long(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    fn word(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn count(&mut self) -> Result<usize, Error> {
        Ok(self.word()? as usize)
    }
    fn long_count(&mut self) -> Result<usize, Error> {
        usize::try_from(self.long()?).map_err(|_| Error::Capacity)
    }
    fn text(&mut self) -> Result<Option<String>, Error> {
        let count = usize::from(u16::from_le_bytes(self.take()?));
        if count == 0 {
            return Ok(None);
        }
        if count > MAX_TEXT {
            return Err(Error::Capacity);
        }
        let (bytes, rest) = self.0.split_at_checked(count).ok_or(Error::Frame)?;
        self.0 = rest;
        let value = std::str::from_utf8(bytes).map_err(|_| Error::Frame)?;
        if value.contains('\0') {
            return Err(Error::Frame);
        }
        Ok(Some(value.into()))
    }
}
