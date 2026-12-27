use super::{Handle, catalog};
use crate::session::attempt_review::{Receipt, Summary};
use pianino_neon::queue_work::{Lane, Task};
use std::{cell::RefCell, path::PathBuf};

pub(super) const READY: u32 = 0x81e8;

pub(super) enum Request {
    Catalog,
    Detail {
        receipt: Receipt,
        rows: Vec<Summary>,
    },
}

pub(super) enum Update {
    Catalog(catalog::Catalog),
    Detail(catalog::detail::Opened),
}

pub(super) struct Job {
    pub revision: u64,
    task: Option<Task<Result<Update, &'static str>>>,
}

thread_local! {
    // Closing a panel cancels its Task but retains this single worker.
    // Reopening replaces at most one pending request; a blocked filesystem
    // read cannot stall the UI or create another concurrent history reader.
    static READS: RefCell<Lane<Result<Update, &'static str>>> =
        RefCell::new(Lane::new("Pianino history reader"));
}

impl Job {
    pub fn start(
        root: PathBuf,
        request: Request,
        revision: u64,
        hwnd: Handle,
    ) -> Result<Self, &'static str> {
        let task = READS.with(|lane| {
            lane.try_borrow_mut()
                .map_err(|_| "Чтение истории уже подготавливается.")?
                .submit_notified(
                    move |cancelled| match request {
                        Request::Catalog => {
                            catalog::Catalog::read(&root, cancelled).map(Update::Catalog)
                        }
                        Request::Detail { receipt, rows } => {
                            catalog::detail::open_detail(&root, &receipt, &rows, cancelled)
                                .map(Update::Detail)
                        }
                    },
                    move || {
                        // Result publication precedes this wake. A retired or
                        // reused HWND cannot authorize another panel's reply;
                        // it polls only its own channel and captured revision.
                        unsafe { super::PostMessageW(hwnd, READY, 0, 0) };
                    },
                )
                .map_err(|_| "Не удалось начать чтение истории.")
        })?;
        Ok(Self {
            revision,
            task: Some(task),
        })
    }

    pub fn cancel(&self) {
        if let Some(task) = &self.task {
            task.cancel();
        }
    }

    pub fn poll(&mut self) -> Option<Result<Update, &'static str>> {
        Task::take(&mut self.task).map(|result| result.unwrap_or(Err("Чтение истории прервано.")))
    }
}
