//! Read-only admission of whole-song fixed or adaptive Virtual assignments.
//! This bridge uses the canonical playback frame clock and never replans the
//! human mask. It does not start a transport, score, or authorize game input.
use super::{RATE, Session, Song, Timing, micros, scaled_frame};
use pianino_assist::{
    GameAdaptivePlan, GameFixedPlan, GameVirtualTiming, Level, Owner, fixed::Skill,
    majestic::Layout,
};
use std::sync::atomic::{AtomicBool, Ordering};

mod pre_roll;

const CONTEXT: &str = "Игровая партия или её профиль изменились. Подготовьте её заново.";
const SCOPE: &str =
    "Для игровой подготовки нужна новая целая партия Virtual Piano выбранного режима.";

/// Complete immutable data for a future owner. The owner must separately
/// bind its document/session epoch, selected game target and input observer.
/// A semantic match here is not an input authorization or a physical test.
/// The historical type name is retained for fixed callers; adaptive owners
/// must additionally consume `adaptive_plan`, never just its initial view.
pub struct PreparedGameFixed {
    plan: GameFixedPlan,
    adaptive: Option<GameAdaptivePlan>,
    duration_frames: u64,
    completion_source_frame: u64,
    assigned: Vec<bool>,
    source_identity: [u8; 32],
    tempo: pianino_midi::TempoMap,
    timing: Timing,
    pending: Timing,
}

fn fresh(session: &Session, adaptive: bool) -> bool {
    (if adaptive {
        session.take.plan.is_some() && session.source.fixed.is_none()
    } else {
        session.fixed_song()
    }) && session.take.virtual_keys
        && session.take.timing.is_none()
        && !session.take.closed
        && !session.take.paused
        && session.take.frame == 0
        && session.events().is_empty()
}

fn timing(offset_ms: f64, identity: u64) -> Result<Timing, &'static str> {
    if !offset_ms.is_finite() || !(-250.0..=250.0).contains(&offset_ms) {
        return Err(CONTEXT);
    }
    Ok(Timing {
        offset_bits: offset_ms.to_bits(),
        identity,
    })
}

impl PreparedGameFixed {
    pub fn plan(&self) -> &GameFixedPlan {
        &self.plan
    }
    /// All five immutable variants are admitted before the native owner is
    /// opened. The initial fixed view remains available to existing readers.
    pub fn adaptive_plan(&self) -> Option<&GameAdaptivePlan> {
        self.adaptive.as_ref()
    }
    pub fn is_adaptive(&self) -> bool {
        self.adaptive.is_some()
    }
    /// Scaled original end marker, including every trailing rest. Shift
    /// release tails and an explicit transport lead are added elsewhere.
    pub fn source_duration_frames(&self) -> u64 {
        self.duration_frames
    }
    /// Minimum source frame for this Session's natural completion. Adaptive
    /// takes include the final phrase's strict review grace on its original
    /// LocalPlan clock. This does not extend source notes, alter their timing
    /// correction, or grant permission to finish before capture is complete.
    pub fn completion_source_frame(&self) -> u64 {
        self.completion_source_frame
    }
    /// Original MIDI order, including every folded unison.
    pub fn assigned(&self) -> &[bool] {
        &self.assigned
    }
    pub fn timing(&self) -> (f64, u64) {
        (
            f64::from_bits(self.timing.offset_bits),
            self.timing.identity,
        )
    }

    /// Revalidate immediately before a future owner's atomic commit. The
    /// effective timing must be freshly obtained by that owner after endpoint
    /// validation; a cached UI preference is not applied calibration.
    pub fn matches(&self, session: &Session, song: &Song, effective_timing: (f64, u64)) -> bool {
        let skill = session.virtual_skill_identity();
        fresh(session, self.is_adaptive())
            && session.source.matches_song(song)
            && session.source.identity == self.source_identity
            && session.source.tempo == self.tempo
            && session.assigned() == self.assigned
            && session.ceiling() == self.plan.level()
            && Some(u16::from(session.speed())) == self.plan.source().speed_percent()
            && skill.as_deref() == self.plan.source().skill_identity()
            && session.pending == self.pending
            && timing(effective_timing.0, effective_timing.1) == Ok(self.timing)
    }
}

