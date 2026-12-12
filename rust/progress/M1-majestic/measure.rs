//! Local CPU check from rust/. Project import and disk I/O are outside the timed region.
use pianino_assist::majestic::{Key, Tempo, prepare};
use pianino_midi::{Project, project_file::sha256};
use std::{env, fs, hint::black_box, time::Instant};

fn main() {
    let keys = b"1!2@34$5%6^78*9(0qQwWeErtTyYuiIoOpPasSdDfgGhHjJklLzZxcCvVbBnm";
    let mut layout = [None; 128];
    for (i, c) in keys.iter().copied().enumerate() {
        let sym = b"!@#$%^&*()".iter().position(|v| *v == c);
        let code = sym.map_or(c.to_ascii_lowercase(), |i| b"1234567890"[i]);
        layout[i + 36] = Some(Key {
            code,
            shift: sym.is_some() || c.is_ascii_uppercase(),
        });
    }
    for name in env::args().skip(1) {
        let original = fs::read(&name).unwrap();
        let p = Project::new(&original).unwrap();
        let result = prepare(&p, &layout, Tempo::AllowSlower).unwrap();
        let expected = result.midi().unwrap();
        let runs = if p.song().notes.len() >= 10000 {
            11
        } else {
            101
        };
        let mut times = Vec::new();
        for _ in 0..runs {
            let start = Instant::now();
            let out = prepare(black_box(&p), &layout, Tempo::AllowSlower).unwrap();
            times.push(start.elapsed().as_nanos());
            assert_eq!(out.midi().unwrap(), expected);
        }
        times.sort_unstable();
        assert_eq!(p.bytes(), original);
        let sha = sha256(expected)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        println!(
            "{} {} → {} notes, {}%, {:.3} → {:.3} ms estimated lateness, {} runs, median {:.3} ms, max {:.3} ms, {}",
            std::path::Path::new(&name)
                .file_name()
                .unwrap()
                .to_string_lossy(),
            p.song().notes.len(),
            result.song.notes.len(),
            result.report.speed,
            result.report.before.late_us as f64 / 1e3,
            result.report.after.late_us as f64 / 1e3,
            runs,
            times[runs / 2] as f64 / 1e6,
            times[runs - 1] as f64 / 1e6,
            sha
        );
    }
}
