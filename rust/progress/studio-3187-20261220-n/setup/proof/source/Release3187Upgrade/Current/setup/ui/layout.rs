//! Geometry follows measured native text. All sizes are physical client pixels;
//! DPI is only spacing, never a replacement for measuring the assigned font.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub(super) struct Metrics {
    pub dpi: i32,
    pub line: i32,
    pub heading: i32,
    pub channel: i32,
    pub labels: [i32; 3],
    pub buttons: [i32; 9],
}

pub(super) struct Layout {
    pub controls: Vec<(usize, Bounds)>,
    pub minimum_height: i32,
}

pub(super) fn arrange(width: i32, height: i32, m: &Metrics) -> Layout {
    let px = |v: i32| (v * m.dpi / 96).max(1);
    let (pad, gap) = (px(22), px(8));
    let space = (width - pad * 2).max(1);
    let field = m.line + px(12);
    let button_height = m.line + px(18);
    let button_width = |id: usize| (m.buttons[id - 201] + px(24)).max(px(90));
    let mut controls = Vec::with_capacity(19);
    let mut place = |id, x, y, w, h| {
        controls.push((
            id,
            Bounds {
                x,
                y,
                width: w,
                height: h,
            },
        ))
    };
    let mut y = px(18);
    place(300, pad, y, space, m.heading);
    y += m.heading + gap;
    place(301, pad, y, space, m.channel);
    y += m.channel + px(14);
    for (index, (label, edit)) in [(310, 101), (311, 102), (312, 103)].into_iter().enumerate() {
        place(label, pad, y, space, m.labels[index]);
        y += m.labels[index] + px(5);
        if edit == 101 {
            let browse = button_width(201);
            place(edit, pad + 2, y + 2, space - browse - gap - 4, field - 4);
            place(201, width - pad - browse, y, browse, field);
        } else {
            place(edit, pad + 2, y + 2, space - 4, field - 4);
        }
        y += field + px(11);
    }
    let rows = |ids: [usize; 4]| {
        if ids.into_iter().map(button_width).sum::<i32>() + gap * 3 <= space {
            1
        } else {
            2
        }
    };
    let upper = [202, 203, 206, 207];
    let lower = [204, 205, 209, 208];
    let upper_rows = rows(upper);
    let lower_rows = rows(lower);
    let mut row = |ids: [usize; 4], count: i32, top: i32| {
        let columns = 4 / count;
        for r in 0..count {
            let group = &ids[(r * columns) as usize..((r + 1) * columns) as usize];
            let base: i32 = group.iter().map(|&id| button_width(id)).sum();
            let extra = (space - base - gap * (columns - 1)).max(0) / columns;
            let mut x = pad;
            for (column, &id) in group.iter().enumerate() {
                let w = if column + 1 == group.len() {
                    width - pad - x
                } else {
                    button_width(id) + extra
                };
                place(id, x, top + r * (button_height + gap), w, button_height);
                x += w + gap;
            }
        }
    };
    row(upper, upper_rows, y);
    y += upper_rows * (button_height + gap) + px(7);
    place(303, pad, y, space, m.line);
    y += m.line + px(6);
    let footer_height = lower_rows * button_height + (lower_rows - 1) * gap;
    let body_minimum = m.line * 3 + px(12);
    let minimum_height = y + body_minimum + px(16) + footer_height + pad;
    let footer = (height - pad - footer_height).max(y + body_minimum + px(16));
    place(302, pad + 2, y + 2, space - 4, footer - px(16) - y - 4);
    let columns = 4 / lower_rows;
    for r in 0..lower_rows {
        let group = &lower[(r * columns) as usize..((r + 1) * columns) as usize];
        let base: i32 = group.iter().map(|&id| button_width(id)).sum();
        let extra = (space - base - gap * (columns - 1)).max(0) / columns;
        let mut x = pad;
        for (column, &id) in group.iter().enumerate() {
            let w = if column + 1 == group.len() {
                width - pad - x
            } else {
                button_width(id) + extra
            };
            place(id, x, footer + r * (button_height + gap), w, button_height);
            x += w + gap;
        }
    }
    Layout {
        controls,
        minimum_height,
    }
}
