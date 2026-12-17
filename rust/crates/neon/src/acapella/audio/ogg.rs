//! Bounded, local Ogg/Vorbis decoding. The vendored Rust Vorbis core
//! receives one validated packet at a time. No OS codec or player is used.
//! Single-stream mono/stereo Vorbis; other Ogg codecs/chains are explicit errors.
#[cfg(windows)]
use super::analysis::Report;
use super::{
    BLOCK, VocalRead,
    stream::{Decoder, ExactStream},
};
use lewton::{
    audio::{PreviousWindowRight, read_audio_packet_generic},
    header::{IdentHeader, SetupHeader, read_header_ident, read_header_setup},
};
use pianino_preview::RATE;
use pianino_recognition::dettato::resample::RangeRate;
use std::{
    fs::File,
    io::{BufReader, Read},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

const BAD: &str = "Повреждённый или неподдерживаемый Ogg/Vorbis.";
const CANCELLED: &str = "Декодирование OGG отменено.";
const MAX_PACKET: usize = 1024 * 1024;
const MAX_PAGE: usize = 255 * 255;
const MAX_FILE: u64 = 4 * 1024 * 1024 * 1024;
const MAX_EMPTY: usize = 64;

fn check(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(BAD.into()))
}

fn word32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes.try_into().expect("fixed Ogg field"))
}

fn word64(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes.try_into().expect("fixed Ogg field"))
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut r = (i as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            r = (r << 1) ^ if r & 0x8000_0000 != 0 { 0x04c1_1db7 } else { 0 };
            bit += 1;
        }
        table[i] = r;
        i += 1;
    }
    table
}

const CRC: [u32; 256] = crc_table();

fn checksum(parts: &[&[u8]]) -> u32 {
    let mut crc = 0u32;
    for &part in parts {
        for &byte in part {
            crc = (crc << 8) ^ CRC[((crc >> 24) as u8 ^ byte) as usize];
        }
    }
    crc
}

#[derive(Clone, Copy)]
struct PacketMeta {
    granule: Option<u64>,
    end: bool,
}

struct Packets {
    input: BufReader<File>,
    page: Box<[u8; MAX_PAGE]>,
    laces: [u8; 255],
    count: usize,
    lace: usize,
    offset: usize,
    last_complete: Option<usize>,
    granule: Option<u64>,
    serial: Option<u32>,
    sequence: u32,
    end_page: bool,
    ended: bool,
}

