//! Exercise the real Deck publication and Player admission on both platforms.
//! The clocked test sink never opens an audio device or emits external input.
use super::*;
use pianino_preview::queue_timing;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Fixture {
    deck: Deck,
    bank: Arc<Bank>,
    song: pianino_midi::Song,
    directory: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let directory = std::env::temp_dir().join(format!(
            "pianino-queue-selection-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&directory).unwrap();
        let songs: Vec<_> = (1_u64..=12)
            .map(|id| Song {
                id,
                title: format!("Queue fixture {id}"),
                path: directory.join(format!("{id}.mid")),
                favorite: false,
                digest: pianino_midi::project_file::sha256(&id.to_le_bytes()),
            })
            .collect();
        let mut queue = Queue::default();
        queue.add(&songs.iter().collect::<Vec<_>>(), false).unwrap();
        queue.current = Some(1);
        let (mut store, _) = Store::open(directory.clone()).unwrap();
        store.save(&queue).unwrap();
        let deck = Deck::from_saved(queue, store);
        let song = pianino_midi::parse(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/neon-etude.mid"
        )))
        .unwrap();
        Self {
            deck,
            bank: Arc::new(bank()),
            song,
            directory,
        }
    }

    fn prepared(&self, id: u64, skipped: usize) -> Track {
        let speed = self.deck.queue.items[self.deck.at(id)].speed;
        let timing = queue_timing(
            &self.song,
            &self.bank,
            speed,
            Tone::Classic,
            &AtomicBool::new(false),
        )
        .unwrap();
        Track {
            id,
            speed,
            frames: timing.source_frames,
            length: timing.playback_frames,
            song: self.song.clone(),
            skipped,
        }
    }

    fn start(&mut self, track: Track) {
        self.deck
            .start(track, self.bank.clone(), true, Tone::Classic, 65)
            .unwrap();
    }

    fn observe_player(&mut self, wanted: Phase) {
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let phase = self.deck.active.as_ref().unwrap().player.read().0;
            if phase == wanted {
                self.deck.observed_phase(phase);
                if self.deck.pause_pending.is_none() {
                    return;
                }
            }
            assert!(
                Instant::now() < deadline,
                "queue Player phase: {phase:?}, wanted {wanted:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    fn assert_selection(&self, selected: u64, focus: Action, page: usize) {
        assert_eq!(self.deck.selected(), Some(selected), "selected composition");
        assert_eq!(self.deck.focus, focus, "keyboard focus");
        // At the standard 880 x 520 client size the actual canvas shows five
        // rows per page, and derives the visible page from this same cursor.
        assert_eq!(self.deck.cursor / 5, page, "visible queue page");
    }

    fn assert_playing(&self, id: u64) {
        assert_eq!(self.deck.queue.current, Some(id), "active row identity");
        assert_eq!(self.deck.queue.position, 0);
        assert_eq!(self.deck.phase, Phase::Opening);
        assert!(self.deck.active.is_some());
        let (_, saved) = Store::open(self.directory.clone()).unwrap();
        assert_eq!(saved, self.deck.queue, "durable playback identity");
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.deck.halt();
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

pub(super) fn bank() -> Bank {
    let mut bytes = b"PNPIANO1".to_vec();
    bytes.extend(44_100_i32.to_le_bytes());
    bytes.extend(66_i32.to_le_bytes());
    bytes.extend(0.6_f64.to_le_bytes());
    for (low, high) in [(1, 80), (81, 127)] {
        for region in 0..33_i32 {
            let first = 21 + region * 88 / 33;
            let last = 20 + (region + 1) * 88 / 33;
            for value in [first, last, first, low, high, -1, -1, 2] {
                bytes.extend(value.to_le_bytes());
            }
            bytes.extend(0_f64.to_le_bytes());
            bytes.extend(1_f64.to_le_bytes());
            bytes.extend(100_i16.to_le_bytes());
            bytes.extend((-100_i16).to_le_bytes());
        }
    }
    Bank::decode(&bytes).unwrap()
}

#[test]
fn natural_queue_transition_keeps_browsed_row_focus_and_page() {
    let mut fixture = Fixture::new();
    fixture.deck.select(11);
    fixture.deck.focus = Remove;
    let next = fixture.deck.queue.candidates(Step::Ended, Some(12))[0];
    assert_eq!(next, 2);
    fixture.start(fixture.prepared(next, 0));
    fixture.assert_playing(2);
    fixture.assert_selection(12, Remove, 2);
}

#[test]
fn repeat_one_keeps_the_focused_transport_control() {
    let mut fixture = Fixture::new();
    fixture.deck.queue.repeat = Repeat::One;
    fixture.deck.select(0);
    fixture.deck.focus = Pause;
    let ids = fixture.deck.queue.candidates(Step::Ended, Some(1));
    assert_eq!(ids, [1]);
    fixture.start(fixture.prepared(ids[0], 0));
    fixture.assert_playing(1);
    fixture.assert_selection(1, Pause, 0);
}

#[test]
fn repeat_all_wraps_the_active_identity_without_scrolling_to_first_page() {
    let mut fixture = Fixture::new();
    fixture.deck.queue.repeat = Repeat::All;
    fixture.deck.queue.current = Some(12);
    fixture.deck.select(11);
    fixture.deck.focus = Cycle;
    let next = fixture.deck.queue.candidates(Step::Ended, Some(12))[0];
    assert_eq!(next, 1);
    fixture.start(fixture.prepared(next, 0));
    fixture.assert_playing(1);
    fixture.assert_selection(12, Cycle, 2);
}

#[test]
fn skipping_unavailable_rows_preserves_the_users_selected_row() {
    let mut fixture = Fixture::new();
    fixture.deck.select(1);
    let ids = fixture
        .deck
        .queue
        .candidates(Step::Play, fixture.deck.selected());
    // The reader skipped five unavailable candidates and prepared the sixth.
    let track = fixture.prepared(ids[5], 5);
    assert_eq!(track.id, 7);
    fixture.start(track);
    fixture.assert_playing(7);
    fixture.assert_selection(2, Row(1), 0);
    assert_eq!(fixture.deck.message, "Пропущено недоступных композиций  5");
}

#[test]
fn pending_start_keeps_a_later_explicit_row_and_focus_selection() {
    let mut fixture = Fixture::new();
    fixture.deck.select(1);
    let requested = fixture
        .deck
        .queue
        .candidates(Step::Play, fixture.deck.selected())[0];
    let prepared = fixture.prepared(requested, 0);
    fixture.deck.select(11);
    fixture.deck.focus = Back;
    fixture.start(prepared);
    fixture.assert_playing(2);
    fixture.assert_selection(12, Back, 2);
}

#[test]
fn explicit_row_selection_still_starts_that_composition_at_its_own_speed() {
    let mut fixture = Fixture::new();
    fixture.deck.queue.set_speed(12, 70).unwrap();
    fixture.deck.select(11);
    let requested = fixture
        .deck
        .queue
        .candidates(Step::Play, fixture.deck.selected())[0];
    assert_eq!(requested, 12);
    fixture.start(fixture.prepared(requested, 0));
    fixture.assert_playing(12);
    fixture.assert_selection(12, Row(11), 2);
    assert_eq!(fixture.deck.playing_speed, 70);
    assert_eq!(
        fixture
            .deck
            .active
            .as_ref()
            .unwrap()
            .player
            .diagnostic_speed(),
        70
    );
}

#[test]
fn queue_accessibility_visit_rejects_closed_reopened_and_replaced_owners() {
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    let row = fixture.deck.access(Row(0)).unwrap();
    let play = fixture.deck.access(Play).unwrap();
    assert_eq!(fixture.deck.resolve(&row), Ok(Row(0)));
    fixture.deck.open = false;
    assert_eq!(fixture.deck.resolve(&row), Err(AccessError::Unavailable));
    fixture.deck.enter();
    assert_eq!(fixture.deck.resolve(&row), Err(AccessError::Unavailable));
    assert_eq!(fixture.deck.resolve(&play), Err(AccessError::Unavailable));
    let current = fixture.deck.access(Row(0)).unwrap();
    assert_ne!(row.owner, current.owner);
    let mut other = Deck::new(None);
    other.queue = fixture.deck.queue.clone();
    other.enter();
    assert_eq!(other.resolve(&current), Err(AccessError::Unavailable));
    assert_eq!(fixture.deck.resolve(&current), Ok(Row(0)));
}

#[test]
fn queue_accessibility_resolves_sources_after_reorder_and_rejects_changed_or_removed_bytes() {
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    let request = fixture.deck.access(Row(11)).unwrap();
    assert_eq!(request.id(), "playlist.song.12");
    fixture.deck.queue.items.swap(0, 11);
    assert_eq!(fixture.deck.resolve(&request), Ok(Row(0)));
    fixture.deck.select_accessible(&request, 0, 5).unwrap();
    assert_eq!(fixture.deck.selected(), Some(12));
    assert_eq!(fixture.deck.queue.current, Some(1));
    assert!(fixture.deck.active.is_none());
    let original = fixture.deck.queue.items[0].digest;
    fixture.deck.queue.items[0].digest[0] ^= 1;
    assert_eq!(
        fixture.deck.resolve(&request),
        Err(AccessError::Unavailable)
    );
    fixture.deck.queue.items[0].digest = original;
    fixture.deck.queue.remove(12);
    assert_eq!(
        fixture.deck.resolve(&request),
        Err(AccessError::Unavailable)
    );
}

#[test]
fn queue_accessibility_selection_keeps_the_actual_player_source_and_saved_queue() {
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    fixture.start(fixture.prepared(1, 0));
    let before = fixture.deck.queue.clone();
    let source = fixture
        .deck
        .active
        .as_ref()
        .unwrap()
        .player
        .diagnostic_speed();
    let request = fixture.deck.access(Row(11)).unwrap();
    assert_eq!(
        fixture.deck.select_accessible(&request, 1, 5),
        Err(AccessError::InvalidSelection)
    );
    assert_eq!(
        fixture.deck.select_accessible(&request, 2, 5),
        Err(AccessError::InvalidSelection)
    );
    assert_eq!(
        fixture.deck.select_accessible(&request, 3, 5),
        Err(AccessError::Unsupported)
    );
    fixture.deck.select_accessible(&request, 0, 5).unwrap();
    fixture.deck.select_accessible(&request, 1, 5).unwrap();
    assert_eq!(fixture.deck.selected(), Some(12));
    assert_eq!(fixture.deck.focus, Row(11));
    assert_eq!(fixture.deck.first(5), 7);
    assert_eq!(fixture.deck.queue, before);
    assert_eq!(
        fixture
            .deck
            .active
            .as_ref()
            .unwrap()
            .player
            .diagnostic_speed(),
        source
    );
    fixture.assert_playing(1);
    let (_, saved) = Store::open(fixture.directory.clone()).unwrap();
    assert_eq!(saved, before);
}

#[test]
fn queue_accessibility_selection_bound_buttons_cannot_mutate_a_later_selected_song() {
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    let selected =
        [Play, Remove, Slower, Faster].map(|action| fixture.deck.access(action).unwrap());
    let stop = fixture.deck.access(Stop).unwrap();
    let repeat = fixture.deck.access(Cycle).unwrap();
    fixture.deck.select(11);
    for request in selected {
        assert_eq!(
            fixture.deck.resolve(&request),
            Err(AccessError::Unavailable)
        );
    }
    assert_eq!(fixture.deck.resolve(&stop), Ok(Stop));
    assert_eq!(fixture.deck.resolve(&repeat), Ok(Cycle));
    let active = [Pause, Next, Previous].map(|action| fixture.deck.access(action).unwrap());
    fixture.deck.queue.current = Some(2);
    for request in active {
        assert_eq!(
            fixture.deck.resolve(&request),
            Err(AccessError::Unavailable)
        );
    }
    assert_eq!(fixture.deck.resolve(&stop), Ok(Stop));
}

#[test]
fn queue_accessibility_pause_does_not_turn_a_stale_pause_request_into_resume() {
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    fixture.start(fixture.prepared(1, 0));
    assert!(
        !fixture.deck.enabled(Pause),
        "Opening cannot accept a toggle"
    );
    assert!(!fixture.deck.request_pause());
    fixture.observe_player(Phase::Playing);
    let pause = fixture.deck.access(Pause).unwrap();
    assert_eq!(Pause.label(&fixture.deck), "Пауза");
    assert!(fixture.deck.request_pause());
    assert_eq!(
        fixture.deck.phase,
        Phase::Playing,
        "no guessed acknowledgement"
    );
    // This is before any owner poll, even if the worker already acknowledged.
    assert_eq!(fixture.deck.resolve(&pause), Err(AccessError::Unavailable));
    assert!(!fixture.deck.enabled(Pause));
    assert!(
        !fixture.deck.request_pause(),
        "a second queued toggle is refused"
    );
    fixture.observe_player(Phase::Paused);
    assert_eq!(fixture.deck.resolve(&pause), Err(AccessError::Unavailable));
    let resume = fixture.deck.access(Pause).unwrap();
    assert_eq!(Pause.label(&fixture.deck), "Продолжить");
    assert_eq!(fixture.deck.resolve(&resume), Ok(Pause));
    assert!(fixture.deck.request_pause());
    assert_eq!(fixture.deck.resolve(&resume), Err(AccessError::Unavailable));
    assert!(!fixture.deck.request_pause());
    // Focus loss supersedes a pending Resume and remains idempotently paused.
    assert!(fixture.deck.pause_for_focus());
    assert!(fixture.deck.pause_for_focus());
    fixture.observe_player(Phase::Paused);
    assert!(fixture.deck.enabled(Pause));
    assert_eq!(
        fixture.deck.active.as_ref().unwrap().player.read().0,
        Phase::Paused
    );
    assert!(fixture.deck.request_pause());
    fixture.observe_player(Phase::Playing);
    assert!(fixture.deck.enabled(Pause));
    assert!(fixture.deck.request_pause());
    fixture.deck.halt();
    assert!(fixture.deck.pause_pending.is_none());
    assert!(!fixture.deck.enabled(Pause));
    fixture.start(fixture.prepared(2, 0));
    assert!(fixture.deck.pause_pending.is_none());
    fixture.observe_player(Phase::Playing);
    assert!(
        fixture.deck.enabled(Pause),
        "new track is not blocked by old intent"
    );
}

#[test]
fn queue_accessibility_terminal_ack_retires_pending_pause_without_claiming_success() {
    let mut fixture = Fixture::new();
    for phase in [
        Phase::Finished,
        Phase::Stopped,
        Phase::Stopping,
        Phase::Error,
    ] {
        fixture.deck.pause_pending = Some(true);
        fixture.deck.observed_phase(phase);
        assert_eq!(fixture.deck.phase, phase);
        assert!(fixture.deck.pause_pending.is_none());
        assert!(!fixture.deck.enabled(Pause));
    }
}

#[test]
fn queue_accessibility_scroll_does_not_select_start_or_save_and_reveal_preserves_focus() {
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    fixture.deck.focus = Pause;
    fixture.deck.position = 1234;
    let before = fixture.deck.queue.clone();
    let request = fixture.deck.access(Row(0)).unwrap();
    fixture.deck.scroll_to(usize::MAX, 5);
    assert_eq!(fixture.deck.first(5), 7);
    assert_eq!(fixture.deck.scroll(5).percent(), 100.0);
    assert_eq!(fixture.deck.selected(), Some(1));
    assert_eq!(fixture.deck.queue.current, Some(1));
    assert_eq!(fixture.deck.focus, Pause);
    assert_eq!(fixture.deck.position, 1234);
    assert!(fixture.deck.active.is_none() && fixture.deck.loading.is_none());
    let Row(index) = fixture.deck.resolve(&request).unwrap() else {
        panic!("row source")
    };
    fixture
        .deck
        .scroll_to(fixture.deck.scroll(5).reveal(index), 5);
    assert_eq!(fixture.deck.first(5), 0);
    assert_eq!(fixture.deck.focus, Pause);
    assert_eq!(fixture.deck.selected(), Some(1));
    assert_eq!(fixture.deck.queue, before);
    let (_, saved) = Store::open(fixture.directory.clone()).unwrap();
    assert_eq!(saved, before);
}

#[test]
fn queue_accessibility_availability_reports_empty_pending_speed_bounds_and_unknown_duration() {
    let mut empty = Deck::new(None);
    empty.enter();
    assert_eq!(empty.focus, Back);
    assert!(empty.enabled(Back) && empty.enabled(Cycle));
    for action in [
        Play, Pause, Stop, Previous, Next, Remove, Shuffle, Slower, Faster,
    ] {
        assert!(!empty.enabled(action), "{action:?}");
    }
    assert!(!empty.duration_known());
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    assert!(fixture.deck.enabled(Play));
    assert!(!fixture.deck.enabled(Pause) && !fixture.deck.enabled(Stop));
    fixture.deck.queue.set_speed(1, 50).unwrap();
    assert!(!fixture.deck.enabled(Slower) && fixture.deck.enabled(Faster));
    fixture.deck.queue.set_speed(1, 150).unwrap();
    assert!(fixture.deck.enabled(Slower) && !fixture.deck.enabled(Faster));
    fixture.deck.loading = Some(fixture.deck.play_lane.submit(|_| None).unwrap());
    for action in [Cycle, Shuffle, Remove, Slower, Faster] {
        assert!(
            !fixture.deck.enabled(action),
            "{action:?} during source preparation"
        );
    }
    assert!(fixture.deck.enabled(Stop));
    assert!(!fixture.deck.enabled(Pause));
    fixture.deck.times = Some(HashMap::from([(1, 0)]));
    assert!(
        fixture.deck.duration_known(),
        "known zero is different from missing duration"
    );
}
