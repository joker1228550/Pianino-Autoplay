//! A bounded local filename filter. Selection follows the audio source,
//! never an old row number or the song that first contributed its record.
//! Browsing and editing the query do not read audio or write bindings.
use super::binding::Binding;
use std::ops::Range;

pub const MAX_QUERY_UNITS: usize = 200;

#[derive(Clone, Default)]
pub struct View {
    query: String,
    caret: usize,
    anchor: usize,
    surrogate: Option<u16>,
    rows: Vec<usize>,
    current: Option<usize>,
    source: Option<Binding>,
}

impl View {
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub fn rows(&self) -> &[usize] {
        &self.rows
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    pub fn position(&self) -> Option<usize> {
        self.rows
            .iter()
            .position(|index| Some(*index) == self.current)
    }

    pub fn selected<'a>(&self, tracks: &'a [Binding]) -> Option<&'a Binding> {
        self.current
            .and_then(|index| tracks.get(index))
            .filter(|track| {
                self.source
                    .as_ref()
                    .is_some_and(|source| source.same_audio_source(track))
            })
    }

    /// Reconcile only after a complete successful catalog read. Retaining
    /// this view during an in-flight refresh also preserves it on Cancel.
    pub fn refresh(&mut self, tracks: &[Binding]) {
        let words: Vec<_> = self
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        self.rows = tracks
            .iter()
            .enumerate()
            .filter_map(|(index, track)| {
                let name = track.path().file_name()?.to_string_lossy().to_lowercase();
                words
                    .iter()
                    .all(|word| name.contains(word))
                    .then_some(index)
            })
            .collect();
        self.current = self
            .rows
            .iter()
            .copied()
            .find(|index| {
                self.source
                    .as_ref()
                    .is_some_and(|source| source.same_audio_source(&tracks[*index]))
            })
            .or_else(|| self.rows.first().copied());
        if let Some(index) = self.current {
            self.source = Some(tracks[index].clone());
        }
    }

    pub fn select(&mut self, index: usize, tracks: &[Binding]) -> bool {
        if !self.rows.contains(&index) || index >= tracks.len() || self.current == Some(index) {
            return false;
        }
        self.current = Some(index);
        self.source = Some(tracks[index].clone());
        true
    }

    pub fn neighbour(&self, previous: bool) -> Option<usize> {
        let position = self.position()?;
        let count = self.rows.len();
        self.rows
            .get((position + if previous { count - 1 } else { 1 }) % count)
            .copied()
    }

    pub fn set_query(&mut self, value: &str, tracks: &[Binding]) -> Result<bool, &'static str> {
        if value.chars().any(char::is_control) || value.encode_utf16().count() > MAX_QUERY_UNITS {
            return Err("Введите название в одну строку, не длиннее 200 знаков.");
        }
        let changed = self.query != value;
        self.query = value.into();
        self.caret = self.query.len();
        self.anchor = self.caret;
        self.surrogate = None;
        if changed {
            self.refresh(tracks);
        }
        Ok(changed)
    }

    pub fn insert(&mut self, text: &str, tracks: &[Binding]) -> Result<bool, &'static str> {
        if text.chars().any(char::is_control) {
            return Err("Поиск не поддерживает управляющие символы.");
        }
        let range = self.selection();
        let mut next = self.query.clone();
        next.replace_range(range.clone(), text);
        let changed = self.set_query(&next, tracks)?;
        self.caret = range.start + text.len();
        self.anchor = self.caret;
        Ok(changed)
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.query.len();
        self.surrogate = None;
    }

    pub fn reset_composition(&mut self) {
        self.surrogate = None;
    }

    /// Win32 UTF-16 input can arrive as separate surrogate units. Invalid
    /// pairs and control characters cannot become query content.
    pub fn char_unit(&mut self, unit: u16, tracks: &[Binding]) -> Result<bool, &'static str> {
        let previous = self.surrogate.take();
        let character = match unit {
            0xd800..=0xdbff => {
                self.surrogate = Some(unit);
                return Ok(false);
            }
            0xdc00..=0xdfff => {
                previous.and_then(|high| char::decode_utf16([high, unit]).next()?.ok())
            }
            _ => char::from_u32(u32::from(unit)),
        };
        match character.filter(|c| !c.is_control()) {
            Some(character) => self.insert(&character.to_string(), tracks),
            None => Ok(false),
        }
    }

    /// Editing keys use UTF-8 boundaries; plain navigation never changes
    /// the filter or selection authority of an existing audio row.
    pub fn key(&mut self, key: usize, shift: bool, tracks: &[Binding]) -> bool {
        self.surrogate = None;
        let left = |text: &str, at: usize| {
            text[..at]
                .char_indices()
                .next_back()
                .map_or(0, |(at, _)| at)
        };
        let right =
            |text: &str, at: usize| text[at..].chars().next().map_or(at, |c| at + c.len_utf8());
        let selection = self.selection();
        if matches!(key, 8 | 46) {
            if selection.is_empty() {
                if key == 8 {
                    self.anchor = left(&self.query, self.caret);
                } else {
                    self.anchor = right(&self.query, self.caret);
                }
            }
            return self.insert("", tracks).unwrap_or(false);
        }
        self.caret = match key {
            0x24 => 0,
            0x23 => self.query.len(),
            0x25 if !shift && !selection.is_empty() => selection.start,
            0x27 if !shift && !selection.is_empty() => selection.end,
            0x25 => left(&self.query, self.caret),
            0x27 => right(&self.query, self.caret),
            _ => return false,
        };
        if !shift {
            self.anchor = self.caret;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::{
        binding::{Settings, SongIdentity, Store},
        test_fs::TestDir,
    };
    use std::sync::atomic::AtomicBool;

    fn track(directory: &TestDir, id: u64, name: &str, bytes: &[u8]) -> Binding {
        let path = directory.file(name, bytes);
        Binding::attach(
            SongIdentity {
                id,
                digest: [id as u8; 32],
            },
            path,
            Settings::default(),
            &AtomicBool::new(false),
        )
        .unwrap()
    }

    #[test]
    fn filename_search_is_unicode_case_insensitive_and_never_matches_parent_directories() {
        let directory = TestDir::new("vocal-search");
        let tracks = vec![
            track(&directory, 1, "Ночной голос.WAV", b"a"),
            track(&directory, 2, "ВТОРОЙ голос.wav", b"b"),
            track(&directory, 3, "alone.wav", b"c"),
        ];
        let mut view = View::default();
        view.refresh(&tracks);
        assert!(view.select(1, &tracks));
        view.set_query("ГОЛОС второй", &tracks).unwrap();
        assert_eq!(view.rows(), [1]);
        assert_eq!(view.selected(&tracks), Some(&tracks[1]));
        assert!(!view.select(0, &tracks));
        assert_eq!(view.neighbour(false), Some(1));
        view.set_query("vocal-search", &tracks).unwrap();
        assert!(view.rows().is_empty());
        assert!(view.selected(&tracks).is_none());
        assert!(view.neighbour(true).is_none());
        view.set_query("", &tracks).unwrap();
        assert_eq!(view.selected(&tracks), Some(&tracks[1]));
    }

    #[test]
    fn successful_refresh_preserves_audio_identity_through_reorder_and_other_song_records() {
        let directory = TestDir::new("vocal-reorder");
        let tracks = vec![
            track(&directory, 1, "a.wav", b"a"),
            track(&directory, 2, "b.wav", b"b"),
        ];
        let mut view = View::default();
        view.refresh(&tracks);
        view.select(1, &tracks);
        view.set_query(".wav", &tracks).unwrap();
        let changed_song = tracks[1]
            .reuse_for(
                SongIdentity {
                    id: 8,
                    digest: [8; 32],
                },
                Settings {
                    volume: 12,
                    ..Settings::default()
                },
                &AtomicBool::new(false),
            )
            .unwrap();
        let next = vec![changed_song, tracks[0].clone()];
        view.refresh(&next);
        assert_eq!(view.current(), Some(0));
        assert_eq!(view.selected(&next), Some(&next[0]));
        assert_eq!(view.query(), ".wav");
        assert!(view.selected(&tracks).is_none());
        std::fs::write(tracks[1].path(), b"different").unwrap();
        let replacement = Binding::attach(
            SongIdentity {
                id: 3,
                digest: [3; 32],
            },
            tracks[1].path().to_owned(),
            Settings::default(),
            &AtomicBool::new(false),
        )
        .unwrap();
        view.refresh(&[tracks[0].clone(), replacement]);
        assert_eq!(view.current(), Some(0));
        assert_eq!(view.selected(&tracks), Some(&tracks[0]));
    }

    #[test]
    fn browsing_search_and_cancelled_refresh_leave_saved_records_and_audio_untouched() {
        let directory = TestDir::new("vocal-view-read-only");
        let a = track(&directory, 1, "one.wav", b"local original");
        let b = track(&directory, 2, "two.wav", b"second original");
        let store = Store::new(&directory.0);
        store.save(&a, None).unwrap();
        store.save(&b, None).unwrap();
        let tracks = store.catalog(&AtomicBool::new(false)).unwrap().tracks;
        let mut view = View::default();
        view.refresh(&tracks);
        view.set_query("two", &tracks).unwrap();
        assert!(store.catalog(&AtomicBool::new(true)).is_err());
        assert_eq!(view.current(), Some(1));
        assert_eq!(view.query(), "two");
        assert_eq!(store.load(a.song()).unwrap(), Some(a.clone()));
        assert_eq!(store.load(b.song()).unwrap(), Some(b.clone()));
        assert_eq!(std::fs::read(a.path()).unwrap(), b"local original");
        assert_eq!(std::fs::read(b.path()).unwrap(), b"second original");
    }

    #[test]
    fn text_editing_handles_selection_surrogates_bounds_and_atomic_rejection() {
        let mut view = View::default();
        view.set_query("Голос", &[]).unwrap();
        view.key(0x24, false, &[]);
        view.insert("Ночной ", &[]).unwrap();
        assert_eq!(view.query(), "Ночной Голос");
        view.key(0x23, true, &[]);
        view.insert("", &[]).unwrap();
        assert_eq!(view.query(), "Ночной ");
        view.char_unit(0xd83c, &[]).unwrap();
        view.char_unit(0xdfb5, &[]).unwrap();
        assert_eq!(view.query(), "Ночной 🎵");
        view.key(8, false, &[]);
        assert_eq!(view.query(), "Ночной ");
        view.select_all();
        view.insert("q", &[]).unwrap();
        assert_eq!(view.query(), "q");
        assert!(view.set_query("q\n", &[]).is_err());
        assert!(view.insert(&"x".repeat(MAX_QUERY_UNITS), &[]).is_err());
        assert_eq!(view.query(), "q");
        assert_eq!(view.caret(), 1);
        view.set_query(&"x".repeat(MAX_QUERY_UNITS), &[]).unwrap();
        view.char_unit(0xd83c, &[]).unwrap();
        assert!(view.char_unit(0xdfb5, &[]).is_err());
        assert_eq!(view.query().len(), MAX_QUERY_UNITS);
    }
}
