//! D02 prepares an immutable, reviewable copy. Publication never changes the
//! active document, its path, its saved revision, or the original archive.
mod replace;
mod source;
mod stream;
use crate::notes::Book;
use pianino_assist::majestic::Review;
use pianino_midi::{Project, ProjectSnapshot, Song, project_file};
use pianino_preview::{BankSelection, Tone, bank::Bank, compare, wav};
pub(crate) use source::SourceKind;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
pub(crate) use stream::Stream;

pub(crate) const STALE: &str =
    "Источник, редакция или параметры изменились. Просмотрите результат заново.";
pub(crate) const EXISTS: &str =
    "Этот файл уже существует. Просмотрите его и явно подтвердите замену либо выберите новое имя.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Project,
    OriginalMidi,
    EditedMidi,
    GameMidi,
    Text,
    Wav,
    /// E07-only context. Not an additional general D02 format.
    Source(SourceKind),
    /// A reviewed MIDI encoding of the selected archived channel stream.
    Stream(Stream),
}
impl Format {
    pub(crate) const ALL: [Self; 6] = [
        Self::Project,
        Self::OriginalMidi,
        Self::EditedMidi,
        Self::GameMidi,
        Self::Text,
        Self::Wav,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Project => "Проект .pianino",
            Self::OriginalMidi => "Копия исходного MIDI",
            Self::EditedMidi => "MIDI с правками",
            Self::GameMidi => "Игровой MIDI",
            Self::Text => "Текст нот",
            Self::Wav => "WAV",
            Self::Source(kind) => kind.label(),
            Self::Stream(Stream::MidiEvents) => "MIDI потока документа",
            Self::Stream(Stream::SourceData) => "MIDI исходника рабочей области",
        }
    }
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::OriginalMidi => "original-midi",
            Self::EditedMidi => "edited-midi",
            Self::GameMidi => "game-midi",
            Self::Text => "text",
            Self::Wav => "wav",
            Self::Source(kind) => kind.id(),
            Self::Stream(Stream::MidiEvents) => "stream-midi-events",
            Self::Stream(Stream::SourceData) => "stream-source-data",
        }
    }
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Project => "pianino",
            Self::OriginalMidi | Self::EditedMidi | Self::GameMidi | Self::Stream(_) => "mid",
            Self::Text => "txt",
            Self::Wav => "wav",
            Self::Source(kind) => kind.extension(),
        }
    }
    pub(crate) fn default_version(self) -> Version {
        match self {
            Self::OriginalMidi | Self::Source(_) | Self::Stream(_) => Version::Original,
            Self::GameMidi => Version::Adapted,
            _ => Version::Working,
        }
    }
    pub(crate) fn accepts(self, version: Version) -> bool {
        match self {
            Self::Project | Self::EditedMidi => version == Version::Working,
            Self::OriginalMidi | Self::Source(_) | Self::Stream(_) => version == Version::Original,
            Self::GameMidi => version == Version::Adapted,
            Self::Text | Self::Wav => true,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Version {
    Original,
    Working,
    Adapted,
}
impl Version {
    pub(crate) const ALL: [Self; 3] = [Self::Original, Self::Working, Self::Adapted];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Original => "Исходная",
            Self::Working => "Рабочая",
            Self::Adapted => "Адаптированная",
        }
    }
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Working => "working",
            Self::Adapted => "adapted",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Request {
    pub format: Format,
    pub version: Version,
    pub path: PathBuf,
    pub replace: bool,
}
impl Request {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if matches!(self.format, Format::Source(_) | Format::Stream(_)) && self.replace {
            return Err(
                "Для копии исходного материала или выбранного потока выберите новое отдельное имя."
                    .into(),
            );
        }
        if !self.format.accepts(self.version) {
            return Err(
                "Эта версия не представима в выбранном формате. Выберите доступную версию.".into(),
            );
        }
        if !self.path.is_absolute() || self.path.file_name().is_none() {
            return Err("Выберите полное имя и папку для нового файла.".into());
        }
        if !self.path.extension().is_some_and(|ext| {
            ext.eq_ignore_ascii_case(self.format.extension())
                || self.format.extension() == "mid" && ext.eq_ignore_ascii_case("midi")
        }) {
            return Err(format!(
                "Для этого формата выберите расширение .{}.",
                self.format.extension()
            ));
        }
        match std::fs::symlink_metadata(&self.path) {
            Ok(_) if !self.replace => Err(EXISTS.into()),
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => Ok(()),
            Ok(_) => Err("Назначение не является обычным файлом. Выберите другое имя.".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if self.replace {
                    Err("Для замены выберите существующий файл. Для новой копии отключите режим замены.".into())
                } else if self.path.parent().is_some_and(Path::is_dir) {
                    Ok(())
                } else {
                    Err("Выбранная папка недоступна. Выберите другую папку.".into())
                }
            }
            Err(_) => Err("Не удалось проверить выбранный файл. Выберите другую папку.".into()),
        }
    }
}

