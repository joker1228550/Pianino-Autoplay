struct View {
    rows: Vec<()>,
    current: usize,
    alphabetical: bool,
}
impl View {
    fn all_marked(&self) -> bool {
        self.alphabetical
    }
}
pub struct Panel {
    arranging: bool,
    name: Option<String>,
    view: View,
}
impl Panel {
    fn saving(&self) -> bool {
        self.view.alphabetical
    }
    fn clearing(&self) -> bool {
        self.view.alphabetical
    }
    fn busy(&self) -> bool {
        false
    }
    fn removing(&self) -> bool {
        false
    }
    fn changed(&self) -> bool {
        self.view.alphabetical
    }
}
pub fn check(l: &Layout) -> usize {
    let mut hits = 0;
    let (x, y) = l.music_pos();
    assert!(l.music_entry_hit(l.px(x + 66), l.px(y + 17)));
    assert!(!l.versions_hit(l.px(x + 66), l.px(y + 17)));
    for count in [0usize, 1, 10_000] {
        for current in [0, count / 2, count.saturating_sub(1)] {
            for arranging in [true, false] {
                for name in [None, Some(String::new())] {
                    let p = Panel {
                        name,
                        arranging,
                        view: View {
                            rows: vec![(); count],
                            current,
                            alphabetical: current > 0,
                        },
                    };
                    let mut point = |x: i32, y: i32, expected| {
                        let (xx, yy) = (l.px(x), l.px(y));
                        assert!((0..l.width).contains(&xx) && (0..l.height).contains(&yy));
                        assert_eq!(l.music_hit(&p, xx, yy), expected);
                        hits += 1;
                    };
                    let buttons = l.music_buttons(&p);
                    for action in [
                        Add, Folder, Search, All, Reset, Details, Review, Sets, Arrange,
                    ] {
                        assert_eq!(buttons.iter().any(|b| b.0 == action), p.name.is_none());
                    }
                    for a in [Up, Down, Clear, Restore, Duplicates, Locate, SaveStudio] {
                        assert_eq!(
                            buttons.iter().any(|b| b.0 == a),
                            p.name.is_none() && arranging
                        );
                    }
                    for a in [Undo, Open, Remove, Favorite, Insert, Append, Archive, Queue] {
                        assert_eq!(
                            buttons.iter().any(|b| b.0 == a),
                            p.name.is_none() && !arranging
                        );
                    }
                    point(
                        400,
                        32,
                        p.name
                            .is_none()
                            .then_some(if arranging { Duplicates } else { Insert }),
                    );
                    point(108, 94, p.name.is_none().then_some(Add));
                    point(135, 94, None);
                    point(186, 94, p.name.is_none().then_some(Folder));
                    point(239, 94, None);
                    point(340, 94, p.name.is_none().then_some(Search));
                    point(232, 32, p.name.is_none().then_some(Session));
                    point(780, 130, p.name.is_none().then_some(Arrange));
                    // Keep a direct route to import even in an empty library.
                    // The ZIP target sits between append and queue in the minimum client.
                    point(
                        608,
                        32,
                        p.name
                            .is_none()
                            .then_some(if arranging { Locate } else { Archive }),
                    );
                    point(558, 32, (p.name.is_none() && arranging).then_some(Locate));
                    point(658, 32, (p.name.is_none() && arranging).then_some(Locate));
                    if arranging {
                        point(751, 32, p.name.is_none().then_some(SaveStudio));
                    }
                    point(608, 10, None);
                    point(608, 54, None);
                    for (a, x, y, w, _) in buttons {
                        let dy = if matches!(a, All | Reset | Details | Review | Arrange) {
                            10
                        } else {
                            16
                        };
                        assert!(x >= 36 && x + w <= l.w - 36 && w > 0);
                        for u in [x + 2, x + w / 2, x + w - 3] {
                            for v in [y - dy, y, y + dy] {
                                point(u, v, Some(a));
                            }
                        }
                    }
                    let n = l.music_count();
                    for k in 0..n {
                        let index = current / n * n + k;
                        let active = index < count && p.name.is_none();
                        let y = TOP + k as i32 * HEIGHT;
                        for v in [y + 2, y + HEIGHT / 2, y + HEIGHT - 3] {
                            point(55, v, active.then_some(Mark(index)));
                            point(95, v, active.then_some(Cover(index)));
                            point(136, v, active.then_some(Row(index)));
                            point(l.w - 40, v, active.then_some(Row(index)));
                        }
                    }
                    point(55, TOP - 3, None);
                    point(55, l.h - 92, None);
                }
            }
        }
    }
    hits
}
