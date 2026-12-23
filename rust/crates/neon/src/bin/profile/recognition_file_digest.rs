//! Bounded recognition-file digests. The portable project implementation
//! remains the oracle, and all manifest/signature digests remain unchanged.
//! The Windows companion may use the operating system's SHA-256 provider
//! for large file streams. No third-party runtime or persistent handle.
use pianino_midi::project_file::Sha256;
use std::{
    io::{self, Read},
    sync::atomic::{AtomicBool, Ordering},
};

const BULK_MIN: u64 = 1024 * 1024;

enum Backend {
    Portable(Sha256),
    #[cfg(windows)]
    System(windows::Hash),
}

pub(super) struct FileDigest {
    backend: Backend,
    length: u64,
}

impl FileDigest {
    pub(super) fn new(expected: u64) -> Self {
        #[cfg(windows)]
        if expected >= BULK_MIN
            && let Ok(hash) = windows::Hash::new()
        {
            return Self {
                backend: Backend::System(hash),
                length: 0,
            };
        }
        // Only initialization can fall back. Never replace a partially
        // updated hash with a new backend or emit a partial digest.
        let _ = expected >= BULK_MIN;
        Self {
            backend: Backend::Portable(Sha256::new()),
            length: 0,
        }
    }

    pub(super) fn update(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.length = self
            .length
            .checked_add(bytes.len() as u64)
            .filter(|&n| n <= u64::MAX / 8)
            .ok_or(io::ErrorKind::InvalidData)?;
        match &mut self.backend {
            Backend::Portable(hash) => hash.update(bytes),
            #[cfg(windows)]
            Backend::System(hash) => hash.update(bytes),
        }
    }

    pub(super) fn finish(self) -> io::Result<[u8; 32]> {
        match self.backend {
            Backend::Portable(hash) => Ok(hash.finish()),
            #[cfg(windows)]
            Backend::System(hash) => hash.finish(),
        }
    }
}

/// Reusable SHA-256 owner for one verified image. Native failures are
/// terminal for this owner; only initial provider admission may fall back.
pub(super) struct BlockDigest {
    #[cfg(windows)]
    native: Option<windows::Hash>,
    #[cfg(windows)]
    failed: bool,
}

impl BlockDigest {
    pub(super) fn new(expected: u64) -> Self {
        #[cfg(windows)]
        if expected >= BULK_MIN
            && let Ok(native) = windows::Hash::new_reusable()
        {
            return Self {
                native: Some(native),
                failed: false,
            };
        }
        let _ = expected;
        Self::portable()
    }

    pub(super) fn portable() -> Self {
        Self {
            #[cfg(windows)]
            native: None,
            #[cfg(windows)]
            failed: false,
        }
    }

    pub(super) fn digest(&mut self, bytes: &[u8]) -> io::Result<[u8; 32]> {
        #[cfg(windows)]
        {
            if self.failed {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if let Some(native) = &mut self.native {
                let result = native
                    .update(bytes)
                    .and_then(|()| native.finish_in_place());
                self.failed = result.is_err();
                return result;
            }
        }
        Ok(pianino_midi::project_file::sha256(bytes))
    }

    #[cfg(all(windows, test))]
    pub(super) fn uses_system(&self) -> bool {
        self.native.is_some()
    }
}

pub(super) fn digest_reader(
    mut input: impl Read,
    expected: u64,
    stop: &AtomicBool,
) -> io::Result<[u8; 32]> {
    let mut hash = FileDigest::new(expected);
    let mut left = expected;
    let mut scratch = [0u8; 64 * 1024];
    while left != 0 {
        if stop.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let count = left.min(scratch.len() as u64) as usize;
        input.read_exact(&mut scratch[..count])?;
        hash.update(&scratch[..count])?;
        left -= count as u64;
    }
    if input.read(&mut scratch[..1])? != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if stop.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    hash.finish()
}

#[cfg(windows)]
mod windows {
    use std::{ffi::c_void, io, ptr::null_mut};

    type Handle = *mut c_void;
    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptOpenAlgorithmProvider(
            handle: *mut Handle,
            algorithm: *const u16,
            implementation: *const u16,
            flags: u32,
        ) -> i32;
        fn BCryptCloseAlgorithmProvider(handle: Handle, flags: u32) -> i32;
        fn BCryptCreateHash(
            algorithm: Handle,
            hash: *mut Handle,
            object: *mut u8,
            object_size: u32,
            secret: *const u8,
            secret_size: u32,
            flags: u32,
        ) -> i32;
        fn BCryptHashData(hash: Handle, input: *const u8, size: u32, flags: u32) -> i32;
        fn BCryptFinishHash(hash: Handle, output: *mut u8, size: u32, flags: u32) -> i32;
        fn BCryptDestroyHash(hash: Handle) -> i32;
    }