impl Session {
    /// An explicit whole-song adaptive Virtual Piano take. Baseline capacity
    /// is not reported as a measured skill, and the complete 61-key layout is
    /// retained independently of the local studio's narrower preset.
    pub fn new_virtual_adaptive(
        song: &Song,
        name: &str,
        speed: u8,
        skill: Option<&Skill>,
    ) -> Result<Self, &'static str> {
        let source = match skill {
            Some(skill) => super::Source::with_virtual_skill(song, skill)?,
            None => super::Source::with_virtual_baseline(song)?,
        };
        let mut session = Self::prepare(source, super::level(name)?, speed)?;
        session.take.virtual_keys = true;
        if let Some(skill) = skill {
            session.stage_skill(skill.offset_ms())?;
        }
        Ok(session)
    }

    /// Read-only observations of decisions already committed by this take.
    pub fn game_phrase_levels(&self) -> Option<&[Level]> {
        self.take.plan.as_ref().map(|plan| plan.levels())
    }

    /// Largest source frame whose assignment can no longer be revised.
    pub fn game_frozen_until_frame(&self) -> u64 {
        let us = self.take.frozen_us.max(4_250_000);
        ((u128::from(us) * u128::from(RATE)).div_ceil(1_000_000)) as u64
    }

    /// Last position actually committed by this take. An unstarted take
    /// has no frame; pre-roll retains its negative source position. Reading
    /// this value never advances the scorer or substitutes a UI clock.
    pub fn committed_source_frame(&self) -> Option<i64> {
        match self.take.clock {
            super::ClockPhase::Unstarted => None,
            super::ClockPhase::BeforeSource(frame) => Some(frame),
            super::ClockPhase::Source => i64::try_from(self.take.frame).ok(),
        }
    }

    /// Stage the exact confirmed timing after an owner has revalidated all
    /// external endpoints. The first captured advance freezes this value.
    /// This is a preparation commit only; it grants no output permission.
    /// Rejection leaves every Session field unchanged, including pending
    /// preferences. Fractional Skill offsets are never quantized here.
    pub fn stage_prepared_game_timing(
        &mut self,
        prepared: &PreparedGameFixed,
        song: &Song,
        effective_timing: (f64, u64),
    ) -> Result<(), &'static str> {
        if !prepared.matches(self, song, effective_timing) {
            return Err(CONTEXT);
        }
        self.pending = prepared.timing;
        Ok(())
    }

    /// Prepare the already selected mask, with no score/owner mutation.
    /// Only a fresh whole-song fixed Virtual take is supported here; adaptive
    /// variants and local/saved fragments need their own ownership contract.
    ///
    /// `effective_timing` is the owner's explicitly confirmed next-start
    /// offset and identity, not an assumption about Session.pending. A real
    /// measured Skill remains the immutable Session profile and uses its
    /// exact fractional offset with identity zero, as normal Training::sync.
    pub fn prepare_game_fixed_virtual(
        &self,
        song: &Song,
        mapping: &Layout,
        effective_timing: (f64, u64),
        stop: &AtomicBool,
    ) -> Result<PreparedGameFixed, &'static str> {
        self.prepare_game_virtual(song, mapping, effective_timing, stop, false)
    }

    pub fn prepare_game_adaptive_virtual(
        &self,
        song: &Song,
        mapping: &Layout,
        effective_timing: (f64, u64),
        stop: &AtomicBool,
    ) -> Result<PreparedGameFixed, &'static str> {
        self.prepare_game_virtual(song, mapping, effective_timing, stop, true)
    }

    fn prepare_game_virtual(
        &self,
        song: &Song,
        mapping: &Layout,
        effective_timing: (f64, u64),
        stop: &AtomicBool,
        adaptive: bool,
    ) -> Result<PreparedGameFixed, &'static str> {
        if stop.load(Ordering::Relaxed) {
            return Err("Подготовка игровой партии отменена.");
        }
        if !fresh(self, adaptive) {
            return Err(SCOPE);
        }
        if !self.source.matches_song(song) || self.assigned().len() != self.source.mapping.len() {
            return Err(CONTEXT);
        }
        let timing = timing(effective_timing.0, effective_timing.1)?;
        if self.source.virtual_skill.as_ref().is_some_and(|skill| {
            skill.offset_ms().to_bits() != timing.offset_bits || timing.identity != 0
        }) {
            return Err(CONTEXT);
        }
        let duration = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, RATE)
            .ok_or(CONTEXT)?;
        let duration_frames = scaled_frame(duration, self.speed());
        if duration_frames == 0 || duration_frames > u64::from(RATE) * 4 * 3600 {
            return Err("Игровая партия превышает допустимую длительность.");
        }
        let completion_source_frame = if adaptive {
            let local = self.take.plan.as_ref().ok_or(CONTEXT)?;
            let last = local.parts().len().checked_sub(1).ok_or(CONTEXT)?;
            let due_us = super::Section::due_us(local, last)?;
            // Session::finish requires floor(frame * 1e6 / RATE) > due_us.
            // Use that exact scaled LocalPlan deadline, not the separately
            // frame-rounded output notes or a second speed/calibration pass.
            let frame = ((u128::from(due_us) + 1) * u128::from(RATE)).div_ceil(1_000_000);
            duration_frames.max(u64::try_from(frame).map_err(|_| CONTEXT)?)
        } else {
            duration_frames
        };
        let mut folded = vec![None; self.source.attacks.len()];
        for (index, (&slot, &human)) in self.source.mapping.iter().zip(self.assigned()).enumerate()
        {
            if index % 1024 == 0 && stop.load(Ordering::Relaxed) {
                return Err("Подготовка игровой партии отменена.");
            }
            let cell = folded.get_mut(slot).ok_or(CONTEXT)?;
            if cell
                .replace(human)
                .is_some_and(|previous| previous != human)
            {
                return Err("Совпадающие ноты принадлежат разным игровым партиям.");
            }
        }
        let owners: Vec<_> = folded
            .into_iter()
            .map(|human| {
                human
                    .map(|human| if human { Owner::Human } else { Owner::Piano })
                    .ok_or(CONTEXT)
            })
            .collect::<Result<_, _>>()?;
        let mut notes = Vec::with_capacity(self.source.attacks.len());
        for (index, original) in self.source.attacks.iter().enumerate() {
            if index % 1024 == 0 && stop.load(Ordering::Relaxed) {
                return Err("Подготовка игровой партии отменена.");
            }
            let start = scaled_frame(self.source.frames[index], self.speed());
            let end = scaled_frame(self.source.ends[index], self.speed());
            if start >= end || end > duration_frames {
                return Err(CONTEXT);
            }
            // floor(frame * 1e6 / RATE) round-trips through scheduler's ceil
            // without the extra frame caused by Song.start_us rescaling.
            notes.push(pianino_assist::PartNote {
                start_us: micros(start),
                end_us: micros(end),
                input: Skill::virtual_fingering(original.pitch),
                ..*original
            });
        }
        let plan = GameFixedPlan::from_virtual_assignment(
            &notes,
            &owners,
            self.ceiling(),
            mapping,
            self.source.virtual_skill.as_ref(),
            GameVirtualTiming {
                speed_percent: u16::from(self.speed()),
                offset_ms: effective_timing.0,
            },
            stop,
        )
        .map_err(|error| error.message())?;
        let adaptive = if adaptive {
            Some(
                GameAdaptivePlan::from_virtual_local(
                    self.take.plan.as_ref().ok_or(CONTEXT)?,
                    &notes,
                    mapping,
                    self.source.virtual_skill.as_ref(),
                    GameVirtualTiming {
                        speed_percent: u16::from(self.speed()),
                        offset_ms: effective_timing.0,
                    },
                    stop,
                )
                .map_err(|error| error.message())?,
            )
        } else {
            None
        };
        if stop.load(Ordering::Relaxed) {
            return Err("Подготовка игровой партии отменена.");
        }
        Ok(PreparedGameFixed {
            plan,
            adaptive,
            duration_frames,
            completion_source_frame,
            assigned: self.assigned().to_vec(),
            source_identity: self.source.identity,
            tempo: self.source.tempo.clone(),
            timing,
            pending: self.pending,
        })
    }
}

#[cfg(test)]
mod tests;
