//! Shared by gzip-wrapped MusicWorkspace.SourceData and ZIP library members.
//! Only the caller knows the enclosing format, its size policy and stored CRC.
type Read<T> = Result<T, &'static str>;
const INVALID: &str = "Повреждён поток DEFLATE или превышен его размер.";

/// Standard IEEE CRC-32 used by gzip and ZIP.
pub fn crc32(bytes: &[u8]) -> u32 {
    crc32_checked(bytes, || Ok(())).expect("infallible CRC checkpoint")
}

/// A checksum is returned only after every checkpoint has succeeded.
pub fn crc32_checked(bytes: &[u8], mut checkpoint: impl FnMut() -> Read<()>) -> Read<u32> {
    const TABLE: [u32; 256] = {
        let mut table = [0u32; 256];
        let mut i = 0;
        while i < table.len() {
            let mut word = i as u32;
            let mut n = 8;
            while n != 0 {
                word = (word >> 1) ^ (0xedb88320u32 & (word & 1).wrapping_neg());
                n -= 1;
            }
            table[i] = word;
            i += 1;
        }
        table
    };
    let mut crc = !0u32;
    for chunk in bytes.chunks(64 * 1024) {
        checkpoint()?;
        for &byte in chunk {
            crc = (crc >> 8) ^ TABLE[usize::from(crc as u8 ^ byte)];
        }
    }
    checkpoint()?;
    Ok(!crc)
}

/// Decode exactly one complete RFC 1951 stream of the specified output size.
/// The caller checks the stricter per-entry budget before invoking this function.
pub fn raw(compressed: &[u8], size: usize) -> Result<Vec<u8>, &'static str> {
    raw_checked(compressed, size, || Ok(()))
}

/// The strict decoder checks before allocation, at block boundaries and
/// after bounded spans of expanded output. The original entry point remains
/// available for callers that do not have a cancellable operation.
pub fn raw_checked(
    compressed: &[u8],
    size: usize,
    mut checkpoint: impl FnMut() -> Read<()>,
) -> Read<Vec<u8>> {
    checkpoint()?;
    if size > 128 * 1024 * 1024 || compressed.len() > usize::MAX / 8 {
        return Err(INVALID);
    }
    let mut bits = Bits {
        bytes: compressed,
        offset: 0,
    };
    let mut out = Vec::new();
    out.try_reserve_exact(size).map_err(|_| INVALID)?;
    // RFC 1951 fixed codes are shared across all fixed blocks.
    let mut lengths = [8; 288];
    lengths[144..256].fill(9);
    lengths[256..280].fill(7);
    let fixed = (Codes::new(&lengths)?, Codes::new(&[5; 32])?);
    for _ in 0..65536 {
        checkpoint()?;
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
            1 => expand(&mut bits, &mut out, size, &fixed, &mut checkpoint)?,
            2 => {
                let tables = dynamic(&mut bits)?;
                expand(&mut bits, &mut out, size, &tables, &mut checkpoint)?;
            }
            _ => return Err(INVALID),
        }
        if last {
            if bits.offset.div_ceil(8) != compressed.len() || out.len() != size {
                return Err(INVALID);
            }
            checkpoint()?;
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
    checkpoint: &mut impl FnMut() -> Read<()>,
) -> Read<()> {
    const LENGTH: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const DIST: [usize; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    let mut next_check = out.len() + 64 * 1024;
    loop {
        if out.len() >= next_check {
            checkpoint()?;
            next_check = out.len() + 64 * 1024;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_crc_and_stored_inflate_never_publish_a_partial_result() {
        let mut compressed = Vec::new();
        let mut expected = Vec::new();
        for i in 0..5u8 {
            let count = 65_535u16;
            compressed.push(u8::from(i == 4));
            compressed.extend(count.to_le_bytes());
            compressed.extend((!count).to_le_bytes());
            compressed.extend(std::iter::repeat_n(i, usize::from(count)));
            expected.extend(std::iter::repeat_n(i, usize::from(count)));
        }
        assert_eq!(raw(&compressed, expected.len()).unwrap(), expected);
        for target in 1..=7 {
            let mut calls = 0;
            assert_eq!(
                raw_checked(&compressed, expected.len(), || {
                    calls += 1;
                    if calls == target {
                        Err("cancelled")
                    } else {
                        Ok(())
                    }
                }),
                Err("cancelled")
            );
        }
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
        assert_eq!(crc32_checked(&expected, || Ok(())).unwrap(), crc32(&expected));
        let mut calls = 0;
        assert_eq!(
            crc32_checked(&expected, || {
                calls += 1;
                if calls == 3 {
                    Err("cancelled")
                } else {
                    Ok(())
                }
            }),
            Err("cancelled")
        );
        assert_eq!(calls, 3);
    }
}
