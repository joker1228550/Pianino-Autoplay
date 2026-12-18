//! Background owners publish bounded snapshots. No worker holds App, HWND,
//! the musical document or the user's current collection.
use super::*;
use domain::{Failure, Page, Request};

pub(super) struct Search {
    pub request: Request,
    pub cancel: Arc<AtomicBool>,
    pub work: JoinHandle<Result<Page, Failure>>,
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
    }
}
