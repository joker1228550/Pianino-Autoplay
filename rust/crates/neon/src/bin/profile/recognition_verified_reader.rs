//! An exact, bounded immutable view of a committed input image.
//! File metadata is not a content guarantee. Hash every block before
//! returning any of its bytes, against a ledger derived in the same pass
//! as the full approved input SHA-256. Never return unverified bytes.
use super::FileDigest;
use pianino_midi::project_file::sha256;
use std::{
    io::{self, Read, Seek, SeekFrom},
    sync::atomic::{AtomicBool, Ordering},
};

const BLOCK: usize = 64 * 1024;
const MAX_BYTES: u64 = 512 * 1024 * 1024;

pub(super) struct VerifiedReader<R> {
    source: R,
    length: u64,
    position: u64,
    ledger: Vec<[u8; 32]>,
    cache: Vec<u8>,
    cached: Option<usize>,
}

impl<R: Read + Seek> VerifiedReader<R> {
    pub(super) fn open(
        mut source: R,
        length: u64,
        expected: [u8; 32],
        stop: &AtomicBool,
    ) -> io::Result<Self> {
        if length == 0 || length > MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        source.seek(SeekFrom::Start(0))?;
        let mut cache = vec![0u8; BLOCK];
        let mut ledger = Vec::new();
        ledger
            .try_reserve_exact(length.div_ceil(BLOCK as u64) as usize)
            .map_err(|_| io::ErrorKind::OutOfMemory)?;
        let mut whole = FileDigest::new(length);
        let mut left = length;
        while left != 0 {
            if stop.load(Ordering::Acquire) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let count = left.min(BLOCK as u64) as usize;
            let bytes = &mut cache[..count];
            source.read_exact(bytes)?;
            whole.update(bytes)?;
            ledger.push(sha256(bytes));
            left -= count as u64;
        }
        if source.read(&mut cache[..1])? != 0 || whole.finish()? != expected {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if stop.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(Self {
            source,
            length,
            position: 0,
            ledger,
            cache,
            cached: None,
        })
    }

    fn load(&mut self, index: usize) -> io::Result<usize> {
        let start = index as u64 * BLOCK as u64;
        let expected = self.ledger.get(index).ok_or(io::ErrorKind::InvalidData)?;
        let count = (self.length - start).min(BLOCK as u64) as usize;
        if self.cached == Some(index) {
            return Ok(count);
        }
        // Invalidate before reading. Partial or wrong bytes can never
        // remain eligible to be returned after a failed read or seek.
        self.cached = None;
        if self.source.seek(SeekFrom::Start(start))? != start {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.source.read_exact(&mut self.cache[..count])?;
        if &sha256(&self.cache[..count]) != expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "recognition input block changed",
            ));
        }
        self.cached = Some(index);
        Ok(count)
    }
}

impl<R: Read + Seek> Read for VerifiedReader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() || self.position >= self.length {
            return Ok(0);
        }
        let index = (self.position / BLOCK as u64) as usize;
        let offset = (self.position % BLOCK as u64) as usize;
        let count = self.load(index)?;
        let n = out.len().min(count - offset);
        out[..n].copy_from_slice(&self.cache[offset..offset + n]);
        self.position += n as u64;
        Ok(n)
    }
}

