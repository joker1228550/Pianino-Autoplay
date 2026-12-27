use super::{Handle, catalog};
use crate::session::attempt_review::{Receipt, Summary};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread::{self, JoinHandle},
};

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
    result: Receiver<Result<Update, &'static str>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Job {
    pub fn start(
        root: PathBuf,
        request: Request,
        revision: u64,
        hwnd: Handle,
    ) -> Result<Self, &'static str> {
        let (sender, result) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = stop.clone();
        let worker = thread::Builder::new()
            .name("Pianino history reader".into())
            .spawn(move || {
                let value = match request {
                    Request::Catalog => {
                        catalog::Catalog::read(&root, &cancelled).map(Update::Catalog)
                    }
                    Request::Detail { receipt, rows } => {
                        catalog::detail::open_detail(&root, &receipt, &rows, &cancelled)
                            .map(Update::Detail)
                    }
                };
                let _ = sender.send(value);
                // A wake has no action or pointer payload. The live panel reads
                // only its retained channel and checks the revision itself.
                unsafe { super::PostMessageW(hwnd, READY, 0, 0) };
            })
            .map_err(|_| "Не удалось начать чтение истории.")?;
        Ok(Self {
            revision,
            result,
            stop,
            worker: Some(worker),
        })
    }

    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn poll(&self) -> Option<Result<Update, &'static str>> {
        match self.result.try_recv() {
            Ok(value) => Some(value),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("Чтение истории прервано.")),
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
