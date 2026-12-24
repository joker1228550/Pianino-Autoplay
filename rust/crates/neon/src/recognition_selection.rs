//! Exact sample selection before recognition. The existing whole-WAV path is
//! unchanged; a range copies encoded frames without resampling or quantizing.
use std::{
    io::{Read, Seek, SeekFrom},
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

const BAD: &str = "Нужен корректный WAV PCM16/float32 с одним блоком звука.";
const RANGE: &str = "Выберите непустой фрагмент внутри записи, не длиннее 30 минут.";
pub const SOURCE_LIMIT: usize = 512 * 1024 * 1024;
const SOURCE_SECONDS: u64 = 10_800;
const ANALYSIS_SECONDS: u64 = 1800;

/// Native clock of a completely validated source, before range preparation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceGeometry {
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
}

impl SourceGeometry {
    pub fn new(rate: u32, channels: u16, frames: u64) -> Result<Self, &'static str> {
        if !(8000..=192000).contains(&rate)
            || !(1..=2).contains(&channels)
            || frames == 0
            || frames > SOURCE_SECONDS * u64::from(rate)
        {
            return Err(BAD);
        }
        Ok(Self {
            rate,
            channels,
            frames,
        })
    }

    pub fn selection(self, request: Option<Selection>) -> Result<Range<u64>, &'static str> {
        request
            .unwrap_or(Selection {
                start_us: 0,
                end_us: None,
            })
            .frames(self.rate, self.frames)
    }

    /// Display only; selection uses the exact integer source-frame clock.
    pub fn duration_label(self) -> String {
        let milliseconds = self.frames * 1000 / u64::from(self.rate);
        format!(
            "{}:{:02}:{:02}.{:03}",
            milliseconds / 3_600_000,
            milliseconds / 60_000 % 60,
            milliseconds / 1000 % 60,
            milliseconds % 1000
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub start_us: u64,
    pub end_us: Option<u64>,
}

impl Selection {
    /// Empty fields preserve the original, byte-identical whole-WAV route.
    pub fn fields(start: &str, end: &str) -> Result<Option<Self>, &'static str> {
        let start_us = if start.trim().is_empty() {
            0
        } else {
            seconds(start)?
        };
        let end_us = if end.trim().is_empty() {
            None
        } else {
            Some(seconds(end)?)
        };
        if end_us.is_some_and(|end| end <= start_us) {
            return Err(RANGE);
        }
        Ok((start_us != 0 || end_us.is_some()).then_some(Self { start_us, end_us }))
    }

    pub fn arguments(self) -> [String; 2] {
        [
            self.start_us.to_string(),
            self.end_us.map_or_else(|| "end".into(), |n| n.to_string()),
        ]
    }

    pub fn arguments_read(start: &str, end: &str) -> Result<Self, &'static str> {
        let read = |raw: &str| -> Result<u64, &'static str> {
            let n: u64 = raw.parse().map_err(|_| RANGE)?;
            if n > SOURCE_SECONDS * 1_000_000 || n.to_string() != raw {
                return Err(RANGE);
            }
            Ok(n)
        };
        let value = Self {
            start_us: read(start)?,
            end_us: if end == "end" { None } else { Some(read(end)?) },
        };
        if value.end_us.is_some_and(|end| end <= value.start_us) {
            return Err(RANGE);
        }
        Ok(value)
    }

    pub fn frames(self, rate: u32, total: u64) -> Result<Range<u64>, &'static str> {
        // Include precisely the source samples whose timestamps lie in the
        // half-open interval. Integer arithmetic cannot move a boundary by ULP.
        if !(8000..=192_000).contains(&rate)
            || total == 0
            || total > SOURCE_SECONDS * u64::from(rate)
        {
            return Err(RANGE);
        }
        let frame = |us: u64| (u128::from(us) * u128::from(rate)).div_ceil(1_000_000) as u64;
        let start = frame(self.start_us);
        let end = self.end_us.map_or(total, frame);
        if self.start_us > SOURCE_SECONDS * 1_000_000
            || self
                .end_us
                .is_some_and(|end| end > SOURCE_SECONDS * 1_000_000)
            || start >= end
            || end > total
            || end - start > ANALYSIS_SECONDS * u64::from(rate)
        {
            return Err(RANGE);
        }
        Ok(start..end)
    }
}

