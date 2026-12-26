//! Bounded, local Ogg/Vorbis decoding. The vendored Rust Vorbis core
//! receives one validated packet at a time. No OS codec or player is used.
//! Single-stream mono/stereo Vorbis; other Ogg codecs/chains are explicit errors.
#![cfg_attr(not(any(windows, test)), allow(dead_code))]
#[cfg(windows)]
use super::analysis::{Report, ScanProgress};
use super::{BLOCK, stream::Decoder};
#[cfg(any(windows, test))]
use super::{VocalRead, stream::ExactStream};
use lewton::{
    audio::{PreviousWindowRight, read_audio_packet_generic},
    header::{IdentHeader, SetupHeader, read_header_ident, read_header_setup},
};
use pianino_midi::project_file::sha256;
use pianino_output::OperationError;
use pianino_preview::RATE;
use pianino_recognition::dettato::resample::RangeRate;
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    rc::Rc,
    sync::atomic::AtomicBool,
};

const BAD: &str = "Повреждённый или неподдерживаемый Ogg/Vorbis.";
const CANCELLED: &str = "Декодирование OGG отменено.";
const MAX_PACKET: usize = 1024 * 1024;
const MAX_PAGE: usize = 255 * 255;
const MAX_PAGE_BYTES: usize = 27 + 255 + MAX_PAGE;
const MAX_FILE: u64 = 4 * 1024 * 1024 * 1024;
const MAX_EMPTY: usize = 64;

fn check(stop: &AtomicBool) -> Result<(), OperationError> {
    OperationError::check_stop(stop)
}

fn legacy_error(error: OperationError) -> String {
    match error {
        OperationError::Cancelled => CANCELLED.into(),
        OperationError::Fault(error) => error,
    }
}

