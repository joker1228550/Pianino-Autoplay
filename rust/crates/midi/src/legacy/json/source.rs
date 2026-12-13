//! MusicWorkspaceService.PackSource stores a single headerless-options
//! gzip member as Base64. Only this subset is needed here. The output
//! budget is independent of any length claims inside the input.
use super::{DAY_MS, Event, Read};
use crate::MAX_EVENTS;

const INVALID: &str = "Повреждён исходный MIDI-поток MusicWorkspace.SourceData";
const LIMIT: usize = 8 + 15 * MAX_EVENTS;

pub(super) fn events(data: &str, duration: f64) -> Read<Vec<Event>> {
    if data.is_empty() {
        return Ok(Vec::new());
    }
    let raw = gzip(&base64(data)?)?;
    let Some((header, body)) = raw.split_first_chunk::<8>() else {
        return Err(INVALID);
    };
    let count = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
    if &header[..4] != b"MSW1" || count > MAX_EVENTS || body.len() != count * 15 {
        return Err(INVALID);
    }
    let mut out = Vec::with_capacity(count);
    let mut previous = 0.;
    for record in body.chunks_exact(15) {
        let e = Event {
            time_ms: f64::from_le_bytes(record[..8].try_into().unwrap()),
            status: record[8],
            data1: record[9],
            data2: record[10],
            track_index: i32::from_le_bytes(record[11..].try_into().unwrap()),
        };
        if !(previous..=DAY_MS).contains(&e.time_ms)
            || e.time_ms > duration + 0.001
            || !(128..=239).contains(&e.status)
            || e.data1 > 127
            || e.data2 > 127
            || !(-1..=9999).contains(&e.track_index)
            || (matches!(e.status >> 4, 12 | 13) && e.data2 != 0)
        {
            return Err(INVALID);
        }
        previous = e.time_ms;
        out.push(e);
    }
    Ok(out)
}

fn base64(s: &str) -> Read<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut bits, mut remain, mut padding) = (0u16, 0, 0);
    for b in s.bytes() {
        let n = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b' ' | b'\r' | b'\n' | b'\t' => continue,
            b'=' if padding < 2 => {
                padding += 1;
                continue;
            }
            _ => return Err(INVALID),
        };
        if padding != 0 {
            return Err(INVALID);
        }
        bits = bits << 6 | u16::from(n);
        remain += 6;
        if remain >= 8 {
            remain -= 8;
            out.push((bits >> remain) as u8);
            bits &= (1 << remain) - 1;
        }
    }
    if remain != padding * 2 || bits != 0 {
        return Err(INVALID);
    }
    Ok(out)
}

fn gzip(data: &[u8]) -> Read<Vec<u8>> {
    if data.len() < 18 || data[..4] != [31, 139, 8, 0] {
        return Err(INVALID);
    }
    let (compressed, tail) = data[10..].split_at(data.len() - 18);
    let crc = u32::from_le_bytes(tail[..4].try_into().unwrap());
    let size = u32::from_le_bytes(tail[4..].try_into().unwrap()) as usize;
    if !(8..=LIMIT).contains(&size) || (size - 8) % 15 != 0 {
        return Err(INVALID);
    }
    let out = crate::deflate::raw(compressed, size).map_err(|_| INVALID)?;
    if crate::deflate::crc32(&out) != crc {
        return Err(INVALID);
    }
    Ok(out)
}
