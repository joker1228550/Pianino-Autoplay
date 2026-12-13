//! Synchronous SSPI calls for a single outgoing Schannel stream.
//! The SDK owns the credential/context handles. All byte buffers are ours.
use super::{Error, ErrorKind, Result, invalid};
use std::{ffi::c_void, ptr::null_mut};

type Raw = *mut c_void;
type Handle = [usize; 2];
const INVALID: Handle = [usize::MAX; 2];

// ABI from sspi.h and schannel.h. No SSPI object crosses threads.
#[repr(C)]
#[derive(Default)]
struct Parameters {
    alpn_count: u32,
    alpn: Raw,
    disabled_protocols: u32,
    disabled_count: u32,
    disabled: Raw,
    flags: u32,
}
#[repr(C)]
#[derive(Default)]
struct Credentials {
    version: u32,
    format: u32,
    count: u32,
    certs: Raw,
    roots: Raw,
    mapper_count: u32,
    mappers: Raw,
    lifetime: u32,
    flags: u32,
    parameters_count: u32,
    parameters: *mut Parameters,
}
#[repr(C)]
#[derive(Default)]
struct Buffer {
    len: u32,
    kind: u32,
    ptr: *mut u8,
}
#[repr(C)]
struct Buffers {
    version: u32,
    count: u32,
    ptr: *mut Buffer,
}
#[repr(C)]
#[derive(Default)]
struct Sizes {
    header: u32,
    trailer: u32,
    maximum: u32,
    buffers: u32,
    block: u32,
}

// Windows x64 sizes checked against schannel.h and sspi.h.
#[cfg(target_pointer_width = "64")]
const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(size_of::<Handle>() == 16);
    assert!(size_of::<Buffer>() == 16 && offset_of!(Buffer, ptr) == 8);
    assert!(size_of::<Buffers>() == 16 && offset_of!(Buffers, ptr) == 8);
    assert!(size_of::<Sizes>() == 20);
    assert!(size_of::<Parameters>() == 40 && offset_of!(Parameters, disabled_protocols) == 16);
    assert!(size_of::<Credentials>() == 72 && offset_of!(Credentials, flags) == 52);
    assert!(offset_of!(Credentials, parameters) == 64);
};

#[link(name = "secur32")]
unsafe extern "system" {
    fn AcquireCredentialsHandleW(
        principal: *mut u16,
        provider: *mut u16,
        usage: u32,
        logon: Raw,
        config: *mut Credentials,
        get_key: Raw,
        key_arg: Raw,
        out: *mut Handle,
        expiry: Raw,
    ) -> u32;
    fn InitializeSecurityContextW(
        credentials: *mut Handle,
        old: *mut Handle,
        target: *mut u16,
        flags: u32,
        reserved: u32,
        repr: u32,
        input: *mut Buffers,
        reserved2: u32,
        context: *mut Handle,
        output: *mut Buffers,
        attributes: *mut u32,
        expiry: Raw,
    ) -> u32;
    fn QueryContextAttributesW(ctx: *mut Handle, attribute: u32, sizes: *mut Sizes) -> u32;
    fn EncryptMessage(ctx: *mut Handle, qop: u32, message: *mut Buffers, seq: u32) -> u32;
    fn DecryptMessage(ctx: *mut Handle, message: *mut Buffers, seq: u32, qop: *mut u32) -> u32;
    fn DeleteSecurityContext(ctx: *mut Handle) -> u32;
    fn FreeCredentialsHandle(cred: *mut Handle) -> u32;
}

const DATA: u32 = 1;
const TOKEN: u32 = 2;
const EXTRA: u32 = 5;
const TRAILER: u32 = 6;
const HEADER: u32 = 7;
const CONTINUE: u32 = 0x0009_0312;
const EXPIRED: u32 = 0x0009_0317;
const INCOMPLETE: u32 = 0x8009_0318;
const RENEGOTIATE: u32 = 0x0009_0321;
const CONFIDENTIAL: u32 = 0x10;
const RECORD_MAX: usize = 16 * 1024;
const TOKEN_MAX: usize = 64 * 1024;

impl Buffer {
    // Called only for owned, bounded record/handshake buffers.
    fn new(kind: u32, data: &mut [u8]) -> Self {
        Self {
            len: data.len() as u32,
            kind,
            ptr: data.as_mut_ptr(),
        }
    }

