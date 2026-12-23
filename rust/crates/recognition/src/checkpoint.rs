//! Native Basic Pitch checkpoint format. Only trimmed activation windows
//! are reusable; no legacy PNCHK01 block is interpreted as native data.
//! The caller owns the durable store and the exclusive job lease.
use crate::{Activations, HOP, KEPT, PIN, SAMPLE_RATE, check, frames_for};
use pianino_midi::project_file::sha256;
use std::sync::atomic::AtomicBool;

mod parallel;
pub(crate) use parallel::collect_parallel;

pub const MAX_BLOCK: usize = 16 * 1024 * 1024;
pub const MAX_TOTAL: u64 = 192 * 1024 * 1024;
pub const MAX_WINDOWS: usize = 1100;
const MAGIC: &[u8; 8] = b"PNBPCHK1";
const HEADER: usize = 8 + 32 + 4 + 4 + 4 + 32;
const BAD: &str = "Контрольная точка Basic Pitch несовместима или повреждена.";
// Bump this when graph evaluation, PCM preprocessing, geometry or the
// activation representation changes. Decoder-only changes do not change
// activations, but this version conservatively binds the complete pipeline.
const ALGORITHM: &str = "basic-pitch-native-v1";

fn hex(bytes: &[u8; 32]) -> String {
    bytes.iter().map(|n| format!("{n:02x}")).collect()
}

pub struct Identity {
    manifest: Vec<u8>,
    digest: [u8; 32],
    frames: usize,
}

impl Identity {
    /// Bind exact source and job receipts, the pinned model, canonical PCM
    /// bits, algorithm, and runtime family. Hash PCM in bounded blocks so
    /// a 30-minute recording does not need a second full PCM allocation.
    pub fn new(
        job: [u8; 32],
        source: [u8; 32],
        pcm: &[f32],
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        check(stop)?;
        if !(1..=SAMPLE_RATE * 1800).contains(&pcm.len()) {
            return Err(BAD.into());
        }
        let mut chain = b"PNBP-PCM-LE-F32-65536-1".to_vec();
        chain.extend_from_slice(&(pcm.len() as u64).to_le_bytes());
        let mut bytes = Vec::with_capacity(65_536 * 4);
        for chunk in pcm.chunks(65_536) {
            check(stop)?;
            bytes.clear();
            for &sample in chunk {
                if !sample.is_finite() {
                    return Err(BAD.into());
                }
                bytes.extend_from_slice(&sample.to_bits().to_le_bytes());
            }
            chain.extend_from_slice(&sha256(&bytes));
        }
        check(stop)?;
        let frames = frames_for(pcm.len());
        let windows = frames.div_ceil(KEPT);
        if windows == 0 || windows > MAX_WINDOWS {
            return Err(BAD.into());
        }
        let manifest = format!(
            "PIANINO-BASIC-PITCH-CHECKPOINTS-1\nalgorithm={ALGORITHM}\nversion={}\nplatform={}/{}\nprofile={}\njob.sha256={}\nsource.sha256={}\npcm.chain.sha256={}\nmodel.sha256={PIN}\nrate={SAMPLE_RATE}\nsamples={}\nframes={frames}\nwindows={windows}\nhop={HOP}\nkept={KEPT}\nlayout=notes-onsets-f32le\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            if cfg!(debug_assertions) { "debug" } else { "release" },
            hex(&job),
            hex(&source),
            hex(&sha256(&chain)),
            pcm.len()
        )
        .into_bytes();
        let digest = sha256(&manifest);
        Ok(Self {
            manifest,
            digest,
            frames,
        })
    }

    pub fn manifest(&self) -> &[u8] {
        &self.manifest
    }

    pub fn windows(&self) -> usize {
        self.frames.div_ceil(KEPT)
    }

    pub fn frames(&self, index: usize) -> Result<usize, String> {
        if index >= self.windows() {
            return Err(BAD.into());
        }
        Ok(KEPT.min(self.frames - index * KEPT))
    }

    pub fn encoded_size(&self, index: usize) -> Result<usize, String> {
        Ok(HEADER + self.frames(index)? * 88 * 2 * 4)
    }

