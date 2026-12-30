//! The desktop reads the native queue protocol rather than reimplementing
//! its disk format. A stale or malformed snapshot never enables a write.
use pianino_recognition::options::Options;
use std::collections::BTreeMap;

const BAD: &str = "Не удалось подтвердить состояние очереди. Обновите список.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Engine {
    #[default]
    BasicPitch,
    Dettato,
}

impl Engine {
    pub fn name(self) -> &'static str {
        match self {
            Self::BasicPitch => "basic-pitch",
            Self::Dettato => "dettato-native",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::BasicPitch => "Локальная очередь · Basic Pitch",
            Self::Dettato => "Локальная очередь · Dettato (эксперимент)",
        }
    }

    /// The bound queue is the only authority for the chosen engine. This
    /// guidance describes intended use, not a recognition or quality verdict.
    pub fn manual_guidance(self) -> &'static str {
        match self {
            Self::BasicPitch => "Корень очереди · Basic Pitch: один инструмент; без разделения.",
            Self::Dettato => {
                "Корень очереди · Dettato (эксп.): несколько инструментов; партии приблизительны."
            }
        }
    }

    pub fn model_label(self) -> &'static str {
        match self {
            Self::BasicPitch => "Путь к закреплённой модели ONNX:",
            Self::Dettato => "Папка четырёх проверенных моделей Dettato:",
        }
    }

    fn limit(self) -> u64 {
        match self {
            Self::BasicPitch => 1100,
            Self::Dettato => 113,
        }
    }
}

pub const MANUAL_ENGINE_HELP: &str = "Движок выбирается вручную при создании очереди. Автовыбор и отдельный движок для сольного пианино ещё не допущены.\n\nBasic Pitch — один инструмент, быстрый ручной вариант; не разделяет партии. Это не гарантия точности.\n\nDettato (эксперимент) — несколько инструментов или вокал; разделение партий приблизительное. Сомнительную запись оцените самостоятельно.\n\nПри распознавании аудио оба движка создают MIDI без педали сустейна (CC64). Длительность ноты — оценка, а не точное время отпускания клавиши. Сила нажатия (velocity) условная: Basic Pitch использует активацию нот модели, Dettato для мелодических нот — уверенность распознавания.\n\nЧтобы сменить движок, подключите или создайте другую очередь в отдельной папке. Существующие задачи и результаты сохраняются.\n\nГотовый MIDI (.mid/.midi) откройте через «Моя музыка» без распознавания. Для аудио укажите локальный файл или разрешённую прямую HTTPS-ссылку на поддерживаемый медиафайл. Ссылка на страницу YouTube не является прямым аудиофайлом.\n\nВерсия модели меняется отдельно через «Модели…». Не прерывайте выполняемое распознавание.";

pub const READY_MIDI_GUIDANCE: &str =
    "Это готовый MIDI. Откройте его через «Моя музыка»; распознавание не требуется.";

/// A local MIDI-looking source is never sent to the audio worker as a
/// transcription request. This is an extension hint, not a file-type verdict.
pub fn local_ready_midi(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mid") || ext.eq_ignore_ascii_case("midi"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Incomplete,
    Queued,
    Running,
    CancelPending,
    Ready,
    NoNotes,
    Failed,
    Cancelled,
    Interrupted,
    TimedOut,
}

impl Phase {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "preparation-incomplete" => Self::Incomplete,
            "queued" => Self::Queued,
            "running-or-interrupted" => Self::Running,
            "cancel-requested" => Self::CancelPending,
            "ready" => Self::Ready,
            "no-notes" => Self::NoNotes,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            "interrupted" => Self::Interrupted,
            "timed-out" => Self::TimedOut,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Incomplete => "Подготовка не завершена",
            Self::Queued => "Ожидает запуска",
            Self::Running => "Запущено или прервано",
            Self::CancelPending => "Запрошена отмена",
            Self::Ready => "Готово · нужна проверка",
            Self::NoNotes => "Ноты не найдены",
            Self::Failed => "Ошибка",
            Self::Cancelled => "Отменено",
            Self::Interrupted => "Прервано",
            Self::TimedOut => "Истекло время",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub attempt: Option<u32>,
    pub phase: Phase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Run,
    RunCheckpoint,
    Resume,
    Checkpoints,
    Cancel,
    Recover,
    Retry,
    Verify,
}

impl Action {
    pub fn starts_worker(self) -> bool {
        matches!(self, Self::Run | Self::RunCheckpoint | Self::Resume)
    }

    pub fn command(self, engine: Engine) -> &'static str {
        if engine == Engine::Dettato {
            match self {
                Self::Run => return "--recognition-dettato-run",
                Self::RunCheckpoint => return "--recognition-dettato-run-checkpoint",
                Self::Resume => return "--recognition-dettato-resume",
                Self::Checkpoints => return "--recognition-dettato-checkpoints",
                _ => {}
            }
        }
        match self {
            Self::Run => "--recognition-run",
            Self::RunCheckpoint => "--recognition-run-checkpoint",
            Self::Resume => "--recognition-resume",
            Self::Checkpoints => "--recognition-checkpoints",
            Self::Cancel => "--recognition-cancel",
            Self::Recover => "--recognition-recover",
            Self::Retry => "--recognition-retry",
            Self::Verify => "--recognition-check-result",
        }
    }
}

impl Job {
    pub fn allows(&self, action: Action, owned_worker: bool) -> bool {
        let Some(n) = self.attempt else {
            return false;
        };
        match action {
            Action::Run | Action::RunCheckpoint => {
                !owned_worker && n > 0 && self.phase == Phase::Queued
            }
            Action::Resume => !owned_worker && n > 1 && self.phase == Phase::Queued,
            Action::Checkpoints => !owned_worker && n > 0,
            Action::Cancel => n > 0 && matches!(self.phase, Phase::Queued | Phase::Running),
            Action::Recover => {
                !owned_worker
                    && n > 0
                    && matches!(self.phase, Phase::Running | Phase::CancelPending)
            }
            Action::Retry => {
                !owned_worker
                    && n < 64
                    && matches!(
                        self.phase,
                        Phase::Incomplete
                            | Phase::NoNotes
                            | Phase::Failed
                            | Phase::Cancelled
                            | Phase::Interrupted
                            | Phase::TimedOut
                    )
            }
            Action::Verify => n > 0 && self.phase == Phase::Ready,
        }
    }
}

/// The read-only backend receipt is checked before enabling the two
/// checkpoint-specific start commands. No filesystem path is accepted here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cache {
    Absent,
    Verified {
        completed: u32,
        total: u32,
        bytes: u64,
    },
}

impl Cache {
    pub fn parse(text: &str, engine: Engine) -> Result<Self, &'static str> {
        let lines: Vec<_> = text.lines().collect();
        fn number(value: &str, key: &str, limit: u64) -> Result<u64, &'static str> {
            let raw = value.strip_prefix(key).ok_or(BAD)?;
            let n: u64 = raw.parse().map_err(|_| BAD)?;
            if n > limit || n.to_string() != raw {
                return Err(BAD);
            }
            Ok(n)
        }
        match lines.as_slice() {
            ["status=checkpoint-absent", "writes=none", "activation=none"] => Ok(Self::Absent),
            [
                "status=checkpoint-verified",
                completed,
                total,
                bytes,
                "writes=none",
                "activation=none",
            ] => {
                let (done_key, total_key) = match engine {
                    Engine::BasicPitch => ("windows.completed=", "windows.total="),
                    Engine::Dettato => ("segments.completed=", "segments.total="),
                };
                let completed = number(completed, done_key, engine.limit())? as u32;
                let total = number(total, total_key, engine.limit())? as u32;
                let bytes = number(bytes, "cache.bytes=", 192 * 1024 * 1024)?;
                if total == 0 || completed > total || bytes == 0 {
                    return Err(BAD);
                }
                Ok(Self::Verified {
                    completed,
                    total,
                    bytes,
                })
            }
            _ => Err(BAD),
        }
    }

    pub fn allows(self, action: Action) -> bool {
        matches!(
            (self, action),
            (Self::Absent, Action::RunCheckpoint) | (Self::Verified { .. }, Action::Resume)
        )
    }

    pub fn label(self, engine: Engine) -> String {
        match self {
            Self::Absent => match engine {
                Engine::BasicPitch => "Кэша нет. Можно начать с сохранением окон.".into(),
                Engine::Dettato => "Кэша нет. Можно начать с сохранением сегментов.".into(),
            },
            Self::Verified {
                completed, total, ..
            } => {
                format!("Контрольные точки проверены: {completed}/{total}.")
            }
        }
    }
}

/// Reports only completed inference windows, never the percentage of the
/// entire job (decode, post-processing and durable publication are separate).
/// A new instance is allocated for every owned worker/attempt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub done: u32,
    pub total: u32,
    pub invalid: bool,
    pub checkpoint: bool,
    pub restored: u32,
    pub refused: bool,
    pub model_error: bool,
    pub engine: Engine,
    pub allow_restore: bool,
}

impl Progress {
    pub fn for_worker(engine: Engine, action: Action) -> Self {
        Self {
            engine,
            checkpoint: engine == Engine::Dettato || action != Action::Run,
            allow_restore: action == Action::Resume,
            ..Self::default()
        }
    }

