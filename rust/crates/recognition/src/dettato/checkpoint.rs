//! Versioned, bounded post-grouping Dettato segment receipts.
//! Preserve context-local notes and counters before stitching. A checkpoint
//! is never a partial MIDI and is not interchangeable with Basic Pitch.
use super::{Chunk, Track, chunks_at_rate, drums::ModelKind, engine::SegmentInfo};
use crate::check;
use pianino_midi::project_file::{Sha256, sha256};
use std::sync::atomic::AtomicBool;

pub const MAX_BLOCK: usize = 8 * 1024 * 1024;
pub const MAX_TOTAL: u64 = 192 * 1024 * 1024;
pub const MAX_SEGMENTS: usize = 113;
const MAGIC: &[u8; 8] = b"PNDTCHK1";
const HEADER: usize = 8 + 32 + 4 + 32 + 32;
const BAD: &str = "Контрольная точка Dettato повреждена или несовместима.";
// Bump on any graph, frontend, segmentation or decoder change.
const ALGORITHM: &str = "dettato-native-segments-v1";
pub const MODEL_LOCK: &str = "c351993f0a9e176d96cb8c3d6eb2660a19c07f75018ec2f6129c87b0ca7d9605";

pub struct Identity {
    manifest: Vec<u8>,
    digest: [u8; 32],
    chunks: Vec<Chunk>,
    source: (usize, u32, Option<u32>),
    drums_allowed: bool,
}

fn hex(bytes: &[u8; 32]) -> String {
    bytes.iter().map(|n| format!("{n:02x}")).collect()
}

// A specialized research worker must never restore a checkpoint made
// by the portable worker until cross-target resume has been accepted.
// Keep the historical portable manifest byte-for-byte unchanged.
fn compiled_cpu_target() -> &'static str {
    if cfg!(target_feature = "avx2") {
        if cfg!(target_feature = "fma") {
            "avx2-fma"
        } else {
            "avx2-no-fma"
        }
    } else if cfg!(target_feature = "avx") {
        if cfg!(target_feature = "fma") {
            "avx-fma"
        } else {
            "avx-no-fma"
        }
    } else {
        "portable"
    }
}

impl Identity {
    pub fn new(
        job: [u8; 32],
        source: [u8; 32],
        samples: usize,
        rate: u32,
        original_rate: Option<u32>,
    ) -> Result<Self, String> {
        Self::new_for_target(
            job,
            source,
            samples,
            rate,
            original_rate,
            compiled_cpu_target(),
        )
    }

    /// Construct an expected identity for read-only inspection on a
    /// portable CPU. Writers and actual inference must continue to use
    /// new(), which binds the identity to their own compiled target.
    pub fn for_inspection(
        job: [u8; 32],
        source: [u8; 32],
        samples: usize,
        rate: u32,
        original_rate: Option<u32>,
        target: &str,
    ) -> Result<Self, String> {
        Self::new_for_target(job, source, samples, rate, original_rate, target)
    }

    fn new_for_target(
        job: [u8; 32],
        source: [u8; 32],
        samples: usize,
        rate: u32,
        original_rate: Option<u32>,
        target: &str,
    ) -> Result<Self, String> {
        let chunks = chunks_at_rate(samples, rate as usize)?;
        if chunks.len() > MAX_SEGMENTS
            || original_rate.is_some_and(|r| !(8000..=192000).contains(&r))
        {
            return Err(BAD.into());
        }
        if !matches!(
            target,
            "portable" | "avx-no-fma" | "avx-fma" | "avx2-no-fma" | "avx2-fma"
        ) {
            return Err(BAD.into());
        }
        let mut manifest = format!(
            "PIANINO-DETTATO-CHECKPOINTS-1\nalgorithm={ALGORITHM}\nversion={}\nplatform={}/{}\nprofile={}\njob.sha256={}\nsource.sha256={}\nmodels.lock.sha256={MODEL_LOCK}\nrate={rate}\noriginal.rate={}\nsamples={samples}\nsegments={}\nlayout=context-tracks-f64le\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            if cfg!(debug_assertions) { "debug" } else { "release" },
            hex(&job),
            hex(&source),
            original_rate.unwrap_or(0),
            chunks.len()
        ).into_bytes();
        if target != "portable" {
            manifest.extend_from_slice(format!("cpu.target={target}\n").as_bytes());
        }
        Ok(Self {
            digest: sha256(&manifest),
            manifest,
            chunks,
            source: (samples, rate, original_rate),
            drums_allowed: rate >= 40_000 && original_rate.is_some_and(|r| r >= 40_000),
        })
    }

