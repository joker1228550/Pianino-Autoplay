//! Cover and catalog policy over the shared checked HTTPS socket.
use super::{Kind, LIMIT, MAX_IMAGE, Result, address::Address, checked_transport, http};
use crate::releases::requests::USER_AGENT;
use std::{sync::atomic::AtomicBool, time::Instant};

pub(super) fn get(
    url: &Address,
    deadline: Instant,
    flag: &AtomicBool,
    kind: Kind,
) -> Result<http::Reply> {
    let (accept, limit) = match kind {
        Kind::Search => ("application/json", LIMIT),
        Kind::Page => ("text/html", LIMIT),
        Kind::Image => ("image/png, image/jpeg, image/gif, image/bmp", MAX_IMAGE),
        Kind::Catalog => ("application/json, text/html;q=0.9", 6 * 1024 * 1024),
        Kind::Sequence => ("application/octet-stream", 32 * 1024 * 1024),
    };
    checked_transport::get(url, deadline, flag, accept, limit, USER_AGENT)
}
