//! Open a single local score in a stopped studio. No file associations or
//! changes to the current directory. Dropping a file and Ctrl+O both use
//! the same transaction, with the active player intact on a failed import.
use super::*;
use crate::notes::{
    Book,
    writing::{Editor, Input},
};
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};

mod folder;
mod loading;
pub(super) use loading::{
    Loading, Startup, catalog as open_saved, library as open_library, recovered as open_recovery,
    route as loading_route, session as open_session, startup as start_loading,
    verified as open_verified,
};

#[repr(C)]
struct OpenFile {
    size: u32,
    owner: Handle,
    instance: Handle,
    filter: *const u16,
    custom: *mut u16,
    max_custom: u32,
    selected: u32,
    file: *mut u16,
    max_file: u32,
    file_title: *mut u16,
    max_title: u32,
    folder: *const u16,
    title: *const u16,
    flags: u32,
    offset: u16,
    extension: u16,
    default_ext: *const u16,
    data: isize,
    hook: usize,
    template: *const u16,
    reserved: usize,
    reserved32: u32,
    flags_ex: u32,
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetSaveFileNameW(file: *mut OpenFile) -> i32;
    fn GetOpenFileNameW(file: *mut OpenFile) -> i32;
    fn CommDlgExtendedError() -> u32;
}
#[link(name = "shell32")]
unsafe extern "system" {
    fn DragAcceptFiles(hwnd: Handle, accept: i32);
    fn DragQueryFileW(drop: Handle, index: u32, file: *mut u16, len: u32) -> u32;
    fn DragFinish(drop: Handle);
}

pub(super) fn enable(hwnd: Handle) {
    accept_legacy(hwnd, true);
}

pub(super) fn accept_legacy(hwnd: Handle, enabled: bool) {
    // SAFETY: the caller owns this window and changes only shell drop admission.
    unsafe { DragAcceptFiles(hwnd, i32::from(enabled)) }
}

