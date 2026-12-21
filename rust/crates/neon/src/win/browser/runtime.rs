//! Installed-runtime discovery and the pinned, application-local loader.
//! No installer, browser executable path, profile import or environment mutation.
use super::{
    com,
    ffi::{self, Guid, Hr, Raw, Unknown},
};
use crate::catalog::SourceId;
use pianino_midi::project_file::sha256;
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    io::Read,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf, Prefix},
    ptr::null_mut,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
};

const LOADER_SHA256: &str = "aab9cedc175f7c4173a864e4d8b5708ccde7a2bd5fd07ea7365e85944e6aaff3";
const LOADER_LIMIT: usize = 2 * 1024 * 1024;
const PROFILE_ERROR: &str =
    "Не удалось открыть отдельный профиль сайта. Выберите обычную доступную папку Studio.";

struct Sta {
    thread: u32,
}
impl Drop for Sta {
    fn drop(&mut self) {
        debug_assert_eq!(self.thread, unsafe { ffi::GetCurrentThreadId() });
        unsafe { ffi::CoUninitialize() };
    }
}
/// Keep one guard through the owning UI message loop. Pending COM handlers also
/// keep a reference, so closing a window cannot tear down their apartment early.
#[derive(Clone)]
pub struct Apartment(Rc<Sta>);
impl Apartment {
    pub fn enter() -> Result<Self, String> {
        com::checked(
            unsafe { ffi::CoInitializeEx(null_mut(), 2) },
            "Для браузера требуется STA-поток Windows",
        )?;
        Ok(Self(Rc::new(Sta {
            thread: unsafe { ffi::GetCurrentThreadId() },
        })))
    }
    pub(super) fn check(&self) -> bool {
        self.0.thread == unsafe { ffi::GetCurrentThreadId() }
    }
}

pub(super) type CreateEnvironment =
    unsafe extern "system" fn(*const u16, *const u16, Raw, Raw) -> Hr;
type AvailableVersion = unsafe extern "system" fn(*const u16, Raw, *mut *mut u16) -> Hr;

