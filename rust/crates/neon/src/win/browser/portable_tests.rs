//! The real URL and bounded message codecs also run on non-Windows CI. This
//! contains no COM/runtime substitute and makes no claim about browser output.
#![allow(dead_code)]

#[path = "cache_policy.rs"]
mod cache_policy;
#[path = "capture.rs"]
mod capture;
#[path = "policy.rs"]
mod policy;
#[path = "process.rs"]
mod process;
