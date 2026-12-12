//! All optional shortcuts belong to a view. Mouse and accessibility commands
//! use the same action IDs, without simulating a user's physical keystrokes.
use crate::notes::writing;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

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
pub const EXPORT: usize = 0x802;
pub const POLICY: usize = 0x803;
pub const CTRL: u16 = 256;
pub const GROUPS: [&str; 10] = [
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
];
#[derive(Clone, Copy)]
pub struct Action {
    pub name: &'static str,
    pub group: usize,
    pub scope: Scope,
    pub command: usize,
    key: u16,
}
const fn item(group: usize, scope: Scope, command: usize, key: u16, name: &'static str) -> Action {
    Action {
        group,
        scope,
        command,
        key,
        name,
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
];
const COMPOSITION_COUNT: usize = 65;
const TEXT_COUNT: usize = 64;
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
    fn conflict(&self, i: usize, key: u16) -> Option<usize> {
        (0..COUNT).find(|&j| j != i && ACTIONS[i].scope & ACTIONS[j].scope != 0 && self.0[j] == key)
    }
    // Validate the complete exchange on a copy. A key may have several
    // owners in disjoint views, or be reserved in the recipient's view.
    fn exchanged(&self, i: usize, j: usize) -> Option<Self> {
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
    fn bytes(&self) -> Vec<u8> {
        // A profile that does not use the new commands remains byte-identical
        // to the old format, including its digest.
        let (magic, count) = if self.0[LEGACY_COUNT..].iter().all(|&k| k == 0) {
            (b"PNSHORT1", LEGACY_COUNT)
        } else if self.0[TEXT_COUNT..].iter().all(|&k| k == 0) {
            (b"PNSHORT2", TEXT_COUNT)
        } else if self.0[COMPOSITION_COUNT..].iter().all(|&k| k == 0) {
            (b"PNSHORT3", COMPOSITION_COUNT)
        } else {
            (b"PNSHORT4", COUNT)
        };
        let mut data = magic.to_vec();
        for k in &self.0[..count] {
            data.extend_from_slice(&k.to_le_bytes());
        }
        data.extend_from_slice(&pianino_midi::project_file::sha256(&data));
        data
    }
    fn decode(data: &[u8]) -> Option<Self> {
        let count = match data.get(..8)? {
            b"PNSHORT1" => LEGACY_COUNT,
            b"PNSHORT2" => TEXT_COUNT,
            b"PNSHORT3" => COMPOSITION_COUNT,
            b"PNSHORT4" => COUNT,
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
pub fn location() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    root.is_absolute()
        .then(|| root.join("PianinoStudio/NeonPreview/shortcuts.v1"))
}
const IO: &str = "Проверьте доступ к папке настроек. Назначения не изменены";
fn read(path: &Path) -> Result<Option<Vec<u8>>, &'static str> {
    match fs::File::open(path) {
        Ok(f) => {
            let mut buf = Vec::new();
            f.take(4097).read_to_end(&mut buf).map_err(|_| IO)?;
            Ok(Some(buf))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(IO),
    }
}
pub fn load(path: &Path) -> Result<Bindings, &'static str> {
    match read(path)? {
        None => Ok(Bindings::default()),
        Some(b) => Bindings::decode(&b).ok_or("Файл клавиш повреждён. Включены только F2, F3 и F4"),
    }
}
// Publish a complete file in its destination folder, never truncate the active one.
pub fn save(path: &Path, bindings: &Bindings) -> Result<(), &'static str> {
    let parent = path.parent().ok_or(IO)?;
    fs::create_dir_all(parent).map_err(|_| IO)?;
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut output = fs::File::create_new(&temp).map_err(|_| IO)?;
    let result = (|| {
        if let Some(b) = read(path)?
            && Bindings::decode(&b).is_none()
        {
            if b.len() > 4096 {
                return Err(IO);
            }
            let backup = path.with_extension("damaged");
            if read(&backup)?.as_ref() != Some(&b) {
                let mut f = fs::File::create_new(backup).map_err(|_| IO)?;
                f.write_all(&b).and_then(|_| f.sync_all()).map_err(|_| IO)?;
            }
        }
        output
            .write_all(&bindings.bytes())
            .and_then(|_| output.sync_all())
            .map_err(|_| IO)?;
        drop(output);
        fs::rename(&temp, path).map_err(|_| IO)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Group(usize),
    Bind(usize),
    Clear(usize),
    Swap,
    Keep,
    Reset,
    Extended,
    Empty,
    Cancel,
    Save,
}
pub struct Editor {
    pub draft: Bindings,
    pub group: usize,
    pub focus: Control,
    pub hover: Option<Control>,
    pub listening: Option<usize>,
    pub swap: Option<usize>,
    pub notice: String,
}
impl Editor {
    pub fn new(draft: Bindings) -> Self {
        Self {
            draft,
            group: 0,
            focus: Control::Bind(0),
            hover: None,
            listening: None,
            swap: None,
            notice: String::new(),
        }
    }
    pub fn rows(&self) -> impl Iterator<Item = usize> + use<'_> {
        (0..COUNT).filter(|&i| ACTIONS[i].group == self.group)
    }
    pub fn cancel_capture(&mut self) {
        self.listening = None;
        self.swap = None;
        self.notice.clear();
    }
    pub fn select(&mut self, g: usize) {
        self.cancel_capture();
        self.group = g;
        let first = self.rows().next().unwrap();
        self.focus = Control::Bind(first);
    }
    pub fn bind(&mut self, i: usize, k: u16) {
        self.focus = Control::Bind(i);
        self.swap = None;
        match self.draft.set(i, k) {
            Ok(()) => self.cancel_capture(),
            Err(e) => {
                self.notice = e;
                if self.listening == Some(i)
                    && let Some(j) = self.draft.conflict(i, k)
                    && self.draft.exchanged(i, j).is_some()
                {
                    self.swap = Some(j);
                    self.notice = format!(
                        "Клавиша занята. Обменять?    «{}» → {}     ·     «{}» → {}",
                        ACTIONS[i].name,
                        name(k),
                        ACTIONS[j].name,
                        name(self.draft.0[i])
                    );
                }
            }
        }
    }
    pub fn confirm_swap(&mut self) {
        if let (Some(i), Some(j)) = (self.listening, self.swap) {
            if let Some(next) = self.draft.exchanged(i, j) {
                self.draft = next;
            }
            self.cancel_capture();
        }
    }
    pub fn lost_focus(&mut self) {
        if self.listening.is_some() {
            self.cancel_capture();
            self.notice = "Назначение отменено при смене окна".into()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_three_active_and_no_implicit_accelerators() {
        let b = Bindings::default();
        assert_eq!(b.count(), 3);
        for scope in [
            STUDIO, HUD, MIDI, CAL, SOUND, LESSON, REVIEW, GAME, NOTES, EDIT, ARCHIVE, TEXT,
        ] {
            for k in 0..512 {
                let x = b.resolve(scope, k);
                if !(113..=115).contains(&k) {
                    assert!(x.is_none())
                } else if let Some(v) = x {
                    assert_eq!(v, k as usize)
                }
            }
            assert!(b.label(scope, FILE).is_empty());
        }
        assert_eq!(b.caption(STUDIO, START, "Старт"), "Старт  F2");
        assert_eq!(b.caption(STUDIO, FILE, "Открыть"), "Открыть");
        assert_eq!(name(CTRL + 135), "Ctrl+F24");
        assert!(location().is_none_or(|p| p.is_absolute()));
    }
    #[test]
    fn extended_text_commands_are_scoped_and_opt_in() {
        let defaults = Bindings::default();
        let mut expanded = Bindings::extended();
        assert_eq!(&GROUPS[8..], &["Текст нот", "Правка текста"]);
        assert_eq!(expanded.count(), 66);
        assert_eq!(expanded.resolve(STUDIO, CTRL + 0x4e), Some(NEW));
        assert_eq!(expanded.resolve(TEXT, CTRL + 0x4e), None);
        assert_eq!(defaults.resolve(STUDIO, CTRL + 0x4e), None);
        assert_eq!(name(CTRL + 13), "Ctrl+Enter");
        assert!(name(13).is_empty());
        assert_eq!(expanded.resolve(NOTES, CTRL + 0x54), Some(writing::OPEN));
        assert_eq!(defaults.resolve(NOTES, CTRL + 0x54), None);
        assert_eq!(expanded.resolve(TEXT, CTRL + 0x54), None);
        for (key, command) in [
            (0x74, writing::PLAY),
            (CTRL + 0x53, writing::SAVE),
            (0x7b, writing::SAVE_AS),
            (CTRL + 13, writing::APPLY),
            (CTRL + 0x46, writing::FIND),
            (CTRL + 0x5a, writing::UNDO),
            (CTRL + 0x59, writing::REDO),
            (CTRL + 0x58, writing::CUT),
            (CTRL + 0x43, writing::COPY),
            (CTRL + 0x56, writing::PASTE),
            (CTRL + 0x41, writing::SELECT_ALL),
        ] {
            assert_eq!(expanded.resolve(TEXT, key), Some(command));
            assert_eq!(expanded.label(TEXT, command), name(key));
            assert_eq!(defaults.resolve(TEXT, key), None);
            assert_eq!(expanded.resolve(NOTES, key), None);
        }
        assert_eq!(expanded.resolve(MIDI, 0x74), Some(0x74));
        expanded.override_transport([5, 3, 4]);
        assert_eq!(expanded.resolve(STUDIO, 0x74), Some(START));
        assert_eq!(expanded.resolve(TEXT, 0x74), Some(writing::PLAY));
    }

    #[test]
    fn text_bindings_keep_typing_and_navigation_free() {
        let empty = Bindings::empty();
        for (i, action) in ACTIONS.iter().enumerate() {
            let mut b = empty;
            if action.scope != TEXT {
                assert!(b.set(i, CTRL + 13).is_err());
                assert_eq!(b, empty);
                continue;
            }
            let mut accepted = 0;
            for k in (1..512).chain([512, 0x270, u16::MAX]) {
                let allowed = matches!(k, 0x70..=0x87 | 0x170..=0x187 | 0x10d |
                                          0x130..=0x139 | 0x141..=0x15a);
                assert_eq!(b.set(i, k).is_ok(), allowed, "row {i}, key {k}");
                if allowed {
                    accepted += 1;
                    assert_eq!(b.resolve(TEXT, k), Some(action.command));
                    b.set(i, 0).unwrap();
                }
                assert_eq!(b, empty);
            }
            assert_eq!(accepted, 85);
        }
    }

    #[test]
    fn text_exchange_between_groups_requires_confirmation() {
        let initial = Bindings::extended();
        let mut e = Editor::new(initial);
        let edit = ACTIONS
            .iter()
            .position(|a| a.command == writing::COPY)
            .unwrap();
        let apply = ACTIONS
            .iter()
            .position(|a| a.command == writing::APPLY)
            .unwrap();
        e.select(9);
        assert!(e.rows().any(|i| i == edit));
        e.listening = Some(edit);
        e.bind(edit, CTRL + 13);
        assert_eq!(e.swap, Some(apply));
        assert_eq!(e.draft, initial);
        e.confirm_swap();
        assert_eq!(e.draft.resolve(TEXT, CTRL + 13), Some(writing::COPY));
        assert_eq!(e.draft.resolve(TEXT, CTRL + 0x43), Some(writing::APPLY));
        assert_eq!(e.draft.count(), COUNT);
        assert_eq!(Bindings::decode(&e.draft.bytes()), Some(e.draft));
    }

    #[test]
    fn legacy_profile_keeps_hash_and_never_enables_text_implicitly() {
        // M1.28 extended profile, independent of the current ACTIONS list.
        let keys: [u16; 53] = [
            113, 114, 115, 77, 45, 36, 335, 69, 120, 119, 118, 117, 8, 65, 66, 84, 76, 83, 82, 82,
            83, 73, 85, 90, 89, 82, 71, 81, 86, 76, 68, 79, 88, 70, 116, 68, 80, 82, 83, 72, 87,
            66, 33, 34, 78, 76, 84, 48, 49, 50, 51, 83, 82,
        ];
        let mut old = b"PNSHORT1".to_vec();
        old.extend(keys.into_iter().flat_map(u16::to_le_bytes));
        old.extend([
            6, 140, 130, 178, 10, 62, 191, 247, 18, 177, 20, 247, 144, 133, 242, 95, 159, 116, 224,
            181, 151, 51, 33, 39, 85, 98, 230, 86, 16, 94, 137, 22,
        ]);
        let legacy = Bindings::decode(&old).unwrap();
        assert_eq!(&legacy.0[..53], &keys);
        assert_eq!(legacy.count(), 53);
        assert_eq!(legacy.bytes(), old);
        assert_eq!(legacy.resolve(NOTES, CTRL + 0x54), None);
        assert!((0..512).all(|k| legacy.resolve(TEXT, k).is_none()));
        for (i, action) in ACTIONS.iter().enumerate().skip(53) {
            let mut changed = legacy;
            changed.set(i, action.key).unwrap();
            let upgraded = changed.bytes();
            let (magic, count) = if i < TEXT_COUNT {
                (b"PNSHORT2", TEXT_COUNT)
            } else if i < COMPOSITION_COUNT {
                (b"PNSHORT3", COMPOSITION_COUNT)
            } else {
                (b"PNSHORT4", COUNT)
            };
            assert!(upgraded.starts_with(magic));
            assert_eq!(upgraded.len(), 8 + count * 2 + 32);
            assert_eq!(Bindings::decode(&upgraded), Some(changed));
            changed.set(i, 0).unwrap();
            assert_eq!(changed.bytes(), old);
        }
        let mut version_two = Bindings::extended();
        version_two.set(COMPOSITION_COUNT, 0).unwrap();
        version_two.set(TEXT_COUNT, 0).unwrap();
        let prior = version_two.bytes();
        let mut loaded = Bindings::decode(&prior).unwrap();
        assert!(prior.starts_with(b"PNSHORT2"));
        assert_eq!(loaded.resolve(STUDIO, CTRL + 0x4e), None);
        loaded.set(TEXT_COUNT, CTRL + 0x4e).unwrap();
        assert!(loaded.bytes().starts_with(b"PNSHORT3"));
        let version_three = loaded.bytes();
        loaded.set(TEXT_COUNT, 0).unwrap();
        assert_eq!(loaded.bytes(), prior);
        for mut data in [old, prior, version_three, Bindings::extended().bytes()] {
            // Valid checksum paired with the wrong version's length.
            data[7] = if data[7] == b'4' { b'3' } else { data[7] + 1 };
            data.truncate(data.len() - 32);
            data.extend_from_slice(&pianino_midi::project_file::sha256(&data));
            assert!(Bindings::decode(&data).is_none());
        }
        let mut invalid = legacy;
        invalid.0[53] = CTRL + 13;
        assert!(Bindings::decode(&invalid.bytes()).is_none());
        invalid.0[53] = 0;
        invalid.0[54] = 0x41;
        assert!(Bindings::decode(&invalid.bytes()).is_none());
    }
    #[test]
    fn save_as_round_trip_preserves_the_previous_composition_profile() {
        // Fixed M1.31 extended profile. A new action must not change any
        // existing assignment or start listening merely because it exists.
        let mut v3 = Bindings::extended();
        v3.set(COMPOSITION_COUNT, 0).unwrap();
        let previous = v3.bytes();
        assert_eq!(&previous[..8], b"PNSHORT3");
        assert_eq!(
            &previous[8 + 65 * 2..],
            &[
                78, 1, 20, 111, 16, 63, 191, 198, 223, 254, 111, 122, 218, 93, 47, 207, 84, 253,
                153, 3, 225, 206, 41, 34, 45, 160, 150, 0, 22, 88, 40, 134,
            ]
        );
        let mut editor = Editor::new(Bindings::decode(&previous).unwrap());
        assert_eq!(editor.draft.resolve(TEXT, 0x7b), None);
        assert_eq!(editor.draft.resolve(STUDIO, CTRL + 0x4e), Some(NEW));
        editor.select(8);
        let row = editor
            .rows()
            .find(|&i| ACTIONS[i].command == writing::SAVE_AS)
            .unwrap();
        assert_eq!(row, COMPOSITION_COUNT);
        for forbidden in [0x53, CTRL + 0x53] {
            editor.bind(row, forbidden);
            assert!(!editor.notice.is_empty());
            assert_eq!(editor.draft.bytes(), previous);
        }
        editor.bind(row, CTRL + 0x7b);
        let upgraded = editor.draft.bytes();
        assert_eq!(&upgraded[..8], b"PNSHORT4");
        let mut reopened = Bindings::decode(&upgraded).unwrap();
        assert_eq!(reopened.resolve(TEXT, CTRL + 0x7b), Some(writing::SAVE_AS));
        assert_eq!(
            reopened.caption(TEXT, writing::SAVE_AS, "Сохранить как…"),
            "Сохранить как…  Ctrl+F12"
        );
        assert_eq!(reopened.resolve(TEXT, CTRL + 0x53), Some(writing::SAVE));
        reopened.set(row, 0).unwrap();
        assert_eq!(reopened.bytes(), previous);
    }

    #[test]
    fn keyboard_navigation_capture_and_scope_conflicts() {
        let mut e = Editor::new(Bindings::default());
        assert!(e.hover.is_none());
        for g in 0..GROUPS.len() {
            e.select(g);
            assert!((1..=7).contains(&e.rows().count()));
        }
        e.select(0);
        e.listening = Some(0);
        e.bind(0, 0x72);
        assert!(e.notice.contains("Пауза"));
        assert_eq!(e.listening, Some(0));
        e.lost_focus();
        assert_eq!(e.listening, None);
        assert_eq!(e.draft, Bindings::default());
        e.bind(0, 0x41);
        assert_eq!(e.draft, Bindings::default());
        e.bind(0, CTRL + 0x41);
        assert_eq!(e.draft.resolve(STUDIO, CTRL + 0x41), Some(START));
        e.bind(0, 0);
        assert_eq!(e.draft.resolve(STUDIO, CTRL + 0x41), None);
        for key in [13, 16, 18, 27, 32, 46, 0x5b, 256, 512, 65535] {
            assert!(e.draft.set(0, key).is_err());
        }
        let mut b = Bindings::extended();
        assert_eq!(b.count(), COUNT);
        for (i, a) in ACTIONS.iter().enumerate() {
            for scope in [
                STUDIO, HUD, MIDI, CAL, SOUND, LESSON, REVIEW, GAME, NOTES, EDIT, ARCHIVE, TEXT,
            ] {
                if a.scope & scope != 0 {
                    assert_eq!(b.resolve(scope, b.0[i]), Some(a.command));
                }
            }
        }
        b.override_transport([6, 4, 3]);
        assert_eq!(b.resolve(STUDIO, 0x75), Some(START));
        assert!(b.label(STUDIO, 0x75).is_empty());
        b.override_transport([0, 0, 0]);
        assert_eq!(b.resolve(STUDIO, 0x73), None);
        for ctrl in [
            Control::Cancel,
            Control::Save,
            Control::Swap,
            Control::Keep,
            Control::Group(0),
            Control::Clear(0),
            Control::Reset,
            Control::Extended,
            Control::Empty,
        ] {
            assert_ne!(e.focus, ctrl);
        }
    }
    #[test]
    fn swapping_transport_needs_confirmation_and_keeps_the_original_until_save() {
        let active = Bindings::default();
        let mut e = Editor::new(active);
        for cancel in [Editor::cancel_capture, Editor::lost_focus] {
            e.listening = Some(1);
            e.bind(1, 0x73);
            assert_eq!(e.swap, Some(2));
            assert!(e.notice.contains("Стоп") && e.notice.contains("Пауза"));
            assert_eq!(e.draft, active);
            cancel(&mut e);
            e.confirm_swap();
            assert_eq!((e.listening, e.swap), (None, None));
            assert_eq!(e.draft, active);
        }
        e.listening = Some(1);
        e.bind(1, 0x73);
        e.confirm_swap();
        assert_eq!(e.draft.count(), 3);
        assert_eq!(&e.draft.0[..3], &[0x71, 0x73, 0x72]);
        assert_eq!(e.focus, Control::Bind(1));
        for scope in [STUDIO, HUD, GAME, SOUND, NOTES, EDIT, ARCHIVE, MIDI] {
            assert_eq!(e.draft.resolve(scope, 0x73), Some(PAUSE));
        }
        for scope in [CAL, LESSON, REVIEW] {
            assert_eq!(e.draft.resolve(scope, 0x73), None);
        }
        assert_eq!(e.draft.resolve(CAL, 0x72), Some(STOP));
        assert_eq!(active.resolve(STUDIO, 0x72), Some(PAUSE));
        assert_eq!(Bindings::decode(&e.draft.bytes()), Some(e.draft));
        // Capturing a different key invalidates the proposed exchange.
        e.listening = Some(1);
        e.bind(1, 0x72);
        e.bind(1, CTRL + 0x41);
        e.confirm_swap();
        assert_eq!(&e.draft.0[..3], &[0x71, CTRL + 0x41, 0x72]);
    }
    #[test]
    fn exchange_checks_both_scopes_and_never_unassigns_another_action() {
        let mut multi = Bindings::extended();
        multi.set(15, 0x78).unwrap(); // F9 in both Studio and Majestic
        for (draft, row, key) in [
            (Bindings::default(), 8, 0x72),  // no old key to exchange
            (Bindings::extended(), 3, 0x72), // Pause cannot take M
            (Bindings::extended(), 1, 0x4d), // nor receive M directly
            (multi, 1, 0x78),                // two owners in the incoming direction
            (multi, 8, 0x72),                // third owner in the return direction
        ] {
            let mut e = Editor::new(draft);
            e.listening = Some(row);
            e.bind(row, key);
            assert!(e.swap.is_none() && !e.notice.is_empty());
            e.confirm_swap();
            assert_eq!(e.draft, draft);
        }
        let mut e = Editor::new(multi);
        e.listening = Some(8);
        e.bind(8, 0x77); // F8 and F9 in Studio only
        assert_eq!(e.swap, Some(9));
        e.confirm_swap();
        assert_eq!(e.draft.resolve(GAME, 0x78), Some(0x54));
        assert_eq!(e.draft.resolve(STUDIO, 0x78), Some(0x77));
    }
    #[test]
    fn stable_profile_restarts_corruption_and_failed_save() {
        let dir = std::env::temp_dir().join(format!("pianino-shortcuts-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("клавиши.v1");
        assert_eq!(load(&path).unwrap(), Bindings::default());
        for v in [Bindings::extended(), Bindings::empty(), Bindings::default()] {
            save(&path, &v).unwrap();
            assert_eq!(load(&path).unwrap(), v);
            let mut bytes = v.bytes();
            for i in 0..bytes.len() {
                bytes[i] ^= 1;
                assert_eq!(Bindings::decode(&bytes), None);
                bytes[i] ^= 1;
            }
        }
        let mut duplicate = Bindings::default();
        duplicate.0[0] = duplicate.0[1];
        assert!(Bindings::decode(&duplicate.bytes()).is_none());
        let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
        fs::write(&tmp, b"not ours").unwrap();
        assert!(save(&path, &Bindings::empty()).is_err());
        assert_eq!(fs::read(&tmp).unwrap(), b"not ours");
        assert_eq!(load(&path).unwrap(), Bindings::default());
        fs::remove_file(tmp).unwrap();
        fs::write(&path, b"broken").unwrap();
        assert!(load(&path).is_err());
        save(&path, &Bindings::empty()).unwrap();
        assert_eq!(fs::read(path.with_extension("damaged")).unwrap(), b"broken");
        fs::remove_dir_all(dir).unwrap();
    }
}
