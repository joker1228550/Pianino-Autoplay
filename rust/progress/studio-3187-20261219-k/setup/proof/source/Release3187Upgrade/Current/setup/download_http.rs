//! Synchronous WinHTTP is confined to the owned download worker process.
//! Cancellation closes its Windows Job, never a handle pending on another
//! thread. Handles here are closed only after the synchronous call returns.
//! https://learn.microsoft.com/windows/win32/winhttp/concurrency-in-winhttp
//! https://learn.microsoft.com/windows/win32/winhttp/option-flags
use super::{
    archive::bad,
    download_policy::{self, Url},
};
use std::{
    ffi::c_void,
    fs::File,
    io::{self, Seek, SeekFrom, Write},
    ptr::{null, null_mut},
};

type Handle = *mut c_void;

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> Handle;
    fn WinHttpSetTimeouts(
        session: Handle,
        resolve: i32,
        connect: i32,
        send: i32,
        receive: i32,
    ) -> i32;
    fn WinHttpConnect(session: Handle, server: *const u16, port: u16, reserved: u32) -> Handle;
    fn WinHttpOpenRequest(
        connection: Handle,
        verb: *const u16,
        path: *const u16,
        version: *const u16,
        referer: *const u16,
        accepts: *const *const u16,
        flags: u32,
    ) -> Handle;
    fn WinHttpSetOption(handle: Handle, option: u32, value: *const c_void, length: u32) -> i32;
    fn WinHttpSendRequest(
        request: Handle,
        headers: *const u16,
        count: u32,
        body: *const c_void,
        bytes: u32,
        total: u32,
        context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(request: Handle, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        request: Handle,
        level: u32,
        name: *const u16,
        buffer: *mut c_void,
        length: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpReadData(request: Handle, buffer: *mut c_void, count: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(handle: Handle) -> i32;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[derive(Debug)]
struct Retryable(io::Error);
impl std::fmt::Display for Retryable {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(out)
    }
}
impl std::error::Error for Retryable {}

fn interrupted(error: io::Error) -> io::Error {
    io::Error::other(Retryable(error))
}

pub fn retryable(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|inner| inner.is::<Retryable>())
}

fn transport(ok: i32) -> io::Result<()> {
    check(ok).map_err(|error| {
        // Bounded manual retries for timeout/name/connect/connection failures.
        // Certificate, HTTP policy and malformed responses remain refusals.
        if matches!(error.raw_os_error(), Some(12002 | 12007 | 12029 | 12030)) {
            interrupted(error)
        } else {
            error
        }
    })
}

struct Internet(Handle);
impl Internet {
    fn new(handle: Handle) -> io::Result<Self> {
        if handle.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(handle))
        }
    }
    fn option(&self, flag: u32, value: u32) -> io::Result<()> {
        // SAFETY: one live synchronous handle and a DWORD copied before return.
        check(unsafe { WinHttpSetOption(self.0, flag, (&value as *const u32).cast(), 4) })
    }
}
impl Drop for Internet {
    fn drop(&mut self) {
        // SAFETY: no request is pending when a synchronous call has returned.
        // Parent cancellation kills the worker Job instead of racing this Drop.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

pub struct Client {
    connection: Internet,
    _session: Internet,
}
impl Client {
    pub fn open(url: &Url) -> io::Result<Self> {
        // Direct transport: no WPAD/PAC execution, implicit proxy credentials,
        // or browser cookies. TLS validation remains the WinHTTP default.
        // SAFETY: local NUL-terminated buffers; handles are immediately owned.
        let session = Internet::new(unsafe {
            WinHttpOpen(
                wide("PianinoStudio/3.18.7 SignedPackage").as_ptr(),
                1,
                null(),
                null(),
                0,
            )
        })?;
        check(unsafe { WinHttpSetTimeouts(session.0, 5_000, 5_000, 8_000, 8_000) })?;
        let connection = Internet::new(unsafe {
            WinHttpConnect(session.0, wide(&url.host).as_ptr(), url.port, 0)
        })?;
        Ok(Self {
            connection,
            _session: session,
        })
    }

    pub fn get(
        &self,
        url: &Url,
        suffix: &str,
        maximum: u64,
        exact: Option<u64>,
        out: &mut File,
        progress: impl FnMut(u64, u64) -> io::Result<()>,
    ) -> io::Result<()> {
        self.request(url, suffix, maximum, exact, None, out, progress)
    }

    pub fn archive(
        &self,
        url: &Url,
        signed: u64,
        offset: u64,
        out: &mut File,
        progress: impl FnMut(u64, u64) -> io::Result<()>,
    ) -> io::Result<()> {
        if !(1..=download_policy::MAX_PACKAGE).contains(&signed) || offset >= signed {
            return Err(bad("Недопустимая граница получения ZIP."));
        }
        self.request(url, "", signed, None, Some((signed, offset)), out, progress)
    }

    fn request(
        &self,
        url: &Url,
        suffix: &str,
        maximum: u64,
        exact: Option<u64>,
        archive: Option<(u64, u64)>,
        out: &mut File,
        mut progress: impl FnMut(u64, u64) -> io::Result<()>,
    ) -> io::Result<()> {
        let target = format!("{}{suffix}", url.path);
        // SAFETY: fixed GET, no caller-supplied headers/body/credentials. All
        // strings live for the calls; request is destroyed before connection.
        let request = Internet::new(unsafe {
            WinHttpOpenRequest(
                self.connection.0,
                wide("GET").as_ptr(),
                wide(&target).as_ptr(),
                null(),
                null(),
                null(),
                if url.secure { 0x0080_0000 } else { 0 },
            )
        })?;
        // WINHTTP_OPTION_DISABLE_FEATURE: cookies | redirects | auth | keepalive.
        request.option(63, 1 | 2 | 4 | 8)?;
        // WINHTTP_OPTION_AUTOLOGON_POLICY / WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH.
        request.option(77, 2)?;
        // WINHTTP_OPTION_MAX_RESPONSE_HEADER_SIZE. No insecure TLS options.
        request.option(91, download_policy::MAX_HEADERS as u32)?;
        let headers = wide(&match archive {
            Some((_, offset)) if offset > 0 => {
                format!("Accept-Encoding: identity\r\nRange: bytes={offset}-\r\n")
            }
            _ => "Accept-Encoding: identity\r\n".into(),
        });
        transport(unsafe {
            WinHttpSendRequest(
                request.0,
                headers.as_ptr(),
                (headers.len() - 1) as u32,
                null(),
                0,
                0,
                0,
            )
        })?;
        transport(unsafe { WinHttpReceiveResponse(request.0, null_mut()) })?;
        let (mut status, mut length) = (0_u32, 4_u32);
        // WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER.
        check(unsafe {
            WinHttpQueryHeaders(
                request.0,
                19 | 0x2000_0000,
                null(),
                (&mut status as *mut u32).cast(),
                &mut length,
                null_mut(),
            )
        })?;
        if length != 4 || (status != 200 && !(status == 206 && archive.is_some())) {
            return Err(bad(format!(
                "Сервер вернул HTTP {status}; нужны прямой ответ 200 и отдельное новое подтверждение источника."
            )));
        }
        let mut raw = vec![0_u16; download_policy::MAX_HEADERS + 1];
        let mut bytes = (raw.len() * 2) as u32;
        // WINHTTP_QUERY_RAW_HEADERS_CRLF. A single fixed buffer avoids trusting
        // a server-controlled allocation size returned by a probing request.
        check(unsafe {
            WinHttpQueryHeaders(
                request.0,
                22,
                null(),
                raw.as_mut_ptr().cast(),
                &mut bytes,
                null_mut(),
            )
        })?;
        if bytes as usize > raw.len() * 2 || bytes % 2 != 0 {
            return Err(bad("Некорректный размер заголовков."));
        }
        let end = raw
            .iter()
            .position(|&n| n == 0)
            .ok_or_else(|| bad("Нет конца заголовков."))?;
        let headers =
            String::from_utf16(&raw[..end]).map_err(|_| bad("Повреждённые заголовки."))?;
        let (offset, total, complete) = match archive {
            Some((signed, previous)) => {
                let (offset, body) =
                    download_policy::archive_body(&headers, status, signed, previous)
                        .map_err(bad)?;
                // The inherited exclusive object was created by this wizard.
                // A valid 200 response to Range starts over, never concatenates.
                if offset == 0 {
                    out.set_len(0)?;
                }
                out.seek(SeekFrom::Start(offset))?;
                (offset, body, signed)
            }
            None => {
                let total =
                    download_policy::content_length(&headers, maximum, exact).map_err(bad)?;
                (0, total, total)
            }
        };
        let mut buffer = [0_u8; 64 * 1024];
        let mut received = 0_u64;
        progress(offset, complete)?;
        loop {
            let mut count = 0;
            transport(unsafe {
                WinHttpReadData(
                    request.0,
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    &mut count,
                )
            })?;
            if count as usize > buffer.len() || received + u64::from(count) > total {
                return Err(bad("Ответ превышает разрешённый размер."));
            }
            if count == 0 {
                break;
            }
            out.write_all(&buffer[..count as usize])?;
            received += u64::from(count);
            progress(offset + received, complete)?;
        }
        if received != total {
            return Err(interrupted(bad(
                "Соединение оборвалось до получения полного файла.",
            )));
        }
        out.sync_all()
    }
}
