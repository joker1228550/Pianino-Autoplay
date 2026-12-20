//! Current and historical stock transfers are explicit separate choices.
//! The ordinary companion reads the package-owned pin beside its executable.
use super::*;

const BAD_CURRENT: &str =
    "Не удалось подтвердить актуальный комплект. Повторите проверку источника.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Receipt {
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
        if lines.len() != 9 || lines[0] != "PNCURRENT1" || lines[8] != "END PNCURRENT1" {
            return Err(BAD_CURRENT.into());
        }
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
        let bytes = count(lines[6], "bytes=", 256 * 1024 * 1024)?;
        if tracks == 0 || bytes == 0 {
            return Err(BAD_CURRENT.into());
        }
        Ok(Self {
            manifest: hash(lines[1], "manifest_sha256=")?,
            archive: hash(lines[2], "archive_sha256=")?,
            tracks,
            originals: count(lines[4], "originals=", tracks)?,
            covers: count(lines[5], "covers=", tracks)?,
            bytes,
            published: match lines[7] {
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
            self.detail =
                "PianinoCurrent · Откройте current.pianino.zip через «Моя музыка → Импорт».".into();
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
}