#[derive(Clone, Copy)]
enum Dialog {
    Skill,
    Take,
    Cover,
    Vocal,
    LegacyPreview,
    LegacyHud,
    ModelZip,
    ModelZipSave,
    RecognitionModel,
    RecognitionAudio(&'static str),
    RecognitionInput,
    ImportZip,
    ExportZip,
    Report,
    P09Report,
    Sequence,
    Html,
    Open,
    Create,
    SaveAs,
}

pub(super) fn pick_skill(hwnd: Handle, ci: bool) -> Result<Option<PathBuf>, String> {
    if ci && std::env::var_os("PIANINO_SKILL_NATIVE").is_none() {
        return Ok(std::env::var_os("PIANINO_SKILL_INPUT").map(PathBuf::from));
    }
    let folder = sc::location()
        .map(|p| p.with_file_name("Practice").join("Skills"))
        .filter(|p| p.is_dir())
        .and_then(|p| p.to_str().map(wide));
    pick_at(hwnd, Dialog::Skill, folder.as_deref())
}

pub(super) fn pick_take(hwnd: Handle, ci: bool, source: &Path) -> Result<Option<PathBuf>, String> {
    if ci && std::env::var_os("PIANINO_REHEARSAL_NATIVE").is_none() {
        // An isolated proof names its file explicitly. No input means Cancel;
        // numbered neighbours are never an implicit choice in either route.
        return Ok(std::env::var_os("PIANINO_REHEARSAL_TAKE_INPUT").map(PathBuf::from));
    }
    let folder = source.parent().filter(|path| path.is_dir()).map(|path| {
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    });
    pick_at(hwnd, Dialog::Take, folder.as_deref())
}

pub(super) fn pick_vocal(hwnd: Handle, ci: bool) -> Result<Option<PathBuf>, String> {
    if ci && std::env::var_os("PIANINO_P09_NATIVE").is_none() {
        return Ok(std::env::var_os("PIANINO_P09_VOCAL").map(PathBuf::from));
    }
    pick(hwnd, Dialog::Vocal)
}

pub(super) fn pick_legacy_preview(hwnd: Handle, ci: bool) -> Result<Option<PathBuf>, String> {
    if ci {
        return Ok(std::env::var_os("PIANINO_LEGACY_PREVIEW_INPUT").map(PathBuf::from));
    }
    pick(hwnd, Dialog::LegacyPreview)
}
pub(super) fn pick_legacy_hud(hwnd: Handle, ci: bool) -> Result<Option<PathBuf>, String> {
    if ci {
        return Ok(std::env::var_os("PIANINO_LEGACY_HUD_INPUT").map(PathBuf::from));
    }
    pick(hwnd, Dialog::LegacyHud)
}

pub(super) fn pick_model_zip(hwnd: Handle) -> Result<Option<PathBuf>, String> {
    pick(hwnd, Dialog::ModelZip)
}

pub(super) fn pick_model_zip_save(hwnd: Handle, ci: bool) -> Result<Option<PathBuf>, String> {
    if ci {
        return Ok(std::env::var_os("PIANINO_MODEL_CHANNEL_TARGET").map(PathBuf::from));
    }
    pick(hwnd, Dialog::ModelZipSave)
}

pub(super) fn pick_recognition_model(hwnd: Handle) -> Result<Option<PathBuf>, String> {
    pick(hwnd, Dialog::RecognitionModel)
}

pub(super) fn pick_recognition_input(hwnd: Handle, ci: bool) -> Result<Option<PathBuf>, String> {
    let selected = if ci {
        std::env::var_os("PIANINO_RECOGNITION_INPUT").map(PathBuf::from)
    } else {
        pick(hwnd, Dialog::RecognitionInput)?
    };
    selected
        .map(|path| {
            let units = wide(path.to_str().ok_or(BAD_PATH)?);
            music_path(&units[..units.len() - 1]).map_err(str::to_owned)
        })
        .transpose()
}

pub(super) fn pick_recognition_audio(
    hwnd: Handle,
    ci: bool,
    extension: &'static str,
) -> Result<Option<PathBuf>, String> {
    if !matches!(extension, "wav" | "mp3" | "flac" | "ogg" | "m4a" | "mp4") {
        return Err("Неподдерживаемое расширение исходника.".into());
    }
    let chosen = if ci {
        std::env::var_os("PIANINO_RECOGNITION_LINK_OUTPUT").map(PathBuf::from)
    } else {
        pick(hwnd, Dialog::RecognitionAudio(extension))?
    };
    chosen
        .map(|path| {
            let units = wide(path.to_str().ok_or(BAD_PATH)?);
            music_path(&units[..units.len() - 1]).map_err(str::to_owned)
        })
        .transpose()
}

pub(super) fn pick_catalog_original(
    hwnd: Handle,
    ci: bool,
    html: bool,
) -> Result<Option<PathBuf>, String> {
    let chosen = if ci {
        std::env::var_os("PIANINO_CATALOG_ORIGINAL_OUTPUT").map(PathBuf::from)
    } else {
        pick(hwnd, if html { Dialog::Html } else { Dialog::Sequence })?
    };
    chosen
        .map(|path| {
            let units = wide(path.to_str().ok_or(BAD_PATH)?);
            music_path(&units[..units.len() - 1]).map_err(str::to_owned)
        })
        .transpose()
}

pub(super) fn pick_p09_report(hwnd: Handle, ci: bool) -> Result<Option<PathBuf>, String> {
    let chosen = if ci {
        std::env::var_os("PIANINO_P09_REPORT_OUTPUT").map(PathBuf::from)
    } else {
        pick(hwnd, Dialog::P09Report)?
    };
    chosen
        .map(|path| {
            let units = wide(path.to_str().ok_or(BAD_PATH)?);
            music_path(&units[..units.len() - 1]).map_err(str::to_owned)
        })
        .transpose()
}

pub(super) fn pick_cover(hwnd: Handle, ci: bool) -> Result<Option<PathBuf>, String> {
    if ci {
        if let Some(path) = std::env::var_os("PIANINO_COVER_NATIVE_PICKER") {
            let initial = wide(path.to_str().ok_or(BAD_PATH)?);
            if !music_path(&initial[..initial.len() - 1])?.is_dir() {
                return Err(BAD_PATH.into());
            }
            let selected = pick_at(hwnd, Dialog::Cover, Some(&initial))?;
            return Ok(
                checked_selection(selected.into_iter().collect(), Some(&initial), false)?.pop(),
            );
        }
        return Ok(std::env::var_os("PIANINO_COVER_INPUT").map(PathBuf::from));
    }
    pick(hwnd, Dialog::Cover)
}
pub(super) fn locate(hwnd: Handle, ci: bool) -> Result<Option<PathBuf>, String> {
    if ci {
        Ok(std::env::var_os("PIANINO_MUSIC_LOCATE").map(PathBuf::from))
    } else {
        pick(hwnd, Dialog::Open)
    }
}
pub(super) fn pick_bundle(
    hwnd: Handle,
    import: bool,
    report: bool,
) -> Result<Option<PathBuf>, String> {
    pick(
        hwnd,
        if report {
            Dialog::Report
        } else if import {
            Dialog::ImportZip
        } else {
            Dialog::ExportZip
        },
    )
}
fn pick(hwnd: Handle, mode: Dialog) -> Result<Option<PathBuf>, String> {
    pick_at(hwnd, mode, None)
}
fn pick_at(hwnd: Handle, mode: Dialog, initial: Option<&[u16]>) -> Result<Option<PathBuf>, String> {
    let (filter, title) = match mode {
        Dialog::Skill => (
            wide("Профиль навыков Virtual Piano\0*.json\0"),
            wide("Выберите профиль навыков"),
        ),
        Dialog::Take => (
            wide("Сохранённые MIDI-дубли Pianino\0*.mid;*.midi\0"),
            wide("Выберите сохранённый MIDI-дубль"),
        ),
        Dialog::Cover => (
            wide("Обложки\0*.png;*.jpg;*.jpeg;*.bmp;*.gif\0"),
            wide("Выберите обложку"),
        ),
        Dialog::Vocal => (
            wide("Вокальные дорожки\0*.mp3;*.wav;*.flac;*.ogg\0"),
            wide("Выберите вокальную дорожку"),
        ),
        Dialog::LegacyPreview => (
            wide(
                "Прежние настройки звука\0preview-audio.json;preview-audio.json.bak;*.json;*.bak\0",
            ),
            wide("Выберите прежний preview-audio.json или его резервную копию"),
        ),
        Dialog::LegacyHud => (
            wide(
                "Прежние настройки HUD\0manual-overlay31710.json;manual-overlay31710.json.bak;*.json;*.bak\0",
            ),
            wide("Выберите прежний manual-overlay31710.json или его резервную копию"),
        ),
        Dialog::ModelZip => (
            wide("Подписанные пакеты моделей\0*.zip\0"),
            wide("Выберите подписанный ZIP моделей"),
        ),
        Dialog::ModelZipSave => (
            wide("Подписанный ZIP моделей\0*.zip\0"),
            wide("Сохранить проверенный пакет моделей · новое имя"),
        ),
        Dialog::RecognitionModel => (
            wide("Модель Basic Pitch ONNX\0*.onnx\0"),
            wide("Выберите закреплённую модель Basic Pitch"),
        ),
        Dialog::RecognitionInput => (
            wide("Аудио и видео\0*.wav;*.mp3;*.flac;*.ogg;*.m4a;*.mp4\0"),
            wide("Выберите локальную запись для распознавания"),
        ),
        Dialog::RecognitionAudio(extension) => (
            wide(&format!("Аудио ({extension})\0*.{extension}\0")),
            wide("Сохранить разрешённый аудиоисточник · новое имя"),
        ),
        Dialog::ImportZip => (
            wide("Библиотеки Pianino\0*.pianino.zip;*.zip\0"),
            wide("Импортировать библиотеку"),
        ),
        Dialog::ExportZip => (
            wide("Библиотека Pianino\0*.pianino.zip\0"),
            wide("Экспорт · выберите свободное имя"),
        ),
        Dialog::Report => (
            wide("Текстовый отчёт\0*.txt\0"),
            wide("Отчёт импорта · выберите свободное имя"),
        ),
        Dialog::P09Report => (
            wide("Технический отчёт P09\0*.txt\0"),
            wide("Отчёт выступления · выберите свободное имя"),
        ),
        Dialog::Sequence => (
            wide("Исходник Online Sequencer\0*.sequence\0"),
            wide("Сохранить исходник · выберите свободное имя"),
        ),
        Dialog::Html => (
            wide("Исходная страница Virtual Piano\0*.html\0"),
            wide("Сохранить исходник · выберите свободное имя"),
        ),
        Dialog::Open => (
            wide("Партии Pianino\0*.mid;*.midi;*.txt;*.autoplay;*.pianino\0Все файлы\0*.*\0"),
            wide("Открыть партию"),
        ),
        Dialog::SaveAs => (
            wide("Проект Pianino\0*.pianino\0"),
            wide("Сохранить как… · выберите свободное имя"),
        ),
        Dialog::Create => (
            wide("Проект Pianino\0*.pianino\0"),
            wide("Новая композиция · выберите свободное имя"),
        ),
    };
    let extension = wide(match mode {
        Dialog::ExportZip => "pianino.zip",
        Dialog::Report | Dialog::P09Report => "txt",
        Dialog::Sequence => "sequence",
        Dialog::Html => "html",
        Dialog::ModelZipSave => "zip",
        Dialog::RecognitionModel => "onnx",
        Dialog::RecognitionAudio(extension) => extension,
        _ => "pianino",
    });
    let mut buf = vec![0u16; 32768];
    // SAFETY: every field is an integer or raw pointer, with zero denoting
    // an unused option. The Unicode buffers live through this modal call.
    let mut dialog: OpenFile = unsafe { std::mem::zeroed() };
    dialog.size = size_of::<OpenFile>() as u32;
    dialog.owner = hwnd;
    dialog.filter = filter.as_ptr();
    dialog.selected = 1;
    dialog.file = buf.as_mut_ptr();
    dialog.max_file = buf.len() as u32;
    dialog.title = title.as_ptr();
    if let Some(path) = initial {
        dialog.folder = path.as_ptr();
    }
    // Keep CWD and the recent-file list unchanged. A new name is
    // reserved on publish, so never promise an overwrite in the dialog.
    dialog.flags = 0x80000 | 0x02000000 | 0x800 | 8 | 4;
    let ok = match mode {
        Dialog::Skill
        | Dialog::Take
        | Dialog::Open
        | Dialog::ImportZip
        | Dialog::Cover
        | Dialog::Vocal
        | Dialog::LegacyPreview
        | Dialog::LegacyHud
        | Dialog::ModelZip
        | Dialog::RecognitionModel
        | Dialog::RecognitionInput => {
            dialog.flags |= 0x1000;
            // SAFETY: live buffers with capacities in UTF-16 units.
            unsafe { GetOpenFileNameW(&mut dialog) }
        }
        Dialog::Create
        | Dialog::SaveAs
        | Dialog::ExportZip
        | Dialog::Report
        | Dialog::P09Report
        | Dialog::Sequence
        | Dialog::Html
        | Dialog::RecognitionAudio(_)
        | Dialog::ModelZipSave => {
            dialog.default_ext = extension.as_ptr();
            dialog.flags |= 0x10000; // OFN_NOTESTFILECREATE
            // SAFETY: same buffers and a live NUL-terminated default extension.
            unsafe { GetSaveFileNameW(&mut dialog) }
        }
    };
    if ok == 0 {
        // SAFETY: query the dialog error immediately on the same thread.
        if unsafe { CommDlgExtendedError() } == 0 {
            return Ok(None);
        }
        return Err("Не удалось открыть окно выбора файла".into());
    }
    let len = buf
        .iter()
        .position(|&c| c == 0)
        .ok_or("Слишком длинный путь к файлу")?;
    Ok(Some(PathBuf::from(OsString::from_wide(&buf[..len]))))
}

// Library imports accept a group. Keep Ctrl+O and the studio's one-file
// drop independent. Bound the expanded paths too, since the dialog returns
// the shared directory only once.
const MUSIC_COUNT: usize = 10_000;
const MUSIC_UNITS: usize = 1 << 20;
const PATH_UNITS: usize = 32767;
const BAD_PATH: &str = "Выберите файлы или папки с полными локальными путями";
const BIG_GROUP: &str = "Слишком много файлов или слишком длинные пути. Уменьшите группу.";

fn music_component(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
}

fn music_path(units: &[u16]) -> Result<PathBuf, &'static str> {
    if units.len() > PATH_UNITS {
        return Err(BIG_GROUP);
    }
    let name = String::from_utf16(units).map_err(|_| BAD_PATH)?;
    let drive = name.strip_prefix(r"\\?\").unwrap_or(&name);
    if !matches!(
        drive.as_bytes(),
        [b'A'..=b'Z' | b'a'..=b'z', b':', b'\\' | b'/', ..]
    ) || !Path::new(&name).is_absolute()
        || !drive[3..]
            .split_terminator(['\\', '/'])
            .all(music_component)
    {
        return Err(BAD_PATH);
    }
    Ok(PathBuf::from(name))
}

fn music_selection(buf: &[u16], offset: usize) -> Result<Vec<PathBuf>, &'static str> {
    fn field<'a>(buf: &mut &'a [u16]) -> Result<&'a [u16], &'static str> {
        let end = buf.iter().position(|&c| c == 0).ok_or(BAD_PATH)?;
        let head = &buf[..end];
        *buf = &buf[end + 1..];
        Ok(head)
    }
    let mut rest = buf;
    let first = field(&mut rest)?;
    let path = music_path(first)?;
    let file_start = first
        .iter()
        .rposition(|&c| c == b'\\' as u16 || c == b'/' as u16)
        .ok_or(BAD_PATH)?
        + 1;
    // nFileOffset points into the full path for one file, or past the
    // directory's NUL for Explorer's directory + bare names format.
    if offset < first.len() {
        if offset != file_start || rest.iter().any(|&c| c != 0) {
            return Err(BAD_PATH);
        }
        return Ok(vec![path]);
    }
    if offset != first.len() + 1 {
        return Err(BAD_PATH);
    }
    let prefix = first.len() + usize::from(file_start < first.len());
    let mut remaining = MUSIC_UNITS;
    let mut paths = Vec::new();
    loop {
        let leaf = field(&mut rest)?;
        if leaf.is_empty() {
            if paths.is_empty() || rest.iter().any(|&c| c != 0) {
                return Err(BAD_PATH);
            }
            return Ok(paths);
        }
        let len = prefix + leaf.len();
        if paths.len() >= MUSIC_COUNT || len > PATH_UNITS || len > remaining {
            return Err(BIG_GROUP);
        }
        remaining -= len;
        let name = String::from_utf16(leaf).map_err(|_| BAD_PATH)?;
        if !music_component(&name) {
            return Err(BAD_PATH);
        }
        paths.push(path.join(name));
    }
}

