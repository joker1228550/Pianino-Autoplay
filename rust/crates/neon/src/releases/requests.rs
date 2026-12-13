//! Transport-independent owner of the single MusicBrainz search slot.
//! Share one instance across the studio. Dispatch only immediately before
//! sending, on a monotonic clock. A worker always returns its completion.
use super::{Credit, Query, Search};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub const USER_AGENT: &str =
    "PianinoStudio/3.18.7 (+https://github.com/joker1228550/Pianino-Autoplay)";
pub const LIMIT: usize = 2 * 1024 * 1024;
pub const TIMEOUT: Duration = Duration::from_secs(8);
const SPACING: Duration = Duration::from_millis(1100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub id: u64,
    pub digest: [u8; 32],
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Timeout,
    Offline,
    Transport,
    Status(u16),
    Invalid(&'static str),
    Cancelled,
}

struct Lookup {
    target: Target,
    title: String,
    artist: String,
    album: String,
    url: String,
}
pub struct Request {
    lookup: Lookup,
    token: Arc<AtomicBool>,
    started: Instant,
}
pub struct Completion {
    token: Arc<AtomicBool>,
    started: Instant,
    target: Target,
    result: Result<Search, Error>,
    retry: Option<Duration>,
}

impl Request {
    pub fn url(&self) -> &str {
        &self.lookup.url
    }
    pub fn cancelled(&self) -> bool {
        self.token.load(Ordering::Acquire)
    }
    pub fn remaining(&self, now: Instant) -> Duration {
        TIMEOUT.saturating_sub(now.saturating_duration_since(self.started))
    }
    fn done(self, result: Result<Search, Error>, retry: Option<Duration>) -> Completion {
        Completion {
            token: self.token,
            started: self.started,
            target: self.lookup.target,
            result,
            retry,
        }
    }
    // Interpret a bounded body on the worker. A Retry-After interval belongs
    // to the service even if the user has since switched songs.
    pub fn response(self, status: u16, body: &[u8], retry: Option<Duration>) -> Completion {
        if status != 200 {
            return self.done(
                Err(Error::Status(status)),
                if matches!(status, 429 | 503) {
                    retry
                } else {
                    None
                },
            );
        }
        if self.cancelled() {
            return self.done(Err(Error::Cancelled), None);
        }
        let q = Query {
            title: &self.lookup.title,
            artist: Credit::Performer(&self.lookup.artist),
            album: &self.lookup.album,
        };
        let result = q.decide(body).map_err(Error::Invalid);
        self.done(result, None)
    }
    pub fn failed(self, reason: Error) -> Completion {
        self.done(Err(reason), None)
    }
}

#[derive(Default)]
pub struct Dispatcher {
    offline: bool,
    pending: Option<Lookup>,
    running: Option<Arc<AtomicBool>>,
    cooldown: Option<(Instant, Duration)>,
}
impl Dispatcher {
    #[cfg(test)]
    pub fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
        if offline {
            self.cancel();
        }
    }
    // Also used on close, hide, manual selection and invalid query edits.
    pub fn cancel(&mut self) {
        self.pending = None;
        if let Some(t) = &self.running {
            t.store(true, Ordering::Release);
        }
    }
    pub fn replace(&mut self, target: Target, q: Query<'_>) -> Result<(), Error> {
        self.cancel();
        if self.offline {
            return Err(Error::Offline);
        }
        let [title, artist, album] = q.fields().map_err(Error::Invalid)?;
        self.pending = Some(Lookup {
            target,
            title: title.to_owned(),
            artist: artist.to_owned(),
            album: album.to_owned(),
            url: q.url().map_err(Error::Invalid)?,
        });
        Ok(())
    }
    pub fn wait(&self, now: Instant) -> Duration {
        self.cooldown.map_or(Duration::ZERO, |(start, delay)| {
            delay.saturating_sub(now.saturating_duration_since(start))
        })
    }
    pub fn dispatch(&mut self, now: Instant) -> Option<Request> {
        if self.offline || self.running.is_some() || !self.wait(now).is_zero() {
            return None;
        }
        let lookup = self.pending.take()?;
        let token = Arc::new(AtomicBool::new(false));
        self.running = Some(Arc::clone(&token));
        self.cooldown = Some((now, SPACING));
        Some(Request {
            lookup,
            token,
            started: now,
        })
    }
    pub fn receive(
        &mut self,
        now: Instant,
        current: Target,
        done: Completion,
    ) -> Option<Result<Search, Error>> {
        if !self
            .running
            .as_ref()
            .is_some_and(|t| Arc::ptr_eq(t, &done.token))
        {
            return None;
        }
        self.running = None;
        if let Some(delay) = done.retry
            && delay > self.wait(now)
        {
            self.cooldown = Some((now, delay));
        }
        if self.offline || done.token.load(Ordering::Acquire) || current != done.target {
            return None;
        }
        if now.saturating_duration_since(done.started) >= TIMEOUT {
            return Some(Err(Error::Timeout));
        }
        Some(done.result)
    }
}
impl Drop for Dispatcher {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::super::Decision;
    use super::*;
    const A: Target = Target {
        id: 1,
        digest: [1; 32],
    };
    const B: Target = Target {
        id: 2,
        digest: [2; 32],
    };
    const Q: Query<'static> = Query {
        title: "One",
        artist: Credit::Uploader("private"),
        album: "",
    };
    const EMPTY: &[u8] = br#"{"count":0,"recordings":[]}"#;
    #[test]
    fn cooldown_is_global_even_across_cancellation_and_overwritten_queries() {
        let mut d = Dispatcher::default();
        let t = Instant::now();
        d.replace(A, Q).unwrap();
        let r = d.dispatch(t).unwrap();
        assert!(!r.url().contains("private"));
        for i in 0..10000 {
            d.replace(
                B,
                Query {
                    title: &format!("Song {i}"),
                    ..Q
                },
            )
            .unwrap();
        }
        assert!(r.cancelled());
        assert!(d.dispatch(t + SPACING).is_none());
        let done = r.response(200, b"invalid", None);
        assert!(d.receive(t, A, done).is_none());
        assert!(d.dispatch(t + Duration::from_millis(1099)).is_none());
        let r = d.dispatch(t + SPACING).unwrap();
        assert!(r.url().contains("Song%209999"));
        let done = r.response(200, EMPTY, None);
        assert_eq!(
            d.receive(t + SPACING, B, done).unwrap().unwrap().decision,
            Decision::Empty
        );
        assert!(d.dispatch(t + SPACING * 2).is_none());
    }
    #[test]
    fn cancelled_request_can_extend_cooldown_and_does_not_trigger_a_retry() {
        let t = Instant::now();
        for status in [429, 503] {
            let mut d = Dispatcher::default();
            d.replace(A, Q).unwrap();
            let r = d.dispatch(t).unwrap();
            d.replace(B, Q).unwrap();
            let delay = Duration::from_secs(90);
            let done = r.response(status, b"", Some(delay));
            assert!(d.receive(t, B, done).is_none());
            assert_eq!(d.wait(t + SPACING), delay - SPACING);
            assert!(d.dispatch(t + delay - Duration::from_millis(1)).is_none());
            let r = d.dispatch(t + delay).unwrap();
            assert_eq!(
                d.receive(t + delay, B, r.response(404, EMPTY, None)),
                Some(Err(Error::Status(404)))
            );
            assert!(d.dispatch(t + delay * 2).is_none());
        }
    }
    #[test]
    fn late_replies_are_bound_to_target_content_and_the_specific_request() {
        for target in [
            A,
            B,
            Target {
                digest: [8; 32],
                ..A
            },
        ] {
            let t = Instant::now();
            let mut d = Dispatcher::default();
            d.replace(A, Q).unwrap();
            let done = d.dispatch(t).unwrap().response(200, EMPTY, None);
            if target == A {
                d.replace(A, Q).unwrap();
            }
            assert!(d.receive(t, target, done).is_none());
        }
    }
    #[test]
    fn timeout_offline_close_and_invalid_edit_leave_no_late_work() {
        let mut d = Dispatcher::default();
        let t = Instant::now();
        d.replace(A, Q).unwrap();
        let r = d.dispatch(t).unwrap();
        assert_eq!(r.remaining(t + TIMEOUT), Duration::ZERO);
        assert_eq!(
            d.receive(t + TIMEOUT, A, r.response(200, EMPTY, None)),
            Some(Err(Error::Timeout))
        );
        d.replace(B, Q).unwrap();
        d.set_offline(true);
        assert_eq!(d.replace(A, Q), Err(Error::Offline));
        d.set_offline(false);
        assert!(d.dispatch(t + TIMEOUT).is_none());
        d.replace(A, Q).unwrap();
        let r = d.dispatch(t + TIMEOUT).unwrap();
        assert!(d.replace(B, Query { title: "", ..Q }).is_err());
        assert!(r.cancelled());
        assert!(
            d.receive(t + TIMEOUT, A, r.failed(Error::Transport))
                .is_none()
        );
        assert!(d.dispatch(t + TIMEOUT * 2).is_none());
        d.replace(A, Q).unwrap();
        let r = d.dispatch(t + TIMEOUT * 2).unwrap();
        drop(d);
        assert!(r.cancelled());
    }
}
