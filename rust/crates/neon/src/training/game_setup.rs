//! Immutable personal game-Assist admission bound to the accepted Review.
//! Calculation itself owns no physical input or output device.
//!
//! Production capture requires the closed token from `win::game`, whose
//! accepted Review is bound to the current project and physical mapping.
//! Preparing retains that Arc and exact profile bytes. Cancel, refusal and
//! stale admission cannot replace the source, local take, score or profile.
//! The explicit Start rechecks the owner token, establishes physical
//! input provenance, and acquires the common keyboard/output owner separately.

#[cfg(test)]
use super::profile;
use super::{Training, setup::Choice};
use crate::keys;
use pianino_assist::{
    fixed::Skill,
    game_plan::{self, GameAssistPlan, Rejection, Settings},
    majestic::Review,
};
use pianino_midi::{Project, ProjectSnapshot, project_file};
use pianino_preview::practice::{Session, TakeIdentity};
use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const SOURCE: &str = "Источник или принятая игровая партия изменились. Подготовьте Assist заново.";
const OWNER: &str = "Текущая попытка или её профиль изменились. Подготовьте Assist заново.";
const LAYOUT: &str = "Раскладка или поправка ритма изменились. Подготовьте Assist заново.";
const BUSY: &str = "Сначала остановите текущую попытку и закройте её разбор.";
const TEMPO: &str = "Игровой Assist сохраняет принятый темп. Скорость тренировки должна быть 100%.";
const PLAN: &str = "Нет неизменяемой партии для проверки игрового Assist.";

/// Base is the existing conservative local preset (48–84), not an inferred
/// skill measurement. Measured retains the bounded, compatible file selected
/// by the user; a missing or changed file never falls back to Base.
#[derive(Clone)]
pub(crate) enum Profile {
    #[cfg(test)]
    Base,
    #[cfg(test)]
    Measured(profile::Selection),
    Retained {
        bytes: Vec<u8>,
        skill: Skill,
    },
}

impl Profile {
    fn skill(&self) -> Option<&Skill> {
        match self {
            #[cfg(test)]
            Self::Base => None,
            #[cfg(test)]
            Self::Measured(selected) => Some(selected.skill()),
            Self::Retained { skill, .. } => Some(skill),
        }
    }

    fn verify(&self, mapping: keys::Mapping) -> Result<(), Error> {
        match self {
            #[cfg(test)]
            Self::Base => Ok(()),
            #[cfg(test)]
            Self::Measured(selected) => selected.verify(mapping).map_err(Error::Context),
            Self::Retained { bytes, skill } => {
                let decoded = Skill::decode(bytes).map_err(Error::Context)?;
                if !decoded.compatible_layout(&mapping.record_keys())
                    || decoded.identity_bytes() != skill.identity_bytes()
                {
                    return Err(Error::Context(LAYOUT));
                }
                Ok(())
            }
        }
    }