pub(super) struct Runtime {
    module: usize,
    _loader_file: File,
    pub apartment: Apartment,
    pub create: CreateEnvironment,
    pub options: Options,
    pub version: String,
    pub profile: PathBuf,
    _directories: Vec<File>,
}
impl Runtime {
    pub fn load(provider: SourceId, profile_root: &Path) -> Result<Rc<Self>, String> {
        for name in [
            "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
            "WEBVIEW2_USER_DATA_FOLDER",
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "WEBVIEW2_RELEASE_CHANNELS",
            "WEBVIEW2_CHANNEL_SEARCH_KIND",
            "WEBVIEW2_RELEASE_CHANNEL_PREFERENCE",
        ] {
            if std::env::var_os(name).is_some_and(|v| !v.is_empty()) {
                return Err("Параметры среды переопределяют изолированный WebView2. Встроенный сайт не запущен; доступен внешний браузер.".into());
            }
        }
        super::startup_mark("sta_begin");
        let apartment = Apartment::enter()?;
        super::startup_mark("sta_end");
        let loader = std::env::current_exe()
            .map_err(|_| "Не удалось найти папку приложения.")?
            .parent()
            .ok_or("Не удалось найти папку приложения.")?
            .join("WebView2Loader.dll");
        super::startup_mark("loader_read_begin");
        let mut file = OpenOptions::new().read(true).share_mode(1).open(&loader)
            .map_err(|_| "В поставке отсутствует WebView2Loader.dll. Переустановите полный Portable; автоматической установки браузера нет.")?;
        let meta = file
            .metadata()
            .map_err(|_| "Не удалось проверить WebView2Loader.dll.")?;
        if !meta.is_file()
            || meta.file_attributes() & 0x400 != 0
            || meta.len() > LOADER_LIMIT as u64
        {
            return Err("WebView2Loader.dll не соответствует закреплённой поставке.".into());
        }
        let mut bytes = Vec::new();
        file.by_ref()
            .take(LOADER_LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Не удалось прочитать WebView2Loader.dll.")?;
        let hash = sha256(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        if hash != LOADER_SHA256 {
            return Err(
                "SHA-256 WebView2Loader.dll не соответствует закреплённой поставке.".into(),
            );
        }
        super::startup_mark("loader_read_end");
        super::startup_mark("loader_load_begin");
        let module =
            unsafe { ffi::LoadLibraryExW(path_wide(&loader)?.as_ptr(), 0, 0x100 | 0x1000) };
        if module == 0 {
            return Err("Windows не смогла загрузить x64 WebView2Loader.dll.".into());
        }
        let load = || -> Result<(CreateEnvironment, AvailableVersion), String> {
            let create = unsafe {
                ffi::GetProcAddress(
                    module,
                    c"CreateCoreWebView2EnvironmentWithOptions".as_ptr().cast(),
                )
            };
            let version = unsafe {
                ffi::GetProcAddress(
                    module,
                    c"GetAvailableCoreWebView2BrowserVersionStringWithOptions"
                        .as_ptr()
                        .cast(),
                )
            };
            if create.is_null() || version.is_null() {
                return Err("WebView2Loader.dll не содержит требуемых точек входа.".into());
            }
            Ok(unsafe {
                (
                    std::mem::transmute::<Raw, CreateEnvironment>(create),
                    std::mem::transmute::<Raw, AvailableVersion>(version),
                )
            })
        };
        let (create, available) = match load() {
            Ok(value) => value,
            Err(error) => {
                unsafe { ffi::FreeLibrary(module) };
                return Err(error);
            }
        };
        super::startup_mark("loader_load_end");
        let options = Options::new();
        super::startup_mark("version_begin");
        let version = match com::string(128, |out| unsafe {
            available(std::ptr::null(), options.raw(), out)
        }) {
            Ok(version) if stable_version(&version) => version,
            _ => {
                unsafe { ffi::FreeLibrary(module) };
                return Err("Установленный Microsoft WebView2 Runtime не найден. Автоматическая установка отключена; страницу можно открыть во внешнем браузере.".into());
            }
        };
        super::startup_mark("version_end");
        super::startup_mark("profile_begin");
        let (profile, directories) = match profile(provider, profile_root) {
            Ok(value) => value,
            Err(error) => {
                unsafe { ffi::FreeLibrary(module) };
                return Err(error);
            }
        };
        super::startup_mark("profile_end");
        Ok(Rc::new(Self {
            module,
            _loader_file: file,
            apartment,
            create,
            options,
            version,
            profile,
            _directories: directories,
        }))
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe { ffi::FreeLibrary(self.module) };
    }
}

pub(super) fn stable_version(value: &str) -> bool {
    let parts: Vec<_> = value.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|part| {
            !part.is_empty() && part.len() <= 10 && part.bytes().all(|b| b.is_ascii_digit())
        })
}
pub(super) fn path_wide(path: &Path) -> Result<Vec<u16>, String> {
    let mut units: Vec<_> = path.as_os_str().encode_wide().collect();
    if units.is_empty() || units.len() > 30_000 || units.contains(&0) {
        return Err(PROFILE_ERROR.into());
    }
    units.push(0);
    Ok(units)
}
pub(super) fn same_profile(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => {
            let fold = |unit: u16| match unit {
                0x41..=0x5a => unit + 0x20,
                _ => unit,
            };
            a.as_os_str()
                .encode_wide()
                .map(fold)
                .eq(b.as_os_str().encode_wide().map(fold))
        }
        _ => false,
    }
}

/// Canonical paths remain the identity check, but Chromium's Windows cookie
/// database rejects '?' in a path when it opens with an exclusive file lock.
/// Rust canonicalize() adds the verbatim namespace prefix, even to short paths.
/// Convert only representable disk/UNC prefixes; never rewrite path contents or
/// turn an arbitrary device/volume namespace into a different directory.
pub(super) fn sdk_profile_path(canonical: &Path) -> Result<PathBuf, String> {
    let mut parts = canonical.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(PROFILE_ERROR.into());
    };
    let mut path = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => {
            PathBuf::from(format!("{}:\\", char::from(drive)))
        }
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            let mut root = OsString::from(r"\\");
            root.push(server);
            root.push(r"\");
            root.push(share);
            root.push(r"\");
            PathBuf::from(root)
        }
        _ => return Err(PROFILE_ERROR.into()),
    };
    if parts.next() != Some(Component::RootDir) {
        return Err(PROFILE_ERROR.into());
    }
    for part in parts {
        match part {
            Component::Normal(name) => path.push(name),
            _ => return Err(PROFILE_ERROR.into()),
        }
    }
    if !path.is_absolute()
        || path
            .as_os_str()
            .encode_wide()
            .any(|unit| unit == b'?' as u16)
    {
        return Err(PROFILE_ERROR.into());
    }
    Ok(path)
}

