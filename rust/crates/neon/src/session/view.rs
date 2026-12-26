//! A displayed recovery choice belongs to one visit. Refresh may read a newer
//! session, but a retained action never silently adopts that newer choice.
use super::{Choice, Pin, Request, Store};
use crate::{
    library::Library,
    recovery::{self, Entry, preview::Preview},
};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Library,
    Versions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Continue,
    Draft,
    Refresh,
    Leave,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    pub action: Action,
    pub origin: Origin,
    owner: u64,
}

pub struct Pane {
    pub song: Option<Choice>,
    pub title: Option<String>,
    pub pin: Option<Pin>,
    pub entry: Option<Entry>,
    pub preview: Option<Preview>,
    pub focus: Action,
    pub message: String,
    pub error: bool,
    pub blocked: Option<String>,
    pub origin: Origin,
    directory: PathBuf,
    owner: u64,
}

fn next_owner() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
        value.checked_add(1)
    })
    .expect("recovery visit identity exhausted")
}

impl Pane {
    /// This is the same read/verify boundary for both entry points. Viewing
    /// does not publish a session, restore a document, or choose a transport.
    pub fn load(
        origin: Origin,
        directory: PathBuf,
        versions: Result<&recovery::Store, String>,
        blocked: Option<String>,
    ) -> Result<(Self, Store), String> {
        let library = Library::open(directory.clone())?;
        let store = Store::open(directory.clone())?;
        let song = Request::Latest.resolve(store.opened());
        let title = song
            .and_then(|choice| {
                library
                    .songs()
                    .iter()
                    .find(|row| row.id == choice.id && row.digest == choice.digest)
            })
            .map(|row| row.title.clone());
        let pin = store.draft();
        let mut entry = if let Some(pin) = pin {
            versions
                .as_ref()
                .map_err(|error| error.clone())?
                .list()?
                .into_iter()
                .find(|entry| entry.digest == pin.digest)
        } else {
            None
        };
        // A corrupt image can still be described as unavailable. It must
        // never leave an apparently usable Restore action or raw preview.
        let preview = entry.as_ref().map_or(Ok(None), |entry| {
            let bytes = versions
                .as_ref()
                .map_err(|error| error.clone())?
                .load(entry)?;
            Preview::read(&bytes).map_err(String::from)
        });
        let (preview, error) = match preview {
            Ok(preview) => (preview, None),
            Err(error) => {
                entry = None;
                (None, Some(error))
            }
        };
        let focus = if title.is_some() && blocked.is_none() {
            Action::Continue
        } else if entry.is_some() && blocked.is_none() {
            Action::Draft
        } else {
            Action::Refresh
        };
        let message = error
            .as_deref()
            .or(blocked.as_deref())
            .or_else(|| store.interrupted_notice())
            .unwrap_or("")
            .to_owned();
        Ok((
            Self {
                song,
                title,
                pin,
                entry,
                preview,
                focus,
                message,
                error: error.is_some(),
                blocked,
                origin,
                directory,
                owner: next_owner(),
            },
            store,
        ))
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn identity(&self) -> u64 {
        self.owner
    }

    pub fn access(&self, action: Action) -> Access {
        Access {
            action,
            origin: self.origin,
            owner: self.owner,
        }
    }

    pub fn accepts(&self, request: Access) -> bool {
        request.origin == self.origin && request.owner == self.owner
    }

    pub fn matches_session(&self, request: Access, directory: &Path, choice: Choice) -> bool {
        self.accepts(request)
            && request.action == Action::Continue
            && self.directory == directory
            && self.song == Some(choice)
    }

    pub fn enabled(&self, action: Action) -> bool {
        match action {
            Action::Continue => {
                self.blocked.is_none() && self.song.is_some() && self.title.is_some()
            }
            Action::Draft => self.blocked.is_none() && self.pin.is_some() && self.entry.is_some(),
            Action::Refresh | Action::Leave => true,
        }
    }

    pub fn back_label(&self) -> &'static str {
        match self.origin {
            Origin::Library => "К списку",
            Origin::Versions => "К версиям  Esc",
        }
    }

    pub fn notice(&mut self, text: impl Into<String>, error: bool) {
        self.message = text.into();
        self.error = error;
    }

    pub fn move_focus(&mut self, backwards: bool) {
        let order: Vec<_> = [
            Action::Continue,
            Action::Draft,
            Action::Leave,
            Action::Refresh,
        ]
        .into_iter()
        .filter(|action| self.enabled(*action))
        .collect();
        let at = order
            .iter()
            .position(|action| *action == self.focus)
            .unwrap_or(0);
        let step = if backwards { order.len() - 1 } else { 1 };
        self.focus = order[(at + step) % order.len()];
        self.notice(self.blocked.clone().unwrap_or_default(), false);
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
