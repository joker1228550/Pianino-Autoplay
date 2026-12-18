//! Bounded legacy retry delays with a single owner and one total wall clock.
use super::*;

const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(15);
const WAIT_SLICE: Duration = Duration::from_millis(15);

#[derive(Clone, Copy)]
pub(super) enum Cooldown {
    Until(Instant),
    Indefinite(u64),
}
impl Cooldown {
    pub fn remaining(self, now: Instant) -> Option<u64> {
        match self {
            Self::Until(until) if until > now => {
                let left = until.duration_since(now);
                Some(
                    left.as_secs()
                        .saturating_add(u64::from(left.subsec_nanos() != 0)),
                )
            }
            Self::Until(_) => None,
            Self::Indefinite(seconds) => Some(seconds),
        }
    }
}

pub(super) struct Transfer<'a> {
    pub id: u32,
    pub cancel: &'a AtomicBool,
    pub deadline: Instant,
    pub retry: bool,
    pub cooldown: &'a Mutex<Option<Cooldown>>,
}

fn classify(status: u16, retry: Option<Duration>) -> Result<(), Failure> {
    match status {
        200 => Ok(()),
        401 | 403 => Err(Failure::Denied(status)),
        404 => Err(Failure::NotFound),
        429 => Err(Failure::RateLimited {
            retry_after_secs: retry.map(|r| r.as_secs()),
        }),
        300..=399 => Err(Failure::Redirect),
        other => Err(Failure::Http(other)),
    }
}

pub(super) fn retry_delay(
    failure: &Failure,
    retry: Option<Duration>,
    attempt: u8,
) -> Option<Duration> {
    if !(1..3).contains(&attempt)
        || retry.is_some_and(|delay| delay > Duration::from_secs(30))
        || !matches!(
            failure,
            Failure::Offline
                | Failure::Timeout
                | Failure::RateLimited { .. }
                | Failure::Http(500..=599)
        )
    {
        return None;
    }
    Some(Duration::from_millis(500 * (1 << (attempt - 1))).max(retry.unwrap_or_default()))
}

impl Transfer<'_> {
    pub fn admit(&self) -> Result<(), Failure> {
        check(self.cancel, self.deadline)?;
        if let Some(seconds) = self
            .cooldown
            .lock()
            .map_err(|_| Failure::Busy)?
            .and_then(|value| value.remaining(Instant::now()))
        {
            return Err(Failure::RateLimited {
                retry_after_secs: Some(seconds),
            });
        }
        Ok(())
    }

    pub fn pause(&self, duration: Duration) -> Result<(), Failure> {
        check(self.cancel, self.deadline)?;
        let until = Instant::now()
            .checked_add(duration)
            .ok_or(Failure::Timeout)?;
        if until >= self.deadline {
            return Err(Failure::Timeout);
        }
        loop {
            check(self.cancel, self.deadline)?;
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            std::thread::sleep(left.min(WAIT_SLICE));
        }
    }

    fn remember(&self, wait: Option<Duration>) -> Result<(), Failure> {
        if let Some(wait) = wait {
            let now = Instant::now();
            *self.cooldown.lock().map_err(|_| Failure::Busy)? = Some(
                now.checked_add(wait)
                    .map(Cooldown::Until)
                    .unwrap_or(Cooldown::Indefinite(wait.as_secs())),
            );
        }
        Ok(())
    }

    pub fn stage(
        &self,
        initial: &str,
        kind: MaterialKind,
        request: &mut impl FnMut(&str, MaterialKind, Instant) -> Result<MaterialResponse, Failure>,
        pause: &mut impl FnMut(Duration) -> Result<(), Failure>,
    ) -> Result<Vec<u8>, Failure> {
        for attempt in 1..=3 {
            check(self.cancel, self.deadline)?;
            let deadline = self.deadline.min(Instant::now() + ATTEMPT_TIMEOUT);
            let mut url = initial.to_owned();
            let mut wait = None;
            let result = (|| {
                for hop in 0..=5 {
                    check(self.cancel, deadline)?;
                    let reply = request(&url, kind, deadline)?;
                    check(self.cancel, deadline)?;
                    if reply.body.len() > limit(kind) {
                        return Err(Failure::TooLarge);
                    }
                    if (300..400).contains(&reply.status) {
                        if hop == 5 {
                            return Err(Failure::Redirect);
                        }
                        let location = reply.location.as_deref().ok_or(Failure::Redirect)?;
                        url = net::material_redirect(&url, location, self.id, kind)?;
                        continue;
                    }
                    wait = reply.retry;
                    classify(reply.status, reply.retry)?;
                    return Ok(reply.body);
                }
                Err(Failure::Redirect)
            })();
            check(self.cancel, self.deadline)?;
            match result {
                Ok(body) => return Ok(body),
                Err(failure) => {
                    if matches!(
                        failure,
                        Failure::RateLimited { .. } | Failure::Http(500..=599)
                    ) {
                        self.remember(wait)?;
                    }
                    let delay = self
                        .retry
                        .then(|| retry_delay(&failure, wait, attempt))
                        .flatten();
                    let Some(delay) = delay else {
                        return Err(failure);
                    };
                    // A long server cooldown remains visible rather than being
                    // shortened to fit the acquisition's remaining budget.
                    if delay >= self.deadline.saturating_duration_since(Instant::now()) {
                        return Err(failure);
                    }
                    pause(delay)?;
                }
            }
        }
        unreachable!("the third failure has no retry delay")
    }
}
