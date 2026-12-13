struct Summary {
    rows: Vec<()>,
    importing: bool,
    incomplete: bool,
}
impl Summary {
    fn incomplete(&self) -> bool {
        self.incomplete
    }
}
pub struct Transfer {
    stage: Stage,
    summary: Option<Summary>,
    offset: usize,
    last: bool,
}

fn check_state(l: &Layout, t: &Transfer) -> usize {
    let page = l.transfer_count();
    let count = t.summary.as_ref().map_or(0, |s| s.rows.len());
    let bottom = l.h - 48;
    let pager = count > page || t.offset != 0;
    let commit = t.summary.is_some() && matches!(t.stage, Stage::Preview | Stage::Report);
    let retry = t.stage == Stage::Report && t.summary.as_ref().is_some_and(|s| s.incomplete);
    let mut visible = vec![Shown, Full, Import, Last, Leave];
    if pager {
        visible.extend([Prev, Next]);
    }
    if commit {
        visible.push(Apply);
    }
    if retry {
        visible.push(Retry);
    }
    let buttons = l.transfer_buttons(t);
    assert_eq!(buttons.iter().map(|b| b.0).collect::<Vec<_>>(), visible);
    // The command cycle must skip exactly the disabled controls.
    let mut active = vec![];
    if t.stage != Stage::Applying {
        active.extend([Shown, Full, Import]);
        if t.last {
            active.push(Last);
        }
        active.push(Leave);
        if t.offset != 0 {
            active.push(Prev);
        }
        if t.offset + page < count {
            active.push(Next);
        }
        if commit {
            active.push(Apply);
            let label = match t.stage {
                Stage::Report => "Сохранить отчёт…",
                Stage::Preview if t.summary.as_ref().unwrap().importing => "Импортировать",
                _ => "Сохранить ZIP",
            };
            assert_eq!(buttons.iter().find(|b| b.0 == Apply).unwrap().4, label);
        }
        if retry {
            active.push(Retry);
            assert_eq!(buttons.last().unwrap().4, "Повторить");
        }
    }
    assert_eq!(l.transfer_actions(t), active);
    let mut hits = 0;
    let mut point = |x: i32, y: i32, action: Option<Command>| {
        let (xx, yy) = (l.px(x), l.px(y));
        assert!((0..l.width).contains(&xx) && (0..l.height).contains(&yy));
        let expected = action.filter(|a| active.contains(a));
        assert_eq!(
            l.transfer_hit(t, xx, yy),
            expected,
            "{:?} {x} {y} {count} offset={}",
            t.stage,
            t.offset
        );
        hits += 1;
    };
    for (a, x, y, w, _) in buttons {
        assert!(x >= 36 && x + w <= l.w - 36 && w > 0);
        for u in [x + 2, x + w / 2, x + w - 3] {
            for v in [y - 16, y, y + 16] {
                point(u, v, Some(a));
            }
        }
    }
    // Also probe the footprints of absent buttons, independently from
    // the production coordinates. Applying must suppress all commands.
    for (a, x, y) in [
        (Shown, 130, 94),
        (Full, 330, 94),
        (Import, 540, 94),
        (Last, l.w - 105, 94),
        (Leave, 100, bottom),
        (Prev, 240, bottom),
        (Next, 355, bottom),
        (Apply, l.w - 135, bottom),
        (Retry, l.w - 338, bottom),
    ] {
        point(x, y, Some(a));
    }
    for x in [235, 435, 643] {
        point(x, 94, None);
    }
    for x in [180, 299, 420, l.w - 251] {
        point(x, bottom, None);
    }
    point(100, TOP + 12, None);
    point(l.w / 2, l.h - 87, None);
    hits
}

pub fn check(l: &Layout) -> usize {
    let mut hits = 0;
    let page = l.transfer_count();
    assert!(page >= 1 && TOP + page as i32 * STEP <= l.h - 110);
    // After resizing a compact client, a five-row report may fit on
    // one page even though it is still scrolled to its final row.
    let compact = Layout::new(850, 500, 96).transfer_count();
    if page > compact {
        let mut t = Transfer {
            stage: Stage::Report,
            last: true,
            offset: compact,
            summary: Some(Summary {
                rows: vec![(); compact + 1],
                importing: true,
                incomplete: true,
            }),
        };
        hits += check_state(l, &t);
        t.offset = t.offset.saturating_sub(page);
        assert_eq!(t.offset, 0);
        hits += check_state(l, &t);
    }
    for last in [false, true] {
        for stage in [Stage::Idle, Stage::Error, Stage::Checking, Stage::Applying] {
            hits += check_state(
                l,
                &Transfer {
                    stage,
                    last,
                    offset: 0,
                    summary: None,
                },
            );
        }
        for (stage, importing, incomplete) in [
            (Stage::Preview, false, false),
            (Stage::Preview, true, false),
            (Stage::Applying, true, false),
            (Stage::Applying, true, true),
            (Stage::Done, false, false),
            (Stage::Done, true, false),
            (Stage::Done, true, true),
            (Stage::Report, true, false),
            (Stage::Report, true, true),
        ] {
            for count in [0, 1, page, page + 1, 2 * page, 10_256] {
                let mut t = Transfer {
                    stage,
                    last,
                    offset: 0,
                    summary: Some(Summary {
                        rows: vec![(); count],
                        importing,
                        incomplete,
                    }),
                };
                let end = count.saturating_sub(1) / page * page;
                for offset in [0, page, end].into_iter().take((end / page + 1).min(3)) {
                    t.offset = offset;
                    hits += check_state(l, &t);
                }
            }
        }
    }
    hits
}