    pub fn observe(&mut self, line: &str) {
        if line == "checkpoint-error=refused;next=explicit-fresh-run" {
            self.refused = true;
            return;
        }
        if line == "model-error=unavailable" && self.engine == Engine::Dettato {
            self.model_error = true;
            return;
        }
        let (raw, checkpoint, engine) =
            if let Some(raw) = line.strip_prefix("stage=inference;done=") {
                (raw, false, Engine::BasicPitch)
            } else if let Some(raw) = line.strip_prefix("stage=checkpoint;done=") {
                (raw, true, Engine::BasicPitch)
            } else if let Some(raw) = line.strip_prefix("stage=segment;done=") {
                (raw, true, Engine::Dettato)
            } else {
                return;
            };
        if self.invalid || self.refused || self.model_error {
            return;
        }
        if engine != self.engine {
            self.invalid = true;
            return;
        }
        let parse = || {
            let (done, total) = raw.split_once(";total=")?;
            let (total, restored) = if checkpoint {
                let (total, source) = total.split_once(";source=")?;
                let restored = match source {
                    "restored" => true,
                    "computed" => false,
                    _ => return None,
                };
                (total, restored)
            } else {
                (total, false)
            };
            let d: u32 = done.parse().ok()?;
            let t: u32 = total.parse().ok()?;
            (d.to_string() == done && t.to_string() == total).then_some((d, t, restored))
        };
        if let Some((done, total, restored)) = parse()
            && (1..=self.engine.limit() as u32).contains(&total)
            && done > 0
            && done <= total
            && done == self.done + 1
            && self.checkpoint == checkpoint
            && (self.total == 0 || self.total == total)
            && (!restored || (self.allow_restore && self.restored == self.done))
        {
            self.done = done;
            self.total = total;
            if restored {
                self.restored += 1;
            }
        } else {
            self.invalid = true;
        }
    }

    pub fn label(self, live: bool) -> String {
        if self.model_error {
            "Модели Dettato недоступны или не прошли проверку.".into()
        } else if self.refused {
            "Контрольные точки отклонены. Повторите задачу с нуля.".into()
        } else if self.engine == Engine::Dettato {
            if self.invalid {
                "Прогресс сегментов не подтверждён".into()
            } else if self.total == 0 {
                if live {
                    "Подготовка записи и моделей · число сегментов ещё неизвестно".into()
                } else {
                    "Прогресс доступен только для задачи этого окна".into()
                }
            } else {
                format!(
                    "Сегменты: {}/{} · из кэша: {} · новых: {}{}",
                    self.done,
                    self.total,
                    self.restored,
                    self.done - self.restored,
                    if self.done == self.total && live {
                        " · обработка результата"
                    } else {
                        ""
                    }
                )
            }
        } else if self.invalid {
            "Прогресс окон не подтверждён".into()
        } else if self.total == 0 {
            if live {
                "Подготовка записи и модели · число окон ещё неизвестно".into()
            } else {
                "Прогресс доступен только для задачи этого окна".into()
            }
        } else if self.checkpoint {
            format!(
                "Окна модели: {}/{} · из кэша: {} · новых: {}{}",
                self.done,
                self.total,
                self.restored,
                self.done - self.restored,
                if self.done == self.total && live {
                    " · обработка"
                } else {
                    ""
                }
            )
        } else {
            format!(
                "Вычислено окон модели: {} / {} ({}%){}",
                self.done,
                self.total,
                self.done * 100 / self.total,
                if self.done == self.total && live {
                    " · обработка результата"
                } else {
                    ""
                }
            )
        }
    }
}

/// Fit the shared logical recognition layout into a monitor's available
/// client area without exceeding its requested scale. Native DPI remains
/// separate from this effective layout DPI.
pub const CLIENT_WIDTH: i32 = 764;
pub const CLIENT_HEIGHT: i32 = 570;

pub fn fit_dpi(requested: u32, width: i32, height: i32) -> u32 {
    let limit = |available: i32, logical: i32| {
        ((i64::from(available.max(1)) * 96) / i64::from(logical)).max(1) as u32
    };
    requested
        .max(1)
        .min(limit(width, CLIENT_WIDTH))
        .min(limit(height, CLIENT_HEIGHT))
}

fn hex(s: &str, length: usize) -> bool {
    s.len() == length
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn hash(s: &str, name: &str) -> Result<String, &'static str> {
    let prefix = format!("{name}=");
    let mut values = s.lines().filter_map(|line| line.strip_prefix(&prefix));
    let value = values.next().filter(|v| hex(v, 64)).ok_or(BAD)?;
    if values.next().is_some() {
        return Err(BAD);
    }
    Ok(value.to_owned())
}

/// Actual byte counts from the private worker, never a guessed time or
/// a percentage for a response without Content-Length.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransferProgress {
    #[default]
    Connecting,
    Receiving {
        bytes: u64,
        total: Option<u64>,
    },
    Validating(u64),
    Publishing(u64),
    Invalid,
}

impl TransferProgress {
    pub fn observe(&mut self, line: &str) {
        self.observe_bounded(
            line,
            pianino_neon::recognition_selection::SOURCE_LIMIT as u64,
        );
    }

    pub fn observe_bounded(&mut self, line: &str, limit: u64) {
        let number = |text: &str| -> Option<u64> {
            let n: u64 = text.parse().ok()?;
            (n <= limit && n.to_string() == text).then_some(n)
        };
        let next = (|| {
            let line = line.strip_prefix("link-progress=")?;
            let (phase, rest) = line.split_once(";bytes=")?;
            if phase == "receive" {
                let (bytes, total) = rest.split_once(";total=")?;
                let bytes = number(bytes)?;
                let total = if total == "unknown" {
                    None
                } else {
                    Some(number(total)?)
                };
                if total.is_some_and(|n| bytes > n) {
                    return None;
                }
                match *self {
                    Self::Connecting if bytes == 0 => {}
                    Self::Receiving {
                        bytes: old,
                        total: old_total,
                    } if bytes > old && total == old_total => {}
                    _ => return None,
                }
                Some(Self::Receiving { bytes, total })
            } else {
                let bytes = number(rest)?;
                if bytes == 0 {
                    return None;
                }
                match (*self, phase) {
                    (Self::Receiving { bytes: done, total }, "validate")
                        if done == bytes && total.is_none_or(|n| n == bytes) =>
                    {
                        Some(Self::Validating(bytes))
                    }
                    (Self::Validating(done), "publish") if done == bytes => {
                        Some(Self::Publishing(bytes))
                    }
                    _ => None,
                }
            }
        })();
        *self = next.unwrap_or(Self::Invalid);
    }

    pub fn model_label(self) -> String {
        match self {
            Self::Connecting => "Пакет моделей · проверка предложения и соединение…".into(),
            Self::Validating(_) => "Пакет получен · проверка подписи, файлов и SHA-256…".into(),
            Self::Publishing(_) => "Пакет проверен · сохранение ZIP…".into(),
            _ => self.label(),
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Connecting => "Получение исходника · соединение…".into(),
            Self::Receiving {
                bytes,
                total: Some(total),
            } if total != 0 => format!(
                "Получено {:.2}/{:.2} МиБ · {}%",
                bytes as f64 / 1048576.,
                total as f64 / 1048576.,
                bytes * 100 / total
            ),
            Self::Receiving { bytes, .. } => format!(
                "Получено {:.2} МиБ · общий размер неизвестен",
                bytes as f64 / 1048576.
            ),
            Self::Validating(_) => "Исходник получен · проверка аудио и SHA-256…".into(),
            Self::Publishing(_) => "Исходник проверен · сохранение…".into(),
            Self::Invalid => "Прогресс получения не подтверждён".into(),
        }
    }
}

#[cfg(test)]
mod transfer_progress_tests {
    use super::TransferProgress as P;

    #[test]
    fn known_and_unknown_totals_and_distinct_validation_publication() {
        let mut p = P::default();
        p.observe("link-progress=receive;bytes=0;total=1000");
        p.observe("link-progress=receive;bytes=500;total=1000");
        assert!(p.label().contains("50%"));
        p.observe("link-progress=receive;bytes=1000;total=1000");
        p.observe("link-progress=validate;bytes=1000");
        assert_eq!(p, P::Validating(1000));
        p.observe("link-progress=publish;bytes=1000");
        assert_eq!(p, P::Publishing(1000));
        let mut p = P::default();
        p.observe("link-progress=receive;bytes=0;total=unknown");
        p.observe("link-progress=receive;bytes=1000;total=unknown");
        assert!(!p.label().contains('%'));
        p.observe("link-progress=validate;bytes=1000");
        assert_eq!(p, P::Validating(1000));
    }

    #[test]
    fn model_and_audio_transfer_limits_are_independent() {
        let mut audio = P::default();
        let mut models = P::default();
        let limit = pianino_neon::model_package::ARCHIVE_LIMIT;
        let audio_limit = pianino_neon::recognition_selection::SOURCE_LIMIT as u64;
        let start = format!("link-progress=receive;bytes=0;total={audio_limit}");
        audio.observe(&start);
        assert_eq!(
            audio,
            P::Receiving {
                bytes: 0,
                total: Some(audio_limit)
            }
        );
        models.observe_bounded(&start, limit);
        assert_eq!(models, P::Invalid);
        let mut models = P::default();
        models.observe_bounded(
            &format!("link-progress=receive;bytes=0;total={limit}"),
            limit,
        );
        models.observe_bounded(
            &format!("link-progress=receive;bytes={limit};total={limit}"),
            limit,
        );
        models.observe_bounded(&format!("link-progress=validate;bytes={limit}"), limit);
        assert_eq!(models, P::Validating(limit));
        assert!(models.model_label().contains("подписи"));
    }

