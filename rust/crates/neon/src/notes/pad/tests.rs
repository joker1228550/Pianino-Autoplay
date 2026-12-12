use super::{MAX_BYTES, Motion::*, Pad};

#[test]
fn delete_move_and_undo_use_complete_extended_graphemes() {
    let glyphs = [
        "А\u{301}",
        "ё",
        "\r\n",
        "👩🏽‍🎤",
        "🇦🇲",
        "🇷🇺",
        "👩‍👩‍👧‍👦",
        "1️⃣",
        "\u{1100}\u{1161}\u{11a8}",
        "\u{915}\u{94d}\u{915}",
        "\r",
        "и",
        "\n",
    ];
    let text = glyphs.concat();
    let mut p = Pad::new(text.clone());
    assert_eq!(p.selection(), 0..0);
    p.backspace();
    assert!(!p.can_undo());
    for glyph in glyphs {
        let from = p.caret();
        p.move_caret(Right, true);
        assert_eq!(p.selected(), glyph);
        p.move_caret(Left, false);
        assert_eq!(p.selection(), from..from);
        p.delete();
        assert_eq!(
            p.text(),
            format!("{}{}", &text[..from], &text[from + glyph.len()..])
        );
        assert!(p.undo());
        assert_eq!(p.selection(), from..from);
        p.move_caret(Right, false);
        p.backspace();
        assert!(p.undo());
        assert_eq!(p.caret(), from + glyph.len());
    }
    assert_eq!(p.caret(), text.len());
    p.delete();
    assert_eq!(p.text(), text);
}

#[test]
fn platform_offsets_are_global_and_selection_expands_to_safe_boundaries() {
    let s = "До\r\n👩🏽‍🎤а\u{301}\n♯";
    let mut p = Pad::new(s.into());
    for (i, ch) in s.char_indices() {
        let n = s[..i].encode_utf16().count();
        for offset in 0..ch.len_utf8() {
            assert_eq!(p.to_utf16(i + offset), n);
        }
        for offset in 0..ch.len_utf16() {
            assert_eq!(p.from_utf16(n + offset), i);
        }
    }
    assert_eq!(p.from_utf16(usize::MAX), s.len());
    assert_eq!(p.to_utf16(usize::MAX), s.encode_utf16().count());
    let i = "До\r\n".len();
    p.select(i + 7, i + 1);
    assert_eq!(p.selected(), "👩🏽‍🎤");
    assert_eq!(p.caret(), i);
    assert_eq!(p.anchor(), i + "👩🏽‍🎤".len());
    p.select(i + 1, i + 1);
    assert_eq!(p.selection(), i..i);
    p.select(usize::MAX, 0);
    assert_eq!(p.selected(), s);
}

#[test]
fn splice_history_survives_joining_neighbouring_clusters_and_branching() {
    let mut p = Pad::new("👩🎤".into());
    let offset = "👩".len();
    p.select(offset, offset);
    p.replace("\u{200d}").unwrap();
    assert_eq!(p.text(), "👩‍🎤");
    assert_eq!(p.caret(), p.text().len());
    assert!(p.undo());
    assert_eq!(p.text(), "👩🎤");
    assert_eq!(p.selection(), offset..offset);
    assert!(p.redo());
    p.select_all();
    assert_eq!(p.cut(), "👩‍🎤");
    assert!(p.text().is_empty());
    assert!(p.undo());
    assert_eq!(p.selected(), "👩‍🎤");
    p.replace("ми").unwrap();
    assert!(!p.can_redo());
    assert!(!p.redo());
    assert!(p.undo());
    assert!(p.undo());
    assert!(!p.undo());
    assert_eq!(p.text(), "👩🎤");
    let mut lines = Pad::new("\rx\n".into());
    lines.select(2, 1);
    lines.delete();
    assert_eq!(lines.text(), "\r\n");
    assert_eq!(lines.caret(), 2);
    assert!(lines.undo());
    assert_eq!((lines.anchor(), lines.caret()), (2, 1));
    assert_eq!(lines.selected(), "x");
}

