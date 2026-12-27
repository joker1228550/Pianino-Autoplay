//! Built-in help describes the applied bindings. Its first-step preference is
//! independent of notifications, Assist feedback and the open document.
use crate::{
    desktop_settings::disk::{self, Errors},
    shortcuts::{self as sc, Bindings},
};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub const NAME: &str = "help-settings.v1";
const MAGIC: &[u8; 8] = b"PNHELP1\0";
const LIMIT: usize = 64;
const BAD: &str = "Настройка подсказок повреждена или неизвестной версии. Исходный файл сохранён.";
const IO: &str = "Не удалось прочитать или сохранить подсказки. Проверьте папку профиля.";
const CHANGED: &str = "Профиль или подсказки уже изменились. Закройте и откройте помощь заново.";
const BUSY: &str = "Подсказки сейчас сохраняются другим окном. Повторите после завершения.";
const ERRORS: Errors = Errors {
    bad: BAD,
    io: IO,
    changed: CHANGED,
    busy: BUSY,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub show_start_hints: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            show_start_hints: true,
        }
    }
}
impl Settings {
    pub fn encode(self) -> [u8; 9] {
        let mut bytes = [0; 9];
        bytes[..8].copy_from_slice(MAGIC);
        bytes[8] = u8::from(self.show_start_hints);
        bytes
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() != 9 || &bytes[..8] != MAGIC || bytes[8] > 1 {
            return Err(BAD);
        }
        Ok(Self {
            show_start_hints: bytes[8] == 1,
        })
    }
}

