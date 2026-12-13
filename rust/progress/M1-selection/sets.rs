struct Library(Vec<()>);
impl Library {
    fn sets(&self) -> &[()] {
        &self.0
    }
}
pub struct Panel {
    lib: Library,
}
pub struct Picker {
    current: usize,
    editing: Option<SetAction>,
    deleting: bool,
}

pub fn check(l: &Layout) -> usize {
    let mut hits = 0;
    let bottom = l.h - 48;
    for count in [0usize, 1, 256] {
        let p = Panel {
            lib: Library(vec![(); count]),
        };
        for current in [0, count / 2, count.saturating_sub(1)] {
            for (editing, deleting) in [
                (None, false),
                (None, true),
                (Some(Create), false),
                (Some(Save), false),
                (Some(Rename), false),
            ] {
                if count == 0 && (deleting || editing == Some(Rename)) {
                    continue;
                }
                let picker = Picker {
                    current,
                    editing,
                    deleting,
                };
                let mut point = |x: i32, y: i32, expected| {
                    let (xx, yy) = (l.px(x), l.px(y));
                    assert!((0..l.width).contains(&xx) && (0..l.height).contains(&yy));
                    assert_eq!(l.sets_hit(&p, &picker, xx, yy), expected);
                    hits += 1;
                };
                let buttons = l.sets_buttons(&picker);
                // Independently pin the pointer positions in the compact client.
                let expected: &[_] = match editing {
                    Some(a) => &[(Back, 95, bottom), (a, 230, bottom)],
                    None => &[
                        (Create, 95, 94),
                        (Save, 250, 94),
                        (Rename, 417, 94),
                        (Delete, 574, 94),
                        (Restore, 747, 94),
                        (Back, 95, bottom),
                        (Open, 230, bottom),
                        (AddMarked, 365, bottom),
                        (AddVisible, 500, bottom),
                        (Move, 640, bottom),
                        (Exclude, 775, bottom),
                    ],
                };
                assert_eq!(buttons.len(), expected.len());
                for &(a, x, y) in expected {
                    assert!(buttons.iter().any(|b| b.0 == a));
                    if matches!(l.w, 850 | 880) {
                        point(x, y, Some(a));
                    }
                }
                for (a, x, y, w, _) in buttons {
                    assert!(x >= 36 && x + w <= l.w - 36 && w > 0);
                    for u in [x + 2, x + w / 2, x + w - 3] {
                        for v in [y - 16, y, y + 16] {
                            point(u, v, Some(a));
                        }
                    }
                    point(x + w / 2, y + 22, None);
                }
                let n = l.sets_count();
                for k in 0..n {
                    let i = current / n * n + k;
                    let row = (i < count && editing.is_none()).then_some(Row(i));
                    let y = TOP + k as i32 * STEP;
                    for v in [y + 2, y + STEP / 2, y + STEP - 4] {
                        for u in [40, 210, l.w - 40] {
                            point(u, v, row);
                        }
                    }
                }
                point(55, TOP - 3, None);
                point(32, TOP + 20, None);
                point(l.w - 32, TOP + 20, None);
                point(55, l.h - 92, None);
                if editing.is_some() {
                    point(95, 94, None);
                    point(l.w - 86, bottom, None);
                }
            }
        }
    }
    hits
}