#[test]
fn hard_breaks_tabs_and_wide_glyphs_survive_wrapping_and_resize() {
    let mut p = Pad::new("a\t🌕Б\r\n\nДо\rF\n".into());
    p.layout(6, 2);
    let lines: Vec<_> = (0..p.line_count()).map(|i| &p.text()[p.line(i)]).collect();
    assert_eq!(lines, ["a\t🌕", "Б", "", "До", "F", ""]);
    assert_eq!(
        p.cells(0).collect::<Vec<_>>(),
        [(0..1, 0, 1), (1..2, 1, 3), (2..6, 4, 2)]
    );
    assert_eq!(p.hit(0, 2), 1);
    assert_eq!(p.hit(0, 3), 2);
    assert_eq!(p.hit(0, 4), 2);
    assert_eq!(p.hit(0, 5), 6);
    p.select_hit(0, 6, false);
    assert_eq!(p.position(p.caret()), (0, 6));
    p.select_hit(1, 0, false);
    assert_eq!(p.position(p.caret()), (1, 0));
    p.select_hit(3, 2, true);
    assert_eq!(p.selected(), "Б\r\n\nДо");
    p.layout(80, 5);
    assert_eq!(p.line_count(), 5);
    assert_eq!(p.selected(), "Б\r\n\nДо");
    assert_eq!(p.position(p.caret()), (2, 2));
    p.layout(0, 0);
    for row in 0..p.line_count() {
        for (range, col, _) in p.cells(row) {
            assert_eq!(p.hit(row, col), range.start);
        }
    }
    assert_eq!(p.line(usize::MAX), p.text().len()..p.text().len());
    assert_eq!(p.hit(usize::MAX, usize::MAX), p.text().len());
}

#[test]
fn visual_end_home_page_and_vertical_goal_are_consistent() {
    let mut p = Pad::new("абвгде\nю\n012345\nuvwxyz\n".into());
    p.layout(4, 2);
    p.move_caret(End, true);
    assert_eq!(p.selected(), "абвг");
    assert_eq!(p.position(p.caret()), (0, 4));
    p.move_caret(Home, false);
    assert_eq!(p.caret(), 0);
    p.select_hit(0, 3, false);
    p.move_caret(Down, true);
    assert_eq!(p.position(p.caret()), (1, 2));
    p.move_caret(Down, true);
    assert_eq!(p.position(p.caret()), (2, 1));
    p.move_caret(Down, true);
    assert_eq!(p.position(p.caret()), (3, 3));
    assert_eq!(p.selected(), "где\nю\n012");
    p.move_caret(Up, true);
    p.move_caret(PageUp, true);
    assert_eq!(p.position(p.caret()), (0, 3));
    assert_eq!(p.selected(), "");
    p.move_caret(PageDown, false);
    assert_eq!(p.position(p.caret()), (2, 1));
    p.move_caret(Finish, false);
    assert_eq!(p.top(), p.line_count() - 2);
    p.move_caret(Start, true);
    assert_eq!(p.selected(), p.text());
    assert_eq!(p.top(), 0);
}

#[test]
fn view_scroll_does_not_steal_selection_or_snap_back_during_paint() {
    let mut p = Pad::new("a123456789\n".repeat(100));
    p.layout(5, 4);
    p.scroll(30);
    assert_eq!(p.top(), 30);
    p.layout(5, 4);
    assert_eq!(p.top(), 30);
    let start = p.line(p.top()).start;
    p.layout(10, 4);
    assert_eq!(p.line(p.top()).start, start);
    assert_eq!(p.caret(), 0);
    p.scroll(isize::MAX);
    assert_eq!(p.top(), p.line_count() - 4);
    p.scroll(isize::MIN);
    assert_eq!(p.top(), 0);
    p.restore_top(20);
    assert_eq!(p.top(), 20);
    p.reveal();
    assert_eq!(p.top(), 0);
    p.select_all();
    p.replace("").unwrap();
    assert_eq!(p.top(), 0);
    assert_eq!(p.line_count(), 1);
}

#[test]
fn word_navigation_respects_whitespace_cyrillic_and_punctuation() {
    let mut p = Pad::new("До_1 \tми\u{301}, ре".into());
    p.move_caret(WordRight, true);
    assert_eq!(p.selected(), "До_1 \t");
    p.move_caret(Right, false);
    p.move_caret(WordRight, true);
    assert_eq!(p.selected(), "ми\u{301}");
    p.move_caret(WordLeft, false);
    assert_eq!(p.caret(), "До_1 \t".len());
    p.move_caret(WordLeft, false);
    assert_eq!(p.caret(), 0);
}

