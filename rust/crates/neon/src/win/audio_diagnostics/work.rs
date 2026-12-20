use super::*;
use pianino_neon::audio_diagnostics::{CapturePlan, Session};
use pianino_output::{
    loopback::{
        control::{Control, Progress, Signal},
        trace::Trace,
    },
    wasapi::{
        Wasapi,
        capture::{self, Termination},
    },
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};

pub(super) enum Request {
    Devices,
    Capture {
        root: PathBuf,
        endpoint: String,
        seconds: u32,
    },
    Command {
        args: Vec<OsString>,
        analysis: bool,
    },
}
pub(super) enum Ready {
    Devices(Vec<(String, String)>),
    Report(Report),
}
pub(super) struct Task {
    pub work: JoinHandle<Result<Ready, String>>,
    pub progress: Arc<Mutex<Option<Progress>>>,
    pub control: Arc<Control>,
    cancelled: Arc<AtomicBool>,
}
impl Task {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.control.cancel();
    }
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(super) fn deferred() -> (Self, std::sync::mpsc::Sender<Result<Ready, String>>) {
        let (send, receive) = std::sync::mpsc::channel();
        let task = Self {
            work: thread::spawn(move || {
                receive
                    .recv_timeout(Duration::from_secs(3))
                    .unwrap_or_else(|_| Err("Test completion deadline".into()))
            }),
            progress: Arc::new(Mutex::new(None)),
            control: Arc::new(Control::default()),
            cancelled: Arc::new(AtomicBool::new(false)),
        };
        (task, send)
    }
}

pub(super) fn spawn(exe: PathBuf, request: Request, ci: bool) -> Result<Task, String> {
    let progress = Arc::new(Mutex::new(None));
    let control = Arc::new(Control::default());
    let cancelled = Arc::new(AtomicBool::new(false));
    let (p, c, s) = (
        Arc::clone(&progress),
        Arc::clone(&control),
        Arc::clone(&cancelled),
    );
    let work = thread::Builder::new()
        .name("sound-diagnostics".into())
        .spawn(move || {
            match request {
                Request::Devices => {
                    let rows = if ci || !capture::permitted() {
                        Vec::new()
                    } else {
                        Wasapi::active_endpoints()?
                    };
                    if rows.len() > 128
                        || rows.iter().any(|(id, label)| {
                            id.is_empty()
                                || id.len() > 32767
                                || label.len() > 1024
                                || id.chars().any(char::is_control)
                                || label.chars().any(char::is_control)
                        })
                    {
                        return Err("Список звуковых выходов недостоверен.".into());
                    }
                    if s.load(Ordering::Acquire) {
                        return Err("Проверка устройств отменена.".into());
                    }
                    Ok(Ready::Devices(rows))
                }
                Request::Capture {
                    root,
                    endpoint,
                    seconds,
                } => {
                    if ci || !capture::permitted() {
                        return Err("Настоящая запись в автоматическом стенде запрещена.".into());
                    }
                    let plan = CapturePlan::new(root.clone(), endpoint.clone(), seconds)?;
                    let id = root
                        .file_name()
                        .and_then(|s| s.to_str())
                        .ok_or("Нет идентификатора записи.")?
                        .to_owned();
                    let (mut session, mut trace) = (None, None);
                    let result = capture::record(
                        &id,
                        &endpoint,
                        seconds,
                        &c,
                        |event| {
                            if let Ok(mut progress) = p.try_lock() {
                                *progress = Some(event);
                            }
                        },
                        || {
                            session = Some(Session::begin(plan)?);
                            trace = Some(Trace::begin()?);
                            Ok(())
                        },
                    );
                    let sender = trace.map(|t| t.finish()).unwrap_or_default();
                    let Some(session) = session else {
                        return Err(result
                            .err()
                            .unwrap_or_else(|| "Запись отменена до создания файлов.".into()));
                    };
                    match result {
                        Ok(take) => {
                            let reason = match take.termination {
                                Termination::Finished => "finished",
                                Termination::Stopped => "stopped",
                                Termination::Cancelled => "cancelled",
                                Termination::DeviceError => "device-error",
                                Termination::NoPackets => "no-packets",
                            };
                            session
                                .finish(
                                    take.recording,
                                    reason,
                                    take.started_qpc,
                                    take.ended_qpc,
                                    sender,
                                )
                                .map(|v| Ready::Report(v.report))
                        }
                        Err(error) => {
                            let reason = if c.signal() != Signal::Continue {
                                "cancelled"
                            } else {
                                "device-error"
                            };
                            // A failed device Start leaves an explicit terminal marker;
                            // an interrupted/partial payload is never guessed ready.
                            if let Err(save_error) = session.finish(None, reason, 0, 0, sender) {
                                return Err(format!("{error} Сохранение состояния записи не подтверждено: {save_error}"));
                            }
                            Err(error)
                        }
                    }
                }
                Request::Command { args, analysis } => {
                    let text = recognition::command::run(
                        &exe,
                        &args,
                        &s,
                        Duration::from_secs(if analysis { 1860 } else { 60 }),
                        16 * 1024 * 1024,
                        256 * 1024,
                    )?;
                    let marker = "PIANINO-AUDIO-INSPECTION-1\n";
                    let start = text
                        .rfind(marker)
                        .ok_or("Модуль не подтвердил состояние записи.")?;
                    if start != 0 && text.as_bytes().get(start - 1) != Some(&b'\n') {
                        return Err("Неверный ответ звуковой диагностики.".into());
                    }
                    Report::decode(&text[start..]).map(Ready::Report)
                }
            }
        })
        .map_err(|_| "Не удалось запустить фоновую диагностику.".to_owned())?;
    Ok(Task {
        work,
        progress,
        control,
        cancelled,
    })
}