    pub fn manifest(&self) -> &[u8] {
        &self.manifest
    }

    pub fn segments(&self) -> usize {
        self.chunks.len()
    }

    /// Check the complete source clock before reading a reusable prefix.
    /// A matching early PCM context does not prove the selected tail or
    /// rate, and an empty prefix must retain the same identity guarantees.
    /// This adds no field to the historical checkpoint wire format.
    pub fn validate_source(
        &self,
        samples: usize,
        rate: u32,
        original_rate: Option<u32>,
    ) -> Result<(), String> {
        if self.source != (samples, rate, original_rate) {
            return Err(BAD.into());
        }
        Ok(())
    }

    // Validate bounded metadata and compute the exact wire size before
    // allocating. The decoder uses the same layout invariants without
    // constructing and hashing a second copy of a restored checkpoint.
    fn layout_size(
        &self,
        index: usize,
        tracks: &[Track],
        info: &SegmentInfo,
    ) -> Result<usize, String> {
        let chunk = self.chunks.get(index).ok_or(BAD)?;
        if info.core != chunk.core
            || info.context != chunk.context
            || !info.tuning_cents.is_finite()
            || info.router.is_some_and(|r| !(0. ..=1.).contains(&r))
            || info.router.is_some() != info.drum_model.is_some()
            || (!self.drums_allowed && (info.drum_model.is_some() || info.drum_hits != 0))
            || tracks.len() > 1024
        {
            return Err(BAD.into());
        }
        for count in [
            info.transcribed,
            info.repaired,
            info.inserted,
            info.dropped,
            info.merged_duplicates,
            info.drum_hits,
            tracks.len(),
        ] {
            u32::try_from(count).map_err(|_| BAD)?;
        }
        let mut size = HEADER + 8 + 7 * 4 + 1 + 8;
        let mut notes = 0usize;
        let mut drum_hits = 0usize;
        for track in tracks {
            notes = notes
                .checked_add(track.notes.len())
                .filter(|n| *n <= 200_000)
                .ok_or(BAD)?;
            if track.program > 127 || (!self.drums_allowed && track.drum) {
                return Err(BAD.into());
            }
            if track.drum {
                drum_hits += track.notes.len();
            }
            size += 2 + 1 + 4 + track.notes.len() * 32;
            if let Some(name) = &track.name {
                if name.len() > 1024 {
                    return Err(BAD.into());
                }
                size += 4 + name.len();
            }
            if size > MAX_BLOCK {
                return Err(BAD.into());
            }
        }
        if drum_hits != info.drum_hits || (drum_hits > 0 && info.drum_model.is_none()) {
            return Err(BAD.into());
        }
        Ok(size)
    }

    pub fn encode(
        &self,
        index: usize,
        pcm: [u8; 32],
        tracks: &[Track],
        info: &SegmentInfo,
    ) -> Result<Vec<u8>, String> {
        self.encode_cancellable(index, pcm, tracks, info, &AtomicBool::new(false))
    }

    pub fn encode_cancellable(
        &self,
        index: usize,
        pcm: [u8; 32],
        tracks: &[Track],
        info: &SegmentInfo,
        stop: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        self.encode_with(index, pcm, tracks, info, || check(stop))
    }

    fn encode_with(
        &self,
        index: usize,
        pcm: [u8; 32],
        tracks: &[Track],
        info: &SegmentInfo,
        mut allowed: impl FnMut() -> Result<(), String>,
    ) -> Result<Vec<u8>, String> {
        allowed()?;
        let size = self.layout_size(index, tracks, info)?;
        allowed()?;
        let mut out = Vec::with_capacity(size);
        out.extend(MAGIC);
        out.extend(self.digest);
        put(&mut out, index)?;
        out.extend(pcm);
        out.extend([0; 32]);
        out.extend(info.tuning_cents.to_le_bytes());
        for count in [
            info.transcribed,
            info.repaired,
            info.inserted,
            info.dropped,
            info.merged_duplicates,
            info.drum_hits,
            tracks.len(),
        ] {
            put(&mut out, count)?;
        }
        out.push(match info.drum_model {
            None => 0,
            Some(ModelKind::Kit) => 1,
            Some(ModelKind::Orchestral) => 2,
        });
        out.extend(info.router.unwrap_or(0.).to_le_bytes());
        for track in tracks {
            allowed()?;
            out.extend([track.program, u8::from(track.drum)]);
            match &track.name {
                None => out.push(0),
                Some(name) => {
                    out.push(1);
                    put(&mut out, name.len())?;
                    out.extend(name.as_bytes());
                }
            }
            put(&mut out, track.notes.len())?;
            for (i, row) in track.notes.iter().enumerate() {
                if i % 256 == 0 {
                    allowed()?;
                }
                validate_row(row)?;
                for value in row {
                    out.extend(value.to_le_bytes());
                }
            }
        }
        debug_assert_eq!(out.len(), size);
        let digest = payload_digest(&out[HEADER..], &mut allowed)?;
        out[76..HEADER].copy_from_slice(&digest);
        allowed()?;
        Ok(out)
    }

