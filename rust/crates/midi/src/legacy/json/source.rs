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

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320u32 & (crc & 1).wrapping_neg());
        }
    }
    !crc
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
    let mut bits = Bits {
        bytes: compressed,
        offset: 0,
    };
    let mut out = Vec::new();
    // RFC 1951 fixed codes are shared across all fixed blocks.
    let mut lengths = [8; 288];
    lengths[144..256].fill(9);
    lengths[256..280].fill(7);
    let fixed = (Codes::new(&lengths)?, Codes::new(&[5; 32])?);
    for _ in 0..65536 {
        let last = bits.get(1)? != 0;
        match bits.get(2)? {
            0 => {
                bits.offset = bits.offset.next_multiple_of(8);
                let len = bits.get(16)?;
                if bits.get(16)? != len ^ 65535 || out.len() + len > size {
                    return Err(INVALID);
                }
                let pos = bits.offset / 8;
                out.extend_from_slice(compressed.get(pos..pos + len).ok_or(INVALID)?);
                bits.offset += len * 8;
            }
            1 => expand(&mut bits, &mut out, size, &fixed)?,
            2 => {
                let tables = dynamic(&mut bits)?;
                expand(&mut bits, &mut out, size, &tables)?;
            }
            _ => return Err(INVALID),
        }
        if last {
            if bits.offset.div_ceil(8) != compressed.len()
                || out.len() != size
                || crc32(&out) != crc
            {
                return Err(INVALID);
            }
            return Ok(out);
        }
    }
    Err(INVALID)
}

struct Bits<'a> {
    bytes: &'a [u8],
    offset: usize,
}
impl Bits<'_> {
    fn get(&mut self, n: usize) -> Read<usize> {
        let mut value = 0;
        for i in 0..n {
            let byte = *self.bytes.get(self.offset / 8).ok_or(INVALID)?;
            value |= usize::from(byte >> (self.offset % 8) & 1) << i;
            self.offset += 1;
        }
        Ok(value)
    }
}

// Canonical Huffman symbols by increasing length then symbol index.
// Validate the prefix space before reading any data with this table.
struct Codes {
    counts: [usize; 16],
    symbols: Vec<usize>,
}
impl Codes {
    fn new(lengths: &[usize]) -> Read<Self> {
        let mut counts = [0; 16];
        for &n in lengths {
            if n > 0 {
                *counts.get_mut(n).ok_or(INVALID)? += 1;
            }
        }
        let mut space = 1usize;
        let mut symbols = Vec::with_capacity(lengths.len());
        for (n, &count) in counts.iter().enumerate().skip(1) {
            space = (space * 2).checked_sub(count).ok_or(INVALID)?;
            if count != 0 {
                symbols.extend(
                    lengths
                        .iter()
                        .enumerate()
                        .filter_map(|(i, &k)| (n == k).then_some(i)),
                );
            }
        }
        // The distance alphabet may be absent. A single used symbol takes
        // one bit. Data that refers to an absent symbol still fails.
        if space != 0 && !symbols.is_empty() && !(symbols.len() == 1 && counts[1] == 1) {
            return Err(INVALID);
        }
        Ok(Self { counts, symbols })
    }
    fn symbol(&self, bits: &mut Bits<'_>) -> Read<usize> {
        let (mut offset, mut code) = (0, 0);
        for &count in &self.counts[1..] {
            code = code * 2 + bits.get(1)?;
            if code < count {
                return Ok(self.symbols[offset + code]);
            }
            code -= count;
            offset += count;
        }
        Err(INVALID)
    }
}

fn dynamic(bits: &mut Bits<'_>) -> Read<(Codes, Codes)> {
    let lit = 257 + bits.get(5)?;
    let dist = 1 + bits.get(5)?;
    if lit > 286 || dist > 30 {
        return Err(INVALID);
    }
    let order = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut lens = [0; 19];
    for &i in &order[..4 + bits.get(4)?] {
        lens[i] = bits.get(3)?;
    }
    let codes = Codes::new(&lens)?;
    if codes.symbols.len() < 2 {
        return Err(INVALID);
    }
    let mut lengths = Vec::with_capacity(lit + dist);
    while lengths.len() < lit + dist {
        let (value, repeat) = match codes.symbol(bits)? {
            n @ 0..=15 => (n, 1),
            16 => (*lengths.last().ok_or(INVALID)?, 3 + bits.get(2)?),
            17 => (0, 3 + bits.get(3)?),
            18 => (0, 11 + bits.get(7)?),
            _ => return Err(INVALID),
        };
        if lengths.len() + repeat > lit + dist {
            return Err(INVALID);
        }
        lengths.resize(lengths.len() + repeat, value);
    }
    if lengths[256] == 0 {
        return Err(INVALID);
    }
    Ok((Codes::new(&lengths[..lit])?, Codes::new(&lengths[lit..])?))
}

fn expand(
    bits: &mut Bits<'_>,
    out: &mut Vec<u8>,
    size: usize,
    tables: &(Codes, Codes),
) -> Read<()> {
    const LENGTH: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const DIST: [usize; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    loop {
        match tables.0.symbol(bits)? {
            n @ 0..=255 if out.len() < size => out.push(n as u8),
            256 => return Ok(()),
            n @ 257..=285 => {
                let i = n - 257;
                let length = LENGTH[i]
                    + bits.get(if i == 28 {
                        0
                    } else {
                        (i / 4).saturating_sub(1)
                    })?;
                let j = tables.1.symbol(bits)?;
                let distance = DIST.get(j).ok_or(INVALID)? + bits.get((j / 2).saturating_sub(1))?;
                if distance > out.len() || out.len() + length > size {
                    return Err(INVALID);
                }
                for _ in 0..length {
                    out.push(out[out.len() - distance]);
                }
            }
            _ => return Err(INVALID),
        }
    }
}