    pub(crate) fn bytes(&self) -> Option<&[u8]> {
        match self {
            #[cfg(test)]
            Self::Base => None,
            #[cfg(test)]
            Self::Measured(selected) => Some(selected.bytes()),
            Self::Retained { bytes, .. } => Some(bytes),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Parameters {
    pub choice: Choice,
    pub lookahead_ms: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Identity {
    pub source: [u8; 32],
    pub project: [u8; 32],
    pub reviewed_midi: [u8; 32],
    pub profile_file: Option<[u8; 32]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Take {
    identity: TakeIdentity,
    owner: u64,
    layout: keys::Mapping,
    choice: Choice,
    skill: Option<Vec<u8>>,
    hints: bool,
    ordinary: bool,
}

impl Take {
    fn capture(training: &Training) -> Self {
        Self {
            identity: training.session.take_identity(),
            owner: training.reviews.owner,
            layout: training.layout,
            choice: Choice::current(training),
            skill: training.skill.as_ref().map(Skill::identity_bytes),
            hints: training.hints,
            ordinary: training.normal_controls,
        }
    }
}

// No public constructor accepts a loose Project/Review pair. Portable tests
// use this private context to exercise source/profile/take admission without
// manufacturing an accepted Windows owner or sending any keyboard input.
#[derive(Clone, Copy)]
struct Current<'a> {
    project: &'a Project,
    review: &'a Arc<Review>,
    keyboard: keys::Mapping,
    training: Option<&'a Training>,
    calibration: (i64, u64),
}

impl Current<'_> {
    fn verify(self) -> Result<(), Error> {
        if self.training.is_some_and(|training| {
            training.active
                || training.is_saved_clip_active()
                || training.reviews.opened()
                || training.reviews.busy()
        }) {
            return Err(Error::Context(BUSY));
        }
        if !self
            .review
            .matches_prepared_project(self.project, &self.keyboard.preparation())
        {
            return Err(Error::Context(SOURCE));
        }
        self.review.midi().map_err(Error::Context)?;
        Ok(())
    }
}

#[cfg(windows)]
impl<'a> From<&crate::win::game::assist_setup::Source<'a>> for Current<'a> {
    fn from(source: &crate::win::game::assist_setup::Source<'a>) -> Self {
        Self {
            project: source.project(),
            review: source.review(),
            keyboard: source.keyboard(),
            training: source.training(),
            calibration: source.calibration(),
        }
    }
}

#[derive(Debug)]
pub(crate) enum Error {
    Context(&'static str),
    Feasibility(Rejection),
}

impl Error {
    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::Context(message) => message,
            Self::Feasibility(rejection) => rejection.message(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

fn cancelled(cancel: &AtomicBool) -> Result<(), Error> {
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Feasibility(Rejection {
            reason: game_plan::Reason::Cancelled,
            phrase: None,
            level: None,
        }));
    }
    Ok(())
}

fn project_digest(project: &Project) -> Result<[u8; 32], Error> {
    project_file::encode_layers(project, [None, None], 0, "game-assist-preflight")
        .map(|bytes| project_file::sha256(&bytes))
        .map_err(Error::Context)
}

#[derive(Clone)]
pub(crate) struct Input {
    project: ProjectSnapshot,
    review: Arc<Review>,
    keyboard: keys::Mapping,
    calibration: (i64, u64),
    baseline: Option<Take>,
    profile: Profile,
    parameters: Parameters,
    settings: Settings,
    identity: Identity,
}

impl Input {
    #[cfg(windows)]
    pub(crate) fn capture(
        source: &crate::win::game::assist_setup::Source<'_>,
        profile: Profile,
        parameters: Parameters,
    ) -> Result<Self, Error> {
        Self::capture_current(Current::from(source), profile, parameters)
    }

    fn capture_current(
        current: Current<'_>,
        profile: Profile,
        parameters: Parameters,
    ) -> Result<Self, Error> {
        current.verify()?;
        if parameters.choice.speed != 100 {
            return Err(Error::Context(TEMPO));
        }
        profile.verify(current.keyboard)?;
        let identity = Identity {
            source: project_file::sha256(current.project.bytes()),
            project: project_digest(current.project)?,
            reviewed_midi: project_file::sha256(current.review.midi().map_err(Error::Context)?),
            profile_file: profile.bytes().map(project_file::sha256),
        };
        // Match ordinary training precedence: an explicitly measured skill
        // supplies its own scoring correction. Never add it to the saved
        // audio calibration or shift the accompaniment's musical times.
        let offset_us = profile.skill().map_or(current.calibration.0, |skill| {
            (skill.offset_ms() * 1000.).round() as i64
        });
        let settings = Settings {
            choice: if parameters.choice.fixed {
                game_plan::Choice::Fixed(parameters.choice.level)
            } else {
                game_plan::Choice::Adaptive {
                    ceiling: parameters.choice.level,
                }
            },
            timing: current.review.report.after,
            offset_us,
            lookahead_ms: parameters.lookahead_ms,
        };
        Ok(Self {
            project: current.project.snapshot(),
            review: Arc::clone(current.review),
            keyboard: current.keyboard,
            calibration: current.calibration,
            baseline: current.training.map(Take::capture),
            profile,
            parameters,
            settings,
            identity,
        })
    }

    /// This calculation opens no endpoint and owns no journal, session or
    /// input hook. The temporary unstarted Session reuses the proven unison,
    /// measured-profile and melodic-priority allocation, before any legacy
    /// restart_fixed()/restart_virtual() can consume or replace its plan.
    pub(crate) fn prepare_choice(
        &self,
        choice: Choice,
        cancel: &AtomicBool,
    ) -> Result<Prepared, Error> {
        if choice.speed != 100 {
            return Err(Error::Context(TEMPO));
        }
        let mut selected = self.clone();
        selected.parameters.choice = choice;
        selected.settings.choice = if choice.fixed {
            game_plan::Choice::Fixed(choice.level)
        } else {
            game_plan::Choice::Adaptive {
                ceiling: choice.level,
            }
        };
        selected.prepare(cancel)
    }

    pub(crate) fn prepare(&self, cancel: &AtomicBool) -> Result<Prepared, Error> {
        cancelled(cancel)?;
        self.profile.verify(self.keyboard)?;
        let song = &self.review.song;
        let session = match self.profile.skill() {
            Some(skill) => Session::with_skill(
                song,
                self.parameters.choice.name(),
                100,
                skill,
                &self.keyboard.record_keys(),
            ),
            None => Session::new(song, self.parameters.choice.name(), 100),
        }
        .map_err(Error::Context)?;
        cancelled(cancel)?;
        let plan = GameAssistPlan::prepare(
            session.prepared_plan().ok_or(Error::Context(PLAN))?,
            &self.keyboard.preparation(),
            self.settings,
            cancel,
        )
        .map_err(Error::Feasibility)?;
        // A profile can be replaced while a large plan is calculated. Keep
        // its original bytes and return a refusal, never an implicit refresh.
        self.profile.verify(self.keyboard)?;
        cancelled(cancel)?;
        Ok(Prepared {
            input: self.clone(),
            plan,
        })
    }

    fn verify_current(&self, current: Current<'_>, cancel: &AtomicBool) -> Result<(), Error> {
        cancelled(cancel)?;
        current.verify()?;
        if self.keyboard != current.keyboard || self.calibration != current.calibration {
            return Err(Error::Context(LAYOUT));
        }
        if !self.project.matches(current.project)
            || !Arc::ptr_eq(&self.review, current.review)
            || self.identity.project != project_digest(current.project)?
            || self.identity.reviewed_midi
                != project_file::sha256(current.review.midi().map_err(Error::Context)?)
        {
            return Err(Error::Context(SOURCE));
        }
        if self.baseline != current.training.map(Take::capture) {
            return Err(Error::Context(OWNER));
        }
        self.profile.verify(current.keyboard)?;
        cancelled(cancel)
    }

    pub(crate) fn identity(&self) -> Identity {
        self.identity
    }

    #[cfg(test)]
    pub(crate) fn profile(&self) -> &Profile {
        &self.profile
    }
}

pub(crate) struct Prepared {
    input: Input,
    plan: GameAssistPlan,
}

impl Prepared {
    pub(crate) fn plan(&self) -> &GameAssistPlan {
        &self.plan
    }

    #[cfg(test)]
    pub(crate) fn input(&self) -> &Input {
        &self.input
    }

    /// A passed calculation is never reusable under another accepted Review,
    /// reopened source, take, profile, layout or calibration. The caller must
    /// obtain a fresh guarded owner token immediately before any future use.
    #[cfg(windows)]
    pub(crate) fn verify(
        &self,
        source: &crate::win::game::assist_setup::Source<'_>,
        cancel: &AtomicBool,
    ) -> Result<(), Error> {
        self.input.verify_current(Current::from(source), cancel)
    }
}

#[cfg(test)]
mod tests;