fn seconds(text: &str) -> Result<u64, &'static str> {
    let text = text.trim();
    if text.is_empty() || text.len() > 20 {
        return Err(RANGE);
    }
    let normalized = text.replace(',', ".");
    let mut parts = normalized.split('.');
    let whole = parts.next().ok_or(RANGE)?;
    let fraction = parts.next().unwrap_or("");
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || fraction.len() > 6
        || !fraction.bytes().all(|b| b.is_ascii_digit())
        || parts.next().is_some()
    {
        return Err(RANGE);
    }
    let digits = fraction.len() as u32;
    let whole: u64 = whole.parse().map_err(|_| RANGE)?;
    let fraction: u64 = if fraction.is_empty() {
        0
    } else {
        fraction.parse().map_err(|_| RANGE)?
    };
    let value = whole
        .checked_mul(1_000_000)
        .and_then(|n| n.checked_add(fraction * 10u64.pow(6 - digits)))
        .ok_or(RANGE)?;
    if value > SOURCE_SECONDS * 1_000_000 {
        return Err(RANGE);
    }
    Ok(value)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub rate: u32,
    pub source_frames: u64,
    pub first: u64,
    pub end: u64,
}

pub struct Prepared {
    pub bytes: Vec<u8>,
    pub span: Span,
}

/// Compute the exact old canonical WAV envelope and borrow the original
/// selected bytes. The header is at most 68 bytes; no PCM copy is needed
/// when revalidating an already stored selection.
struct View<'a> {
    header: Vec<u8>,
    pcm: &'a [u8],
    span: Span,
}

struct FileView {
    header: Vec<u8>,
    data: Range<usize>,
    span: Span,
}

fn layout_view(
    layout: pianino_recognition::audio::SelectionLayout,
    format: &[u8],
    selection: Selection,
) -> Result<FileView, &'static str> {
    let rate = layout.rate;
    let stride = layout.frame_bytes;
    let source_frames = layout.frames;
    let chosen = selection.frames(rate, source_frames)?;
    let first = layout.data.start + chosen.start as usize * stride;
    let end = layout.data.start + chosen.end as usize * stride;
    if end > layout.data.end || first >= end {
        return Err(BAD);
    }
    let pcm_len = end - first;
    let size = 12usize
        .checked_add(8 + format.len())
        .and_then(|n| n.checked_add(8 + pcm_len))
        .ok_or(BAD)?;
    if size > SOURCE_LIMIT {
        return Err(BAD);
    }
    let mut header = Vec::with_capacity(28 + format.len());
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&((size - 8) as u32).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&(format.len() as u32).to_le_bytes());
    header.extend_from_slice(format);
    header.extend_from_slice(b"data");
    header.extend_from_slice(&(pcm_len as u32).to_le_bytes());
    Ok(FileView {
        header,
        data: first..end,
        span: Span {
            rate,
            source_frames,
            first: chosen.start,
            end: chosen.end,
        },
    })
}

fn view(source: &[u8], selection: Selection) -> Result<View<'_>, &'static str> {
    let stop = AtomicBool::new(false);
    let layout = pianino_recognition::audio::selection_layout(source, &stop).map_err(|_| BAD)?;
    let format = &source[layout.format.clone()];
    let view = layout_view(layout, format, selection)?;
    Ok(View {
        header: view.header,
        pcm: &source[view.data],
        span: view.span,
    })
}

fn reader_view(
    input: &mut (impl Read + Seek),
    size: u64,
    selection: Selection,
) -> Result<FileView, &'static str> {
    reader_view_cancellable(input, size, selection, &AtomicBool::new(false))
}

