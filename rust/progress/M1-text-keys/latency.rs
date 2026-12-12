use crate::notes::pad;
use std::time::Instant;
pub fn run() {
    for items in [5000, 50000, 100000, 500000, 999990] {
        let start = Instant::now();
        let mut p = pad::Pad::new("q ".repeat(items));
        p.layout(59, 9);
        let build = start.elapsed().as_micros();
        let start = Instant::now();
        p.set_query("q");
        assert_eq!(p.matches().len(), items);
        let query = start.elapsed().as_micros();
        let mut times = vec![];
        for k in 0..51 {
            let i = 2 * (k * 17359 % items);
            p.select(i, i);
            let at = Instant::now();
            p.replace("🎹").unwrap();
            times.push(at.elapsed().as_micros());
            assert_eq!(p.matches().len(), items);
            assert_eq!(p.caret(), i + 4);
            assert!(p.undo());
            assert_eq!(p.text().len(), items * 2);
            assert_eq!(p.caret(), i);
        }
        times.sort();
        println!(
            "bytes={} init={build}us find={query}us insert+update_active_search p50={}us p95={}us max={}us",
            items * 2,
            times[25],
            times[48],
            times[50]
        );
    }
}