// An absent profile may be inspected without creating it. Retain the resolved
// identity so a later explicit save cannot follow a changed parent directory.
fn identity(path: &Path) -> Result<PathBuf, &'static str> {
    let mut at = path;
    let mut missing = Vec::new();
    loop {
        match fs::canonicalize(at) {
            Ok(mut found) => {
                if !fs::metadata(at).map_err(|_| IO)?.is_dir() {
                    return Err(IO);
                }
                for part in missing.iter().rev() {
                    found.push(part);
                }
                return Ok(found);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                missing.push(at.file_name().ok_or(IO)?.to_os_string());
                at = at.parent().ok_or(IO)?;
            }
            Err(_) => return Err(IO),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    path: PathBuf,
    parent: PathBuf,
    bytes: Option<Vec<u8>>,
    pub settings: Settings,
}
pub struct Store {
    path: PathBuf,
}
impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
    #[cfg(test)]
    fn path(&self) -> &Path {
        &self.path
    }
    pub fn load(&self) -> Result<Snapshot, &'static str> {
        if !self.path.is_absolute() {
            return Err(IO);
        }
        let parent = identity(self.path.parent().ok_or(IO)?)?;
        let bytes = disk::read(&self.path, LIMIT, ERRORS)?;
        let settings = bytes
            .as_deref()
            .map(Settings::decode)
            .transpose()?
            .unwrap_or_default();
        Ok(Snapshot {
            path: self.path.clone(),
            parent,
            bytes,
            settings,
        })
    }
    pub fn save(&self, settings: Settings, expected: &Snapshot) -> Result<Snapshot, &'static str> {
        if self.path != expected.path {
            return Err(CHANGED);
        }
        disk::publish(
            &self.path,
            LIMIT,
            ERRORS,
            |before| {
                if before != expected.bytes.as_deref() {
                    return Err(CHANGED);
                }
                if let Some(bytes) = before {
                    Settings::decode(bytes)?;
                }
                let bytes = settings.encode().to_vec();
                Ok((
                    bytes.clone(),
                    Snapshot {
                        path: self.path.clone(),
                        parent: expected.parent.clone(),
                        bytes: Some(bytes),
                        settings,
                    },
                ))
            },
            || {
                if identity(self.path.parent().ok_or(IO)?)? != expected.parent {
                    return Err(CHANGED);
                }
                Ok(())
            },
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topic {
    FirstSteps,
    Keys,
    Limits,
    Documents,
}

/// Approved H01 first-step destinations. Selecting one opens its existing
/// owner; transport, skill assessment and game input still require Start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartRoute {
    Listening,
    Performance,
    Learning,
}
impl StartRoute {
    pub const ALL: [Self; 3] = [Self::Listening, Self::Performance, Self::Learning];
    pub fn label(self) -> &'static str {
        match self {
            Self::Listening => "Первое прослушивание",
            Self::Performance => "Первое выступление",
            Self::Learning => "Начать обучение",
        }
    }
}
impl Topic {
    pub fn index(self) -> usize {
        match self {
            Self::FirstSteps => 0,
            Self::Keys => 1,
            Self::Limits => 2,
            Self::Documents => 3,
        }
    }
}
pub fn key_label(bindings: &Bindings, scope: sc::Scope, command: usize) -> String {
    let label = bindings.label(scope, command);
    if label.is_empty() {
        "не назначено".into()
    } else {
        label
    }
}
pub fn content(topic: Topic, bindings: &Bindings, hints: bool) -> String {
    let start = key_label(bindings, sc::STUDIO, sc::START);
    let pause = key_label(bindings, sc::STUDIO, sc::PAUSE);
    let stop = key_label(bindings, sc::STUDIO, sc::STOP);
    match topic {
        Topic::FirstSteps if !hints => "Подсказки первых шагов скрыты.\r\n\r\nНажмите «Восстановить подсказки», чтобы вернуть три шага. Клавиши, ограничения, документы и диагностика доступны в соседних разделах.\r\n\r\nЭтот выбор не отключает сообщения об ошибках, уведомления и подсказки Assist.".into(),
        Topic::FirstSteps => format!(
            "1. Выберите музыку\r\n\r\nНа главном экране нажмите «Открыть композицию», выберите запись в «Моей музыке» или создайте «Новую партию». В пустой студии воспроизведение недоступно.\r\n\r\n2. Выберите режим исполнения\r\n\r\n«Автоматически» воспроизводит всю композицию. «Полуавтоматически» открывает настройку Assist: выберите фиксированную сложность либо адаптивную помощь с верхним уровнем, темп и совместимый профиль навыка. «Вручную» открывает остановленный Guide для самостоятельного исполнения.\r\n\r\n«На ПК» открывает настройки местного звука. Для исполнения в другом окне нажмите «В игре…», подготовьте партию и выберите целевое окно. Открытие панели или выбор источника сами не начинают исполнение.\r\n\r\n3. Управляйте исполнением\r\n\r\n«Начать» — {start}. «Пауза и продолжение» — {pause}. «Стоп» — {stop}. Эти же действия доступны кнопками. Назначения меняются в «Настройки → Клавиши и команды»; удалённая клавиша перестаёт действовать.\r\n\r\nВ разделе «Обучение» доступны оценка навыка, фрагмент и разбор попытки. Оценку можно пройти без композиции в раскладке Virtual Piano. Сохраните результат и явно выберите файл в настройке Assist. После успешного «Начать» программа запоминает сложность, режим помощи и темп; после перезапуска профиль навыка выбирается отдельно. «Отмена» сохраняет прежний выбор.\r\n\r\nВ разделе «Настройки» отдельно доступны звук, клавиши, внешний вид, исполнение, данные, обновления и уведомления. В «Исполнении» находятся подготовка, импорт MIDI, тайминги клавиш и повтор прослушивания. Открытие раздела не применяет настройки: используйте «Сохранить» или «Отмена» в его окне. После закрытия окна снова показан прежний раздел; Escape из «Исполнения» возвращает к настройкам, ещё один Escape — к Студии.\r\n\r\nУчебный фрагмент. Остановите исполнение и выделите участок на основной партитуре мышью. Когда партитура в фокусе, стрелки сдвигают участок, Shift со стрелками меняет конец, Ctrl+A выбирает всю партию, Escape снимает выделение. Enter открывает обучение выбранного участка; если помощь ещё не настроена, сначала выберите её параметры. Выбор участка не перематывает и не запускает композицию.\r\n\r\nСведения о музыке. В «Моей музыке» отметьте нужные записи и откройте «Сведения…». Названия, теги и отметка проверки сначала меняются в черновике. «Сохранить сведения» применяет их вместе; «Отмена» сохраняет прежние данные. Имена исходных файлов остаются прежними.\r\n\r\nВокальные дорожки. В подготовке исполнения откройте библиотеку дорожек и найдите файл по имени. Обновление списка сохраняет поиск и выбранный файл, если он ещё доступен. «Добавить файл» открывает выбор локальной записи; после проверки явно сохраните привязку к композиции. Отмена не включает звук и не сохраняет новую привязку.\r\n\r\nСохраните редактируемую партию как проект .pianino, чтобы продолжить работу позже."
        ),
        Topic::Keys => {
            let conflict = bindings.resolve(sc::STUDIO, sc::CTRL | 0x4b);
            let search = if let Some(command) = conflict {
                let name = sc::ACTIONS.iter().find(|a| a.scope & sc::STUDIO != 0 && a.command == command)
                    .map_or("назначенной команде", |a| a.name);
                format!("В студии Ctrl+K назначено команде «{name}». Для поиска откройте «Управление» мышью и нажмите Ctrl+K. Сохранённое назначение не перехватывается.")
            } else {
                "Ctrl+K открывает поиск из свободной студии и внутри «Управления». Во время исполнения сначала используйте «Стоп».".into()
            };
            let mut text = format!("Действующие клавиши\r\n\r\nНачать — {start}\r\nПауза и продолжение — {pause}\r\nСтоп — {stop}\r\n\r\n{search}\r\n\r\nAlt+F6 переводит фокус между рабочей областью и подписанной навигацией. Tab / Shift+Tab — перейти к следующему / предыдущему элементу. Enter или Space — выполнить действие в фокусе. Escape закрывает текущий уровень; это не универсальная остановка.\r\n\r\nВ поиске ↑ / ↓ выбирают результат. Enter открывает найденную настройку либо назначение команды; поиск не начинает музыку и не отправляет клавиши.\r\n\r\nПри вводе сочетания Delete убирает назначение. «Сохранить» применяет черновик, «Отмена» сохраняет прежние клавиши. В новом профиле назначены только F2, F3, F4; список «Расширенные» включается отдельно.\r\n\r\nНазначения по разделам\r\n");
            for (group, title) in sc::GROUPS.iter().enumerate() {
                text.push_str(&format!("\r\n{title}\r\n"));
                for (i, action) in sc::ACTIONS.iter().enumerate().filter(|(_, a)| a.group == group) {
                    let key = sc::name(bindings.0[i]);
                    text.push_str(&format!("{} — {}\r\n", action.name, if key.is_empty() { "не назначено" } else { &key }));
                }
            }
            text
        }
        Topic::Limits => "Что учитывать\r\n\r\nКлавиши управления действуют в своём окне и режиме. При игре буквенные клавиши принадлежат нотам. Escape не заменяет кнопку «Стоп».\r\n\r\nИгровая клавиатура использует физическое положение клавиш независимо от языка Windows и Caps Lock. В раскладке Virtual Piano для чёрных клавиш используется Shift. Подписи нот соответствуют выбранной раскладке.\r\n\r\nПрофиль навыка Assist должен соответствовать раскладке Virtual Piano. Ошибка чтения или несовместимый профиль блокируют старт; выберите исправный файл либо явно вернитесь к базовой помощи. Изменение выбранного файла требует повторного выбора. При смене профиля заново подготовьте партию перед упражнением.\r\n\r\nДля отправки клавиш требуется явно выбранное целевое окно и готовая партия. Потеря цели или недоступный выход требуют проверки перед повтором. Обычное локальное прослушивание не отправляет клавиши в другие приложения.\r\n\r\nРаспознавание работает с поддерживаемой локальной записью и установленным движком. Возможность прочитать файл зависит от его фактического контейнера и кодека. Импорт аудио по ссылке YouTube пока не подтверждён и не заменяется открытием страницы сайта.\r\n\r\nВстроенным страницам каталогов нужна установленная среда Microsoft WebView2. При её отсутствии доступен переход во внешний браузер.\r\n\r\nДля продолжения правок сохраняйте проект .pianino. Исходный MIDI, проект и экспортированный результат имеют разное назначение; экспорт не заменяет сохранение проекта.".into(),
        Topic::Documents => "Документы и помощь при ошибке\r\n\r\nПоставленная инструкция README_RU.txt находится рядом с программой. Кнопка «Открыть инструкцию» открывает именно этот файл. Если его нет в этой копии, помощь сообщает об этом.\r\n\r\n«Диагностика и отчёт» открывает существующее окно экспорта. Выберите профиль и новую папку, просмотрите состав, затем подтвердите сохранение. Очередь распознавания и попытка переноса включаются отдельно. Отчёт сохраняется локально; автоматической отправки нет.\r\n\r\nДиагностика также находится в «Управление → Команды и настройки»: запрос «диагностика отчёт». При несохранённых назначениях или активном прослушивании сначала завершите соответствующее действие.\r\n\r\nТекущие расположения указаны ниже. Пользовательские документы сохраняются в выбранные вами папки; настройка подсказок их не перемещает.".into(),
    }
}

/// Read only the delivered instruction, never execute a path or an URL from
/// its contents. The native host calls this on a worker after an explicit click.
pub fn instruction(path: &Path) -> Result<String, &'static str> {
    const ERROR: &str = "Инструкция README_RU.txt недоступна, повреждена или отсутствует в этой копии. Основная помощь остаётся доступна.";
    const MAX: usize = 256 * 1024;
    if !path.is_absolute() || path.file_name() != Some(std::ffi::OsStr::new("README_RU.txt")) {
        return Err(ERROR);
    }
    let metadata = fs::symlink_metadata(path).map_err(|_| ERROR)?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX as u64 {
        return Err(ERROR);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(ERROR);
        }
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| ERROR)?
        .take(MAX as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ERROR)?;
    if bytes.is_empty() || bytes.len() > MAX || bytes.contains(&0) {
        return Err(ERROR);
    }
    let text = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
        .map_err(|_| ERROR)?;
    Ok(text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n"))
}

#[cfg(test)]
#[path = "help/tests.rs"]
mod tests;
