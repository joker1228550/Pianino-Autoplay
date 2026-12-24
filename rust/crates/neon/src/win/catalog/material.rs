//! A selected card, its prepared score, the private audition and the studio
//! document have separate owners. Completion never installs a document.
use super::*;
use crate::{
    catalog_project,
    library::{Id, Library, Song},
    notes::writing::Input,
    runtime::Phase,
};
use pianino_midi::project_file;
use pianino_neon::{catalog::SourceId, catalog_sequence};
use pianino_preview::{Preview, bank::Bank};

pub struct Ready {
    pub original: Arc<[u8]>,
    pub digest: [u8; 32],
    /// The actual request before a permitted VP redirect, also for browser captures.
    pub requested_url: String,
    pub prepared: Option<catalog_project::Prepared>,
    pub duration_ms: Option<f64>,
    pub issue: Option<String>,
}

/// Retain the exact prepared allocation as well as its generation and digest.
/// A catalog close/reopen or a repeated preparation cannot revalidate an old preview.
#[derive(Clone)]
pub(super) struct TransferSource {
    pub generation: u64,
    pub item: domain::Item,
    pub data: Arc<Ready>,
}
struct Completed {
    data: Ready,
    library: Result<Library, String>,
}
#[derive(Clone)]
struct Request {
    generation: u64,
    item: domain::Item,
    directory: Option<PathBuf>,
    ci: bool,
    captured: Option<crate::catalog_browser::Material>,
}
struct Work {
    request: Request,
    cancel: Arc<AtomicBool>,
    handle: JoinHandle<Result<Completed, String>>,
}
pub struct Listening {
    pub item: domain::Item,
    digest: [u8; 32],
    pub player: Player,
}
enum Written {
    Library {
        library: Box<Library>,
        song: Song,
        destination: String,
    },
    Original(PathBuf),
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    pub item: Option<domain::Item>,
    pub data: Option<Arc<Ready>>,
    pub note: String,
    pub error: bool,
    pub library: Option<Library>,
    pub library_error: String,
    pub destination: Option<Id>,
    pub saved: Option<Song>,
    pub saved_destination: String,
    pub listening: Option<Listening>,
    pub scroll: usize,
    pub saves: usize,
    generation: u64,
    pending: Option<Request>,
    work: Option<Work>,
    writer: Option<JoinHandle<Result<Written, String>>>,
}