    #[test]
    fn progress_rejects_invented_counts_regressions_and_phase_skips() {
        for bad in [
            "link-progress=receive;bytes=9;total=1000",
            "link-progress=receive;bytes=0;total=536870913",
            "link-progress=publish;bytes=1000",
            "link-progress=receive;bytes=00;total=unknown",
        ] {
            let mut p = P::default();
            p.observe(bad);
            assert_eq!(p, P::Invalid);
        }
        for bad in [
            "link-progress=receive;bytes=0;total=1000",
            "link-progress=receive;bytes=600;total=unknown",
            "link-progress=receive;bytes=1001;total=1000",
            "link-progress=validate;bytes=500",
            "link-progress=publish;bytes=500",
        ] {
            let mut p = P::default();
            p.observe("link-progress=receive;bytes=0;total=1000");
            p.observe("link-progress=receive;bytes=500;total=1000");
            p.observe(bad);
            assert_eq!(p, P::Invalid);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadedSource {
    pub bytes: u64,
    pub digest: String,
}

impl DownloadedSource {
    pub fn parse(text: &str, extension: &str) -> Result<Self, &'static str> {
        let lines: Vec<_> = text.lines().collect();
        let [status, format, bytes, digest, readback, activation] = lines.as_slice() else {
            return Err(BAD);
        };
        let size = bytes.strip_prefix("bytes=").ok_or(BAD)?;
        let count: u64 = size.parse().map_err(|_| BAD)?;
        let value = digest.strip_prefix("sha256=").ok_or(BAD)?;
        if *status != "status=downloaded"
            || !matches!(extension, "wav" | "mp3" | "flac" | "ogg" | "m4a" | "mp4")
            || format.strip_prefix("format=") != Some(extension)
            || count == 0
            || count > pianino_neon::recognition_selection::SOURCE_LIMIT as u64
            || count.to_string() != size
            || !hex(value, 64)
            || *readback != "readback=verified"
            || *activation != "activation=none"
            || !text.ends_with('\n')
        {
            return Err(BAD);
        }
        Ok(Self {
            bytes: count,
            digest: value.into(),
        })
    }

    pub fn parse_with_info(
        text: &str,
        extension: &str,
    ) -> Result<(Self, pianino_neon::recognition_selection::SourceGeometry), &'static str> {
        use pianino_neon::recognition_selection::SourceGeometry;
        let (old, info) = text
            .split_once("PIANINO-DOWNLOADED-SOURCE-INFO-1\n")
            .ok_or(BAD)?;
        let downloaded = Self::parse(old, extension)?;
        let mut lines = info.lines();
        let mut read = |key: &str| lines.next().and_then(|l| l.strip_prefix(key)).ok_or(BAD);
        let decimal = |s: &str| -> Result<u64, &'static str> {
            let n: u64 = s.parse().map_err(|_| BAD)?;
            if n.to_string() != s {
                return Err(BAD);
            }
            Ok(n)
        };
        if decimal(read("source.bytes=")?)? != downloaded.bytes
            || read("source.sha256=")? != downloaded.digest
        {
            return Err(BAD);
        }
        let rate = u32::try_from(decimal(read("source.rate=")?)?).map_err(|_| BAD)?;
        let channels = u16::try_from(decimal(read("source.channels=")?)?).map_err(|_| BAD)?;
        let frames = decimal(read("source.frames=")?)?;
        let geometry = SourceGeometry::new(rate, channels, frames).map_err(|_| BAD)?;
        if read("activation=")? != "none"
            || lines.next().is_some()
            || !info.ends_with('\n')
            || info.contains('\r')
        {
            return Err(BAD);
        }
        Ok((downloaded, geometry))
    }

    pub fn matches_plan(&self, text: &str) -> bool {
        let expected = format!("source.bytes={}", self.bytes);
        let mut sizes = text
            .lines()
            .filter(|line| line.starts_with("source.bytes="));
        sizes.next() == Some(expected.as_str())
            && sizes.next().is_none()
            && hash(text, "source.sha256").ok().as_ref() == Some(&self.digest)
    }
}

#[cfg(test)]
mod link_receipt_tests {
    use super::*;

    #[test]
    fn downloaded_source_binds_original_not_selected_pcm_and_rejects_bad_receipts() {
        let digest = "1".repeat(64);
        let text = format!(
            "status=downloaded\nformat=ogg\nbytes=1024\nsha256={digest}\nreadback=verified\nactivation=none\n"
        );
        let source = DownloadedSource::parse(&text, "ogg").unwrap();
        let plan = format!(
            "source.bytes=1024\nsource.sha256={digest}\ninput.sha256={}\n",
            "2".repeat(64)
        );
        assert!(source.matches_plan(&plan));
        for bad in [
            plan.replace("source.bytes=1024", "source.bytes=1025"),
            plan.replace(&digest, &"3".repeat(64)),
            format!("{plan}source.bytes=1024\n"),
            format!("{plan}source.sha256={digest}\n"),
        ] {
            assert!(!source.matches_plan(&bad));
        }
        for bad in [
            text.replace("1024", "01024"),
            text.replace("1024", "536870913"),
            text.replace("activation=none", "activation=run"),
            text.replace("readback=verified", "readback=unknown"),
            format!("{text}extra=field\n"),
        ] {
            assert!(DownloadedSource::parse(&bad, "ogg").is_err());
        }
        assert!(DownloadedSource::parse(&text, "mp3").is_err());
        assert!(DownloadedSource::parse(&text.replace("1024", "536870912"), "ogg").is_ok());
    }

    #[test]
    fn downloaded_geometry_is_bound_to_original_hash_and_exact_source_clock() {
        use pianino_neon::recognition_selection::Selection;
        let digest = "1".repeat(64);
        let prefix = format!(
            "status=downloaded\nformat=wav\nbytes=75497516\nsha256={digest}\nreadback=verified\nactivation=none\n"
        );
        let text = format!(
            "{prefix}PIANINO-DOWNLOADED-SOURCE-INFO-1\nsource.bytes=75497516\nsource.sha256={digest}\nsource.rate=8000\nsource.channels=1\nsource.frames=37748736\nactivation=none\n"
        );
        let (_, geometry) = DownloadedSource::parse_with_info(&text, "wav").unwrap();
        assert_eq!(geometry.duration_label(), "1:18:38.592");
        assert!(geometry.selection(None).is_err());
        assert_eq!(
            geometry
                .selection(Some(Selection {
                    start_us: 3_600_000_001,
                    end_us: Some(3_601_000_001)
                }))
                .unwrap(),
            28800001..28808001
        );
        for bad in [
            text.replace("source.bytes=75497516", "source.bytes=75497517"),
            text.replace(
                &format!("source.sha256={digest}"),
                &format!("source.sha256={}", "2".repeat(64)),
            ),
            text.replace("source.rate=8000", "source.rate=7999"),
            text.replace("source.channels=1", "source.channels=3"),
            text.replace("source.frames=37748736", "source.frames=86400001"),
            text.replace("source.frames=37748736", "source.frames=037748736"),
            format!("{text}activation=none\n"),
        ] {
            assert!(DownloadedSource::parse_with_info(&bad, "wav").is_err());
        }
        assert!(DownloadedSource::parse_with_info(&prefix, "wav").is_err());
    }
}

/// The new probe is separate from the canonical JOB-4 approval. Recompute
/// the old plan digest first and bind geometry and exact input identity.
pub fn inspected_plan(
    text: &str,
    engine: Engine,
    selection: pianino_neon::recognition_selection::Selection,
    options: Options,
) -> Result<(&str, String, pianino_recognition::audio::AudioAssessment), &'static str> {
    let (plan, probe) = text.split_once("PIANINO-SOURCE-PROBE-1\n").ok_or(BAD)?;
    let digest = input_plan_options(plan, engine, selection, options)?;
    let expected_input = hash(plan, "input.sha256")?;
    let prefix = format!("plan.sha256={digest}\ninput.sha256={expected_input}\n");
    let probe = pianino_recognition::audio::AudioAssessment::decode(
        probe.strip_prefix(&prefix).ok_or(BAD)?,
    )
    .map_err(|_| BAD)?;
    let number = |key: &str| -> Result<u64, &'static str> {
        let prefix = format!("{key}=");
        plan.lines()
            .find_map(|line| line.strip_prefix(&prefix))
            .ok_or(BAD)?
            .parse()
            .map_err(|_| BAD)
    };
    let first = number("selection.first-frame")?;
    let end = number("selection.end-frame")?;
    if u64::from(probe.rate) != number("source.rate")?
        || end.checked_sub(first) != Some(probe.frames)
        || plan.contains("selection=decoded-frames\n")
            && u64::from(probe.channels) != number("source.channels")?
    {
        return Err(BAD);
    }
    Ok((plan, digest, probe))
}

