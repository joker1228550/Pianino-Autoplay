//! TextPattern's range arithmetic, independent of COM and of the window.
//! Endpoints count UTF-16 code units. Character movement follows the same
//! graphemes as the editor; no operation cuts a surrogate pair.
use super::Bounds;
pub use crate::notes::pad::accessibility::Text;
use std::sync::Arc;

// Use the same locale-independent scalar mapping on both sides. str's
// context-sensitive lowercase would turn a terminal Greek sigma into ς,
// whereas char's lowercase yields σ. Treat those two lowercase forms alike.
// This is deliberately not a claim of full Unicode case folding (e.g. ß/ss).
fn lowercase(ch: char, out: &mut String) {
    out.extend(if ch == 'ς' { 'σ' } else { ch }.to_lowercase());
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}
impl Span {
    pub fn new(a: usize, b: usize) -> Self {
        Self {
            start: a.min(b),
            end: a.max(b),
        }
    }
    pub fn empty(self) -> bool {
        self.start == self.end
    }
    pub fn endpoint(self, endpoint: i32) -> Option<usize> {
        match endpoint {
            0 => Some(self.start),
            1 => Some(self.end),
            _ => None,
        }
    }
    pub fn set(&mut self, endpoint: i32, value: usize) -> bool {
        match endpoint {
            0 => {
                self.start = value;
                self.end = self.end.max(value);
            }
            1 => {
                self.end = value;
                self.start = self.start.min(value);
            }
            _ => return false,
        }
        true
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub span: Span,
    pub bounds: Bounds,
}
#[derive(Clone, Debug)]
pub struct Document {
    pub text: Arc<Text>,
    pub selection: Span,
    pub caret: usize,
    pub lines: Arc<[usize]>,
    pub visible: Span,
    pub cells: Vec<Cell>,
}
impl PartialEq for Document {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.text, &other.text)
            && self.selection == other.selection
            && self.caret == other.caret
            && Arc::ptr_eq(&self.lines, &other.lines)
            && self.visible == other.visible
            && self.cells == other.cells
    }
}
impl Document {
    pub fn whole(&self) -> Span {
        Span::new(0, self.text.utf16.len())
    }
    pub fn valid(&self, span: Span) -> bool {
        let boundary = |i: usize| {
            i <= self.text.utf16.len()
                && self
                    .text
                    .utf16
                    .get(i)
                    .is_none_or(|u| !(0xdc00..=0xdfff).contains(u))
        };
        span.start <= span.end && boundary(span.start) && boundary(span.end)
    }
    pub fn get_text(&self, span: Span, maximum: i32) -> Option<&[u16]> {
        if maximum < -1 || !self.valid(span) {
            return None;
        }
        let mut end = if maximum == -1 {
            span.end
        } else {
            span.end.min(span.start + maximum as usize)
        };
        if end < span.end && (0xdc00..=0xdfff).contains(&self.text.utf16[end]) {
            end -= 1;
        }
        Some(&self.text.utf16[span.start..end])
    }
    pub fn units(&self, unit: i32) -> Option<&[usize]> {
        match unit {
            0 => Some(&self.text.characters),
            // No independent formatting spans or paginated document. UIA
            // requires falling forward to the next supported larger unit.
            1 | 2 => Some(&self.text.words),
            3 => Some(&self.lines),
            4 => Some(&self.text.paragraphs),
            5 | 6 => None,
            _ => None,
        }
    }
    fn boundaries(&self, unit: i32) -> Option<std::borrow::Cow<'_, [usize]>> {
        match unit {
            0..=4 => self.units(unit).map(std::borrow::Cow::Borrowed),
            5 | 6 => Some(std::borrow::Cow::Owned(vec![0, self.text.utf16.len()])),
            _ => None,
        }
    }
    pub fn expand(&self, span: Span, unit: i32) -> Option<Span> {
        if !self.valid(span) {
            return None;
        }
        let bounds = self.boundaries(unit)?;
        if bounds.len() < 2 {
            return Some(self.whole());
        }
        let at = bounds
            .partition_point(|&p| p <= span.start)
            .saturating_sub(1)
            .min(bounds.len() - 2);
        Some(Span::new(bounds[at], bounds[at + 1]))
    }
    fn advance(bounds: &[usize], at: usize, count: i32) -> (usize, i32) {
        if count == 0 || bounds.is_empty() {
            return (at, 0);
        }
        let base = if count > 0 {
            bounds.partition_point(|&p| p <= at).saturating_sub(1)
        } else {
            bounds.partition_point(|&p| p < at).min(bounds.len() - 1)
        };
        let next = (base as i64 + count as i64).clamp(0, (bounds.len() - 1) as i64) as usize;
        (bounds[next], next as i32 - base as i32)
    }
    pub fn move_endpoint(
        &self,
        mut span: Span,
        endpoint: i32,
        unit: i32,
        count: i32,
    ) -> Option<(Span, i32)> {
        if !self.valid(span) {
            return None;
        }
        let at = span.endpoint(endpoint)?;
        let bounds = self.boundaries(unit)?;
        let (next, moved) = Self::advance(&bounds, at, count);
        span.set(endpoint, next);
        Some((span, moved))
    }
    pub fn move_range(&self, span: Span, unit: i32, count: i32) -> Option<(Span, i32)> {
        if !self.valid(span) {
            return None;
        }
        let bounds = self.boundaries(unit)?;
        if count == 0 || bounds.len() < 2 {
            return Some((span, 0));
        }
        if span.empty() {
            let (p, moved) = Self::advance(&bounds, span.start, count);
            return Some((Span::new(p, p), moved));
        }
        let at = bounds
            .partition_point(|&p| p <= span.start)
            .saturating_sub(1)
            .min(bounds.len() - 2);
        let next = (at as i64 + count as i64).clamp(0, (bounds.len() - 2) as i64) as usize;
        let moved = next as i32 - at as i32;
        // Failure to move must not normalize or otherwise change the range.
        Some((
            if moved == 0 {
                span
            } else {
                Span::new(bounds[next], bounds[next + 1])
            },
            moved,
        ))
    }
    pub fn find(
        &self,
        span: Span,
        needle: &str,
        backwards: bool,
        ignore_case: bool,
    ) -> Option<Span> {
        if !self.valid(span) || needle.is_empty() {
            return None;
        }
        let text = String::from_utf16(&self.text.utf16[span.start..span.end]).ok()?;
        if !ignore_case {
            let at = if backwards {
                text.rfind(needle)
            } else {
                text.find(needle)
            }?;
            let start = span.start + text[..at].encode_utf16().count();
            return Some(Span::new(start, start + needle.encode_utf16().count()));
        }
        // Preserve a map through Unicode lowercasing, which can expand a
        // scalar. Never return a match that cuts one of those expansions.
        let mut folded = String::new();
        let mut positions = vec![(0, span.start)];
        let mut units = span.start;
        for ch in text.chars() {
            lowercase(ch, &mut folded);
            units += ch.len_utf16();
            positions.push((folded.len(), units));
        }
        let mut normalized = String::new();
        for ch in needle.chars() {
            lowercase(ch, &mut normalized);
        }
        let needle = normalized;
        let range = |at: usize| {
            let start = positions.binary_search_by_key(&at, |p| p.0).ok()?;
            let end = positions
                .binary_search_by_key(&(at + needle.len()), |p| p.0)
                .ok()?;
            Some(Span::new(positions[start].1, positions[end].1))
        };
        if backwards {
            folded.rmatch_indices(&needle).find_map(|(at, _)| range(at))
        } else {
            folded.match_indices(&needle).find_map(|(at, _)| range(at))
        }
    }
    pub fn rectangles(&self, span: Span) -> Vec<Bounds> {
        if span.empty() {
            return vec![];
        }
        let mut result: Vec<Bounds> = vec![];
        for cell in &self.cells {
            if cell.span.end <= span.start || cell.span.start >= span.end || cell.span.empty() {
                continue;
            }
            let b = cell.bounds;
            if let Some(last) = result.last_mut().filter(|last| {
                last.y == b.y && last.height == b.height && (last.x + last.width - b.x).abs() < 1.
            }) {
                last.width = b.x + b.width - last.x;
            } else {
                result.push(b);
            }
        }
        result
    }
    pub fn point(&self, x: f64, y: f64) -> Span {
        let distance = |b: Bounds| {
            let dx = (b.x - x).max(0.).max(x - b.x - b.width);
            let dy = (b.y - y).max(0.).max(y - b.y - b.height);
            (dy, dx)
        };
        let point = self
            .cells
            .iter()
            .min_by(|a, b| distance(a.bounds).partial_cmp(&distance(b.bounds)).unwrap())
            .map_or(self.visible.start, |c| {
                if x < c.bounds.x + c.bounds.width / 2. {
                    c.span.start
                } else {
                    c.span.end
                }
            });
        Span::new(point, point)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::pad::Pad;
    fn document(pad: &Pad) -> Document {
        Document {
            text: pad.accessible_text(),
            selection: Span::new(pad.to_utf16(pad.anchor()), pad.to_utf16(pad.caret())),
            caret: pad.to_utf16(pad.caret()),
            lines: pad.accessible_lines(),
            visible: Span::default(),
            cells: vec![],
        }
    }
    #[test]
    fn text_snapshot_survives_selection_and_layout_but_not_edit_undo_redo() {
        let mut p = Pad::new("я😀e\u{301}\r\nnext".into());
        let a = document(&p);
        p.select_all();
        p.layout(2, 2);
        p.scroll(1);
        let b = document(&p);
        assert!(Arc::ptr_eq(&a.text, &b.text));
        assert!(!Arc::ptr_eq(&a.lines, &b.lines));
        p.replace("X").unwrap();
        let c = document(&p);
        assert!(!Arc::ptr_eq(&a.text, &c.text));
        p.undo();
        let d = document(&p);
        assert_eq!(a.text.utf16, d.text.utf16);
        assert!(!Arc::ptr_eq(&a.text, &d.text));
        p.redo();
        assert!(!Arc::ptr_eq(&c.text, &document(&p).text));
    }
    #[test]
    fn text_ranges_preserve_utf16_crlf_graphemes_and_endpoint_collapse() {
        let d = document(&Pad::new("я😀e\u{301}\r\nZ".into()));
        assert_eq!(d.get_text(d.whole(), 2), Some(&[0x44f][..]));
        assert_eq!(d.get_text(d.whole(), 3), Some(&[0x44f, 0xd83d, 0xde00][..]));
        assert!(d.get_text(d.whole(), -2).is_none());
        assert!(!d.valid(Span::new(1, 2)));
        assert_eq!(d.expand(Span::new(4, 4), 0), Some(Span::new(3, 5)));
        assert_eq!(
            d.move_endpoint(Span::new(0, 1), 0, 0, 2),
            Some((Span::new(3, 3), 2))
        );
        assert_eq!(
            d.move_endpoint(d.whole(), 1, 0, i32::MIN),
            Some((Span::default(), -5))
        );
        assert_eq!(d.expand(Span::new(1, 1), 4), Some(Span::new(0, 7)));
        assert_eq!(d.expand(Span::new(1, 1), 5), Some(d.whole()));
        assert!(d.expand(d.whole(), 7).is_none());
    }
    #[test]
    fn text_find_preserves_unicode_offsets_and_range_limits() {
        let d = document(&Pad::new("😀 Ёж ёЖ İ x\r\ny".into()));
        assert_eq!(d.find(d.whole(), "ёж", false, true), Some(Span::new(3, 5)));
        assert_eq!(d.find(d.whole(), "ЁЖ", true, true), Some(Span::new(6, 8)));
        assert_eq!(d.find(d.whole(), "😀", false, false), Some(Span::new(0, 2)));
        assert_eq!(d.find(Span::new(6, 8), "Ёж", false, false), None);
        assert_eq!(d.find(d.whole(), "i", false, true), None);
        assert_eq!(
            d.find(d.whole(), "i\u{307}", false, true),
            Some(Span::new(9, 10))
        );
    }
    #[test]
    fn text_move_is_bounded_and_never_normalizes_on_failure_or_zero() {
        let d = document(&Pad::new("one two three".into()));
        let span = Span::new(1, 8);
        assert_eq!(d.move_range(span, 2, 0), Some((span, 0)));
        assert_eq!(d.move_range(span, 2, -1), Some((span, 0)));
        assert_eq!(d.move_range(span, 2, i32::MAX), Some((Span::new(8, 13), 2)));
        assert_eq!(
            d.move_range(Span::new(1, 1), 2, 1),
            Some((Span::new(4, 4), 1))
        );
    }
    #[test]
    fn text_case_search_uses_identical_mapping_for_contextual_greek_sigma() {
        let d = document(&Pad::new("ΟΣ".into()));
        for needle in ["ΟΣ", "ος", "οσ"] {
            assert_eq!(
                d.find(d.whole(), needle, false, true),
                Some(Span::new(0, 2))
            );
        }
        let d = document(&Pad::new("😀 ΟΣ ος οσ".into()));
        for needle in ["ΟΣ", "ος", "οσ"] {
            assert_eq!(
                d.find(d.whole(), needle, false, true),
                Some(Span::new(3, 5))
            );
            assert_eq!(
                d.find(d.whole(), needle, true, true),
                Some(Span::new(9, 11))
            );
        }
        assert_eq!(d.find(d.whole(), "ος", false, false), Some(Span::new(6, 8)));
    }
    #[test]
    fn text_rectangles_merge_only_visible_contiguous_cells_and_hit_nearest_grapheme() {
        let mut d = document(&Pad::new("ab😀".into()));
        for (s, e, x, y) in [(0, 1, 10., 20.), (1, 2, 22., 20.), (2, 4, 10., 44.)] {
            d.cells.push(Cell {
                span: Span::new(s, e),
                bounds: Bounds {
                    x,
                    y,
                    width: 12.,
                    height: 24.,
                },
            });
        }
        assert_eq!(d.rectangles(d.whole()).len(), 2);
        assert_eq!(d.rectangles(d.whole())[0].width, 24.);
        assert_eq!(d.point(200., 50.), Span::new(4, 4));
        assert_eq!(d.point(-100., -100.), Span::new(0, 0));
        assert!(d.rectangles(Span::new(2, 2)).is_empty());
    }
}
