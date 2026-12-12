//! Standard single-track MIDI with a sequencer-specific private meta-event.
//! 22,050 PPQ and 500,000 µs/quarter give exactly one tick per input frame.
//! Generic SMF readers can skip the metadata and play the entire take.

use super::{INVALID, MAX_FRAME, MAX_INPUT, Take};
use crate::project_file::sha256;

const HEAD: &[u8] = b"MThd\0\0\0\x06\0\0\0\x01\x56\x22MTrk";
const TEMPO: &[u8] = b"\0\xff\x51\x03\x07\xa1\x20";
// Delta=0, private meta, 90 bytes: non-commercial ID + schema (7),
// digest (32), original SHA-256 (32), token (8), mask (2), interrupted (1),
// input count (4), last frame (4). All multibyte fields big-endian.
const META: &[u8] = b"\0\xff\x7f\x5a\x7dPNTK01";
const GAP: u64 = (1 << 28) - 1;
const SPACER: [u8; 3] = [0xff, 1, 0]; // Empty text between long rests.

pub(super) struct Track {
    bytes: Vec<u8>,
    cursor: u64,
}

impl Track {
    pub(super) fn new() -> Self {
        let mut bytes = HEAD.to_vec();
        bytes.extend([0; 4]);
        bytes.extend(TEMPO);
        Self { bytes, cursor: 0 }
    }

    pub(super) fn event(&mut self, frame: u64, data: [u8; 3]) {
        let mut delta = frame - self.cursor;
        self.cursor = frame;
        while delta > GAP {
            self.bytes.extend([0xff, 0xff, 0xff, 0x7f]);
            self.bytes.extend(SPACER);
            delta -= GAP;
        }
        for shift in [21, 14, 7] {
            if delta >= (1 << shift) {
                self.bytes.push(0x80 | ((delta >> shift) as u8 & 127));
            }
        }
        self.bytes.push(delta as u8 & 127);
        self.bytes.extend(data);
    }

    pub(super) fn close(mut self, end: u64) -> Vec<u8> {
        self.event(end, [0xff, 0x2f, 0]);
        let len = (self.bytes.len() - HEAD.len() - 4) as u32;
        self.bytes[HEAD.len()..HEAD.len() + 4].copy_from_slice(&len.to_be_bytes());
        self.bytes
    }
}

fn field<const N: usize>(input: &mut &[u8]) -> Result<[u8; N], &'static str> {
    let (x, rest) = input.split_first_chunk::<N>().ok_or(INVALID)?;
    *input = rest;
    Ok(*x)
}

fn delta(input: &mut &[u8]) -> Result<u64, &'static str> {
    let mut value = 0;
    for _ in 0..4 {
        let [x] = field(input)?;
        value = (value << 7) | u64::from(x & 127);
        if x < 128 {
            return Ok(value);
        }
    }
    Err(INVALID)
}

impl Take {
    /// Every timestamp and input byte is kept in the MIDI stream. No shadow
    /// event journal is required. The input count separates synthetic cleanup.
    pub fn smf(&self) -> Result<Vec<u8>, &'static str> {
        let end = self.end.ok_or("Сначала остановите запись")?;
        let count = self.events.partition_point(|e| !e.synthetic);
        let mut track = Track::new();
        track.bytes.extend(META);
        let offset = track.bytes.len();
        track.bytes.extend([0; 32]);
        track.bytes.extend(self.source_sha);
        track.bytes.extend(self.port.to_be_bytes());
        track.bytes.extend(self.channels.to_be_bytes());
        track.bytes.push(u8::from(self.interrupted));
        track.bytes.extend((count as u32).to_be_bytes());
        track.bytes.extend((end as u32).to_be_bytes());
        for e in &self.events {
            track.event(e.frame, e.data);
        }
        let mut bytes = track.close(end);
        let digest = sha256(&bytes[offset + 32..]);
        bytes[offset..offset + 32].copy_from_slice(&digest);
        Ok(bytes)
    }

    /// Strict re-entry for the prototype's own files. Use crate::parse for
    /// general MIDI. Restoring a take never opens or re-selects a device.
    pub fn decode(bytes: &[u8], source_sha: [u8; 32]) -> Result<Self, &'static str> {
        if bytes.len() > crate::MAX_FILE_BYTES {
            return Err(INVALID);
        }
        let mut r = bytes.strip_prefix(HEAD).ok_or(INVALID)?;
        if u32::from_be_bytes(field(&mut r)?) as usize != r.len() {
            return Err(INVALID);
        }
        r = r
            .strip_prefix(TEMPO)
            .and_then(|x| x.strip_prefix(META))
            .ok_or(INVALID)?;
        if field::<32>(&mut r)? != sha256(r) {
            return Err(INVALID);
        }
        if field::<32>(&mut r)? != source_sha {
            return Err("Этот дубль записан для другой композиции");
        }
        let port = u64::from_be_bytes(field(&mut r)?);
        let channels = u16::from_be_bytes(field(&mut r)?);
        let [interrupted] = field(&mut r)?;
        let count = u32::from_be_bytes(field(&mut r)?) as usize;
        let end = u64::from(u32::from_be_bytes(field(&mut r)?));
        if interrupted > 1 || count > MAX_INPUT || end > MAX_FRAME {
            return Err(INVALID);
        }
        let mut take = Self::start(source_sha, port, channels)?;
        let mut frame = 0;
        while take.events.len() < count {
            let dt = delta(&mut r)?;
            frame += dt;
            let data = field(&mut r)?;
            if frame > end {
                return Err(INVALID);
            }
            if data == SPACER && dt == GAP {
                continue;
            }
            if !take.push(port, frame, data)? {
                return Err(INVALID);
            }
        }
        take.finish(end, interrupted != 0);
        // Validate the derived tail and all framing even for a recomputed hash.
        if take.smf()? != bytes {
            return Err(INVALID);
        }
        Ok(take)
    }
}