#[cfg(test)]
pub fn input_plan(
    text: &str,
    engine: Engine,
    selection: Option<pianino_neon::recognition_selection::Selection>,
) -> Result<String, &'static str> {
    input_plan_inner(text, engine, selection, None)
}

pub fn input_plan_options(
    text: &str,
    engine: Engine,
    selection: pianino_neon::recognition_selection::Selection,
    options: Options,
) -> Result<String, &'static str> {
    if options.engine() != engine.name() {
        return Err(BAD);
    }
    input_plan_inner(text, engine, Some(selection), Some(options))
}

fn input_plan_inner(
    text: &str,
    engine: Engine,
    selection: Option<pianino_neon::recognition_selection::Selection>,
    options: Option<Options>,
) -> Result<String, &'static str> {
    let mut lines = text.lines();
    let compressed = text.starts_with("PIANINO-RECOGNITION-ADD-PLAN-3\n")
        || options.is_some() && text.lines().any(|line| line == "selection=decoded-frames");
    let header = if options.is_some() {
        "PIANINO-RECOGNITION-ADD-PLAN-4"
    } else if compressed {
        "PIANINO-RECOGNITION-ADD-PLAN-3"
    } else if selection.is_some() {
        "PIANINO-RECOGNITION-ADD-PLAN-2"
    } else {
        "PIANINO-RECOGNITION-ADD-PLAN-1"
    };
    if lines.next() != Some(header) || !text.ends_with('\n') {
        return Err(BAD);
    }
    let mut fields = BTreeMap::new();
    for line in lines {
        let (key, value) = line.split_once('=').ok_or(BAD)?;
        if fields.insert(key, value).is_some() {
            return Err(BAD);
        }
    }
    let get = |key: &str| fields.get(key).copied().ok_or(BAD);
    if let Some(options) = options
        && (Options::decode(get("options")?).map_err(|_| BAD)? != options
            || get("options")? != options.encode())
    {
        return Err(BAD);
    }
    let number = |key: &str, bound: u64| -> Result<u64, &'static str> {
        let raw = get(key)?;
        let value: u64 = raw.parse().map_err(|_| BAD)?;
        if value > bound || value.to_string() != raw {
            return Err(BAD);
        }
        Ok(value)
    };
    if get("engine")? != engine.name()
        || get("writes")? != "none"
        || number("input.bytes", 512 * 1024 * 1024)? < 44
        || number(
            "samples",
            match engine {
                Engine::BasicPitch => 22050 * 1800,
                Engine::Dettato => 192000 * 1800,
            },
        )? == 0
    {
        return Err(BAD);
    }
    let input = hash(text, "input.sha256")?;
    if let Some(selection) = selection.or_else(|| {
        compressed.then_some(pianino_neon::recognition_selection::Selection {
            start_us: 0,
            end_us: None,
        })
    }) {
        if fields.len() != (if compressed { 18 } else { 15 }) + usize::from(options.is_some())
            || get("selection")?
                != if compressed {
                    "decoded-frames"
                } else {
                    "wav-frames"
                }
            || number("source.bytes", 512 * 1024 * 1024)? < if compressed { 4 } else { 44 }
        {
            return Err(BAD);
        }
        hash(text, "source.sha256")?;
        let [start, end] = selection.arguments();
        if get("selection.start-us")? != start || get("selection.end-us")? != end {
            return Err(BAD);
        }
        let rate = number("source.rate", 192000)? as u32;
        let frames = number("source.frames", 10800 * 192000)?;
        let selected = selection.frames(rate, frames).map_err(|_| BAD)?;
        if number("selection.first-frame", frames)? != selected.start
            || number("selection.end-frame", frames)? != selected.end
        {
            return Err(BAD);
        }
        if compressed {
            let codec =
                pianino_neon::recognition_source::Codec::parse(get("source.codec")?).ok_or(BAD)?;
            if get("source.decoder")? != codec.decoder() || number("source.channels", 2)? == 0 {
                return Err(BAD);
            }
        }
        if compressed || options.is_some() {
            let mut keys = vec![
                "input.bytes",
                "input.sha256",
                "samples",
                "engine",
                "selection",
                "source.bytes",
                "source.sha256",
                "source.rate",
                "source.frames",
                "selection.start-us",
                "selection.end-us",
                "selection.first-frame",
                "selection.end-frame",
                "writes",
                "plan.sha256",
            ];
            if options.is_some() {
                keys.insert(4, "options");
            }
            if compressed {
                let at = keys
                    .iter()
                    .position(|&key| key == "source.bytes")
                    .ok_or(BAD)?;
                keys.splice(
                    at..at,
                    ["source.codec", "source.decoder", "source.channels"],
                );
            }
            let canonical = format!(
                "{header}\n{}",
                keys.iter()
                    .map(|key| Ok(format!("{key}={}\n", get(key)?)))
                    .collect::<Result<Vec<_>, &'static str>>()?
                    .concat()
            );
            if canonical != text {
                return Err(BAD);
            }
        }
        let expected = hash(text, "plan.sha256")?;
        let receipt = text
            .strip_suffix(&format!("plan.sha256={expected}\n"))
            .ok_or(BAD)?;
        let digest = pianino_midi::project_file::sha256(receipt.as_bytes());
        let observed: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        if observed != expected {
            return Err(BAD);
        }
        Ok(expected)
    } else {
        if fields.len() != 5 {
            return Err(BAD);
        }
        Ok(input)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StudioResult {
    Original,
    Projection {
        digest: String,
        notes: u64,
        merged: u64,
    },
    Drums,
    LegacyProjection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedResult {
    pub digest: String,
    /// Captured outcome identity binds both representations before an action.
    /// Basic Pitch keeps the historical one-result CLI and receipt unchanged.
    pub outcome: Option<String>,
    pub studio: StudioResult,
    /// Exact JOB-4 hash and canonical settings returned by verified readback.
    /// Old jobs retain their original result protocol and interpretation.
    pub settings: Option<(String, Options)>,
}

impl VerifiedResult {
    pub fn parse(text: &str, engine: Engine) -> Result<Self, &'static str> {
        let value = |key: &str| -> Result<&str, &'static str> {
            let prefix = format!("{key}=");
            text.lines()
                .find_map(|line| line.strip_prefix(&prefix))
                .ok_or(BAD)
        };
        let number = |key: &str, limit: u64| -> Result<u64, &'static str> {
            let raw = value(key)?;
            let n: u64 = raw.parse().map_err(|_| BAD)?;
            (n <= limit && n.to_string() == raw).then_some(n).ok_or(BAD)
        };
        let (note_limit, sample_limit) = match engine {
            Engine::BasicPitch => (100_000, 22_050 * 1800),
            Engine::Dettato => (200_000, 192_000 * 1800),
        };
        let notes = number("notes", note_limit)?;
        let samples = number("samples", sample_limit)?;
        let digest = hash(text, "result.sha256")?;
        if notes == 0 || samples == 0 || digest == "0".repeat(64) {
            return Err(BAD);
        }
        let mut canonical =
            format!("status=verified\nnotes={notes}\nsamples={samples}\nresult.sha256={digest}\n");
        let explicit = text.lines().any(|line| line.starts_with("options="));
        let outcome = if engine == Engine::Dettato || explicit {
            let outcome = hash(text, "outcome.sha256")?;
            if outcome == "0".repeat(64) {
                return Err(BAD);
            }
            canonical.push_str(&format!("outcome.sha256={outcome}\n"));
            Some(outcome)
        } else {
            None
        };
        let studio = if engine == Engine::Dettato {
            let mode = value("studio.mode")?;
            let melodic = number("melodic.notes", notes)?;
            let merged = number("studio.merged-unisons", melodic)?;
            let count = number("studio.notes", notes)?;
            let size = number("studio.bytes", 32 * 1024 * 1024)?;
            let selected = hash(text, "studio.sha256")?;
            let nonzero = size > 0 && selected != "0".repeat(64);
            let unavailable = count == 0 && size == 0 && merged == 0 && selected == "0".repeat(64);
            let studio = match mode {
                "original"
                    if melodic > 0
                        && merged == 0
                        && count == notes
                        && nonzero
                        && selected == digest =>
                {
                    StudioResult::Original
                }
                "projection"
                    if melodic > 0
                        && merged < melodic
                        && count == melodic - merged
                        && nonzero
                        && selected != digest =>
                {
                    StudioResult::Projection {
                        digest: selected.clone(),
                        notes: count,
                        merged,
                    }
                }
                "unavailable-drums" if melodic == 0 && unavailable => StudioResult::Drums,
                "unavailable-legacy-projection" if melodic > 0 && unavailable => {
                    StudioResult::LegacyProjection
                }
                _ => return Err(BAD),
            };
            canonical.push_str(&format!("studio.mode={mode}\nmelodic.notes={melodic}\nstudio.merged-unisons={merged}\nstudio.notes={count}\nstudio.bytes={size}\nstudio.sha256={selected}\n"));
            studio
        } else {
            StudioResult::Original
        };
        let settings = if explicit {
            let job = hash(text, "job.sha256")?;
            let options = Options::decode(value("options")?).map_err(|_| BAD)?;
            if job == "0".repeat(64) || options.engine() != engine.name() {
                return Err(BAD);
            }
            canonical.push_str(&format!("job.sha256={job}\noptions={}\n", options.encode()));
            Some((job, options))
        } else {
            None
        };
        canonical.push_str("writes=none\n");
        if canonical != text {
            return Err(BAD);
        }
        Ok(Self {
            digest,
            outcome,
            studio,
            settings,
        })
    }

    pub fn selected(&self) -> Option<(&'static str, &str)> {
        match &self.studio {
            StudioResult::Original => Some(("transcription.mid", &self.digest)),
            StudioResult::Projection { digest, .. } => Some(("studio.mid", digest)),
            StudioResult::Drums | StudioResult::LegacyProjection => None,
        }
    }

    pub fn audition_selected(&self) -> (&'static str, &str) {
        match &self.studio {
            StudioResult::Projection { digest, .. } => ("studio.mid", digest),
            _ => ("transcription.mid", &self.digest),
        }
    }

    pub fn studio_notice(&self) -> Option<String> {
        Some(match &self.studio {
            StudioResult::Projection { notes, merged, .. } => format!("Для Студии: проекция для фортепиано · {notes} нот · объединено унисонов: {merged}. Полный MIDI сохранён отдельно."),
            StudioResult::Drums => "В результате только ударные. Полный MIDI доступен для экспорта; партии для клавиш нет.".into(),
            StudioResult::LegacyProjection => "Прежний многопортовый результат не содержит проекцию для Студии. Полный MIDI доступен для экспорта.".into(),
            StudioResult::Original => return None,
        })
    }
}