impl State {
    pub(super) fn generation(&self) -> u64 {
        self.generation
    }
    pub fn can_transfer(&self) -> bool {
        self.open
            && self.provider() == Some(SourceId::VirtualPiano)
            && self.playable().is_some()
            && !self.loading()
            && !self.writing()
            && self
                .listening
                .as_ref()
                .is_none_or(|p| !p.player.read().0.busy())
    }
    pub(super) fn transfer_source(&self) -> Result<TransferSource, String> {
        if !self.can_transfer() {
            return Err("Подготовьте карточку Virtual Piano и остановите её прослушивание.".into());
        }
        Ok(TransferSource {
            generation: self.generation,
            item: self.item.clone().ok_or("Выберите карточку.")?,
            data: self.data.clone().ok_or("Карточка ещё не подготовлена.")?,
        })
    }
    pub(super) fn matches_transfer(&self, source: &TransferSource) -> bool {
        self.can_transfer()
            && self.generation == source.generation
            && self
                .item
                .as_ref()
                .is_some_and(|item| item.id == source.item.id)
            && self.data.as_ref().is_some_and(|data| {
                Arc::ptr_eq(data, &source.data) && data.digest == source.data.digest
            })
    }
    pub fn provider(&self) -> Option<SourceId> {
        self.item.as_ref().and_then(item_provider)
    }
    pub fn loading(&self) -> bool {
        self.pending.is_some()
            || self.work.as_ref().is_some_and(|work| {
                work.request.generation == self.generation && !work.cancel.load(Ordering::Acquire)
            })
    }
    pub fn writing(&self) -> bool {
        self.writer.is_some()
    }
    pub fn polls(&self) -> bool {
        self.pending.is_some()
            || self.work.is_some()
            || self.writing()
            || self
                .listening
                .as_ref()
                .is_some_and(|p| p.player.needs_poll(p.player.read().0))
    }
    pub fn playable(&self) -> Option<&catalog_project::Prepared> {
        self.data.as_ref()?.prepared.as_ref()
    }
    pub fn preview_matches(&self) -> bool {
        self.item
            .as_ref()
            .zip(self.data.as_ref())
            .zip(self.listening.as_ref())
            .is_some_and(|((item, data), playing)| {
                item.id == playing.item.id && data.digest == playing.digest
            })
    }
    pub fn can_save(&self) -> bool {
        !self.loading() && !self.writing() && self.playable().is_some() && self.library.is_some()
    }
    pub fn destination_name(&self) -> &str {
        match self.destination {
            None => "Вся музыка",
            Some(id) => self
                .library
                .as_ref()
                .and_then(|library| library.sets().iter().find(|s| s.id == id))
                .map_or("Подборка недоступна", |s| {
                    s.title.as_str()
                }),
        }
    }
    pub fn message(&mut self, text: impl Into<String>, error: bool) {
        self.note = text.into();
        self.error = error;
        self.scroll = 0;
    }
    fn retire(&mut self) {
        if let Some(work) = &self.work {
            work.cancel.store(true, Ordering::Release);
        }
        self.pending = None;
    }
    pub fn cancel(&mut self) {
        self.retire();
        self.message("Подготовка отменена. Текущая композиция сохранена.", false);
    }
    pub fn request(&mut self, item: domain::Item, directory: Option<PathBuf>, ci: bool) {
        self.begin(item, directory, ci, None);
    }
    pub(super) fn captured(
        &mut self,
        input: crate::catalog_browser::Material,
        directory: Option<PathBuf>,
        ci: bool,
    ) -> Result<(), String> {
        if self.writing() {
            return Err("Дождитесь завершения сохранения.".into());
        }
        let item =
            domain::Item::new(input.source(), input.url(), input.title()).map_err(str::to_owned)?;
        self.begin(item, directory, ci, Some(input));
        Ok(())
    }
    fn begin(
        &mut self,
        item: domain::Item,
        directory: Option<PathBuf>,
        ci: bool,
        captured: Option<crate::catalog_browser::Material>,
    ) {
        if self.writing() {
            self.message("Дождитесь завершения сохранения.", false);
            return;
        }
        self.open = true;
        if captured.is_none()
            && self.item.as_ref().map(|item| &item.id) == Some(&item.id)
            && (self.loading() || self.playable().is_some())
        {
            return;
        }
        self.retire();
        let Some(generation) = self.generation.checked_add(1) else {
            self.message("Закройте каталог и откройте его снова.", true);
            return;
        };
        self.generation = generation;
        self.item = Some(item.clone());
        self.data = None;
        self.saved = None;
        self.saved_destination.clear();
        self.library = None;
        self.library_error.clear();
        // A new explicit preparation starts with the visible All destination.
        // Subsequent selection is captured by save(), never read by its worker.
        self.destination = None;
        self.pending = Some(Request {
            generation,
            item,
            directory,
            ci,
            captured,
        });
        self.message("Получаем исходную композицию…", false);
        self.tick();
    }
    pub fn retry(&mut self, directory: Option<PathBuf>, ci: bool) {
        if self.writing() {
            self.message("Дождитесь завершения сохранения.", false);
            return;
        }
        if self.loading() {
            self.cancel();
        } else if let Some(item) = self.item.clone() {
            self.data = None;
            self.request(item, directory, ci);
        }
    }
    pub fn cycle_destination(&mut self) {
        if self.writing() {
            return;
        }
        let Some(library) = &self.library else {
            return;
        };
        self.destination = match self.destination {
            None => library.sets().first().map(|s| s.id),
            Some(id) => library
                .sets()
                .iter()
                .position(|s| s.id == id)
                .and_then(|i| library.sets().get(i + 1))
                .map(|s| s.id),
        };
    }
    pub fn stop(&mut self) {
        if let Some(p) = &mut self.listening {
            p.player.action(2);
        }
    }
    pub fn pause_for_focus(&mut self) {
        if let Some(p) = &mut self.listening {
            p.player.pause_for_focus();
        }
    }
    pub fn listen(
        &mut self,
        bank: Arc<Bank>,
        tone: pianino_preview::Tone,
        volume: u8,
        ci: bool,
        studio_busy: bool,
    ) -> Result<(), String> {
        let data = self
            .data
            .as_ref()
            .ok_or("Сначала подготовьте композицию.")?;
        let prepared = data
            .prepared
            .as_ref()
            .ok_or("Партия не готова к прослушиванию.")?;
        let item = self.item.clone().ok_or("Выберите композицию.")?;
        if studio_busy {
            return Err(
                "Остановите воспроизведение в студии перед прослушиванием каталога.".into(),
            );
        }
        if self.preview_matches() {
            let p = self.listening.as_mut().unwrap();
            let phase = p.player.read().0;
            if matches!(phase, Phase::Playing | Phase::Paused) {
                p.player.action(1);
            } else if !phase.busy() {
                p.player.action(0);
            }
            return Ok(());
        }
        let song = prepared.project.song();
        let duration = Preview::prepare_tone(song, &bank, 100, None, None, tone)
            .map_err(|_| "Эта партия превышает возможности предпросмотра. Исходник доступен для сохранения.")?
            .status()
            .duration;
        let mut player = Player::new(song.clone(), bank, ci, duration, None)?;
        player.set_sound(tone, 1., 0, duration);
        player.set_volume(volume);
        // Creating a new private player can fail. Keep the previous audition
        // intact until all preparation for the explicit new start succeeds.
        let next = Listening {
            item,
            digest: data.digest,
            player,
        };
        self.stop();
        self.listening = Some(next);
        self.listening.as_mut().unwrap().player.action(0);
        self.message(
            "Прослушивание клавиатурной партии. Открытый проект сохранён.",
            false,
        );
        Ok(())
    }
    pub fn save(&mut self) -> Result<(), String> {
        if !self.can_save() {
            return Err("Подготовьте партию и выберите доступную библиотеку.".into());
        }
        let data = self.data.clone().ok_or("Нет подготовленной партии.")?;
        let mut library = self.library.clone().ok_or("Библиотека недоступна.")?;
        let title = self
            .item
            .as_ref()
            .ok_or("Выберите композицию.")?
            .title
            .clone();
        let destination = self.destination;
        let destination_name = self.destination_name().to_owned();
        // The clone, immutable prepared bytes and set ID are fixed before the
        // worker starts. A changed external index fails its ordinary CAS gate.
        self.writer = Some(
            std::thread::Builder::new()
                .name("catalog-library-write".into())
                .spawn(move || {
                    let prepared = data.prepared.as_ref().ok_or("Партия не подготовлена.")?;
                    if !matches!(
                        Input::read(
                            &library.directory().join("catalog-check.pianino"),
                            &prepared.snapshot
                        )?,
                        Input::Score(_)
                    ) {
                        return Err("Подготовленная композиция не открывается как партия.".into());
                    }
                    let id =
                        library.save_snapshot(&prepared.snapshot, &title, None, destination)?;
                    let song = library
                        .songs()
                        .iter()
                        .find(|s| s.id == id)
                        .ok_or("Не удалось прочитать сохранённую композицию.")?
                        .clone();
                    Ok(Written::Library {
                        library: Box::new(library),
                        song,
                        destination: destination_name,
                    })
                })
                .map_err(|_| "Не удалось начать сохранение.")?,
        );
        self.message(
            "Добавляем подготовленную партию в выбранную подборку…",
            false,
        );
        Ok(())
    }
    pub fn export_original(&mut self, path: PathBuf) -> Result<(), String> {
        if self.loading() || self.writing() {
            return Err("Дождитесь завершения текущего действия.".into());
        }
        let data = self.data.clone().ok_or("Исходный файл ещё не получен.")?;
        self.writer = Some(
            std::thread::Builder::new()
                .name("catalog-original-write".into())
                .spawn(move || {
                    if project_file::sha256(&data.original) != data.digest {
                        return Err("Контрольная сумма исходника не совпадает.".into());
                    }
                    project_file::export_source_bytes(&path, &data.original)?;
                    Ok(Written::Original(path))
                })
                .map_err(|_| "Не удалось начать сохранение исходника.")?,
        );
        self.message("Сохраняем точную копию исходника…", false);
        Ok(())
    }
    pub fn tick(&mut self) {
        if let Some(p) = &mut self.listening {
            p.player.tick(Instant::now());
        }
        if self.work.as_ref().is_some_and(|w| w.handle.is_finished()) {
            let work = self.work.take().unwrap();
            let current =
                work.request.generation == self.generation && !work.cancel.load(Ordering::Acquire);
            let result = work
                .handle
                .join()
                .unwrap_or_else(|_| Err("Подготовка прервалась.".into()));
            if current {
                match result {
                    Ok(done) => {
                        let playable = done.data.prepared.is_some();
                        let note = done.data.issue.clone().unwrap_or_else(|| {
                            "Партия подготовлена. Можно прослушать её и добавить в библиотеку."
                                .into()
                        });
                        self.data = Some(Arc::new(done.data));
                        match done.library {
                            Ok(library) => self.library = Some(library),
                            Err(error) => self.library_error = error,
                        }
                        self.message(note, !playable);
                    }
                    Err(error) => self.message(error, true),
                }
            }
        }
        if self.work.is_none()
            && let Some(request) = self.pending.take()
        {
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            let input = request.clone();
            match std::thread::Builder::new()
                .name("catalog-material".into())
                .spawn(move || prepare(input, &flag))
            {
                Ok(handle) => {
                    self.work = Some(Work {
                        request,
                        cancel,
                        handle,
                    })
                }
                Err(_) => self.message("Не удалось начать подготовку.", true),
            }
        }
        if self.writer.as_ref().is_some_and(JoinHandle::is_finished) {
            match self.writer.take().unwrap().join() {
                Ok(Ok(Written::Library {
                    library,
                    song,
                    destination,
                })) => {
                    self.library = Some(*library);
                    self.saved = Some(song);
                    self.saved_destination = destination;
                    self.saves += 1;
                    self.message(
                        format!(
                            "Сохранено · {}. «Открыть в студии» загрузит эту запись отдельно.",
                            self.saved_destination
                        ),
                        false,
                    );
                }
                Ok(Ok(Written::Original(path))) => self.message(
                    format!("Исходник сохранён без изменений: {}", path.display()),
                    false,
                ),
                Ok(Err(error)) => self.message(error, true),
                Err(_) => self.message(
                    "Запись прервалась. Проверьте библиотеку перед повтором.",
                    true,
                ),
            }
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.retire();
        self.stop();
    }
}

fn prepare(request: Request, cancel: &AtomicBool) -> Result<Completed, String> {
    let (original, prepared, duration_ms, issue, requested_url) = match item_provider(&request.item)
    {
        Some(SourceId::OnlineSequencer) => {
            let material = match request.captured {
                Some(crate::catalog_browser::Material::Online(material))
                    if material.url == request.item.id =>
                {
                    material
                }
                Some(_) => return Err("Переданная страница принадлежит другой композиции.".into()),
                None => crate::catalog_material::fetch(&request.item.id, cancel, request.ci)
                    .map_err(|error| error.label().to_owned())?,
            };
            let original = material.bytes;
            let decoded = catalog_sequence::decode(original.clone(), cancel);
            let (prepared, duration_ms, issue) = match decoded {
                Ok(sequence) => match catalog_project::prepare(&sequence, &request.item.id, cancel)
                {
                    Ok(prepared) => (Some(prepared), Some(sequence.duration_ms), None),
                    Err(error) => (None, Some(sequence.duration_ms), Some(error)),
                },
                Err(error) => (None, None, Some(error.to_string())),
            };
            (
                original,
                prepared,
                duration_ms,
                issue,
                request.item.id.clone(),
            )
        }
        Some(SourceId::VirtualPiano) => {
            let material = match request.captured {
                Some(crate::catalog_browser::Material::Virtual(material))
                    if material.url == request.item.id =>
                {
                    material
                }
                Some(_) => return Err("Переданная страница принадлежит другой композиции.".into()),
                None => crate::catalog_virtual_fetch::fetch(&request.item.id, cancel, request.ci)?,
            };
            let ready = catalog_project::prepare_virtual_piano(&material, cancel);
            let requested_url = material.requested_url.clone();
            match ready {
                Ok(prepared) => {
                    let duration = prepared.project.sheet().map(|s| s.duration_ms);
                    (
                        material.bytes,
                        Some(prepared),
                        duration,
                        None,
                        requested_url,
                    )
                }
                Err(error) => (material.bytes, None, None, Some(error), requested_url),
            }
        }
        _ => return Err("Подготовка этого источника ещё не подключена.".into()),
    };
    let digest = project_file::sha256(&original);
    if cancel.load(Ordering::Acquire) {
        return Err("Подготовка отменена.".into());
    }
    let library = request
        .directory
        .ok_or_else(|| "Папка «Моя музыка» недоступна.".into())
        .and_then(Library::open);
    Ok(Completed {
        data: Ready {
            original,
            digest,
            requested_url,
            prepared,
            duration_ms,
            issue,
        },
        library,
    })
}

pub(super) fn activate(hwnd: Handle, app: &mut App, hit: Hit) {
    let directory = super::super::music::directory(app.ci);
    let ci = app.ci;
    match hit {
        Hit::Prepare => {
            let panel = app.catalog.as_mut().unwrap();
            panel.stop_prefetch();
            if let Some(item) = panel.session.view().selected_item().cloned() {
                panel.material.request(item, directory, ci);
                panel.focus = Hit::MaterialBack;
            }
        }
        Hit::MaterialBack => {
            let panel = app.catalog.as_mut().unwrap();
            panel.material.open = false;
            panel.focus = Hit::Prepare;
        }
        Hit::MaterialResume => {
            let panel = app.catalog.as_mut().unwrap();
            panel.stop_prefetch();
            panel.material.open = true;
            panel.focus = Hit::MaterialBack;
        }
        Hit::MaterialPreview => {
            let bank = app.bank.clone();
            let tone = app.sound.applied;
            let volume = app.player.volume();
            let busy = app.player.read().0.busy();
            let state = &mut app.catalog.as_mut().unwrap().material;
            if let Err(error) = state.listen(bank, tone, volume, ci, busy) {
                state.message(error, true);
            }
        }
        Hit::MaterialCancel => app.catalog.as_mut().unwrap().material.retry(directory, ci),
        Hit::MaterialStop => app.catalog.as_mut().unwrap().material.stop(),
        Hit::MaterialDestination => app.catalog.as_mut().unwrap().material.cycle_destination(),
        Hit::MaterialSave => {
            let state = &mut app.catalog.as_mut().unwrap().material;
            if let Err(error) = state.save() {
                state.message(error, true);
            }
        }
        Hit::MaterialTransfer => {
            if let Err(error) = super::transfer::open(hwnd, app) {
                app.catalog.as_mut().unwrap().material.message(error, true);
            }
        }
        Hit::MaterialOriginal => match document::pick_catalog_original(
            hwnd,
            ci,
            app.catalog.as_ref().and_then(|p| p.material.provider())
                == Some(SourceId::VirtualPiano),
        ) {
            Ok(Some(path)) => {
                let state = &mut app.catalog.as_mut().unwrap().material;
                if let Err(error) = state.export_original(path) {
                    state.message(error, true);
                }
            }
            Ok(None) => {}
            Err(error) => app.catalog.as_mut().unwrap().material.message(error, true),
        },
        Hit::MaterialSite => {
            let panel = app.catalog.as_mut().unwrap();
            if let Some(item) = &panel.material.item {
                panel.link = Some(Link {
                    url: item.id.clone(),
                    source: item_provider(item).unwrap_or(SourceId::OnlineSequencer),
                    root: panel.root.clone(),
                    ci,
                    material: true,
                });
            }
        }
        Hit::MaterialOpen => {
            let Some((library, song)) = app.catalog.as_ref().and_then(|panel| {
                panel
                    .material
                    .library
                    .clone()
                    .zip(panel.material.saved.clone())
            }) else {
                return;
            };
            // Capture the library that actually saved this card. Completion
            // verifies that store and the studio epoch before closing the panel.
            if let Err(error) = document::open_saved(hwnd, app, library, song) {
                app.catalog.as_mut().unwrap().material.message(error, true);
            }
        }
        Hit::MaterialUp | Hit::MaterialDown => {
            let state = &mut app.catalog.as_mut().unwrap().material;
            if hit == Hit::MaterialUp {
                state.scroll = state.scroll.saturating_sub(1);
            } else {
                state.scroll = state.scroll.saturating_add(1);
            }
        }
        _ => {}
    }
    arm(hwnd, app);
    invalidate(hwnd);
}

pub(super) fn item_provider(item: &domain::Item) -> Option<SourceId> {
    [SourceId::OnlineSequencer, SourceId::VirtualPiano]
        .into_iter()
        .find(|source| source.page_url(&item.id).is_ok_and(|url| url == item.id))
}

pub(super) fn provider_number(provider: Option<SourceId>) -> isize {
    match provider {
        Some(SourceId::OnlineSequencer) => 1,
        Some(SourceId::VirtualPiano) => 2,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://virtualpiano.net/music-sheet/fixture-vp-two/";
    const HTML: &[u8] =
        include_bytes!("../../catalog_virtual_fetch/fixtures/virtual-piano-fixture-vp-two.html");

    fn ready() -> Arc<Ready> {
        let cancel = AtomicBool::new(false);
        let material =
            crate::catalog_virtual_fetch::parse(Arc::from(HTML), URL, URL, &cancel).unwrap();
        Arc::new(Ready {
            original: material.bytes.clone(),
            digest: project_file::sha256(&material.bytes),
            requested_url: material.requested_url.clone(),
            prepared: Some(catalog_project::prepare_virtual_piano(&material, &cancel).unwrap()),
            duration_ms: None,
            issue: None,
        })
    }

    #[test]
    fn transfer_requires_the_same_available_prepared_card_and_generation() {
        let item = domain::Item::new(SourceId::VirtualPiano, URL, "Prepared card").unwrap();
        let mut state = State::default();
        state.open = true;
        state.item = Some(item.clone());
        state.data = Some(ready());
        state.generation = 7;
        let source = state.transfer_source().unwrap();
        assert!(state.matches_transfer(&source));
        state.generation += 1;
        assert!(!state.matches_transfer(&source));
        state.generation = source.generation;
        state.data = Some(ready());
        assert_eq!(state.data.as_ref().unwrap().digest, source.data.digest);
        assert!(!state.matches_transfer(&source));
        state.data = Some(source.data.clone());
        state.item = Some(
            domain::Item::new(
                SourceId::VirtualPiano,
                "https://virtualpiano.net/music-sheet/another-card/",
                "Another card",
            )
            .unwrap(),
        );
        assert!(!state.matches_transfer(&source));
        state.item = Some(item);
        state.open = false;
        assert!(state.transfer_source().is_err());
        assert!(!state.matches_transfer(&source));
        state.open = true;
        assert!(state.matches_transfer(&source));
        state.item = Some(
            domain::Item::new(
                SourceId::OnlineSequencer,
                "https://onlinesequencer.net/7",
                "OS",
            )
            .unwrap(),
        );
        assert!(state.transfer_source().is_err());
    }

    #[test]
    fn captured_browser_redirect_keeps_request_for_verified_transfer() {
        let initial = "https://virtualpiano.net/music-sheet/old-name/";
        let target = "https://virtualpiano.net/music-sheet/new-name/";
        let html: Arc<[u8]> = Arc::from(&b"<html><head><title>Fixture</title></head><body><div id=\"sheet-content\"><p class=\"wp-block-paragraph\">[as] d</p></div></body></html>"[..]);
        let cancel = AtomicBool::new(false);
        let crate::catalog_browser::Page::Virtual(material) = crate::catalog_browser::page(
            SourceId::VirtualPiano,
            initial,
            target,
            200,
            html,
            &cancel,
        )
        .unwrap() else {
            panic!("wrong browser provider");
        };
        let mut state = State::default();
        state
            .captured(
                crate::catalog_browser::Material::Virtual(material),
                None,
                true,
            )
            .unwrap();
        assert_eq!(state.item.as_ref().unwrap().id, target);
        let completed = state.work.take().unwrap().handle.join().unwrap().unwrap();
        state.data = Some(Arc::new(completed.data));
        let source = state.transfer_source().unwrap();
        assert_eq!(source.data.requested_url, initial);
        assert!(state.matches_transfer(&source));
        let prepared = source.data.prepared.as_ref().unwrap();
        let converted = crate::catalog_transfer::virtual_proposal(
            prepared,
            &source.data.requested_url,
            source.data.digest,
            &cancel,
        )
        .unwrap();
        assert!(!converted.notation.is_empty());
        assert!(
            crate::catalog_transfer::virtual_proposal(
                prepared,
                target,
                source.data.digest,
                &cancel,
            )
            .is_err()
        );
    }
}
