#![forbid(unsafe_code)]
//! Pure decisions for one performance. No clocks, files, UI, playback or OS input.
//! The caller owns the immutable song plan, device state and session lifetime.

mod adaptive;
mod feedback;
pub mod fixed;
pub mod game_plan;
mod plan;
mod score;

pub use adaptive::*;
pub use feedback::*;
pub use game_plan::{
    GameAdaptivePlan, GameFixedPlan, GameIssue, GameKeyEdge, GamePlanError, GameReport,
    GameVirtualTiming,
};
pub use plan::*;
pub use score::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidTime,
    InvalidProfile,
    InvalidNote,
    InvalidOrder,
    InvalidLevel,
    Overflow,
    Finished,
}
pub mod majestic;
