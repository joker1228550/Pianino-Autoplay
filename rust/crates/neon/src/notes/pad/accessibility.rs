//! Immutable text shared with accessibility clients. Selection and scrolling
//! retain its identity; every edit, undo and redo retires it in Pad::refresh.
use super::Pad;
use std::sync::Arc;

#[derive(Debug)]
pub struct Text {
    pub utf16: Vec<u16>,
    pub characters: Vec<usize>,
    pub words: Vec<usize>,
    pub paragraphs: Vec<usize>,
}

impl Pad {
    pub fn accessible_text(&self) -> Arc<Text> {
        self.accessible_text
            .get_or_init(|| {
                let mut words = vec![0];
                let mut paragraphs = vec![0];
                let mut previous = 0;
                for cell in &self.cells[..self.cells.len() - 1] {
                    let text = &self.text[cell.byte as usize..];
                    let ch = text.chars().next().unwrap();
                    let class = if ch.is_whitespace() {
                        0
                    } else if ch.is_alphanumeric() || ch == '_' {
                        1
                    } else {
                        2
                    };
                    // Trailing whitespace belongs to the preceding word, matching
                    // the editor's Ctrl+Right navigation. Punctuation is a word.
                    if class != 0 && class != previous && cell.units != 0 {
                        words.push(cell.units as usize);
                    }
                    previous = class;
                }
                let mut units = 0;
                let mut chars = self.text.chars().peekable();
                while let Some(ch) = chars.next() {
                    units += ch.len_utf16();
                    if ch == '\r' && chars.peek() == Some(&'\n') {
                        chars.next();
                        units += 1;
                        paragraphs.push(units);
                    } else if matches!(ch, '\r' | '\n') {
                        paragraphs.push(units);
                    }
                }
                if words.last() != Some(&units) {
                    words.push(units);
                }
                if paragraphs.last() != Some(&units) {
                    paragraphs.push(units);
                }
                Arc::new(Text {
                    utf16: self.text.encode_utf16().collect(),
                    characters: self.cells.iter().map(|c| c.units as usize).collect(),
                    words,
                    paragraphs,
                })
            })
            .clone()
    }

    pub fn accessible_lines(&self) -> Arc<[usize]> {
        self.accessible_lines
            .get_or_init(|| {
                let mut lines: Vec<_> = self
                    .starts
                    .iter()
                    .map(|&i| self.cells[i].units as usize)
                    .collect();
                let end = self.cells.last().unwrap().units as usize;
                if lines.last() != Some(&end) {
                    lines.push(end);
                }
                lines.into()
            })
            .clone()
    }
}
