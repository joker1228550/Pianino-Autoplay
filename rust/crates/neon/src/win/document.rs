//! Open a single local score in a stopped studio. No file associations or
//! changes to the current directory. Dropping a file and Ctrl+O both use
//! the same transaction, with the active player intact on a failed import.
use super::*;
use crate::notes::{
    Book,
    writing::{Editor, Input},
};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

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
    // SAFETY: called once on the newly created studio window.
    unsafe { DragAcceptFiles(hwnd, 1) }
}

enum Dialog {
    Open,
    Create,
    SaveAs,
}

fn pick(hwnd: Handle, mode: Dialog) -> Result<Option<PathBuf>, String> {
    let (filter, title) = match mode {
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
    let extension = wide("pianino");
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
    // Keep CWD and the recent-file list unchanged. A new name is
    // reserved on publish, so never promise an overwrite in the dialog.
    dialog.flags = 0x80000 | 0x02000000 | 0x800 | 8 | 4;
    let ok = match mode {
        Dialog::Open => {
            dialog.flags |= 0x1000;
            // SAFETY: live buffers with capacities in UTF-16 units.
            unsafe { GetOpenFileNameW(&mut dialog) }
        }
        Dialog::Create | Dialog::SaveAs => {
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
        return Err("Не удалось открыть окно выбора партии".into());
    }
    let len = buf
        .iter()
        .position(|&c| c == 0)
        .ok_or("Слишком длинный путь к файлу")?;
    Ok(Some(PathBuf::from(OsString::from_wide(&buf[..len]))))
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
pub(super) fn startup(
    path: PathBuf,
    base: &Path,
    training: bool,
) -> Result<(PathBuf, Book), String> {
    match source::read(&path)? {
        Input::Score(b) => Ok((path, *b)),
        Input::Draft(editor) => {
            if training {
                return Err(
                    "Сначала создайте партию из черновика, затем начните тренировку".into(),
                );
            }
            // Esc goes back to the ordinary startup score. The example is
            // never stored in the draft or given the draft's output paths.
            let home = base.join("neon-etude.mid");
            let mut book =
                Book::read(&home, include_bytes!("../../../../fixtures/neon-etude.mid"))?;
            book.begin_composition(*editor)?;
            Ok((home, book))
        }
    }
}
enum Request {
    New,
    Browse,
    Drop(Handle),
}
fn change(hwnd: Handle, app: &mut App, request: Request) -> Result<(), String> {
    // A drop transfers a handle, including when a dirty editor refuses it.
    let input = match request {
        Request::Drop(handle) => dropped(handle)?,
        _ => None,
    };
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
    let editor = match request {
        Request::New => Editor::blank(),
        _ => {
            let Some(path) = (match input {
                Some(p) => Some(p),
                None => pick(hwnd, Dialog::Open)?,
            }) else {
                return Ok(());
            };
            match source::read(&path)? {
                Input::Score(book) => {
                    let take = source::Take::for_document(app, &book.project)?;
                    versions::protect(app, crate::recovery::Reason::Switch)?;
                    install(hwnd, app, path, *book, take);
                    return Ok(());
                }
                Input::Draft(editor) => *editor,
            }
        }
    };
    versions::protect(app, crate::recovery::Reason::Switch)?;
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
    let mut sound = sound::Panel::new(path.clone());
    sound.applied = app.sound.applied;
    // No fallible work below this line. The new song starts from Ready.
    app.title = title(&path, &book);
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
}

pub(super) fn request(hwnd: Handle, app: &mut App, drop: Option<Handle>) {
    attempt(hwnd, app, drop.map_or(Request::Browse, Request::Drop))
}
pub(super) fn create(hwnd: Handle, app: &mut App) {
    attempt(hwnd, app, Request::New)
}
fn attempt(hwnd: Handle, app: &mut App, request: Request) {
    if let Err(e) = change(hwnd, app, request) {
        if app.ci {
            app.hud_error = Some(e)
        } else {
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
    invalidate(hwnd)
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