    pub fn decode(
        &self,
        index: usize,
        pcm: [u8; 32],
        bytes: &[u8],
    ) -> Result<(Vec<Track>, SegmentInfo), String> {
        self.decode_cancellable(index, pcm, bytes, &AtomicBool::new(false))
    }

    pub fn decode_cancellable(
        &self,
        index: usize,
        pcm: [u8; 32],
        bytes: &[u8],
        stop: &AtomicBool,
    ) -> Result<(Vec<Track>, SegmentInfo), String> {
        self.decode_with(index, pcm, bytes, || check(stop))
    }

    fn decode_with(
        &self,
        index: usize,
        pcm: [u8; 32],
        bytes: &[u8],
        mut allowed: impl FnMut() -> Result<(), String>,
    ) -> Result<(Vec<Track>, SegmentInfo), String> {
        allowed()?;
        let chunk = self.chunks.get(index).ok_or(BAD)?;
        if bytes.len() < HEADER
            || bytes.len() > MAX_BLOCK
            || &bytes[..8] != MAGIC
            || bytes[8..40] != self.digest
            || bytes[40..44] != (index as u32).to_le_bytes()
            || bytes[44..76] != pcm
            || bytes[76..HEADER] != payload_digest(&bytes[HEADER..], &mut allowed)?
        {
            return Err(BAD.into());
        }
        let mut cursor = Cursor(&bytes[HEADER..]);
        let tuning_cents = cursor.float()?;
        let transcribed = cursor.number()?;
        let repaired = cursor.number()?;
        let inserted = cursor.number()?;
        let dropped = cursor.number()?;
        let merged_duplicates = cursor.number()?;
        let drum_hits = cursor.number()?;
        let n = cursor.number()?;
        if n > 1024 {
            return Err(BAD.into());
        }
        let drum_model = match cursor.byte()? {
            0 => None,
            1 => Some(ModelKind::Kit),
            2 => Some(ModelKind::Orchestral),
            _ => return Err(BAD.into()),
        };
        let score = cursor.float()?;
        let router = drum_model.map(|_| score);
        if drum_model.is_none() && score.to_bits() != 0 {
            return Err(BAD.into());
        }
        let mut tracks = Vec::with_capacity(n);
        let mut total = 0usize;
        for _ in 0..n {
            allowed()?;
            let program = cursor.byte()?;
            let drum = match cursor.byte()? {
                0 => false,
                1 => true,
                _ => return Err(BAD.into()),
            };
            let name = match cursor.byte()? {
                0 => None,
                1 => {
                    let len = cursor.number()?;
                    if len > 1024 {
                        return Err(BAD.into());
                    }
                    Some(
                        std::str::from_utf8(cursor.take(len)?)
                            .map_err(|_| BAD)?
                            .to_owned(),
                    )
                }
                _ => return Err(BAD.into()),
            };
            let count = cursor.number()?;
            total = total
                .checked_add(count)
                .filter(|n| *n <= 200_000)
                .ok_or(BAD)?;
            if count * 32 > cursor.0.len() {
                return Err(BAD.into());
            }
            let mut notes = Vec::with_capacity(count);
            for i in 0..count {
                if i % 256 == 0 {
                    allowed()?;
                }
                let row = [
                    cursor.float()?,
                    cursor.float()?,
                    cursor.float()?,
                    cursor.float()?,
                ];
                validate_row(&row)?;
                notes.push(row);
            }
            tracks.push(Track {
                program,
                drum,
                name,
                notes,
            });
        }
        let info = SegmentInfo {
            core: chunk.core.clone(),
            context: chunk.context.clone(),
            tuning_cents,
            transcribed,
            repaired,
            inserted,
            dropped,
            merged_duplicates,
            drum_hits,
            drum_model,
            router,
        };
        // Fixed-width fields preserve their original bits; flags and UTF-8
        // were parsed canonically, absent router requires positive zero,
        // every note was validated, and the original payload hash was
        // checked above. Shared layout validation rejects the same metadata,
        // count and drum inconsistencies without another serialization.
        if !cursor.0.is_empty() || self.layout_size(index, &tracks, &info)? != bytes.len() {
            return Err(BAD.into());
        }
        allowed()?;
        Ok((tracks, info))
    }
}