fn reader_view_cancellable(
    input: &mut (impl Read + Seek),
    size: u64,
    selection: Selection,
    stop: &AtomicBool,
) -> Result<FileView, &'static str> {
    let cancelled = || {
        if stop.load(Ordering::Acquire) {
            Err("Проверка исходной записи отменена.")
        } else {
            Ok(())
        }
    };
    cancelled()?;
    let layout = pianino_recognition::audio::selection_layout_reader(input, size, stop)
        .map_err(|_| {
            if stop.load(Ordering::Acquire) {
                "Проверка исходной записи отменена."
            } else {
                BAD
            }
        })?;
    cancelled()?;
    let mut format = [0u8; 40];
    let len = layout.format.len();
    if input
        .seek(SeekFrom::Start(layout.format.start as u64))
        .map_err(|_| BAD)?
        != layout.format.start as u64
    {
        return Err(BAD);
    }
    cancelled()?;
    input.read_exact(&mut format[..len]).map_err(|_| BAD)?;
    cancelled()?;
    let view = layout_view(layout, &format[..len], selection)?;
    if input
        .seek(SeekFrom::Start(view.data.start as u64))
        .map_err(|_| BAD)?
        != view.data.start as u64
    {
        return Err(BAD);
    }
    cancelled()?;
    Ok(view)
}

/// Read-only virtual canonical WAV over the selected source frames.
/// The header is identical to prepare_reader; reads and seeks never
/// expose other frames or RIFF metadata. The caller retains the stable
/// original descriptor and verifies its complete digest independently.
pub struct SelectedReader<'a, R> {
    source: &'a mut R,
    view: FileView,
    position: u64,
    source_position: Option<u64>,
}

impl<'a, R: Read + Seek> SelectedReader<'a, R> {
    pub fn new(input: &'a mut R, size: u64, selection: Selection) -> Result<Self, &'static str> {
        Self::new_cancellable(input, size, selection, &AtomicBool::new(false))
    }

    /// Queue readback must stay cancellable even while scanning RIFF chunks,
    /// before any canonical PCM or digest is exposed.
    pub fn new_cancellable(
        input: &'a mut R,
        size: u64,
        selection: Selection,
        stop: &AtomicBool,
    ) -> Result<Self, &'static str> {
        let view = reader_view_cancellable(input, size, selection, stop)?;
        let source_position = Some(view.data.start as u64);
        Ok(Self {
            source: input,
            view,
            position: 0,
            source_position,
        })
    }

    pub fn byte_len(&self) -> u64 {
        (self.view.header.len() + self.view.data.len()) as u64
    }

    pub fn span(&self) -> Span {
        self.view.span
    }

    /// Return only the already checked canonical envelope and source
    /// byte interval. Consuming the reader releases its source borrow
    /// before a single-pass copy or independent readback.
    pub fn into_geometry(self) -> SelectedGeometry {
        SelectedGeometry {
            header: self.view.header,
            source: self.view.data.start as u64..self.view.data.end as u64,
            span: self.view.span,
        }
    }
}

pub struct SelectedGeometry {
    pub header: Vec<u8>,
    source: Range<u64>,
    pub span: Span,
}

impl SelectedGeometry {
    pub fn byte_len(&self) -> u64 {
        self.header.len() as u64 + self.source.end - self.source.start
    }

    /// Intersection with a bounded source block, relative to that
    /// block. Empty and out-of-range blocks never contribute bytes.
    pub fn intersection(&self, offset: u64, count: usize) -> Option<Range<usize>> {
        let end = offset.checked_add(count as u64)?;
        let first = offset.max(self.source.start);
        let last = end.min(self.source.end);
        (first < last).then(|| (first - offset) as usize..(last - offset) as usize)
    }
}

impl<R: Read + Seek> Read for SelectedReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let limit = self.byte_len();
        if buf.is_empty() || self.position >= limit {
            return Ok(0);
        }
        let header = self.view.header.len() as u64;
        if self.position < header {
            let start = self.position as usize;
            let count = buf.len().min(self.view.header.len() - start);
            buf[..count].copy_from_slice(&self.view.header[start..start + count]);
            self.position += count as u64;
            return Ok(count);
        }
        let offset = self.view.data.start as u64 + self.position - header;
        if self.source_position != Some(offset) {
            self.source_position = None;
            if self.source.seek(SeekFrom::Start(offset))? != offset {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
        }
        // Read/Seek may fail after moving the physical cursor. Never reuse
        // its cached position unless this exact read completed successfully.
        self.source_position = None;
        let count = buf.len().min((limit - self.position) as usize);
        let got = self.source.read(&mut buf[..count])?;
        if got == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        if got > count {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        self.position += got as u64;
        self.source_position = Some(offset + got as u64);
        Ok(got)
    }
}