    pub fn encode(&self, index: usize, map: &Activations) -> Result<Vec<u8>, String> {
        let frames = self.frames(index)?;
        validate(map, frames)?;
        // Keep one exact-size output allocation; fill its checksum after the
        // payload has been written. The PNBPCHK1 wire format is unchanged.
        let size = self.encoded_size(index)?;
        let mut out = Vec::with_capacity(size);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&self.digest);
        out.extend_from_slice(&(index as u32).to_le_bytes());
        out.extend_from_slice(&(frames as u32).to_le_bytes());
        out.extend_from_slice(&((size - HEADER) as u32).to_le_bytes());
        out.extend_from_slice(&[0; 32]);
        for matrix in [&map.notes, &map.onsets] {
            for row in matrix {
                for &value in row {
                    out.extend_from_slice(&value.to_bits().to_le_bytes());
                }
            }
        }
        debug_assert_eq!(out.len(), size);
        let digest = sha256(&out[HEADER..]);
        out[52..HEADER].copy_from_slice(&digest);
        Ok(out)
    }

    pub fn decode(&self, index: usize, bytes: &[u8]) -> Result<Activations, String> {
        let frames = self.frames(index)?;
        let word = |offset: usize| {
            u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize
        };
        if bytes.len() != self.encoded_size(index)?
            || bytes.len() > MAX_BLOCK
            || &bytes[..8] != MAGIC
            || bytes[8..40] != self.digest
            || word(40) != index
            || word(44) != frames
            || word(48) != bytes.len() - HEADER
            || bytes[52..HEADER] != sha256(&bytes[HEADER..])
        {
            return Err(BAD.into());
        }
        let mut values = bytes[HEADER..]
            .chunks_exact(4)
            .map(|v| f32::from_bits(u32::from_le_bytes(v.try_into().unwrap())));
        let mut matrix = || {
            (0..frames)
                .map(|_| std::array::from_fn(|_| values.next().unwrap()))
                .collect::<Vec<[f32; 88]>>()
        };
        let map = Activations {
            notes: matrix(),
            onsets: matrix(),
        };
        validate(&map, frames)?;
        Ok(map)
    }
}

pub(crate) fn validate(map: &Activations, frames: usize) -> Result<(), String> {
    if map.notes.len() != frames
        || map.onsets.len() != frames
        || !map
            .notes
            .iter()
            .chain(&map.onsets)
            .flatten()
            .all(|p| (0.0..=1.0).contains(p))
    {
        return Err(BAD.into());
    }
    Ok(())
}

/// Implementations must reject a corrupt published block, not silently
/// turn it into a cache miss. Save only complete windows.
pub trait Windows {
    /// An exclusive durable store may advertise its verified contiguous
    /// prefix. Unknown or sparse stores keep the original serial path.
    /// A caller must still read every restored block and check absence
    /// immediately before publishing each computed block.
    fn reusable_prefix(&self) -> Option<usize> {
        None
    }
    fn read(&mut self, index: usize) -> Result<Option<Activations>, String>;
    fn save(&mut self, index: usize, map: &Activations) -> Result<(), String>;
}

