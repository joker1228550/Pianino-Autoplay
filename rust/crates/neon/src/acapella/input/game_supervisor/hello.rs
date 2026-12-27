use super::{
    Error, LaunchGeneration, Mapping,
    protocol::{Descriptor, TargetIdentity},
};
use std::{
    ffi::OsString,
    io::Read,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
};

const FIXED: usize = 320;
const MAX_ROOT: usize = 32_767;
const MAX_HELLO: usize = FIXED + MAX_ROOT * 2;

pub(super) struct Hello {
    pub descriptor: Descriptor,
    pub parent: u64,
    pub target: u64,
    pub cancel: u64,
    pub progress: u64,
    pub parent_pid: u32,
    pub root: PathBuf,
}

impl Hello {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let root: Vec<_> = self.root.as_os_str().encode_wide().collect();
        if !self.root.is_absolute() || root.is_empty() || root.len() > MAX_ROOT || root.contains(&0)
        {
            return Err(Error::Frame);
        }
        self.validate_handles()?;
        let mut body = vec![0; FIXED];
        for (at, value) in [
            (0, self.descriptor.generation.id()),
            (8, self.parent),
            (16, self.target),
            (24, self.cancel),
            (32, self.progress),
            (40, self.descriptor.target.window_id()),
        ] {
            body[at..at + 8].copy_from_slice(&value.to_le_bytes());
        }
        body[48..52].copy_from_slice(&self.descriptor.target.process_id().to_le_bytes());
        body[52..56].copy_from_slice(&self.descriptor.target.thread_id().to_le_bytes());
        body[56..60].copy_from_slice(&self.parent_pid.to_le_bytes());
        body[60..64].copy_from_slice(&(root.len() as u32).to_le_bytes());
        body[64..320].copy_from_slice(&self.descriptor.mapping.0);
        for unit in root {
            body.extend(unit.to_le_bytes());
        }
        let mut bytes = b"G9H1".to_vec();
        bytes.extend((body.len() as u32).to_le_bytes());
        bytes.extend(body);
        Ok(bytes)
    }

    fn validate_handles(&self) -> Result<(), Error> {
        let handles = [self.parent, self.target, self.cancel, self.progress];
        if self.parent_pid == 0
            || self.parent_pid == self.descriptor.target.process_id()
            || handles.iter().any(|&h| h == 0 || h > isize::MAX as u64)
            || handles
                .iter()
                .enumerate()
                .any(|(i, h)| handles[..i].contains(h))
        {
            return Err(Error::Identity);
        }
        Ok(())
    }

    pub fn read(reader: &mut impl Read) -> Result<Self, Error> {
        let mut header = [0; 8];
        reader
            .read_exact(&mut header)
            .map_err(|_| Error::Disconnected)?;
        if &header[..4] != b"G9H1" {
            return Err(Error::Frame);
        }
        let size = u32::from_le_bytes(header[4..].try_into().expect("header")) as usize;
        if !(FIXED + 2..=MAX_HELLO).contains(&size) || size % 2 != 0 {
            return Err(Error::Capacity);
        }
        let mut bytes = vec![0; size];
        reader
            .read_exact(&mut bytes)
            .map_err(|_| Error::Disconnected)?;
        let number = |at| u64::from_le_bytes(bytes[at..at + 8].try_into().expect("fixed prefix"));
        let small = |at| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("fixed prefix"));
        let count = small(60) as usize;
        if count == 0 || count > MAX_ROOT || FIXED + count * 2 != size {
            return Err(Error::Capacity);
        }
        let root: Vec<_> = bytes[FIXED..]
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        if root.contains(&0) {
            return Err(Error::Frame);
        }
        let hello = Self {
            descriptor: Descriptor {
                generation: LaunchGeneration::checked(number(0))?,
                target: TargetIdentity::new(number(40), small(48), small(52))?,
                mapping: Mapping::decode(&bytes[64..320])?,
            },
            parent: number(8),
            target: number(16),
            cancel: number(24),
            progress: number(32),
            parent_pid: small(56),
            root: PathBuf::from(OsString::from_wide(&root)),
        };
        hello.validate_handles()?;
        if !hello.root.is_absolute() {
            return Err(Error::Frame);
        }
        Ok(hello)
    }
}
