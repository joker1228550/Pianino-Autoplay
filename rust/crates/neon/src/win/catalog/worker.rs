//! Background owners publish bounded snapshots. No worker holds App, HWND,
//! the musical document or the user's current collection.
use super::*;
use domain::{Failure, Page, Request};

pub(super) struct Search {
    pub request: Request,
    pub prefetch: bool,
    pub cancel: Arc<AtomicBool>,
    pub work: JoinHandle<Result<Page, Failure>>,
}

impl Panel {
    // Only a successful explicitly displayed page schedules its successor.
    // Existing CI fixture routes do not contain independent page bodies.
    pub(super) fn schedule_prefetch(&mut self) {
        self.prefetch_due = if !self.closing
            && (!self.ci || crate::catalog_fetch::paged_fixture_enabled())
            && self.tab == 1
            && self.query == self.session.view().query
            && self.session.view().failure.is_none()
            && self
                .session
                .view()
                .page
                .as_ref()
                .is_some_and(|page| page.has_more)
        {
            Some(self.now().saturating_add(750))
        } else {
            None
        };
    }

    fn launch_search(&mut self, request: Request, prefetch: bool) {
        if self.closing || self.job.is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let query = request.query.clone();
        match std::thread::Builder::new()
            .name(
                if prefetch {
                    "catalog-prefetch"
                } else {
                    "catalog-search"
                }
                .into(),
            )
            .spawn(move || crate::catalog_fetch::fetch(&query, &flag))
        {
            Ok(work) => {
                if prefetch {
                    self.prefetch_started = self.prefetch_started.saturating_add(1);
                } else {
                    self.search_started = self.search_started.saturating_add(1);
                }
                self.job = Some(Search {
                    request,
                    prefetch,
                    cancel,
                    work,
                });
            }
            Err(_) if prefetch => {
                self.session
                    .accept_prefetch(&request, Err(Failure::Busy), self.now());
            }
            Err(_) => {
                let _ = self
                    .session
                    .accept(&request, Err(Failure::Busy), self.now());
                self.message("Не удалось начать поиск. Повторите попытку.", true);
            }
        }
    }

    pub(super) fn finish_search(&mut self, blocking: bool) {
        if self
            .job
            .as_ref()
            .is_some_and(|job| blocking || job.work.is_finished())
        {
            let job = self.job.take().expect("finished search owner");
            let joined = job.work.join();
            let fault = match &joined {
                Err(_) => Some(FaultReason::WorkerPanic),
                Ok(Err(error)) if *error != Failure::Cancelled => Some(FaultReason::ReadOrDecode),
                _ => None,
            };
            if let Some(reason) = fault {
                self.failures.push(Fault {
                    operation: Operation::CatalogSearch,
                    reason,
                });
            }
            let reply = joined.unwrap_or(Err(Failure::InvalidRequest));
            if job.prefetch {
                if self
                    .session
                    .accept_prefetch(&job.request, reply, self.now())
                {
                    self.prefetch_admitted = self.prefetch_admitted.saturating_add(1);
                }
            } else {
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
                        self.schedule_prefetch();
                    }
                    Ok(false) => {} // An obsolete owner cannot change any UI state.
                    Err(error) => self.message(error, true),
                }
            }
        }
    }

    pub(super) fn tick(&mut self) {
        self.finish_search(false);
        if self.closing {
            return;
        }
        if self.job.is_none()
            && let Some(request) = self.pending.take()
        {
            self.launch_search(request, false);
        }
        if self.job.is_none() && self.prefetch_due.is_some_and(|due| self.now() >= due) {
            self.prefetch_due = None;
            if self.tab == 1
                && self.query == self.session.view().query
                && !self.material.open
                && !self.material.polls()
                && self.queue_draft.is_none()
                && self.queue_idle()
                && let Some(request) = self.session.begin_prefetch(self.now())
            {
                self.launch_search(request, true);
            }
        }
    }
}
