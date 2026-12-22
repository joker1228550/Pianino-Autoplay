//! Shared shortcut model and wire codec; no file I/O or UI.
use crate::text_commands as writing;

pub type Scope = u16;
pub const STUDIO: Scope = 1;
pub const NOTES: Scope = 2;
pub const EDIT: Scope = 4;
pub const GAME: Scope = 8;
pub const MIDI: Scope = 16;
pub const SOUND: Scope = 32;
pub const LESSON: Scope = 64;
pub const HUD: Scope = 128;
pub const CAL: Scope = 256;
pub const REVIEW: Scope = 512;
pub const ARCHIVE: Scope = 1024;
pub const TEXT: Scope = 2048;
pub const ACAPELLA: Scope = 4096;
/// Local panel navigation, independent of P09's foreground-game transport.
pub const P09_SETTINGS: usize = 0x920;
pub const P09_CALIBRATION: usize = 0x93b;
pub const P09_PERFORMANCE: usize = 0x936;
#[cfg(windows)]
pub const STREAMS: usize = 0x805;
#[cfg(windows)]
pub const SAVE_A: usize = 0x806;
#[cfg(windows)]
pub const SAVE_B: usize = 0x807;
pub const START: usize = 0x71;
pub const PAUSE: usize = 0x72;
pub const STOP: usize = 0x73;
pub const FILE: usize = 0x801;
pub const NEW: usize = 0x808;
pub const NOTIFICATIONS: usize = 0x810;
pub const NOTIFICATION_SETTINGS: usize = 0x811;
pub const CATALOG: usize = 0x812;
pub const NOTIFICATION_SCOPE: Scope = 0x1fff & !(TEXT | EDIT);
pub const DATA: usize = 0x813;
pub const DATA_SCOPE: Scope = 0x1fff & !(TEXT | EDIT);
pub const EXPORT: usize = 0x802;
pub const POLICY: usize = 0x803;
pub const CTRL: u16 = 256;
pub const GROUPS: [&str; 14] = [
    "Воспроизведение",
    "Студия",
    "Сравнение",
    "Ноты и проект",
    "Правка ноты",
    "MIDI и звук",
    "Тренировка",
    "Разбор",
    "Текст нот",
    "Правка текста",
    "Акапелла",
    "Уведомления",
    "Каталоги",
    "Данные",
];
pub const ACAPELLA_GROUP: usize = 10;
pub const NOTIFICATION_GROUP: usize = 11;
pub const CATALOG_GROUP: usize = 12;
pub const DATA_GROUP: usize = 13;
#[derive(Clone, Copy)]
pub struct Action {
    pub name: &'static str,
    pub group: usize,
    pub scope: Scope,
    pub command: usize,
    pub aliases: &'static str,
    pub(crate) key: u16,
}
const fn item(group: usize, scope: Scope, command: usize, key: u16, name: &'static str) -> Action {
    Action {
        group,
        scope,
        command,
        aliases: "",
        key,
        name,
    }
}
const fn acapella(command: usize, key: u16, name: &'static str, aliases: &'static str) -> Action {
    Action {
        group: ACAPELLA_GROUP,
        scope: GAME | ACAPELLA,
        command,
        key,
        name,
        aliases,
    }
}
const fn notification(command: usize, name: &'static str, aliases: &'static str) -> Action {
    Action {
        group: NOTIFICATION_GROUP,
        scope: NOTIFICATION_SCOPE,
        command,
        key: 0,
        name,
        aliases,
    }
}
const AB: Scope = NOTES | EDIT | SOUND | GAME | MIDI | ARCHIVE;
const BASE: Scope = STUDIO | HUD;
pub const ACTIONS: &[Action] = &[
    item(0, BASE | LESSON, START, 0x71, "Начать"),
    item(0, BASE | AB, PAUSE, 0x72, "Пауза и продолжение"),
    item(0, BASE | AB | CAL, STOP, 0x73, "Стоп"),
    item(0, STUDIO | LESSON, 0x4d, 0x4d, "Отсчёт перед стартом"),
    item(0, BASE, 0x48, 0x2d, "Показать или скрыть HUD"),
    item(0, STUDIO, 0x50, 0x24, "Настроить HUD"),
    item(1, STUDIO, FILE, CTRL + 0x4f, "Открыть файл"),
    item(1, STUDIO, 0x45, 0x45, "Ноты и правки"),
    item(1, STUDIO, 0x78, 0x78, "Подготовить к игре"),
    item(1, STUDIO, 0x77, 0x77, "Звучание"),
    item(1, STUDIO, 0x76, 0x76, "Играть самому"),
    item(1, STUDIO, 0x75, 0x75, "Калибровка"),
    item(1, STUDIO, 8, 8, "Сменить раскладку"),
    item(2, AB, 0x41, 0x41, "Прослушать вариант A"),
    item(2, AB, 0x42, 0x42, "Прослушать вариант B"),
    item(2, GAME, 0x54, 0x54, "Разрешить замедление"),
    item(2, GAME, POLICY, 0x4c, "Режим расчёта Majestic"),
    item(2, GAME, 0x53, 0x53, "Сохранить игровой MIDI"),
    item(2, GAME, 0x52, 0x52, "Вернуть партию"),
    item(2, CAL, 0x52, 0x52, "Повторить калибровку"),
    item(3, NOTES, 0x53, 0x53, "Сохранить проект"),
    item(3, NOTES, 0x49, 0x49, "Копия исходника"),
    item(3, NOTES, EXPORT, 0x55, "Экспорт с правками"),
    item(3, NOTES, 0x5a, 0x5a, "Отменить правку"),
    item(3, NOTES, 0x59, 0x59, "Вернуть правку"),
    item(3, NOTES, 0x52, 0x52, "Сбросить правки"),
    item(3, EDIT, 0x47, 0x47, "Весь унисон"),
    item(4, EDIT, 0x51, 0x51, "Привязка"),
    item(4, EDIT, 0x56, 0x56, "Сила нажатия"),
    item(4, EDIT, 0x4c, 0x4c, "Длина"),
    item(4, EDIT, 0x44, 0x44, "Смещение"),
    item(4, EDIT, 0x4f, 0x4f, "Перенос"),
    item(4, EDIT, 0x58, 0x58, "Включить в партию"),
    item(4, EDIT, 0x46, 0x46, "Микроритм"),
    item(5, MIDI, 0x74, 0x74, "Обновить входы MIDI"),
    item(5, MIDI, 0x44, 0x44, "Динамика MIDI"),
    item(5, MIDI, 0x50, 0x50, "Педаль"),
    item(5, MIDI, 0x52, 0x52, "Открыть дубль"),
    item(5, MIDI, 0x53, 0x53, "Сохранить дубль"),
    item(5, SOUND, 0x48, 0x48, "Скрыть названия"),
    item(5, SOUND, 0x57, 0x57, "Экспорт WAV"),
    item(6, STUDIO | LESSON | REVIEW, 0x42, 0x42, "Отрезок и разбор"),
    item(6, STUDIO | LESSON, 0x21, 0x21, "Повысить темп"),
    item(6, STUDIO | LESSON, 0x22, 0x22, "Понизить темп"),
    item(6, STUDIO, 0x4e, 0x4e, "Принять предложение"),
    item(6, LESSON, 0x4c, 0x4c, "Выбор партии"),
    item(6, LESSON, 0x54, 0x54, "Целевой темп"),
    item(7, REVIEW, 0x30, 0x30, "Все ноты"),
    item(7, REVIEW, 0x31, 0x31, "Первый фрагмент"),
    item(7, REVIEW, 0x32, 0x32, "Второй фрагмент"),
    item(7, REVIEW, 0x33, 0x33, "Третий фрагмент"),
    item(7, SOUND, 0x53, 0x53, "Версия для прослушивания"),
    item(7, HUD, 0x52, 0x52, "Движение нот в HUD"),
    // Append only. The first 53 entries are the original PNSHORT1 wire order.
    item(8, NOTES, writing::OPEN, CTRL + 0x54, "Как текст"),
    item(8, TEXT, writing::PLAY, 0x74, "Прослушать или остановить"),
    item(8, TEXT, writing::SAVE, CTRL + 0x53, "Сохранить черновик"),
    item(8, TEXT, writing::APPLY, CTRL + 13, "Применить текст"),
    item(8, TEXT, writing::FIND, CTRL + 0x46, "Поиск"),
    item(9, TEXT, writing::UNDO, CTRL + 0x5a, "Отменить правку"),
    item(9, TEXT, writing::REDO, CTRL + 0x59, "Вернуть правку"),
    item(9, TEXT, writing::CUT, CTRL + 0x58, "Вырезать"),
    item(9, TEXT, writing::COPY, CTRL + 0x43, "Копировать"),
    item(9, TEXT, writing::PASTE, CTRL + 0x56, "Вставить"),
    item(9, TEXT, writing::SELECT_ALL, CTRL + 0x41, "Выделить всё"),
    item(8, STUDIO, NEW, CTRL + 0x4e, "Новая композиция"),
    item(8, TEXT, writing::SAVE_AS, 0x7b, "Сохранить как…"),
    acapella(
        P09_SETTINGS,
        CTRL + 0x78,
        "Настройки акапеллы",
        "p09 вокал аудио дорожка голос микрофон кабель mp3 мп3 кнопка",
    ),
    acapella(
        P09_CALIBRATION,
        CTRL + 0x79,
        "Калибровка акапеллы",
        "p09 задержка смещение синхронизация отстаю",
    ),
    acapella(
        P09_PERFORMANCE,
        CTRL + 0x7a,
        "Выступление с вокалом",
        "p09 исполнение старт игра пианино автоматический режим окно процесс",
    ),
    notification(
        NOTIFICATIONS,
        "Центр уведомлений",
        "история события результаты сообщения непрочитанные",
    ),
    notification(
        NOTIFICATION_SETTINGS,
        "Настройки уведомлений",
        "тихий режим баннеры показы категории разрешения",
    ),
    Action {
        name: "Источники и каталоги",
        group: CATALOG_GROUP,
        scope: STUDIO,
        command: CATALOG,
        key: 0,
        aliases: "поиск каталог MIDI ноты источники сайты online sequencer virtual piano",
    },
    Action {
        group: DATA_GROUP,
        scope: DATA_SCOPE,
        command: DATA,
        key: 0,
        name: "Данные и место",
        aliases: "папки размер диск кэш кеш очистка хранение",
    },
];
pub(crate) const CATALOG_COUNT: usize = 72;
pub(crate) const NOTIFICATION_COUNT: usize = 71;
pub(crate) const P09_COUNT: usize = 69;
pub(crate) const SAVE_AS_COUNT: usize = 66;
pub(crate) const COMPOSITION_COUNT: usize = 65;
pub(crate) const TEXT_COUNT: usize = 64;
const LEGACY_COUNT: usize = 53;
pub const COUNT: usize = ACTIONS.len();
pub fn name(key: u16) -> String {
    let vk = key & 255;
    let s = match vk {
        0 => return String::new(),
        8 => "Backspace".into(),
        13 if key == CTRL + 13 => "Enter".into(),
        33 => "PgUp".into(),
        34 => "PgDn".into(),
        35 => "End".into(),
        36 => "Home".into(),
        45 => "Ins".into(),
        0x30..=0x39 | 0x41..=0x5a => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 111),
        _ => return String::new(),
    };
    if key & CTRL != 0 {
        format!("Ctrl+{s}")
    } else {
        s
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bindings(pub [u16; COUNT]);
impl Default for Bindings {
    fn default() -> Self {
        let mut v = Self::empty();
        v.0[..3].copy_from_slice(&[0x71, 0x72, 0x73]);
        v
    }
}
impl Bindings {
    pub fn empty() -> Self {
        Self([0; COUNT])
    }
    pub fn extended() -> Self {
        Self(std::array::from_fn(|i| ACTIONS[i].key))
    }
    pub fn count(&self) -> usize {
        self.0.iter().filter(|&&k| k != 0).count()
    }
    pub(crate) fn conflict(&self, i: usize, key: u16) -> Option<usize> {
        (0..COUNT).find(|&j| j != i && ACTIONS[i].scope & ACTIONS[j].scope != 0 && self.0[j] == key)
    }
    // Validate the complete exchange on a copy. A key may have several
    // owners in disjoint views, or be reserved in the recipient's view.
    pub(crate) fn exchanged(&self, i: usize, j: usize) -> Option<Self> {
        let (old, new) = (self.0[i], self.0[j]);
        if old == 0 || new == 0 || old == new || ACTIONS[i].scope & ACTIONS[j].scope == 0 {
            return None;
        }
        let mut result = *self;
        result.0[j] = 0;
        result.set(i, new).ok()?;
        result.set(j, old).ok()?;
        Some(result)
    }
    pub fn set(&mut self, i: usize, k: u16) -> Result<(), String> {
        let a = ACTIONS[i];
        if k != 0 {
            if a.scope == TEXT {
                let vk = k & 255;
                let allowed = matches!(vk, 0x70..=0x87)
                    || k & CTRL != 0 && matches!(vk, 13 | 0x30..=0x39 | 0x41..=0x5a);
                if !allowed || k >= 512 {
                    return Err(
                        "В тексте работают F1–F24 и Ctrl с F1–F24, буквой, цифрой или Enter".into(),
                    );
                }
            } else if k == CTRL + 13 {
                return Err("Ctrl+Enter доступно только в редакторе текста".into());
            } else if k >= 512 || name(k).is_empty() {
                return Err("Выберите F1–F24, букву, цифру или сочетание с Ctrl".into());
            }
            if k < CTRL {
                if matches!(k,0x30..=0x39|0x41..=0x5a)
                    && (i < 3
                        || a.command == 0x48 && a.scope == BASE
                        || a.command == 0x50 && a.scope == STUDIO)
                {
                    return Err("Эта клавиша играет ноту. Добавьте Ctrl или выберите F1–F24".into());
                }
                if matches!(k, 33..=36) && a.scope & (NOTES | SOUND | GAME | REVIEW | HUD) != 0 {
                    return Err("Эта клавиша нужна для навигации. Добавьте Ctrl".into());
                }
            }
            if let Some(j) = self.conflict(i, k) {
                return Err(format!(
                    "{} уже назначена для «{}»",
                    name(k),
                    ACTIONS[j].name
                ));
            }
        }
        self.0[i] = k;
        Ok(())
    }
    pub fn override_transport(&mut self, values: [u8; 3]) {
        self.0[..3].fill(0);
        for (i, n) in values.into_iter().enumerate() {
            if n == 0 {
                continue;
            }
            let key = 111 + u16::from(n);
            for (j, a) in ACTIONS.iter().enumerate().skip(3) {
                if a.scope & ACTIONS[i].scope != 0 && self.0[j] == key {
                    self.0[j] = 0;
                }
            }
            self.0[i] = key;
        }
    }
    pub fn resolve(&self, scope: Scope, key: u16) -> Option<usize> {
        if key == 0 {
            return None;
        }
        ACTIONS
            .iter()
            .enumerate()
            .find(|(i, a)| a.scope & scope != 0 && self.0[*i] == key)
            .map(|(_, a)| a.command)
    }
    pub fn label(&self, scope: Scope, command: usize) -> String {
        ACTIONS
            .iter()
            .position(|a| a.command == command && a.scope & scope != 0)
            .map(|i| name(self.0[i]))
            .unwrap_or_default()
    }
    pub fn caption(&self, scope: Scope, command: usize, word: &str) -> String {
        let key = self.label(scope, command);
        if key.is_empty() {
            word.to_owned()
        } else {
            format!("{word}  {key}")
        }
    }
    pub(crate) fn bytes(&self) -> Vec<u8> {
        // A profile that does not use the new commands remains byte-identical
        // to the old format, including its digest.
        let (magic, count) = if self.0[LEGACY_COUNT..].iter().all(|&k| k == 0) {
            (b"PNSHORT1", LEGACY_COUNT)
        } else if self.0[TEXT_COUNT..].iter().all(|&k| k == 0) {
            (b"PNSHORT2", TEXT_COUNT)
        } else if self.0[COMPOSITION_COUNT..].iter().all(|&k| k == 0) {
            (b"PNSHORT3", COMPOSITION_COUNT)
        } else if self.0[SAVE_AS_COUNT..].iter().all(|&k| k == 0) {
            (b"PNSHORT4", SAVE_AS_COUNT)
        } else if self.0[P09_COUNT..].iter().all(|&k| k == 0) {
            (b"PNSHORT5", P09_COUNT)
        } else if self.0[NOTIFICATION_COUNT..].iter().all(|&k| k == 0) {
            (b"PNSHORT6", NOTIFICATION_COUNT)
        } else if self.0[CATALOG_COUNT..].iter().all(|&k| k == 0) {
            (b"PNSHORT7", CATALOG_COUNT)
        } else {
            (b"PNSHORT8", COUNT)
        };
        let mut data = magic.to_vec();
        for k in &self.0[..count] {
            data.extend_from_slice(&k.to_le_bytes());
        }
        data.extend_from_slice(&pianino_midi::project_file::sha256(&data));
        data
    }
    pub(crate) fn decode(data: &[u8]) -> Option<Self> {
        let count = match data.get(..8)? {
            b"PNSHORT1" => LEGACY_COUNT,
            b"PNSHORT2" => TEXT_COUNT,
            b"PNSHORT3" => COMPOSITION_COUNT,
            b"PNSHORT4" => SAVE_AS_COUNT,
            b"PNSHORT5" => P09_COUNT,
            b"PNSHORT6" => NOTIFICATION_COUNT,
            b"PNSHORT7" => CATALOG_COUNT,
            b"PNSHORT8" => COUNT,
            _ => return None,
        };
        if data.len() != 8 + 2 * count + 32 {
            return None;
        }
        let (head, digest) = data.split_at(data.len() - 32);
        if pianino_midi::project_file::sha256(head) != digest {
            return None;
        }
        let mut out = Self::empty();
        for (i, pair) in head[8..].chunks_exact(2).enumerate() {
            out.set(i, u16::from_le_bytes([pair[0], pair[1]])).ok()?;
        }
        Some(out)
    }
}
