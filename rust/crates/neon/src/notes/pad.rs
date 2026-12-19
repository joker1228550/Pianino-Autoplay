//! Text editing independent of the window. All offsets are global UTF-8 bytes
//! unless explicitly marked UTF-16. The text is kept verbatim, including CRLF.
#[path = "pad/accessibility.rs"]
pub mod accessibility;
#[path = "pad/grapheme.rs"]
mod grapheme;
#[path = "pad/history.rs"]
mod history;
#[path = "pad/navigation.rs"]
mod navigation;
#[path = "pad/syntax.rs"]
pub mod syntax;
#[cfg(test)]
#[path = "pad/tests.rs"]
mod tests;
#[path = "pad/unicode.rs"]
mod unicode;

use grapheme::Cell;
use history::RuleChange;
use pianino_midi::project_file::writing::Dialect;
// The headless library importer shares this module without the UI's motion commands.
#[allow(unused_imports)]
pub use navigation::Motion;
use std::collections::VecDeque;
use std::ops::Range;

pub const MAX_BYTES: usize = 2_000_000;
const HISTORY_BYTES: usize = 8 * MAX_BYTES;
const HISTORY_LIMIT: usize = 4096;

#[derive(Clone, Copy, Debug, Default)]
struct Cursor {
    anchor: usize,
    caret: usize,
    // A soft break shares one byte offset between two visual positions.
    upstream: bool,
}

#[derive(Clone, Copy, Debug)]
struct View {
    cursor: Cursor,
    first_byte: usize,
    visible: bool,
}

#[derive(Clone, Debug)]
struct Change {
    content: Content,
    before: View,
    after: View,
}

#[derive(Clone, Debug)]
enum Content {
    Text(Splice),
    Rules(RuleChange),
    TextRules(Splice, RuleChange),
}

#[derive(Clone, Debug)]
struct Splice {
    at: usize,
    removed: String,
    inserted: String,
}
impl Change {
    fn size(&self) -> usize {
        std::mem::size_of::<Self>()
            + match &self.content {
                Content::Text(change) => change.removed.capacity() + change.inserted.capacity(),
                Content::Rules(change) => change.size(),
                Content::TextRules(text, rules) => {
                    text.removed.capacity() + text.inserted.capacity() + rules.size()
                }
            }
    }
}

#[derive(Clone, Debug)]
pub struct Pad {
    text: String,
    dialect: Dialect,
    revision: u64,
    syntax: syntax::Checkpoints,
    cells: Vec<Cell>,
    starts: Vec<usize>,
    cols: usize,
    rows: usize,
    top: usize,
    cursor: Cursor,
    preferred_col: Option<usize>,
    query: String,
    query_starts: Vec<u32>,
    overlaps: bool,
    matches: Vec<Range<usize>>,
    history: VecDeque<Change>,
    history_bytes: usize,
    applied: usize,
    accessible_text: std::cell::OnceCell<std::sync::Arc<accessibility::Text>>,
    accessible_lines: std::cell::OnceCell<std::sync::Arc<[usize]>>,
}

