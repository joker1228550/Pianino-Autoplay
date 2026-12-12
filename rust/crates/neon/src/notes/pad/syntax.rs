//! Physical line numbers and notation state are independent of visual wraps.
//! Each editor owns its index. Only the prefix needed for drawing is scanned.
use super::Pad;
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Token {
    Plain,
    Muted,
    Timing,
    Chord,
    Rhythm,
}

// Preserve the colour of a chord, a timing suffix or a comment across a
// soft wrap. Physical line numbers match the parser, including CRLF.
#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub struct Syntax {
    pub line: usize,
    pub column: usize,
    chord: bool,
    timing: bool,
    comment: bool,
    cr: bool,
}
impl Syntax {
    pub fn advance(&mut self, s: &str) -> Token {
        let mut ink = Token::Plain;
        for ch in s.chars() {
            if matches!(ch, '\r' | '\n') {
                if ch == '\r' || !self.cr {
                    self.line += 1;
                }
                self.cr = ch == '\r';
                self.column = 0;
                self.comment = false;
                self.timing = false;
                continue;
            }
            self.cr = false;
            self.column += 1;
            ink = match ch {
                _ if self.comment => Token::Muted,
                '<' | '>' => {
                    self.timing = ch == '<';
                    Token::Timing
                }
                _ if self.timing => Token::Timing,
                ';' => {
                    self.comment = true;
                    Token::Muted
                }
                '[' | ']' => {
                    self.chord = ch == '[';
                    Token::Chord
                }
                _ if self.chord => Token::Chord,
                '{' | '}' | '-' | '+' | '~' => Token::Rhythm,
                '|' => Token::Muted,
                _ => Token::Plain,
            };
        }
        ink
    }
}

const STEP: usize = 4096;

#[derive(Clone, Debug, Default)]
pub(super) struct Checkpoints(RefCell<Vec<(usize, Syntax)>>);

impl Checkpoints {
    pub(super) fn edited(&mut self, at: usize) {
        // State at the splice depends only on the unchanged prefix [0, at).
        let points = self.0.get_mut();
        points.truncate(points.partition_point(|&(byte, _)| byte <= at));
    }
}

impl Pad {
    /// State before the first visible byte and before the caret. The caret
    /// can be above or below the visible region after scrolling with the wheel.
    pub fn syntax_positions(&self) -> (Syntax, Syntax) {
        let first = self.line(self.top()).start;
        let caret = self.caret();
        let (near, far) = (first.min(caret), first.max(caret));
        let mut points = self.syntax.0.borrow_mut();
        let (mut at, mut state) = points.last().copied().unwrap_or_default();
        while at + STEP <= far {
            let mut next = at + STEP;
            while !self.text.is_char_boundary(next) {
                next -= 1;
            }
            state.advance(&self.text[at..next]);
            points.push((next, state));
            at = next;
        }

        let before = |byte: usize| {
            let cut = points.partition_point(|&(offset, _)| offset <= byte);
            points[..cut].last().copied().unwrap_or_default()
        };
        let (from, mut head) = before(near);
        head.advance(&self.text[from..near]);
        let (base, saved) = before(far);
        let (offset, mut tail) = if base > near {
            (base, saved)
        } else {
            (near, head)
        };
        tail.advance(&self.text[offset..far]);
        if first <= caret {
            (head, tail)
        } else {
            (tail, head)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verify(p: &Pad) {
        let full = |at: usize| {
            let mut state = Syntax::default();
            state.advance(&p.text()[..at]);
            state
        };
        let pair = (full(p.line(p.top()).start), full(p.caret()));
        assert_eq!(p.syntax_positions(), pair);
        assert_eq!(p.syntax_positions(), pair);
    }

    #[test]
    fn preserve_chords_comments_and_crlf_even_when_a_checkpoint_splits_a_sequence() {
        for pair in ["\r\n", "🎹", "е\u{301}", "<1,2>", ";q\n", "[u\nq]"] {
            let mut p = Pad::new(format!(
                "[{}{}t{}]",
                "q".repeat(STEP - 2),
                pair,
                "u".repeat(STEP + 5)
            ));
            assert!(p.syntax.0.borrow().is_empty());
            p.layout(59, 9);
            p.select_all();
            verify(&p);
            assert!(p.syntax.0.borrow().len() >= 2);
            p.scroll(-100);
            verify(&p);
            p.select(3, 3);
            p.scroll(100);
            verify(&p);
            p.layout(87, 5);
            verify(&p);
        }
    }

    #[test]
    fn edits_and_history_discard_only_the_changed_suffix() {
        let mut p = Pad::new("t".repeat(4 * STEP));
        p.layout(60, 5);
        p.select_all();
        verify(&p);
        assert_eq!(p.syntax.0.borrow().len(), 4);
        let original = p.clone();
        for replacement in [
            "; До",
            "[",
            "\r\n",
            "🎹",
            "\u{301}",
            &"[t] ".repeat(STEP + 1),
        ] {
            p.select(STEP, STEP + 1);
            p.replace(replacement).unwrap();
            assert_eq!(p.syntax.0.borrow().len(), 1);
            verify(&p);
            p.select_all();
            verify(&p);
            assert!(p.undo());
            verify(&p);
            p.select_all();
            verify(&p);
            assert!(p.redo());
            p.select_all();
            verify(&p);
            assert!(p.undo());
            p.select_all();
            verify(&p);
            assert_eq!(p.text(), original.text());
        }
        p.select_all();
        p.delete();
        assert!(p.syntax.0.borrow().is_empty());
        verify(&p);
        verify(&original);
    }
}