fn guarded<T>(f: impl FnOnce() -> Result<T, OperationError>) -> Result<T, OperationError> {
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
    fn open(path: &Path) -> Result<Self, OperationError> {
        Self::from_file(File::open(path).map_err(|_| BAD)?)
    }

    fn from_file(mut file: File) -> Result<Self, OperationError> {
        let info = file.metadata().map_err(|_| BAD)?;
        if !info.is_file() || info.len() == 0 || info.len() > MAX_FILE {
            return Err("Недопустимый размер файла OGG.".into());
        }
        file.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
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

    fn next_page(&mut self, partial: bool, stop: &AtomicBool) -> Result<bool, OperationError> {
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
    ) -> Result<Option<PacketMeta>, OperationError> {
        dst.clear();
        self.packet_inner(Some(dst), stop)
    }

    /// The duration/CRC pass only needs framing after the three headers.
    /// Avoid copying every compressed packet into the inspection scratch.
    #[cfg(test)]
    fn skip_packet(&mut self, stop: &AtomicBool) -> Result<Option<PacketMeta>, OperationError> {
        self.packet_inner(None, stop)
    }

    fn packet_inner(
        &mut self,
        mut dst: Option<&mut Vec<u8>>,
        stop: &AtomicBool,
    ) -> Result<Option<PacketMeta>, OperationError> {
        let mut partial = false;
        let mut bytes = 0;
        loop {
            check(stop)?;
            if self.lace == self.count && !self.next_page(partial, stop)? {
                return Ok(None);
            }
            let laces = &self.laces[self.lace..self.count];
            let end = laces.iter().position(|&n| n < 255);
            let segments = end.map_or(laces.len(), |i| i + 1);
            let n: usize = laces[..segments].iter().map(|&n| usize::from(n)).sum();
            bytes += n;
            if bytes > MAX_PACKET {
                return Err("Пакет OGG превышает допустимый размер.".into());
            }
            if let Some(dst) = dst.as_deref_mut() {
                dst.try_reserve(n).map_err(|_| BAD)?;
                dst.extend_from_slice(&self.page[self.offset..self.offset + n]);
            }
            self.offset += n;
            self.lace += segments;
            if end.is_some() {
                let last = self.last_complete == Some(self.lace - 1);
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

fn ident(packet: &[u8]) -> Result<IdentHeader, OperationError> {
    let h = read_header_ident(packet).map_err(|_| BAD)?;
    if !(1..=2).contains(&h.audio_channels) || !(8000..=192_000).contains(&h.audio_sample_rate) {
        return Err("OGG: требуется Vorbis mono/stereo 8–192 кГц.".into());
    }
    Ok(h)
}

fn comment(packet: &[u8]) -> Result<(), OperationError> {
    // Metadata is not retained. Validate all declared lengths before moving
    // the cursor, rather than allocating strings from untrusted u32 counts.
    let mut rest = packet.strip_prefix(b"\x03vorbis").ok_or(BAD)?;
    fn take_u32(rest: &mut &[u8]) -> Result<usize, OperationError> {
        let (head, tail) = rest.split_first_chunk::<4>().ok_or(BAD)?;
        *rest = tail;
        Ok(u32::from_le_bytes(*head) as usize)
    }
    fn skip(rest: &mut &[u8]) -> Result<(), OperationError> {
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
    if rest.first().is_none_or(|n| n & 1 == 0) {
        return Err(BAD.into());
    }
    Ok(())
}

// The complete compressed-only scan is retained as a test oracle.
#[cfg(test)]
fn inspect(path: &Path, stop: &AtomicBool) -> Result<Info, OperationError> {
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
    loop {
        let meta = if number < 3 {
            packets.packet(&mut bytes, stop)?
        } else {
            packets.skip_packet(stop)?
        };
        let Some(meta) = meta else {
            break;
        };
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

/// Discover the duration in a bounded footer read. This is not an
/// acceptance decision: the subsequent full PCM scan still checks every
/// page CRC, serial, sequence, granule, decoded length and physical EOF.
fn inspect_tail(path: &Path, stop: &AtomicBool) -> Result<Info, OperationError> {
    let mut packets = Packets::open(path)?;
    let mut bytes = Vec::new();
    let first = packets.packet(&mut bytes, stop)?.ok_or(BAD)?;
    if first.end || first.granule.is_some_and(|gp| gp != 0) {
        return Err(BAD.into());
    }
    let header = ident(&bytes)?;
    let serial = packets.serial.ok_or(BAD)?;
    footer_info(&mut packets.input, &header, serial, stop)
}

// The packet assembler owns its current page and lacing state. Restore the
// logical buffered-file position after the bounded footer read, so the same
// assembler can continue directly into the remaining headers and PCM.
fn footer_info(
    file: &mut BufReader<File>,
    header: &IdentHeader,
    serial: u32,
    stop: &AtomicBool,
) -> Result<Info, OperationError> {
    let position = file.stream_position().map_err(|_| BAD)?;
    let len = file.get_ref().metadata().map_err(|_| BAD)?.len();
    let count = len.min(MAX_PAGE_BYTES as u64) as usize;
    if count < 28 {
        return Err(BAD.into());
    }
    file.seek(SeekFrom::End(-(count as i64))).map_err(|_| BAD)?;
    let mut tail = vec![0; count];
    file.read_exact(&mut tail).map_err(|_| BAD)?;
    file.seek(SeekFrom::Start(position)).map_err(|_| BAD)?;
    let mut candidates = 0;
    for at in (0..=count - 28).rev() {
        if at % 1024 == 0 {
            check(stop)?;
        }
        let page = &tail[at..];
        // A candidate must end exactly at EOF and belong to this stream.
        // Continuation is allowed, BOS is not.
        if &page[..4] != b"OggS"
            || page[4] != 0
            || page[5] & !5 != 0
            || page[5] & 4 == 0
            || word32(&page[14..18]) != serial
            || word32(&page[18..22]) == 0
        {
            continue;
        }
        let n = usize::from(page[26]);
        let Some(laces) = page.get(27..27 + n) else {
            continue;
        };
        if laces.last().is_none_or(|&v| v == 255) {
            continue;
        }
        let body: usize = laces.iter().map(|&v| usize::from(v)).sum();
        if page.len() != 27 + n + body {
            continue;
        }
        candidates += 1;
        // Limit CRC work even for deliberately ambiguous footer bytes.
        if candidates > 32 {
            return Err(BAD.into());
        }
        if checksum(&[&page[..22], &[0; 4], &page[26..]]) != word32(&page[22..26]) {
            continue;
        }
        let gp = word64(&page[6..14]);
        if gp == 0 || gp > 24 * 3600 * u64::from(header.audio_sample_rate) {
            return Err(BAD.into());
        }
        check(stop)?;
        return Ok(Info {
            rate: header.audio_sample_rate,
            channels: header.audio_channels,
            frames: usize::try_from(gp).map_err(|_| BAD)?,
        });
    }
    Err("Не найдена корректная конечная страница OGG.".into())
}

/// Immutable Vorbis setup and sinc table for a single verified attachment.
/// Repeated seeks still reset overlap state and validate the source headers,
/// but do not parse codebooks or regenerate the coefficients each time.
struct CodecPlan {
    info: Info,
    header: IdentHeader,
    setup: SetupHeader,
    hashes: [[u8; 32]; 3],
    rate: Option<Rc<RangeRate>>,
}

impl CodecPlan {
    fn new(path: &Path, info: Info, stop: &AtomicBool) -> Result<Rc<Self>, OperationError> {
        Self::new_kind(path, info, true, stop)
    }

    fn new_kind(
        path: &Path,
        info: Info,
        resample: bool,
        stop: &AtomicBool,
    ) -> Result<Rc<Self>, OperationError> {
        guarded(|| {
            let mut packets = Packets::open(path)?;
            let mut bytes = Vec::new();
            let first = packets.packet(&mut bytes, stop)?.ok_or(BAD)?;
            let header = ident(&bytes)?;
            if first.end || first.granule.is_some_and(|gp| gp != 0) {
                return Err(BAD.into());
            }
            Self::from_ident(&mut packets, &mut bytes, header, info, resample, stop)
        })
    }

    fn from_ident(
        packets: &mut Packets,
        bytes: &mut Vec<u8>,
        header: IdentHeader,
        info: Info,
        resample: bool,
        stop: &AtomicBool,
    ) -> Result<Rc<Self>, OperationError> {
        if header.audio_sample_rate != info.rate || header.audio_channels != info.channels {
            return Err(BAD.into());
        }
        let mut hashes = [[0; 32]; 3];
        hashes[0] = sha256(bytes);
        let comment_meta = packets.packet(bytes, stop)?.ok_or(BAD)?;
        if comment_meta.end || comment_meta.granule.is_some_and(|gp| gp != 0) {
            return Err(BAD.into());
        }
        comment(bytes)?;
        hashes[1] = sha256(bytes);
        let setup_meta = packets.packet(bytes, stop)?.ok_or(BAD)?;
        if setup_meta.end || setup_meta.granule.is_some_and(|gp| gp != 0) {
            return Err(BAD.into());
        }
        let setup = read_header_setup(
            bytes,
            header.audio_channels,
            (header.blocksize_0, header.blocksize_1),
        )
        .map_err(|_| BAD)?;
        hashes[2] = sha256(bytes);
        let rate = if !resample || info.rate == RATE {
            None
        } else {
            Some(Rc::new(
                RangeRate::new_typed(info.rate, RATE, info.frames, stop)
                    .map_err(super::recognition_error)?,
            ))
        };
        check(stop)?;
        Ok(Rc::new(Self {
            info,
            header,
            setup,
            hashes,
            rate,
        }))
    }
}

struct Native {
    packets: Packets,
    plan: Rc<CodecPlan>,
    previous: PreviousWindowRight,
    bytes: Vec<u8>,
    pending: Vec<f32>,
    cursor: usize,
    produced: usize,
    delivered: usize,
    output_channels: usize,
    info: Info,
    eos: bool,
}

impl Native {
    fn open(path: &Path, plan: Rc<CodecPlan>, stop: &AtomicBool) -> Result<Self, OperationError> {
        Self::open_channels(path, plan, 1, stop)
    }

    fn open_channels(
        path: &Path,
        plan: Rc<CodecPlan>,
        output_channels: usize,
        stop: &AtomicBool,
    ) -> Result<Self, OperationError> {
        let mut packets = Packets::open(path)?;
        let mut bytes = Vec::new();
        for expected in plan.hashes {
            let meta = packets.packet(&mut bytes, stop)?.ok_or(BAD)?;
            if meta.end || meta.granule.is_some_and(|gp| gp != 0) || sha256(&bytes) != expected {
                return Err("Заголовки OGG изменились после проверки.".into());
            }
        }
        check(stop)?;
        Ok(Self::from_validated_packets(
            packets,
            plan,
            bytes,
            output_channels,
        ))
    }

    fn from_validated_packets(
        packets: Packets,
        plan: Rc<CodecPlan>,
        bytes: Vec<u8>,
        output_channels: usize,
    ) -> Self {
        Self {
            packets,
            info: plan.info,
            plan,
            previous: PreviousWindowRight::new(),
            bytes,
            pending: Vec::new(),
            cursor: 0,
            produced: 0,
            delivered: 0,
            output_channels,
            eos: false,
        }
    }

    fn refill(&mut self, stop: &AtomicBool) -> Result<bool, OperationError> {
        self.pending.clear();
        self.cursor = 0;
        if self.eos {
            return Ok(false);
        }
        for _ in 0..MAX_EMPTY {
            let meta = self.packets.packet(&mut self.bytes, stop)?.ok_or(BAD)?;
            let channels: Vec<Vec<f32>> = read_audio_packet_generic(
                &self.plan.header,
                &self.plan.setup,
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
            self.pending
                .try_reserve(count * self.output_channels)
                .map_err(|_| BAD)?;
            if self.output_channels == 2 {
                for i in 0..count {
                    self.pending.push(channels[0][i]);
                    self.pending.push(channels[1][i]);
                }
            } else if channels.len() == 1 {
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

    fn read_exact(&mut self, mut dst: &mut [f32], stop: &AtomicBool) -> Result<(), OperationError> {
        if dst.len() % self.output_channels != 0
            || dst.len() / self.output_channels > self.info.frames.saturating_sub(self.delivered)
        {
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
            self.delivered += n / self.output_channels;
            dst = &mut dst[n..];
        }
        check(stop)
    }

    fn finish(&mut self, stop: &AtomicBool) -> Result<(), OperationError> {
        let mut discard = [0.; BLOCK];
        while self.delivered < self.info.frames {
            let n = (self.info.frames - self.delivered).min(BLOCK / self.output_channels);
            self.read_exact(&mut discard[..n * self.output_channels], stop)?;
        }
        if self.cursor != self.pending.len() {
            return Err(BAD.into());
        }
        // A zero-output final packet may still carry EOS. Execute the
        // refill explicitly rather than hiding its state change in a bool.
        if !self.eos && self.refill(stop)? {
            return Err(BAD.into());
        }
        if !self.eos {
            return Err(BAD.into());
        }
        check(stop)
    }
}

/// Native-rate interleaved float PCM for recognition. This shares the exact
/// packet, CRC, granule and finite-sample validation used by P09, while
/// preserving source channels and bypassing the playback resampler/PCM16 step.
pub(crate) struct NativeReader {
    native: Native,
    failed: bool,
}

impl NativeReader {
    #[cfg(test)]
    pub(crate) fn open(path: &Path, stop: &AtomicBool) -> Result<Self, String> {
        Self::open_file(File::open(path).map_err(|_| BAD)?, stop)
    }

    // Retain the old independent three-pass route as the exact PCM oracle.
    #[cfg(test)]
    pub(crate) fn open_reference(path: &Path, stop: &AtomicBool) -> Result<Self, OperationError> {
        guarded(|| {
            let info = inspect_tail(path, stop)?;
            let plan = CodecPlan::new_kind(path, info, false, stop)?;
            Ok(Self {
                native: Native::open_channels(path, plan, usize::from(info.channels), stop)?,
                failed: false,
            })
        })
    }

    /// One already admitted descriptor, one setup parse, and one continuous
    /// packet assembler. No path reopening between digest, headers and PCM.
    pub(crate) fn open_file(file: File, stop: &AtomicBool) -> Result<Self, String> {
        Self::open_file_typed(file, stop).map_err(legacy_error)
    }

    pub(crate) fn open_file_typed(file: File, stop: &AtomicBool) -> Result<Self, OperationError> {
        guarded(|| {
            check(stop)?;
            let mut packets = Packets::from_file(file)?;
            let mut bytes = Vec::new();
            let first = packets.packet(&mut bytes, stop)?.ok_or(BAD)?;
            if first.end || first.granule.is_some_and(|gp| gp != 0) {
                return Err(BAD.into());
            }
            let header = ident(&bytes)?;
            let serial = packets.serial.ok_or(BAD)?;
            let info = footer_info(&mut packets.input, &header, serial, stop)?;
            let plan = CodecPlan::from_ident(&mut packets, &mut bytes, header, info, false, stop)?;
            Ok(Self {
                native: Native::from_validated_packets(
                    packets,
                    plan,
                    bytes,
                    usize::from(info.channels),
                ),
                failed: false,
            })
        })
    }

    pub(crate) fn rate(&self) -> u32 {
        self.native.info.rate
    }
    pub(crate) fn channels(&self) -> u16 {
        u16::from(self.native.info.channels)
    }

    pub(crate) fn read_frames(
        &mut self,
        dst: &mut [f32],
        stop: &AtomicBool,
    ) -> Result<usize, String> {
        self.read_frames_typed(dst, stop).map_err(legacy_error)
    }

    pub(crate) fn read_frames_typed(
        &mut self,
        dst: &mut [f32],
        stop: &AtomicBool,
    ) -> Result<usize, OperationError> {
        dst.fill(0.);
        let channels = usize::from(self.channels());
        let result = guarded(|| {
            check(stop)?;
            if self.failed
                || dst.is_empty()
                || dst.len() % channels != 0
                || dst.len() / channels > BLOCK
            {
                return Err(BAD.into());
            }
            let count = (dst.len() / channels).min(self.native.info.frames - self.native.delivered);
            self.native.read_exact(&mut dst[..count * channels], stop)?;
            if self.native.delivered == self.native.info.frames {
                self.native.finish(stop)?;
            }
            check(stop)?;
            Ok(count)
        });
        if result.is_err() {
            self.failed = true;
            dst.fill(0.);
        }
        result
    }
}

struct OggDecoder {
    native: Native,
    rate: Option<Rc<RangeRate>>,
    frames: usize,
    at: usize,
    window: Vec<f32>,
    window_start: usize,
    scratch: Box<[f32; BLOCK]>,
    failed: bool,
}

impl OggDecoder {
    #[cfg(test)]
    fn open(path: &Path, plan: Rc<CodecPlan>, stop: &AtomicBool) -> Result<Self, String> {
        Self::open_typed(path, plan, stop).map_err(legacy_error)
    }

    fn open_typed(
        path: &Path,
        plan: Rc<CodecPlan>,
        stop: &AtomicBool,
    ) -> Result<Self, OperationError> {
        guarded(|| {
            let info = plan.info;
            let rate = plan.rate.clone();
            let native = Native::open(path, plan, stop)?;
            let frames = rate.as_deref().map_or(info.frames, RangeRate::frames);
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

    fn fill(&mut self, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, OperationError> {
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
            rate.render_typed(self.at, &self.window, out, stop)
                .map_err(super::recognition_error)?;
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
        self.read_frames_typed(dst, stop).map_err(legacy_error)
    }

    fn read_frames_typed(
        &mut self,
        dst: &mut [i16],
        stop: &AtomicBool,
    ) -> Result<usize, OperationError> {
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
pub(super) fn open_pinned_typed(
    pin: super::super::binding::PinnedSource,
    cached: Option<&Report>,
    stop: &AtomicBool,
    progress: Option<&ScanProgress>,
) -> Result<(impl VocalRead + 'static, Report), OperationError> {
    pin.check_path_typed(stop)?;
    let info = guarded(|| inspect_tail(pin.path(), stop))?;
    let plan = CodecPlan::new(pin.path(), info, stop)?;
    let frames = plan.rate.as_deref().map_or(info.frames, RangeRate::frames) as u64;
    let pin = Rc::new(pin);
    let captured = Rc::clone(&pin);
    let open = move |cancel: &AtomicBool| {
        captured.check_path_typed(cancel)?;
        let decoder = OggDecoder::open_typed(captured.path(), Rc::clone(&plan), cancel)?;
        captured.check_path_typed(cancel)?;
        Ok(decoder)
    };
    let source = if let Some(report) = cached {
        if report.analysis().frames != frames {
            return Err("Длительность OGG изменилась после проверки.".into());
        }
        ExactStream::from_verified_report_typed(open, report.clone(), stop)?
    } else {
        ExactStream::prepare_tracked_typed(open, stop, Some(frames), progress)?
    }
    .with_recent_seek_cache()?;
    pin.check_path_typed(stop)?;
    let report = source.report().clone();
    Ok((source, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::test_fs::TestDir;
    use std::sync::atomic::Ordering;

    const OGG: &[u8] = include_bytes!("../../../../../fixtures/p09/synthetic.ogg");

    #[test]
    fn typed_producer_ogg_reuses_actual_decoder_with_explicit_cancellation() {
        let root = TestDir::new("typed-producer-ogg");
        let path = root.file("source.ogg", OGG);
        let stop = AtomicBool::new(false);
        let info = inspect_tail(&path, &stop).unwrap();
        let plan = CodecPlan::new(&path, info, &stop).unwrap();
        let mut decoder = OggDecoder::open_typed(&path, Rc::clone(&plan), &stop).unwrap();
        let mut out = [99; 137];
        assert_eq!(decoder.read_frames_typed(&mut out, &stop), Ok(137));
        stop.store(true, Ordering::Release);
        assert_eq!(
            decoder.read_frames_typed(&mut out, &stop),
            Err(OperationError::Cancelled)
        );
        assert_eq!(out, [0; 137]);
        assert!(matches!(
            OggDecoder::open_typed(&path, Rc::clone(&plan), &stop),
            Err(OperationError::Cancelled)
        ));
        stop.store(false, Ordering::Release);
        drop(decoder);
        std::fs::write(&path, &OGG[..OGG.len() - 1]).unwrap();
        let mut decoder = OggDecoder::open_typed(&path, plan, &stop).unwrap();
        let failure = loop {
            match decoder.read_frames_typed(&mut out, &stop) {
                Ok(count) => assert_ne!(count, 0, "truncated source cannot complete"),
                Err(error) => break error,
            }
        };
        assert!(matches!(failure, OperationError::Fault(_)));
        assert_eq!(out, [0; 137]);
    }

    #[test]
    fn independent_vorbis_decodes_exact_44100_clock_and_seeks() {
        let stop = AtomicBool::new(false);
        let root = TestDir::new("ogg");
        let path = root.file("voice.ogg", OGG);
        let info = inspect_tail(&path, &stop).unwrap();
        assert_eq!(info, inspect(&path, &stop).unwrap());
        assert_eq!(
            info.frames as u64 * u64::from(RATE) / u64::from(info.rate),
            3528
        );
        let plan = CodecPlan::new(&path, info, &stop).unwrap();
        let mut reader = ExactStream::prepare(
            |cancel: &AtomicBool| OggDecoder::open(&path, Rc::clone(&plan), cancel),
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

    const STEREO: &[u8] = include_bytes!("../../../../../fixtures/p09/stereo-22050.ogg");

    // Repage a setup packet without changing any compressed audio bytes.
    // Every resulting page is independently CRC-valid.
    fn page(template: &[u8], flags: u8, seq: u32, gp: u64, laces: &[u8], body: &[u8]) -> Vec<u8> {
        let mut out = template[..27].to_vec();
        out[5] = flags;
        out[6..14].copy_from_slice(&gp.to_le_bytes());
        out[18..22].copy_from_slice(&seq.to_le_bytes());
        out[22..26].fill(0);
        out[26] = laces.len() as u8;
        out.extend_from_slice(laces);
        out.extend_from_slice(body);
        let crc = checksum(&[&out]);
        out[22..26].copy_from_slice(&crc.to_le_bytes());
        out
    }

    fn split_setup() -> Vec<u8> {
        let mut out = STEREO[..58].to_vec();
        let header = &STEREO[58..85];
        let laces = &STEREO[85..100];
        let body = &STEREO[100..3660];
        let split = usize::from(laces[0]) + usize::from(laces[1]);
        out.extend(page(header, 0, 1, 0, &laces[..2], &body[..split]));
        out.extend(page(header, 1, 2, 0, &laces[2..], &body[split..]));
        for (at, end, seq) in [(3660, 5789, 3), (5789, 6073, 4)] {
            let raw = &STEREO[at..end];
            let count = usize::from(raw[26]);
            out.extend(page(
                raw,
                raw[5],
                seq,
                word64(&raw[6..14]),
                &raw[27..27 + count],
                &raw[27 + count..],
            ));
        }
        out
    }

    #[test]
    fn stereo_vorbis_reuses_plan_across_partitions_and_continued_pages() {
        let root = TestDir::new("ogg-stereo");
        let stop = AtomicBool::new(false);
        let path = root.file("stereo.ogg", STEREO);
        assert_eq!(STEREO.len(), 6073);
        let info = inspect_tail(&path, &stop).unwrap();
        assert_eq!(info, inspect(&path, &stop).unwrap());
        assert_eq!(info.rate, 22050);
        assert_eq!(info.channels, 2);
        assert_eq!(info.frames, 24255);
        let plan = CodecPlan::new(&path, info, &stop).unwrap();
        let mut reader = ExactStream::prepare(
            |cancel: &AtomicBool| OggDecoder::open(&path, Rc::clone(&plan), cancel),
            &stop,
        )
        .unwrap();
        assert_eq!(reader.frames(), 48510);
        let mut full = vec![0; reader.frames() as usize];
        for (i, block) in full.chunks_mut(BLOCK).enumerate() {
            assert_eq!(
                reader.read_at((i * BLOCK) as u64, block, &stop).unwrap(),
                block.len()
            );
        }
        assert!(full.iter().any(|&v| v > 1000));
        assert!(full.iter().any(|&v| v < -1000));
        for start in [44099, 173, 4094, 48509, 0] {
            let mut out = [99; 137];
            let count = (full.len() - start).min(out.len());
            assert_eq!(
                reader.read_at(start as u64, &mut out, &stop).unwrap(),
                count
            );
            assert_eq!(&out[..count], &full[start..start + count]);
            assert!(out[count..].iter().all(|&v| v == 0));
        }
        // Same immutable plan, no duplicate coefficient or setup allocation.
        let repaged = root.file("continued.ogg", &split_setup());
        assert_eq!(inspect(&repaged, &stop).unwrap(), info);
        assert_eq!(inspect_tail(&repaged, &stop).unwrap(), info);
        let mut decoder = OggDecoder::open(&repaged, Rc::clone(&plan), &stop).unwrap();
        assert!(Rc::ptr_eq(&decoder.native.plan, &plan));
        assert!(Rc::ptr_eq(
            decoder.rate.as_ref().unwrap(),
            plan.rate.as_ref().unwrap()
        ));
        let mut at = 0;
        let mut block = [0; 719];
        while at < full.len() {
            let n = decoder.read_frames(&mut block, &stop).unwrap();
            assert_ne!(n, 0);
            assert_eq!(&block[..n], &full[at..at + n]);
            at += n;
        }
        assert_eq!(decoder.read_frames(&mut block, &stop).unwrap(), 0);
        assert_eq!(std::fs::read(path).unwrap(), STEREO);
    }

    #[test]
    fn footer_is_only_a_hint_and_full_decode_rejects_middle_damage() {
        let stop = AtomicBool::new(false);
        let root = TestDir::new("ogg-tail");
        let mut damaged = STEREO.to_vec();
        damaged[4000] ^= 0x80;
        let path = root.file("middle.ogg", &damaged);
        let info = inspect_tail(&path, &stop).unwrap();
        let plan = CodecPlan::new(&path, info, &stop).unwrap();
        assert!(inspect(&path, &stop).is_err());
        assert!(
            ExactStream::prepare(
                |cancel: &AtomicBool| OggDecoder::open(&path, Rc::clone(&plan), cancel),
                &stop,
            )
            .is_err()
        );

        let chain = root.file("chain.ogg", &[STEREO, STEREO].concat());
        let info = inspect_tail(&chain, &stop).unwrap();
        let plan = CodecPlan::new(&chain, info, &stop).unwrap();
        assert!(
            ExactStream::prepare(
                |cancel: &AtomicBool| OggDecoder::open(&chain, Rc::clone(&plan), cancel),
                &stop,
            )
            .is_err()
        );
        let truncated = root.file("tail.ogg", &STEREO[..STEREO.len() - 1]);
        assert!(inspect_tail(&truncated, &stop).is_err());
        stop.store(true, Ordering::Release);
        assert!(inspect_tail(&path, &stop).is_err());
    }

    #[test]
    #[ignore = "real OGG decoder component seek A/B; not physical output"]
    fn measured_exact_recent_ogg_seek() {
        use std::{cell::Cell, hint::black_box, time::Instant};

        let root = TestDir::new("ogg-recent-seek-ab");
        let path = root.file("stereo.ogg", STEREO);
        let stop = AtomicBool::new(false);
        let info = inspect_tail(&path, &stop).unwrap();
        let plan = CodecPlan::new(&path, info, &stop).unwrap();
        let mut oracle = ExactStream::prepare(
            |cancel: &AtomicBool| OggDecoder::open(&path, Rc::clone(&plan), cancel),
            &stop,
        )
        .unwrap();
        let mut expected = vec![0; oracle.frames() as usize];
        for (i, block) in expected.chunks_mut(BLOCK).enumerate() {
            oracle.read_at((i * BLOCK) as u64, block, &stop).unwrap();
        }
        let mut times = [Vec::new(), Vec::new()];
        for pair in 0..5 {
            for arm in [pair % 2, 1 - pair % 2] {
                let opens = Cell::new(0);
                let mut source = ExactStream::prepare(
                    |cancel: &AtomicBool| {
                        opens.set(opens.get() + 1);
                        OggDecoder::open(&path, Rc::clone(&plan), cancel)
                    },
                    &stop,
                )
                .unwrap();
                if arm == 1 {
                    source = source.with_recent_seek_cache().unwrap();
                }
                let mut scratch = [0; BLOCK];
                for at in (0..expected.len()).step_by(BLOCK) {
                    source.read_at(at as u64, &mut scratch, &stop).unwrap();
                }
                let before = opens.get();
                let start = Instant::now();
                for n in 0..48 {
                    let at = if n % 2 == 0 {
                        1000 + n * 71
                    } else {
                        44_000 - n * 83
                    };
                    let count = source
                        .read_at(at as u64, &mut scratch[..137], &stop)
                        .unwrap();
                    assert_eq!(count, 137);
                    assert_eq!(&scratch[..count], &expected[at..at + count]);
                    black_box(&scratch[..count]);
                }
                let ns = start.elapsed().as_nanos();
                let reopened = opens.get() - before;
                if arm == 1 {
                    assert_eq!(reopened, 0);
                } else {
                    assert!(reopened >= 24);
                }
                times[arm].push(ns);
                println!(
                    "PN_P09_RECENT_SEEK pair={pair} arm={arm} queries=48 opens={reopened} elapsed_ns={ns} pcm_exact=true"
                );
            }
        }
        for arm in &mut times {
            arm.sort_unstable();
        }
        println!(
            "PN_P09_RECENT_SEEK_RESULT pairs=5 uncached_ns={} cached_ns={} pcm_exact=true",
            times[0][2], times[1][2]
        );
        assert_eq!(std::fs::read(path).unwrap(), STEREO);
    }

    #[test]
    #[ignore = "short component A/B; not whole-application or physical audio"]
    fn measured_ogg_plan_reuse() {
        use std::hint::black_box;
        use std::time::Instant;

        let stop = AtomicBool::new(false);
        let root = TestDir::new("ogg-plan-cpu");
        let path = root.file("stereo.ogg", STEREO);
        let info = inspect_tail(&path, &stop).unwrap();
        let cached = CodecPlan::new(&path, info, &stop).unwrap();
        let mut reference = [0; 137];
        OggDecoder::open(&path, Rc::clone(&cached), &stop)
            .unwrap()
            .read_frames(&mut reference, &stop)
            .unwrap();
        let mut fresh_ns = Vec::new();
        let mut cached_ns = Vec::new();
        for trial in 0..5 {
            for rebuild in if trial % 2 == 0 {
                [true, false]
            } else {
                [false, true]
            } {
                let start = Instant::now();
                for _ in 0..4 {
                    let plan = if rebuild {
                        CodecPlan::new(&path, info, &stop).unwrap()
                    } else {
                        Rc::clone(&cached)
                    };
                    let mut decoder = OggDecoder::open(&path, plan, &stop).unwrap();
                    let mut block = [0; 137];
                    assert_eq!(decoder.read_frames(&mut block, &stop).unwrap(), block.len());
                    assert_eq!(block, reference);
                    black_box(block);
                }
                let ns = start.elapsed().as_nanos();
                println!(
                    "P09_OGG_PLAN_TRIAL trial={trial} rebuild={rebuild} elapsed_ns={ns} opens=4"
                );
                if rebuild {
                    fresh_ns.push(ns);
                } else {
                    cached_ns.push(ns);
                }
            }
        }
        fresh_ns.sort_unstable();
        cached_ns.sort_unstable();
        println!(
            "P09_OGG_PLAN_RESULT fresh_ns={} cached_ns={} trials=5 opens=4 pcm_exact=true scope=reopen_first_block",
            fresh_ns[2], cached_ns[2]
        );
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