// Only an explicit test launch can override the shell's initial directory.
// Never fall back to the user's last folder if the fixture is unavailable.
fn initial_directory(ci: bool) -> Result<Option<Vec<u16>>, String> {
    if !ci {
        return Ok(None);
    }
    let Some(path) = std::env::var_os("PIANINO_LIBRARY_NATIVE_PICKER") else {
        return Ok(None);
    };
    let initial = wide(path.to_str().ok_or(BAD_PATH)?);
    if !music_path(&initial[..initial.len() - 1])?.is_dir() {
        return Err(BAD_PATH.into());
    }
    Ok(Some(initial))
}

// Common dialogs may restore their last directory instead of the hint.
// An automated confirmation must never scan a user profile in that case.
fn checked_selection(
    paths: Vec<PathBuf>,
    initial: Option<&[u16]>,
    folder: bool,
) -> Result<Vec<PathBuf>, String> {
    if let Some(initial) = initial.filter(|_| !paths.is_empty()) {
        let dir = music_path(initial.strip_suffix(&[0]).ok_or(BAD_PATH)?)?;
        let expected = dir.canonicalize().map_err(|_| BAD_PATH)?;
        for path in &paths {
            let candidate = if folder {
                path.as_path()
            } else {
                path.parent().ok_or(BAD_PATH)?
            };
            if candidate.canonicalize().map_err(|_| BAD_PATH)? != expected {
                return Err(BAD_PATH.into());
            }
        }
    }
    Ok(paths)
}

