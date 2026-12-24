//! An exact, bounded immutable view of a committed input image.
//! File metadata is not a content guarantee. Hash every block before
//! returning any of its bytes, against a ledger derived in the same pass
//! as the full approved input SHA-256. Never return unverified bytes.
use super::{FileDigest, file_digest::BlockDigest};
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
    block_digest: BlockDigest,
}

impl<R: Read + Seek> VerifiedReader<R> {
    pub(super) fn open(
        source: R,
        length: u64,
        expected: [u8; 32],
        stop: &AtomicBool,
    ) -> io::Result<Self> {
        Self::open_with_digest(source, length, expected, stop, BlockDigest::new(length))
    }

    fn open_with_digest(
        mut source: R,
        length: u64,
        expected: [u8; 32],
        stop: &AtomicBool,
        mut block_digest: BlockDigest,
    ) -> io::Result<Self> {
        if length == 0 || length > MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if stop.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if source.seek(SeekFrom::Start(0))? != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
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
            ledger.push(block_digest.digest(bytes)?);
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
            block_digest,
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
        if &self.block_digest.digest(&self.cache[..count])? != expected {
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
    use pianino_midi::project_file::sha256;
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
    fn initial_seek_must_confirm_exact_zero_before_hashing() {
        struct Misposition(Cursor<Vec<u8>>);
        impl Read for Misposition {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                panic!("unconfirmed seek must never read input");
            }
        }
        impl Seek for Misposition {
            fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
                self.0.seek(SeekFrom::Start(1))
            }
        }
        let source = Misposition(Cursor::new(vec![0; 8]));
        assert!(matches!(
            VerifiedReader::open(source, 8, sha256(&[0; 8]), &AtomicBool::new(false)),
            Err(error) if error.kind() == io::ErrorKind::InvalidData
        ));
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
    fn large_native_block_ledger_rejects_mutation_after_admission() {
        let data: Vec<u8> = (0..BLOCK * 33 + 17).map(|i| (i % 251) as u8).collect();
        let stop = AtomicBool::new(false);
        let mut r = VerifiedReader::open(
            Cursor::new(data.clone()),
            data.len() as u64,
            sha256(&data),
            &stop,
        )
        .unwrap();
        #[cfg(windows)]
        assert!(r.block_digest.uses_system());
        let mut out = [0x5a; 19];
        let at = BLOCK * 27 + 9;
        r.source.get_mut()[at] ^= 1;
        r.seek(SeekFrom::Start(at as u64)).unwrap();
        assert!(r.read(&mut out).is_err());
        assert_eq!(out, [0x5a; 19]);
        r.source.get_mut()[at] ^= 1;
        r.read_exact(&mut out).unwrap();
        assert_eq!(out, data[at..at + 19]);
        for (i, part) in data.chunks(BLOCK).enumerate() {
            assert_eq!(r.ledger[i], sha256(part));
        }
    }

    #[test]
    #[ignore = "paired exact 32 MiB admission/read benchmark; not full inference"]
    fn measured_verified_reader_single_admission() {
        use std::{hint::black_box, time::Instant};
        struct Counted {
            inner: Cursor<Vec<u8>>,
            read: u64,
        }
        impl Read for Counted {
            fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
                let n = self.inner.read(out)?;
                self.read += n as u64;
                Ok(n)
            }
        }
        impl Seek for Counted {
            fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
                self.inner.seek(from)
            }
        }
        let data: Vec<u8> = (0..32 * 1024 * 1024 + 13)
            .map(|i| (i % 251) as u8)
            .collect();
        let expected = sha256(&data);
        let size = data.len() as u64;
        let stop = AtomicBool::new(false);
        let mut elapsed = [Vec::new(), Vec::new()];
        for trial in 0..5 {
            for arm in [trial % 2, 1 - trial % 2] {
                let mut source = Counted {
                    inner: Cursor::new(data.clone()),
                    read: 0,
                };
                let start = Instant::now();
                let digest = if arm == 0 {
                    BlockDigest::portable()
                } else {
                    BlockDigest::new(size)
                };
                #[cfg(windows)]
                if arm == 1 {
                    assert!(digest.uses_system());
                }
                if arm == 0 {
                    assert_eq!(
                        super::super::digest_reader(&mut source, size, &stop).unwrap(),
                        expected
                    );
                }
                let mut reader =
                    VerifiedReader::open_with_digest(source, size, expected, &stop, digest)
                        .unwrap();
                let mut scratch = [0u8; BLOCK];
                for part in data.chunks(BLOCK) {
                    reader.read_exact(&mut scratch[..part.len()]).unwrap();
                    assert_eq!(&scratch[..part.len()], part);
                    black_box(&scratch[..part.len()]);
                }
                let ns = start.elapsed().as_nanos();
                assert_eq!(reader.source.read, size * if arm == 0 { 3 } else { 2 });
                elapsed[arm].push(ns);
                println!(
                    "PN_VERIFIED_ADMISSION trial={trial} arm={arm} bytes={} elapsed_ns={ns} exact=true",
                    reader.source.read
                );
            }
        }
        for values in &mut elapsed {
            values.sort_unstable();
        }
        println!(
            "PN_VERIFIED_ADMISSION_RESULT pairs=5 baseline_ns={} candidate_ns={} baseline_bytes={} candidate_bytes={} exact=true",
            elapsed[0][2],
            elapsed[1][2],
            size * 3,
            size * 2
        );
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
