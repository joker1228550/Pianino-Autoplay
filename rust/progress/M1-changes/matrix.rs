//! Independent reverse lookup for the pinned, bounded playlist. The UI uses
//! a shared index instead of materializing these (input, output) pairs.
#[path = "../../crates/neon/src/changes.rs"]
mod changes;
#[path = "../../crates/neon/src/keys.rs"]
mod keys;
use changes::Changes;
use keys::Mapping;
use pianino_assist::majestic::{Profile, Tempo, prepare_with_profile};
use pianino_midi::{Project, project_file::sha256};
use std::path::PathBuf;

#[derive(Default)]
struct Totals {
    inputs: usize,
    outputs: usize,
    links: usize,
    changed: usize,
    excluded: usize,
    added: usize,
    overloads: Vec<String>,
}

fn check(p: &Project, m: Mapping, mode: Profile, tempo: Tempo, t: &mut Totals) {
    let r = prepare_with_profile(p, &m.preparation(), tempo, mode).unwrap();
    let mut c = Changes::new(p.song(), &r).unwrap();
    let start = c.source();
    let initial = c.output();
    let mut adj = vec![Vec::new(); p.song().notes.len()];
    t.inputs += adj.len();
    t.outputs += r.sources.len();
    t.added += r.generated.iter().filter(|&&b| b).count();
    assert_eq!(r.sources.len(), r.song.notes.len());
    for (j, ids) in r.sources.iter().enumerate() {
        assert!(!ids.is_empty());
        for (k, &i) in ids.iter().enumerate() {
            adj[i].push((j, k));
        }
    }
    let mut diff = Vec::new();
    for (i, linked) in adj.iter().enumerate() {
        c.choose(i);
        assert_eq!(c.source(), i);
        let a = &p.song().notes[i];
        let different = if let &[(j, _)] = linked.as_slice() {
            let b = &r.song.notes[j];
            r.sources[j].len() != 1
                || (a.start_tick, a.pitch, a.end_tick) != (b.start_tick, b.pitch, b.end_tick)
        } else {
            true
        };
        assert_eq!(different, c.different(i));
        if different {
            diff.push(i);
        }
        if linked.is_empty() {
            t.excluded += 1;
            c.attack(-1);
            c.relative(1);
            assert_eq!(
                (c.source(), c.output(), c.position(), c.group()),
                (i, None, (0, 0), (0, 0))
            );
            continue;
        }
        for (slot, &(j, k)) in linked.iter().enumerate() {
            let ids = &r.sources[j];
            assert_eq!(c.output(), Some(j));
            assert_eq!(c.position(), (slot, linked.len()));
            assert_eq!(c.group(), (k, ids.len()));
            c.relative(-1);
            assert_eq!(c.source(), ids[(k + ids.len() - 1) % ids.len()]);
            assert_eq!(c.output(), Some(j));
            c.relative(1);
            assert_eq!((c.source(), c.output()), (i, Some(j)));
            c.attack(-1);
            assert_eq!(
                c.output(),
                Some(linked[(slot + linked.len() - 1) % linked.len()].0)
            );
            c.attack(2);
            t.links += 1;
        }
        assert_eq!(c.position(), (0, linked.len()));
        assert_eq!(c.output(), Some(linked[0].0));
    }
    if !r.report.after.fits() {
        let peak = r.report.after.peak_index;
        assert_eq!((start, initial), (r.sources[peak][0], Some(peak)));
        t.overloads.push(format!("{m:?}/{mode:?}/{tempo:?}@{peak}"));
    } else {
        assert_eq!(start, diff.first().copied().unwrap_or(0));
        assert_eq!(initial, adj[start].first().map(|a| a.0));
    }
    t.changed += diff.len();
    if let Some(&last) = diff.last() {
        c.choose(last);
        for &i in &diff {
            c.changed(1);
            assert_eq!(c.source(), i);
        }
        c.choose(diff[0]);
        for &i in diff.iter().rev() {
            c.changed(-1);
            assert_eq!(c.source(), i);
        }
    } else {
        c.choose(start);
        c.changed(1);
        assert_eq!(c.source(), start);
    }
}

fn main() {
    let folder = PathBuf::from(std::env::args_os().nth(1).expect("playlist directory"));
    let manifest = include_str!("../M1-sheets/catalog.csv");
    assert_eq!(manifest.lines().count(), 129);
    println!("id,cases,inputs,outputs,links,changed,excluded,added,overload_count,overloads");
    for row in manifest.lines().skip(1) {
        let mut fields = row.split(',');
        let id = fields.next().unwrap();
        let digest = fields.next().unwrap();
        let bytes = std::fs::read(folder.join(format!("{id}-{digest}.txt"))).unwrap();
        assert_eq!(
            sha256(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            digest
        );
        let p = Project::open(&bytes).unwrap();
        let mut t = Totals::default();
        let mut cases = 0;
        for m in [Mapping::Virtual, Mapping::Studio] {
            for mode in [Profile::Preparation, Profile::Reliable] {
                for tempo in [Tempo::Keep, Tempo::AllowSlower] {
                    check(&p, m, mode, tempo, &mut t);
                    cases += 1;
                }
            }
        }
        println!(
            "{id},{cases},{},{},{},{},{},{},{},{}",
            t.inputs,
            t.outputs,
            t.links,
            t.changed,
            t.excluded,
            t.added,
            t.overloads.len(),
            t.overloads.join("|")
        );
    }
}
