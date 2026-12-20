//! Current and historical stock transfers are explicit separate choices.
//! The ordinary companion reads the package-owned pin beside its executable.
use super::*;

const BAD_CURRENT: &str =
    "Не удалось подтвердить актуальный комплект. Повторите проверку источника.";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Personal {
    trash: usize,
    missing_automatic: usize,
    metadata_files: usize,
    manifest: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Receipt {
    personal: Option<Personal>,
    manifest: String,
    archive: String,
    tracks: usize,
    originals: usize,
    covers: usize,
    bytes: usize,
    published: bool,
}
impl Receipt {
    fn parse(text: &str) -> Result<Self, String> {
        if text.len() > 2_048 {
            return Err(BAD_CURRENT.into());
        }
        let lines: Vec<_> = text.lines().collect();
        let personal = match lines.as_slice() {
            ["PNCURRENT1", .., "END PNCURRENT1"] if lines.len() == 9 => false,
            ["PNCURRENT2", .., "END PNCURRENT2"] if lines.len() == 13 => true,
            _ => return Err(BAD_CURRENT.into()),
        };
        let hash = |line: &str, name: &str| -> Result<String, String> {
            let value = line.strip_prefix(name).ok_or(BAD_CURRENT)?;
            if value.len() != 64
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            {
                return Err(BAD_CURRENT.into());
            }
            Ok(value.into())
        };
        let count = |line: &str, name: &str, max: usize| -> Result<usize, String> {
            let value = line.strip_prefix(name).ok_or(BAD_CURRENT)?;
            if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(BAD_CURRENT.into());
            }
            value
                .parse()
                .ok()
                .filter(|value| *value <= max)
                .ok_or_else(|| BAD_CURRENT.into())
        };
        let tracks = count(lines[3], "tracks=", 1_024)?;
        let at = if personal { 10 } else { 6 };
        let bytes = count(lines[at], "bytes=", 256 * 1024 * 1024)?;
        if tracks == 0 || bytes == 0 {
            return Err(BAD_CURRENT.into());
        }
        Ok(Self {
            personal: if personal {
                Some(Personal {
                    trash: count(lines[6], "trash=", 10_000)?,
                    missing_automatic: count(lines[7], "optional_auto_missing=", tracks)?,
                    metadata_files: count(lines[8], "metadata_files=", 20_000)?,
                    manifest: hash(lines[9], "package_manifest_sha256=")?,
                })
            } else {
                None
            },
            manifest: hash(lines[1], "manifest_sha256=")?,
            archive: hash(lines[2], "archive_sha256=")?,
            tracks,
            originals: count(lines[4], "originals=", tracks)?,
            covers: count(lines[5], "covers=", tracks)?,
            bytes,
            published: match lines[at + 1] {
                "published=false" => false,
                "published=true" => true,
                _ => return Err(BAD_CURRENT.into()),
            },
        })
    }
}

impl Panel {
    pub(super) fn start_current(&mut self, hwnd: Handle) -> Result<(), String> {
        let from = self.from.as_ref().ok_or("Выберите папку поставки Full.")?;
        let to = self
            .to
            .as_ref()
            .ok_or("Выберите папку для отдельного комплекта.")?;
        let args = if let Some(preview) = &self.current_plan {
            vec![
                "--import-current-bundle".into(),
                from.clone().into_os_string(),
                to.join("PianinoCurrent").into_os_string(),
                preview.manifest.clone().into(),
            ]
        } else {
            vec![
                "--preview-current-bundle".into(),
                from.clone().into_os_string(),
            ]
        };
        self.submit(hwnd, args)
    }

