//! Extended grapheme boundaries, Unicode 15.1 UAX #29 GB3..GB999.
//! Positions are global within the text, including both units of each CRLF.
use super::unicode::INTERVALS;

const CONTROL: u8 = 1;
const CR: u8 = 2;
const LF: u8 = 3;
const EXTEND: u8 = 4;
const ZWJ: u8 = 5;
const RI: u8 = 6;
const PREPEND: u8 = 7;
const SPACING: u8 = 8;
const L: u8 = 9;
const V: u8 = 10;
const T: u8 = 11;
const LV: u8 = 12;
const LVT: u8 = 13;
const PICTOGRAPH: u8 = 64;
const WIDE: u8 = 128;
const TAB: u8 = 3;

fn properties(c: char) -> u8 {
    let code = c as u32;
    match code {
        0x20..=0x7e => 0,
        0x0a => LF,
        0x0d => CR,
        0xac00..=0xd7a3 => {
            WIDE | if (code - 0xac00).is_multiple_of(28) {
                LV
            } else {
                LVT
            }
        }
        _ => INTERVALS[INTERVALS.partition_point(|v| v >> 8 <= code) - 1] as u8,
    }
}

#[derive(Default)]
struct State {
    last: u8,
    odd_regional: bool,
    pictograph: bool,
    joined: bool,
    consonant: bool,
    linked: bool,
}

impl State {
    fn push(&mut self, flags: u8) -> bool {
        let current = flags & 15;
        let picture = flags & PICTOGRAPH != 0;
        let indic = flags & 0x30;
        let continues = match (self.last, current) {
            (CR, LF) => true,
            (CONTROL | CR | LF, _) | (_, CONTROL | CR | LF) => false,
            (L, L | V | LV | LVT) | (LV | V, V | T) | (LVT | T, T) => true,
            (_, EXTEND | ZWJ | SPACING) | (PREPEND, _) => true,
            (RI, RI) => self.odd_regional,
            _ => (self.linked && indic == 0x30) || (self.joined && picture),
        };
        self.odd_regional = current == RI && !self.odd_regional;
        self.joined = self.pictograph && current == ZWJ;
        self.pictograph = picture || (self.pictograph && current == EXTEND);
        match indic {
            0x10 => {}
            0x20 => self.linked = self.consonant,
            _ => {
                self.consonant = indic == 0x30;
                self.linked = false;
            }
        }
        self.last = current;
        continues
    }
}

// Sized for the two-million-byte editor limit. The final sentinel permits
// direct indexing of the position after each cluster, even on an empty page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Cell {
    pub byte: u32,
    pub units: u32,
    pub col: u32,
    width: u8,
}

impl Cell {
    pub fn width(self) -> usize {
        if self.width == TAB {
            4 - self.col as usize % 4
        } else {
            self.width as usize
        }
    }
}

pub(super) fn starts(text: &str) -> impl Iterator<Item = u32> + '_ {
    let mut state = State::default();
    text.char_indices()
        .filter_map(move |(n, c)| (!state.push(properties(c)) || n == 0).then_some(n as u32))
}

// Such a starter clears all context used by State::push (including the
// regional-indicator count and the pictograph and Indic lookbehinds).
pub(super) fn resets(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|c| properties(c) & !WIDE == 0)
}

pub(super) fn scan(text: &str, cells: &mut Vec<Cell>) {
    cells.clear();
    let capacity = text.chars().count() + 1;
    if capacity > cells.capacity() {
        cells.reserve_exact(if capacity < 1024 {
            capacity
        } else {
            capacity.next_multiple_of(1024)
        });
    }
    let mut state = State::default();
    let mut units = 0;
    for (n, c) in text.char_indices() {
        let flags = properties(c);
        let width = match c {
            '\r' | '\n' | '\u{85}' | '\u{2028}' | '\u{2029}' => 0,
            '\t' => TAB,
            '\u{fe0f}' | '\u{20e3}' => 2,
            _ if flags & WIDE != 0 => 2,
            _ => 1,
        };
        if !state.push(flags) || n == 0 {
            cells.push(Cell {
                byte: n as u32,
                units,
                width,
                col: 0,
            });
        } else if let Some(last) = cells.last_mut() {
            last.width = last.width.max(width);
        }
        units += c.len_utf16() as u32;
    }
    cells.push(Cell {
        byte: text.len() as u32,
        units,
        ..Cell::default()
    });
}
