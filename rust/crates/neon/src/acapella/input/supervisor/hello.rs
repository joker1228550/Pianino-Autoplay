use super::super::windows::TargetToken;
use std::{
    ffi::OsString,
    io::Read,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
};

pub(super) const MAX_HELLO: usize = 100 + 2 * 32_767;

pub(super) struct Hello {
    pub session: u64,
    pub parent: u64,
    pub target: u64,
    pub cancel: u64,
    pub progress: u64,
    pub token: TargetToken,
    pub parent_pid: u32,
    pub voice: u16,
    pub interaction: u16,
    pub music: [u64; 4],
    pub root: PathBuf,
}

impl Hello {
    pub fn encode(&self) -> Option<Vec<u8>> {
        let root: Vec<_> = self.root.as_os_str().encode_wide().collect();
        if root.is_empty() || root.len() > 32_767 || root.contains(&0) {
            return None;
        }
        let mut body = Vec::with_capacity(100 + root.len() * 2);
        for value in [
            self.session,
            self.parent,
            self.target,
            self.cancel,
            self.token.hwnd,
        ] {
            body.extend(value.to_le_bytes());
        }
        body.extend(self.token.pid.to_le_bytes());
        body.extend(self.token.thread.to_le_bytes());
        body.extend(self.parent_pid.to_le_bytes());
        body.extend(self.voice.to_le_bytes());
        body.extend(self.interaction.to_le_bytes());
        for value in self.music {
            body.extend(value.to_le_bytes());
        }
        body.extend(self.progress.to_le_bytes());
        body.extend((root.len() as u32).to_le_bytes());
        for unit in root {
            body.extend(unit.to_le_bytes());
        }
        let mut bytes = match (self.voice, self.interaction) {
            (0, 0) => b"P9H2".to_vec(), // explicit music-only policy
            (0, _) | (_, 0) => return None,
            _ => b"P9H1".to_vec(),
        };
        bytes.extend((body.len() as u32).to_le_bytes());
        bytes.extend(body);
        Some(bytes)
    }

    pub fn read(reader: &mut impl Read) -> Option<Self> {
        let mut header = [0; 8];
        reader.read_exact(&mut header).ok()?;
        let music_only = match &header[..4] {
            b"P9H1" => false,
            b"P9H2" => true,
            _ => return None,
        };
        let length = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
        if !(102..=MAX_HELLO).contains(&length) || length % 2 != 0 {
            return None;
        }
        let mut bytes = vec![0; length];
        reader.read_exact(&mut bytes).ok()?;
        let u64_at = |at| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
        let u32_at = |at| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        let u16_at = |at| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
        let count = u32_at(96)? as usize;
        if count == 0 || 100usize.checked_add(count.checked_mul(2)?)? != length {
            return None;
        }
        let root: Vec<_> = bytes[100..]
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        if root.contains(&0) {
            return None;
        }
        let result = Self {
            session: u64_at(0)?,
            parent: u64_at(8)?,
            target: u64_at(16)?,
            cancel: u64_at(24)?,
            progress: u64_at(88)?,
            token: TargetToken {
                hwnd: u64_at(32)?,
                pid: u32_at(40)?,
                thread: u32_at(44)?,
            },
            parent_pid: u32_at(48)?,
            voice: u16_at(52)?,
            interaction: u16_at(54)?,
            music: [u64_at(56)?, u64_at(64)?, u64_at(72)?, u64_at(80)?],
            root: PathBuf::from(OsString::from_wide(&root)),
        };
        if (music_only && (result.voice != 0 || result.interaction != 0))
            || (!music_only && (result.voice == 0 || result.interaction == 0))
            || result.session == 0
            || result.token.hwnd == 0
            || result.token.hwnd > isize::MAX as u64
            || result.token.pid == 0
            || result.token.thread == 0
            || result.parent_pid == 0
            || !result.root.is_absolute()
            || [result.parent, result.target, result.cancel, result.progress]
                .iter()
                .any(|&h| h == 0 || h > isize::MAX as u64)
            || result.parent == result.target
            || result.parent == result.cancel
            || result.target == result.cancel
            || [result.parent, result.target, result.cancel].contains(&result.progress)
        {
            return None;
        }
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn fixture() -> Hello {
        Hello {
            session: 7,
            parent: 8,
            target: 12,
            cancel: 16,
            progress: 36,
            token: TargetToken {
                hwnd: 20,
                pid: 24,
                thread: 28,
            },
            parent_pid: 32,
            voice: 0x38,
            interaction: 0x12,
            music: [1 << 0x1e, 0, 0, 0],
            root: PathBuf::from(r"C:\p09-fixture"),
        }
    }

    #[test]
    fn music_only_handshake_is_distinct_and_refuses_partial_or_downgraded_policy() {
        let mut hello = fixture();
        hello.voice = 0;
        assert!(hello.encode().is_none());
        hello.interaction = 0;
        let mut bytes = hello.encode().unwrap();
        assert_eq!(&bytes[..4], b"P9H2");
        let decoded = Hello::read(&mut Cursor::new(&bytes)).unwrap();
        assert_eq!((decoded.voice, decoded.interaction), (0, 0));
        bytes[..4].copy_from_slice(b"P9H1");
        assert!(Hello::read(&mut Cursor::new(&bytes)).is_none());
        let mut vocal = fixture().encode().unwrap();
        vocal[..4].copy_from_slice(b"P9H2");
        assert!(Hello::read(&mut Cursor::new(&vocal)).is_none());
    }

    #[test]
    fn bounded_handshake_rejects_aliases_truncation_and_invalid_identity() {
        let hello = fixture();
        let bytes = hello.encode().unwrap();
        let decoded = Hello::read(&mut Cursor::new(&bytes)).unwrap();
        assert_eq!(decoded.root, hello.root);
        assert_eq!(decoded.parent_pid, hello.parent_pid);
        assert_eq!(decoded.music, hello.music);
        assert_eq!(decoded.progress, hello.progress);
        for n in [0, 3, 7, 8, bytes.len() - 1] {
            assert!(Hello::read(&mut Cursor::new(&bytes[..n])).is_none());
        }
        let mut oversized = bytes.clone();
        oversized[4..8].copy_from_slice(&((MAX_HELLO + 2) as u32).to_le_bytes());
        let mut reader = Cursor::new(oversized);
        assert!(Hello::read(&mut reader).is_none());
        assert_eq!(
            reader.position(),
            8,
            "reject oversized body before reading it"
        );
        for field in [8, 16, 24, 88] {
            let mut invalid = bytes.clone();
            invalid[8 + field..16 + field].fill(0);
            assert!(Hello::read(&mut Cursor::new(invalid)).is_none());
        }
        for alias in [hello.parent, hello.target] {
            let mut invalid = fixture();
            invalid.cancel = alias;
            assert!(Hello::read(&mut Cursor::new(invalid.encode().unwrap())).is_none());
        }
        for alias in [hello.parent, hello.target, hello.cancel] {
            let mut invalid = fixture();
            invalid.progress = alias;
            assert!(Hello::read(&mut Cursor::new(invalid.encode().unwrap())).is_none());
        }
        let mut invalid = fixture();
        invalid.parent_pid = 0;
        assert!(Hello::read(&mut Cursor::new(invalid.encode().unwrap())).is_none());
        invalid = fixture();
        invalid.root = PathBuf::from("relative-profile");
        assert!(Hello::read(&mut Cursor::new(invalid.encode().unwrap())).is_none());
    }
}