// Hash the same historical payload, without an uninterruptible dense
// block pass. No schema, checksum or PCM identity change.
fn payload_digest(
    bytes: &[u8],
    allowed: &mut impl FnMut() -> Result<(), String>,
) -> Result<[u8; 32], String> {
    let mut hash = Sha256::new();
    for block in bytes.chunks(64 * 1024) {
        allowed()?;
        hash.update(block).map_err(|_| BAD)?;
    }
    allowed()?;
    Ok(hash.finish())
}

fn put(out: &mut Vec<u8>, n: usize) -> Result<(), String> {
    let n = u32::try_from(n).map_err(|_| BAD)?;
    out.extend(n.to_le_bytes());
    Ok(())
}

fn validate_row(row: &[f64; 4]) -> Result<(), String> {
    let [on, off, pitch, velocity] = *row;
    if !on.is_finite()
        || !off.is_finite()
        || pitch.fract() != 0.
        || !(0. ..=127.).contains(&pitch)
        || !(1. ..=127.).contains(&velocity)
    {
        return Err(BAD.into());
    }
    Ok(())
}

struct Cursor<'a>(&'a [u8]);
impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let (head, tail) = self.0.split_at_checked(n).ok_or(BAD)?;
        self.0 = tail;
        Ok(head)
    }
    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn number(&mut self) -> Result<usize, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()) as usize)
    }
    fn float(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
}

/// Bind the actual context samples, not just the source filename or mtime.
/// A bounded SHA-256 chain avoids a second full context allocation.
pub fn pcm_digest(pcm: &[f32], stop: &AtomicBool) -> Result<[u8; 32], String> {
    let mut chain = b"PNDT-PCM-F32LE-65536-1".to_vec();
    chain.extend((pcm.len() as u64).to_le_bytes());
    let mut block = Vec::with_capacity(65536 * 4);
    for samples in pcm.chunks(65536) {
        check(stop)?;
        block.clear();
        for sample in samples {
            if !sample.is_finite() {
                return Err(BAD.into());
            }
            block.extend(sample.to_bits().to_le_bytes());
        }
        chain.extend(sha256(&block));
    }
    check(stop)?;
    Ok(sha256(&chain))
}

/// Store implementations must publish atomically under an exclusive job
/// lease, and return an error, not a miss, for a corrupt published block.
pub trait Segments {
    fn read(
        &mut self,
        index: usize,
        pcm: [u8; 32],
    ) -> Result<Option<(Vec<Track>, SegmentInfo)>, String>;
    fn save(
        &mut self,
        index: usize,
        pcm: [u8; 32],
        tracks: &[Track],
        info: &SegmentInfo,
    ) -> Result<(), String>;

    fn read_cancellable(
        &mut self,
        index: usize,
        pcm: [u8; 32],
        stop: &AtomicBool,
    ) -> Result<Option<(Vec<Track>, SegmentInfo)>, String> {
        check(stop)?;
        let value = self.read(index, pcm)?;
        check(stop)?;
        Ok(value)
    }

    fn save_cancellable(
        &mut self,
        index: usize,
        pcm: [u8; 32],
        tracks: &[Track],
        info: &SegmentInfo,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        check(stop)?;
        self.save(index, pcm, tracks, info)?;
        check(stop)
    }
}

#[cfg(test)]
mod cpu_tests {
    use super::*;

    fn fixture_info(id: &Identity) -> SegmentInfo {
        SegmentInfo {
            core: id.chunks[0].core.clone(),
            context: id.chunks[0].context.clone(),
            tuning_cents: -0.,
            transcribed: 1,
            repaired: 1,
            inserted: 0,
            dropped: 0,
            merged_duplicates: 0,
            drum_hits: 0,
            drum_model: None,
            router: None,
        }
    }

