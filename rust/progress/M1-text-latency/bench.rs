//! Run both copies via compare.py. Only the replace operation is timed.
#![allow(dead_code, unused_imports)]
mod pad;
use pad::Pad;
use std::time::Instant;
fn main() {
    let mut index = 0usize;
    for (case, sample, query, limit) in [
        ("small", "q ", "q", 10_000),
        ("typical", "q ", "q", 100_000),
        ("long", "q ", "q", 1_000_000),
        ("near_limit", "q ", "q", 1_999_980),
        ("no_search", "q ", "", 1_999_980),
        (
            "mixed",
            "; этюд 🎹 е\u{301}\r\n[tu]<250,180,95> q - o\n",
            "этюд",
            1_999_980,
        ),
        ("chords", "q [tu] {yui} - o ", "[tu]", 1_999_980),
    ] {
        let count = limit / sample.len();
        let original = sample.repeat(count);
        let mut sheet = Pad::new(original.clone());
        sheet.layout(59, 9);
        sheet.set_query(query);
        let expected = if query.is_empty() { 0 } else { count };
        assert_eq!(sheet.matches().len(), expected);
        for step in 0..54 {
            // Stride through fixed clusters, rotating through the entire score.
            let pos = (step * count / 54) * sample.len() + if case == "mixed" { 2 } else { 0 };
            sheet.select(pos, pos);
            assert_eq!(sheet.caret(), pos);
            let insert = if case == "mixed" { "Д" } else { "🎹" };
            let now = Instant::now();
            sheet.replace(insert).unwrap();
            let ns = now.elapsed().as_nanos();
            assert_eq!(sheet.caret(), pos + insert.len());
            assert_eq!(sheet.matches().len(), expected);
            let units = sheet.to_utf16(sheet.caret());
            assert_eq!(sheet.from_utf16(units), sheet.caret());
            let rows = sheet.line_count();
            let first = sheet.line(sheet.top()).start;
            assert!(sheet.undo());
            assert_eq!(sheet.caret(), pos);
            assert_eq!(sheet.text(), original);
            assert_eq!(sheet.matches().len(), expected);
            if step >= 3 {
                println!(
                    "{case},{},{step},{pos},{units},{rows},{first},{expected},{ns}",
                    original.len()
                );
                index += 1;
            }
        }
    }
    assert_eq!(index, 357);
}