/// A metadata-only FILE_READ_ATTRIBUTES open does not participate in Windows
/// share-access checks. Include FILE_LIST_DIRECTORY so omitting SHARE_DELETE
/// really denies rename/replacement, including an already-open DELETE handle.
/// READ/WRITE sharing still permits the Runtime to maintain files inside it.
pub(super) fn pin_directory(path: &Path) -> Result<File, String> {
    let handle = OpenOptions::new()
        .access_mode(0x1 | 0x80) // FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES
        .share_mode(3) // FILE_SHARE_READ | FILE_SHARE_WRITE, no SHARE_DELETE
        .custom_flags(0x02000000 | 0x00200000)
        .open(path)
        .map_err(|error| {
            format!(
                "{PROFILE_ERROR} Не удалось закрепить каталог (Windows {}).",
                error.raw_os_error().unwrap_or(0)
            )
        })?;
    let meta = handle.metadata().map_err(|_| PROFILE_ERROR)?;
    if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
        return Err(PROFILE_ERROR.into());
    }
    Ok(handle)
}

fn profile(provider: SourceId, root: &Path) -> Result<(PathBuf, Vec<File>), String> {
    let name = match provider {
        SourceId::OnlineSequencer => "online-sequencer",
        SourceId::VirtualPiano => "virtual-piano",
        _ => return Err("Для этого каталога встроенный сайт недоступен.".into()),
    };
    if !root.is_absolute() {
        return Err(PROFILE_ERROR.into());
    }
    let mut directories = Vec::new();
    let mut path = root.to_owned();
    for segment in [None, Some(OsStr::new("Browser")), Some(OsStr::new(name))] {
        if let Some(segment) = segment {
            path.push(segment);
            match fs::create_dir(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err(PROFILE_ERROR.into()),
            }
        }
        directories.push(pin_directory(&path)?);
    }
    let canonical = fs::canonicalize(path).map_err(|_| PROFILE_ERROR)?;
    let sdk_path = sdk_profile_path(&canonical)?;
    // Ordinary Win32 spelling can normalize names such as a trailing dot.
    // Accept it only when it still resolves to the guarded canonical folder.
    if !same_profile(&canonical, &sdk_path) {
        return Err(PROFILE_ERROR.into());
    }
    Ok((sdk_path, directories))
}

