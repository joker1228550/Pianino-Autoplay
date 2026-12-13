//! ZIP covers remain opaque attachments. The local decoder uses the same
//! container checks before opening an in-memory stream, never a file or URL.
type Size = (u32, u32);

pub(crate) fn dimensions(w: u32, h: u32) -> Option<Size> {
    (w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 40_000_000).then_some((w, h))
}

fn png(mut data: &[u8]) -> Option<Size> {
    let mut size = None;
    let mut pixels = false;
    while data.len() >= 12 {
        let n = u32::from_be_bytes(data[..4].try_into().unwrap()) as usize;
        if n > data.len() - 12 {
            return None;
        }
        let crc = u32::from_be_bytes(data[8 + n..12 + n].try_into().unwrap());
        if pianino_midi::deflate::crc32(&data[4..8 + n]) != crc {
            return None;
        }
        match &data[4..8] {
            b"IHDR" if size.is_none() && n == 13 => {
                size = Some(dimensions(
                    u32::from_be_bytes(data[8..12].try_into().unwrap()),
                    u32::from_be_bytes(data[12..16].try_into().unwrap()),
                )?);
            }
            b"IHDR" => return None,
            _ if size.is_none() => return None,
            b"IDAT" => pixels |= n > 0,
            b"IEND" if n == 0 && data.len() == 12 && pixels => return size,
            b"IEND" => return None,
            _ => {}
        }
        data = &data[12 + n..];
    }
    None
}

fn jpeg(mut data: &[u8]) -> Option<Size> {
    if !data.ends_with(&[0xff, 0xd9]) {
        return None;
    }
    let mut size = None;
    while data.len() > 4 && data[0] == 0xff {
        if data[1] == 0xff {
            data = &data[1..];
            continue;
        }
        let len = u16::from_be_bytes([data[2], data[3]]) as usize;
        if len < 2 || len + 2 > data.len() {
            return None;
        }
        match data[1] {
            0xc0..=0xc3 if len >= 8 && size.is_none() => {
                size = Some(dimensions(
                    u16::from_be_bytes([data[7], data[8]]).into(),
                    u16::from_be_bytes([data[5], data[6]]).into(),
                )?);
            }
            0xc0..=0xc3 => return None,
            0xda => return size.filter(|_| data.len() > len + 4),
            _ => {}
        }
        data = &data[len + 2..];
    }
    None
}

pub(crate) fn size(data: &[u8]) -> Option<Size> {
    if let Some(bytes) = data.strip_prefix(b"\x89PNG\r\n\x1a\n") {
        png(bytes)
    } else if let Some(bytes) = data.strip_prefix(&[0xff, 0xd8]) {
        jpeg(bytes)
    } else if data.len() > 13
        && (data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a"))
        && data.last() == Some(&0x3b)
    {
        dimensions(
            u16::from_le_bytes([data[6], data[7]]).into(),
            u16::from_le_bytes([data[8], data[9]]).into(),
        )
    } else {
        None
    }
}
pub(crate) fn valid(data: &[u8]) -> bool {
    size(data).is_some()
}