    // Resolve even Schannel's returned descriptors against the original slice.
    // Do not construct a new Rust slice from an unverified pointer.
    fn bytes<'a>(&self, storage: &'a [u8]) -> Result<&'a [u8]> {
        if self.len == 0 {
            return Ok(&[]);
        }
        let offset = self
            .ptr
            .addr()
            .checked_sub(storage.as_ptr().addr())
            .ok_or_else(invalid)?;
        storage
            .get(offset..)
            .and_then(|tail| tail.get(..self.len as usize))
            .ok_or_else(invalid)
    }
}

fn descriptor(data: &mut [Buffer]) -> Buffers {
    Buffers {
        version: 0,
        count: data.len() as u32,
        ptr: data.as_mut_ptr(),
    }
}

fn extra(buffers: &[Buffer], total: usize) -> Result<usize> {
    let count = buffers
        .iter()
        .find(|b| b.kind == EXTRA)
        .map_or(0, |b| b.len as usize);
    if count > total {
        return Err(invalid());
    }
    Ok(count)
}

fn success(status: u32) -> Result<()> {
    if status != 0 {
        return Err(Error::from_raw_os_error(status as i32));
    }
    Ok(())
}

pub(super) struct Session {
    credentials: Handle,
    context: Handle,
    name: Vec<u16>,
    sizes: Sizes,
}
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: this is the unique owner. Even a partial handshake can
        // allocate a context, which must be deleted before its credentials.
        unsafe {
            if self.context != INVALID {
                DeleteSecurityContext(&mut self.context);
            }
            if self.credentials != INVALID {
                FreeCredentialsHandle(&mut self.credentials);
            }
        }
    }
}

pub(super) struct Step {
    pub done: bool,
    pub extra: usize,
}
pub(super) enum Record {
    More,
    Eof,
    Ready { extra: usize, handshake: bool },
}

impl Session {
    pub fn new(host: &str) -> Result<Self> {
        if host.is_empty()
            || host.len() > 253
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        let mut provider: Vec<u16> = "Microsoft Unified Security Protocol Provider\0"
            .encode_utf16()
            .collect();
        // SCH_CREDENTIALS v5. Leave TLS 1.2+ subject to system policy.
        // Disable SSL 2, SSL 3, TLS 1.0 and TLS 1.1 client negotiation.
        let mut params = Parameters {
            disabled_protocols: 0x08 | 0x20 | 0x80 | 0x200,
            ..Parameters::default()
        };
        const NO_DEFAULT_CREDS: u32 = 0x10;
        const AUTO_CRED_VALIDATION: u32 = 0x20;
        const CACHE_ONLY_URL_RETRIEVAL: u32 = 0x8000;
        const STRONG_CRYPTO: u32 = 0x0040_0000;
        let mut config = Credentials {
            version: 5,
            flags: NO_DEFAULT_CREDS
                | AUTO_CRED_VALIDATION
                | CACHE_ONLY_URL_RETRIEVAL
                | STRONG_CRYPTO,
            parameters_count: 1,
            parameters: &mut params,
            ..Credentials::default()
        };
        let mut credentials = INVALID;
        // SAFETY: all parameters and the provider name live until return.
        // No certificate, private key callback or explicit user is supplied.
        success(unsafe {
            AcquireCredentialsHandleW(
                null_mut(),
                provider.as_mut_ptr(),
                2,
                null_mut(),
                &mut config,
                null_mut(),
                null_mut(),
                &mut credentials,
                null_mut(),
            )
        })?;
        Ok(Self {
            credentials,
            context: INVALID,
            name: host.encode_utf16().chain([0]).collect(),
            sizes: Sizes::default(),
        })
    }

