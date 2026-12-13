//! Local, memory-only cover decoding. Parsing and decoding happen off the UI thread.
use crate::{
    bundle::image,
    thumbnails::{EDGE, Image},
};
mod wic;

const INVALID: &str = "Выберите исправный PNG, JPEG, GIF или BMP до 40 млн пикселей.";
const ENCODE: &str = "Не удалось подготовить обложку PNG до 2 МиБ.";
type Size = (u32, u32);
enum Format {
    Png,
    Jpeg,
    Gif,
    Bmp,
}

fn bmp(data: &[u8]) -> Option<Size> {
    let dword = |i: usize| Some(u32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?));
    let word = |i: usize| Some(u16::from_le_bytes(data.get(i..i + 2)?.try_into().ok()?));
    let header = dword(14)?;
    let offset = dword(10)? as usize;
    if u64::from(header) + 14 > offset as u64 || offset >= data.len() {
        return None;
    }
    let (size, bits, compression) = match header {
        12 if word(22)? == 1 => (
            image::dimensions(word(18)?.into(), word(20)?.into())?,
            word(24)?,
            0,
        ),
        40 | 52 | 56 | 108 | 124 if word(26)? == 1 => (
            image::dimensions(dword(18)?, (dword(22)? as i32).unsigned_abs())?,
            word(28)?,
            dword(30)?,
        ),
        _ => return None,
    };
    let available = (data.len() - offset) as u64;
    match (compression, bits) {
        (0, 1 | 4 | 8 | 16 | 24 | 32) | (3 | 6, 16 | 32) => {
            let stride = (u64::from(size.0) * u64::from(bits)).div_ceil(32) * 4;
            (stride * u64::from(size.1) <= available).then_some(size)
        }
        // RLE is only valid bottom-up. Never accept an embedded JPEG or PNG.
        (1, 8) | (2, 4) if (dword(22)? as i32) > 0 => {
            (u64::from(dword(34)?) <= available).then_some(size)
        }
        _ => None,
    }
}

// The first GIF frame can differ from the canvas. Check both before
// initializing WIC and skip extension blocks without allocating a palette.
fn gif_frame(data: &[u8], canvas: Size) -> Option<Size> {
    let packed = data[10];
    let palette = if packed & 128 == 0 {
        0
    } else {
        6usize << (packed & 7)
    };
    let mut rest = data.get(13 + palette..)?;
    while rest.first() == Some(&0x21) {
        rest = rest.get(2..)?;
        loop {
            let n = usize::from(*rest.first()?);
            rest = rest.get(n + 1..)?;
            if n == 0 {
                break;
            }
        }
    }
    if rest.len() < 11 || rest[0] != 0x2c {
        return None;
    }
    let word = |i: usize| u32::from(u16::from_le_bytes([rest[i], rest[i + 1]]));
    let (w, h) = image::dimensions(word(5), word(7))?;
    (word(1) + w <= canvas.0 && word(3) + h <= canvas.1).then_some((w, h))
}

fn inspect(data: &[u8]) -> Result<(Format, Size), String> {
    if data.len() > 16 * 1024 * 1024 {
        return Err("Размер файла обложки превышает 16 МиБ.".into());
    }
    if data.starts_with(b"BM") {
        return Ok((Format::Bmp, bmp(data).ok_or(INVALID)?));
    }
    let size = image::size(data).ok_or(INVALID)?;
    Ok(match data[0] {
        0x89 => (Format::Png, size),
        0xff => (Format::Jpeg, size),
        b'G' => (Format::Gif, gif_frame(data, size).ok_or(INVALID)?),
        _ => return Err(INVALID.into()),
    })
}

fn fit((w, h): Size, edge: u32) -> Size {
    let longest = w.max(h).max(edge);
    let scaled = |n| ((u64::from(n) * u64::from(edge)) / u64::from(longest)).max(1) as u32;
    (scaled(w), scaled(h))
}

pub(super) fn thumbnail(bytes: &[u8]) -> Result<Image, String> {
    let (format, size) = inspect(bytes)?;
    let target = fit(size, u32::from(EDGE));
    let pixels = wic::decode(bytes, format, size, target)?;
    Image::new(target.0 as u16, target.1 as u16, pixels).ok_or_else(|| INVALID.to_owned())
}

pub(super) fn normalize(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (format, size) = inspect(bytes)?;
    let target = fit(size, 512);
    let pixels = wic::decode(bytes, format, size, target)?;
    let png = wic::encode(target, pixels)?;
    if png.len() > 2 * 1024 * 1024 || image::size(&png) != Some(target) {
        return Err(ENCODE.into());
    }
    Ok(png)
}

#[cfg(test)]
mod tests;