impl<R: Read + Seek> Seek for VerifiedReader<R> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let next = match position {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::Current(n) => i128::from(self.position) + i128::from(n),
            SeekFrom::End(n) => i128::from(self.length) + i128::from(n),
        };
        self.position = u64::try_from(next).map_err(|_| io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn immutable_blocks_match_every_seek_boundary_and_refuse_bad_initial_images() {
        let stop = AtomicBool::new(false);
        let data: Vec<_> = (0..BLOCK * 3 + 17).map(|i| (i % 251) as u8).collect();
        let length = data.len() as u64;
        let hash = sha256(&data);
        let mut r = VerifiedReader::open(Cursor::new(data.clone()), length, hash, &stop).unwrap();
        assert_eq!(r.ledger.len(), 4);
        for offset in [
            0,
            1,
            BLOCK - 1,
            BLOCK,
            BLOCK + 1,
            data.len() - 1,
            data.len(),
        ] {
            r.seek(SeekFrom::Start(offset as u64)).unwrap();
            let mut bytes = Vec::new();
            r.by_ref().take(99).read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, data[offset..(offset + 99).min(data.len())]);
        }
        assert!(r.seek(SeekFrom::Start(u64::MAX)).is_ok());
        assert_eq!(r.read(&mut [0]).unwrap(), 0);
        assert!(r.seek(SeekFrom::End(-(length as i64) - 1)).is_err());
        assert!(VerifiedReader::open(Cursor::new(&data), length - 1, hash, &stop).is_err());
        assert!(VerifiedReader::open(Cursor::new(&data), length + 1, hash, &stop).is_err());
        assert!(VerifiedReader::open(Cursor::new(&data), length, [0; 32], &stop).is_err());
        assert!(
            VerifiedReader::open(Cursor::new(&data), length, hash, &AtomicBool::new(true)).is_err()
        );
    }

    #[test]
    fn both_model_decoders_and_tail_filter_match_immutable_byte_oracle() {
        use pianino_recognition::{audio, quiet_tail};

        let stop = AtomicBool::new(false);
        for rate in [8000u32, 22050, 44100, 48000, 96000, 192000] {
            let frames = rate * 2 + 17;
            // Stereo PCM16, two seconds with a quiet tail. Odd RIFF
            // metadata exercises the real directory/seek implementation.
            let data_size = frames * 4;
            let mut bytes = b"RIFF".to_vec();
            bytes.extend((36 + 10 + data_size).to_le_bytes());
            bytes.extend(b"WAVEfmt ");
            bytes.extend(16u32.to_le_bytes());
            bytes.extend(1u16.to_le_bytes());
            bytes.extend(2u16.to_le_bytes());
            bytes.extend(rate.to_le_bytes());
            bytes.extend((rate * 4).to_le_bytes());
            bytes.extend(4u16.to_le_bytes());
            bytes.extend(16u16.to_le_bytes());
            bytes.extend(b"JUNK");
            bytes.extend(1u32.to_le_bytes());
            bytes.extend([7, 0]);
            bytes.extend(b"data");
            bytes.extend(data_size.to_le_bytes());
            for i in 0..frames {
                let sample = if i < rate {
                    (i % 2001) as i16 - 1000
                } else {
                    0
                };
                bytes.extend(sample.to_le_bytes());
                bytes.extend((sample / 2).to_le_bytes());
            }
            let size = bytes.len() as u64;
            let mut reader =
                VerifiedReader::open(Cursor::new(&bytes), size, sha256(&bytes), &stop).unwrap();
            let expected = audio::read_compatible_wav_bytes(&bytes, &stop).unwrap();
            let got = audio::read_compatible_wav_reader(&mut reader, size, &stop).unwrap();
            assert!(
                got.iter()
                    .map(|v| v.to_bits())
                    .eq(expected.iter().map(|v| v.to_bits()))
            );
            let mut native = audio::SourceReader::open_reader(reader, size, &stop).unwrap();
            let mut old = audio::SourceBytes::open(&bytes, &stop).unwrap();
            assert_eq!((native.rate(), native.frames()), (old.rate(), old.frames()));
            for range in [
                0..17,
                11..frames as usize,
                rate as usize - 3..rate as usize + 9,
                frames as usize - 11..frames as usize,
            ] {
                let got = native.read_range(range.clone(), &stop).unwrap();
                let expected = old.read_range(range, &stop).unwrap();
                assert!(
                    got.iter()
                        .map(|v| v.to_bits())
                        .eq(expected.iter().map(|v| v.to_bits()))
                );
            }
            let onsets = [0.01, 0.5, 1.2, 1.99];
            assert_eq!(
                quiet_tail::keep(onsets.into_iter(), &mut native, &stop, true).unwrap(),
                quiet_tail::keep(onsets.into_iter(), &mut old, &stop, true).unwrap()
            );
        }
    }

    #[test]
    fn same_size_transient_writes_never_reach_the_decoder_even_if_restored() {
        let data: Vec<_> = (0..BLOCK * 2 + 17).map(|i| (i % 251) as u8).collect();
        let mut r = VerifiedReader::open(
            Cursor::new(data.clone()),
            data.len() as u64,
            sha256(&data),
            &AtomicBool::new(false),
        )
        .unwrap();
        let mut out = [0u8; 8];
        r.read_exact(&mut out).unwrap();
        assert_eq!(out, data[..8]);
        // The already verified cache contains the approved bytes.
        r.source.get_mut()[0] ^= 1;
        r.seek(SeekFrom::Start(0)).unwrap();
        r.read_exact(&mut out).unwrap();
        assert_eq!(out, data[..8]);

        // A changed uncached block is never copied to the caller.
        r.source.get_mut()[BLOCK + 15] ^= 1;
        r.seek(SeekFrom::Start(BLOCK as u64)).unwrap();
        out.fill(0xa5);
        assert!(r.read(&mut out).is_err());
        assert_eq!(out, [0xa5; 8]);
        assert!(r.cached.is_none());
        r.source.get_mut()[BLOCK + 15] ^= 1;
        r.read_exact(&mut out).unwrap();
        assert_eq!(out, data[BLOCK..BLOCK + 8]);

        // Previously cached bytes cannot be reloaded after mutation.
        r.seek(SeekFrom::Start(0)).unwrap();
        assert!(r.read(&mut out).is_err());
        r.source.get_mut()[0] ^= 1;
        r.read_exact(&mut out).unwrap();
        assert_eq!(out, data[..8]);

        // Truncation after the initial full-image verification is fatal.
        r.source.get_mut().truncate(BLOCK * 2);
        r.seek(SeekFrom::Start((BLOCK * 2) as u64)).unwrap();
        assert!(r.read(&mut out).is_err());
    }
}