impl<R: Read + Seek> Seek for SelectedReader<'_, R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let next = match pos {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::Current(n) => i128::from(self.position) + i128::from(n),
            SeekFrom::End(n) => i128::from(self.byte_len()) + i128::from(n),
        };
        self.position = u64::try_from(next).map_err(|_| std::io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

/// Materialize only the exact selected frames. Caller owns the stable
/// descriptor and checks the full original digest independently.
pub fn prepare_reader(
    input: &mut (impl Read + Seek),
    size: u64,
    selection: Selection,
) -> Result<Prepared, &'static str> {
    let view = reader_view(input, size, selection)?;
    let mut bytes = view.header;
    let total = bytes.len() + view.data.len();
    bytes
        .try_reserve_exact(view.data.len())
        .map_err(|_| "Недостаточно памяти для выбранного участка.")?;
    // Bounded reads avoid a second PCM allocation or reading unused audio.
    let mut scratch = [0u8; 65536];
    while bytes.len() < total {
        let n = (total - bytes.len()).min(scratch.len());
        input.read_exact(&mut scratch[..n]).map_err(|_| BAD)?;
        bytes.extend_from_slice(&scratch[..n]);
    }
    validate(&bytes)?;
    Ok(Prepared {
        bytes,
        span: view.span,
    })
}

/// Compare committed selected PCM to its original without reading the
/// whole original into a Vec. The previous exact byte contract is unchanged.
pub fn verify_prepared_reader(
    input: &mut (impl Read + Seek),
    size: u64,
    selection: Selection,
    prepared: &[u8],
) -> Result<Span, &'static str> {
    let view = reader_view(input, size, selection)?;
    if prepared.len() != view.header.len() + view.data.len() || !prepared.starts_with(&view.header)
    {
        return Err(BAD);
    }
    let mut scratch = [0u8; 65536];
    for block in prepared[view.header.len()..].chunks(scratch.len()) {
        input
            .read_exact(&mut scratch[..block.len()])
            .map_err(|_| BAD)?;
        if scratch[..block.len()] != *block {
            return Err(BAD);
        }
    }
    validate(prepared)?;
    Ok(view.span)
}

fn validate(bytes: &[u8]) -> Result<(), &'static str> {
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut checked =
        pianino_recognition::audio::SourceBytes::open(bytes, &stop).map_err(|_| BAD)?;
    checked.validate(&stop).map_err(|_| BAD)
}

pub fn prepare(source: &[u8], selection: Selection) -> Result<Prepared, &'static str> {
    let view = view(source, selection)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(view.header.len() + view.pcm.len())
        .map_err(|_| "Недостаточно памяти для выбранного участка.")?;
    bytes.extend_from_slice(&view.header);
    bytes.extend_from_slice(view.pcm);
    validate(&bytes)?;
    Ok(Prepared {
        bytes,
        span: view.span,
    })
}

