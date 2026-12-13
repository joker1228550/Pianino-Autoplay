mod cache;
use cache::{CAPACITY, Change, Choice, Image, Key, Thumbnails, Ticket};

fn key(n: u8) -> Key {
    [n; 32]
}

fn tile(n: u32) -> Option<Image> {
    Image::new(96, 64, vec![n; 96 * 64])
}

fn request(c: &mut Thumbnails, id: u64, code: u8) -> Ticket {
    let jobs = c.page(&[(id, key(code))]);
    assert_eq!(jobs.len(), 1);
    assert!(c.pending(jobs[0]));
    jobs[0]
}

#[test]
fn bounds_and_exact_decoded_length() {
    for (w, h, len) in [
        (0, 1, 0),
        (1, 0, 0),
        (96, 97, 96 * 97),
        (97, 96, 97 * 96),
        (2, 2, 3),
        (2, 2, 5),
    ] {
        assert!(Image::new(w, h, vec![0; len]).is_none());
    }
    for (w, h) in [(96, 96), (1, 96), (96, 1), (1, 1)] {
        let data = vec![23; w as usize * h as usize];
        let image = Image::new(w, h, data.clone()).unwrap();
        assert_eq!(image.data(), (w, h, data.as_slice()));
    }
    assert_eq!(CAPACITY * 96 * 96 * 4, 3_538_944);
}

#[test]
fn prior_image_remains_during_replacement_failure_and_retry() {
    let mut c = Thumbnails::default();
    let job = request(&mut c, 1, 1);
    assert_eq!(c.complete(job, tile(1)), Change::Row(1));
    let next = request(&mut c, 1, 2);
    assert_eq!(c.get(1), tile(1).as_ref());
    assert_eq!(c.retry(1), (Change::None, None));
    assert_eq!(c.complete(next, None), Change::None);
    assert!(c.page(&[(1, key(2))]).is_empty());
    let retry = c.retry(1).1.unwrap();
    assert_ne!(retry, next);
    assert_eq!(c.complete(next, tile(2)), Change::None);
    assert_eq!(c.get(1), tile(1).as_ref());
    assert_eq!(c.complete(retry, tile(2)), Change::Row(1));
    assert_eq!(c.get(1), tile(2).as_ref());
    assert_eq!(c.complete(retry, tile(4)), Change::None);
}

#[test]
fn late_auto_cannot_replace_manual_even_after_hide_and_return() {
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let mut c = Thumbnails::default();
        let first = request(&mut c, 8, 1);
        let manual = c.choose(8, Choice::Manual(key(2))).1.unwrap();
        assert!(c.page(&[(8, key(3))]).is_empty());
        assert_eq!(c.choose(8, Choice::Hidden), (Change::None, None));
        let returned = c.choose(8, Choice::Auto).1.unwrap();
        assert_eq!(returned.key, key(3));
        let jobs = [first, manual, returned];
        for i in order {
            let change = c.complete(jobs[i], tile((i + 1) as u32));
            assert_eq!(change, if i == 2 { Change::Row(8) } else { Change::None });
        }
        assert_eq!(c.get(8), tile(3).as_ref());
        assert_eq!(c.choose(8, Choice::Hidden), (Change::Row(8), None));
        assert!(c.get(8).is_none());
        assert_eq!(c.choose(8, Choice::Auto), (Change::Row(8), None));
        assert_eq!(c.get(8), tile(3).as_ref());
    }
}

#[test]
fn manual_wins_both_completion_orders_and_survives_resort() {
    for late in [false, true] {
        let mut c = Thumbnails::default();
        let auto = request(&mut c, 19, 1);
        let manual = c.choose(19, Choice::Manual(key(2))).1.unwrap();
        if !late {
            assert_eq!(c.complete(auto, tile(1)), Change::None);
        }
        assert_eq!(c.complete(manual, tile(2)), Change::Row(19));
        if late {
            assert_eq!(c.complete(auto, tile(1)), Change::None);
        }
        let rows = [(1, key(3)), (19, key(4))];
        let jobs = c.page(&rows);
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].id, 1);
        assert_eq!(c.get(19), tile(2).as_ref());
        c.page(&[]);
        assert!(c.get(19).is_none());
        assert!(c.page(&rows[1..]).is_empty());
        assert_eq!(c.take_changes(), [19]);
        assert_eq!(c.get(19), tile(2).as_ref());
        assert_eq!(c.choose(19, Choice::Auto).1.unwrap().key, key(4));
    }
}

#[test]
fn old_result_after_return_to_same_id_and_key_is_discarded() {
    let mut c = Thumbnails::default();
    let old = request(&mut c, 12, 7);
    c.page(&[]);
    let new = request(&mut c, 12, 7);
    assert_ne!(new, old);
    assert_eq!(c.complete(old, tile(7)), Change::None);
    assert!(c.is_empty());
    assert_eq!(c.complete(new, tile(7)), Change::Row(12));
    let work = request(&mut c, 12, 8);
    assert_eq!(c.complete(work, tile(7)), Change::None);
    assert!(c.take_changes().is_empty());
}

#[test]
fn least_recent_hit_is_evicted_but_visible_images_stay_until_replaced() {
    let mut c = Thumbnails::default();
    let mut rows: Vec<_> = (1..=96).map(|n| (n as u64, key(n))).collect();
    for task in c.page(&rows) {
        assert_eq!(c.complete(task, tile(task.id as u32)), Change::Row(task.id));
    }
    assert_eq!(c.len(), 96);
    rows[95].1 = key(100);
    let job = c.page(&rows)[0];
    assert_eq!(c.get(96), tile(96).as_ref());
    assert_eq!(c.complete(job, tile(100)), Change::Row(96));
    assert_eq!(c.len(), 96);
    assert_eq!(c.get(1), tile(1).as_ref());
    assert!(c.page(&[]).is_empty());
    assert!(c.page(&rows[..1]).is_empty()); // touch key 1
    assert_eq!(c.take_changes(), [1]);
    let replacement = request(&mut c, 300, 96);
    assert_eq!(c.complete(replacement, tile(96)), Change::Row(300));
    assert_eq!(c.len(), 96);
    assert!(c.page(&rows[..1]).is_empty());
    assert_eq!(request(&mut c, 2, 2).key, key(2));
}

#[test]
fn one_shared_source_cannot_repaint_another_song_with_conflicting_pixels() {
    let mut c = Thumbnails::default();
    let requests = c.page(&[(1, key(1)), (2, key(1))]);
    assert_eq!(c.complete(requests[0], tile(42)), Change::Row(1));
    assert_eq!(c.complete(requests[1], tile(43)), Change::None);
    assert_eq!(c.get(1), tile(42).as_ref());
    assert_eq!(c.get(2), None);
    assert_eq!(c.len(), 1);
}

#[test]
fn retry_of_same_source_can_complete_from_a_neighbor_without_another_job() {
    let mut c = Thumbnails::default();
    let jobs = c.page(&[(1, key(9)), (2, key(9))]);
    assert_eq!(c.complete(jobs[0], None), Change::None);
    assert_eq!(c.complete(jobs[1], tile(9)), Change::Row(2));
    assert_eq!(c.retry(1), (Change::Row(1), None));
    assert_eq!(c.get(1), c.get(2));
    assert_eq!(c.len(), 1);
}
