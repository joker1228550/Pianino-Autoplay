//! Background owners publish bounded snapshots. No worker holds App, HWND,
//! the musical document or the user's current collection.
use super::*;
use domain::{Failure, Page, Request};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) struct Search {
    pub request: Request,
    pub cancel: Arc<AtomicBool>,
    pub work: JoinHandle<Result<Page, Failure>>,
}

pub(super) struct QueueResult {
    queue: Option<Queue>,
    message: Result<String, String>,
}

fn ticks() -> i64 {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let value = elapsed.as_nanos() / 100 + 621_355_968_000_000_000;
    value.min(i64::MAX as u128) as i64
}

impl Panel {
    pub(super) fn tick(&mut self) {
        if self.job.as_ref().is_some_and(|job| job.work.is_finished()) {
            let job = self.job.take().expect("finished search owner");
            let reply = job.work.join().unwrap_or(Err(Failure::InvalidRequest));
            match self.session.accept(&job.request, reply, self.now()) {
                Ok(true) => {
                    self.restore_position();
                    let view = self.session.view();
                    if let Some(failure) = &view.failure {
                        self.message(failure.label(), true);
                    } else if let Some(page) = &view.page {
                        let text = if page.items.is_empty() {
                            "По этому запросу композиций нет.".into()
                        } else if page.unreadable > 0 {
                            format!(
                                "Найдено: {}. Пропущено нераспознанных карточек: {}.",
                                page.items.len(),
                                page.unreadable
                            )
                        } else {
                            format!("Найдено композиций: {}.", page.items.len())
                        };
                        self.message(text, false);
                    }
                    self.save_history();
                }
                Ok(false) => {} // An obsolete owner cannot change any UI state.
                Err(error) => self.message(error, true),
            }
        }
        if self.job.is_none()
            && let Some(request) = self.pending.take()
        {
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            let query = request.query.clone();
            match std::thread::Builder::new()
                .name("catalog-search".into())
                .spawn(move || crate::catalog_fetch::fetch(&query, &flag))
            {
                Ok(work) => {
                    self.job = Some(Search {
                        request,
                        cancel,
                        work,
                    })
                }
                Err(_) => {
                    let _ = self
                        .session
                        .accept(&request, Err(Failure::Busy), self.now());
                    self.message("Не удалось начать поиск. Повторите попытку.", true);
                }
            }
        }
        if self
            .queue_work
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
        {
            let work = self.queue_work.take().expect("finished queue owner");
            match work.join() {
                Ok(result) => {
                    if let Some(queue) = result.queue {
                        self.queue_snapshot = queue.snapshot();
                        self.queue = Some(queue);
                    }
                    let (message, error) = match result.message {
                        Ok(text) => (text, false),
                        Err(text) => (text, true),
                    };
                    self.queue_note = Some((message.clone(), error));
                    if self.tab == 3 {
                        self.message(message, error);
                        self.row = self.row.min(self.rows().saturating_sub(1));
                        self.top = self.top.min(self.row);
                    }
                }
                Err(_) => {
                    let text = "Не удалось завершить действие. Откройте очередь заново.";
                    self.queue_note = Some((text.into(), true));
                    if self.tab == 3 {
                        self.message(text, true);
                    }
                }
            }
        }
    }

    fn queue_path(&mut self) -> Option<PathBuf> {
        if let Some(root) = &self.root {
            Some(root.join("Catalog"))
        } else {
            self.message("Папка профиля недоступна. Очередь не сохранена.", true);
            None
        }
    }

    pub(super) fn queue_load(&mut self) {
        if self.queue_busy() {
            return;
        }
        let Some(path) = self.queue_path() else {
            return;
        };
        let work = std::thread::Builder::new()
            .name("catalog-queue-read".into())
            .spawn(move || match Queue::open(path) {
                Ok(queue) => {
                    let message = queue
                        .warning()
                        .unwrap_or("Очередь прочитана. Загрузки не запускаются автоматически.")
                        .to_owned();
                    QueueResult {
                        queue: Some(queue),
                        message: Ok(message),
                    }
                }
                Err(error) => QueueResult {
                    queue: None,
                    message: Err(error.to_string()),
                },
            });
        self.queue_started(work);
    }

    pub(super) fn queue_import(&mut self, source: PathBuf) {
        if self.queue_busy() {
            return;
        }
        let Some(destination) = self.queue_path() else {
            return;
        };
        if !source.is_absolute() {
            self.message("Выберите папку прежнего профиля с файлом очереди.", true);
            return;
        }
        let work = std::thread::Builder::new().name("catalog-queue-copy".into()).spawn(move || {
            // import_from requires a new destination. Never pre-create it or
            // overwrite an existing copy. Only its profile parent may be new.
            let parent = destination.parent().expect("Catalog has a parent");
            if std::fs::create_dir_all(parent).is_err() {
                return QueueResult { queue: None, message: Err("Не удалось открыть папку профиля.".into()) };
            }
            match Queue::import_from(source, destination, &AtomicBool::new(false)) {
                Ok(queue) => QueueResult { queue: Some(queue), message: Ok("Копия прежней очереди открыта. Исходный файл сохранён; загрузки ожидают отдельного запуска.".into()) },
                Err(error) => QueueResult { queue: None, message: Err(error.to_string()) },
            }
        });
        self.queue_started(work);
    }

    pub(super) fn queue_action(&mut self, hit: Hit) {
        if self.queue_busy() {
            return;
        }
        let Some(mut queue) = self.queue.take() else {
            return;
        };
        self.queue_snapshot = queue.snapshot();
        let id = self.queue_snapshot.get(self.row).map(|job| job.id.clone());
        let work = std::thread::Builder::new().name("catalog-queue-write".into()).spawn(move || {
            let cancel = AtomicBool::new(false);
            let ids: Vec<_> = id.as_deref().into_iter().collect();
            let result = match hit {
                Hit::QueueCancel => queue.cancel(&ids, ticks(), &cancel),
                Hit::QueueRetry => queue.retry(&ids, ticks(), &cancel),
                Hit::QueueClear => queue.clear_finished(&cancel),
                _ => Ok(0),
            };
            let message = result.map(|count| {
                if hit == Hit::QueueRetry {
                    format!("В ожидание возвращено: {count}. Скачивание пока выполняется через сайт.")
                } else { format!("Изменено записей: {count}. Очередь сохранена.") }
            }).map_err(|error| error.to_string());
            QueueResult { queue: Some(queue), message }
        });
        self.queue_started(work);
    }

    fn queue_started(&mut self, work: std::io::Result<JoinHandle<QueueResult>>) {
        match work {
            Ok(work) => {
                self.queue_work = Some(work);
                self.message("Работаем с копией очереди…", false);
            }
            Err(_) => self.message("Не удалось начать действие. Откройте очередь заново.", true),
        }
    }
}
