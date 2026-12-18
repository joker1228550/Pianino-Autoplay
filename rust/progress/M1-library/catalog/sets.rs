//! Check both independent undo orders with an actual library and queue on disk.
use crate::{
    collection::View,
    library::{Id, Library, TagEdit},
    queue::{Repeat, Store},
};
use std::{collections::BTreeSet, fs};
pub fn verify(mut lib: Library) {
    let open = || Library::open("index".into()).unwrap();
    let index = || fs::read("index/music.pnlib").unwrap();
    let queue = || fs::read("index/queue.pnq").unwrap();
    let ids: Vec<Id> = lib.songs().iter().map(|s| s.id).collect();
    let details = |lib: &Library| {
        lib.songs()
            .iter()
            .map(|song| (song.id, lib.tags(song.id).to_vec(), lib.checked(song.id)))
            .collect::<Vec<_>>()
    };
    let original_details = details(&lib);
    let old = index();
    assert_eq!(&old[..8], b"PNMUSIC1");
    lib.edit_tags(&ids, "Концерт, Полночь", TagEdit::Add)
        .unwrap();
    let checked: Vec<_> = ids.iter().copied().step_by(3).collect();
    lib.verify(&checked, true).unwrap();
    let annotated = index();
    assert_eq!(&annotated[..8], b"PNMUSIC2");
    let annotated_details = details(&lib);
    let a = lib.create_set("Репетиция", &ids).unwrap();
    let shared: Vec<_> = ids.iter().copied().step_by(2).collect();
    let b = lib.create_set("Сцена", &shared).unwrap();
    let baseline = index();
    assert_eq!(&baseline[..8], b"PNMUSIC3");
    let all_sets = lib.sets().to_vec();
    let songs = lib.songs().to_vec();
    let mut view = View::default();
    view.set = Some(a);
    view.query = "ПОЛНОЧЬ".into();
    view.rebuild(&lib, None);
    view.resort(&lib);
    view.toggle_all(&lib);
    let (mut store, mut q) = Store::open("index".into()).unwrap();
    assert_eq!(q.add(&view.marked_songs(&lib), false).unwrap(), 128);
    q.current = Some(ids[0]);
    q.position = 23456;
    q.repeat = Repeat::All;
    q.set_speed(ids[0], 85).unwrap();
    q.toggle_shuffle(73);
    store.save(&q).unwrap();
    let saved_queue = queue();
    let mut total = 0;
    let mut old_links = 0;
    let mut old_hidden = 0;
    let mut rows = 0;
    for step in 0..1024usize {
        // For every start point test different group lengths and strides.
        // Every quartet covers both transfer modes and both orders of undo.
        let pick = |offset: usize, stride: usize, len: usize| -> Vec<Id> {
            (0..len).map(|i| ids[(offset + i * stride) % 128]).collect()
        };
        let group = pick(step / 4, 1 + 2 * (step / 32 % 8), 1 + (step / 4 * 53) % 128);
        let removed = pick(0, 1 + 2 * (step / 64 % 16), 1 + (step / 4 * 17) % 127);
        let transfer = step % 4 < 2;
        let reverse = step % 2 == 1;
        if transfer {
            lib.move_between(a, b, &group).unwrap();
        } else {
            lib.exclude(a, &group).unwrap();
        }
        total += group.len();
        let mut target: BTreeSet<_> = shared.iter().copied().collect();
        if transfer {
            for &id in &group {
                if !target.insert(id) {
                    old_links += 1;
                }
            }
        }
        let source: BTreeSet<_> = ids
            .iter()
            .copied()
            .filter(|id| !group.contains(id))
            .collect();
        lib.remove(&removed).unwrap();
        old_hidden += group.iter().filter(|id| removed.contains(id)).count();
        lib = open();
        assert!(lib.can_undo() && lib.can_undo_exclude());
        assert_eq!(lib.sets()[0].members, source);
        assert_eq!(lib.sets()[1].members, target);
        for (set, expected) in [(a, &source), (b, &target)] {
            view.set = Some(set);
            view.favorites = step % 3 == 0;
            view.unchecked = step % 5 == 0;
            view.rebuild(&lib, None);
            if !view.all_marked() {
                view.toggle_all(&lib);
            }
            let wanted: Vec<_> = songs
                .iter()
                .filter(|song| {
                    expected.contains(&song.id)
                        && !removed.contains(&song.id)
                        && (!view.favorites || song.favorite)
                        && (!view.unchecked || !checked.contains(&song.id))
                })
                .map(|s| s.id)
                .collect();
            assert_eq!(view.ids(), wanted);
            assert_eq!(view.rows.len(), wanted.len());
            rows += wanted.len();
        }
        if reverse {
            lib.undo_exclude().unwrap();
            lib = open();
            assert_eq!(lib.sets(), all_sets);
            assert!(lib.can_undo() && !lib.can_undo_exclude());
            lib.undo().unwrap();
        } else {
            lib.undo().unwrap();
            lib = open();
            assert_eq!(lib.songs(), songs);
            assert!(lib.can_undo_exclude() && !lib.can_undo());
            lib.undo_exclude().unwrap();
        }
        lib = open();
        assert_eq!(index(), baseline);
        assert_eq!(lib.sets(), all_sets);
        assert_eq!(lib.songs(), songs);
        assert_eq!(queue(), saved_queue);
        assert_eq!(Store::open("index".into()).unwrap().1, q);
    }
    lib.delete_set(a).unwrap();
    lib.delete_set(b).unwrap();
    lib = open();
    assert!(lib.sets().is_empty());
    assert_eq!(lib.songs(), songs);
    assert_eq!(details(&lib), annotated_details);
    assert!(!lib.can_undo() && !lib.can_undo_exclude());
    lib.edit_tags(&ids, "", TagEdit::Replace).unwrap();
    lib.verify(&checked, false).unwrap();
    lib = open();
    assert!(lib.sets().is_empty());
    assert_eq!(lib.songs(), songs);
    assert_eq!(details(&lib), original_details);
    // Empty collections keep their allocation high-water mark. Restoring all
    // song metadata must not revive an ID captured by a pending destination.
    assert_eq!(&index()[..8], b"PNMUSIC3");
    let next = lib.create_set("Следующая подборка", &[]).unwrap();
    assert_eq!(next, b + 1);
    lib.delete_set(next).unwrap();
    lib = open();
    assert!(lib.sets().is_empty());
    assert_eq!(lib.songs(), songs);
    assert_eq!(details(&lib), original_details);
    assert_eq!(queue(), saved_queue);
    eprintln!(
        "cycles=1024 transfers=512 exclusions=512 group_members={total} shared_in_target={old_links} hidden_group_members={old_hidden} visible_members={rows} exact_restores=1024 queue_unchanged=1024"
    );
}