/// Re-derive and compare the exact saved header and PCM directly. Neither
/// the original nor the stored selection is modified. Metadata/padding
/// rules and finite-sample validation are identical to prepare().
pub fn verify_prepared(
    source: &[u8],
    selection: Selection,
    prepared: &[u8],
) -> Result<Span, &'static str> {
    let view = view(source, selection)?;
    if prepared.len() != view.header.len() + view.pcm.len()
        || !prepared.starts_with(&view.header)
        || prepared[view.header.len()..] != *view.pcm
    {
        return Err(BAD);
    }
    validate(prepared)?;
    Ok(view.span)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(rate: u32, pcm: &[i16]) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 2).to_le_bytes());
        bytes.extend_from_slice(&[2, 0, 16, 0]);
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&((pcm.len() * 2) as u32).to_le_bytes());
        for x in pcm {
            bytes.extend_from_slice(&x.to_le_bytes());
        }
        let size = (bytes.len() - 8) as u32;
        bytes[4..8].copy_from_slice(&size.to_le_bytes());
        bytes
    }

    #[test]
    fn human_fields_are_exact_bounded_and_preserve_whole() {
        assert_eq!(Selection::fields("", "").unwrap(), None);
        assert_eq!(Selection::fields("0", "").unwrap(), None);
        let value = Selection::fields("1,000001", "2.5").unwrap().unwrap();
        assert_eq!((value.start_us, value.end_us), (1_000_001, Some(2_500_000)));
        let args = value.arguments();
        assert_eq!(
            Selection::arguments_read(&args[0], &args[1]).unwrap(),
            value
        );
        for (a, b) in [
            ("-1", "2"),
            ("1e2", "3"),
            ("1", "1"),
            ("0", "10800.000001"),
            ("0", "NaN"),
            ("0.0000001", "1"),
        ] {
            assert!(Selection::fields(a, b).is_err());
        }
        assert!(Selection::arguments_read("01", "end").is_err());
    }

    #[test]
    fn virtual_range_matches_materialized_bytes_seeks_and_admission() {
        use pianino_recognition::audio;
        let stop = AtomicBool::new(false);
        for rate in [8000, 22050, 44100, 48000, 96000, 192000] {
            let samples: Vec<_> = (0..rate + 113).map(|i| (i % 201 - 100) as i16).collect();
            let source = wav(rate as u32, &samples);
            for request in [
                Selection {
                    start_us: 0,
                    end_us: None,
                },
                Selection {
                    start_us: 10001,
                    end_us: Some(85001),
                },
            ] {
                let expected = prepare(&source, request).unwrap();
                let mut cursor = std::io::Cursor::new(&source);
                let mut selected =
                    SelectedReader::new(&mut cursor, source.len() as u64, request).unwrap();
                let size = selected.byte_len();
                assert_eq!(size, expected.bytes.len() as u64);
                assert_eq!(selected.span(), expected.span);
                assert_eq!(
                    audio::validate_compatible_wav_reader(&mut selected, size, &stop).unwrap(),
                    audio::validate_compatible_wav_bytes(&expected.bytes, &stop).unwrap()
                );
                assert_eq!(
                    audio::validate_selected_wav_reader(&mut selected, size, &stop).unwrap(),
                    (expected.span.end - expected.span.first) as usize
                );
                assert_eq!(
                    audio::assess_reader(&mut selected, size, &stop).unwrap(),
                    audio::assess(&expected.bytes, &stop).unwrap()
                );
                for at in [0, 1, 43, 44, size / 2, size - 1, size, size + 1] {
                    selected.seek(SeekFrom::Start(at)).unwrap();
                    let mut got = Vec::new();
                    selected.by_ref().take(71).read_to_end(&mut got).unwrap();
                    let start = at.min(size) as usize;
                    let end = (start + 71).min(size as usize);
                    assert_eq!(got, expected.bytes[start..end]);
                }
                assert_eq!(selected.seek(SeekFrom::End(-1)).unwrap(), size - 1);
                assert!(selected.seek(SeekFrom::End(-(size as i64) - 1)).is_err());
            }
        }
    }

    #[test]
    fn failed_physical_reads_and_seeks_never_shift_selected_pcm() {
        use std::io::{self, Cursor, ErrorKind};

        struct Faulty {
            inner: Cursor<Vec<u8>>,
            read_fault: bool,
            seek_fault: bool,
        }
        impl Read for Faulty {
            fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
                if std::mem::take(&mut self.read_fault) {
                    self.inner.seek(SeekFrom::Current(3))?;
                    return Err(ErrorKind::Interrupted.into());
                }
                self.inner.read(out)
            }
        }
        impl Seek for Faulty {
            fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
                let at = self.inner.seek(position)?;
                if std::mem::take(&mut self.seek_fault) {
                    return self.inner.seek(SeekFrom::Start(at + 1));
                }
                Ok(at)
            }
        }
        let bytes = wav(8000, &(0..8000).map(|i| i as i16).collect::<Vec<_>>());
        let request = Selection {
            start_us: 10001,
            end_us: Some(85001),
        };
        let expected = prepare(&bytes, request).unwrap();
        let size = bytes.len() as u64;
        let mut input = Faulty {
            inner: Cursor::new(bytes),
            read_fault: false,
            seek_fault: false,
        };
        let mut selected = SelectedReader::new(&mut input, size, request).unwrap();
        let header = selected.view.header.len();
        selected.seek(SeekFrom::Start(header as u64)).unwrap();
        selected.source.read_fault = true;
        let mut pcm = [0; 17];
        // Read::read_exact retries Interrupted. The retry must re-seek
        // to the same logical source byte, not the displaced cursor.
        selected.read_exact(&mut pcm).unwrap();
        assert_eq!(pcm, expected.bytes[header..header + pcm.len()]);
        let at = header + 91;
        selected.seek(SeekFrom::Start(at as u64)).unwrap();
        selected.source.seek_fault = true;
        assert_eq!(
            selected.read(&mut pcm).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        assert_eq!(selected.stream_position().unwrap(), at as u64);
        selected.read_exact(&mut pcm).unwrap();
        assert_eq!(pcm, expected.bytes[at..at + pcm.len()]);
        selected.seek(SeekFrom::Start(0)).unwrap();
        let mut complete = Vec::new();
        selected.read_to_end(&mut complete).unwrap();
        assert_eq!(complete, expected.bytes);
    }

    #[test]
    fn selected_geometry_observes_cancellation_during_riff_directory() {
        use std::io::{self, Cursor};

        struct CancelOnRead<'a> {
            inner: Cursor<Vec<u8>>,
            stop: &'a AtomicBool,
            reads: usize,
        }
        impl Read for CancelOnRead<'_> {
            fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
                self.reads += 1;
                self.stop.store(true, Ordering::Release);
                self.inner.read(out)
            }
        }
        impl Seek for CancelOnRead<'_> {
            fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
                self.inner.seek(position)
            }
        }
        let bytes = wav(8000, &[7; 8000]);
        let size = bytes.len() as u64;
        let request = Selection {
            start_us: 0,
            end_us: None,
        };
        let stop = AtomicBool::new(false);
        let mut source = CancelOnRead {
            inner: Cursor::new(bytes),
            stop: &stop,
            reads: 0,
        };
        assert!(matches!(
            SelectedReader::new_cancellable(&mut source, size, request, &stop),
            Err("Проверка исходной записи отменена.")
        ));
        assert!(source.reads > 0);
        let reads = source.reads;
        assert!(SelectedReader::new_cancellable(&mut source, size, request, &stop).is_err());
        assert_eq!(source.reads, reads);
    }

    #[test]
    fn one_pass_intersections_reconstruct_the_exact_selected_image() {
        let samples: Vec<_> = (0..200_003).map(|i| (i % 20001) as i16).collect();
        let source = wav(48000, &samples);
        let request = Selection {
            start_us: 10001,
            end_us: Some(3900001),
        };
        let expected = prepare(&source, request).unwrap();
        for block in [1usize, 17, 4096, 65536, source.len()] {
            let mut reader = std::io::Cursor::new(&source);
            let geometry = SelectedReader::new(&mut reader, source.len() as u64, request)
                .unwrap()
                .into_geometry();
            assert_eq!(geometry.byte_len(), expected.bytes.len() as u64);
            assert_eq!(geometry.span, expected.span);
            let mut reconstructed = geometry.header.clone();
            for (index, bytes) in source.chunks(block).enumerate() {
                if let Some(part) = geometry.intersection((index * block) as u64, bytes.len()) {
                    reconstructed.extend_from_slice(&bytes[part]);
                }
            }
            assert_eq!(reconstructed, expected.bytes);
            assert!(geometry.intersection(u64::MAX, 1).is_none());
            assert!(geometry.intersection(0, 0).is_none());
        }
    }

    #[test]
    fn range_preserves_encoded_samples_and_original() {
        let samples: Vec<_> = (0..16000).map(|n| (n % 30001) as i16).collect();
        let source = wav(8000, &samples);
        let original = source.clone();
        let prepared = prepare(
            &source,
            Selection {
                start_us: 500_000,
                end_us: Some(1_000_001),
            },
        )
        .unwrap();
        assert_eq!(
            prepared.span,
            Span {
                rate: 8000,
                source_frames: 16000,
                first: 4000,
                end: 8001
            }
        );
        assert_eq!(&prepared.bytes[44..], &source[44 + 4000 * 2..44 + 8001 * 2]);
        assert_eq!(source, original);
        let stop = std::sync::atomic::AtomicBool::new(false);
        let mut a = pianino_recognition::audio::SourceBytes::open(&source, &stop).unwrap();
        let mut b = pianino_recognition::audio::SourceBytes::open(&prepared.bytes, &stop).unwrap();
        assert_eq!(b.frames(), 4001);
        assert_eq!(a.rate(), b.rate());
        a.validate(&stop).unwrap();
        b.validate(&stop).unwrap();
    }

    #[test]
    fn stereo_float_range_preserves_sample_bits_without_quantization() {
        let bits = [
            0x8000_0000u32,
            0x0000_0001,
            0x3f00_0001,
            0xbf00_0001,
            0x3f7f_ffff,
            0x0080_0000,
            0x7f7f_ffff,
            0xff7f_ffff,
        ];
        let mut source = wav(48_000, &[]);
        source[20..24].copy_from_slice(&[3, 0, 2, 0]);
        source[28..32].copy_from_slice(&(48_000u32 * 8).to_le_bytes());
        source[32..36].copy_from_slice(&[8, 0, 32, 0]);
        for bit in bits.into_iter().cycle().take(960) {
            source.extend_from_slice(&bit.to_le_bytes());
        }
        source[40..44].copy_from_slice(&(960u32 * 4).to_le_bytes());
        let size = (source.len() - 8) as u32;
        source[4..8].copy_from_slice(&size.to_le_bytes());
        let selected = prepare(
            &source,
            Selection {
                start_us: 500,
                end_us: Some(1501),
            },
        )
        .unwrap();
        assert_eq!((selected.span.first, selected.span.end), (24, 73));
        assert_eq!(&selected.bytes[20..36], &source[20..36]);
        assert_eq!(&selected.bytes[44..], &source[44 + 24 * 8..44 + 73 * 8]);
    }

    #[test]
    fn source_directory_has_the_same_structural_contract_as_whole_wav() {
        fn append(source: &mut Vec<u8>, name: &[u8; 4], body: &[u8]) {
            source.extend_from_slice(name);
            source.extend_from_slice(&(body.len() as u32).to_le_bytes());
            source.extend_from_slice(body);
            if body.len() & 1 != 0 {
                source.push(0);
            }
            let size = (source.len() - 8) as u32;
            source[4..8].copy_from_slice(&size.to_le_bytes());
        }
        let selection = Selection {
            start_us: 1000,
            end_us: Some(2000),
        };
        let source = wav(8000, &[1; 8000]);
        let stop = std::sync::atomic::AtomicBool::new(false);
        let mut valid = source.clone();
        append(&mut valid, b"fact", &8000u32.to_le_bytes());
        append(&mut valid, b"LIST", b"INFOtitle");
        assert!(pianino_recognition::audio::SourceBytes::open(&valid, &stop).is_ok());
        assert!(prepare(&valid, selection).is_ok());
        let mut invalid = Vec::new();
        for (name, body) in [
            (b"fact", &0u32.to_le_bytes()[..]),
            (b"fact", b"bad"),
            (b"LIST", b"wavl"),
            (b"LIST", b"bad"),
            (b"RIFF", b""),
            (b"RF64", b""),
            (b"\0BAD", b""),
            (b"fmt ", &source[20..36]),
            (b"data", b""),
        ] {
            let mut changed = source.clone();
            append(&mut changed, name, body);
            invalid.push(changed);
        }
        append(&mut valid, b"fact", &8000u32.to_le_bytes());
        invalid.push(valid);
        let mut changed = source[..12].to_vec();
        append(&mut changed, b"data", &source[44..]);
        append(&mut changed, b"fmt ", &source[20..36]);
        invalid.push(changed);
        let mut changed = source;
        for _ in 0..65_535 {
            append(&mut changed, b"JUNK", b"");
        }
        invalid.push(changed);
        for changed in invalid {
            assert!(pianino_recognition::audio::SourceBytes::open(&changed, &stop).is_err());
            assert!(prepare(&changed, selection).is_err());
        }
    }

    #[test]
    fn borrowed_revalidation_matches_canonical_preparation_and_rejects_every_mutated_region() {
        let source = wav(
            48000,
            &(0..48000).map(|i| (i % 751) as i16).collect::<Vec<_>>(),
        );
        for request in [
            Selection {
                start_us: 0,
                end_us: None,
            },
            Selection {
                start_us: 10001,
                end_us: Some(800001),
            },
        ] {
            let selected = prepare(&source, request).unwrap();
            assert_eq!(
                verify_prepared(&source, request, &selected.bytes).unwrap(),
                selected.span
            );
            for i in [0, 4, 20, 24, 40, 44, selected.bytes.len() - 1] {
                let mut changed = selected.bytes.clone();
                changed[i] ^= 1;
                assert!(verify_prepared(&source, request, &changed).is_err());
            }
            let mut changed = selected.bytes.clone();
            changed.push(0);
            assert!(verify_prepared(&source, request, &changed).is_err());
            assert!(
                verify_prepared(
                    &source,
                    request,
                    &selected.bytes[..selected.bytes.len() - 1]
                )
                .is_err()
            );
        }
    }

    #[test]
    fn file_backed_ranges_and_readback_match_original_bytes_and_headers() {
        use std::io::Cursor;
        let source = wav(
            48000,
            &(0..120000).map(|i| (i % 32749) as i16).collect::<Vec<_>>(),
        );
        let size = source.len() as u64;
        for request in [
            Selection {
                start_us: 0,
                end_us: None,
            },
            Selection {
                start_us: 10001,
                end_us: Some(1700001),
            },
        ] {
            let original = prepare(&source, request).unwrap();
            let actual = prepare_reader(&mut Cursor::new(&source), size, request).unwrap();
            assert_eq!(actual.bytes, original.bytes);
            assert_eq!(actual.span, original.span);
            assert_eq!(
                verify_prepared_reader(&mut Cursor::new(&source), size, request, &actual.bytes)
                    .unwrap(),
                actual.span,
            );
            for at in [0, 4, 20, 40, 44, actual.bytes.len() - 1] {
                let mut changed = actual.bytes.clone();
                changed[at] ^= 1;
                assert!(
                    verify_prepared_reader(&mut Cursor::new(&source), size, request, &changed)
                        .is_err()
                );
            }
            assert!(prepare_reader(&mut Cursor::new(&source), size - 1, request).is_err());
        }
    }

    #[test]
    fn source_and_analysis_limits_are_separate() {
        let short = Selection {
            start_us: 10_000_000_000,
            end_us: None,
        };
        assert_eq!(
            short.frames(8000, 10_800 * 8000).unwrap(),
            80_000_000..86_400_000
        );
        assert!(
            Selection {
                start_us: 0,
                end_us: None
            }
            .frames(8000, 1801 * 8000)
            .is_err()
        );
        assert!(short.frames(8000, 9999 * 8000).is_err());
        assert!(
            Selection {
                start_us: 0,
                end_us: Some(2_000_000)
            }
            .frames(8000, 8000)
            .is_err()
        );
    }

    #[test]
    fn malformed_directory_and_unselected_tail_are_not_silently_truncated() {
        let source = wav(8000, &[1; 8000]);
        let selection = Selection {
            start_us: 1000,
            end_us: Some(2000),
        };
        for bytes in [&source[..43], &source[..source.len() - 1]] {
            assert!(prepare(bytes, selection).is_err());
        }
        let mut changed = source.clone();
        changed.extend_from_slice(b"broken");
        let size = (changed.len() - 8) as u32;
        changed[4..8].copy_from_slice(&size.to_le_bytes());
        assert!(prepare(&changed, selection).is_err());
        let mut changed = source;
        changed[20] = 7;
        assert!(prepare(&changed, selection).is_err());
    }
}