    fn status(value: i32) -> io::Result<()> {
        if value >= 0 {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "Windows SHA-256: NTSTATUS {value:#010x}"
            )))
        }
    }

    pub(super) struct Hash {
        algorithm: Handle,
        hash: Handle,
    }

    impl Hash {
        pub(super) fn new() -> io::Result<Self> {
            Self::open(0)
        }

        pub(super) fn new_reusable() -> io::Result<Self> {
            // BCRYPT_HASH_REUSABLE_FLAG (Windows 8+).
            Self::open(0x20)
        }

        fn open(flags: u32) -> io::Result<Self> {
            const SHA256: [u16; 7] = [83, 72, 65, 50, 53, 54, 0];
            let mut result = Self {
                algorithm: null_mut(),
                hash: null_mut(),
            };
            // SAFETY: documented CNG SHA256 identifier. CNG allocates
            // the hash object itself (supported since Windows 7). Both
            // successful handles are exclusively owned by this value.
            unsafe {
                status(BCryptOpenAlgorithmProvider(
                    &mut result.algorithm,
                    SHA256.as_ptr(),
                    std::ptr::null(),
                    flags,
                ))?;
                if result.algorithm.is_null() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                status(BCryptCreateHash(
                    result.algorithm,
                    &mut result.hash,
                    null_mut(),
                    0,
                    std::ptr::null(),
                    0,
                    flags,
                ))?;
            }
            if result.hash.is_null() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(result)
        }

        pub(super) fn update(&mut self, bytes: &[u8]) -> io::Result<()> {
            for part in bytes.chunks(1024 * 1024) {
                // SAFETY: CNG borrows a live immutable byte buffer only
                // for this synchronous call; lengths are bounded to u32.
                status(unsafe { BCryptHashData(self.hash, part.as_ptr(), part.len() as u32, 0) })?;
            }
            Ok(())
        }

        pub(super) fn finish(mut self) -> io::Result<[u8; 32]> {
            self.finish_in_place()
        }

        pub(super) fn finish_in_place(&mut self) -> io::Result<[u8; 32]> {
            let mut output = [0u8; 32];
            // SAFETY: SHA256 has a fixed 32-byte output. The owning
            // hash and algorithm remain alive until after this call.
            status(unsafe { BCryptFinishHash(self.hash, output.as_mut_ptr(), 32, 0) })?;
            Ok(output)
        }
    }

    impl Drop for Hash {
        fn drop(&mut self) {
            // SAFETY: the only owner releases the hash before its
            // algorithm, also after partial initialization or failure.
            unsafe {
                if !self.hash.is_null() {
                    BCryptDestroyHash(self.hash);
                }
                if !self.algorithm.is_null() {
                    BCryptCloseAlgorithmProvider(self.algorithm, 0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_midi::project_file::sha256;

    #[test]
    fn bounded_file_digest_matches_portable_at_every_boundary() {
        let bytes: Vec<_> = (0..2_097_217).map(|i| (i % 251) as u8).collect();
        let stop = AtomicBool::new(false);
        for size in [0, 1, 55, 56, 63, 64, 65, 65535, 65536, 65537, bytes.len()] {
            let data = &bytes[..size];
            assert_eq!(
                digest_reader(data, size as u64, &stop).unwrap(),
                sha256(data)
            );
            assert!(digest_reader(data, size as u64 + 1, &stop).is_err());
            if size != 0 {
                assert!(digest_reader(data, size as u64 - 1, &stop).is_err());
            }
        }
        assert!(digest_reader(&bytes[..], bytes.len() as u64, &AtomicBool::new(true)).is_err());
    }

    #[test]
    fn reusable_block_digest_is_independent_across_lengths_and_content() {
        let mut candidate = BlockDigest::new(16 * 1024 * 1024);
        #[cfg(windows)]
        assert!(candidate.uses_system(), "native reusable CNG required on Windows CI");
        let mut portable = BlockDigest::portable();
        let mut data = vec![0u8; 65_537];
        let mut state = 0x3b27a139u32;
        for i in 0..257 {
            for b in &mut data {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                *b = (state >> 24) as u8;
            }
            let n = [0, 1, 55, 56, 63, 64, 65, 65535, 65536, 65537][i % 10];
            let expected = sha256(&data[..n]);
            assert_eq!(candidate.digest(&data[..n]).unwrap(), expected);
            assert_eq!(portable.digest(&data[..n]).unwrap(), expected);
            assert_eq!(candidate.digest(b"abc").unwrap(), sha256(b"abc"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn actual_system_sha256_known_vectors_and_incremental_boundaries() {
        // Do not let a fallback satisfy this actual backend test.
        let expected = [
            0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae,
            0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61,
            0xf2, 0x00, 0x15, 0xad,
        ];
        let mut system = windows::Hash::new().unwrap();
        system.update(b"a").unwrap();
        system.update(&[]).unwrap();
        system.update(b"bc").unwrap();
        assert_eq!(system.finish().unwrap(), expected);
        let bytes: Vec<_> = (0..1_048_641).map(|i| (i % 251) as u8).collect();
        for chunk in [1, 63, 64, 65, 65537, 1048576] {
            let mut system = windows::Hash::new().unwrap();
            for block in bytes.chunks(chunk) {
                system.update(block).unwrap();
            }
            assert_eq!(system.finish().unwrap(), sha256(&bytes));
        }
        assert!(matches!(
            FileDigest::new(bytes.len() as u64).backend,
            Backend::System(_)
        ));
        // Repeated initialization/destruction, including unfinished
        // contexts. No global provider or retained raw handle.
        for _ in 0..128 {
            let mut system = windows::Hash::new().unwrap();
            system.update(b"abandoned").unwrap();
        }
    }
}