impl Pad {
    #[cfg(test)]
    pub fn new(text: String) -> Self {
        Self::with_dialect(text, Dialect::StudioV1)
    }
    pub(super) fn with_dialect(text: String, dialect: Dialect) -> Self {
        let mut pad = Self {
            text,
            dialect,
            revision: 0,
            syntax: Default::default(),
            cells: Vec::new(),
            starts: Vec::new(),
            cols: 80,
            rows: 1,
            top: 0,
            cursor: Cursor::default(),
            preferred_col: None,
            query: String::new(),
            query_starts: Vec::new(),
            overlaps: false,
            matches: Vec::new(),
            history: VecDeque::new(),
            history_bytes: 0,
            applied: 0,
            accessible_text: Default::default(),
            accessible_lines: Default::default(),
        };
        pad.rebuild();
        pad
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn dialect(&self) -> &Dialect {
        &self.dialect
    }
    pub(super) fn revision(&self) -> u64 {
        self.revision
    }
    pub(super) fn set_legacy_rules(
        &mut self,
        rules: pianino_midi::legacy::timing::Rules,
    ) -> Result<bool, String> {
        rules.validate()?;
        let Dialect::LegacyTextV1(previous) = &self.dialect else {
            return Err("Паузы доступны только в старой текстовой записи".into());
        };
        if previous == &rules {
            return Ok(false);
        }
        let change = RuleChange::between(previous, &rules);
        self.dialect = Dialect::LegacyTextV1(rules);
        self.syntax = Default::default();
        let view = self.view();
        self.record(Change {
            content: Content::Rules(change),
            before: view,
            after: view,
        });
        Ok(true)
    }
    /// Publish one prepared text/rules candidate. History owns only its
    /// changed UTF-8 splice and rule delta, never an unchanged score prefix
    /// or a cloned Pad. All fallible checks precede the first mutation.
    pub(super) fn replace_legacy_snapshot(
        &mut self,
        text: String,
        rules: pianino_midi::legacy::timing::Rules,
    ) -> Result<bool, String> {
        if text.len() > MAX_BYTES {
            return Err("Текст длиннее 2 000 000 байт".into());
        }
        rules.validate()?;
        let Dialect::LegacyTextV1(previous) = &self.dialect else {
            return Err("Перенос доступен только в старую текстовую запись".into());
        };
        if self.text == text {
            return self.set_legacy_rules(rules);
        }
        let rule_change = (previous != &rules).then(|| RuleChange::between(previous, &rules));
        let before = self.view();
        let splice = history::replacement(&self.text, &text);
        let (at, removed, inserted) = (splice.at, splice.removed.len(), splice.inserted.len());
        self.text = text;
        self.dialect = Dialect::LegacyTextV1(rules);
        self.syntax = Default::default();
        self.refresh(at, removed, inserted);
        let caret = self.text.len();
        self.set_cursor(Cursor {
            anchor: caret,
            caret,
            upstream: false,
        });
        self.record(Change {
            content: match rule_change {
                Some(rules) => Content::TextRules(splice, rules),
                None => Content::Text(splice),
            },
            before,
            after: self.view(),
        });
        Ok(true)
    }
    pub fn anchor(&self) -> usize {
        self.cursor.anchor
    }
    pub fn caret(&self) -> usize {
        self.cursor.caret
    }
    pub fn selection(&self) -> Range<usize> {
        self.anchor().min(self.caret())..self.anchor().max(self.caret())
    }
    pub fn selected(&self) -> &str {
        &self.text[self.selection()]
    }
    pub fn select_all(&mut self) {
        self.select(0, self.text.len());
    }
    pub fn select(&mut self, anchor: usize, caret: usize) {
        let (anchor, caret) = match anchor.cmp(&caret) {
            std::cmp::Ordering::Less => (self.floor(anchor), self.ceil(caret)),
            std::cmp::Ordering::Greater => (self.ceil(anchor), self.floor(caret)),
            std::cmp::Ordering::Equal => (self.floor(anchor), self.floor(caret)),
        };
        self.set_cursor(Cursor {
            anchor,
            caret,
            upstream: false,
        });
    }
    fn set_cursor(&mut self, cursor: Cursor) {
        self.preferred_col = None;
        self.cursor = cursor;
        self.reveal();
    }
    fn view(&self) -> View {
        View {
            cursor: self.cursor,
            first_byte: self.line(self.top).start,
            visible: (self.top..self.top.saturating_add(self.rows))
                .contains(&self.position(self.caret()).0),
        }
    }
    fn restore(&mut self, view: View) {
        self.preferred_col = None;
        self.cursor = view.cursor;
        self.restore_top(self.row(self.index(view.first_byte)));
        if view.visible {
            self.reveal();
        }
    }
    fn rebuild(&mut self) {
        grapheme::scan(&self.text, &mut self.cells);
        self.wrap();
        self.search();
    }
    // The text has already changed. Reuse its two untouched runs of cells
    // only when both old endpoints and the intervening Unicode state are known.
    fn refresh(&mut self, at: usize, removed: usize, inserted: usize) {
        self.accessible_text.take();
        // All splices, including undo/redo and full grapheme rebuilds, pass here.
        self.syntax.edited(at);
        // Keep the temporary cell buffer small on large pastes.
        if inserted > 16_384 {
            self.rebuild();
            return;
        }
        let first = self.index(at);
        let next = self.index(at + removed);
        let last = self.cells.len() - 1;
        let left = first.saturating_sub(1);
        let right = (next + 1).min(last);
        let start = self.byte(left);
        if self.byte(first) != at
            || self.byte(next) != at + removed
            || (first > 0 && !grapheme::resets(&self.text[start..]))
            || (next < last && !grapheme::resets(&self.text[at + inserted..]))
        {
            self.rebuild();
            return;
        }
        // Include the first unchanged starter on the right. Even if the
        // replacement ends in Prepend, context agrees after this cluster.
        let old_end = self.byte(right);
        let end = old_end - removed + inserted;
        let row = self.row(left.saturating_sub(1));
        let mut changed = Vec::new();
        grapheme::scan(&self.text[start..end], &mut changed);
        let units = self.cells[left].units;
        let old_units = self.cells[right].units;
        let new_units = units + changed.pop().unwrap().units;
        for c in &mut changed {
            c.byte += start as u32;
            c.units += units;
        }
        let suffix = left + changed.len();
        self.cells.splice(left..right, changed);
        for c in &mut self.cells[suffix..] {
            c.byte = c.byte - old_end as u32 + end as u32;
            c.units = c.units - old_units + new_units;
        }
        self.wrap_from(row);
        let width = self.query.len();
        if width == 0 {
            return;
        }
        // If a proper prefix is also a suffix, adding one match may shift
        // every subsequent accepted hit (e.g. "tt" in "ttttt").
        if self.overlaps {
            self.search();
            return;
        }
        let lo = self.matches.partition_point(|m| m.end <= start);
        let hi = self.matches.partition_point(|m| m.start < old_end);
        if old_end != end {
            for m in &mut self.matches[hi..] {
                m.start = m.start - old_end + end;
                m.end = m.start + width;
            }
        }
        if width == 1 {
            let byte = self.query.as_bytes()[0];
            let hits = self.cells[left..=suffix].windows(2).filter_map(|pair| {
                let pos = pair[0].byte as usize;
                (pair[1].byte == pair[0].byte + 1 && self.text.as_bytes()[pos] == byte)
                    .then_some(pos..pos + 1)
            });
            self.matches.splice(lo..hi, hits);
            return;
        }
        // Unbordered queries cannot even overlap rejected partial graphemes.
        // Only hits intersecting the rebuilt clusters need to be rediscovered.
        let first = self.ceil(start.saturating_sub(width - 1));
        let last = self.floor((end + width - 1).min(self.text.len()));
        let cells = &self.cells[self.index(first)..=self.index(last)];
        let boundary = |offset: usize| {
            cells
                .binary_search_by_key(&(offset as u32), |c| c.byte)
                .is_ok()
        };
        let hits = self.text[first..last]
            .match_indices(self.query.as_str())
            .filter_map(|(at, _)| {
                let at = first + at;
                (boundary(at) && boundary(at + width)).then_some(at..at + width)
            });
        self.matches.splice(lo..hi, hits);
    }
    fn index(&self, byte: usize) -> usize {
        self.cells.partition_point(|c| c.byte as usize <= byte) - 1
    }
    fn byte(&self, idx: usize) -> usize {
        self.cells[idx].byte as usize
    }
    fn floor(&self, byte: usize) -> usize {
        self.byte(self.index(byte))
    }
    fn ceil(&self, byte: usize) -> usize {
        self.byte(
            self.cells
                .partition_point(|c| (c.byte as usize) < byte.min(self.text.len())),
        )
    }
    // Platform offsets may refer to scalar boundaries inside a single cluster.
    // Only cursor/selection operations expand to whole graphemes.
    pub fn to_utf16(&self, byte: usize) -> usize {
        let mut end = byte.min(self.text.len());
        while !self.text.is_char_boundary(end) {
            end -= 1;
        }
        let cell = self.cells[self.index(end)];
        let units = cell.units as usize + self.text[cell.byte as usize..end].encode_utf16().count();
        debug_assert_eq!(self.from_utf16(units), end);
        units
    }
    #[allow(clippy::wrong_self_convention)]
    pub fn from_utf16(&self, units: usize) -> usize {
        let cell = self.cells[self.cells.partition_point(|c| c.units as usize <= units) - 1];
        let mut left = units - cell.units as usize;
        let mut byte = cell.byte as usize;
        for ch in self.text[byte..].chars() {
            if ch.len_utf16() > left {
                break;
            }
            left -= ch.len_utf16();
            byte += ch.len_utf8();
        }
        byte
    }

    pub fn replace(&mut self, text: &str) -> Result<(), &'static str> {
        let range = self.selection();
        if (self.text.len() - range.len()).saturating_add(text.len()) > MAX_BYTES {
            return Err("Текст длиннее 2 000 000 байт");
        }
        self.edit(range, text);
        Ok(())
    }
    pub fn cut(&mut self) -> String {
        let text = self.selected().to_owned();
        self.edit(self.selection(), "");
        text
    }
    pub fn backspace(&mut self) {
        let mut range = self.selection();
        if range.is_empty() {
            range.start = self.byte(self.index(range.start).saturating_sub(1));
        }
        self.edit(range, "");
    }
    pub fn delete(&mut self) {
        let mut range = self.selection();
        if range.is_empty() && range.end < self.text.len() {
            range.end = self.byte(self.index(range.end) + 1);
        }
        self.edit(range, "");
    }