/// The queue publishes a fixed, path-free receipt for the selected immutable
/// result. The caller constructs the path under its captured queue root.
pub struct StagedResult {
    pub digest: [u8; 32],
    pub filename: &'static str,
    directory: String,
    copy: u32,
}

impl StagedResult {
    pub fn parse(text: &str, job: &Job, verified: &VerifiedResult) -> Result<Self, &'static str> {
        let expected = &verified.digest;
        let (filename, selected) = verified.selected().ok_or(BAD)?;
        let attempt = job.attempt.filter(|n| (1..=64).contains(n)).ok_or(BAD)?;
        if job.phase != Phase::Ready
            || !hex(&job.id, 32)
            || !hex(expected, 64)
            || !hex(selected, 64)
            || verified.outcome.is_none() && filename != "transcription.mid"
        {
            return Err(BAD);
        }
        let receipt = hash(text, "receipt.sha256")?;
        if verified
            .outcome
            .as_ref()
            .is_some_and(|outcome| *outcome != receipt)
        {
            return Err(BAD);
        }
        let copy = text
            .lines()
            .find_map(|line| line.strip_prefix("project-copy="))
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|number| (1..=4096).contains(number))
            .ok_or(BAD)?;
        let mut canonical = format!(
            "status=studio-result-ready\njob={}\nattempt={attempt}\nresult.sha256={expected}\nreceipt.sha256={receipt}\ninput-audio=excluded\nproject-copy={copy}\n",
            job.id
        );
        if verified.outcome.is_some() {
            canonical.push_str(&format!(
                "studio.file={filename}\nstudio.sha256={selected}\n"
            ));
        }
        canonical.push_str("activation=none\n");
        if text != canonical {
            return Err(BAD);
        }
        let mut digest = [0; 32];
        for (n, byte) in digest.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&selected[n * 2..n * 2 + 2], 16).map_err(|_| BAD)?;
        }
        Ok(Self {
            digest,
            filename,
            directory: format!("{}-{attempt}-{expected}", job.id),
            copy,
        })
    }

    pub fn working_directory(&self, queue: &std::path::Path) -> std::path::PathBuf {
        queue
            .join("studio-projects")
            .join(&self.directory)
            .join(format!("open-{:08}", self.copy))
    }
}

pub struct AuditionResult {
    pub digest: [u8; 32],
    pub filename: &'static str,
    directory: String,
}

impl AuditionResult {
    pub fn parse(text: &str, job: &Job, verified: &VerifiedResult) -> Result<Self, &'static str> {
        let attempt = job.attempt.filter(|n| (1..=64).contains(n)).ok_or(BAD)?;
        let (filename, selected) = verified.audition_selected();
        let receipt = hash(text, "receipt.sha256")?;
        if job.phase != Phase::Ready
            || !hex(&job.id, 32)
            || !hex(&verified.digest, 64)
            || !hex(selected, 64)
            || verified
                .outcome
                .as_ref()
                .is_some_and(|expected| expected != &receipt)
        {
            return Err(BAD);
        }
        let canonical = format!(
            "status=audition-result-ready\njob={}\nattempt={attempt}\nresult.sha256={}\nreceipt.sha256={receipt}\naudition.file={filename}\naudition.sha256={selected}\ninput-audio=excluded\nactivation=none\n",
            job.id, verified.digest
        );
        if canonical != text {
            return Err(BAD);
        }
        let mut digest = [0; 32];
        for (index, byte) in digest.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&selected[index * 2..index * 2 + 2], 16).map_err(|_| BAD)?;
        }
        Ok(Self {
            digest,
            filename,
            directory: format!("{}-{attempt}-{}", job.id, verified.digest),
        })
    }

    pub fn directory(&self, queue: &std::path::Path) -> std::path::PathBuf {
        queue.join("recognition-auditions").join(&self.directory)
    }
}

