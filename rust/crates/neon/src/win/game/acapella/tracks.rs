//! Text input belongs to the visible local library search. It never
//! dispatches configured piano shortcuts or starts a target transport.
use super::*;

impl Panel {
    pub(crate) fn set_track_query(&mut self, value: &str) -> Result<(), &'static str> {
        if self.page != Page::Tracks
            || self.picker.is_some()
            || self.track_composing
            || !self.button_enabled(TRACK_SEARCH)
        {
            return Err("Поиск сейчас недоступен.");
        }
        let changed = self.track_view.set_query(value, &self.catalog.tracks)?;
        self.track_query_changed(changed);
        Ok(())
    }

    fn track_query_changed(&mut self, changed: bool) {
        if changed {
            // Search may remove or replace the selected row. A previously
            // retained Bind command must not apply to that new selection.
            self.ui_owner = PANEL_OWNER.fetch_add(1, Ordering::Relaxed);
            self.notice(
                format!(
                    "Найдено: {} из {}",
                    self.track_view.rows().len(),
                    self.catalog.tracks.len()
                ),
                false,
            );
        }
    }

    fn track_text_result(&mut self, result: Result<bool, &'static str>) {
        match result {
            Ok(changed) => self.track_query_changed(changed),
            Err(error) => self.notice(error, true),
        }
    }

    pub(crate) fn track_label(&self) -> String {
        self.track_view
            .selected(&self.catalog.tracks)
            .and_then(|track| track.path().file_name())
            .map_or_else(
                || {
                    if self.catalog.tracks.is_empty() {
                        "Нет дорожек".into()
                    } else {
                        "Ничего не найдено".into()
                    }
                },
                |name| name.to_string_lossy().into_owned(),
            )
    }

    pub(crate) fn track_count_label(&self) -> String {
        format!(
            "{} / {} · всего {}",
            self.track_view.position().map_or(0, |row| row + 1),
            self.track_view.rows().len(),
            self.catalog.tracks.len()
        )
    }
}

