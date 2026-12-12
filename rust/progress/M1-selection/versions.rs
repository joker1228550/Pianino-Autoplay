pub struct Panel {
    selected: usize,
    name: Option<String>,
    rows: Vec<()>,
}
pub fn check(l: &Layout) -> usize {
    let mut hits = 0;
    let (x, y) = l.versions_button();
    assert!(l.versions_hit(l.px(x + 50), l.px(y + 17)));
    assert!(!l.music_entry_hit(l.px(x + 50), l.px(y + 17)));
    for count in [0usize, 1, 128] {
        for selected in [0, count / 2, count.saturating_sub(1)] {
            for name in [None, Some(String::new())] {
                let p = Panel {
                    name,
                    selected,
                    rows: vec![(); count],
                };
                let mut point = |x: i32, y: i32, expected| {
                    let (xx, yy) = (l.px(x), l.px(y));
                    assert!((0..l.width).contains(&xx) && (0..l.height).contains(&yy));
                    assert_eq!(l.version_hit(&p, xx, yy), expected);
                    hits += 1;
                };
                for (a, x, w, _) in l.version_buttons(p.name.is_some()) {
                    assert!(x >= 36 && x + w <= l.w - 36 && w > 0);
                    for u in [x + 2, x + w / 2, x + w - 3] {
                        for v in [l.h - 67, l.h - 48, l.h - 30] {
                            point(u, v, Some(a));
                        }
                    }
                }
                let n = l.version_count();
                for k in 0..n {
                    let index = selected / n * n + k;
                    let active = index < count && p.name.is_none();
                    let y = FIRST + k as i32 * STRIDE;
                    for v in [y + 2, y + STRIDE / 2, y + STRIDE - 4] {
                        for u in [40, l.w / 2, l.w - 40] {
                            point(u, v, active.then_some(Row(index)));
                        }
                    }
                }
                point(55, FIRST - 3, None);
                point(55, l.h - 92, None);
            }
        }
    }
    hits
}
