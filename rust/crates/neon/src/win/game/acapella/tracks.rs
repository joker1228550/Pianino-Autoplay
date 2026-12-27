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
            self.track_links_first = 0;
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

    pub(crate) fn track_detail_labels(&self) -> [(&'static str, String); 6] {
        let path = self.track_view.selected(&self.catalog.tracks).map_or_else(
            || "Путь: дорожка не выбрана".into(),
            |track| track.path().to_string_lossy().into_owned(),
        );
        [
            ("track-count", self.track_count_label()),
            ("track-name", self.track_label()),
            ("track-path", path),
            ("track-availability", self.track_availability_label().into()),
            ("track-duration", self.track_duration_label()),
            ("track-related", self.track_related_label()),
        ]
    }

    pub(crate) fn selected_track_details(&self) -> Option<&catalog_details::Details> {
        self.track_view
            .selected(&self.catalog.tracks)
            .and_then(|source| self.track_details.get(source))
    }

    pub(crate) fn track_availability_label(&self) -> &str {
        self.selected_track_details().map_or(
            "Доступность: нет выбранной дорожки",
            |row| row.availability.label(),
        )
    }

    pub(crate) fn track_duration_label(&self) -> String {
        self.selected_track_details().map_or_else(
            || "Длительность: —".into(),
            catalog_details::Details::duration_label,
        )
    }

    pub(crate) fn track_related_label(&self) -> String {
        self.selected_track_details().map_or_else(
            || "Связанные композиции: нет выбранной дорожки".into(),
            |row| row.page_label(self.track_links_first),
        )
    }

    pub(crate) fn track_related_rows(
        &self,
    ) -> impl Iterator<Item = (usize, &catalog_details::Link)> {
        self.selected_track_details().into_iter().flat_map(|row| {
            row.links
                .iter()
                .enumerate()
                .skip(row.page_start(self.track_links_first))
                .take(catalog_details::LINK_PAGE)
        })
    }

    pub(crate) fn track_detail_help(&self) -> String {
        match self.selected_track_details() {
            Some(row) if !row.issue.is_empty() => row.issue.clone(),
            Some(row) if matches!(row.availability, catalog_details::Availability::Missing | catalog_details::Availability::Unavailable | catalog_details::Availability::Changed) =>
                "Вернитесь в акапеллу и найдите прежний файл. Физический файл и сохранённые связи не удаляются.".into(),
            Some(_) => "Обновить перепроверяет доступность файлов и PCM выбранной дорожки. При привязке файл проверяется снова; сохранение остаётся отдельным действием.".into(),
            None => "Выберите дорожку или добавьте локальный аудиофайл.".into(),
        }
    }

    pub(super) fn track_detail_button_enabled(&self, key: usize) -> bool {
        match key {
            TRACK_LINKS_PREV => self
                .selected_track_details()
                .is_some_and(|row| row.page_start(self.track_links_first) != 0),
            TRACK_LINKS_NEXT => self.selected_track_details().is_some_and(|row| {
                row.page_start(self.track_links_first) + catalog_details::LINK_PAGE
                    < row.links.len()
            }),
            _ => true,
        }
    }

    pub(super) fn turn_track_links(&mut self, previous: bool) {
        if let Some(row) = self.selected_track_details() {
            let first = row.page_start(self.track_links_first);
            self.track_links_first = if previous {
                first.saturating_sub(catalog_details::LINK_PAGE)
            } else {
                row.page_start(first + catalog_details::LINK_PAGE)
            };
            self.ui_owner = PANEL_OWNER.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(super) fn analyze_selected_track(&mut self) -> Result<(), String> {
        if !self
            .selected_track_details()
            .is_some_and(catalog_details::Details::can_analyze)
        {
            return Ok(());
        }
        let Some(source) = self.track_view.selected(&self.catalog.tracks).cloned() else {
            return Ok(());
        };
        let owner = self.ui_owner;
        self.worker(move |stop, scan| {
            let result = measure(&source, stop, scan);
            Ok(ResultItem::CatalogAnalysis(owner, source, result))
        })
    }
}

fn measure(
    source: &Binding,
    stop: &AtomicBool,
    scan: &ScanProgress,
) -> Result<u64, OperationError> {
    let reader = Preparation::tracked(stop, scan).open_typed(source.clone())?;
    let report = reader.verified_report()?;
    if !report.matches(source) {
        return Err("Выбранный источник изменился во время анализа.".into());
    }
    Ok(report.analysis().frames)
}

/// Runs only inside the existing owned, cancellable settings worker. Read
/// actual catalog/link metadata and cheap availability for every source;
/// decode only the source selected by the preserved query and identity.
pub(super) fn read_catalog(
    root: PathBuf,
    mut view: catalog_view::View,
    stop: &AtomicBool,
    scan: &ScanProgress,
) -> Result<ResultItem, OperationError> {
    let catalog = Bindings::new(&root).catalog_typed(stop)?;
    let known = (root.file_name().is_some_and(|name| name == "P09"))
        .then(|| root.parent())
        .flatten()
        .filter(|path| path.join("music.pnlib").is_file())
        .and_then(|path| crate::library::Library::open(path.to_owned()).ok())
        .map(|library| {
            library
                .songs()
                .iter()
                .map(|song| catalog_details::Composition {
                    song: SongIdentity {
                        id: song.id,
                        digest: song.digest,
                    },
                    title: song.title.clone(),
                })
                .collect::<Vec<_>>()
        });
    let mut details = catalog_details::Snapshot::read_typed(&catalog, known.as_deref(), stop)?;
    let mut analysis_fault = None;
    view.refresh(&catalog.tracks);
    if let Some(source) = view.selected(&catalog.tracks)
        && details
            .get(source)
            .is_some_and(catalog_details::Details::can_analyze)
    {
        let result = match measure(source, stop, scan) {
            Ok(frames) => Ok(frames),
            Err(OperationError::Cancelled) => return Err(OperationError::Cancelled),
            Err(OperationError::Fault(error)) => {
                analysis_fault = Some(error.clone());
                Err(error)
            }
        };
        details.record_analysis(source, result);
    }
    // The UI still receives usable metadata when the selected file fails
    // decoding. Carry that first fault beside the snapshot so a later Stop
    // discards publication without hiding the failure.
    if analysis_fault.is_none() {
        OperationError::check_stop(stop)?;
    }
    Ok(ResultItem::Catalog {
        catalog,
        details: Box::new(details),
        analysis_fault,
    })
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

        fn dirty_drafts(&mut self) -> (Option<Binding>, Profile) {
            self.panel.settings().unwrap().volume = 37;
            self.panel.profile.correction_ms = 23;
            (self.panel.binding.clone(), self.panel.profile.clone())
        }

        fn assert_drafts(&self, binding: &Option<Binding>, profile: &Profile) {
            assert_eq!(&self.panel.binding, binding);
            assert_eq!(&self.panel.profile, profile);
            assert!(self.panel.track_changed());
            assert!(self.panel.profile_changed());
            assert_eq!(
                Bindings::new(&self.root)
                    .load(self.panel.song.unwrap())
                    .unwrap(),
                self.panel.saved_binding
            );
            assert_eq!(
                Profiles::new(&self.root).load().unwrap(),
                self.panel.saved_profile
            );
            assert!(self.panel.report.is_none());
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
    fn tracks_decoder_fault_survives_cancel_before_or_after_worker_completion() {
        for completed_before_cancel in [false, true] {
            let mut fixture = Fixture::new();
            let (draft, profile) = fixture.dirty_drafts();
            let source = fixture.root.join("broken.ogg");
            fs::write(&source, b"invalid local Ogg fixture").unwrap();
            let song = fixture.panel.song.unwrap();
            let (observed, fault) = mpsc::channel();
            let (release, wait) = mpsc::channel();
            fixture
                .panel
                .worker(move |stop, scan| {
                    let error = Preparation::tracked(stop, scan)
                        .attach_typed(song, source, Settings::default())
                        .err()
                        .expect("invalid Ogg must fail actual decoder preparation");
                    observed.send(error.clone()).unwrap();
                    wait.recv().unwrap();
                    Err(error)
                })
                .unwrap();
            let error = fault.recv_timeout(Duration::from_secs(3)).unwrap();
            let OperationError::Fault(expected) = error else {
                panic!("decoder fault was classified as cancellation");
            };
            if completed_before_cancel {
                release.send(()).unwrap();
                fixture.wait();
            }
            assert!(!fixture.panel.command(0, true, BACK));
            if !completed_before_cancel {
                release.send(()).unwrap();
            }
            fixture.finish();
            assert!(fixture.panel.error);
            assert_eq!(fixture.panel.status, expected);
            assert_eq!(fixture.panel.page, Page::Tracks);
            assert_eq!(fixture.panel.focused(), Some(TRACK_ADD));
            assert_eq!(fixture.panel.track_view.query(), "original");
            fixture.assert_drafts(&draft, &profile);
        }
    }

    #[test]
    fn tracks_real_preparation_cancel_preserves_drafts_and_close_waits_for_join() {
        for close_window in [false, true] {
            let mut fixture = Fixture::new();
            let (draft, profile) = fixture.dirty_drafts();
            let source = fixture.replacement.clone();
            let song = fixture.panel.song.unwrap();
            let (release, wait) = mpsc::channel();
            let (observed, outcome) = mpsc::channel();
            fixture
                .panel
                .worker(move |stop, scan| {
                    wait.recv().unwrap();
                    let error = Preparation::tracked(stop, scan)
                        .attach_typed(song, source, Settings::default())
                        .err()
                        .expect("cancelled preparation must not publish a reader");
                    observed.send(error.clone()).unwrap();
                    Err(error)
                })
                .unwrap();
            if close_window {
                assert!(fixture.panel.request_window_close(true));
                assert!(!fixture.panel.take_window_close());
            } else {
                assert!(!fixture.panel.command(0, true, BACK));
            }
            release.send(()).unwrap();
            assert_eq!(
                outcome.recv_timeout(Duration::from_secs(3)).unwrap(),
                OperationError::Cancelled
            );
            fixture.finish();
            assert!(!fixture.panel.error);
            assert_eq!(
                fixture.panel.status,
                "Проверка отменена. Настройки не изменены."
            );
            fixture.assert_drafts(&draft, &profile);
            assert_eq!(fixture.panel.take_window_close(), close_window);
            assert!(!fixture.panel.take_window_close());
        }
    }

    #[test]
    fn tracks_catalog_and_selected_analysis_faults_survive_late_cancel() {
        for whole_catalog in [false, true] {
            let mut fixture = Fixture::new();
            let (draft, profile) = fixture.dirty_drafts();
            let source = fixture.panel.catalog.tracks[0].clone();
            let mut bytes = fs::read(source.path()).unwrap();
            bytes[0] ^= 0xff;
            fs::write(source.path(), bytes).unwrap();
            fixture.panel.track_details = Box::new(
                catalog_details::Snapshot::read(
                    &fixture.panel.catalog,
                    Some(&[]),
                    &AtomicBool::new(false),
                )
                .unwrap(),
            );
            let root = fixture.root.clone();
            let view = fixture.panel.track_view.as_ref().clone();
            let owner = fixture.panel.ui_owner;
            let (observed, fault) = mpsc::channel();
            fixture
                .panel
                .worker(move |stop, scan| {
                    let result = if whole_catalog {
                        read_catalog(root, view, stop, scan)?
                    } else {
                        let measured = measure(&source, stop, scan);
                        ResultItem::CatalogAnalysis(owner, source, measured)
                    };
                    observed.send(result.fault().map(str::to_owned)).unwrap();
                    Ok(result)
                })
                .unwrap();
            let expected = fault
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .expect("changed file must retain the actual source fault");
            fixture.wait();
            assert!(!fixture.panel.command(0, true, BACK));
            fixture.finish();
            assert!(fixture.panel.error);
            assert_eq!(fixture.panel.status, expected);
            assert_eq!(fixture.panel.ui_owner, owner);
            let details = fixture.panel.selected_track_details().unwrap();
            assert_eq!(
                details.availability,
                catalog_details::Availability::Available
            );
            assert_eq!(details.frames(), None);
            assert!(details.issue.is_empty());
            fixture.assert_drafts(&draft, &profile);
        }
    }

    #[test]
    fn tracks_inventory_fault_after_cancel_does_not_open_pending_picker() {
        for target in [false, true] {
            let mut fixture = Fixture::new();
            let (draft, profile) = fixture.dirty_drafts();
            fixture
                .panel
                .worker(move |_, _| {
                    let error = "actual inventory failure".to_owned();
                    Ok(if target {
                        ResultItem::Targets(Err(error))
                    } else {
                        ResultItem::Outputs(Err(error))
                    })
                })
                .unwrap();
            fixture.panel.pending_picker = Some(picker::Kind::Vocal);
            fixture.wait();
            assert!(!fixture.panel.command(0, true, BACK));
            fixture.finish();
            assert!(fixture.panel.error);
            assert_eq!(fixture.panel.status, "actual inventory failure");
            assert!(fixture.panel.pending_picker.is_none());
            assert!(fixture.panel.picker.is_none());
            fixture.assert_drafts(&draft, &profile);
        }
    }

    #[test]
    fn tracks_panicked_worker_is_joined_before_close_and_keeps_error() {
        let mut fixture = Fixture::new();
        let (draft, profile) = fixture.dirty_drafts();
        fixture
            .panel
            .worker(|_, _| panic!("settings worker panic fixture"))
            .unwrap();
        fixture.wait();
        assert!(fixture.panel.request_window_close(true));
        assert!(!fixture.panel.take_window_close());
        fixture.finish();
        assert!(fixture.panel.error);
        assert_eq!(fixture.panel.status, "Проверка прервалась.");
        fixture.assert_drafts(&draft, &profile);
        assert!(fixture.panel.take_window_close());
        assert!(!fixture.panel.take_window_close());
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

    #[test]
    fn tracks_details_decode_only_selected_source_and_preserve_the_unsaved_settings_draft() {
        let mut fixture = Fixture::new();
        let stop = AtomicBool::new(false);
        let saved = fixture.panel.binding.clone().unwrap();
        let missing = saved
            .reuse_for(
                SongIdentity {
                    id: 99,
                    digest: [99; 32],
                },
                Settings::default(),
                &stop,
            )
            .unwrap();
        Bindings::new(&fixture.root).save(&missing, None).unwrap();
        fixture.panel.settings().unwrap().volume = 37;
        let draft = fixture.panel.binding.clone();
        let root = fixture.root.clone();
        let view = fixture.panel.track_view.as_ref().clone();
        fixture
            .panel
            .worker(move |stop, scan| read_catalog(root, view, stop, scan))
            .unwrap();
        fixture.finish();
        assert_eq!(fixture.panel.page, Page::Tracks);
        assert_eq!(fixture.panel.track_view.query(), "original");
        let details = fixture.panel.selected_track_details().unwrap();
        assert_eq!(
            details.availability,
            catalog_details::Availability::Verified
        );
        assert!(details.frames().is_some_and(|frames| frames > 0));
        assert_eq!(details.links.len(), 2);
        assert_eq!(fixture.panel.binding, draft);
        assert!(fixture.panel.track_changed());
        assert_eq!(
            Bindings::new(&fixture.root).load(saved.song()).unwrap(),
            Some(saved)
        );
        assert!(!fixture.panel.button_enabled(TRACK_LINKS_PREV));
        assert!(!fixture.panel.button_enabled(TRACK_LINKS_NEXT));
        fixture.panel.focus = TRACK_CHOOSE;
        fixture.panel.tab(false);
        assert_eq!(fixture.panel.focused(), Some(TRACK_USE));
        fixture.panel.focus = TRACK_LINKS_NEXT;
        assert_eq!(fixture.panel.focused(), Some(TRACK_SEARCH));
    }

    #[test]
    fn tracks_detail_results_cannot_cross_a_retired_selection_or_late_cancel() {
        for late_cancel in [false, true] {
            let mut fixture = Fixture::new();
            fixture.panel.track_details = Box::new(
                catalog_details::Snapshot::read(
                    &fixture.panel.catalog,
                    Some(&[]),
                    &AtomicBool::new(false),
                )
                .unwrap(),
            );
            fixture.panel.settings().unwrap().volume = 37;
            let draft = fixture.panel.binding.clone();
            let source = fixture.panel.catalog.tracks[0].clone();
            let owner = fixture.panel.ui_owner;
            fixture
                .panel
                .worker(move |_, _| Ok(ResultItem::CatalogAnalysis(owner, source, Ok(44_100))))
                .unwrap();
            fixture.wait();
            if late_cancel {
                fixture.panel.command(0, true, BACK);
            } else {
                fixture.panel.ui_owner = PANEL_OWNER.fetch_add(1, Ordering::Relaxed);
            }
            fixture.finish();
            assert_eq!(
                fixture.panel.selected_track_details().unwrap().frames(),
                None
            );
            assert_eq!(fixture.panel.binding, draft);
            assert_eq!(fixture.panel.track_view.query(), "original");
            assert_eq!(fixture.panel.page, Page::Tracks);
        }
    }

    #[test]
    fn tracks_detail_paging_keeps_all_shared_owners_and_skips_disabled_navigation() {
        let mut fixture = Fixture::new();
        let source = fixture.panel.binding.clone().unwrap();
        for id in 100..106 {
            let linked = source
                .reuse_for(
                    SongIdentity {
                        id,
                        digest: [id as u8; 32],
                    },
                    Settings::default(),
                    &AtomicBool::new(false),
                )
                .unwrap();
            Bindings::new(&fixture.root).save(&linked, None).unwrap();
        }
        let root = fixture.root.clone();
        let view = fixture.panel.track_view.as_ref().clone();
        fixture
            .panel
            .worker(move |stop, scan| read_catalog(root, view, stop, scan))
            .unwrap();
        fixture.finish();
        assert_eq!(fixture.panel.metric(157), 7);
        assert_eq!(fixture.panel.metric(158), 0);
        fixture.panel.focus = TRACK_CHOOSE;
        fixture.panel.tab(false);
        assert_eq!(fixture.panel.focused(), Some(TRACK_LINKS_NEXT));
        let owner = fixture.panel.ui_owner;
        fixture.panel.command(0, true, TRACK_LINKS_NEXT);
        assert_ne!(fixture.panel.ui_owner, owner);
        assert_eq!(fixture.panel.metric(158), 3);
        fixture.panel.command(0, true, TRACK_LINKS_NEXT);
        assert_eq!(fixture.panel.metric(158), 6);
        assert_eq!(
            fixture
                .panel
                .track_related_rows()
                .map(|(_, row)| row.song.id)
                .collect::<Vec<_>>(),
            [105]
        );
        assert!(!fixture.panel.button_enabled(TRACK_LINKS_NEXT));
        fixture.panel.command(0, true, TRACK_LINKS_PREV);
        assert_eq!(fixture.panel.metric(158), 3);
        fixture.panel.command(0, true, TRACK_LINKS_PREV);
        assert_eq!(fixture.panel.metric(158), 0);
        assert_eq!(fixture.panel.binding, Some(source));
    }

    #[test]
    fn tracks_empty_loading_and_no_search_results_keep_the_accessible_tree_live() {
        use crate::accessibility::{Bounds, Node, Published, Role, Scene};

        let mut fixture = Fixture::new();
        let layout = crate::canvas::Layout::new(880, 520, 96);
        let mut published = Published::default();
        for query in ["", "does not match", "original"] {
            if query.is_empty() {
                fixture.panel.catalog = Catalog::default();
            } else {
                fixture.panel.catalog = Bindings::new(&fixture.root)
                    .catalog(&AtomicBool::new(false))
                    .unwrap();
            }
            fixture
                .panel
                .track_view
                .refresh(&fixture.panel.catalog.tracks);
            fixture.panel.set_track_query(query).unwrap();
            let mut root = Node::new(
                "pianino.studio",
                "Pianino Studio",
                Role::Pane,
                Bounds {
                    x: 0.,
                    y: 0.,
                    width: 880.,
                    height: 520.,
                },
            );
            root.parent.clear();
            let mut nodes = vec![root];
            nodes.extend(
                fixture
                    .panel
                    .track_detail_labels()
                    .into_iter()
                    .zip(layout.accessible_p09_track_details())
                    .map(|((id, label), bounds)| {
                        Node::new(format!("p09.{id}"), label, Role::Text, bounds)
                    }),
            );
            assert!(published.publish(Scene {
                context: "G05".into(),
                nodes
            }));
            assert!(published.live);
        }
    }
}