    // Independent copy of the historical byte layout for valid fixtures.
    fn legacy_bytes(id: &Identity, pcm: [u8; 32], tracks: &[Track], info: &SegmentInfo) -> Vec<u8> {
        let mut payload = info.tuning_cents.to_le_bytes().to_vec();
        for n in [
            info.transcribed,
            info.repaired,
            info.inserted,
            info.dropped,
            info.merged_duplicates,
            info.drum_hits,
            tracks.len(),
        ] {
            payload.extend((n as u32).to_le_bytes());
        }
        payload.push(match info.drum_model {
            None => 0,
            Some(ModelKind::Kit) => 1,
            Some(ModelKind::Orchestral) => 2,
        });
        payload.extend(info.router.unwrap_or(0.).to_le_bytes());
        for track in tracks {
            payload.extend([track.program, u8::from(track.drum)]);
            match &track.name {
                Some(name) => {
                    payload.push(1);
                    payload.extend((name.len() as u32).to_le_bytes());
                    payload.extend(name.as_bytes());
                }
                None => payload.push(0),
            }
            payload.extend((track.notes.len() as u32).to_le_bytes());
            for row in &track.notes {
                for value in row {
                    payload.extend(value.to_le_bytes());
                }
            }
        }
        let mut bytes = MAGIC.to_vec();
        bytes.extend(id.digest);
        bytes.extend(0u32.to_le_bytes());
        bytes.extend(pcm);
        bytes.extend(sha256(&payload));
        bytes.extend(payload);
        bytes
    }

    #[test]
    fn dense_checkpoint_keeps_exact_legacy_bytes_and_metadata() {
        let id = Identity::new([1; 32], [2; 32], 44100, 44100, Some(44100)).unwrap();
        let mut info = fixture_info(&id);
        info.transcribed = 199999;
        info.repaired = 199999;
        info.drum_hits = 1;
        info.drum_model = Some(ModelKind::Kit);
        info.router = Some(-0.);
        let mut tracks = [
            Track {
                program: 127,
                drum: false,
                name: Some("Пианино".into()),
                notes: vec![[-0., 0.4, 60., 80.]; 199999],
            },
            Track {
                program: 0,
                drum: true,
                name: None,
                notes: vec![[0.1, 0.2, 36., 127.]],
            },
        ];
        let pcm = [3; 32];
        let previous = legacy_bytes(&id, pcm, &tracks, &info);
        let current = id.encode(0, pcm, &tracks, &info).unwrap();
        assert!(previous == current, "historical dense checkpoint differs");
        let (decoded, restored) = id.decode(0, pcm, &previous).unwrap();
        assert_eq!(decoded[0].notes.len(), 199999);
        assert_eq!(decoded[0].notes[0][0].to_bits(), (-0.0f64).to_bits());
        assert_eq!(restored.router.unwrap().to_bits(), (-0.0f64).to_bits());
        assert!(id.encode(0, pcm, &decoded, &restored).unwrap() == previous);
        tracks[0].notes.push([0.1, 0.4, 60., 80.]);
        assert!(id.encode(0, pcm, &tracks, &info).is_err());
    }

    #[test]
    fn checkpoint_cancellation_never_returns_partial_payload_or_tracks() {
        let id = Identity::new([1; 32], [2; 32], 16000, 16000, Some(16000)).unwrap();
        let info = fixture_info(&id);
        let tracks = [Track {
            program: 0,
            drum: false,
            name: Some("Test".into()),
            notes: vec![[0.1, 0.4, 60., 80.]; 4097],
        }];
        let pcm = [3; 32];
        let bytes = legacy_bytes(&id, pcm, &tracks, &info);
        let stop = AtomicBool::new(false);
        assert_eq!(
            id.encode_cancellable(0, pcm, &tracks, &info, &stop)
                .unwrap(),
            bytes
        );
        let (rows, restored) = id.decode_cancellable(0, pcm, &bytes, &stop).unwrap();
        assert_eq!(id.encode(0, pcm, &rows, &restored).unwrap(), bytes);
        let mut checks = 0;
        id.encode_with(0, pcm, &tracks, &info, || {
            checks += 1;
            Ok(())
        })
        .unwrap();
        assert!(checks > 20);
        for boundary in 1..=checks {
            let mut at = 0;
            let result = id.encode_with(0, pcm, &tracks, &info, || {
                at += 1;
                if at == boundary {
                    Err(crate::CANCELLED.into())
                } else {
                    Ok(())
                }
            });
            assert_eq!(result.unwrap_err(), crate::CANCELLED);
            assert_eq!(at, boundary);
        }
        checks = 0;
        id.decode_with(0, pcm, &bytes, || {
            checks += 1;
            Ok(())
        })
        .unwrap();
        assert!(checks > 20);
        for boundary in 1..=checks {
            let mut at = 0;
            let result = id.decode_with(0, pcm, &bytes, || {
                at += 1;
                if at == boundary {
                    Err(crate::CANCELLED.into())
                } else {
                    Ok(())
                }
            });
            assert!(matches!(result, Err(error) if error == crate::CANCELLED));
            assert_eq!(at, boundary);
        }
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(
            id.encode_cancellable(0, pcm, &tracks, &info, &stop)
                .is_err()
        );
        assert!(id.decode_cancellable(0, pcm, &bytes, &stop).is_err());
    }

