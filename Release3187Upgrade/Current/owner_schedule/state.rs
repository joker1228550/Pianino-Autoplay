//! One bounded delivery barrier; independent of protocol authority and UI.
use std::time::{Duration, Instant};

pub const LIMIT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Send,
    Hold,
    Released { request: u64, elapsed_us: u128 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Timeout,
}

#[derive(Clone, Copy, Debug)]
pub enum State {
    Ready,
    Held { request: u64, start: Instant },
    Released { request: u64 },
    Failed,
}

impl State {
    pub fn arm(&mut self, request: u64, now: Instant) -> Result<bool, Error> {
        if request == 0 {
            *self = Self::Failed;
            return Err(Error::Invalid);
        }
        match *self {
            Self::Ready => {
                *self = Self::Held {
                    request,
                    start: now,
                };
                Ok(true)
            }
            Self::Released { request: previous } if request > previous => Ok(false),
            _ => {
                *self = Self::Failed;
                Err(Error::Invalid)
            }
        }
    }

    pub fn poll(&mut self, signalled: bool, now: Instant) -> Result<Decision, Error> {
        let Self::Held { request, start } = *self else {
            return if matches!(self, Self::Failed) {
                Err(Error::Invalid)
            } else {
                Ok(Decision::Send)
            };
        };
        let Some(elapsed) = now.checked_duration_since(start) else {
            *self = Self::Failed;
            return Err(Error::Invalid);
        };
        if elapsed >= LIMIT {
            *self = Self::Failed;
            return Err(Error::Timeout);
        }
        if signalled {
            *self = Self::Released { request };
            Ok(Decision::Released {
                request,
                elapsed_us: elapsed.as_micros(),
            })
        } else {
            Ok(Decision::Hold)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_real_request_is_held_until_one_release() {
        let now = Instant::now();
        let mut gate = State::Ready;
        assert_eq!(gate.poll(false, now), Ok(Decision::Send));
        assert_eq!(gate.arm(1, now), Ok(true));
        assert_eq!(gate.poll(false, now), Ok(Decision::Hold));
        assert_eq!(
            gate.poll(true, now + Duration::from_millis(1)),
            Ok(Decision::Released {
                request: 1,
                elapsed_us: 1000
            })
        );
        assert_eq!(gate.poll(true, now + LIMIT), Ok(Decision::Send));
        assert_eq!(gate.arm(3, now + LIMIT), Ok(false));
    }

    #[test]
    fn exact_deadline_is_closed_even_if_release_arrives() {
        let now = Instant::now();
        for signalled in [false, true] {
            let mut gate = State::Ready;
            assert_eq!(gate.arm(1, now), Ok(true));
            assert_eq!(gate.poll(signalled, now + LIMIT), Err(Error::Timeout));
            assert_eq!(gate.poll(true, now + LIMIT), Err(Error::Invalid));
            assert_eq!(gate.arm(3, now + LIMIT), Err(Error::Invalid));
        }
    }

    #[test]
    fn outstanding_zero_and_old_generations_fail_closed() {
        let now = Instant::now();
        for next in [0, 1, 2] {
            let mut held = State::Ready;
            held.arm(2, now).unwrap();
            assert_eq!(held.arm(next, now), Err(Error::Invalid));
            assert_eq!(held.poll(true, now), Err(Error::Invalid));
            let mut released = State::Ready;
            released.arm(2, now).unwrap();
            released.poll(true, now).unwrap();
            assert_eq!(released.arm(next, now), Err(Error::Invalid));
        }
    }

    #[test]
    fn regressing_clock_cannot_release() {
        let now = Instant::now();
        let mut gate = State::Ready;
        gate.arm(1, now + Duration::from_millis(1)).unwrap();
        assert_eq!(gate.poll(true, now), Err(Error::Invalid));
    }
}
