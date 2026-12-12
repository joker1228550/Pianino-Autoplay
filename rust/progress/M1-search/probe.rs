//! Standalone Linux x86-64 test only. ICU is not linked into the application.
//! Run with sh progress/M1-search/check.sh from rust/.
#![allow(dead_code, unused_imports)]
mod pad;
use pad::Pad;
use std::ptr::{null, null_mut};
type Opaque = *mut std::ffi::c_void;
unsafe extern "C" {
    fn ubrk_open_76(ty: i32, locale: *const u8, text: *const u16, n: i32, err: *mut i32) -> Opaque;
    fn ubrk_close_76(b: Opaque);
    fn ubrk_setUText_76(b: Opaque, t: Opaque, err: *mut i32);
    fn ubrk_first_76(b: Opaque) -> i32;
    fn ubrk_next_76(b: Opaque) -> i32;
    fn utext_openUTF8_76(u: Opaque, bytes: *const u8, n: i64, e: *mut i32) -> Opaque;
    fn utext_close_76(u: Opaque) -> Opaque;
}
fn check(p: &Pad, seq: usize, step: usize) {
    let (text, q) = (p.text(), p.query());
    let mut hit = vec![];
    let mut lim = 0;
    let mut ends = vec![false; text.len() + 1];
    // SAFETY: ICU 76 C ABI. The iterator and UText stay on this thread.
    // text is valid UTF-8 borrowed until both handles close. BreakIterator
    // retains a shallow clone of the UText, so close it first. No callbacks.
    unsafe {
        let mut err = 0;
        let b = ubrk_open_76(0, c"root".as_ptr() as _, null(), 0, &mut err);
        assert!(err <= 0 && !b.is_null());
        let t = utext_openUTF8_76(null_mut(), text.as_ptr(), text.len() as i64, &mut err);
        assert!(err <= 0 && !t.is_null());
        ubrk_setUText_76(b, t, &mut err);
        assert!(err <= 0);
        let mut k = ubrk_first_76(b);
        while k >= 0 {
            ends[k as usize] = true;
            k = ubrk_next_76(b);
        }
        ubrk_close_76(b);
        utext_close_76(t);
    }
    for i in 0..text.len() {
        let e = i + q.len();
        if !q.is_empty() && i >= lim && ends[i] && e <= text.len() && ends[e] && text[i..e] == *q {
            hit.push(i..e);
            lim = e;
        }
    }
    assert_eq!(
        p.matches(),
        hit,
        "seq={seq}, step={step}, text={text:?} q={q:?}"
    );
}
fn main() {
    let mut seed = 0xb92244E227779813u64;
    let mut ran = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize % n
    };
    let tok = [
        "a",
        "b",
        "a",
        "ab",
        "ab",
        "aba",
        "a",
        "b",
        "α",
        "я",
        "ёж",
        "и\u{306}",
        "\u{306}",
        "\u{301}",
        "\t",
        "\r",
        "\n",
        "\r\n",
        "\u{600}",
        "\u{200d}",
        "\u{fe0f}",
        "🧑",
        "🏽",
        "👩🏽‍🎤",
        "🎹",
        "🇬",
        "🇧",
        "🇬🇧",
        "🇬🇬🇬",
        "ᄋ",
        "ᅧ",
        "ᆮ",
        "가",
        "क",
        "क्",
        "ष",
        "\u{94d}",
        "[tu]",
        "[t",
        "u]",
        "1️⃣",
    ];
    let mut checked = 0;
    let mut counts = [0; 3];
    for seq in 0..8500 {
        let m = if seq % 3 == 0 { 8 } else { tok.len() };
        let mut p = Pad::new((0..ran(70)).map(|_| tok[ran(m)]).collect());
        let initial = match seq % 7 {
            0 => "aa",
            1 => "abab",
            2 => "a",
            3 => "ab",
            4 => "🇬🇧",
            5 => "[tu]",
            _ => "e\u{301}",
        };
        p.set_query(initial);
        check(&p, seq, 999);
        checked += 1;
        for step in 0..25 {
            if ran(4) == 0 {
                let s = p.text();
                let mut cuts: Vec<usize> = s.char_indices().map(|(a, _)| a).collect();
                cuts.push(s.len());
                let j = ran(cuts.len());
                let q = if ran(2) == 0 {
                    s[cuts[j]..cuts[(j + 1 + ran(6)).min(cuts.len() - 1)]].to_owned()
                } else {
                    (0..1 + ran(3)).map(|_| tok[ran(m)]).collect()
                };
                p.set_query(&q);
            }
            let i = ran(p.text().len() + 1);
            let k = if ran(4) == 0 {
                ran(p.text().len() + 1)
            } else {
                (i + ran(4)).min(p.text().len())
            };
            if ran(2) == 0 {
                p.select(i, k)
            } else {
                p.select(k, i)
            };
            let insert = if ran(4) == 0 {
                p.query().to_owned()
            } else {
                (0..ran(4)).map(|_| tok[ran(m)]).collect()
            };
            let change = insert != p.selected();
            p.replace(&insert).unwrap();
            check(&p, seq, step);
            checked += 1;
            if !change {
                continue;
            }
            let q = p.query().as_bytes();
            let border = (1..q.len()).any(|i| q[..i] == q[q.len() - i..]);
            counts[if border {
                0
            } else if q.len() == 1 {
                1
            } else {
                2
            }] += 1;
            assert!(p.undo());
            check(&p, seq, step);
            checked += 1;
            assert!(p.redo());
            check(&p, seq, step);
            checked += 1;
        }
    }
    assert_eq!(checked, 620308);
    assert_eq!(counts[0], 40376);
    assert_eq!(counts.iter().sum::<usize>(), 199654);
    println!("OK {checked} states. Edits [self-overlapping, one byte, other]={counts:?}");
    large_documents();
}
fn large_documents() {
    let mut checks = 0;
    for anchor in [0usize, 1, 4095, 4096, 4097, 1_100_000, 1_699_500] {
        let q = format!("[{}🎹]", "я".repeat(99997));
        let f = format!(
            "{}{}{}",
            "x".repeat(anchor),
            q,
            "u".repeat(2_000_000 - anchor - q.len())
        );
        let mut pad = Pad::new(f);
        assert_eq!(q.chars().count(), 100000);
        assert_eq!(pad.text().len(), 2000000);
        pad.set_query(&q);
        assert_eq!(pad.query(), q);
        check(&pad, anchor, 0);
        checks += 1;
        for (i, k, z) in [
            (anchor + 17, anchor + 17_090, "е\u{301}"),
            (anchor + 1, anchor + 1 + 16_386, &"я".repeat(8193)),
            (anchor + q.len(), anchor + q.len() - 1, "a"),
            (anchor + q.len(), anchor, ""),
            (anchor + 4, anchor + 1, "\u{600}"),
            (anchor + 4, anchor, "q"),
        ] {
            pad.select(i, k);
            if pad.selected() == z {
                continue;
            }
            pad.replace(z).unwrap();
            check(&pad, anchor, i);
            assert!(pad.undo());
            check(&pad, anchor, i);
            assert!(pad.redo());
            check(&pad, anchor, i);
            assert!(pad.undo());
            check(&pad, anchor, i);
            checks += 4;
        }
    }
    assert_eq!(checks, 147);
    println!("OK {checks} states of 2,000,000-byte text, q=100,000 Unicode scalars");
}
