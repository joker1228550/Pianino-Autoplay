//! A partial is one CREATE_NEW, exclusive file object retained by the wizard.
//! Workers inherit a duplicate; retry never reopens or appends through a path.
//! https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfileinformationbyhandle
//! https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew
use super::{archive::bad, download_policy::MAX_PACKAGE};
use std::{
    ffi::{OsString, c_void},
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    os::windows::{
        ffi::OsStringExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Path, PathBuf},
};

#[repr(C)]
#[derive(Default)]
struct Information {
    attributes: u32,
    creation: [u32; 2],
    access: [u32; 2],
    write: [u32; 2],
    volume: u32,
    size_high: u32,
    size_low: u32,
    links: u32,
    index_high: u32,
    index_low: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFileType(handle: *mut c_void) -> u32;
    fn GetFileInformationByHandle(handle: *mut c_void, data: *mut Information) -> i32;
    fn GetFinalPathNameByHandleW(handle: *mut c_void, path: *mut u16, size: u32, flags: u32)
    -> u32;
    fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
}

fn information(handle: *mut c_void, expected: &Path) -> io::Result<Information> {
    let mut info = Information::default();
    // SAFETY: Win32 validates the opaque handle before writing this fixed ABI.
    if handle.is_null()
        || handle as isize == -1
        || unsafe { GetFileType(handle) } != 1
        || unsafe { GetFileInformationByHandle(handle, &mut info) } == 0
    {
        return Err(bad("Нет удерживаемого обычного файла получения."));
    }
    if info.attributes & (0x10 | 0x400) != 0
        || info.links != 1
        || (u64::from(info.size_high) << 32 | u64::from(info.size_low)) > MAX_PACKAGE
    {
        return Err(bad("Тип, ссылки или размер частичного файла изменились."));
    }
    let mut path = vec![0_u16; 32_768];
    // SAFETY: bounded writable UTF-16 buffer; normalized DOS path, no probe allocation.
    let size =
        unsafe { GetFinalPathNameByHandleW(handle, path.as_mut_ptr(), path.len() as u32, 0) };
    if size == 0
        || size as usize >= path.len()
        || PathBuf::from(OsString::from_wide(&path[..size as usize])) != expected
    {
        return Err(bad(
            "Удерживаемый файл не принадлежит этому временному каталогу.",
        ));
    }
    Ok(info)
}

pub struct PartialFile {
    file: File,
    path: PathBuf,
    identity: (u32, u32, u32),
}

impl PartialFile {
    pub fn create(path: &Path) -> io::Result<Self> {
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(0x0020_0000)
            .open(path)?;
        Self::checked(file, path)
    }

    pub fn inherited(value: &str, path: &Path) -> io::Result<Self> {
        let number = value
            .parse::<usize>()
            .map_err(|_| bad("Неверный handle получателя."))?;
        if number.to_string() != value {
            return Err(bad("Неоднозначный handle получателя."));
        }
        let raw = number as *mut c_void;
        information(raw, path)?;
        // SAFETY: the parent explicitly transferred this valid, unique duplicate
        // through HANDLE_LIST. It is not a path reopen and is owned only here.
        let file = unsafe { File::from_raw_handle(raw) };
        // Never allow a later child to inherit the worker's duplicate implicitly.
        if unsafe { SetHandleInformation(file.as_raw_handle(), 1, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Self::checked(file, path)
    }

    fn checked(file: File, path: &Path) -> io::Result<Self> {
        let info = information(file.as_raw_handle(), path)?;
        Ok(Self {
            file,
            path: path.into(),
            identity: (info.volume, info.index_high, info.index_low),
        })
    }

    pub fn length(&self) -> io::Result<u64> {
        let info = information(self.file.as_raw_handle(), &self.path)?;
        if self.identity != (info.volume, info.index_high, info.index_low) {
            return Err(bad("Изменился удерживаемый файловый объект."));
        }
        Ok(u64::from(info.size_high) << 32 | u64::from(info.size_low))
    }

    pub fn handle(&self) -> &File {
        &self.file
    }

    pub fn writer(&mut self) -> io::Result<&mut File> {
        self.length()?;
        Ok(&mut self.file)
    }

    pub fn prefix(&mut self) -> io::Result<bool> {
        let length = self.length()?;
        if length == 0 {
            return Ok(false);
        }
        let mut prefix = [0_u8; 4];
        let count = length.min(4) as usize;
        self.file.seek(SeekFrom::Start(0))?;
        self.file.read_exact(&mut prefix[..count])?;
        Ok(prefix[..count] == b"PK\x03\x04"[..count])
    }

    pub fn read(&mut self, expected: u64) -> io::Result<Vec<u8>> {
        if self.length()? != expected {
            return Err(bad("Изменился размер удерживаемого файла."));
        }
        let mut raw = Vec::new();
        raw.try_reserve_exact(expected as usize)
            .map_err(|_| bad("Недостаточно памяти для проверки полученного ZIP."))?;
        self.file.seek(SeekFrom::Start(0))?;
        (&mut self.file).take(expected + 1).read_to_end(&mut raw)?;
        if raw.len() as u64 != expected || self.length()? != expected {
            return Err(bad("Изменился частичный файл при проверке."));
        }
        Ok(raw)
    }
}
