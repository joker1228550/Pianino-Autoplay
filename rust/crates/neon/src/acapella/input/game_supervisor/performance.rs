//! Independent whole-song performance owner. G9F4 carries a frozen
//! source binding, explicit ARM and observations; it has no key commands or
//! parent-side capture/scoring. G9S1 remains the separate input-owner API.
use super::{Error, LaunchGeneration, Mapping, protocol::Descriptor};
use crate::acapella::game_performance::payload::Summary;

#[cfg_attr(not(windows), allow(dead_code))]
mod channel;
#[cfg_attr(not(windows), allow(dead_code))]
mod protocol;
#[cfg(windows)]
mod runtime;
#[cfg(windows)]
mod worker;

pub use protocol::{Cause, Finished, Progress};
#[cfg(windows)]
pub use runtime::{CancelHandle, Prepared, Run, StartFailure, prepare};

#[cfg(any(windows, test))]
pub(super) const FLAG: &str = "--game-performance-owner-v4";

#[cfg(windows)]
pub(super) fn run_stdio() -> i32 {
    worker::run_stdio()
}

#[cfg(all(windows, test))]
mod native_tests;
#[cfg(test)]
mod tests;