pub(in crate::win) fn route(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> bool {
    let Some(panel) = app.game.acapella.as_mut() else {
        return false;
    };
    if panel.page != Page::Tracks || panel.picker.is_some() {
        return false;
    }
    let search = panel.focused() == Some(TRACK_SEARCH) && panel.button_enabled(TRACK_SEARCH);
    match msg {
        0x08 | ime::END | ime::LAYOUT_CHANGED => {
            panel.track_composing = false;
            panel.track_view.reset_composition();
            return false;
        }
        ime::START if search => {
            panel.track_composing = true;
            panel.track_view.reset_composition();
            return false;
        }
        ime::UPDATE if search && lp & ime::RESULT != 0 => {
            panel.track_view.reset_composition();
            match ime::result(hwnd) {
                Ok(text) => {
                    let result = panel.track_view.insert(&text, &panel.catalog.tracks);
                    panel.track_text_result(result);
                }
                Err(error) => panel.notice(error, true),
            }
            ime::remaining(hwnd, wp, lp);
        }
        0x100 | 0x102 | 0x201 if panel.track_composing => return true,
        0x102 | ime::CHARACTER => {
            // Backspace is handled once on keydown. Ctrl shortcuts cannot
            // also append their generated WM_CHAR to the query.
            if search
                && !(msg == 0x102 && unsafe { GetKeyState(17) < 0 && GetKeyState(18) >= 0 })
                && let Ok(unit) = u16::try_from(wp)
            {
                let result = panel.track_view.char_unit(unit, &panel.catalog.tracks);
                panel.track_text_result(result);
            }
        }
        0x100 if wp == 27 && !panel.busy() && !panel.track_view.query().is_empty() => {
            if lp & (1 << 30) == 0 {
                let _ = panel.set_track_query("");
                panel.focus = TRACK_SEARCH;
                panel.notice("Поиск очищен. Esc возвращает к акапелле.", false);
            }
        }
        0x100 if search => {
            // SAFETY: modifiers are read only for input delivered to our
            // focused window. There is no global hook or key injection.
            let (ctrl, shift, alt) = unsafe {
                (
                    GetKeyState(17) < 0,
                    GetKeyState(16) < 0,
                    GetKeyState(18) < 0,
                )
            };
            if alt {
                return false;
            }
            accessibility::product_focus();
            if wp == 9 {
                panel.tab(shift);
            } else if wp == 27 {
                panel.command(hwnd, app.ci, BACK);
            } else if wp == 13 {
                panel.focus = if panel.button_enabled(TRACK_USE) {
                    TRACK_USE
                } else {
                    TRACK_ADD
                };
            } else if ctrl {
                match wp {
                    0x41 => panel.track_view.select_all(),
                    0x56 if lp & (1 << 30) == 0 => match clipboard::paste(hwnd) {
                        Ok(text) => {
                            let result = panel.track_view.insert(&text, &panel.catalog.tracks);
                            panel.track_text_result(result);
                        }
                        Err(error) => panel.notice(error, true),
                    },
                    _ => {}
                }
            } else {
                let changed = panel.track_view.key(wp, shift, &panel.catalog.tracks);
                panel.track_query_changed(changed);
            }
        }
        _ => return false,
    }
    invalidate(hwnd);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::mpsc,
        time::{Duration, Instant},
    };

    struct Fixture {
        root: PathBuf,
        panel: Panel,
        replacement: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "pianino-g05-worker-{}-{}",
                std::process::id(),
                PANEL_OWNER.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            let original = root.join("original.ogg");
            let replacement = root.join("replacement.ogg");
            let bytes = include_bytes!("../../../../../../fixtures/p09/synthetic.ogg");
            fs::write(&original, bytes).unwrap();
            fs::write(&replacement, bytes).unwrap();
            let song = SongIdentity {
                id: 43,
                digest: [43; 32],
            };
            let binding =
                Binding::attach(song, original, Settings::default(), &AtomicBool::new(false))
                    .unwrap();
            Bindings::new(&root).save(&binding, None).unwrap();
            let project = pianino_midi::Project::open(include_bytes!(
                "../../../../../../fixtures/t10-chords.mid"
            ))
            .unwrap();
            let review = Arc::new(
                pianino_assist::majestic::prepare(
                    &project,
                    &keys::Mapping::Virtual.preparation(),
                    pianino_assist::majestic::Tempo::Keep,
                )
                .unwrap(),
            );
            let mut panel = Panel::open_at(
                root.clone(),
                Some((song.id, song.digest)),
                "Local test".into(),
                review,
                keys::Mapping::Virtual,
                [0x71, 0x72, 0x73],
                workspace::Mode::Automatic,
            )
            .unwrap();
            panel.page = Page::Tracks;
            panel.focus = TRACK_ADD;
            panel.catalog = Bindings::new(&root)
                .catalog(&AtomicBool::new(false))
                .unwrap();
            panel.track_view.refresh(&panel.catalog.tracks);
            panel.set_track_query("original").unwrap();
            Self {
                root,
                panel,
                replacement,
            }
        }

        fn result(&self) -> ResultItem {
            let stop = AtomicBool::new(false);
            let scan = ScanProgress::default();
            let (binding, reader) = Preparation::tracked(&stop, &scan)
                .attach(
                    self.panel.song.unwrap(),
                    self.replacement.clone(),
                    self.panel.binding.as_ref().unwrap().settings,
                )
                .unwrap();
            ResultItem::Attachment(binding, reader.verified_report().unwrap())
        }

        fn wait(&self) {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !self
                .panel
                .job
                .as_ref()
                .unwrap()
                .thread
                .as_ref()
                .unwrap()
                .is_finished()
            {
                assert!(Instant::now() < deadline, "fixture worker did not finish");
                thread::yield_now();
            }
        }

        fn finish(&mut self) {
            self.wait();
            let job = self.panel.job.take().unwrap();
            self.panel.finish(job);
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn tracks_worker_cancel_preserves_filter_selection_and_binding_even_after_completion() {
        for completed_before_cancel in [false, true] {
            let mut fixture = Fixture::new();
            let original = fixture.panel.binding.clone();
            let result = fixture.result();
            let (send, wait) = mpsc::channel();
            fixture
                .panel
                .worker(move |_, _| {
                    wait.recv().unwrap();
                    Ok(result)
                })
                .unwrap();
            if completed_before_cancel {
                send.send(()).unwrap();
                fixture.wait();
            }
            assert!(!fixture.panel.command(0, true, BACK));
            assert_eq!(fixture.panel.page, Page::Tracks);
            assert!(
                fixture
                    .panel
                    .job
                    .as_ref()
                    .unwrap()
                    .stop
                    .load(Ordering::Acquire)
            );
            if !completed_before_cancel {
                send.send(()).unwrap();
            }
            fixture.finish();
            assert_eq!(fixture.panel.page, Page::Tracks);
            assert_eq!(fixture.panel.focused(), Some(TRACK_ADD));
            assert_eq!(fixture.panel.track_view.query(), "original");
            assert_eq!(fixture.panel.track_view.current(), Some(0));
            assert_eq!(fixture.panel.binding, original);
            assert!(fixture.panel.report.is_none());
            assert_eq!(
                Bindings::new(&fixture.root)
                    .load(fixture.panel.song.unwrap())
                    .unwrap(),
                original
            );
        }
    }

    #[test]
    fn tracks_failed_attachment_keeps_page_and_success_moves_only_the_completed_draft() {
        let mut fixture = Fixture::new();
        let original = fixture.panel.binding.clone();
        fixture
            .panel
            .worker(|_, _| Err("selected source unavailable".into()))
            .unwrap();
        fixture.finish();
        assert_eq!(fixture.panel.page, Page::Tracks);
        assert_eq!(fixture.panel.track_view.query(), "original");
        assert_eq!(fixture.panel.binding, original);
        assert!(fixture.panel.error);
        let result = fixture.result();
        fixture.panel.worker(move |_, _| Ok(result)).unwrap();
        assert_eq!(fixture.panel.page, Page::Tracks);
        assert_eq!(fixture.panel.binding, original);
        fixture.finish();
        assert_eq!(fixture.panel.page, Page::Settings);
        assert_eq!(fixture.panel.focused(), Some(SAVE_TRACK));
        assert_eq!(
            fixture.panel.binding.as_ref().unwrap().path(),
            fixture.replacement
        );
        assert!(fixture.panel.track_changed());
        assert_eq!(
            Bindings::new(&fixture.root)
                .load(fixture.panel.song.unwrap())
                .unwrap(),
            original
        );
        fixture.panel.command(0, true, SAVE_TRACK);
        assert!(!fixture.panel.track_changed());
        assert_eq!(
            Bindings::new(&fixture.root)
                .load(fixture.panel.song.unwrap())
                .unwrap(),
            fixture.panel.binding
        );
    }
}
