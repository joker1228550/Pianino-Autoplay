//! A bounded, read-only excerpt of an already verified recovery image.
//! The complete raw draft stays in its ordinary project envelope. Previewing
//! never compiles text, changes its selection, or adopts a working path.
use pianino_midi::project_file::{
    self,
    pending::{self, Kind, Operation},
    writing,
};

pub const MAX_CHARS: usize = 160;
const SCAN_CHARS: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub text: String,
    pub bytes: usize,
    pub independent: bool,
    pub truncated: bool,
    pub legacy_pauses: Option<usize>,
    pub pending: Option<Kind>,
}

impl Preview {
    pub fn read(bytes: &[u8]) -> Result<Option<Self>, &'static str> {
        if let Some(doc) = pending::open(bytes)? {
            let detail = match &doc.state.operation {
                Operation::Note { edit, linked, .. } => format!(
                    "Нота {}:{} · смещение {:+} · перенос {:+} · связанные голоса: {}. Основа ещё не изменена.",
                    doc.state.cursor.track,
                    doc.state.cursor.ordinal,
                    edit.offset,
                    edit.transpose,
                    if *linked { "да" } else { "нет" },
                ),
                Operation::Batch { edit, selected, .. } => format!(
                    "Выбрано нот: {} · сила {:+} · длина {:+} · смещение {:+} · перенос {:+}. Основа ещё не изменена.",
                    selected.len(),
                    edit.velocity,
                    edit.length,
                    edit.offset,
                    edit.transpose,
                ),
                Operation::Tracks { layer, plan, .. } => format!(
                    "Слой {} · выключено дорожек: {} · переносов: {} · сохранённых вариантов: {}. Микс ещё не применён.",
                    layer,
                    plan.current.muted.len(),
                    plan.current.octaves.len(),
                    plan.slots.iter().flatten().count(),
                ),
            };
            let truncated = detail.chars().count() > MAX_CHARS;
            let text = if truncated {
                detail
                    .chars()
                    .take(MAX_CHARS - 1)
                    .chain(std::iter::once('…'))
                    .collect()
            } else {
                detail
            };
            return Ok(Some(Self {
                text,
                bytes: bytes.len(),
                independent: false,
                truncated,
                legacy_pauses: None,
                pending: Some(doc.state.operation.kind()),
            }));
        }
        if let Some((draft, _)) = writing::open_loose(bytes)? {
            return Ok(Some(Self::new(&draft, true)));
        }
        if let Some(envelope) = writing::open(bytes)? {
            return Ok(Some(Self::new(&envelope.draft, false)));
        }
        // An ordinary snapshot has no raw text, but still must be a valid
        // Pianino image before the recovery choice is offered as available.
        project_file::decode_layers(bytes)?;
        Ok(None)
    }

    pub fn summary(&self) -> String {
        if let Some(kind) = self.pending {
            return format!(
                "{} · применённая основа сохранена · требуется явное действие",
                match kind {
                    Kind::Note => "Неприменённая правка ноты",
                    Kind::Batch => "Неприменённая групповая правка",
                    Kind::Tracks => "Неприменённый микс дорожек",
                }
            );
        }
        format!(
            "{} · {} байт · {}{}",
            if self.independent {
                "Отдельный текстовый черновик"
            } else {
                "Черновик с исходной партией"
            },
            self.bytes,
            if self.truncated {
                "показано начало текста"
            } else {
                "просмотр без изменений"
            },
            self.legacy_pauses.map_or_else(String::new, |count| format!(
                " · старая запись, пауз: {count}"
            )),
        )
    }

    fn new(draft: &writing::Draft, independent: bool) -> Self {
        let text = &draft.text;
        let mut snippet = String::new();
        let mut count = 0;
        let mut pending_space = false;
        let mut truncated = false;
        let mut input = text.chars();
        for scanned in 0..=SCAN_CHARS {
            let Some(character) = input.next() else {
                break;
            };
            if scanned == SCAN_CHARS {
                truncated = true;
                break;
            }
            // Collapse line/paragraph boundaries and control characters. Keep
            // emoji joiners and combining characters, but never let directional
            // formatting change the surrounding product label.
            if character.is_whitespace()
                || character.is_control()
                || matches!(character, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            {
                pending_space = !snippet.is_empty();
                continue;
            }
            let needed = 1 + usize::from(pending_space);
            if count + needed > MAX_CHARS - 1 {
                truncated = true;
                break;
            }
            if pending_space {
                snippet.push(' ');
                count += 1;
            }
            snippet.push(character);
            count += 1;
            pending_space = false;
        }
        if truncated {
            snippet.push('…');
        } else if snippet.is_empty() {
            snippet.push_str("Пустой черновик");
        }
        Self {
            text: snippet,
            bytes: text.len(),
            independent,
            truncated,
            legacy_pauses: match &draft.dialect {
                writing::Dialect::StudioV1 => None,
                writing::Dialect::LegacyTextV1(rules) => Some(rules.delays.len()),
            },
            pending: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loose(text: &str) -> Vec<u8> {
        writing::encode_loose(&writing::Draft {
            text: text.into(),
            caret: text.len(),
            anchor: text.len(),
            top: 0,
            resume: true,
            dialect: writing::Dialect::StudioV1,
        })
        .unwrap()
    }

    #[test]
    fn preview_keeps_raw_unicode_draft_and_selection_untouched() {
        let text = "; Тема 🎹 café 日本語\r\n[tu\t\u{202e} q\u{2069}\0";
        let original = loose(text);
        let shown = Preview::read(&original).unwrap().unwrap();
        assert_eq!(shown.text, "; Тема 🎹 café 日本語 [tu q");
        assert_eq!(shown.bytes, text.len());
        assert!(shown.independent && !shown.truncated);
        assert_eq!(original, loose(text));
        let recovered = writing::open_loose(&original).unwrap().unwrap().0;
        assert_eq!(recovered.text, text);
        assert_eq!(
            (recovered.anchor, recovered.caret),
            (text.len(), text.len())
        );
    }

    #[test]
    fn long_lines_whitespace_and_multibyte_boundaries_have_a_bounded_excerpt() {
        for text in [
            "🎹".repeat(SCAN_CHARS * 2),
            " ".repeat(SCAN_CHARS * 2) + "[tu",
            "e\u{301}👩\u{200d}🎤 ".repeat(SCAN_CHARS),
            "\u{202e}".repeat(SCAN_CHARS * 2),
        ] {
            let shown = Preview::read(&loose(&text)).unwrap().unwrap();
            assert!(shown.truncated);
            assert!(shown.text.chars().count() <= MAX_CHARS);
            assert!(shown.text.ends_with('…'));
            assert_eq!(shown.bytes, text.len());
            assert!(!shown.text.chars().any(char::is_control));
        }
        let limit = "я".repeat(MAX_CHARS - 1);
        assert_eq!(Preview::read(&loose(&limit)).unwrap().unwrap().text, limit);
        assert!(!Preview::read(&loose(&limit)).unwrap().unwrap().truncated);
        assert!(
            Preview::read(&loose(&(limit + "🎹")))
                .unwrap()
                .unwrap()
                .truncated
        );
        assert_eq!(
            Preview::read(&loose("")).unwrap().unwrap().text,
            "Пустой черновик"
        );
    }

    #[test]
    fn checksum_and_container_errors_are_not_presented_as_valid_previews() {
        let mut bytes = loose("[tu");
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        assert!(Preview::read(&bytes).is_err());
        assert!(Preview::read(b"PNPROJ06").is_err());
        assert!(Preview::read(b"PNPROJ05").is_err());
        assert!(Preview::read(b"ordinary project without text").is_err());
        let midi = include_bytes!("../../../../fixtures/neon-etude.mid");
        let project = pianino_midi::Project::open(midi).unwrap();
        let image = project_file::encode_layers(&project, [None, None], 0, "Этюд.mid").unwrap();
        assert_eq!(Preview::read(&image).unwrap(), None);
    }
}
