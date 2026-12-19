use super::{Cursor, Pad, Range};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Start,
    Finish,
    WordLeft,
    WordRight,
}

impl Pad {
    pub fn layout(&mut self, cols: usize, rows: usize) {
        let (cols, rows) = (cols.max(1), rows.max(1));
        if cols == self.cols && rows == self.rows {
            return;
        }
        let current = self.position(self.caret()).0;
        let visible = (self.top..self.top.saturating_add(self.rows)).contains(&current);
        if cols != self.cols {
            let first = self.starts[self.top];
            self.cols = cols;
            self.wrap();
            self.top = self.row(first);
            self.preferred_col = None;
        }
        self.rows = rows;
        self.restore_top(self.top);
        if visible {
            self.reveal();
        }
    }
    pub(super) fn wrap(&mut self) {
        self.starts.clear();
        self.starts.push(0);
        self.wrap_from(0);
    }
    pub(super) fn wrap_from(&mut self, row: usize) {
        self.accessible_lines.take();
        self.starts.truncate(row + 1);
        let mut col = 0;
        for i in self.starts[row]..self.cells.len() - 1 {
            let cell = &mut self.cells[i];
            cell.col = col as u32;
            if cell.width() == 0 {
                self.starts.push(i + 1);
                col = 0;
                continue;
            }
            if col != 0 && col + cell.width() > self.cols {
                self.starts.push(i);
                col = 0;
                cell.col = 0;
            }
            col += cell.width();
        }
        self.cells.last_mut().unwrap().col = col as u32;
        self.restore_top(self.top);
    }
    pub fn line_count(&self) -> usize {
        self.starts.len()
    }
    pub(super) fn row(&self, idx: usize) -> usize {
        self.starts.partition_point(|&start| start <= idx) - 1
    }
    fn row_cells(&self, row: usize) -> Range<usize> {
        let end = self.cells.len() - 1;
        let Some(&start) = self.starts.get(row) else {
            return end..end;
        };
        let Some(&next) = self.starts.get(row + 1) else {
            return start..end;
        };
        start..next - usize::from(self.cells[next - 1].width() == 0)
    }
    pub fn line(&self, row: usize) -> Range<usize> {
        let range = self.row_cells(row);
        self.byte(range.start)..self.byte(range.end)
    }
    pub fn cells(&self, row: usize) -> impl Iterator<Item = (Range<usize>, usize, usize)> + '_ {
        self.row_cells(row).map(|idx| {
            let c = self.cells[idx];
            (
                self.byte(idx)..self.byte(idx + 1),
                c.col as usize,
                c.width(),
            )
        })
    }
    fn soft_break(&self, idx: usize, row: usize) -> bool {
        idx != 0 && self.starts[row] == idx && self.cells[idx - 1].width() != 0
    }
    pub fn position(&self, byte: usize) -> (usize, usize) {
        let idx = self.index(byte);
        let row = self.row(idx);
        if self.cursor.upstream && self.caret() == byte && self.soft_break(idx, row) {
            let prev = self.cells[idx - 1];
            (row - 1, prev.col as usize + prev.width())
        } else {
            (row, self.cells[idx].col as usize)
        }
    }
    pub fn hit(&self, row: usize, col: usize) -> usize {
        let range = self.row_cells(row);
        let advance = self.cells[range.clone()]
            .partition_point(|cell| cell.col as usize + cell.width().div_ceil(2) <= col);
        self.byte(range.start + advance)
    }
    pub fn select_hit(&mut self, row: usize, col: usize, extend: bool) {
        let caret = self.hit(row, col);
        self.set_cursor(Cursor {
            anchor: if extend { self.anchor() } else { caret },
            caret,
            upstream: caret == self.line(row).end,
        });
    }
    pub fn top(&self) -> usize {
        self.top
    }
    pub fn restore_top(&mut self, row: usize) {
        self.top = row.min(self.line_count().saturating_sub(self.rows));
    }
    pub fn scroll(&mut self, delta: isize) {
        self.restore_top(self.top.saturating_add_signed(delta));
    }
    pub fn reveal(&mut self) {
        let row = self.position(self.caret()).0;
        self.restore_top(self.top.clamp(row.saturating_sub(self.rows - 1), row));
    }

    fn word_class(&self, idx: usize) -> u8 {
        let Some(c) = self.text[self.byte(idx)..].chars().next() else {
            return 0;
        };
        if c.is_whitespace() {
            0
        } else if c.is_alphanumeric() || c == '_' {
            1
        } else {
            2
        }
    }
    fn word_left(&self, mut idx: usize) -> usize {
        while idx > 0 && self.word_class(idx - 1) == 0 {
            idx -= 1;
        }
        if idx > 0 {
            let class = self.word_class(idx - 1);
            while idx > 0 && self.word_class(idx - 1) == class {
                idx -= 1;
            }
        }
        self.byte(idx)
    }
    fn word_right(&self, mut idx: usize) -> usize {
        let class = self.word_class(idx);
        let last = self.cells.len() - 1;
        while idx < last && self.word_class(idx) == class {
            idx += 1;
        }
        while idx < last && self.word_class(idx) == 0 {
            idx += 1;
        }
        self.byte(idx)
    }

    pub fn move_caret(&mut self, motion: Motion, extend: bool) {
        use Motion::*;
        let (row, col) = self.position(self.caret());
        let idx = self.index(self.caret());
        let collapse = !extend && !self.selection().is_empty();
        let mut preferred = None;
        let mut upstream = false;
        let caret = match motion {
            Left if collapse => self.selection().start,
            Right if collapse => self.selection().end,
            Left => self.byte(idx.saturating_sub(1)),
            Right => self.byte((idx + 1).min(self.cells.len() - 1)),
            WordLeft => self.word_left(idx),
            WordRight => self.word_right(idx),
            Start => 0,
            Finish => self.text.len(),
            Home => self.line(row).start,
            End => {
                upstream = true;
                self.line(row).end
            }
            Up | Down | PageUp | PageDown => {
                let goal = self.preferred_col.unwrap_or(col);
                preferred = Some(goal);
                let delta = if matches!(motion, PageUp | PageDown) {
                    self.rows
                } else {
                    1
                };
                let target = if matches!(motion, Up | PageUp) {
                    row.saturating_sub(delta)
                } else {
                    row.saturating_add(delta).min(self.line_count() - 1)
                };
                if matches!(motion, PageUp | PageDown) {
                    self.scroll(target as isize - row as isize);
                }
                let byte = self.hit(target, goal);
                upstream = byte == self.line(target).end;
                byte
            }
        };
        let anchor = if extend { self.anchor() } else { caret };
        self.set_cursor(Cursor {
            anchor,
            caret,
            upstream,
        });
        self.preferred_col = preferred;
    }
}