pub fn parse(s: &str) -> Result<(Engine, Vec<Job>), &'static str> {
    let mut lines = s.lines().peekable();
    if lines.next() != Some("PIANINO-NATIVE-RECOGNITION-QUEUE-1")
        || lines.next() != Some("startup=manual")
        || lines.next() != Some("live-worker=not-observed")
        || lines.next() != Some("input-integrity=check-on-run-or-check-result")
    {
        return Err(BAD);
    }
    let engine = if lines.peek() == Some(&"engine=dettato-native;experimental=true") {
        lines.next();
        Engine::Dettato
    } else {
        Engine::BasicPitch
    };
    let mut rows: BTreeMap<String, (Job, bool)> = BTreeMap::new();
    loop {
        let line = lines.next().ok_or(BAD)?;
        if line == "writes=none" {
            if lines.next().is_some() || rows.values().any(|(_, current)| !current) {
                return Err(BAD);
            }
            return Ok((engine, rows.into_values().map(|(job, _)| job).collect()));
        }
        let fields: Vec<_> = line.split(';').collect();
        let id = fields
            .first()
            .and_then(|x| x.strip_prefix("job="))
            .filter(|v| hex(v, 32))
            .ok_or(BAD)?;
        let (attempt, phase, current) = match fields.as_slice() {
            [_, "status=preparation-incomplete"] => (None, Phase::Incomplete, true),
            [_, "attempt=0", "status=preparation-incomplete"] => (Some(0), Phase::Incomplete, true),
            [_, attempt, status, current] => {
                let raw = attempt.strip_prefix("attempt=").ok_or(BAD)?;
                let n: u32 = raw.parse().map_err(|_| BAD)?;
                if !(1..=64).contains(&n) || n.to_string() != raw {
                    return Err(BAD);
                }
                let phase = Phase::parse(status.strip_prefix("status=").ok_or(BAD)?).ok_or(BAD)?;
                let current = match *current {
                    "current=true" => true,
                    "current=false" => false,
                    _ => return Err(BAD),
                };
                (Some(n), phase, current)
            }
            _ => return Err(BAD),
        };
        let job = Job {
            id: id.to_owned(),
            attempt,
            phase,
        };
        if let Some((old, was_current)) = rows.get(id) {
            if *was_current
                || !old.allows(Action::Retry, false)
                || old.attempt.and_then(|n| n.checked_add(1)) != attempt
            {
                return Err(BAD);
            }
        } else if attempt.is_some_and(|n| n > 1) || rows.len() >= 128 {
            return Err(BAD);
        }
        rows.insert(id.to_owned(), (job, current));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn manual_engine_guidance_keeps_unadmitted_routes_explicit() {
        assert!(
            Engine::BasicPitch
                .manual_guidance()
                .contains("один инструмент")
        );
        assert!(Engine::Dettato.manual_guidance().contains("приблизительны"));
        for hint in [
            "вручную",
            "ещё не допущены",
            "не является прямым аудиофайлом",
            "При распознавании аудио оба движка создают MIDI без педали сустейна (CC64)",
            "не точное время отпускания клавиши",
            "Сила нажатия (velocity) условная",
            "Basic Pitch использует активацию нот модели",
            "Dettato для мелодических нот — уверенность распознавания",
            "Модели…",
            "Моя музыка",
        ] {
            assert!(MANUAL_ENGINE_HELP.contains(hint));
        }
    }

    #[test]
    fn ready_midi_is_not_an_audio_source() {
        for name in ["original.mid", "track.MIDI", "name.with.dots.MiD"] {
            assert!(local_ready_midi(std::path::Path::new(name)));
        }
        for name in [
            "original.wav",
            "original.mp3",
            "original.mid.wav",
            "mid",
            "original.mid.bak",
        ] {
            assert!(!local_ready_midi(std::path::Path::new(name)));
        }
    }

    use super::*;

    #[test]
    fn staged_result_is_bound_to_selected_job_attempt_and_hash() {
        let job = Job {
            id: "1".repeat(32),
            attempt: Some(2),
            phase: Phase::Ready,
        };
        let hash = "ab".repeat(32);
        let verified = VerifiedResult {
            digest: hash.clone(),
            outcome: None,
            studio: StudioResult::Original,
            settings: None,
        };
        let text = format!(
            "status=studio-result-ready\njob={}\nattempt=2\nresult.sha256={hash}\nreceipt.sha256={}\ninput-audio=excluded\nproject-copy=3\nactivation=none\n",
            job.id,
            "c".repeat(64)
        );
        let staged = StagedResult::parse(&text, &job, &verified).unwrap();
        assert_eq!(staged.digest, [0xab; 32]);
        assert_eq!(
            staged.working_directory(std::path::Path::new("queue")),
            std::path::Path::new("queue")
                .join("studio-projects")
                .join(format!("{}-2-{hash}", job.id))
                .join("open-00000003")
        );
        for altered in [
            text.replace(&job.id, &"2".repeat(32)),
            text.replace("attempt=2", "attempt=1"),
            text.replace(&hash, &"0".repeat(64)),
            text.replace("activation=none", "activation=play"),
            text.replace("project-copy=3", "project-copy=0"),
            text.replace("project-copy=3", "project-copy=4097"),
            text.replace("project-copy=3", "project-copy=03"),
            text.replace("project-copy=3", "project-copy=../3"),
            format!("{text}result.sha256={hash}\n"),
            text.trim_end().to_owned(),
        ] {
            assert!(StagedResult::parse(&altered, &job, &verified).is_err());
        }
        let mut changed = job.clone();
        changed.phase = Phase::Queued;
        assert!(StagedResult::parse(&text, &changed, &verified).is_err());
    }

    const HEAD: &str = "PIANINO-NATIVE-RECOGNITION-QUEUE-1\nstartup=manual\nlive-worker=not-observed\ninput-integrity=check-on-run-or-check-result\n";
    const ID: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn range_plan_requires_the_captured_selection_and_exact_receipt() {
        use pianino_neon::recognition_selection::Selection;
        let request = Selection {
            start_us: 500_000,
            end_us: Some(1_250_000),
        };
        let original = "a".repeat(64);
        let prepared = "b".repeat(64);
        let body = format!(
            "PIANINO-RECOGNITION-ADD-PLAN-2\ninput.bytes=144044\ninput.sha256={prepared}\nsamples=36000\nengine=dettato-native\nselection=wav-frames\nsource.bytes=384044\nsource.sha256={original}\nsource.rate=48000\nsource.frames=96000\nselection.start-us=500000\nselection.end-us=1250000\nselection.first-frame=24000\nselection.end-frame=60000\nwrites=none\n"
        );
        let hash: String = pianino_midi::project_file::sha256(body.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let text = format!("{body}plan.sha256={hash}\n");
        assert_eq!(
            input_plan(&text, Engine::Dettato, Some(request)).unwrap(),
            hash
        );
        assert!(input_plan(&text, Engine::BasicPitch, Some(request)).is_err());
        assert!(input_plan(&text, Engine::Dettato, None).is_err());
        assert!(
            input_plan(
                &text,
                Engine::Dettato,
                Some(Selection {
                    start_us: 500001,
                    ..request
                })
            )
            .is_err()
        );
        for altered in [
            text.replace("first-frame=24000", "first-frame=23999"),
            text.replace("source.frames=96000", "source.frames=096000"),
            text.replace("writes=none", "writes=published"),
            format!("{text}samples=36000\n"),
            text.replace(&original, &"c".repeat(64)),
            text.trim_end().to_owned(),
        ] {
            assert!(input_plan(&altered, Engine::Dettato, Some(request)).is_err());
        }
        let whole = format!(
            "PIANINO-RECOGNITION-ADD-PLAN-1\ninput.bytes=100\ninput.sha256={prepared}\nsamples=28\nengine=basic-pitch\nwrites=none\n"
        );
        assert_eq!(
            input_plan(&whole, Engine::BasicPitch, None).unwrap(),
            prepared
        );
        assert!(input_plan(&whole, Engine::BasicPitch, Some(request)).is_err());
    }

    #[test]
    fn current_attempt_and_unverified_state() {
        let s = format!(
            "{HEAD}job={ID};attempt=1;status=cancelled;current=false\njob={ID};attempt=2;status=queued;current=true\nwrites=none\n"
        );
        let (engine, rows) = parse(&s).unwrap();
        assert_eq!(engine, Engine::BasicPitch);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].attempt, Some(2));
        assert!(rows[0].allows(Action::Run, false));
        assert!(!rows[0].allows(Action::Run, true));
        assert!(rows[0].allows(Action::Cancel, true));
        assert!(!rows[0].allows(Action::Verify, false));
        assert!(parse(&s.replace("current=false", "current=true")).is_err());
        assert!(parse(&s.replace("attempt=2", "attempt=3")).is_err());
        assert!(parse(&s.replace("current=true", "current=false")).is_err());
        assert!(parse(&s.replace("writes=none", "writes=some")).is_err());
        assert!(parse(&s.replace("status=queued", "status=unknown")).is_err());
    }

    #[test]
    fn incomplete_and_worker_permissions() {
        let s = format!("{HEAD}job={ID};status=preparation-incomplete\nwrites=none\n");
        let mut job = parse(&s).unwrap().1.remove(0);
        assert!(!job.allows(Action::Retry, false));
        job.attempt = Some(0);
        assert!(job.allows(Action::Retry, false));
        assert!(!job.allows(Action::Cancel, false));
        job.attempt = Some(64);
        assert!(!job.allows(Action::Retry, false));
        job.phase = Phase::Running;
        assert!(job.allows(Action::Recover, false));
        assert!(!job.allows(Action::Recover, true));
        assert!(job.allows(Action::Cancel, true));
        job.phase = Phase::Ready;
        assert!(job.allows(Action::Verify, false));
        assert!(job.allows(Action::Verify, true));
        assert!(!job.allows(Action::Retry, false));
    }

    #[test]
    fn explicit_plan_requires_exact_captured_engine_options_and_range() {
        use pianino_neon::recognition_selection::Selection;
        let request = Selection {
            start_us: 0,
            end_us: None,
        };
        let options = Options::default();
        let body = format!(
            "PIANINO-RECOGNITION-ADD-PLAN-4\ninput.bytes=176444\ninput.sha256={}\nsamples=44100\nengine=dettato-native\noptions={}\nselection=wav-frames\nsource.bytes=176444\nsource.sha256={}\nsource.rate=44100\nsource.frames=44100\nselection.start-us=0\nselection.end-us=end\nselection.first-frame=0\nselection.end-frame=44100\nwrites=none\n",
            "a".repeat(64),
            options.encode(),
            "a".repeat(64)
        );
        let seal = |body: &str| {
            let digest: String = pianino_midi::project_file::sha256(body.as_bytes())
                .iter()
                .map(|v| format!("{v:02x}"))
                .collect();
            format!("{body}plan.sha256={digest}\n")
        };
        let text = seal(&body);
        assert!(input_plan_options(&text, Engine::Dettato, request, options).is_ok());
        assert!(input_plan(&text, Engine::Dettato, Some(request)).is_err());
        for changed in [
            body.replace("PLAN-4", "PLAN-3"),
            body.replace("PNRO1:", "PNRO2:"),
            body.replace(":1:2\n", ":0:2\n"),
            body.replace("source.frames=44100", "source.frames=44101"),
            body.replace("selection.start-us=0", "selection.start-us=1"),
            body.clone() + "extra=unsupported\n",
        ] {
            assert!(
                input_plan_options(&seal(&changed), Engine::Dettato, request, options).is_err()
            );
        }
    }

    #[test]
    fn inspected_plan_refuses_mismatched_audio_geometry_and_fabricated_classification() {
        use pianino_neon::recognition_selection::Selection;
        let request = Selection {
            start_us: 0,
            end_us: None,
        };
        let options = Options::default();
        let input = "a".repeat(64);
        let body = format!(
            "PIANINO-RECOGNITION-ADD-PLAN-4\ninput.bytes=9644\ninput.sha256={input}\nsamples=4800\nengine=dettato-native\noptions={}\nselection=wav-frames\nsource.bytes=9644\nsource.sha256={input}\nsource.rate=48000\nsource.frames=4800\nselection.start-us=0\nselection.end-us=end\nselection.first-frame=0\nselection.end-frame=4800\nwrites=none\n",
            options.encode()
        );
        let digest: String = pianino_midi::project_file::sha256(body.as_bytes())
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect();
        let plan = format!("{body}plan.sha256={digest}\n");
        let probe = format!(
            "PIANINO-SOURCE-PROBE-1\nplan.sha256={digest}\ninput.sha256={input}\nrate=48000\nchannels=1\nframes=4800\nsignal.frames=100\nmono.frames=100\nwindows=1\nwindow=0,4800,100,100\nclassification=not-run\nactivation=none\n"
        );
        let text = format!("{plan}{probe}");
        let (original, approved, assessment) =
            inspected_plan(&text, Engine::Dettato, request, options).unwrap();
        assert_eq!(original, plan);
        assert_eq!(approved, digest);
        assert_eq!(assessment.signal, 100);
        for bad in [
            probe.replace("rate=48000", "rate=96000"),
            probe.replace("classification=not-run", "classification=piano"),
            probe.replace("window=0,4800,100,100", "window=0,4800,101,100"),
            probe.replace(&digest, &"b".repeat(64)),
            probe.replace(&input, &"c".repeat(64)),
            probe.clone() + "extra=1\n",
        ] {
            assert!(
                inspected_plan(&format!("{plan}{bad}"), Engine::Dettato, request, options).is_err()
            );
        }
        assert!(inspected_plan(&plan, Engine::Dettato, request, options).is_err());
    }

    #[test]
    fn versioned_result_and_audition_bind_the_complete_outcome_and_explicit_options() {
        let options = Options::for_engine("basic-pitch").unwrap();
        let digest = "ab".repeat(32);
        let outcome = "cd".repeat(32);
        let job_hash = "ef".repeat(32);
        let text = format!(
            "status=verified\nnotes=1\nsamples=22050\nresult.sha256={digest}\noutcome.sha256={outcome}\njob.sha256={job_hash}\noptions={}\nwrites=none\n",
            options.encode()
        );
        let verified = VerifiedResult::parse(&text, Engine::BasicPitch).unwrap();
        assert_eq!(verified.settings, Some((job_hash.clone(), options)));
        assert_eq!(verified.outcome.as_deref(), Some(outcome.as_str()));
        for bad in [
            text.replace(&job_hash, &"0".repeat(64)),
            text.replace(&options.encode(), &Options::default().encode()),
            text.replace(&format!("outcome.sha256={outcome}\n"), ""),
            text.clone() + "writes=none\n",
        ] {
            assert!(VerifiedResult::parse(&bad, Engine::BasicPitch).is_err());
        }
        let job = Job {
            id: ID.into(),
            attempt: Some(2),
            phase: Phase::Ready,
        };
        let response = format!(
            "status=audition-result-ready\njob={ID}\nattempt=2\nresult.sha256={digest}\nreceipt.sha256={outcome}\naudition.file=transcription.mid\naudition.sha256={digest}\ninput-audio=excluded\nactivation=none\n"
        );
        let audition = AuditionResult::parse(&response, &job, &verified).unwrap();
        assert_eq!(audition.digest, [0xab; 32]);
        assert_eq!(
            audition.directory(std::path::Path::new("queue")),
            std::path::Path::new("queue")
                .join("recognition-auditions")
                .join(format!("{ID}-2-{digest}"))
        );
        for bad in [
            response.replace("attempt=2", "attempt=1"),
            response.replace(&outcome, &"1".repeat(64)),
            response.replace("transcription.mid", "../transcription.mid"),
            response.replace("activation=none", "activation=play"),
            response.clone() + "project-copy=1\n",
        ] {
            assert!(AuditionResult::parse(&bad, &job, &verified).is_err());
        }
        let staged = format!(
            "status=studio-result-ready\njob={ID}\nattempt=2\nresult.sha256={digest}\nreceipt.sha256={outcome}\ninput-audio=excluded\nproject-copy=1\nstudio.file=transcription.mid\nstudio.sha256={digest}\nactivation=none\n"
        );
        assert!(StagedResult::parse(&staged, &job, &verified).is_ok());
    }

    #[test]
    fn monitor_fit_keeps_every_control_inside_the_available_client() {
        for dpi in [96, 120, 144, 192, 240, 288] {
            for (width, height) in [(764, 570), (1024, 650), (1920, 1040), (2560, 1440)] {
                let actual = fit_dpi(dpi, width, height);
                assert!(actual <= dpi);
                assert!(CLIENT_WIDTH * actual as i32 / 96 <= width);
                assert!(CLIENT_HEIGHT * actual as i32 / 96 <= height);
                if actual < dpi {
                    let next = actual as i32 + 1;
                    assert!(
                        CLIENT_WIDTH * next / 96 > width - 1
                            || CLIENT_HEIGHT * next / 96 > height - 1
                    );
                }
            }
        }
        assert_eq!(fit_dpi(144, 800, 600), 100);
        assert_eq!(fit_dpi(120, 1200, 800), 120);
    }

    #[test]
    fn progress_only_accepts_actual_ordered_bounded_windows() {
        let mut p = Progress::default();
        assert!(p.label(true).contains("неизвестно"));
        p.observe("job=ignored");
        p.observe("stage=inference;done=1;total=3");
        assert_eq!((p.done, p.total), (1, 3));
        assert!(p.label(true).contains("33%"));
        p.observe("stage=inference;done=2;total=3");
        p.observe("stage=inference;done=3;total=3");
        assert!(p.label(true).contains("обработка результата"));
        assert!(!p.label(false).contains("обработка результата"));
        for line in [
            "stage=inference;done=01;total=3",
            "stage=inference;done=2;total=3",
            "stage=inference;done=1;total=1101",
            "stage=inference;done=1;total=0",
            "stage=inference;done=1;total=3;private=bad",
        ] {
            let mut bad = Progress::default();
            bad.observe(line);
            assert!(bad.invalid, "{line}");
            bad.observe("stage=inference;done=1;total=3");
            assert_eq!(bad.done, 0);
        }
        let mut changed = Progress::default();
        changed.observe("stage=inference;done=1;total=3");
        changed.observe("stage=inference;done=2;total=4");
        assert!(changed.invalid);
    }

    #[test]
    fn checkpoint_receipt_and_progress_fail_closed() {
        let absent = Cache::parse(
            "status=checkpoint-absent\nwrites=none\nactivation=none\n",
            Engine::BasicPitch,
        )
        .unwrap();
        assert!(absent.allows(Action::RunCheckpoint));
        assert!(!absent.allows(Action::Resume));
        let text = "status=checkpoint-verified\nwindows.completed=2\nwindows.total=7\ncache.bytes=200000\nwrites=none\nactivation=none\n";
        let cache = Cache::parse(text, Engine::BasicPitch).unwrap();
        assert!(cache.allows(Action::Resume));
        assert!(!cache.allows(Action::RunCheckpoint));
        for bad in [
            text.replace("completed=2", "completed=8"),
            text.replace("total=7", "total=07"),
            text.replace("bytes=200000", "bytes=0"),
            format!("{text}unexpected\n"),
        ] {
            assert!(Cache::parse(&bad, Engine::BasicPitch).is_err());
        }
        let mut p = Progress::for_worker(Engine::BasicPitch, Action::Resume);
        p.observe("stage=checkpoint;done=1;total=3;source=restored");
        p.observe("stage=checkpoint;done=2;total=3;source=computed");
        assert_eq!((p.done, p.restored), (2, 1));
        assert!(p.label(true).contains("из кэша: 1"));
        p.observe("stage=checkpoint;done=3;total=3;source=restored");
        assert!(p.invalid);
        let mut mixed = Progress::default();
        mixed.observe("stage=inference;done=1;total=2");
        mixed.observe("stage=checkpoint;done=2;total=2;source=computed");
        assert!(mixed.invalid);
        p.observe("checkpoint-error=refused;next=explicit-fresh-run");
        assert!(p.label(false).contains("с нуля"));
        let mut job = Job {
            id: ID.into(),
            attempt: Some(1),
            phase: Phase::Queued,
        };
        assert!(job.allows(Action::RunCheckpoint, false));
        assert!(!job.allows(Action::Resume, false));
        job.attempt = Some(2);
        assert!(job.allows(Action::Resume, false));
        assert!(!job.allows(Action::Resume, true));
        assert!(!job.allows(Action::Checkpoints, true));
    }

    #[test]
    fn dettato_protocol_is_explicit_and_does_not_accept_basic_pitch_progress() {
        let text = format!(
            "{HEAD}engine=dettato-native;experimental=true\njob={ID};attempt=1;status=cancelled;current=false\njob={ID};attempt=2;status=queued;current=true\nwrites=none\n"
        );
        let (engine, rows) = parse(&text).unwrap();
        assert_eq!(engine, Engine::Dettato);
        assert!(rows[0].allows(Action::Resume, false));
        assert_eq!(
            Action::Resume.command(engine),
            "--recognition-dettato-resume"
        );
        assert_eq!(Action::Run.command(engine), "--recognition-dettato-run");
        assert_eq!(
            Action::RunCheckpoint.command(engine),
            "--recognition-dettato-run-checkpoint"
        );
        assert_eq!(
            Action::Checkpoints.command(engine),
            "--recognition-dettato-checkpoints"
        );
        assert_eq!(Action::Recover.command(engine), "--recognition-recover");
        assert!(parse(&text.replace("experimental=true", "experimental=false")).is_err());
        assert_eq!(
            parse(&format!(
                "{HEAD}engine=dettato-native;experimental=true\nwrites=none\n"
            ))
            .unwrap()
            .0,
            engine
        );
        let receipt = "status=checkpoint-verified\nsegments.completed=2\nsegments.total=3\ncache.bytes=1000\nwrites=none\nactivation=none\n";
        let cache = Cache::parse(receipt, engine).unwrap();
        assert!(cache.allows(Action::Resume));
        assert!(Cache::parse(receipt, Engine::BasicPitch).is_err());
        assert!(
            Cache::parse(
                &receipt.replace("segments.total=3", "segments.total=114"),
                engine
            )
            .is_err()
        );
        let mut p = Progress::for_worker(engine, Action::Resume);
        p.observe("stage=segment;done=1;total=3;source=restored");
        p.observe("stage=segment;done=2;total=3;source=computed");
        assert_eq!((p.done, p.restored), (2, 1));
        assert!(p.label(true).contains("Сегменты: 2/3"));
        p.observe("stage=segment;done=3;total=3;source=restored");
        assert!(p.invalid);
        let mut fresh = Progress::for_worker(engine, Action::RunCheckpoint);
        fresh.observe("stage=segment;done=1;total=3;source=restored");
        assert!(fresh.invalid);
        let mut mixed = Progress::for_worker(engine, Action::Run);
        mixed.observe("stage=inference;done=1;total=1");
        assert!(mixed.invalid);
        let mut basic = Progress::default();
        basic.observe("stage=segment;done=1;total=1;source=computed");
        assert!(basic.invalid);
        let mut unavailable = Progress::for_worker(engine, Action::Resume);
        unavailable.observe("model-error=unavailable");
        assert!(unavailable.model_error);
        assert!(unavailable.label(false).contains("Модели Dettato"));
        assert!(!unavailable.refused);
    }

    #[test]
    fn history_must_be_retryable_before_a_later_attempt() {
        for status in [
            "queued",
            "running-or-interrupted",
            "cancel-requested",
            "ready",
        ] {
            let s = format!(
                "{HEAD}job={ID};attempt=1;status={status};current=false\njob={ID};attempt=2;status=queued;current=true\nwrites=none\n"
            );
            assert!(parse(&s).is_err(), "{status}");
        }
    }

    #[test]
    fn basic_pitch_progress_cannot_claim_a_different_start_mode() {
        let restored = "stage=checkpoint;done=1;total=3;source=restored";
        let computed = "stage=checkpoint;done=1;total=3;source=computed";
        let plain = "stage=inference;done=1;total=3";
        for (mode, line) in [
            (Action::Run, computed),
            (Action::Run, restored),
            (Action::RunCheckpoint, restored),
            (Action::RunCheckpoint, plain),
            (Action::Resume, plain),
        ] {
            let mut p = Progress::for_worker(Engine::BasicPitch, mode);
            p.observe(line);
            assert!(p.invalid);
            assert_eq!((p.done, p.restored), (0, 0));
        }
        let mut fresh = Progress::for_worker(Engine::BasicPitch, Action::RunCheckpoint);
        fresh.observe(computed);
        assert_eq!((fresh.done, fresh.restored), (1, 0));
        assert!(!fresh.invalid);
    }

    #[test]
    fn hashes_are_exact_and_unambiguous() {
        let digest = "a".repeat(64);
        let s = format!("status=verified\nresult.sha256={digest}\nwrites=none\n");
        assert_eq!(hash(&s, "result.sha256").unwrap(), digest);
        assert!(hash(&format!("{s}{s}"), "result.sha256").is_err());
        assert!(hash(&s.to_uppercase(), "result.sha256").is_err());
    }

    fn projection_verified() -> String {
        format!(
            "status=verified\nnotes=21\nsamples=44100\nresult.sha256={}\noutcome.sha256={}\nstudio.mode=projection\nmelodic.notes=19\nstudio.merged-unisons=2\nstudio.notes=17\nstudio.bytes=256\nstudio.sha256={}\nwrites=none\n",
            "a".repeat(64),
            "c".repeat(64),
            "b".repeat(64)
        )
    }

    #[test]
    fn dual_result_handoff_selects_projection_and_binds_the_captured_outcome() {
        let text = projection_verified();
        let verified = VerifiedResult::parse(&text, Engine::Dettato).unwrap();
        assert_eq!(
            verified.selected(),
            Some(("studio.mid", "b".repeat(64).as_str()))
        );
        assert!(verified.studio_notice().unwrap().contains("17 нот"));
        let job = Job {
            id: ID.into(),
            attempt: Some(2),
            phase: Phase::Ready,
        };
        let staged = format!(
            "status=studio-result-ready\njob={ID}\nattempt=2\nresult.sha256={}\nreceipt.sha256={}\ninput-audio=excluded\nproject-copy=1\nstudio.file=studio.mid\nstudio.sha256={}\nactivation=none\n",
            "a".repeat(64),
            "c".repeat(64),
            "b".repeat(64)
        );
        let parsed = StagedResult::parse(&staged, &job, &verified).unwrap();
        assert_eq!(parsed.filename, "studio.mid");
        assert_eq!(parsed.digest, [0xbb; 32]);
        for altered in [
            staged.replace("studio.file=studio.mid", "studio.file=transcription.mid"),
            staged.replace("studio.file=studio.mid", "studio.file=../studio.mid"),
            staged.replace(&"b".repeat(64), &"a".repeat(64)),
            staged.replace(&"c".repeat(64), &"d".repeat(64)),
            staged.replace("attempt=2", "attempt=1"),
        ] {
            assert!(StagedResult::parse(&altered, &job, &verified).is_err());
        }
        for altered in [
            text.replace("studio.notes=17", "studio.notes=18"),
            text.replace("studio.notes=17", "studio.notes=200001"),
            text.replace("studio.merged-unisons=2", "studio.merged-unisons=19"),
            text.replace("studio.bytes=256", "studio.bytes=33554433"),
            text.replace("studio.mode=projection", "studio.mode=original"),
            text.replace(&"b".repeat(64), &"a".repeat(64)),
            text.replace("samples=44100", "samples=044100"),
            format!("{text}outcome.sha256={}\n", "d".repeat(64)),
        ] {
            assert!(VerifiedResult::parse(&altered, Engine::Dettato).is_err());
        }
        assert!(VerifiedResult::parse(&text, Engine::BasicPitch).is_err());
    }

    #[test]
    fn unplayable_results_keep_the_original_identity_without_a_studio_target() {
        for (mode, melodic, reason) in [
            ("unavailable-drums", 0, "только ударные"),
            ("unavailable-legacy-projection", 19, "не содержит проекцию"),
        ] {
            let text = projection_verified()
                .replace("studio.mode=projection", &format!("studio.mode={mode}"))
                .replace("melodic.notes=19", &format!("melodic.notes={melodic}"))
                .replace("studio.merged-unisons=2", "studio.merged-unisons=0")
                .replace("studio.notes=17", "studio.notes=0")
                .replace("studio.bytes=256", "studio.bytes=0")
                .replace(&"b".repeat(64), &"0".repeat(64));
            let verified = VerifiedResult::parse(&text, Engine::Dettato).unwrap();
            assert_eq!(verified.digest, "a".repeat(64));
            assert!(verified.selected().is_none());
            assert!(verified.studio_notice().unwrap().contains(reason));
            let job = Job {
                id: ID.into(),
                attempt: Some(2),
                phase: Phase::Ready,
            };
            assert!(StagedResult::parse("", &job, &verified).is_err());
        }
    }

    #[test]
    fn legacy_basic_pitch_verification_keeps_its_original_protocol() {
        let text = format!(
            "status=verified\nnotes=53\nsamples=220500\nresult.sha256={}\nwrites=none\n",
            "a".repeat(64)
        );
        let parsed = VerifiedResult::parse(&text, Engine::BasicPitch).unwrap();
        assert_eq!(parsed.outcome, None);
        assert_eq!(
            parsed.selected(),
            Some(("transcription.mid", "a".repeat(64).as_str()))
        );
        assert!(parsed.studio_notice().is_none());
        assert!(VerifiedResult::parse(&text, Engine::Dettato).is_err());
        for changed in [
            text.replace("notes=53", "notes=0"),
            text.replace("samples=220500", "samples=39690001"),
            text.replace('\n', "\r\n"),
        ] {
            assert!(VerifiedResult::parse(&changed, Engine::BasicPitch).is_err());
        }
    }
    #[test]
    fn compressed_plan_binds_native_layout_canonical_order_and_selected_range() {
        use pianino_neon::recognition_selection::Selection;
        let request = Selection {
            start_us: 10001,
            end_us: Some(750001),
        };
        let receipt = format!(
            "PIANINO-RECOGNITION-ADD-PLAN-3\ninput.bytes=130580\ninput.sha256={}\nsamples=16317\nengine=dettato-native\nselection=decoded-frames\nsource.codec=ogg-vorbis\nsource.decoder=lewton-native-float-v1\nsource.channels=2\nsource.bytes=6073\nsource.sha256={}\nsource.rate=22050\nsource.frames=24255\nselection.start-us=10001\nselection.end-us=750001\nselection.first-frame=221\nselection.end-frame=16538\nwrites=none\n",
            "a".repeat(64),
            "b".repeat(64)
        );
        let seal = |receipt: &str| {
            let digest: String = pianino_midi::project_file::sha256(receipt.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            format!("{receipt}plan.sha256={digest}\n")
        };
        let plan = seal(&receipt);
        assert!(input_plan(&plan, Engine::Dettato, Some(request)).is_ok());
        assert!(input_plan(&plan, Engine::Dettato, None).is_err());
        for changed in [
            receipt.replace("source.channels=2", "source.channels=0"),
            receipt.replace("source.codec=ogg-vorbis", "source.codec=opus"),
            receipt.replace(
                "source.decoder=lewton-native-float-v1",
                "source.decoder=other",
            ),
            receipt.replace(
                "source.rate=22050\nsource.frames=24255",
                "source.frames=24255\nsource.rate=22050",
            ),
        ] {
            assert!(input_plan(&seal(&changed), Engine::Dettato, Some(request)).is_err());
        }
    }
}
