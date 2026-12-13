//! A cover is an opaque attachment. Inspect its container and pixel bounds
//! without allocating a bitmap. No rendering or execution of imported data.
fn dimensions(w: u32, h: u32) -> bool {
    w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 40_000_000
}
fn png(mut data: &[u8]) -> bool {
    let mut header = false;
    let mut pixels = false;
    while data.len() >= 12 {
        let n = u32::from_be_bytes(data[..4].try_into().unwrap()) as usize;
        if n > data.len() - 12 {
            return false;
        }
        let crc = u32::from_be_bytes(data[8 + n..12 + n].try_into().unwrap());
        if pianino_midi::deflate::crc32(&data[4..8 + n]) != crc {
            return false;
        }
        match &data[4..8] {
            b"IHDR" if !header && n == 13 => {
                if !dimensions(
                    u32::from_be_bytes(data[8..12].try_into().unwrap()),
                    u32::from_be_bytes(data[12..16].try_into().unwrap()),
                ) {
                    return false;
                }
                header = true;
            }
            b"IHDR" => return false,
            _ if !header => return false,
            b"IDAT" => pixels |= n > 0,
            b"IEND" => return n == 0 && data.len() == 12 && pixels,
            _ => {}
        }
        data = &data[12 + n..];
    }
    false
}
fn jpeg(mut data: &[u8]) -> bool {
    if !data.ends_with(&[0xff, 0xd9]) {
        return false;
    }
    let mut size = false;
    while data.len() > 4 && data[0] == 0xff {
        if data[1] == 0xff {
            data = &data[1..];
            continue;
        }
        let len = u16::from_be_bytes([data[2], data[3]]) as usize;
        if len < 2 || len + 2 > data.len() {
            return false;
        }
        match data[1] {
            0xc0..=0xc3 if len >= 8 => {
                size = dimensions(
                    u16::from_be_bytes([data[7], data[8]]).into(),
                    u16::from_be_bytes([data[5], data[6]]).into(),
                );
                if !size {
                    return false;
                }
            }
            0xda => return size && data.len() > len + 4,
            _ => {}
        }
        data = &data[len + 2..];
    }
    false
}
pub(super) fn valid(data: &[u8]) -> bool {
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
        false
    }
}
