#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Ready,
    Playing,
    Paused,
}
enum Repeat {
    Off,
    One,
    All,
}
struct Queue {
    items: Vec<()>,
    repeat: Repeat,
    shuffle: bool,
    current: Option<usize>,
}
pub struct Deck {
    queue: Queue,
    cursor: usize,
    phase: Phase,
}
impl Deck {
    fn selected(&self) -> Option<usize> {
        self.queue.items.get(self.cursor).map(|_| self.cursor)
    }
}

pub fn check(l: &Layout) -> usize {
    let mut hits = 0;
    for count in [0usize, 1, 10_000] {
        for cursor in [0, count / 2, count.saturating_sub(1)] {
            for (phase, repeat, shuffle) in [
                (Phase::Ready, Repeat::Off, false),
                (Phase::Playing, Repeat::One, true),
                (Phase::Paused, Repeat::All, false),
            ] {
                let d = Deck {
                    queue: Queue {
                        items: vec![(); count],
                        repeat,
                        shuffle,
                        current: match phase {
                            Phase::Ready => None,
                            Phase::Playing => (count > 0).then_some(0),
                            Phase::Paused => (count > 0).then_some(cursor),
                        },
                    },
                    cursor,
                    phase: if count == 0 { Phase::Ready } else { phase },
                };
                let mut point = |x: i32, y: i32, expected| {
                    let (xx, yy) = (l.px(x), l.px(y));
                    assert!((0..l.width).contains(&xx) && (0..l.height).contains(&yy));
                    assert_eq!(l.queue_hit(&d, xx, yy), expected);
                    hits += 1;
                };
                let buttons = l.queue_buttons(&d);
                for action in [
                    Cycle, Shuffle, Slower, Faster, Remove, Back, Previous, Next, Stop, Pause, Play,
                ] {
                    assert!(buttons.iter().any(|b| b.0 == action));
                }
                for (a, x, y, w, _) in buttons {
                    assert!(x >= 36 && x + w <= l.w - 36 && w > 0);
                    for u in [x + 2, x + w / 2, x + w - 3] {
                        for v in [y - 16, y, y + 16] {
                            point(u, v, Some(a));
                        }
                    }
                }
                let n = l.queue_count();
                for k in 0..n {
                    let i = cursor / n * n + k;
                    let y = TOP + k as i32 * STEP;
                    for v in [y + 2, y + STEP / 2, y + STEP - 4] {
                        for u in [40, l.w / 2, l.w - 40] {
                            point(u, v, (i < count).then_some(Row(i)));
                        }
                    }
                }
                point(480, 94, None); // speed readout
                point(55, TOP - 3, None);
                point(32, TOP + 12, None);
                point(l.w - 32, TOP + 12, None);
                point(55, l.h - 92, None);
            }
        }
    }
    hits
}
