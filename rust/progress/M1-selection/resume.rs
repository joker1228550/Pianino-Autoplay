pub fn check(l: &Layout) -> usize {
    let mut checks = 0;
    let buttons = l.resume_buttons();
    for (i, &(cmd, x, y, width, _)) in buttons.iter().enumerate() {
        assert!(x >= 36 && x + width <= l.w - 36 && y > 64 && y + 20 < l.h);
        for &(_, l2, y2, w2, _) in &buttons[..i] {
            assert!(x + width <= l2 || l2 + w2 <= x || (y2 - y).abs() > 40);
        }
        for u in [x + 2, x + width / 2, x + width - 3] {
            for dy in [-20, -16, 0, 16, 20] {
                let (px, py) = (l.px(u), l.px(y + dy));
                assert!((0..l.width).contains(&px) && (0..l.height).contains(&py));
                assert_eq!(l.resume_hit(px, py), (dy.abs() < 18).then_some(cmd));
                checks += 1;
            }
        }
        for u in [x - 3, x + width + 3] {
            assert_eq!(l.resume_hit(l.px(u), l.px(y)), None);
            checks += 1;
        }
    }
    checks
}