impl Packets {
    fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|_| BAD)?;
        let info = file.metadata().map_err(|_| BAD)?;
        if !info.is_file() || info.len() == 0 || info.len() > MAX_FILE {
            return Err("Недопустимый размер файла OGG.".into());
        }
        Ok(Self {
            input: BufReader::new(file),
            page: Box::new([0; MAX_PAGE]),
            laces: [0; 255],
            count: 0,
            lace: 0,
            offset: 0,
            last_complete: None,
            granule: None,
            serial: None,
            sequence: 0,
            end_page: false,
            ended: false,
        })
    }

    fn next_page(&mut self, partial: bool, stop: &AtomicBool) -> Result<bool, String> {
        check(stop)?;
        if self.ended {
            return Ok(false);
        }
        let mut header = [0; 27];
        let n = self.input.read(&mut header[..1]).map_err(|_| BAD)?;
        if self.end_page {
            if n != 0 || partial {
                return Err("Цепочки и данные после конца OGG не поддерживаются.".into());
            }
            self.ended = true;
            return Ok(false);
        }
        if n == 0 {
            return Err(BAD.into());
        }
        self.input.read_exact(&mut header[1..]).map_err(|_| BAD)?;
        if &header[..4] != b"OggS" || header[4] != 0 || header[5] & !7 != 0 {
            return Err(BAD.into());
        }
        let flags = header[5];
        let serial = word32(&header[14..18]);
        let seq = word32(&header[18..22]);
        let first = self.serial.is_none();
        if (flags & 1 != 0) != partial
            || (flags & 2 != 0) != first
            || seq != self.sequence
            || self.serial.is_some_and(|id| id != serial)
        {
            return Err("Нарушена последовательность OGG или выбран составной поток.".into());
        }
        self.serial = Some(serial);
        self.sequence = self.sequence.checked_add(1).ok_or(BAD)?;
        self.count = usize::from(header[26]);
        if self.count == 0 {
            return Err(BAD.into());
        }
        self.input
            .read_exact(&mut self.laces[..self.count])
            .map_err(|_| BAD)?;
        let size = self.laces[..self.count]
            .iter()
            .map(|&n| usize::from(n))
            .sum();
        self.input
            .read_exact(&mut self.page[..size])
            .map_err(|_| BAD)?;
        let stored = word32(&header[22..26]);
        header[22..26].fill(0);
        if checksum(&[&header, &self.laces[..self.count], &self.page[..size]]) != stored {
            return Err("Контрольная сумма страницы OGG не совпадает.".into());
        }
        self.last_complete = self.laces[..self.count].iter().rposition(|&n| n < 255);
        let gp = word64(&header[6..14]);
        self.granule = (gp != u64::MAX).then_some(gp);
        if self.last_complete.is_some() != self.granule.is_some() {
            return Err(BAD.into());
        }
        self.end_page = flags & 4 != 0;
        if self.end_page && self.last_complete != Some(self.count - 1) {
            return Err(BAD.into());
        }
        self.lace = 0;
        self.offset = 0;
        check(stop)?;
        Ok(true)
    }

    fn packet(
        &mut self,
        dst: &mut Vec<u8>,
        stop: &AtomicBool,
    ) -> Result<Option<PacketMeta>, String> {
        dst.clear();
        let mut partial = false;
        loop {
            check(stop)?;
            if self.lace == self.count && !self.next_page(partial, stop)? {
                return Ok(None);
            }
            let n = usize::from(self.laces[self.lace]);
            if dst.len() + n > MAX_PACKET {
                return Err("Пакет OGG превышает допустимый размер.".into());
            }
            dst.try_reserve(n).map_err(|_| BAD)?;
            dst.extend_from_slice(&self.page[self.offset..self.offset + n]);
            self.offset += n;
            let last = self.last_complete == Some(self.lace);
            self.lace += 1;
            if n < 255 {
                return Ok(Some(PacketMeta {
                    granule: if last { self.granule } else { None },
                    end: last && self.end_page,
                }));
            }
            partial = true;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Info {
    rate: u32,
    channels: u8,
    frames: usize,
}

fn ident(packet: &[u8]) -> Result<IdentHeader, String> {
    let h = read_header_ident(packet).map_err(|_| BAD)?;
    if !(1..=2).contains(&h.audio_channels) || !(8000..=192_000).contains(&h.audio_sample_rate) {
        return Err("OGG: требуется Vorbis mono/stereo 8–192 кГц.".into());
    }
    Ok(h)
}

fn comment(packet: &[u8]) -> Result<(), String> {
    // Metadata is not retained. Validate all declared lengths before moving
    // the cursor, rather than allocating strings from untrusted u32 counts.
    let mut rest = packet.strip_prefix(b"\x03vorbis").ok_or(BAD)?;
    fn take_u32(rest: &mut &[u8]) -> Result<usize, String> {
        let (head, tail) = rest.split_first_chunk::<4>().ok_or(BAD)?;
        *rest = tail;
        Ok(u32::from_le_bytes(*head) as usize)
    }
    fn skip(rest: &mut &[u8]) -> Result<(), String> {
        let n = take_u32(rest)?;
        *rest = rest.get(n..).ok_or(BAD)?;
        Ok(())
    }
    skip(&mut rest)?;
    let count = take_u32(&mut rest)?;
    if count > rest.len() / 4 {
        return Err(BAD.into());
    }
    for _ in 0..count {
        skip(&mut rest)?;
    }
    if !rest.first().is_some_and(|n| n & 1 != 0) {
        return Err(BAD.into());
    }
    Ok(())
}

fn inspect(path: &Path, stop: &AtomicBool) -> Result<Info, String> {
    let mut packets = Packets::open(path)?;
    let mut bytes = Vec::new();
    let first = packets.packet(&mut bytes, stop)?.ok_or(BAD)?;
    if first.end {
        return Err(BAD.into());
    }
    let header = ident(&bytes)?;
    let mut number = 1u64;
    let mut previous = 0;
    let mut end = None;
    while let Some(meta) = packets.packet(&mut bytes, stop)? {
        number += 1;
        if number == 2 {
            comment(&bytes)?;
        } else if number == 3 && !bytes.starts_with(b"\x05vorbis") {
            return Err(BAD.into());
        }
        if let Some(gp) = meta.granule {
            if gp < previous || gp > 24 * 3600 * u64::from(header.audio_sample_rate) {
                return Err(BAD.into());
            }
            previous = gp;
        }
        if meta.end {
            end = meta.granule;
        }
    }
    let frames = usize::try_from(end.filter(|&n| n != 0).ok_or(BAD)?).map_err(|_| BAD)?;
    if number < 5 {
        return Err(BAD.into());
    }
    Ok(Info {
        rate: header.audio_sample_rate,
        channels: header.audio_channels,
        frames,
    })
}

struct Native {
    packets: Packets,
    header: IdentHeader,
    setup: SetupHeader,
    previous: PreviousWindowRight,
    bytes: Vec<u8>,
    pending: Vec<f32>,
    cursor: usize,
    produced: usize,
    delivered: usize,
    info: Info,
    eos: bool,
}

impl Native {
    fn open(path: &Path, info: Info, stop: &AtomicBool) -> Result<Self, String> {
        let mut packets = Packets::open(path)?;
        let mut bytes = Vec::new();
        let first = packets.packet(&mut bytes, stop)?.ok_or(BAD)?;
        let header = ident(&bytes)?;
        if first.end
            || header.audio_sample_rate != info.rate
            || header.audio_channels != info.channels
        {
            return Err(BAD.into());
        }
        if packets.packet(&mut bytes, stop)?.ok_or(BAD)?.end {
            return Err(BAD.into());
        }
        comment(&bytes)?;
        if packets.packet(&mut bytes, stop)?.ok_or(BAD)?.end {
            return Err(BAD.into());
        }
        let setup = read_header_setup(
            &bytes,
            header.audio_channels,
            (header.blocksize_0, header.blocksize_1),
        )
        .map_err(|_| BAD)?;
        check(stop)?;
        Ok(Self {
            packets,
            header,
            setup,
            previous: PreviousWindowRight::new(),
            bytes,
            pending: Vec::new(),
            cursor: 0,
            produced: 0,
            delivered: 0,
            info,
            eos: false,
        })
    }

    fn refill(&mut self, stop: &AtomicBool) -> Result<bool, String> {
        self.pending.clear();
        self.cursor = 0;
        if self.eos {
            return Ok(false);
        }
        for _ in 0..MAX_EMPTY {
            let meta = self.packets.packet(&mut self.bytes, stop)?.ok_or(BAD)?;
            let channels: Vec<Vec<f32>> = read_audio_packet_generic(
                &self.header,
                &self.setup,
                &self.bytes,
                &mut self.previous,
            )
            .map_err(|_| BAD)?;
            check(stop)?;
            let n = channels.first().map_or(0, Vec::len);
            if channels.len() != usize::from(self.info.channels)
                || n > 8192
                || channels
                    .iter()
                    .any(|c| c.len() != n || c.iter().any(|s| !s.is_finite()))
            {
                return Err(BAD.into());
            }
            let remaining = self.info.frames.checked_sub(self.produced).ok_or(BAD)?;
            let count = if meta.end {
                if meta.granule != Some(self.info.frames as u64) || remaining > n {
                    return Err(BAD.into());
                }
                self.eos = true;
                if self.packets.packet(&mut self.bytes, stop)?.is_some() {
                    return Err(BAD.into());
                }
                remaining
            } else {
                if n > remaining {
                    return Err(BAD.into());
                }
                n
            };
            self.produced += count;
            if meta.granule.is_some_and(|gp| gp != self.produced as u64) {
                return Err("OGG: позиция PCM не совпадает с granule.".into());
            }
            self.pending.try_reserve(count).map_err(|_| BAD)?;
            if channels.len() == 1 {
                self.pending.extend_from_slice(&channels[0][..count]);
            } else {
                self.pending.extend(
                    channels[0][..count]
                        .iter()
                        .zip(&channels[1][..count])
                        .map(|(&a, &b)| (0.5 * (f64::from(a) + f64::from(b))) as f32),
                );
            }
            if count != 0 || self.eos {
                return Ok(count != 0);
            }
        }
        Err(BAD.into())
    }

    fn read_exact(&mut self, mut dst: &mut [f32], stop: &AtomicBool) -> Result<(), String> {
        if dst.len() > self.info.frames.saturating_sub(self.delivered) {
            return Err(BAD.into());
        }
        while !dst.is_empty() {
            check(stop)?;
            if self.cursor == self.pending.len() && !self.refill(stop)? {
                return Err(BAD.into());
            }
            let n = dst.len().min(self.pending.len() - self.cursor);
            dst[..n].copy_from_slice(&self.pending[self.cursor..self.cursor + n]);
            self.cursor += n;
            self.delivered += n;
            dst = &mut dst[n..];
        }
        check(stop)
    }

    fn finish(&mut self, stop: &AtomicBool) -> Result<(), String> {
        let mut discard = [0.; BLOCK];
        while self.delivered < self.info.frames {
            let n = (self.info.frames - self.delivered).min(BLOCK);
            self.read_exact(&mut discard[..n], stop)?;
        }
        if self.cursor != self.pending.len() || (!self.eos && self.refill(stop)?) || !self.eos {
            return Err(BAD.into());
        }
        check(stop)
    }
}

struct OggDecoder {
    native: Native,
    rate: Option<RangeRate>,
    frames: usize,
    at: usize,
    window: Vec<f32>,
    window_start: usize,
    scratch: Box<[f32; BLOCK]>,
    failed: bool,
}

impl OggDecoder {
    fn open(path: &Path, info: Info, stop: &AtomicBool) -> Result<Self, String> {
        guarded(|| {
            let native = Native::open(path, info, stop)?;
            let rate = if info.rate == RATE {
                None
            } else {
                Some(RangeRate::new(info.rate, RATE, info.frames, stop)?)
            };
            let frames = rate.as_ref().map_or(info.frames, RangeRate::frames);
            let mut window = Vec::new();
            if let Some(rate) = &rate {
                window
                    .try_reserve_exact(rate.window_capacity())
                    .map_err(|_| BAD)?;
            }
            Ok(Self {
                native,
                rate,
                frames,
                at: 0,
                window,
                window_start: 0,
                scratch: Box::new([0.; BLOCK]),
                failed: false,
            })
        })
    }

    fn fill(&mut self, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        check(stop)?;
        if self.failed || dst.len() > BLOCK || dst.is_empty() {
            return Err(BAD.into());
        }
        let count = dst.len().min(self.frames - self.at);
        if count == 0 {
            self.native.finish(stop)?;
            return Ok(0);
        }
        let out = &mut self.scratch[..count];
        if let Some(rate) = &self.rate {
            let needed = rate.source_window(self.at, count)?;
            if needed.start < self.window_start || needed.len() > self.window.capacity() {
                return Err(BAD.into());
            }
            let drop = needed.start - self.window_start;
            if drop <= self.window.len() {
                self.window.copy_within(drop.., 0);
                self.window.truncate(self.window.len() - drop);
            } else {
                self.window.clear();
                let mut discard = [0.; BLOCK];
                while self.native.delivered < needed.start {
                    let n = (needed.start - self.native.delivered).min(BLOCK);
                    self.native.read_exact(&mut discard[..n], stop)?;
                }
            }
            self.window_start = needed.start;
            let old = self.window.len().min(needed.len());
            self.window.truncate(old);
            self.window.resize(needed.len(), 0.);
            self.native.read_exact(&mut self.window[old..], stop)?;
            rate.render(self.at, &self.window, out, stop)?;
        } else {
            self.native.read_exact(out, stop)?;
        }
        self.at += count;
        if self.at == self.frames {
            self.native.finish(stop)?;
        }
        check(stop)?;
        for (dest, &v) in dst.iter_mut().zip(out.iter()) {
            *dest = (v * 32768.).round().clamp(-32768., 32767.) as i16;
        }
        check(stop)?;
        Ok(count)
    }
}

impl Decoder for OggDecoder {
    fn read_frames(&mut self, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        dst.fill(0);
        let result = guarded(|| self.fill(dst, stop));
        if result.is_err() {
            self.failed = true;
            dst.fill(0);
        }
        result
    }
}

#[cfg(windows)]
pub(super) fn open_pinned(
    pin: super::super::binding::PinnedSource,
    stop: &AtomicBool,
) -> Result<(impl VocalRead + 'static, Report), String> {
    pin.check_path(stop)?;
    let info = guarded(|| inspect(pin.path(), stop))?;
    let source = ExactStream::prepare(
        move |cancel: &AtomicBool| {
            pin.check_path(cancel)?;
            let decoder = OggDecoder::open(pin.path(), info, cancel)?;
            pin.check_path(cancel)?;
            Ok(decoder)
        },
        stop,
    )?;
    let report = source.report().clone();
    Ok((source, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::test_fs::TestDir;

    const OGG: &[u8] = include_bytes!("../../../../../fixtures/p09/synthetic.ogg");

    #[test]
    fn independent_vorbis_decodes_exact_44100_clock_and_seeks() {
        let stop = AtomicBool::new(false);
        let root = TestDir::new("ogg");
        let path = root.file("voice.ogg", OGG);
        let info = inspect(&path, &stop).unwrap();
        assert_eq!(
            info.frames as u64 * u64::from(RATE) / u64::from(info.rate),
            3528
        );
        let mut reader = ExactStream::prepare(
            |cancel: &AtomicBool| OggDecoder::open(&path, info, cancel),
            &stop,
        )
        .unwrap();
        assert_eq!(reader.frames(), 3528);
        let mut full = [0; 3528];
        assert_eq!(reader.read_at(0, &mut full, &stop).unwrap(), 3528);
        assert!(full.iter().any(|&s| s != 0));
        for at in [0, 137, 2047, 3510, 10] {
            let mut block = [99; 137];
            let count = (3528 - at).min(137);
            assert_eq!(reader.read_at(at as u64, &mut block, &stop).unwrap(), count);
            assert_eq!(&block[..count], &full[at..at + count]);
            assert!(block[count..].iter().all(|&v| v == 0));
        }
        let mut out = [99; 10];
        stop.store(true, Ordering::Release);
        assert!(reader.read_at(0, &mut out, &stop).is_err());
        assert_eq!(out, [0; 10]);
        assert_eq!(std::fs::read(path).unwrap(), OGG);
    }

    #[test]
    fn malformed_crc_truncation_chain_and_comment_lengths_fail_closed() {
        let stop = AtomicBool::new(false);
        let root = TestDir::new("bad-ogg");
        let mut corrupt = OGG.to_vec();
        corrupt[70] ^= 0x80;
        let chain = [OGG, OGG].concat();
        for (i, data) in [&corrupt[..], &OGG[..OGG.len() - 1], &chain[..]]
            .into_iter()
            .enumerate()
        {
            let path = root.file(&format!("{i}.ogg"), data);
            assert!(inspect(&path, &stop).is_err());
        }
        assert!(comment(b"\x03vorbis\xff\xff\xff\x7f").is_err());
    }
}