pub(super) fn pick_folder(hwnd: Handle, ci: bool) -> Result<Vec<PathBuf>, String> {
    let initial = initial_directory(ci)?;
    if ci && initial.is_none() {
        return Ok(Vec::new());
    }
    let paths = folder::pick(hwnd, initial.as_deref())?;
    checked_selection(paths, initial.as_deref(), true)
}

pub(super) fn pick_music(hwnd: Handle, ci: bool) -> Result<Vec<PathBuf>, String> {
    let initial = initial_directory(ci)?;
    if ci && initial.is_none() {
        return Ok(std::env::var_os("PIANINO_LIBRARY_INPUT")
            .map(|s| std::env::split_paths(&s).collect())
            .unwrap_or_default());
    }
    let filter = wide("Партии Pianino\0*.mid;*.midi;*.txt;*.autoplay;*.pianino\0Все файлы\0*.*\0");
    let title = wide("Моя музыка · добавить файлы");
    let mut buf = vec![0u16; MUSIC_UNITS];
    // SAFETY: zero is valid for all unused integer and raw pointer fields.
    let mut dialog: OpenFile = unsafe { std::mem::zeroed() };
    dialog.size = size_of::<OpenFile>() as u32;
    dialog.owner = hwnd;
    dialog.filter = filter.as_ptr();
    dialog.selected = 1;
    dialog.file = buf.as_mut_ptr();
    dialog.max_file = buf.len() as u32;
    dialog.title = title.as_ptr();
    if let Some(path) = &initial {
        dialog.folder = path.as_ptr();
    }
    // Same as Open, with OFN_ALLOWMULTISELECT in Explorer mode.
    dialog.flags = 0x80000 | 0x02000000 | 0x800 | 8 | 4 | 0x1000 | 0x200;
    // SAFETY: all buffers remain live for the synchronous dialog.
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        // SAFETY: immediately on the calling thread.
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(Vec::new()),
            0x3003 => Err(BIG_GROUP.into()), // FNERR_BUFFERTOOSMALL
            _ => Err("Не удалось открыть окно выбора файлов".into()),
        };
    }
    let paths = music_selection(&buf, dialog.offset as usize)?;
    checked_selection(paths, initial.as_deref(), false)
}

