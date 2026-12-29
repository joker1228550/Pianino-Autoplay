//! Summary history and explicitly saved reviews have separate bounded
//! publishers, but share one application-close decision and error surface.
use super::reviews;
use crate::session::attempts::work as attempts;

pub(crate) fn writes_busy() -> bool {
    attempts::writes_busy() || reviews::writes_busy()
}

pub(crate) fn write_failure_pending() -> bool {
    attempts::write_failure_pending() || reviews::write_failure_pending()
}

pub(crate) fn take_write_failure() -> Option<String> {
    let history = attempts::take_write_failure();
    let review = reviews::take_write_failure();
    if history.is_some() || review.is_some() {
        // A later success from the other publisher cannot turn a surfaced
        // failure into an automatic exit. Only a new explicit close may do so.
        cancel_close_request();
    }
    match (history, review) {
        (Some(history), Some(review)) => Some(format!("{history}\n{review}")),
        (Some(error), None) | (None, Some(error)) => Some(error),
        (None, None) => None,
    }
}

pub(crate) fn close_pending() -> bool {
    attempts::close_pending() || reviews::close_pending()
}

pub(crate) fn close_guard() -> bool {
    // Both owners must retain this intent even if the first is still busy.
    let history = attempts::close_guard();
    let review = reviews::close_guard();
    if write_failure_pending() {
        cancel_close_request();
    }
    history && review
}

pub(crate) fn cancel_close_request() {
    attempts::cancel_close_request();
    reviews::cancel_close_request();
}

pub(crate) fn take_close_ready() -> bool {
    // Consuming either completion re-runs every close guard at the outer
    // message-pump boundary. If its peer is busy, that peer keeps the intent.
    let history = attempts::take_close_ready();
    let review = reviews::take_close_ready();
    if write_failure_pending() {
        cancel_close_request();
        false
    } else {
        history || review
    }
}

pub(crate) fn drain_writes_on_shutdown() {
    attempts::drain_writes_on_shutdown();
    reviews::drain_writes_on_shutdown();
}
