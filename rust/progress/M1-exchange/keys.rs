//! From rust after cargo build -p pianino-midi --release --frozen, see M1-17.md.
//! Every command gets every supported base key and Ctrl combination in isolation.
//! Check the full preset for conflicts that are safe to exchange, including
//! candidate collisions with a third command in a different view.
#[allow(dead_code)]
#[path = "../../crates/neon/src/shortcuts.rs"]
mod shortcuts;
use shortcuts::*;
fn main() {
    let folder = std::env::temp_dir().join(format!("pianino-m117-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("test.v1");
    let preset = Bindings::extended();
    let mut saved = 0;
    println!("id,group,command,assigned,blocked,confirmed_exchanges,refused_exchanges");
    for (i, a) in ACTIONS.iter().enumerate() {
        let mut yes = 0;
        let mut no = 0;
        let mut accepted = 0;
        let mut refused = 0;
        for key in 1..512 {
            if name(key).is_empty() {
                continue;
            }
            let mut single = Bindings::empty();
            if single.set(i, key).is_err() {
                assert_eq!(single, Bindings::empty());
                no += 1;
            } else {
                assert_eq!(single.count(), 1);
                for bit in 0..11 {
                    let scope = 1 << bit;
                    let expected = (a.scope & scope != 0).then_some(a.command);
                    assert_eq!(single.resolve(scope, key), expected);
                    if expected.is_some() {
                        assert_eq!(single.label(scope, a.command), name(key))
                    }
                }
                single.set(i, 0).unwrap();
                assert_eq!(single, Bindings::empty());
                yes += 1;
            }
            let conflicts: Vec<_> = ACTIONS
                .iter()
                .enumerate()
                .filter(|(j, b)| *j != i && preset.0[*j] == key && a.scope & b.scope != 0)
                .map(|(j, _)| j)
                .collect();
            if conflicts.is_empty() {
                continue;
            }
            let mut e = Editor::new(preset);
            e.listening = Some(i);
            e.bind(i, key);
            assert_eq!(e.draft, preset);
            let mut expected = preset;
            let eligible = if let [j] = conflicts.as_slice() {
                expected.0.swap(i, *j);
                let mut from_scratch = Bindings::empty();
                expected
                    .0
                    .iter()
                    .enumerate()
                    .all(|(n, &k)| from_scratch.set(n, k).is_ok())
            } else {
                false
            };
            assert_eq!(e.swap.is_some(), eligible, "{i} {key} {conflicts:?}");
            e.confirm_swap();
            if eligible {
                accepted += 1;
                assert_eq!(e.draft, expected);
                save(&path, &e.draft).unwrap();
                assert_eq!(load(&path).unwrap(), expected);
                saved += 1;
            } else {
                refused += 1;
                assert_eq!(e.draft, preset)
            }
        }
        let mut erased = preset;
        erased.set(i, 0).unwrap();
        assert_eq!(erased.count(), ACTIONS.len() - 1);
        save(&path, &erased).unwrap();
        assert_eq!(load(&path).unwrap(), erased);
        saved += 1;
        println!("{i},{},{},{yes},{no},{accepted},{refused}", a.group, a.name);
    }
    for b in [Bindings::default(), preset, Bindings::empty()] {
        save(&path, &b).unwrap();
        assert_eq!(load(&path).unwrap(), b);
        saved += 1;
    }
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&folder).unwrap();
    eprintln!("{saved} round trips");
}