pub(super) fn music_drop(handle: Handle) -> Result<Vec<PathBuf>, String> {
    struct OwnedDrop(Handle);
    impl Drop for OwnedDrop {
        fn drop(&mut self) {
            // SAFETY: WM_DROPFILES transfers ownership exactly once.
            unsafe { DragFinish(self.0) }
        }
    }
    if handle == 0 {
        return Err(BAD_PATH.into());
    }
    let drop = OwnedDrop(handle);
    inspect_drop(drop.0)
}

/// Borrowed CF_HDROP/HDROP parser. The caller retains the medium and releases it exactly once.
pub(super) fn inspect_drop(handle: Handle) -> Result<Vec<PathBuf>, String> {
    if handle == 0 {
        return Err(BAD_PATH.into());
    }
    // SAFETY: query count and lengths on the live HDROP with no output buffer.
    let count = unsafe { DragQueryFileW(handle, u32::MAX, std::ptr::null_mut(), 0) };
    if count == 0 {
        return Err(BAD_PATH.into());
    }
    if count as usize > MUSIC_COUNT {
        return Err(BIG_GROUP.into());
    }
    let mut paths = Vec::with_capacity(count as usize);
    let mut remaining = MUSIC_UNITS;
    for i in 0..count {
        // SAFETY: i is within the reported list.
        let len = unsafe { DragQueryFileW(handle, i, std::ptr::null_mut(), 0) } as usize;
        if len > PATH_UNITS || len > remaining {
            return Err(BIG_GROUP.into());
        }
        remaining -= len;
        let mut buf = vec![u16::MAX; len + 1];
        // SAFETY: allocated the requested UTF-16 capacity including NUL.
        let read = unsafe { DragQueryFileW(handle, i, buf.as_mut_ptr(), buf.len() as u32) };
        if read as usize != len || buf[len] != 0 {
            return Err(BAD_PATH.into());
        }
        paths.push(music_path(&buf[..len])?);
    }
    Ok(paths)
}

pub(super) fn discard_drop(handle: Handle) {
    if handle != 0 {
        // SAFETY: WM_DROPFILES transfers this owned handle exactly once.
        unsafe { DragFinish(handle) }
    }
}

pub(super) fn dropped(handle: Handle) -> Result<Option<PathBuf>, String> {
    // SAFETY: WM_DROPFILES transfers the HDROP to the recipient. Query the
    // count and exact capacity first. Release the handle on every path.
    unsafe {
        let count = DragQueryFileW(handle, u32::MAX, std::ptr::null_mut(), 0);
        let n = if count == 1 {
            DragQueryFileW(handle, 0, std::ptr::null_mut(), 0)
        } else {
            0
        };
        let mut buffer = vec![0u16; n.min(32767) as usize + 1];
        let ok = n > 0 && n < 32768 && DragQueryFileW(handle, 0, buffer.as_mut_ptr(), n + 1) == n;
        DragFinish(handle);
        if !ok {
            return Err("Перетащите один файл нот, MIDI или проект Pianino".into());
        }
        Ok(Some(PathBuf::from(OsString::from_wide(
            &buffer[..n as usize],
        ))))
    }
}