    pub(super) fn finish_current(&mut self, text: &str) -> Result<(), String> {
        let actual = Receipt::parse(text)?;
        if let Some(mut expected) = self.current_plan.clone() {
            expected.published = true;
            if actual != expected {
                return Err(BAD_CURRENT.into());
            }
            self.current_plan = None;
            self.plan = None;
            self.done = true;
            self.note = format!(
                "Скопировано партий: {}. Активная библиотека не изменена.",
                actual.tracks
            );
            self.detail = if let Some(personal) = &actual.personal {
                self.note = format!(
                    "Скопировано партий: {} · сохранено в прежней корзине: {}.",
                    actual.tracks, personal.trash
                );
                "PianinoCurrent · Распакуйте current.pianino.zip и выберите папку через «Моя музыка → Готовый комплект».".into()
            } else {
                "PianinoCurrent · Откройте current.pianino.zip через «Моя музыка → Импорт».".into()
            };
        } else {
            if actual.published {
                return Err(BAD_CURRENT.into());
            }
            self.plan = Some(actual.manifest.clone());
            self.note = "Комплект проверен. Создать отдельную копию в выбранной папке?".into();
            self.detail = format!(
                "Партий: {} · оригиналов MIDI: {} · обложек: {} · {:.2} МиБ",
                actual.tracks,
                actual.originals,
                actual.covers,
                actual.bytes as f64 / (1024. * 1024.)
            );
            if let Some(personal) = &actual.personal {
                self.detail = format!(
                    "Активных: {} · в прежней корзине: {} · файлов метаданных: {} · {:.2} МиБ",
                    actual.tracks,
                    personal.trash,
                    personal.metadata_files,
                    actual.bytes as f64 / (1024. * 1024.)
                );
            }
            self.current_plan = Some(actual);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt(published: bool) -> String {
        format!(
            "PNCURRENT1\nmanifest_sha256={}\narchive_sha256={}\ntracks=2\noriginals=1\ncovers=1\nbytes=12000\npublished={published}\nEND PNCURRENT1\n",
            "a".repeat(64),
            "b".repeat(64)
        )
    }

    #[test]
    fn current_transfer_requires_matching_preview_before_publication_receipt() {
        let mut panel = Panel {
            tab: 1,
            current_stock: true,
            ..Default::default()
        };
        assert!(panel.finish_current(&receipt(true)).is_err());
        assert!(panel.current_plan.is_none() && !panel.done);
        panel.finish_current(&receipt(false)).unwrap();
        assert!(panel.ready() && !panel.done);
        assert!(
            panel
                .finish_current(&receipt(true).replace("tracks=2", "tracks=3"))
                .is_err()
        );
        assert!(panel.current_plan.is_some() && !panel.done);
        panel.finish_current(&receipt(true)).unwrap();
        assert!(panel.done && !panel.ready());
        assert!(panel.current_plan.is_none());
    }

    #[test]
    fn historical_mode_and_reset_do_not_reuse_current_bundle_authority() {
        let mut panel = Panel {
            tab: 1,
            current_stock: true,
            ..Default::default()
        };
        assert!(panel.visible(13) && panel.visible(14));
        assert_eq!(panel.id(13), "import.stock.current");
        assert_eq!(panel.id(14), "import.stock.historical");
        panel.finish_current(&receipt(false)).unwrap();
        panel.reset();
        panel.current_stock = false;
        assert!(!panel.ready() && panel.current_plan.is_none());
        for invalid in [
            receipt(false).replace("originals=1", "originals=3"),
            receipt(false) + "extra\n",
            receipt(false).replace("published=false", "published=1"),
        ] {
            assert!(Receipt::parse(&invalid).is_err());
        }
    }

    #[test]
    fn personal_current_receipt_preserves_trash_scope_and_requires_matching_confirmation() {
        let text = format!(
            "PNCURRENT2\nmanifest_sha256={}\narchive_sha256={}\ntracks=1\noriginals=0\ncovers=0\ntrash=2\noptional_auto_missing=1\nmetadata_files=2\npackage_manifest_sha256={}\nbytes=12000\npublished=false\nEND PNCURRENT2\n",
            "a".repeat(64),
            "b".repeat(64),
            "c".repeat(64),
        );
        let mut panel = Panel {
            tab: 1,
            current_stock: true,
            ..Default::default()
        };
        panel.finish_current(&text).unwrap();
        assert!(panel.detail.contains("прежней корзине: 2"));
        let changed = text
            .replace("trash=2", "trash=1")
            .replace("published=false", "published=true");
        assert!(panel.finish_current(&changed).is_err());
        assert!(panel.current_plan.is_some() && !panel.done);
        panel
            .finish_current(&text.replace("published=false", "published=true"))
            .unwrap();
        assert!(panel.done && panel.detail.contains("Готовый комплект"));
        for invalid in [
            text.replace("trash=2", "trash=10001"),
            text.replace("optional_auto_missing=1", "optional_auto_missing=2"),
            text.replace("metadata_files=2", "metadata_files=20001"),
            text.replace("PNCURRENT2", "PNCURRENT1"),
            text + "extra\n",
        ] {
            assert!(Receipt::parse(&invalid).is_err());
        }
    }
}
