//! Stable action IDs shared by the note editor and the shortcut model.
pub const OPEN: usize = 0x1400;
pub const BACK: usize = OPEN + 1;
pub const UNDO: usize = OPEN + 2;
pub const REDO: usize = OPEN + 3;
pub const CUT: usize = OPEN + 4;
pub const COPY: usize = OPEN + 5;
pub const PASTE: usize = OPEN + 6;
pub const FIND: usize = OPEN + 7;
pub const PREV: usize = OPEN + 8;
pub const NEXT: usize = OPEN + 9;
pub const PLAY: usize = OPEN + 10;
pub const SAVE: usize = OPEN + 11;
pub const APPLY: usize = OPEN + 12;
pub const BODY: usize = OPEN + 13;
pub const SELECT_ALL: usize = OPEN + 14;
pub const SAVE_AS: usize = OPEN + 15;
/// Explicit original text dialect; never inferred from punctuation.
pub const OPEN_LEGACY: usize = OPEN + 16;
pub const TIMING: usize = OPEN + 17;
/// Prepared catalog material can be proposed for an existing legacy draft.
pub const CATALOG: usize = OPEN + 18;
