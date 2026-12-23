//! Bounded parser for FILE_ID_BOTH_DIR_INFO records returned by the OS.
//! The parser is safe and testable on any host; only the Windows adapter
//! calls the native API. Offsets are from the documented x64 Win32 layout.
const HEADER: usize = 104;
const MAX_NAME_BYTES: usize = 65_534;
pub(super) const DIRECTORY: u32 = 0x10;
pub(super) const DEVICE: u32 = 0x40;
pub(super) const REPARSE: u32 = 0x400;
pub(super) const INVALID: &str = "Некорректная запись каталога Windows.";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub name: Vec<u16>,
    pub attributes: u32,
    pub size: u64,
    pub id: u64,
}

impl Entry {
    pub fn dot(&self) -> bool {
        self.name == [46] || self.name == [46, 46]
    }

    pub fn valid_component(&self) -> bool {
        !self.name.is_empty()
            && !self.dot()
            && !self.name.iter().any(|&n| matches!(n, 0 | 47 | 58 | 92))
    }

    pub fn is_directory(&self) -> bool {
        self.attributes & DIRECTORY != 0
    }

    pub fn is_redirected(&self) -> bool {
        self.attributes & REPARSE != 0
    }

    pub fn is_device(&self) -> bool {
        self.attributes & DEVICE != 0
    }
}

pub(super) fn parse(buffer: &[u8]) -> Result<Vec<Entry>, &'static str> {
    let mut entries = Vec::new();
    let mut remaining = buffer;
    loop {
        if remaining.len() < HEADER {
            return Err(INVALID);
        }
        let word =
            |at: usize| u32::from_le_bytes(remaining[at..at + 4].try_into().unwrap()) as usize;
        let next = word(0);
        let name_bytes = word(60);
        let used = HEADER.checked_add(name_bytes).ok_or(INVALID)?;
        if name_bytes == 0
            || name_bytes > MAX_NAME_BYTES
            || !name_bytes.is_multiple_of(2)
            || used > remaining.len()
            || next != 0
                && (!next.is_multiple_of(8) || next < used || next > remaining.len() - HEADER)
        {
            return Err(INVALID);
        }
        let size = i64::from_le_bytes(remaining[40..48].try_into().unwrap());
        let size = u64::try_from(size).map_err(|_| INVALID)?;
        let attributes = word(56) as u32;
        if attributes == 0 {
            return Err(INVALID);
        }
        let name = remaining[HEADER..used]
            .chunks_exact(2)
            .map(|word| u16::from_le_bytes(word.try_into().unwrap()))
            .collect();
        entries.push(Entry {
            name,
            attributes,
            size,
            id: u64::from_le_bytes(remaining[96..104].try_into().unwrap()),
        });
        if next == 0 {
            return Ok(entries);
        }
        remaining = &remaining[next..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &[u16], attributes: u32, size: u64, id: u64) -> Vec<u8> {
        let used = HEADER + name.len() * 2;
        let mut out = vec![0; used.next_multiple_of(8)];
        out[40..48].copy_from_slice(&size.to_le_bytes());
        out[56..60].copy_from_slice(&attributes.to_le_bytes());
        out[60..64].copy_from_slice(&((name.len() * 2) as u32).to_le_bytes());
        out[96..104].copy_from_slice(&id.to_le_bytes());
        for (i, &value) in name.iter().enumerate() {
            out[HEADER + i * 2..HEADER + i * 2 + 2].copy_from_slice(&value.to_le_bytes());
        }
        out
    }

    #[test]
    fn native_directory_records_preserve_unicode_large_sizes_and_flags() {
        let name = "Романс 🎹.mid".encode_utf16().collect::<Vec<_>>();
        let mut a = record(&name, 0x20, 1 << 40, 17);
        let next = a.len() as u32;
        a[..4].copy_from_slice(&next.to_le_bytes());
        a.extend(record(&[46, 46], DIRECTORY, 0, 5));
        let rows = parse(&a).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, name);
        assert_eq!(rows[0].size, 1 << 40);
        assert_eq!(rows[0].id, 17);
        assert!(rows[0].valid_component());
        assert!(rows[1].dot() && rows[1].is_directory());
        assert!(!rows[1].valid_component());
        let link = parse(&record(&[65], DIRECTORY | REPARSE, 0, 9)).unwrap();
        assert!(link[0].is_redirected());
        assert!(!link[0].is_device());
        let device = parse(&record(&[66], DEVICE, 0, 10)).unwrap();
        assert!(device[0].is_device());
        for name in [[65, 0], [65, 47], [65, 58], [65, 92]] {
            assert!(!parse(&record(&name, 0x20, 0, 3)).unwrap()[0].valid_component());
        }
    }

    #[test]
    fn directory_parser_rejects_truncation_bad_offsets_and_sizes() {
        let raw = record(&[65, 66, 67], 0x20, 9, 8);
        for size in 0..HEADER + 6 {
            assert!(parse(&raw[..size]).is_err());
        }
        for (offset, value) in [(0, 4u32), (0, 112), (60, 5), (60, u32::MAX), (56, 0)] {
            let mut bad = raw.clone();
            bad[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            assert!(parse(&bad).is_err());
        }
        let mut negative = raw;
        negative[40..48].copy_from_slice(&(-1i64).to_le_bytes());
        assert!(parse(&negative).is_err());
    }
}