    fn edit(&mut self, range: Range<usize>, text: &str) {
        if &self.text[range.clone()] == text {
            if !range.is_empty() {
                self.select(range.end, range.end);
            }
            return;
        }
        let before = self.view();
        let removed = self.text[range.clone()].to_owned();
        let at = range.start;
        self.text.replace_range(range, text);
        self.refresh(at, removed.len(), text.len());
        // A paste or deletion can join neighbours into a different cluster.
        // Undo therefore stores the exact splice, not the snapped selection.
        let caret = self.ceil(at + text.len());
        self.set_cursor(Cursor {
            anchor: caret,
            caret,
            upstream: false,
        });
        let change = Change {
            content: Content::Text(Splice {
                at,
                removed,
                inserted: text.to_owned(),
            }),
            before,
            after: self.view(),
        };
        self.record(change);
    }
    fn record(&mut self, change: Change) {
        for old in self.history.drain(self.applied..) {
            self.history_bytes -= old.size();
        }
        self.history_bytes += change.size();
        self.history.push_back(change);
        while self.history.len() > HISTORY_LIMIT || self.history_bytes > HISTORY_BYTES {
            self.history_bytes -= self.history.pop_front().unwrap().size();
        }
        self.applied = self.history.len();
        self.revision = self
            .revision
            .checked_add(1)
            .expect("editor revision exhausted");
    }
    pub fn can_undo(&self) -> bool {
        self.applied > 0
    }
    pub fn can_redo(&self) -> bool {
        self.applied < self.history.len()
    }
    pub fn undo(&mut self) -> bool {
        if !self.can_undo() {
            return false;
        }
        self.applied -= 1;
        let change = &self.history[self.applied];
        let before = change.before;
        match &change.content {
            Content::Text(change) => {
                self.text.replace_range(
                    change.at..change.at + change.inserted.len(),
                    &change.removed,
                );
                self.refresh(change.at, change.inserted.len(), change.removed.len());
            }
            Content::Rules(change) => {
                change.apply(&mut self.dialect, false);
                self.syntax = Default::default();
            }
            Content::TextRules(text, rules) => {
                rules.apply(&mut self.dialect, false);
                self.syntax = Default::default();
                self.text
                    .replace_range(text.at..text.at + text.inserted.len(), &text.removed);
                self.refresh(text.at, text.inserted.len(), text.removed.len());
            }
        }
        self.restore(before);
        self.revision = self
            .revision
            .checked_add(1)
            .expect("editor revision exhausted");
        true
    }
    pub fn redo(&mut self) -> bool {
        if !self.can_redo() {
            return false;
        }
        let change = &self.history[self.applied];
        self.applied += 1;
        let after = change.after;
        match &change.content {
            Content::Text(change) => {
                self.text.replace_range(
                    change.at..change.at + change.removed.len(),
                    &change.inserted,
                );
                self.refresh(change.at, change.removed.len(), change.inserted.len());
            }
            Content::Rules(change) => {
                change.apply(&mut self.dialect, true);
                self.syntax = Default::default();
            }
            Content::TextRules(text, rules) => {
                rules.apply(&mut self.dialect, true);
                self.syntax = Default::default();
                self.text
                    .replace_range(text.at..text.at + text.removed.len(), &text.inserted);
                self.refresh(text.at, text.removed.len(), text.inserted.len());
            }
        }
        self.restore(after);
        self.revision = self
            .revision
            .checked_add(1)
            .expect("editor revision exhausted");
        true
    }

