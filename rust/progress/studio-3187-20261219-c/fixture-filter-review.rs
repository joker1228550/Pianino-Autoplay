#![allow(dead_code)]
#[path = "/workspace/scratch/55d664db6889/Pianino-Autoplay/rust/crates/neon/src/library.rs"] mod library;
#[path = "/workspace/scratch/55d664db6889/Pianino-Autoplay/rust/crates/neon/src/collection.rs"] mod collection;
fn check(name: &str, path: &str, query: &str, expected: &[u64]) {
    let root = std::path::PathBuf::from(path);
    let before = std::fs::read(root.join("music.pnlib")).unwrap();
    let lib = library::Library::open(root.clone()).unwrap();
    assert_eq!(lib.songs().len(), 48);
    let mut view = collection::View::default();
    view.rebuild(&lib, None);
    assert_eq!(view.visible_ids(&lib), (1..=48).collect::<Vec<_>>());
    view.query = query.to_owned();
    view.filter(&lib, None);
    let ids = view.visible_ids(&lib);
    let selected = view.selected(&lib);
    let marked = view.marked.iter().copied().collect::<Vec<_>>();
    assert_eq!(ids, expected);
    assert_eq!(selected, expected.first().copied());
    assert_eq!(marked, expected.first().copied().into_iter().collect::<Vec<_>>());
    view.query.clear();
    view.filter(&lib, None);
    assert_eq!(view.visible_ids(&lib), (1..=48).collect::<Vec<_>>());
    assert_eq!(view.selected(&lib), Some(1));
    assert_eq!(view.marked.iter().copied().collect::<Vec<_>>(), vec![1]);
    let unchanged = std::fs::read(root.join("music.pnlib")).unwrap() == before;
    assert!(unchanged);
    println!("{{\"fixture\":{name:?},\"query\":{query:?},\"ids\":{ids:?},\"selected\":{},\"marked\":{marked:?},\"clear_count\":{},\"clear_selected\":{},\"index_unchanged\":{unchanged}}}",
        selected.map_or("null".to_owned(), |value| value.to_string()),
        view.visible_ids(&lib).len(), view.selected(&lib).unwrap());
}
fn main() {
    let base = "/workspace/scratch/55d664db6889/ci-64b4f28";
    check("before", &format!("{base}/fixture-before/Music"), "Прокрутка 048", &[36,48]);
    check("before", &format!("{base}/fixture-before/Music"), "Прокрутка завершающая", &[]);
    check("after", &format!("{base}/fixture-after/Music"), "Прокрутка 048", &[36,48]);
    check("after", &format!("{base}/fixture-after/Music"), "Прокрутка завершающая", &[48]);
}
