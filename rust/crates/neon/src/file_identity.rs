//! Stable identity of a retained filesystem object. Keep the Win32 ABI
//! declaration shared by the audio diagnostic and durable metadata owners.
use std::{fs::File, io};

#[cfg(windows)]
fn information(file: &File) -> io::Result<[u32; 13]> {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(handle: *mut std::ffi::c_void, info: *mut u32) -> i32;
    }
    let mut info = [0; 13];
    // BY_HANDLE_FILE_INFORMATION is thirteen DWORDs. This signature also
    // matches the profile binary's included guard implementation.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(info)
    }
}

/// Number of directory links to the retained object, not a later path lookup.
pub fn link_count(file: &File) -> io::Result<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(file.metadata()?.nlink())
    }
    #[cfg(windows)]
    {
        Ok(u64::from(information(file)?[10]))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = file;
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Full object identity used by destructive local-file operations. In
/// particular, a ReFS file ID must not be truncated to the legacy 64 bits.
pub fn object_id(file: &File) -> io::Result<[u64; 3]> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetFileInformationByHandleEx(
                file: *mut std::ffi::c_void,
                class: i32,
                info: *mut std::ffi::c_void,
                size: u32,
            ) -> i32;
        }
        // FILE_ID_INFO: a volume serial number followed by FILE_ID_128.
        let mut info = [0_u64; 3];
        if unsafe {
            GetFileInformationByHandleEx(file.as_raw_handle(), 18, info.as_mut_ptr().cast(), 24)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if info[1..] == [0, 0] || info[1..] == [u64::MAX, u64::MAX] {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "no stable file ID",
            ));
        }
        Ok(info)
    }
    #[cfg(not(windows))]
    {
        identity(file).map(|[volume, file]| [volume, file, 0])
    }
}

pub fn identity(file: &File) -> io::Result<[u64; 2]> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata()?;
        Ok([meta.dev(), meta.ino()])
    }
    #[cfg(windows)]
    {
        let info = information(file)?;
        Ok([
            u64::from(info[7]),
            (u64::from(info[11]) << 32) | u64::from(info[12]),
        ])
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = file;
        Err(io::ErrorKind::Unsupported.into())
    }
}

// Compare the actual objects, not their canonical spelling, size or
// timestamps. Windows has no stable Rust MetadataExt file-index accessor;
// open a short-lived read handle with the same no-write/no-delete share
// contract. A leaf reparse point is refused when the caller requests it.
// The returned handle stays alive through the caller's metadata checks.
#[cfg(windows)]
pub(crate) fn reopen_same(
    file: &File,
    path: &std::path::Path,
    no_follow: bool,
) -> io::Result<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

    let mut options = File::options();
    options.read(true).share_mode(1);
    if no_follow {
        options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let current = options.open(path)?;
    let metadata = current.metadata()?;
    let expected = identity(file)?;
    if !metadata.is_file()
        || no_follow && metadata.file_attributes() & 0x400 != 0
        || expected[1] == 0
        || identity(&current)? != expected
    {
        return Err(io::Error::other("source file identity changed"));
    }
    Ok(current)
}