    pub fn step(&mut self, input: &mut [u8], token: &mut Vec<u8>) -> Result<Option<Step>> {
        let first = self.context == INVALID;
        let mut incoming = [Buffer::new(TOKEN, input), Buffer::default()];
        let mut desc = descriptor(&mut incoming);
        token.resize(TOKEN_MAX, 0);
        let mut outgoing = [Buffer::new(TOKEN, token)];
        let mut attributes = 0u32;
        let ctx = &raw mut self.context;
        // ISC_REQ_STREAM, USE_SUPPLIED_CREDS, SEQUENCE_DETECT, REPLAY_DETECT.
        // The original DNS name supplies both SNI and certificate identity.
        const FLAGS: u32 = 0x8000 | 0x80 | 0x08 | 0x04 | CONFIDENTIAL;
        // SAFETY: only this thread uses these handles. SSPI permits in-place
        // context continuation. No input on first call, no allocated outputs.
        let status = unsafe {
            InitializeSecurityContextW(
                &mut self.credentials,
                if first { null_mut() } else { ctx },
                self.name.as_mut_ptr(),
                FLAGS,
                0,
                0,
                if first { null_mut() } else { &mut desc },
                0,
                ctx,
                &mut descriptor(&mut outgoing),
                &mut attributes,
                null_mut(),
            )
        };
        if status == INCOMPLETE && !first {
            return Ok(None);
        }
        if status != CONTINUE {
            success(status)?;
        }
        let value = outgoing[0].bytes(token)?;
        if !value.is_empty() && (outgoing[0].kind != TOKEN || value.as_ptr() != token.as_ptr()) {
            return Err(invalid());
        }
        token.truncate(value.len());
        if status == 0 {
            if attributes & CONFIDENTIAL == 0 {
                return Err(invalid());
            }
            // SAFETY: an established live Schannel context and the exact
            // SecPkgContext_StreamSizes object for SECPKG_ATTR_STREAM_SIZES.
            success(unsafe { QueryContextAttributesW(ctx, 4, &mut self.sizes) })?;
            if self.sizes.header > 4096 || self.sizes.trailer > 4096 || self.sizes.maximum == 0 {
                return Err(invalid());
            }
        }
        Ok(Some(Step {
            done: status == 0,
            extra: extra(&incoming, input.len())?,
        }))
    }

    pub fn seal(&mut self, data: &[u8]) -> Result<(usize, Vec<u8>)> {
        let sent = data.len().min(self.sizes.maximum as usize).min(RECORD_MAX);
        let mut frame = vec![0u8; self.sizes.header as usize + sent + self.sizes.trailer as usize];
        let (header, tail) = frame.split_at_mut(self.sizes.header as usize);
        let (payload, trailer) = tail.split_at_mut(sent);
        payload.copy_from_slice(&data[..sent]);
        let mut parts = [
            Buffer::new(HEADER, header),
            Buffer::new(DATA, payload),
            Buffer::new(TRAILER, trailer),
            Buffer::default(),
        ];
        // SAFETY: the three disjoint ranges have the negotiated sizes and
        // remain valid for the entire synchronous in-place operation.
        success(unsafe { EncryptMessage(&mut self.context, 0, &mut descriptor(&mut parts), 0) })?;
        let mut wire = Vec::with_capacity(frame.len());
        for part in &parts[..3] {
            wire.extend_from_slice(part.bytes(&frame)?);
        }
        if wire.len() <= sent {
            return Err(invalid());
        }
        Ok((sent, wire))
    }

    pub fn open(&mut self, input: &mut [u8], plain: &mut Vec<u8>) -> Result<Record> {
        let mut parts = [
            Buffer::new(DATA, input),
            Buffer::default(),
            Buffer::default(),
            Buffer::default(),
        ];
        // SAFETY: this is the sole user of the context. The encrypted bytes
        // remain writable and the four descriptors are valid until return.
        let status = unsafe {
            DecryptMessage(
                &mut self.context,
                &mut descriptor(&mut parts),
                0,
                null_mut(),
            )
        };
        match status {
            INCOMPLETE => return Ok(Record::More),
            EXPIRED => return Ok(Record::Eof),
            0 | RENEGOTIATE => (),
            _ => return Err(Error::from_raw_os_error(status as i32)),
        }
        let unused = extra(&parts, input.len())?;
        if unused == input.len() && status == 0 {
            return Err(invalid());
        }
        if let Some(data) = parts.iter().find(|b| b.kind == DATA && b.len > 0) {
            let bytes = data.bytes(&input[..input.len() - unused])?;
            if bytes.len() > RECORD_MAX {
                return Err(invalid());
            }
            plain.extend_from_slice(bytes);
        }
        Ok(Record::Ready {
            extra: unused,
            handshake: status == RENEGOTIATE,
        })
    }
}