pub(crate) struct Stamp {
    project: ProjectSnapshot,
    root: ProjectSnapshot,
    document_path: PathBuf,
    recovery: Arc<Vec<u8>>,
    bank: Arc<Bank>,
    tone: Tone,
    selection: BankSelection,
    game: Option<Arc<Review>>,
    editor: Option<crate::notes::writing::EditorRevision>,
    protected: replace::Protected,
    source_kind: Option<SourceKind>,
    stream: Option<stream::Stamp>,
}
impl Stamp {
    pub(crate) fn quick_matches(
        &self,
        book: &Book,
        bank: &Arc<Bank>,
        tone: Tone,
        selection: BankSelection,
        game: Option<&Arc<Review>>,
    ) -> bool {
        self.project.matches(&book.project)
            && self.root.matches(book.original_book().root())
            && self.document_path == book.document_path()
            && self.protected == book.export_protected_files()
            && self.source_kind == book.original_book().archive.source_copy
            && self
                .stream
                .as_ref()
                .is_none_or(|stream| stream.matches(book))
            && Arc::ptr_eq(&self.bank, bank)
            && self.tone == tone
            && self.selection == selection
            && self.editor == book.text.as_ref().map(|editor| editor.semantic_revision())
            && match (&self.game, game) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
    pub(crate) fn matches(
        &self,
        book: &Book,
        bank: &Arc<Bank>,
        tone: Tone,
        selection: BankSelection,
        game: Option<&Arc<Review>>,
    ) -> bool {
        self.quick_matches(book, bank, tone, selection, game)
            && book
                .recovery_bytes()
                .is_ok_and(|bytes| bytes == *self.recovery)
    }
}
pub(crate) struct Capture {
    stamp: Stamp,
    project: Project,
    original: Project,
    text: Option<project_file::writing::Draft>,
    independent: bool,
    stream: stream::Capture,
}
impl Capture {
    pub(crate) fn new(
        book: &Book,
        bank: Arc<Bank>,
        tone: Tone,
        selection: BankSelection,
        game: Option<Arc<Review>>,
    ) -> Result<Self, String> {
        let recovery = Arc::new(book.recovery_bytes().map_err(str::to_owned)?);
        Ok(Self {
            stamp: Stamp {
                project: book.project.snapshot(),
                root: book.original_book().root().snapshot(),
                document_path: book.document_path().to_owned(),
                recovery,
                bank,
                tone,
                selection,
                game,
                editor: book.text.as_ref().map(|editor| editor.semantic_revision()),
                protected: book.export_protected_files(),
                source_kind: book.original_book().archive.source_copy,
                stream: None,
            },
            project: book.project.clone(),
            original: book.original_book().root().clone(),
            text: book.text.as_ref().map(|editor| editor.snapshot(true)),
            independent: book
                .text
                .as_ref()
                .is_some_and(|editor| editor.independent()),
            stream: stream::Capture::new(book),
        })
    }
    fn song(&self, version: Version) -> Result<Song, String> {
        match version {
            Version::Original => Ok(self.original.original().clone()),
            Version::Working => Ok(self.project.song().clone()),
            Version::Adapted => self
                .stamp
                .game
                .as_ref()
                .ok_or("Сначала подготовьте и примите исполнимую партию в «Адаптации».".into())
                .and_then(|review| {
                    review.midi().map_err(str::to_owned)?;
                    Ok(review.song.clone())
                }),
        }
    }
    pub(crate) fn prepare(
        mut self,
        request: Request,
        cancel: &AtomicBool,
    ) -> Result<Prepared, Failure> {
        request.validate().map_err(Failure::Fault)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Failure::Cancelled);
        }
        let target = if request.replace {
            Some(
                replace::Target::capture(&request.path, &self.stamp.protected, cancel)?
                    .ok_or_else(|| Failure::Fault(replace::CHANGED.into()))?,
            )
        } else {
            None
        };
        if self.independent
            && !(request.version == Version::Working
                && matches!(request.format, Format::Project | Format::Text))
        {
            return Err(Failure::Fault("Это отдельный текстовый черновик. Сохраните проект или рабочий текст; для MIDI и WAV сначала создайте партию. Прежняя композиция не используется.".into()));
        }
        let mut lines = target
            .as_ref()
            .map_or_else(Vec::new, replace::Target::lines);
        lines.push(format!(
            "{} · {} версия",
            request.format.label(),
            request.version.label().to_lowercase()
        ));
        let mut limited = true;
        let payload = match request.format {
            Format::Project => {
                limited = false;
                lines.push(if self.independent { "Отдельный текстовый черновик с его правилами. Прежняя композиция в копию не входит." } else { "Исходный архив, слои, применённые правки, закладки и текстовый черновик." }.into());
                lines.push("Незавершённые правки сохраняются для продолжения работы.".into());
                lines.push("Настройки устройств и сэмплы банка в проект не встраиваются.".into());
                if !self.independent && self.stamp.game.is_some() {
                    lines.push(
                        "Принятый игровой план сохраняется отдельно как «Игровой MIDI».".into(),
                    );
                }
                Payload::Project(self.stamp.recovery.clone())
            }
            Format::OriginalMidi => {
                let bytes = self.original.bytes();
                pianino_midi::parse(bytes).map_err(|_| {
                    Failure::Fault(
                        "В исходнике нет самостоятельного MIDI. Выберите проект или текст нот."
                            .into(),
                    )
                })?;
                lines.push("Точная копия исходного MIDI: все исходные дорожки и события.".into());
                lines.push("Правки, микшер, адаптация и черновик в эту копию не входят.".into());
                Payload::Midi(bytes.to_vec())
            }
            Format::Source(kind) => {
                if self.stamp.source_kind != Some(kind) {
                    return Err(Failure::Fault("Тип исходного материала изменился. Вернитесь к источнику и выберите его копию заново.".into()));
                }
                let bytes = kind.bytes(&self.original, cancel)?;
                lines.push("Точные байты встроенного исходника, включая исходную кодировку и переводы строк.".into());
                lines.push(
                    "Текущие правки, микшер и черновик не подменяют сохранённый исходный материал."
                        .into(),
                );
                lines.push("Сохраняется новый отдельный файл. Проект и первоначальный источник не изменяются.".into());
                Payload::Source(bytes)
            }
            Format::Stream(which) => {
                let selected = self.stream.prepare(which, cancel)?;
                self.stamp.stream = Some(selected.stamp);
                lines.extend(selected.lines);
                Payload::Midi(selected.bytes)
            }
            Format::EditedMidi => {
                let bytes = self
                    .project
                    .export_midi_cancellable(cancel)
                    .map_err(|error| match error {
                        pianino_midi::midi_export::ExportError::Cancelled => Failure::Cancelled,
                        error => Failure::Fault(error.to_string()),
                    })?;
                lines.push(format!(
                    "Полный MIDI применённой редакции: {} нот; текущий микшер.",
                    self.project.song().notes.len()
                ));
                lines.push(
                    "Исходные дорожки, порты, темп, MIDI-автоматика, meta и SysEx сохранены."
                        .into(),
                );
                lines.push(
                    "Нотные правки не переписывают исходную контроллерную автоматику.".into(),
                );
                lines.push(
                    "Закладки, другие слоты микшера, undo и черновики остаются в .pianino.".into(),
                );
                Payload::Midi(bytes)
            }
            Format::GameMidi => {
                let review = self.stamp.game.as_ref().ok_or_else(|| {
                    Failure::Fault(
                        "Сначала подготовьте и примите исполнимую партию в «Адаптации».".into(),
                    )
                })?;
                let bytes = review.midi().map_err(|why| {
                    Failure::Fault(format!("{why}. Вернитесь в «Адаптацию» и проверьте план."))
                })?;
                lines.push(format!(
                    "Принятая игровая партия: {} нот; проверенный темп и раскладка.",
                    review.song.notes.len()
                ));
                lines.push(
                    "Исходные дорожки, текстовый черновик и история проекта не входят.".into(),
                );
                Payload::Midi(bytes.to_vec())
            }
            Format::Text => {
                let text = if request.version == Version::Working
                    && let Some(draft) = self.text
                {
                    if !matches!(draft.dialect, project_file::writing::Dialect::StudioV1) {
                        return Err(Failure::Fault("Текст использует отдельные правила пауз. Формат .txt их не сохраняет; выберите .pianino.".into()));
                    }
                    lines.push(
                        "Точная текстовая рабочая копия, включая незавершённый синтаксис.".into(),
                    );
                    lines.push(
                        "Текстовый файл не содержит правок нот, слоёв и истории проекта.".into(),
                    );
                    draft.text
                } else {
                    let projected = match request.version {
                        Version::Original => {
                            Project::open(self.original.bytes()).map_err(Failure::Fault)?
                        }
                        Version::Working => self.project.clone(),
                        Version::Adapted => {
                            let review = self.stamp.game.as_ref().ok_or_else(|| {
                                Failure::Fault(
                                    "Сначала примите подготовленную игровую партию в «Адаптации»."
                                        .into(),
                                )
                            })?;
                            Project::new(review.midi().map_err(|why| Failure::Fault(why.into()))?)
                                .map_err(|why| Failure::Fault(why.into()))?
                        }
                    };
                    lines.push("Фортепианная текстовая проекция выбранной версии, UTF-8.".into());
                    lines.push("Это не полный MIDI, в том числе после распознавания.".into());
                    lines.push(
                        "Дорожки, инструменты, педаль, ударные и история остаются в проекте."
                            .into(),
                    );
                    lines.push(
                        "Времена проекции округляются до 0,02 мс; ограничения записаны в тексте."
                            .into(),
                    );
                    pianino_midi::notation::project_text(&projected).map_err(Failure::Fault)?
                };
                Payload::Text(text.into_bytes())
            }
            Format::Wav => {
                let song = self.song(request.version).map_err(Failure::Fault)?;
                let frames = pianino_preview::Preview::prepare_selected_bank(&song, &self.stamp.bank, 100, None, None, self.stamp.tone, self.stamp.selection)
                    .map_err(|why| Failure::Fault(if why == "preview exceeds four hours" {
                        "Выбранная версия слишком длинна для WAV: рендер поддерживает не более четырёх часов. Сохраните проект или более короткую редакцию.".into()
                    } else { format!("Не удалось подготовить выбранное звучание: {why}. Проверьте банк и версию или сохраните проект.") }))?.status().duration;
                wav::header_stereo(&mut std::io::sink(), frames).map_err(|_| Failure::Fault("Эта версия слишком длинна для обычного WAV. Сохраните проект или более короткую редакцию.".into()))?;
                let levels = compare::analyze_stereo_selected_bank(
                    &song,
                    &self.stamp.bank,
                    cancel,
                    self.stamp.selection,
                )
                .map_err(Failure::preview)?;
                let frames = levels.frames[usize::from(self.stamp.tone == Tone::Expressive)];
                lines.push(format!(
                    "Стерео PCM 16 бит · 44,1 кГц · {:.2} с · {} нот.",
                    frames as f64 / 44100.0,
                    song.notes.len()
                ));
                lines.push(format!(
                    "Вся партия, темп 100%, {}; {}.",
                    if self.stamp.tone == Tone::Classic {
                        "классическое звучание"
                    } else {
                        "выразительное звучание"
                    },
                    if self.stamp.selection == BankSelection::Builtin {
                        "выбранный встроенный банк"
                    } else {
                        "банк текущего источника"
                    }
                ));
                lines.push(
                    "Уровень согласован с A/B; выбранное устройство и громкость не меняются."
                        .into(),
                );
                lines.push("Аудио без MIDI-событий, исходных дорожек и черновика проекта.".into());
                Payload::Wav { song, levels }
            }
        };
        if cancel.load(Ordering::Acquire) {
            return Err(Failure::Cancelled);
        }
        if limited && request.version == Version::Working {
            lines.push(
                if request.format == Format::Text {
                    "Текст не применяет незавершённые правки нот; полный черновик хранит .pianino."
                } else {
                    "Только применённые правки; незавершённые изменения хранит .pianino."
                }
                .into(),
            );
        }
        let bytes = match &payload {
            Payload::Project(data) => data.len() as u64,
            Payload::Midi(data) | Payload::Text(data) | Payload::Source(data) => data.len() as u64,
            Payload::Wav { levels, .. } => {
                44 + 4 * levels.frames[usize::from(self.stamp.tone == Tone::Expressive)]
            }
        };
        lines.push(format!(
            "Размер: {bytes} байт. Исходник и текущий проект останутся на месте."
        ));
        Ok(Prepared {
            request,
            stamp: self.stamp,
            payload,
            lines,
            limited,
            target,
        })
    }
}