#[test]
fn search_wraps_both_ways_and_updates_after_edits_on_100k_hits() {
    let mut p = Pad::new("до ".repeat(100_000));
    p.set_query("до");
    assert_eq!(p.query(), "до");
    assert_eq!(p.matches().len(), 100_000);
    assert!(p.find_next(false));
    assert_eq!(p.selection(), 0..4);
    assert!(p.find_next(true));
    assert_eq!(p.selection(), 499995..499999);
    assert!(p.find_next(false));
    p.replace("ре").unwrap();
    assert_eq!(p.matches().len(), 99_999);
    assert!(p.undo());
    assert_eq!(p.matches().len(), 100_000);
    p.set_query("");
    assert!(!p.find_next(false));
    assert!(p.matches().is_empty());
    p.select_all();
    p.replace("е\u{301} 👩🏽‍🎤 🇷🇺\r\n").unwrap();
    for q in ["е", "👩", "🏽", "🇺", "\r", "\n"] {
        p.set_query(q);
        assert!(p.matches().is_empty());
    }
    p.set_query("\r\n");
    assert!(p.find_next(false));
    assert_eq!(p.selected(), "\r\n");
}

#[test]
fn byte_limit_is_atomic_and_allows_replacing_large_selection() {
    let mut p = Pad::new("🙂".repeat(MAX_BYTES / 4));
    p.select(0, 4);
    assert!(p.replace("🙂!").is_err());
    assert_eq!(p.selected(), "🙂");
    assert_eq!(p.text().len(), MAX_BYTES);
    assert!(!p.can_undo());
    p.replace("до").unwrap();
    assert_eq!(p.caret(), 4);
    assert_eq!(p.text().len(), MAX_BYTES);
    assert!(p.undo());
    assert!(p.replace("🙂!").is_err());
    assert!(p.can_redo());
    assert!(p.redo());
    assert_eq!(&p.text()[..4], "до");
}

#[test]
fn five_page_selection_roundtrips_clipboard_text_and_visible_row() {
    let line = "ля👩🏽‍🎤\r\n";
    let text = line.repeat(60);
    let mut p = Pad::new(text.clone());
    p.layout(8, 8);
    p.select_hit(2, 1, false);
    for page in 1..=5 {
        p.move_caret(PageDown, true);
        assert_eq!(p.top(), page * 8);
        assert_eq!(p.position(p.caret()), (page * 8 + 2, 1));
        assert_eq!(p.anchor(), line.len() * 2 + 2);
    }
    let original = p.selection();
    let cut = p.cut();
    assert_eq!(cut, text[original.clone()]);
    assert_eq!(p.text(), line.repeat(20));
    p.replace("音楽").unwrap();
    assert!(p.undo());
    assert!(p.undo());
    assert_eq!(p.selection(), original);
    assert_eq!(p.top(), 40);
    assert_eq!(p.selected(), cut);
    assert!(p.redo());
    p.replace(&cut).unwrap();
    assert_eq!(p.text(), text);
    assert!(!p.can_redo());
}

#[test]
fn long_search_crosses_visual_pages_without_inserting_newlines() {
    let needle = "я".repeat(100_000);
    let mut p = Pad::new(format!("A{needle}B"));
    p.layout(37, 6);
    p.set_query(&needle);
    assert!(p.find_next(false));
    assert_eq!(p.selection(), 1..200001);
    assert_eq!(p.selected(), needle);
    assert_eq!(p.to_utf16(p.caret()), 100001);
    assert_eq!(p.from_utf16(100001), p.caret());
}

#[test]
fn partial_cluster_match_cannot_hide_the_next_whole_flag() {
    let mut p = Pad::new("🇬🇧🇧🇧🇬🇧🇧🇧".into());
    p.set_query("🇧🇧");
    assert_eq!(p.matches(), [8..16, 24..32]);
    assert!(p.find_next(false));
    assert_eq!(p.selected(), "🇧🇧");
    assert_eq!(p.cut(), "🇧🇧");
    assert_eq!(p.text(), "🇬🇧🇬🇧🇧🇧");
    assert_eq!(p.matches().first(), Some(&(16..24)));
}

#[test]
fn query_backspace_and_display_share_whole_clusters() {
    let mut p = Pad::new(String::new());
    assert_eq!(p.query_tail(usize::MAX), "");
    assert_eq!(p.from_utf16(usize::MAX), 0);
    assert_eq!(p.to_utf16(usize::MAX), 0);
    let clusters = ["\u{301}", "й", "👩🏽‍🎤", "🇬🇧", "\r\n", "а\u{301}"];
    p.set_query(&clusters.concat());
    for n in 0..=clusters.len() {
        assert_eq!(p.query_tail(n), clusters[clusters.len() - n..].concat());
    }
    assert_eq!(p.query_tail(usize::MAX), p.query());
    let mut q = p.query().to_owned();
    for cluster in clusters.into_iter().rev() {
        assert_eq!(p.query_tail(1), cluster);
        q.truncate(q.len() - p.query_tail(1).len());
        p.set_query(&q);
    }
    assert_eq!(p.query_tail(1), "");
}

