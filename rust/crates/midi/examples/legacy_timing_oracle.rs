//! Bounded production-Rules exporter for the independently executed old CLR
//! methods. It never opens a user profile, music library or output device.
use pianino_midi::legacy::timing::{Direction, Pause, Rules};
use std::{
    fs::OpenOptions,
    io::{BufWriter, Write},
    path::PathBuf,
};

const HEADER: &str = "id\tdirection\tmode\tnormal_before\tfast_before\tpause_before\tmanual_before\tstandard_present\tnormal_after\tfast_after\tshort_ms\tlong_ms\textended_ms\tspace_ms\tat_ms\tmanual_chars";
const VALUES: [u32; 17] = [
    0, 1, 2, 5, 15, 25, 45, 55, 65, 95, 105, 999, 3_272_727, 3_272_728, 3_599_985, 3_599_999,
    3_600_000,
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(args.next().ok_or("Pass an unused TSV output path")?);
    if args.next().is_some() {
        return Err("Pass only the TSV output path".into());
    }
    let mut out = BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path)?);
    writeln!(out, "{HEADER}")?;
    let mut count = 0;
    for (label, direction) in [("slower", Direction::Slower), ("faster", Direction::Faster)] {
        for mode in ["all", "plain", "pauses"] {
            for value in VALUES {
                for manual in [false, true] {
                    for present in [true, false] {
                        if !present && value != 55 {
                            continue;
                        }
                        let normal = value.max(1);
                        let fast = (3_600_000 - value).max(1);
                        let mut rules = Rules {
                            normal_ms: normal,
                            fast_ms: fast,
                            hold_ms: 81,
                            delays: [' ', ',', ':', ';', '@']
                                .into_iter()
                                .filter(|c| present || matches!(c, ' ' | '@'))
                                .map(|character| Pause {
                                    character,
                                    milliseconds: value,
                                    manual,
                                })
                                .collect(),
                            mappings: vec![('q', 'w')],
                        };
                        if mode == "pauses" {
                            rules.nudge_pauses(direction)?;
                        } else {
                            rules.nudge(direction, mode == "all")?;
                        }
                        assert_eq!(rules.hold_ms, 81);
                        assert_eq!(rules.mappings, [('q', 'w')]);
                        let delay = |c| {
                            rules
                                .delays
                                .iter()
                                .find(|p| p.character == c)
                                .map_or_else(|| "-".into(), |p| p.milliseconds.to_string())
                        };
                        let manual_chars = rules
                            .delays
                            .iter()
                            .filter(|p| p.manual)
                            .map(|p| format!("{:04x}", p.character as u32))
                            .collect::<Vec<_>>()
                            .join(",");
                        writeln!(
                            out,
                            "{count}\t{label}\t{mode}\t{normal}\t{fast}\t{value}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{manual_chars}",
                            u8::from(manual),
                            u8::from(present),
                            rules.normal_ms,
                            rules.fast_ms,
                            delay(';'),
                            delay(':'),
                            delay(','),
                            delay(' '),
                            delay('@')
                        )?;
                        count += 1;
                    }
                }
            }
        }
    }
    out.flush()?;
    println!("LEGACY_TIMING_RUST_EXPORT {count} cases");
    Ok(())
}