    pub fn query(&self) -> &str {
        &self.query
    }
    /// Last n complete graphemes, shared by the search display and Backspace.
    pub fn query_tail(&self, n: usize) -> &str {
        let index = self.query_starts.len().saturating_sub(n);
        let start = self
            .query_starts
            .get(index)
            .map_or(self.query.len(), |&i| i as usize);
        &self.query[start..]
    }
    pub fn matches(&self) -> &[Range<usize>] {
        &self.matches
    }
    pub fn set_query(&mut self, query: &str) {
        if self.query != query {
            query.clone_into(&mut self.query);
            self.query_starts.clear();
            self.query_starts.extend(grapheme::starts(query));
            self.search();
        }
    }
    fn search(&mut self) {
        self.matches.clear();
        let q = self.query.as_bytes();
        // If the query does not yet fit, the next edit must do a full
        // search to establish the prefix table before reusing any hits.
        self.overlaps = true;
        if q.is_empty() || q.len() > self.text.len() {
            return;
        }
        // KMP lets us reject a partial cluster without skipping an overlapping
        // valid hit (e.g. adjacent flags with a shared regional indicator).
        let mut prefix = vec![0; q.len()];
        let mut matched = 0;
        for i in 1..q.len() {
            while matched != 0 && q[matched] != q[i] {
                matched = prefix[matched - 1];
            }
            matched += usize::from(q[matched] == q[i]);
            prefix[i] = matched;
        }
        self.overlaps = matched != 0;
        matched = 0;
        let (mut left, mut right) = (0, 0);
        for (i, &byte) in self.text.as_bytes().iter().enumerate() {
            while matched != 0 && q[matched] != byte {
                matched = prefix[matched - 1];
            }
            matched += usize::from(q[matched] == byte);
            if matched != q.len() {
                continue;
            }
            let end = i + 1;
            let at = end - q.len();
            while self.byte(left) < at {
                left += 1;
            }
            while self.byte(right) < end {
                right += 1;
            }
            if self.byte(left) == at && self.byte(right) == end {
                self.matches.push(at..end);
                matched = 0;
            } else {
                matched = prefix[matched - 1];
            }
        }
    }
    pub fn find_next(&mut self, backwards: bool) -> bool {
        if self.matches.is_empty() {
            return false;
        }
        let sel = self.selection();
        let i = if backwards {
            self.matches
                .partition_point(|m| m.end <= sel.start)
                .checked_sub(1)
                .unwrap_or(self.matches.len() - 1)
        } else {
            self.matches.partition_point(|m| m.start < sel.end) % self.matches.len()
        };
        let found = self.matches[i].clone();
        self.select(found.start, found.end);
        true
    }
}