#[test]
fn random_splices_match_full_unicode_layout_and_search() {
    let mut seed = 0x94937d58a22651b2u64;
    let mut pick = |n: usize| {
        seed ^= seed << 17;
        seed ^= seed >> 7;
        seed ^= seed << 13;
        seed as usize % n
    };
    let chunks = [
        "",
        "q",
        "qq",
        "we",
        "а",
        "\r",
        "\n",
        "\r\n",
        "\t",
        "\u{301}",
        "🎹",
        "👩🏽‍🎤",
        "\u{200d}",
        "🇬",
        "🇧",
        "\u{600}",
        "\u{915}\u{94d}",
        "क",
        "가",
    ];
    let queries = ["q", "q", "", "qq", "qqq", "🇧🇧", "🎹", "\r", "\n"];
    let mut p = Pad::new("q qqq w я ".repeat(18));
    for step in 0..3000 {
        if step % 37 == 0 {
            p.layout(1 + pick(40), 1 + pick(9));
            p.set_query(queries[pick(queries.len())]);
        }
        let start = pick(p.cells.len());
        let stop = (start + pick(3)).min(p.cells.len() - 1);
        p.select(p.byte(start), p.byte(stop));
        let value = chunks[pick(chunks.len())];
        if value == p.selected() {
            continue;
        }
        let before = p.text().to_owned();
        let after = format!(
            "{}{}{}",
            &before[..p.selection().start],
            value,
            &before[p.selection().end..]
        );
        p.replace(value).unwrap();
        for phase in 0..3 {
            let expected = match phase {
                1 => {
                    assert!(p.undo());
                    &before
                }
                2 => {
                    assert!(p.redo());
                    &after
                }
                _ => &after,
            };
            let mut full = Pad::new(expected.clone());
            full.layout(p.cols, p.rows);
            full.set_query(p.query());
            assert_eq!(p.text(), expected);
            assert_eq!(p.cells, full.cells, "step {step}, phase {phase}");
            assert_eq!(p.starts, full.starts);
            assert_eq!(p.matches(), full.matches());
            assert!(p.top() < p.line_count());
            assert_eq!(p.from_utf16(p.to_utf16(p.caret())), p.caret());
        }
    }
}

#[test]
fn local_search_matches_complete_scan_at_every_edge_of_unicode_and_chords() {
    for (part, needle) in [
        ("[tu][tu]q[tu]", "[tu]"),
        ("такт тактакт такт", "такт"),
        (";этюд🎹\nэтюдэтюд", "этюд"),
        ("🎹ё 🎹ё\u{301} 🎹ё", "🎹ё"),
        ("e\u{301}ee\u{301}e", "e\u{301}"),
        ("t\r\nt\r\nt\n", "\r\n"),
        ("t\tututut", "tut"),
        ("qqqqqqqqq", "qq"),
        ("🇬🇧🇬🇧🇬🇬🇧", "🇬🇧"),
        ("[t", "[tu]"),
        ("", "🎹"),
    ] {
        let mut seed = Pad::new(part.to_owned());
        seed.set_query(needle);
        for i in 0..seed.cells.len() {
            for j in i..seed.cells.len() {
                for replacement in ["", "]", "u]", needle, "🎹", "\r", "\u{301}", "эт", "[tu]t"]
                {
                    let mut pad = seed.clone();
                    pad.select(pad.byte(j), pad.byte(i));
                    let same = pad.selected() == replacement;
                    pad.replace(replacement).unwrap();
                    for phase in 0..3 {
                        let mut full = Pad::new(pad.text().to_owned());
                        full.set_query(needle);
                        assert_eq!(
                            pad.matches(),
                            full.matches(),
                            "{part}/{needle} {i}..{j} {replacement} phase {phase}"
                        );
                        if same {
                            break;
                        }
                        if phase == 0 {
                            assert!(pad.undo());
                        }
                        if phase == 1 {
                            assert!(pad.redo());
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn crossing_the_query_size_limit_and_cutting_a_long_hit_rebuilds_search() {
    let needle = "я".repeat(99_999) + "🎹";
    let mut p = Pad::new("я".repeat(99_999));
    p.set_query(&needle);
    p.move_caret(Finish, false);
    p.replace("🎹").unwrap();
    assert_eq!(p.matches().len(), 1);
    p.replace(&needle).unwrap();
    assert_eq!(p.matches().len(), 2);
    p.select(100_000, 100_002);
    p.cut();
    assert_eq!(p.matches().len(), 1);
    assert_eq!(p.matches()[0], needle.len() - 2..needle.len() * 2 - 2);
    assert!(p.undo());
    assert_eq!(p.matches().len(), 2);
}
