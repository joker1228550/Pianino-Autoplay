//! Use Windows' own folder chooser, scoped to the studio's UI thread.
//! Only filesystem folders are accepted. Files are scanned by music::prepare.
use super::{Handle, PathBuf, music_path, wide};
use std::{ffi::c_void, ptr::null_mut};

type Raw = *mut c_void;
#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
const UNAVAILABLE: &str = "Не удалось открыть окно выбора папки";
const NO_FOLDER: &str = "Не удалось получить путь к папке. Выберите локальную папку.";
const CANCELLED: i32 = 0x800704c7u32 as i32; // HRESULT_FROM_WIN32(ERROR_CANCELLED)
const OPTIONS: u32 = 0x20 | 0x40 | 8 | 0x800 | 0x02000000;
// FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR |
// FOS_PATHMUSTEXIST | FOS_DONTADDTORECENT

// SDK shobjidl.h. uuid.lib exports static data, not DLL imports.
const OPEN_CLASS: Guid = Guid(
    0xdc1c5a9c,
    0xe88a,
    0x4dde,
    [0xa5, 0xa1, 0x60, 0xf8, 0x2a, 0x20, 0xae, 0xf7],
);
const OPEN_IID: Guid = Guid(
    0xd57c7288,
    0xd4ad,
    0x4768,
    [0xbe, 0x02, 0x9d, 0x96, 0x95, 0x32, 0xd9, 0x60],
);
const ITEM_IID: Guid = Guid(
    0x43826d1e,
    0xe718,
    0x42ee,
    [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe],
);

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: Raw, flags: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(
        class: *const Guid,
        outer: Raw,
        context: u32,
        iid: *const Guid,
        out: *mut Raw,
    ) -> i32;
    fn CoTaskMemFree(block: Raw);
}
#[link(name = "shell32")]
unsafe extern "system" {
    fn SHCreateItemFromParsingName(
        name: *const u16,
        bind: Raw,
        iid: *const Guid,
        out: *mut Raw,
    ) -> i32;
}

// Prefixes from shobjidl.h. Pointer-sized fields skip unused method slots.
#[repr(C)]
struct Unknown {
    _query_and_addref: [usize; 2],
    release: unsafe extern "system" fn(Raw) -> u32,
}
#[repr(C)]
struct Dialog {
    _base: Unknown,
    show: unsafe extern "system" fn(Raw, Handle) -> i32,
    _types_and_events: [usize; 5],
    set_options: unsafe extern "system" fn(Raw, u32) -> i32,
    get_options: unsafe extern "system" fn(Raw, *mut u32) -> i32,
    _default_folder: usize,
    set_folder: unsafe extern "system" fn(Raw, Raw) -> i32,
    _selection_and_name: [usize; 4],
    set_title: unsafe extern "system" fn(Raw, *const u16) -> i32,
    _labels: [usize; 2],
    get_result: unsafe extern "system" fn(Raw, *mut Raw) -> i32,
}
#[repr(C)]
struct Item {
    _base: Unknown,
    _bind_and_parent: [usize; 2],
    get_display_name: unsafe extern "system" fn(Raw, u32, *mut *mut u16) -> i32,
}

struct Apartment(std::marker::PhantomData<Raw>);
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: one successful CoInitializeEx on this thread, including S_FALSE.
        unsafe { CoUninitialize() }
    }
}

struct Object<T>(*mut *const T);
impl<T> Object<T> {
    fn raw(&self) -> Raw {
        self.0.cast()
    }
    fn methods(&self) -> &T {
        // SAFETY: callers construct only non-null references of the matching
        // COM interface type, which owns a live, immutable vtable.
        unsafe { &**self.0 }
    }
}
impl<T> Drop for Object<T> {
    fn drop(&mut self) {
        // SAFETY: each successful COM out parameter transfers one reference.
        // These objects stay local and are dropped before the apartment.
        unsafe {
            ((**self.0.cast::<*const Unknown>()).release)(self.raw());
        }
    }
}

fn shell_item(initial: &[u16]) -> Result<Object<Item>, String> {
    let mut folder = null_mut();
    // SAFETY: initial is a live, NUL-terminated UTF-16 shell path.
    if initial.last() != Some(&0)
        || unsafe {
            SHCreateItemFromParsingName(initial.as_ptr(), null_mut(), &ITEM_IID, &mut folder)
        } < 0
        || folder.is_null()
    {
        return Err(NO_FOLDER.into());
    }
    Ok(Object(folder.cast()))
}