pub(super) fn title(path: &Path, book: &crate::notes::Book) -> String {
    if book.is_home() {
        return "Нет открытой композиции".into();
    }
    if book.project.bytes() == include_bytes!("../../../../fixtures/neon-etude.mid") {
        "Фонари после дождя".into()
    } else {
        path.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
}

pub(super) fn destination(
    hwnd: Handle,
    ci: bool,
    e: &Editor,
    save_as: bool,
) -> Result<Option<PathBuf>, String> {
    if !save_as && let Some(p) = e.destination() {
        return Ok(Some(p.to_owned()));
    }
    let chosen = if ci {
        std::env::var_os(if save_as {
            "PIANINO_COPY_PROJECT"
        } else {
            "PIANINO_NEW_PROJECT"
        })
        .map(PathBuf::from)
    } else {
        pick(
            hwnd,
            if save_as {
                Dialog::SaveAs
            } else {
                Dialog::Create
            },
        )?
    };
    if let Some(path) = &chosen
        && path
            .try_exists()
            .map_err(|_| "Проверьте доступ к выбранной папке")?
    {
        return Err(
            "Файл уже существует. Выберите новое имя, чтобы сохранить обе композиции.".into(),
        );
    }
    Ok(chosen)
}

pub(super) fn restore_target(hwnd: Handle, ci: bool) -> Result<Option<PathBuf>, String> {
    if ci {
        Ok(std::env::var_os("PIANINO_RESTORE_PROJECT").map(PathBuf::from))
    } else {
        pick(hwnd, Dialog::SaveAs)
    }
}
// The bundled etude remains an explicit demo or training choice.
fn example(base: &Path) -> Result<(PathBuf, Book), String> {
    let home = base.join("neon-etude.mid");
    let book = Book::read(&home, include_bytes!("../../../../fixtures/neon-etude.mid"))?;
    Ok((home, book))
}

pub(super) fn empty(base: &Path) -> Result<(PathBuf, Book), String> {
    let path = base.join("untitled.mid");
    let book = Book::empty_home(&path)?;
    Ok((path, book))
}

pub(super) fn validate_startup(
    path: Option<&Path>,
    training: bool,
    new_score: bool,
    demo: bool,
) -> Result<(), String> {
    if (new_score && (path.is_some() || training || demo)) || (demo && path.is_some()) {
        return Err("Для новой партии не указывайте исходный файл или тренировку.".into());
    }
    Ok(())
}

pub(super) fn startup(
    path: Option<PathBuf>,
    base: &Path,
    training: bool,
    new_score: bool,
    demo: bool,
) -> Result<(PathBuf, Book), String> {
    validate_startup(path.as_deref(), training, new_score, demo)?;
    let Some(path) = path else {
        let (home, mut book) = if demo || training {
            example(base)?
        } else {
            empty(base)?
        };
        if new_score {
            book.begin_composition(Editor::blank())?;
        }
        return Ok((home, book));
    };
    // An explicit path is never silently replaced with the built-in demo.
    match source::read(&path)
        .map_err(|e| format!("Не удалось открыть композицию:\n{}\n{e}", path.display()))?
    {
        Input::Score(b) => Ok((path, *b)),
        Input::Draft(editor) => {
            if training {
                return Err(
                    "Сначала создайте партию из черновика, затем начните тренировку".into(),
                );
            }
            // A standalone draft cancels back to the empty studio.
            let (home, mut book) = empty(base)?;
            book.begin_composition(*editor)?;
            Ok((home, book))
        }
    }
}
enum Request {
    New,
    Browse,
    Drop(Handle),
    Selected(PathBuf),
}
pub(super) fn can_open_drop(app: &App) -> bool {
    ready_to_change(app).is_ok()
}
fn ready_to_change(app: &App) -> Result<(), String> {
    if app.preferences.is_some()
        || !source::available(app)
        || app.book.open
        || app.game.open
        || app.sound.open
        || app.midi.step != 0
        || app.practice.is_some()
        || app.calibration.active()
        || app.pressed.is_some()
        || app.player.read().0.busy()
    {
        return Err(
            "Для смены партии остановите воспроизведение и вернитесь в обычную студию".into(),
        );
    }
    if app.book.dirty() {
        return Err(
            "Остались правки. Откройте «Ноты», сохраните проект или отмените изменения.".into(),
        );
    }
    Ok(())
}
fn change(hwnd: Handle, app: &mut App, request: Request) -> Result<(), String> {
    // A drop transfers a handle, including when a dirty editor refuses it.
    let input = match &request {
        Request::Drop(handle) => dropped(*handle)?,
        Request::Selected(path) => Some(path.clone()),
        _ => None,
    };
    ready_to_change(app)?;
    let editor = match request {
        Request::New => Editor::blank(),
        _ => {
            let Some(path) = (match input {
                Some(p) => Some(p),
                None => {
                    // The native picker changes focus while this command owns
                    // App. Its nested callbacks cannot cancel a pending drag.
                    playback::cancel_scrub(hwnd, app);
                    pick(hwnd, Dialog::Open)?
                }
            }) else {
                return Ok(());
            };
            loading::document(hwnd, app, path)?;
            return Ok(());
        }
    };
    versions::protect(app, crate::recovery::Reason::Switch)?;
    app.loading.invalidate();
    app.book.begin_composition(editor)?;
    app.hud_error = None;
    app.hover = None;
    app.focus = None;
    sync_layer(hwnd, app);
    Ok(())
}

/// Saving under a different name keeps the player, practice, history
/// and current settings. Future exports follow the newly selected file.
pub(super) fn retarget(app: &mut App, path: PathBuf) {
    app.music_link = None;
    app.title = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    app.midi.path.clone_from(&path);
    app.game.base.clone_from(&path);
    app.sound.base = path;
}

pub(super) fn install(hwnd: Handle, app: &mut App, path: PathBuf, book: Book, take: source::Take) {
    install_with_title(hwnd, app, path, book, take, None);
}
fn install_with_title(
    hwnd: Handle,
    app: &mut App,
    path: PathBuf,
    book: Book,
    take: source::Take,
    name: Option<&str>,
) {
    let mut sound = sound::Panel::new(path.clone());
    sound.applied = app.sound.applied;
    // No fallible work below this line. The new song starts from Ready.
    app.loading.invalidate();
    app.music_link = None;
    app.title = name.map_or_else(|| title(&path, &book), str::to_owned);
    app.midi = rehearsal::Panel::new(path.clone(), app.ci);
    app.game = game::Panel::new(path);
    app.sound = sound;
    app.history.reset();
    app.book = book;
    app.pending = None;
    app.shifts = 0;
    app.hover = None;
    app.focus = None;
    app.hud_error = None;
    take.activate(app);
    refresh_view(hwnd, app, true);
    let event = pianino_neon::notifications::Event::new(
        pianino_neon::notifications::Category::LoadSelection,
        "Студия",
        format!("Загружена композиция · {}", app.title),
    );
    notice_bridge::emit(hwnd, app, event);
}

pub(super) fn request(hwnd: Handle, app: &mut App, drop: Option<Handle>) {
    attempt(hwnd, app, drop.map_or(Request::Browse, Request::Drop))
}
pub(super) fn drop_selected(hwnd: Handle, app: &mut App, path: PathBuf) {
    attempt(hwnd, app, Request::Selected(path));
}
pub(super) fn create(hwnd: Handle, app: &mut App) {
    attempt(hwnd, app, Request::New)
}
fn attempt(hwnd: Handle, app: &mut App, request: Request) {
    if let Err(e) = change(hwnd, app, request) {
        failed(hwnd, app, e);
    }
    invalidate(hwnd)
}
fn failed(hwnd: Handle, app: &mut App, e: String) {
    if app.ci {
        app.hud_error = Some(e)
    } else {
        notice_bridge::emit(
            hwnd,
            app,
            pianino_neon::notifications::Event::new(
                pianino_neon::notifications::Category::Errors,
                "Партия не открыта",
                &e,
            ),
        );
        // SAFETY: the message and title are NUL-terminated through the call.
        unsafe {
            MessageBoxW(
                hwnd,
                wide(&e).as_ptr(),
                wide("Партия не открыта").as_ptr(),
                0x30,
            );
        }
    }
}

// The probe accepts only a fixture number. No cross-process heap handle or
// path from a window message is ever dereferenced. Windows owns the parsing.
pub(super) fn local_drop(id: usize) -> Option<Handle> {
    if id == 5 {
        let path = PathBuf::from(std::env::var_os("PIANINO_NEW_PROJECT")?);
        return fixture(&format!("{}\0", path.to_str()?));
    }
    let dir = PathBuf::from(std::env::var_os("PIANINO_DROP_DIR")?);
    let files = ["Этюд 🎵.mid", "Партия 3.2.autoplay", "Ошибка.mid"];
    let names = match id {
        1..=3 => &files[id - 1..id],
        4 => &files[..2],
        6 => &["Моя папка 🎹", "Соло.mid"],
        7 => &["Ошибка в конце"],
        8 => &["Долгая проверка"],
        9 => &["Unsupported.example"],
        10 => &["Компактный.mid"],
        _ => return None,
    };
    let mut list = String::new();
    for name in names {
        list.push_str(dir.join(name).to_str()?);
        list.push('\0');
    }
    fixture(&list)
}

fn fixture(names: &str) -> Option<Handle> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> Handle;
        fn GlobalLock(h: Handle) -> *mut u8;
        fn GlobalUnlock(h: Handle) -> i32;
        fn GlobalFree(h: Handle) -> Handle;
    }
    let data = wide(names);
    let header = [20u32, 0, 0, 0, 1]; // DROPFILES, UTF-16 at byte 20.
    // SAFETY: the moveable memory block is held exclusively until
    // GlobalUnlock. Its sole owner after this function is dropped().
    unsafe {
        let h = GlobalAlloc(2, 20 + data.len() * 2);
        if h == 0 {
            return None;
        }
        let dst = GlobalLock(h);
        if dst.is_null() {
            GlobalFree(h);
            return None;
        }
        std::ptr::copy_nonoverlapping(header.as_ptr().cast::<u8>(), dst, 20);
        std::ptr::copy_nonoverlapping(data.as_ptr().cast::<u8>(), dst.add(20), data.len() * 2);
        GlobalUnlock(h);
        Some(h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn implicit_start_is_empty_and_demo_is_explicit() {
        let base = Path::new(r"C:\Pianino nonexistent test root\Program");
        let (home, book) = startup(None, base, false, false, false).unwrap();
        assert_eq!(home, base.join("untitled.mid"));
        assert!(book.is_home() && !book.open && !book.dirty());
        let (_, book) = startup(None, base, false, false, true).unwrap();
        assert!(!book.is_home());
        assert_eq!(
            book.project.bytes(),
            include_bytes!("../../../../fixtures/neon-etude.mid")
        );
        let (home, book) = startup(None, base, false, true, false).unwrap();
        assert_eq!(home, base.join("untitled.mid"));
        assert!(book.is_home() && book.open && book.text.as_ref().unwrap().independent());
        assert!(startup(None, base, true, true, false).is_err());
        assert!(startup(None, base, false, true, true).is_err());
        assert!(startup(Some(home), base, false, true, false).is_err());
    }

    #[test]
    fn fixture_scope_checks_every_parent_and_never_constrains_normal_sessions() {
        assert!(initial_directory(false).unwrap().is_none());
        let dir = std::env::current_dir().unwrap();
        let units = wide(dir.to_str().unwrap());
        let initial = Some(units.as_slice());
        let other = dir.parent().unwrap();
        let files = vec![dir.join("Ноты 🎹.txt"), dir.join("Соло.mid")];
        assert_eq!(
            checked_selection(files.clone(), initial, false).unwrap(),
            files
        );
        assert_eq!(
            checked_selection(vec![dir.clone()], initial, true).unwrap(),
            [dir.clone()]
        );
        assert!(
            checked_selection(Vec::new(), initial, false)
                .unwrap()
                .is_empty()
        );
        let mut outside = files;
        outside.push(other.join("Другая.mid"));
        assert!(checked_selection(outside.clone(), initial, false).is_err());
        assert!(checked_selection(vec![other.into()], initial, true).is_err());
        assert_eq!(
            checked_selection(outside.clone(), None, false).unwrap(),
            outside
        );
    }

    #[test]
    fn explorer_music_paths_use_utf16_offsets_and_keep_selection_order() {
        let dir = r"C:\Музыка 🎵\Ноты и эскизы";
        let first = "Тема 2 🎹.mid";
        let next = "Тема 1.autoplay";
        let offset = wide(dir).len();
        let single = wide(&format!("{dir}\\{first}"));
        assert_eq!(
            music_selection(&single, offset).unwrap(),
            [Path::new(dir).join(first)]
        );
        let many = wide(&format!("{dir}\0{first}\0{next}\0"));
        assert_eq!(
            music_selection(&many, offset).unwrap(),
            [Path::new(dir).join(first), Path::new(dir).join(next)]
        );
        let root = wide("D:\\\0a.txt\0b.txt\0");
        assert_eq!(
            music_selection(&root, 4).unwrap(),
            [Path::new(r"D:\a.txt"), Path::new(r"D:\b.txt")]
        );
    }

    #[test]
    fn malformed_explorer_group_never_returns_a_partial_selection() {
        for bad in ["..", ".", r"d:\x", r"sub\x", "../x", "b:stream", "\n", "x?"] {
            let group = wide(&format!("C:\\a\0ok.mid\0{bad}\0"));
            assert_eq!(music_selection(&group, 5), Err(BAD_PATH));
        }
        for bad in [
            r"x.mid",
            r"C:x.mid",
            r"\x.mid",
            r"C:\..\x.mid",
            r"\\host\dir\x",
        ] {
            assert_eq!(
                music_path(&bad.encode_utf16().collect::<Vec<_>>()),
                Err(BAD_PATH)
            );
        }
        let group = wide("C:\\a\0ok.mid\0");
        assert!(music_selection(&[], 0).is_err());
        assert!(music_selection(&group, 3).is_err());
        assert!(music_selection(&group[..group.len() - 1], 5).is_err());
        assert!(music_selection(&wide("C:\\a\0ok.mid\0\0extra\0"), 5).is_err());
        let mut invalid = wide("C:\\a\0x\0");
        invalid[5] = 0xd800;
        assert!(music_selection(&invalid, 5).is_err());
    }

    #[test]
    fn music_groups_bound_file_count_path_length_and_expanded_directories() {
        let group = wide(&format!("C:\\a\0{}", "x\0".repeat(MUSIC_COUNT)));
        assert_eq!(music_selection(&group, 5).unwrap().len(), MUSIC_COUNT);
        let group = wide(&format!("C:\\a\0{}", "x\0".repeat(MUSIC_COUNT + 1)));
        assert_eq!(music_selection(&group, 5), Err(BIG_GROUP));
        let name = "x".repeat(PATH_UNITS - 5);
        assert!(music_selection(&wide(&format!("C:\\a\0{name}\0")), 5).is_ok());
        assert_eq!(
            music_selection(&wide(&format!("C:\\a\0{name}x\0")), 5),
            Err(BIG_GROUP)
        );
        let dir = format!("C:\\{}", r"Папка\".repeat(250));
        let group = wide(&format!("{dir}\0{}", "x\0".repeat(1000)));
        assert_eq!(music_selection(&group, wide(&dir).len()), Err(BIG_GROUP));
    }

    #[test]
    fn library_drop_accepts_a_folder_and_mixed_paths_or_rejects_the_whole_list() {
        let dir = r"C:\Ноты и эскизы";
        let file = r"D:\Музыка\Песня 🎵.txt";
        let read = |names: &str| music_drop(fixture(names).unwrap());
        assert_eq!(read(&format!("{dir}\0")).unwrap(), [Path::new(dir)]);
        assert_eq!(
            read(&format!("{file}\0{dir}\0")).unwrap(),
            [Path::new(file), Path::new(dir)]
        );
        assert!(read(&format!("{file}\0relative.mid\0")).is_err());
        assert!(read(&"C:\\a\0".repeat(MUSIC_COUNT + 1)).is_err());
        assert!(read(&format!("C:\\{}\0", "x".repeat(PATH_UNITS))).is_err());
        assert!(music_drop(0).is_err());
    }

    #[test]
    fn windows_accepts_one_wide_path_even_with_spaces_and_rejects_two() {
        assert_eq!(
            size_of::<OpenFile>(),
            if cfg!(target_pointer_width = "64") {
                152
            } else {
                88
            }
        );
        let path = "C:\\Ноты и эскизы\\Песня 🎵.autoplay";
        let single = fixture(&format!("{path}\0"));
        assert_eq!(
            dropped(single.unwrap()).unwrap().unwrap(),
            PathBuf::from(path)
        );
        assert!(dropped(fixture("a.txt\0b.mid\0").unwrap()).is_err());
    }
}
