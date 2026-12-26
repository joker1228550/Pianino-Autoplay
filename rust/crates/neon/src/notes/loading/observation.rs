//! Test-only observation of the real file reader. Observers are scoped to
//! unique fixture paths; production builds contain neither registry nor calls.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Stage {
    Read(usize),
    Decoding,
    Hashing,
}

type Observer = Arc<dyn Fn(Stage) + Send + Sync>;
type Registry = Mutex<HashMap<PathBuf, Observer>>;

fn registry() -> &'static Registry {
    static OBSERVERS: OnceLock<Registry> = OnceLock::new();
    OBSERVERS.get_or_init(Registry::default)
}

pub(crate) struct Guard {
    path: PathBuf,
    observer: Observer,
}

pub(crate) fn watch(path: &Path, observer: impl Fn(Stage) + Send + Sync + 'static) -> Guard {
    let observer: Observer = Arc::new(observer);
    assert!(
        registry()
            .lock()
            .unwrap()
            .insert(path.to_owned(), observer.clone())
            .is_none(),
        "fixture already observed"
    );
    Guard {
        path: path.to_owned(),
        observer,
    }
}

pub(super) fn record(path: &Path, stage: Stage) {
    let observer = registry().lock().unwrap().get(path).cloned();
    if let Some(observer) = observer {
        // A controlled read may wait for the caller's cancellation. Never
        // hold the global registry lock while invoking that observer.
        observer(stage);
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut entries = registry().lock().unwrap();
        if entries
            .get(&self.path)
            .is_some_and(|current| Arc::ptr_eq(current, &self.observer))
        {
            entries.remove(&self.path);
        }
    }
}