/// Reassemble in the original timeline order before decoding notes, so
/// a restored window never introduces a second attack at a checkpoint seam.
pub(crate) fn collect(
    samples: usize,
    stop: &AtomicBool,
    mut cache: Option<&mut dyn Windows>,
    mut evaluate: impl FnMut(usize, usize) -> Result<Activations, String>,
    mut progress: impl FnMut(usize, usize, bool),
) -> Result<Activations, String> {
    check(stop)?;
    if !(1..=SAMPLE_RATE * 1800).contains(&samples) {
        return Err(BAD.into());
    }
    let n = frames_for(samples);
    let count = n.div_ceil(KEPT);
    let mut all = Activations {
        notes: Vec::with_capacity(n),
        onsets: Vec::with_capacity(n),
    };
    for i in 0..count {
        check(stop)?;
        let frames = KEPT.min(n - i * KEPT);
        let saved = match cache.as_mut() {
            Some(c) => c.read(i)?,
            None => None,
        };
        let restored = saved.is_some();
        let map = match saved {
            Some(map) => map,
            None => evaluate(i, frames)?,
        };
        check(stop)?;
        validate(&map, frames)?;
        if !restored && let Some(c) = cache.as_mut() {
            c.save(i, &map)?;
        }
        check(stop)?;
        all.notes.extend(map.notes);
        all.onsets.extend(map.onsets);
        progress(i + 1, count, restored);
    }
    check(stop)?;
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, sync::atomic::Ordering};

    fn fake(index: usize, frames: usize) -> Activations {
        Activations {
            notes: (0..frames)
                .map(|row| std::array::from_fn(|pitch| ((index + row + pitch) % 100) as f32 / 100.))
                .collect(),
            onsets: vec![[0.25; 88]; frames],
        }
    }

    #[test]
    fn exact_blocks_bind_source_pcm_model_and_window_geometry() {
        let stop = AtomicBool::new(false);
        let pcm = vec![0.; HOP + 1];
        let id = Identity::new([1; 32], [2; 32], &pcm, &stop).unwrap();
        assert_eq!(id.windows(), 2);
        assert_eq!(id.frames(0).unwrap(), 142);
        assert_eq!(id.frames(1).unwrap(), 1);
        let map = fake(1, 1);
        let bytes = id.encode(1, &map).unwrap();
        let restored = id.decode(1, &bytes).unwrap();
        assert_eq!(map.notes, restored.notes);
        assert_eq!(map.onsets, restored.onsets);
        assert!(id.decode(0, &bytes).is_err());
        assert!(id.decode(2, &bytes).is_err());
        assert!(id.decode(1, &bytes[..bytes.len() - 1]).is_err());
        let mut tampered = bytes.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(id.decode(1, &tampered).is_err());
        let other = Identity::new([1; 32], [3; 32], &pcm, &stop).unwrap();
        assert!(other.decode(1, &bytes).is_err());
        let mut changed = pcm;
        changed[0] = -0.0;
        let other = Identity::new([1; 32], [2; 32], &changed, &stop).unwrap();
        assert!(other.decode(1, &bytes).is_err());
        let mut invalid = fake(0, 1);
        invalid.notes[0][0] = f32::NAN;
        assert!(id.encode(1, &invalid).is_err());
        assert!((MAX_WINDOWS * (HEADER + KEPT * 88 * 2 * 4)) as u64 <= MAX_TOTAL);
    }

    #[test]
    fn single_buffer_writer_preserves_legacy_window_bytes_and_signed_zero() {
        let stop = AtomicBool::new(false);
        let pcm = vec![0.; HOP + 1];
        let id = Identity::new([1; 32], [2; 32], &pcm, &stop).unwrap();
        for index in 0..id.windows() {
            let frames = id.frames(index).unwrap();
            let mut map = fake(index, frames);
            map.notes[0][0] = -0.;
            map.onsets[0][0] = 1.;
            let payload: Vec<u8> = map
                .notes
                .iter()
                .chain(&map.onsets)
                .flatten()
                .flat_map(|value| value.to_le_bytes())
                .collect();
            let mut previous = MAGIC.to_vec();
            previous.extend(id.digest);
            previous.extend((index as u32).to_le_bytes());
            previous.extend((frames as u32).to_le_bytes());
            previous.extend((payload.len() as u32).to_le_bytes());
            previous.extend(sha256(&payload));
            previous.extend(payload);
            let encoded = id.encode(index, &map).unwrap();
            assert_eq!(encoded, previous);
            let decoded = id.decode(index, &previous).unwrap();
            assert_eq!(decoded.notes[0][0].to_bits(), (-0.0f32).to_bits());
            assert_eq!(id.encode(index, &decoded).unwrap(), previous);
        }
    }

    #[derive(Default)]
    struct Store(BTreeMap<usize, Activations>);

    impl Windows for Store {
        fn read(&mut self, i: usize) -> Result<Option<Activations>, String> {
            Ok(self.0.get(&i).map(|map| Activations {
                notes: map.notes.clone(),
                onsets: map.onsets.clone(),
            }))
        }
        fn save(&mut self, i: usize, map: &Activations) -> Result<(), String> {
            if self.0.contains_key(&i) {
                return Err(BAD.into());
            }
            self.0.insert(
                i,
                Activations {
                    notes: map.notes.clone(),
                    onsets: map.onsets.clone(),
                },
            );
            Ok(())
        }
    }

    #[test]
    fn interruption_restores_only_completed_windows_and_keeps_exact_timeline() {
        let stop = AtomicBool::new(false);
        let samples = 2 * HOP + 257;
        let mut store = Store::default();
        let interrupted = collect(
            samples,
            &stop,
            Some(&mut store),
            |i, n| Ok(fake(i, n)),
            |done, _, restored| {
                assert!(!restored);
                if done == 2 {
                    stop.store(true, Ordering::Release);
                }
            },
        );
        assert!(interrupted.is_err());
        assert_eq!(store.0.len(), 2);
        stop.store(false, Ordering::Release);
        let mut calculated = Vec::new();
        let mut observed = Vec::new();
        let resumed = collect(
            samples,
            &stop,
            Some(&mut store),
            |i, n| {
                calculated.push(i);
                Ok(fake(i, n))
            },
            |done, total, restored| observed.push((done, total, restored)),
        )
        .unwrap();
        assert_eq!(calculated, vec![2]);
        assert_eq!(observed, vec![(1, 3, true), (2, 3, true), (3, 3, false)]);
        let fresh = collect(samples, &stop, None, |i, n| Ok(fake(i, n)), |_, _, _| {}).unwrap();
        assert_eq!(resumed.notes, fresh.notes);
        assert_eq!(resumed.onsets, fresh.onsets);
    }
}
