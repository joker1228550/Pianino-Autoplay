pub struct Audit {
    offset: usize,
    rows: usize,
    error: String,
    report: Option<()>,
}
impl Audit {
    fn count(&self) -> usize {
        self.rows
    }
}
pub fn check(l: &Layout) -> usize {
    let mut hits = 0;
    let n = l.audit_count();
    let b = l.h - 48;
    for count in [0, 1, n, n + 1, 10_001] {
        for offset in [0, n, count.saturating_sub(1)] {
            if offset > 0 && offset >= count {
                continue;
            }
            let a = Audit {
                offset,
                rows: count,
                error: String::new(),
                report: (count > 0).then_some(()),
            };
            for (x, w, op) in [
                (36, 136, Some(Leave)),
                (190, 115, (offset != 0).then_some(Prev)),
                (316, 115, (offset + n < count).then_some(Next)),
            ] {
                for u in [x + 2, x + w / 2, x + w - 3] {
                    for dy in [-22, -16, 0, 16, 22] {
                        let (xx, yy) = (l.px(u), l.px(b + dy));
                        assert_eq!(
                            l.audit_hit(&a, xx, yy),
                            if dy.abs() <= 18 { op } else { None }
                        );
                        hits += 1;
                    }
                }
            }
        }
    }
    hits
}