    #[test]
    fn rehashed_noncanonical_checkpoint_values_remain_refused() {
        let id = Identity::new([1; 32], [2; 32], 16000, 16000, Some(16000)).unwrap();
        let info = fixture_info(&id);
        let tracks = [Track {
            program: 0,
            drum: false,
            name: None,
            notes: vec![[0.1, 0.4, 60., 80.]],
        }];
        let pcm = [3; 32];
        let valid = legacy_bytes(&id, pcm, &tracks, &info);
        assert_eq!(id.encode(0, pcm, &tracks, &info).unwrap(), valid);
        for (offset, change) in [
            (0, f64::NAN.to_le_bytes().to_vec()),
            (28, 1u32.to_le_bytes().to_vec()),
            (32, 1025u32.to_le_bytes().to_vec()),
            (36, vec![1]),
            (37, (-0.0f64).to_le_bytes().to_vec()),
            (45, vec![128]),
            (46, vec![2]),
            (47, vec![2]),
            (48, 200001u32.to_le_bytes().to_vec()),
            (52, f64::INFINITY.to_le_bytes().to_vec()),
            (60, f64::NAN.to_le_bytes().to_vec()),
            (68, 60.5f64.to_le_bytes().to_vec()),
            (76, 0.0f64.to_le_bytes().to_vec()),
        ] {
            let mut invalid = valid.clone();
            invalid[HEADER + offset..HEADER + offset + change.len()].copy_from_slice(&change);
            let digest = sha256(&invalid[HEADER..]);
            invalid[76..HEADER].copy_from_slice(&digest);
            assert!(id.decode(0, pcm, &invalid).is_err(), "offset {offset}");
        }
        let mut trailing = valid;
        trailing.push(0);
        let digest = sha256(&trailing[HEADER..]);
        trailing[76..HEADER].copy_from_slice(&digest);
        assert!(id.decode(0, pcm, &trailing).is_err());
    }

    #[test]
    fn specialized_cpu_checkpoint_cannot_cross_target_boundaries() {
        let make = |target| {
            Identity::new_for_target([1; 32], [2; 32], 16000, 16000, Some(16000), target).unwrap()
        };
        let generic = make("portable");
        let special = make("avx2-no-fma");
        let fused = make("avx2-fma");
        assert!(
            !std::str::from_utf8(generic.manifest())
                .unwrap()
                .contains("cpu.target=")
        );
        assert!(
            std::str::from_utf8(special.manifest())
                .unwrap()
                .ends_with("cpu.target=avx2-no-fma\n")
        );
        assert_ne!(generic.digest, special.digest);
        assert_ne!(special.digest, fused.digest);
        let chunk = &generic.chunks[0];
        let info = SegmentInfo {
            core: chunk.core.clone(),
            context: chunk.context.clone(),
            tuning_cents: 0.,
            transcribed: 1,
            repaired: 1,
            inserted: 0,
            dropped: 0,
            merged_duplicates: 0,
            drum_hits: 0,
            drum_model: None,
            router: None,
        };
        let tracks = [Track {
            program: 0,
            drum: false,
            name: None,
            notes: vec![[0.1, 0.4, 60., 80.]],
        }];
        let pcm = [3; 32];
        let portable_bytes = generic.encode(0, pcm, &tracks, &info).unwrap();
        let special_bytes = special.encode(0, pcm, &tracks, &info).unwrap();
        assert!(generic.decode(0, pcm, &portable_bytes).is_ok());
        assert!(special.decode(0, pcm, &special_bytes).is_ok());
        assert!(special.decode(0, pcm, &portable_bytes).is_err());
        assert!(generic.decode(0, pcm, &special_bytes).is_err());
        assert!(fused.decode(0, pcm, &special_bytes).is_err());
        assert!(
            Identity::new_for_target([1; 32], [2; 32], 16000, 16000, Some(16000), "unknown")
                .is_err()
        );
    }
}
