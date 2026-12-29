//! The exact terminal-cue policy used by the Windows audition owner.
#[path = "../src/win/game/acapella/preview/completion.rs"]
mod completion;

use completion::{Cue, cue_after_join};
use pianino_output::{State, Status};

fn status(state: State) -> Option<Status> {
    Some(Status {
        state,
        position: 1000,
        duration: 1000,
        queued: 0,
    })
}

#[test]
fn late_eof_seek_becomes_a_local_cue_after_successful_join() {
    assert_eq!(
        cue_after_join(status(State::Finished), Some(275), true, true, false),
        Cue {
            frame: 275,
            selected: true,
        }
    );
}

#[test]
fn natural_eof_without_an_unconsumed_seek_still_stays_at_the_end() {
    assert_eq!(
        cue_after_join(status(State::Finished), None, true, true, false),
        Cue {
            frame: 1000,
            selected: false,
        }
    );
}

#[test]
fn stop_failure_and_uncertain_cleanup_each_override_a_late_seek() {
    for cleaned in [false, true] {
        for succeeded in [false, true] {
            for stopped in [false, true] {
                if cleaned && succeeded && !stopped {
                    continue;
                }
                for pending in [None, Some(275)] {
                    assert_eq!(
                        cue_after_join(
                            status(State::Finished),
                            pending,
                            cleaned,
                            succeeded,
                            stopped,
                        ),
                        Cue::default(),
                        "cleaned={cleaned}, succeeded={succeeded}, stopped={stopped}"
                    );
                }
            }
        }
    }
}

#[test]
fn incomplete_workers_never_commit_an_unconsumed_seek() {
    for state in [
        State::Ready,
        State::Playing,
        State::Paused,
        State::Stopped,
        State::Failed,
    ] {
        assert_eq!(
            cue_after_join(status(state), Some(275), true, true, false),
            Cue::default()
        );
    }
    assert_eq!(
        cue_after_join(None, Some(275), true, true, false),
        Cue::default()
    );
}

#[test]
fn terminal_cue_is_clamped_to_the_verified_worker_duration() {
    for (pending, expected) in [(0, 0), (1000, 1000), (u64::MAX, 1000)] {
        assert_eq!(
            cue_after_join(status(State::Finished), Some(pending), true, true, false),
            Cue {
                frame: expected,
                selected: true,
            }
        );
    }
}