// A minimal implementation of SDK environment options and Options7. The
// loader chooses only installed Stable Runtime; never Beta/Dev/Canary fallback.
#[repr(C)]
struct Face {
    table: *const Unknown,
    owner: *mut OptionObject,
}
#[repr(C)]
struct OptionObject {
    base: Face,
    channels: Face,
    refs: AtomicU32,
}
pub(super) struct Options(*mut OptionObject);
#[repr(C)]
struct OptionMethods {
    base: Unknown,
    get_args: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
    put_args: unsafe extern "system" fn(Raw, *const u16) -> Hr,
    get_language: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
    put_language: unsafe extern "system" fn(Raw, *const u16) -> Hr,
    get_target: unsafe extern "system" fn(Raw, *mut *mut u16) -> Hr,
    put_target: unsafe extern "system" fn(Raw, *const u16) -> Hr,
    get_sso: unsafe extern "system" fn(Raw, *mut i32) -> Hr,
    put_sso: unsafe extern "system" fn(Raw, i32) -> Hr,
}
#[repr(C)]
struct ChannelMethods {
    base: Unknown,
    get_search: unsafe extern "system" fn(Raw, *mut i32) -> Hr,
    put_search: unsafe extern "system" fn(Raw, i32) -> Hr,
    get_channels: unsafe extern "system" fn(Raw, *mut i32) -> Hr,
    put_channels: unsafe extern "system" fn(Raw, i32) -> Hr,
}
unsafe fn object(raw: Raw) -> *mut OptionObject {
    unsafe { (*raw.cast::<Face>()).owner }
}
unsafe extern "system" fn option_query(raw: Raw, iid: *const Guid, out: *mut Raw) -> Hr {
    if iid.is_null() || out.is_null() {
        return ffi::E_POINTER;
    }
    unsafe {
        *out = null_mut();
        let owner = object(raw);
        if *iid == ffi::UNKNOWN || *iid == ffi::OPTIONS {
            *out = (&mut (*owner).base as *mut Face).cast();
        } else if *iid == ffi::OPTIONS7 {
            *out = (&mut (*owner).channels as *mut Face).cast();
        } else {
            return ffi::E_NOINTERFACE;
        }
        option_add(raw);
    }
    ffi::S_OK
}
unsafe extern "system" fn option_add(raw: Raw) -> u32 {
    unsafe { (*object(raw)).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}
unsafe extern "system" fn option_release(raw: Raw) -> u32 {
    let owner = unsafe { object(raw) };
    let count = unsafe { (*owner).refs.fetch_sub(1, Ordering::AcqRel) - 1 };
    if count == 0 {
        unsafe { drop(Box::from_raw(owner)) };
    }
    count
}
unsafe extern "system" fn empty(_: Raw, out: *mut *mut u16) -> Hr {
    com::return_string("", out)
}
unsafe extern "system" fn target(_: Raw, out: *mut *mut u16) -> Hr {
    com::return_string("109.0.1518.0", out)
}
unsafe extern "system" fn immutable(_: Raw, _: *const u16) -> Hr {
    0x80004001u32 as i32
}
unsafe extern "system" fn zero(_: Raw, out: *mut i32) -> Hr {
    if out.is_null() {
        return ffi::E_POINTER;
    }
    unsafe { *out = 0 };
    ffi::S_OK
}
unsafe extern "system" fn one(_: Raw, out: *mut i32) -> Hr {
    if out.is_null() {
        return ffi::E_POINTER;
    }
    unsafe { *out = 1 };
    ffi::S_OK
}
unsafe extern "system" fn set_zero(_: Raw, value: i32) -> Hr {
    if value == 0 {
        ffi::S_OK
    } else {
        0x80070057u32 as i32
    }
}
unsafe extern "system" fn set_one(_: Raw, value: i32) -> Hr {
    if value == 1 {
        ffi::S_OK
    } else {
        0x80070057u32 as i32
    }
}
const fn option_unknown() -> Unknown {
    Unknown {
        query: option_query,
        add_ref: option_add,
        release: option_release,
    }
}
static OPTION_METHODS: OptionMethods = OptionMethods {
    base: option_unknown(),
    get_args: empty,
    put_args: immutable,
    get_language: empty,
    put_language: immutable,
    get_target: target,
    put_target: immutable,
    get_sso: zero,
    put_sso: set_zero,
};
static CHANNEL_METHODS: ChannelMethods = ChannelMethods {
    base: option_unknown(),
    get_search: zero,
    put_search: set_zero,
    get_channels: one,
    put_channels: set_one,
};
impl Options {
    fn new() -> Self {
        let raw = Box::into_raw(Box::new(OptionObject {
            base: Face {
                table: &OPTION_METHODS.base,
                owner: null_mut(),
            },
            channels: Face {
                table: &CHANNEL_METHODS.base,
                owner: null_mut(),
            },
            refs: AtomicU32::new(1),
        }));
        unsafe {
            (*raw).base.owner = raw;
            (*raw).channels.owner = raw;
        }
        Self(raw)
    }
    pub fn raw(&self) -> Raw {
        self.0.cast()
    }
}
impl Drop for Options {
    fn drop(&mut self) {
        unsafe { option_release(self.raw()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStringExt;

    #[test]
    fn sdk_profile_path_preserves_unicode_disk_and_unc_names_without_verbatim_prefix() {
        for (source, expected) in [
            (
                r"\\?\C:\Профиль\𝄞\Browser\online-sequencer",
                r"C:\Профиль\𝄞\Browser\online-sequencer",
            ),
            (
                r"C:\Профиль\Browser\virtual-piano",
                r"C:\Профиль\Browser\virtual-piano",
            ),
            (
                r"\\?\UNC\сервер\общая\Профиль\Browser\online-sequencer",
                r"\\сервер\общая\Профиль\Browser\online-sequencer",
            ),
            (
                r"\\server\share\Browser\virtual-piano",
                r"\\server\share\Browser\virtual-piano",
            ),
        ] {
            let path = sdk_profile_path(Path::new(source)).unwrap();
            assert_eq!(path, Path::new(expected));
            assert!(
                matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::UNC(_, _)))
            );
        }
        // Windows names can contain unpaired UTF-16 surrogates. The namespace
        // conversion must preserve those code units rather than substitute U+FFFD.
        let mut units = r"\\?\C:\Profile\".encode_utf16().collect::<Vec<_>>();
        units.push(0xd800);
        units.extend(r"\Browser\online-sequencer".encode_utf16());
        let source = PathBuf::from(OsString::from_wide(&units));
        let actual = sdk_profile_path(&source).unwrap();
        assert_eq!(
            actual.as_os_str().encode_wide().collect::<Vec<_>>(),
            units[4..]
        );
    }

    #[test]
    fn sdk_profile_path_rejects_relative_device_and_nonrepresentable_namespaces() {
        for source in [
            r"Browser\online-sequencer",
            r"C:Browser\online-sequencer",
            r"\Browser\online-sequencer",
            r"\\.\C:\Browser\online-sequencer",
            r"\\?\Volume{00000000-0000-0000-0000-000000000001}\Browser\online-sequencer",
            r"\\?\GLOBALROOT\Device\HarddiskVolume1\Browser\online-sequencer",
            r"\\?\C:\Profile\..\Browser\online-sequencer",
            r"\\?\C:\Profile?other\Browser\online-sequencer",
        ] {
            assert!(sdk_profile_path(Path::new(source)).is_err(), "{source}");
        }
    }

    #[test]
    fn option_interfaces_keep_one_unknown_identity_and_stable_only_ownership() {
        let options = Options::new();
        let base = unsafe { com::Com::<OptionMethods>::retain(options.raw()) }.unwrap();
        let channels = base.query::<ChannelMethods>(&ffi::OPTIONS7).unwrap();
        assert_ne!(base.raw(), channels.raw());
        let identity = channels.query::<Unknown>(&ffi::UNKNOWN).unwrap();
        assert_eq!(identity.raw(), base.raw());
        assert!(channels.query::<Unknown>(&ffi::WEBVIEW2).is_none());
        assert_eq!(unsafe { (*options.0).refs.load(Ordering::Relaxed) }, 4);

        let mut value = -1;
        assert_eq!(
            unsafe { (channels.table().get_search)(channels.raw(), &mut value) },
            ffi::S_OK
        );
        assert_eq!(value, 0); // COREWEBVIEW2_CHANNEL_SEARCH_KIND_MOST_STABLE
        assert_eq!(
            unsafe { (channels.table().get_channels)(channels.raw(), &mut value) },
            ffi::S_OK
        );
        assert_eq!(value, 1); // COREWEBVIEW2_RELEASE_CHANNELS_STABLE only
        assert!(unsafe { (channels.table().put_channels)(channels.raw(), 15) } < 0);
        assert_eq!(
            unsafe { (channels.table().get_channels)(channels.raw(), &mut value) },
            ffi::S_OK
        );
        assert_eq!(value, 1);
        assert_eq!(
            unsafe { (base.table().get_sso)(base.raw(), &mut value) },
            ffi::S_OK
        );
        assert_eq!(value, 0);
        let target = com::string(128, |out| unsafe {
            (base.table().get_target)(base.raw(), out)
        })
        .unwrap();
        assert!(stable_version(&target));

        drop(identity);
        drop(channels);
        drop(base);
        assert_eq!(unsafe { (*options.0).refs.load(Ordering::Relaxed) }, 1);
    }
}
