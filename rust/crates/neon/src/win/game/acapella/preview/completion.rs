//! Terminal local-cue policy. This has no device, decoder or input authority.
use pianino_output::{State, Status};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Cue {
    pub(super) frame: u64,
    pub(super) selected: bool,
}

pub(super) fn cue_after_join(
    status: Option<Status>,
    pending: Option<u64>,
    cleaned: bool,
    succeeded: bool,
    stopped: bool,
) -> Cue {
    if !cleaned || !succeeded || stopped {
        return Cue::default();
    }
    let Some(status) = status.filter(|s| s.state == State::Finished) else {
        return Cue::default();
    };
    Cue {
        frame: pending.unwrap_or(status.duration).min(status.duration),
        selected: pending.is_some(),
    }
}