enum Payload {
    Project(Arc<Vec<u8>>),
    Midi(Vec<u8>),
    Text(Vec<u8>),
    Source(Vec<u8>),
    Wav { song: Song, levels: compare::Levels },
}
pub(crate) struct Prepared {
    pub request: Request,
    pub stamp: Stamp,
    payload: Payload,
    pub lines: Vec<String>,
    pub limited: bool,
    target: Option<replace::Target>,
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Published {
    pub path: PathBuf,
    pub backup: Option<PathBuf>,
}
impl Published {
    pub(crate) fn description(&self) -> String {
        self.backup.as_ref().map_or_else(
            || format!("Сохранено: {}", self.path.display()),
            |backup| {
                format!(
                    "Заменено: {}. Прежний файл сохранён: {}",
                    self.path.display(),
                    backup.display()
                )
            },
        )
    }
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    Cancelled,
    Fault(String),
}
impl Failure {
    fn preview(message: String) -> Self {
        if message == wav::CANCELLED {
            Self::Cancelled
        } else {
            Self::Fault(message)
        }
    }
}
impl Prepared {
    pub(crate) fn will_replace(&self) -> bool {
        self.target.is_some()
    }
    pub(crate) fn confirmation_lines(&self) -> Vec<String> {
        let mut lines = vec!["Подтвердите замену именно этого просмотренного файла. Другая редакция или другое назначение потребуют нового просмотра.".into()];
        lines.extend(self.lines.iter().cloned());
        lines
    }
    /// Call only after a current owner has checked Stamp and Request against
    /// live state. The worker receives exactly the bytes the user reviewed.
    pub(crate) fn publish(self, cancel: &AtomicBool) -> Result<Published, Failure> {
        if self.target.is_some() || self.request.replace {
            return Err(Failure::Fault(EXISTS.into()));
        }
        self.request.validate().map_err(Failure::Fault)?;
        if std::fs::symlink_metadata(&self.request.path).is_ok() {
            return Err(Failure::Fault(EXISTS.into()));
        }
        self.write_new(&self.request.path, cancel)?;
        Ok(Published {
            path: self.request.path,
            backup: None,
        })
    }
    /// This route is called only by the separate, current replacement
    /// confirmation. Ordinary Save can never promote itself to replacement.
    pub(crate) fn replace(mut self, cancel: &AtomicBool) -> Result<Published, Failure> {
        if !self.request.replace {
            return Err(Failure::Fault(
                "Режим замены не выбран. Просмотрите файл заново.".into(),
            ));
        }
        self.request.validate().map_err(Failure::Fault)?;
        let target = self.target.take().ok_or_else(|| {
            Failure::Fault("Сначала просмотрите существующий файл для замены.".into())
        })?;
        replace::publish(target, &self.stamp.protected, cancel, |path| {
            self.write_new(path, cancel)
        })
    }
    fn write_new(&self, path: &Path, cancel: &AtomicBool) -> Result<(), Failure> {
        if cancel.load(Ordering::Acquire) {
            return Err(Failure::Cancelled);
        }
        match &self.payload {
            Payload::Project(bytes) => project_file::writing::publish_recovery(path, bytes)
                .map_err(|why| Failure::Fault(why.into()))?,
            Payload::Midi(bytes) => project_file::export_midi_copy(path, bytes)
                .map_err(|why| Failure::Fault(why.into()))?,
            Payload::Text(bytes) | Payload::Source(bytes) => {
                project_file::export_source_bytes(path, bytes)
                    .map_err(|why| Failure::Fault(why.into()))?
            }
            Payload::Wav { song, levels } => {
                let preview = compare::plan_selected_bank(
                    song,
                    &self.stamp.bank,
                    *levels,
                    self.stamp.tone,
                    self.stamp.selection,
                )
                .map_err(Failure::Fault)?;
                wav::export_stereo(path, preview, cancel).map_err(Failure::preview)?;
            }
        }
        // A published file remains a fact if Cancel arrives after commit.
        Ok(())
    }
}

#[cfg(test)]
mod tests;
