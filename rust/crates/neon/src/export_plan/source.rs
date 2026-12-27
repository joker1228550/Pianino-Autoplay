//! Contextual E07 copies use the retained source, never a fetched provider page.
use super::{Failure, Project};
use pianino_neon::catalog::SourceId;
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) use crate::notes::archive::SourceKind;
impl SourceKind {
    pub(crate) fn bytes(self, project: &Project, cancel: &AtomicBool) -> Result<Vec<u8>, Failure> {
        let changed = || {
            Failure::Fault("Тип исходного материала изменился. Вернитесь к событиям и выберите точную копию заново.".into())
        };
        if cancel.load(Ordering::Acquire) {
            return Err(Failure::Cancelled);
        }
        let original = crate::catalog_project::original(project).map_err(Failure::Fault)?;
        let bytes = if let Some(source) = original {
            match (self, source.provider) {
                (Self::Sequence, SourceId::OnlineSequencer) => {
                    // The digest binds the bytes; the actual parser still has
                    // to accept their format before we call the copy valid.
                    pianino_neon::catalog_sequence::decode(source.bytes.clone(), cancel).map_err(
                        |error| {
                            if error == pianino_neon::catalog_sequence::Error::Cancelled {
                                Failure::Cancelled
                            } else {
                                Failure::Fault(format!("Встроенный .sequence повреждён: {error}"))
                            }
                        },
                    )?;
                }
                (Self::Html, SourceId::VirtualPiano) => {
                    crate::catalog_virtual_fetch::parse(
                        source.bytes.clone(),
                        &source.url,
                        &source.url,
                        cancel,
                    )
                    .map_err(|error| {
                        if error == crate::catalog_virtual_fetch::CANCELLED {
                            Failure::Cancelled
                        } else {
                            Failure::Fault(format!("Встроенная страница HTML повреждена: {error}"))
                        }
                    })?;
                }
                _ => return Err(changed()),
            }
            source.bytes.to_vec()
        } else {
            if project.sheet().is_none() || !matches!(self, Self::Autoplay | Self::Text) {
                return Err(changed());
            }
            // Project has already validated these exact original bytes. BOM,
            // encoding, whitespace and line endings are not normalised.
            project.bytes().to_vec()
        };
        if cancel.load(Ordering::Acquire) {
            return Err(Failure::Cancelled);
        }
        Ok(bytes)
    }
}
