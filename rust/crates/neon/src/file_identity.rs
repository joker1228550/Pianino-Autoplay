//! Stable identity of a retained filesystem object. Keep the Win32 ABI
//! declaration shared by the audio diagnostic and durable metadata owners.
use std::{fs::File, io};

pub(crate) fn identity(file: &File) -> io::Result<[u64; 2]> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata()?;
        Ok([meta.dev(), meta.ino()])
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        #[repr(C)]
        #[derive(Default)]
        struct Info {
            attributes: u32,
            creation: [u32; 2],
            access: [u32; 2],
            write: [u32; 2],
            volume: u32,
            size: [u32; 2],
            links: u32,
            index: [u32; 2],
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            // The profile binary's directory/cleanup guards use the same
            // thirteen-DWORD SDK output. Keep one compatible FFI signature
            // when this helper is also included by its bundle module.
            fn GetFileInformationByHandle(handle: *mut std::ffi::c_void, info: *mut u32) -> i32;
        }
        let mut info = Info::default();
        // SAFETY: live retained file handle and correctly sized SDK struct.
        if unsafe {
            GetFileInformationByHandle(file.as_raw_handle(), (&mut info as *mut Info).cast())
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok([
            u64::from(info.volume),
            (u64::from(info.index[0]) << 32) | u64::from(info.index[1]),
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
