pub struct Card {
    editing: Option<Action>,
    all_checked: bool,
}

pub fn check_card(l: &Layout) -> usize {
    let mut hits = 0;
    for all_checked in [false, true] {
        for editing in [
            None,
            Some(TagAdd),
            Some(TagRemove),
            Some(TagReplace),
            Some(Number),
        ] {
            let card = Card {
                editing,
                all_checked,
            };
            let buttons = l.detail_buttons(&card);
            let expected: &[Action] = match editing {
                Some(a) => &[Back, a],
                None => &[Back, TagAdd, TagRemove, TagReplace, Number, Verified],
            };
            assert_eq!(buttons.len(), expected.len());
            for &action in expected {
                assert!(buttons.iter().any(|b| b.0 == action));
            }
            let mut point = |x: i32, y: i32, expected| {
                let (xx, yy) = (l.px(x), l.px(y));
                assert!((0..l.width).contains(&xx) && (0..l.height).contains(&yy));
                assert_eq!(l.detail_hit(&card, xx, yy), expected);
                hits += 1;
            };
            for (a, x, y, w, _) in buttons {
                assert!(x >= 36 && x + w <= l.w - 36 && w > 0);
                for u in [x + 2, x + w / 2, x + w - 3] {
                    for v in [y - 16, y, y + 16] {
                        point(u, v, Some(a));
                    }
                }
                point(x + w / 2, y - 22, None);
                point(x + w / 2, y + 22, None);
            }
            point(32, l.h - 48, None);
            point(l.w - 32, l.h - 48, None);
            point(l.w / 2, TOP + 20, None);
        }
    }
    hits
}
