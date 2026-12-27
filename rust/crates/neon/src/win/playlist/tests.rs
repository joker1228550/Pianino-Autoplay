//! Exercise the real Deck publication and Player admission on both platforms.
//! The clocked test sink never opens an audio device or emits external input.
use super::*;
use pianino_preview::queue_timing;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub(super) struct Fixture {
    pub(super) deck: Deck,
    pub(super) bank: Arc<Bank>,
    song: pianino_midi::Song,
    pub(super) directory: PathBuf,
}
impl Fixture {
    pub(super) fn new() -> Self {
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

    pub(super) fn prepared(&self, id: u64, skipped: usize) -> Track {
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
            digest: self.deck.queue.items[self.deck.at(id)].digest,
            bank: self.bank.clone(),
            tone: Tone::Classic,
            speed,
            frames: timing.source_frames,
            length: timing.playback_frames,
            song: self.song.clone(),
            skipped,
        }
    }

    fn start(&mut self, track: Track) {
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while self.deck.ownership.retired.is_some() {
            self.deck.reap(false);
            assert!(
                Instant::now() < deadline,
                "previous queue output did not join"
            );
            std::thread::yield_now();
        }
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
        // These transport fixtures use a five-row page independently of the
        // canvas size, and derive the page from the same selected cursor.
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
        self.deck.drain();
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn library_selection(fixture: &mut Fixture, selected: &[u64]) -> (Library, View) {
    let mut library = Library::open(fixture.directory.clone()).unwrap();
    library
        .add(
            (1_u64..=12)
                .map(|id| {
                    (
                        fixture.directory.join(format!("{id}.mid")),
                        pianino_midi::project_file::sha256(&id.to_le_bytes()),
                    )
                })
                .collect(),
        )
        .unwrap();
    let mut view = View::default();
    view.filter(&library, None);
    view.set_mark(1, false);
    for &id in selected {
        view.set_mark(id, true);
    }
    fixture.deck.enter();
    fixture.deck.library_selection = LibrarySelection::capture(&library, &view);
    (library, view)
}

#[test]
fn library_selection_empty_choice_disables_additions_without_queue_or_library_writes() {
    let mut fixture = Fixture::new();
    let (library, view) = library_selection(&mut fixture, &[]);
    let queue_before = std::fs::read(fixture.directory.join("queue.pnq")).unwrap();
    let library_before = std::fs::read(fixture.directory.join("music.pnlib")).unwrap();
    assert_eq!(fixture.deck.library_selection_count(), 0);
    for action in [Insert, Append] {
        assert!(!fixture.deck.enabled_in_library(&library, action));
        assert!(
            fixture
                .deck
                .add_library_selection(&library, &view, action == Insert, 4)
                .is_err()
        );
    }
    assert_eq!(
        std::fs::read(fixture.directory.join("queue.pnq")).unwrap(),
        queue_before
    );
    assert_eq!(
        std::fs::read(fixture.directory.join("music.pnlib")).unwrap(),
        library_before
    );
    assert_eq!(fixture.deck.ownership.starts, 0);
}

#[test]
fn library_selection_append_is_durable_deduplicated_and_does_not_start_or_move_the_queue_cursor() {
    let mut fixture = Fixture::new();
    let (library, view) = library_selection(&mut fixture, &[10, 11]);
    let library_before = std::fs::read(fixture.directory.join("music.pnlib")).unwrap();
    let mut initial = fixture.deck.queue.clone();
    initial.items.truncate(8);
    fixture.deck.save(initial).unwrap();
    fixture.deck.select(6);
    fixture.deck.focus = Append;
    let before = (
        fixture.deck.phase,
        fixture.deck.position,
        fixture.deck.queue.current,
        fixture.deck.selected(),
        fixture.deck.ownership.starts,
        view.ids(),
    );
    assert_eq!(
        fixture
            .deck
            .add_library_selection(&library, &view, false, 4)
            .unwrap(),
        2
    );
    assert_eq!(
        fixture
            .deck
            .queue
            .items
            .iter()
            .map(|item| item.id)
            .collect::<Vec<_>>(),
        [1, 2, 3, 4, 5, 6, 7, 8, 10, 11]
    );
    assert_eq!(
        (
            fixture.deck.phase,
            fixture.deck.position,
            fixture.deck.queue.current,
            fixture.deck.selected(),
            fixture.deck.ownership.starts,
            view.ids()
        ),
        before
    );
    assert_eq!(fixture.deck.focus, Append);
    assert!(fixture.deck.active.is_none() && !fixture.deck.pending_play());
    let saved = std::fs::read(fixture.directory.join("queue.pnq")).unwrap();
    assert_eq!(
        fixture
            .deck
            .add_library_selection(&library, &view, false, 4)
            .unwrap(),
        0
    );
    assert_eq!(
        std::fs::read(fixture.directory.join("queue.pnq")).unwrap(),
        saved
    );
    let (_, reopened) = Store::open(fixture.directory.clone()).unwrap();
    assert_eq!(reopened, fixture.deck.queue);
    assert_eq!(
        std::fs::read(fixture.directory.join("music.pnlib")).unwrap(),
        library_before
    );
}

#[test]
fn library_selection_insert_preserves_paused_output_selected_identity_and_saved_shuffle_order() {
    let mut fixture = Fixture::new();
    let (library, view) = library_selection(&mut fixture, &[10, 11]);
    fixture.deck.queue.set_speed(10, 105).unwrap();
    fixture.start(fixture.prepared(2, 0));
    fixture.observe_player(Phase::Playing);
    assert!(fixture.deck.request_pause());
    fixture.observe_player(Phase::Paused);
    fixture.deck.position = fixture.deck.active.as_ref().unwrap().read().1;
    fixture.deck.select(7);
    fixture.deck.scroll_to(4, 4);
    let playing = fixture.deck.active.as_ref().unwrap().read();
    let starts = fixture.deck.ownership.starts;
    let paused = fixture.deck.access(Pause).unwrap();
    assert_eq!(
        fixture
            .deck
            .add_library_selection(&library, &view, true, 4)
            .unwrap(),
        2
    );
    assert_eq!(
        fixture
            .deck
            .queue
            .items
            .iter()
            .map(|item| item.id)
            .collect::<Vec<_>>(),
        [1, 2, 10, 11, 3, 4, 5, 6, 7, 8, 9, 12]
    );
    assert_eq!(fixture.deck.selected(), Some(8));
    assert_eq!(fixture.deck.focus, Row(fixture.deck.at(8)));
    assert_eq!(fixture.deck.queue.items[fixture.deck.first(4)].id, 5);
    assert_eq!(fixture.deck.queue.current, Some(2));
    assert_eq!(fixture.deck.active.as_ref().unwrap().read(), playing);
    assert_eq!(fixture.deck.ownership.starts, starts);
    assert_eq!(fixture.deck.resolve(&paused), Ok(Pause));
    assert_eq!(fixture.deck.queue.items[fixture.deck.at(10)].speed, 105);
    let mut shuffled = fixture.deck.queue.clone();
    shuffled.toggle_shuffle(7);
    fixture.deck.save(shuffled).unwrap();
    fixture
        .deck
        .add_library_selection(&library, &view, true, 4)
        .unwrap();
    let mut restored = fixture.deck.queue.clone();
    restored.toggle_shuffle(0);
    assert_eq!(
        restored
            .items
            .iter()
            .map(|item| item.id)
            .collect::<Vec<_>>(),
        [1, 2, 10, 11, 3, 4, 5, 6, 7, 8, 9, 12]
    );
}

#[test]
fn library_selection_refuses_changed_marks_revision_and_external_library_without_queue_mutation() {
    let mut fixture = Fixture::new();
    let (library, mut view) = library_selection(&mut fixture, &[10, 11]);
    let before = std::fs::read(fixture.directory.join("queue.pnq")).unwrap();
    view.set_mark(12, true);
    assert!(
        fixture
            .deck
            .add_library_selection(&library, &view, true, 4)
            .is_err()
    );
    view.set_mark(12, false);
    let mut external = Library::open(fixture.directory.clone()).unwrap();
    external.rename(10, "Changed in another window").unwrap();
    assert!(
        fixture
            .deck
            .add_library_selection(&library, &view, false, 4)
            .is_err()
    );
    assert!(!fixture.deck.enabled_in_library(&external, Append));
    assert_eq!(
        std::fs::read(fixture.directory.join("queue.pnq")).unwrap(),
        before
    );
    assert_eq!(fixture.deck.ownership.starts, 0);
    let insert = fixture.deck.access(Insert).unwrap();
    let append = fixture.deck.access(Append).unwrap();
    fixture.deck.queue.current = Some(3);
    assert_eq!(fixture.deck.resolve(&insert), Err(AccessError::Unavailable));
    assert_eq!(fixture.deck.resolve(&append), Ok(Append));
    fixture.deck.leave().unwrap();
    fixture.deck.enter();
    assert_eq!(fixture.deck.resolve(&append), Err(AccessError::Unavailable));
}

#[test]
fn saved_data_refresh_preserves_hidden_live_queue_and_timer_owner() {
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    fixture.deck.select(7);
    fixture.start(fixture.prepared(2, 0));
    fixture.observe_player(Phase::Playing);
    assert!(fixture.deck.request_pause());
    fixture.observe_player(Phase::Paused);
    fixture.deck.leave().unwrap();
    fixture.deck.timer = true;
    let owner = fixture.deck.owner;
    let position = fixture.deck.position;
    let stored = std::fs::read(fixture.directory.join("queue.pnq")).unwrap();
    let (store, queue) = Store::open(fixture.directory.clone()).unwrap();

    assert!(!fixture.deck.adopt_saved(queue, store, false));

    assert_eq!(fixture.deck.owner, owner);
    assert_eq!(fixture.deck.selected(), Some(8));
    assert_eq!(fixture.deck.queue.current, Some(2));
    assert_eq!(fixture.deck.position, position);
    assert_eq!(
        fixture.deck.active.as_ref().unwrap().read(),
        (Phase::Paused, position)
    );
    assert!(!fixture.deck.open);
    assert!(
        fixture.deck.timer,
        "the live timer keeps its original owner"
    );
    assert_eq!(
        std::fs::read(fixture.directory.join("queue.pnq")).unwrap(),
        stored
    );
    fixture.deck.enter();
    assert_eq!(fixture.deck.selected(), Some(8));
    assert_eq!(fixture.deck.phase, Phase::Paused);
}

#[test]
fn explicit_saved_queue_replacement_drops_player_without_overwriting_new_commit() {
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    fixture.start(fixture.prepared(2, 0));
    fixture.observe_player(Phase::Playing);
    fixture.deck.leave().unwrap();
    fixture.deck.timer = true;
    let old_owner = fixture.deck.owner;
    let (mut store, mut replacement) = Store::open(fixture.directory.clone()).unwrap();
    replacement.items.reverse();
    replacement.current = Some(11);
    replacement.position = 0;
    store.save(&replacement).unwrap();
    let committed = std::fs::read(fixture.directory.join("queue.pnq")).unwrap();

    assert!(fixture.deck.adopt_saved(replacement.clone(), store, true));

    assert_ne!(fixture.deck.owner, old_owner);
    assert!(fixture.deck.active.is_none());
    assert!(fixture.deck.loading.is_none());
    assert!(fixture.deck.info.is_none());
    assert!(
        fixture.deck.timer,
        "the window must release the inherited timer"
    );
    assert_eq!(fixture.deck.queue, replacement);
    assert_eq!(fixture.deck.phase, Phase::Ready);
    fixture.deck.enter();
    fixture.deck.remember().unwrap();
    assert_eq!(fixture.deck.selected(), Some(11));
    assert_eq!(fixture.deck.position, 0);
    assert_eq!(
        std::fs::read(fixture.directory.join("queue.pnq")).unwrap(),
        committed
    );
}

#[test]
fn closing_unvisited_library_preserves_a_saved_queue_cursor_without_starting() {
    let mut fixture = Fixture::new();
    let (mut store, mut queue) = Store::open(fixture.directory.clone()).unwrap();
    queue.position = 12_345;
    store.save(&queue).unwrap();
    fixture.deck = Deck::from_saved(queue, store);
    let saved = std::fs::read(fixture.directory.join("queue.pnq")).unwrap();

    fixture.deck.halt();
    fixture.deck.remember().unwrap();

    assert!(!fixture.deck.visited);
    assert!(!fixture.deck.open);
    assert!(fixture.deck.active.is_none());
    assert!(fixture.deck.loading.is_none());
    assert_eq!(fixture.deck.position, 12_345);
    assert_eq!(
        std::fs::read(fixture.directory.join("queue.pnq")).unwrap(),
        saved
    );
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
fn leaving_queue_preserves_paused_player_position_and_browsed_source() {
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    fixture.start(fixture.prepared(2, 0));
    fixture.observe_player(Phase::Playing);
    assert!(fixture.deck.request_pause());
    fixture.observe_player(Phase::Paused);
    fixture.deck.select_visible(11, 5);
    fixture.deck.focus = Remove;
    let stale = fixture.deck.access(Remove).unwrap();
    let position = fixture.deck.active.as_ref().unwrap().read().1;
    fixture.deck.leave().unwrap();
    assert!(!fixture.deck.open);
    assert_eq!(fixture.deck.resolve(&stale), Err(AccessError::Unavailable));
    assert_eq!(fixture.deck.phase, Phase::Paused);
    assert_eq!(fixture.deck.position, position);
    assert_eq!(
        fixture.deck.active.as_ref().unwrap().read(),
        (Phase::Paused, position)
    );
    fixture.deck.enter();
    assert_eq!(fixture.deck.resolve(&stale), Err(AccessError::Unavailable));
    assert_eq!(fixture.deck.queue.current, Some(2));
    assert_eq!(fixture.deck.phase, Phase::Paused);
    assert_eq!(fixture.deck.position, position);
    fixture.assert_selection(12, Remove, 2);
    let (_, saved) = Store::open(fixture.directory.clone()).unwrap();
    assert_eq!(saved.current, Some(2));
    assert_eq!(saved.position, position);
    assert!(fixture.deck.request_pause());
    fixture.observe_player(Phase::Playing);
}

#[test]
fn hidden_queue_keeps_playing_and_focus_loss_still_requires_explicit_resume() {
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    fixture.start(fixture.prepared(1, 0));
    fixture.observe_player(Phase::Playing);
    fixture.deck.select_visible(9, 5);
    fixture.deck.leave().unwrap();
    let start = fixture.deck.active.as_ref().unwrap().read().1;
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while fixture.deck.active.as_ref().unwrap().read().1 <= start {
        assert!(Instant::now() < deadline, "hidden queue did not advance");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(fixture.deck.pause_for_focus());
    fixture.observe_player(Phase::Paused);
    let position = fixture.deck.active.as_ref().unwrap().read().1;
    fixture.deck.queue.items.swap(0, 9);
    fixture.deck.enter();
    assert_eq!(fixture.deck.selected(), Some(10));
    assert_eq!(fixture.deck.cursor, 0);
    assert_eq!(fixture.deck.focus, Row(0));
    assert_eq!(fixture.deck.phase, Phase::Paused);
    assert_eq!(
        fixture.deck.active.as_ref().unwrap().read(),
        (Phase::Paused, position)
    );
}

#[test]
fn reopening_queue_keeps_an_explicit_stop_and_never_restarts_the_player() {
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    fixture.start(fixture.prepared(1, 0));
    fixture.observe_player(Phase::Playing);
    fixture.deck.halt();
    fixture.deck.position = 0;
    fixture.deck.leave().unwrap();
    let (store, queue) = Store::open(fixture.directory.clone()).unwrap();
    assert!(!fixture.deck.adopt_saved(queue, store, false));
    fixture.deck.enter();
    assert_eq!(fixture.deck.phase, Phase::Stopped);
    assert_eq!(fixture.deck.position, 0);
    assert!(fixture.deck.active.is_none());
}

#[test]
fn hidden_library_notice_tracks_acknowledged_focus_pause_and_explicit_stop() {
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    fixture.start(fixture.prepared(1, 0));
    fixture.observe_player(Phase::Playing);
    fixture.deck.leave().unwrap();
    let playing = fixture.deck.claim_library_notice();
    assert!(playing.contains("Звучит"));
    assert_eq!(fixture.deck.follow_library_notice(&playing, false), None);

    assert!(fixture.deck.pause_for_focus());
    fixture.observe_player(Phase::Paused);
    let paused = fixture.deck.follow_library_notice(&playing, false).unwrap();
    assert!(paused.contains("Пауза"));
    assert!(!paused.contains("Звучит"));
    assert_eq!(fixture.deck.follow_library_notice(&paused, false), None);

    fixture.deck.halt();
    let stopped = fixture.deck.follow_library_notice(&paused, false).unwrap();
    assert!(stopped.contains("Остановлено"));
    assert!(fixture.deck.active.is_none());
}

#[test]
fn hidden_queue_notice_never_overwrites_a_new_library_message_or_error() {
    for library_error in [false, true] {
        let mut fixture = Fixture::new();
        fixture.deck.enter();
        fixture.start(fixture.prepared(1, 0));
        fixture.observe_player(Phase::Playing);
        fixture.deck.leave().unwrap();
        let playing = fixture.deck.claim_library_notice();
        let newer = if library_error {
            playing.as_str()
        } else {
            "Изменения сведений сохранены."
        };
        fixture.deck.halt();
        assert_eq!(
            fixture.deck.follow_library_notice(newer, library_error),
            None
        );
        assert!(fixture.deck.library_notice.is_none());
        assert_eq!(fixture.deck.follow_library_notice(&playing, false), None);
    }
}

#[test]
fn reopening_stopping_and_returning_cannot_leave_the_old_playing_notice() {
    let mut fixture = Fixture::new();
    fixture.deck.enter();
    fixture.start(fixture.prepared(1, 0));
    fixture.observe_player(Phase::Playing);
    fixture.deck.leave().unwrap();
    let playing = fixture.deck.claim_library_notice();

    fixture.deck.enter();
    fixture.deck.halt();
    fixture.deck.position = 0;
    assert_eq!(fixture.deck.follow_library_notice(&playing, false), None);
    fixture.deck.leave().unwrap();
    let returned = fixture.deck.follow_library_notice(&playing, false).unwrap();

    assert!(returned.contains("Остановлено"));
    assert!(!returned.contains("Звучит"));
    assert!(fixture.deck.active.is_none());
    assert_eq!(fixture.deck.position, 0);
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