fn selected_path(item: Object<Item>) -> Result<PathBuf, String> {
    const FILE_SYSTEM_PATH: u32 = 0x80058000;
    let mut path = null_mut();
    // SAFETY: IFileDialog::GetResult returned this IShellItem. On success
    // its display name is a NUL-terminated CoTaskMem allocation.
    unsafe {
        let methods = item.methods();
        if (methods.get_display_name)(item.raw(), FILE_SYSTEM_PATH, &mut path) < 0 || path.is_null()
        {
            return Err(NO_FOLDER.into());
        }
        let mut len = 0;
        while len <= super::PATH_UNITS && *path.add(len) != 0 {
            len += 1;
        }
        let result = music_path(std::slice::from_raw_parts(path, len));
        CoTaskMemFree(path.cast());
        result.map_err(String::from)
    }
}

fn apartment() -> Result<Apartment, String> {
    // SAFETY: UI thread only. Incompatible apartments are left untouched.
    if unsafe { CoInitializeEx(null_mut(), 2) } < 0 {
        return Err(UNAVAILABLE.into());
    }
    Ok(Apartment(std::marker::PhantomData))
}

fn chooser(initial: Option<&[u16]>) -> Result<Object<Dialog>, String> {
    let mut dialog = null_mut();
    // SAFETY: request IFileOpenDialog from the in-process shell server.
    if unsafe { CoCreateInstance(&OPEN_CLASS, null_mut(), 1, &OPEN_IID, &mut dialog) } < 0
        || dialog.is_null()
    {
        return Err(UNAVAILABLE.into());
    }
    let dialog = Object::<Dialog>(dialog.cast());
    let title = wide("Моя музыка · добавить папку");
    // SAFETY: these methods use a live IFileOpenDialog and a stack out
    // parameter. SetTitle copies the UTF-16 name before returning.
    unsafe {
        let methods = dialog.methods();
        let mut flags = 0;
        if (methods.get_options)(dialog.raw(), &mut flags) < 0
            || (methods.set_options)(dialog.raw(), flags | OPTIONS) < 0
            || (methods.set_title)(dialog.raw(), title.as_ptr()) < 0
        {
            return Err(UNAVAILABLE.into());
        }
        if let Some(path) = initial {
            let folder = shell_item(path)?;
            if (methods.set_folder)(dialog.raw(), folder.raw()) < 0 {
                return Err(NO_FOLDER.into());
            }
        }
    }
    Ok(dialog)
}

pub(super) fn pick(hwnd: Handle, initial: Option<&[u16]>) -> Result<Vec<PathBuf>, String> {
    let _apartment = apartment()?;
    let dialog = chooser(initial)?;
    // SAFETY: the modal call uses the owning window on this UI thread.
    // GetResult returns an owned IShellItem only after a successful Show.
    unsafe {
        let methods = dialog.methods();
        match (methods.show)(dialog.raw(), hwnd) {
            CANCELLED => return Ok(Vec::new()),
            0 => (),
            _ => return Err(UNAVAILABLE.into()),
        }
        let mut item = null_mut();
        if (methods.get_result)(dialog.raw(), &mut item) < 0 || item.is_null() {
            return Err(NO_FOLDER.into());
        }
        Ok(vec![selected_path(Object(item.cast()))?])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_chooser_preserves_unicode_and_requests_a_real_directory() {
        // Use a private STA, independent of the test harness and audio thread.
        std::thread::spawn(|| {
            let root = std::env::temp_dir().join(format!("Ноты 🎹 {}", std::process::id()));
            std::fs::create_dir(&root).unwrap();
            let initial = wide(root.to_str().unwrap());
            {
                let _apartment = apartment().unwrap();
                let _second = apartment().unwrap();
                let item = shell_item(&initial).unwrap();
                assert_eq!(
                    selected_path(item).unwrap().canonicalize().unwrap(),
                    root.canonicalize().unwrap()
                );
                let dialog = chooser(Some(&initial)).unwrap();
                let mut flags = 0;
                // SAFETY: live dialog and a writable DWORD on the current STA.
                assert_eq!(
                    unsafe { (dialog.methods().get_options)(dialog.raw(), &mut flags) },
                    0
                );
                assert_eq!(flags & OPTIONS, OPTIONS);
                assert!(shell_item(&initial[..initial.len() - 1]).is_err());
            }
            std::fs::remove_dir(root).unwrap();
        })
        .join()
        .unwrap();
    }
}
