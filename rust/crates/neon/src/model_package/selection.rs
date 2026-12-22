//! Explicit, session-owned selection of already verified installed models.
//! Receipts are observations, not signatures. The native manager must
//! authenticate and re-read the exact target before applying a transition.
//! A manual path edit breaks the link to the previous managed generation.
use super::Receipt;
use std::path::{Path, PathBuf};

const STALE: &str = "Выбранная модель изменилась. Повторите проверку.";
const PREVIOUS: &str = "Предыдущая проверенная модель недоступна.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelChoice {
    root: PathBuf,
    receipt: Receipt,
}

impl ModelChoice {
    pub fn new(root: PathBuf, receipt: Receipt) -> Result<Self, &'static str> {
        if !root.is_absolute()
            || !receipt.installed
            || receipt.archive_sha256.is_some()
            || Path::new(&receipt.path) != root.join(receipt.engine.model_path())
        {
            return Err(STALE);
        }
        Ok(Self { root, receipt })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn receipt(&self) -> &Receipt {
        &self.receipt
    }

    fn matches_path(&self, path: Option<&Path>) -> bool {
        path == Some(Path::new(&self.receipt.path))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelHistory {
    active: Option<ModelChoice>,
    previous: Option<ModelChoice>,
}

impl ModelHistory {
    /// History belongs to the actual visible choice, not just an old receipt.
    pub fn for_path(&self, current: Option<&Path>) -> Self {
        if self
            .active
            .as_ref()
            .is_some_and(|a| a.matches_path(current))
        {
            self.clone()
        } else {
            Self::default()
        }
    }

    pub fn active(&self) -> Option<&ModelChoice> {
        self.active.as_ref()
    }

    pub fn previous(&self) -> Option<&ModelChoice> {
        self.previous.as_ref()
    }

    /// Validate the entire transition without mutating existing state.
    /// Selecting a different engine never treats the old engine as its
    /// rollback target. Selecting the same immutable generation is a no-op.
    pub fn choose(
        &self,
        current: Option<&Path>,
        proposed: ModelChoice,
        rollback: bool,
    ) -> Result<Self, &'static str> {
        let history = self.for_path(current);
        if rollback {
            if history.previous.as_ref() != Some(&proposed) {
                return Err(PREVIOUS);
            }
            return Ok(Self {
                active: Some(proposed),
                previous: history.active,
            });
        }
        let Some(active) = history.active else {
            return Ok(Self {
                active: Some(proposed),
                previous: None,
            });
        };
        if active.root == proposed.root {
            if active != proposed {
                return Err(STALE);
            }
            return Ok(Self {
                active: Some(active),
                previous: history.previous,
            });
        }
        let previous = (active.receipt.engine == proposed.receipt.engine).then_some(active);
        Ok(Self {
            active: Some(proposed),
            previous,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model_package::Engine;

    fn root(name: &str) -> PathBuf {
        std::env::current_dir().unwrap().join(name)
    }

    fn choice(name: &str, engine: Engine, sequence: u64) -> ModelChoice {
        let root = root(name);
        let receipt = Receipt {
            installed: true,
            engine,
            sequence,
            manifest: "a".repeat(64),
            files: 3,
            bytes: 244048,
            path: root.join(engine.model_path()).to_str().unwrap().into(),
            archive_sha256: None,
        };
        ModelChoice::new(root, receipt).unwrap()
    }

    #[test]
    fn exact_generation_switch_rollback_and_repeat_are_explicit() {
        let a = choice("first", Engine::BasicPitch, 1);
        let b = choice("second", Engine::BasicPitch, 2);
        let state = ModelHistory::default()
            .choose(None, a.clone(), false)
            .unwrap();
        assert!(state.previous().is_none());
        let ap = Path::new(&a.receipt.path);
        let bp = Path::new(&b.receipt.path);
        let state = state.choose(Some(ap), b.clone(), false).unwrap();
        assert_eq!(state.active(), Some(&b));
        assert_eq!(state.previous(), Some(&a));
        assert_eq!(state.choose(Some(bp), b.clone(), false).unwrap(), state);
        let rolled = state.choose(Some(bp), a.clone(), true).unwrap();
        assert_eq!(rolled.active(), Some(&a));
        assert_eq!(rolled.previous(), Some(&b));
        assert_eq!(rolled.choose(Some(ap), b.clone(), true).unwrap(), state);
    }

    #[test]
    fn stale_path_cross_engine_and_changed_identity_do_not_authorize_rollback() {
        let a = choice("a", Engine::BasicPitch, 1);
        let b = choice("b", Engine::BasicPitch, 2);
        let d = choice("d", Engine::Dettato, 1);
        let ap = Path::new(&a.receipt.path);
        let bp = Path::new(&b.receipt.path);
        let history = ModelHistory::default()
            .choose(None, a.clone(), false)
            .unwrap()
            .choose(Some(ap), b.clone(), false)
            .unwrap();
        let mut changed = a.clone();
        changed.receipt.manifest = "b".repeat(64);
        assert!(history.choose(Some(bp), changed, true).is_err());
        assert!(history.choose(None, a.clone(), true).is_err());
        assert!(
            history
                .choose(Some(bp), choice("b", Engine::BasicPitch, 3), false)
                .is_err()
        );
        assert!(
            history
                .choose(Some(bp), d, false)
                .unwrap()
                .previous()
                .is_none()
        );
        assert!(history.for_path(None).active().is_none());
        assert_eq!(history.previous(), Some(&a));
    }

    #[test]
    fn a_package_preview_or_mismatched_path_is_not_an_installed_choice() {
        let a = choice("a", Engine::BasicPitch, 1);
        let mut receipt = a.receipt.clone();
        receipt.installed = false;
        assert!(ModelChoice::new(a.root.clone(), receipt).is_err());
        assert!(ModelChoice::new(root("other"), a.receipt).is_err());
    }
}
