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
