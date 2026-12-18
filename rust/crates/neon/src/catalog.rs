//! T16 catalog domain. The directory is the pinned 3.18.7 source registry;
//! opening or filtering it never starts a transfer or changes the studio.
pub mod browse;
pub mod history;
pub mod query;
pub mod sources;

pub use browse::{Failure, Item, Metadata, Page, Session};
#[cfg(windows)]
pub use browse::{Request, View};
pub use history::{History, Store};
pub use query::Query;
#[cfg(windows)]
pub use sources::Source;
pub use sources::{Format, SOURCES, SourceId};

#[cfg(test)]
mod tests;
