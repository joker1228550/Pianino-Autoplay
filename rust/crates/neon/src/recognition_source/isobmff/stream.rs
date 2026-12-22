//! Bounded random-access ISO BMFF metadata admission.
//! Only box headers and the required descriptor/sample tables are read.
//! Each of the three active table readers has one sequential 32 KiB page.
//! The old slice verifier remains an independent byte-level oracle.
use super::{BAD, MAX_BOXES, MAX_ENTRIES, Result, aac_config, long, word};
use std::{
    io::{Read, Seek, SeekFrom},
    ops::Range,
    sync::atomic::AtomicBool,
};

const PAGE: usize = 32 * 1024;

#[derive(Clone, Copy, Debug)]
struct Atom {
    kind: [u8; 4],
    start: usize,
    end: usize,
}

impl Atom {
    fn len(self) -> usize {
        self.end - self.start
    }

    fn after(self, bytes: usize) -> Result<Range<usize>> {
        if bytes > self.len() {
            return Err(BAD.into());
        }
        Ok(self.start + bytes..self.end)
    }
}

struct Input<'a, R> {
    file: &'a mut R,
    size: usize,
    stop: &'a AtomicBool,
}

impl<R: Read + Seek> Input<'_, R> {
    fn check(&self) -> Result<()> {
        super::super::check(self.stop)
    }

    fn read(&mut self, at: usize, out: &mut [u8]) -> Result<()> {
        self.check()?;
        if at.checked_add(out.len()).is_none_or(|end| end > self.size) {
            return Err(BAD.into());
        }
        if self.file.seek(SeekFrom::Start(at as u64)).map_err(|_| BAD)? != at as u64 {
            return Err(BAD.into());
        }
        self.file.read_exact(out).map_err(|_| BAD)?;
        self.check()
    }

    fn prefix<const N: usize>(&mut self, atom: Atom) -> Result<[u8; N]> {
        if atom.len() < N {
            return Err(BAD.into());
        }
        let mut bytes = [0; N];
        self.read(atom.start, &mut bytes)?;
        Ok(bytes)
    }

    fn boxes(&mut self, region: Range<usize>) -> Result<Vec<Atom>> {
        if region.start > region.end || region.end > self.size {
            return Err(BAD.into());
        }
        let mut at = region.start;
        let mut result = Vec::new();
        while at < region.end {
            if result.len() >= MAX_BOXES || region.end - at < 8 {
                return Err(BAD.into());
            }
            let mut head = [0; 16];
            self.read(at, &mut head[..8])?;
            let kind = head[4..8].try_into().unwrap();
            let (size, header) = match word(&head, 0)? {
                0 => return Err(BAD.into()),
                1 => {
                    if region.end - at < 16 {
                        return Err(BAD.into());
                    }
                    self.read(at + 8, &mut head[8..])?;
                    (usize::try_from(long(&head, 8)?).map_err(|_| BAD)?, 16)
                }
                size => (size as usize, 8),
            };
            let end = at.checked_add(size).ok_or(BAD)?;
            if size < header || end > region.end {
                return Err(BAD.into());
            }
            result.push(Atom {
                kind,
                start: at + header,
                end,
            });
            at = end;
        }
        Ok(result)
    }

    fn children(&mut self, atom: Atom) -> Result<Vec<Atom>> {
        self.boxes(atom.start..atom.end)
    }

    fn counted(&mut self, atom: Atom) -> Result<Atom> {
        if self.prefix::<8>(atom)? != [0, 0, 0, 0, 0, 0, 0, 1] {
            return Err(BAD.into());
        }
        let children = self.boxes(atom.after(8)?)?;
        match children.as_slice() {
            [only] => Ok(*only),
            _ => Err(BAD.into()),
        }
    }
}

fn one(items: &[Atom], kind: &[u8; 4]) -> Result<Atom> {
    let mut found = items.iter().copied().filter(|atom| &atom.kind == kind);
    let item = found.next().ok_or(BAD)?;
    if found.next().is_some() {
        return Err(BAD.into());
    }
    Ok(item)
}

fn sample_entry(input: &mut Input<'_, impl Read + Seek>, table: Atom, audio: bool) -> Result<()> {
    let entry = input.counted(table)?;
    if input.prefix::<8>(entry)? != [0, 0, 0, 0, 0, 0, 0, 1] {
        return Err(BAD.into());
    }
    let start = if audio {
        let head = input.prefix::<10>(entry)?;
        if entry.kind != *b"mp4a" || head[8..10] != [0, 0] {
            return Err(BAD.into());
        }
        28
    } else {
        if entry.kind != *b"avc1" {
            return Err(BAD.into());
        }
        78
    };
    let fields = input.boxes(entry.after(start)?)?;
    if audio {
        if fields
            .iter()
            .any(|item| !matches!(&item.kind, b"esds" | b"btrt"))
        {
            return Err(BAD.into());
        }
        let config = one(&fields, b"esds")?;
        // Strict AAC grammar: full-box prefix (4), four descriptor headers
        // (up to 5 each), ES fields (3), decoder fields (13), ASC (16)
        // and SL configuration (1). Every accepted descriptor fits 57 bytes.
        let mut bytes = [0; 57];
        let body = bytes.get_mut(..config.len()).ok_or(BAD)?;
        input.read(config.start, body)?;
        aac_config(body)?;
    } else if fields.iter().any(|item| {
        !matches!(
            &item.kind,
            b"avcC" | b"btrt" | b"pasp" | b"colr" | b"clap" | b"fiel"
        )
    }) || input.prefix::<1>(one(&fields, b"avcC")?)? != [1]
    {
        return Err(BAD.into());
    }
    Ok(())
}

/// A sequential fixed-width table. Three independent pages let interleaved
/// sample-size, chunk-offset and run traversal stay bounded without one seek
/// per sample. Cache refill is always a cancellation boundary.
struct Rows {
    start: usize,
    count: usize,
    stride: usize,
    next: usize,
    page_first: usize,
    page_count: usize,
    page: Vec<u8>,
}

impl Rows {
    fn new(start: usize, count: usize, stride: usize, bytes: usize) -> Result<Self> {
        if count == 0
            || count > MAX_ENTRIES
            || !matches!(stride, 4 | 8 | 12)
            || count.checked_mul(stride) != Some(bytes)
        {
            return Err(BAD.into());
        }
        let capacity = (PAGE / stride).min(count) * stride;
        let mut page = Vec::new();
        page.try_reserve_exact(capacity).map_err(|_| BAD)?;
        page.resize(capacity, 0);
        Ok(Self {
            start,
            count,
            stride,
            next: 0,
            page_first: 0,
            page_count: 0,
            page,
        })
    }

    fn table(
        input: &mut Input<'_, impl Read + Seek>,
        atom: Atom,
        stride: usize,
    ) -> Result<Self> {
        let head = input.prefix::<8>(atom)?;
        if head[..4] != [0; 4] {
            return Err(BAD.into());
        }
        let payload = atom.after(8)?;
        Self::new(
            payload.start,
            word(&head, 4)? as usize,
            stride,
            payload.len(),
        )
    }

    fn row(&mut self, input: &mut Input<'_, impl Read + Seek>) -> Result<[u8; 12]> {
        if self.next >= self.count {
            return Err(BAD.into());
        }
        if self.next >= self.page_first + self.page_count {
            self.page_first = self.next;
            self.page_count = (self.count - self.next).min(self.page.len() / self.stride);
            let bytes = self.page_count * self.stride;
            let at = self
                .start
                .checked_add(self.next * self.stride)
                .ok_or(BAD)?;
            input.read(at, &mut self.page[..bytes])?;
        }
        let at = (self.next - self.page_first) * self.stride;
        let mut row = [0; 12];
        row[..self.stride].copy_from_slice(&self.page[at..at + self.stride]);
        self.next += 1;
        Ok(row)
    }
}

#[derive(Clone, Copy)]
struct Run {
    first: usize,
    per_chunk: usize,
}

fn read_run(
    input: &mut Input<'_, impl Read + Seek>,
    rows: &mut Rows,
    previous: usize,
    chunks: usize,
    samples: usize,
) -> Result<Option<Run>> {
    if rows.next == rows.count {
        return Ok(None);
    }
    let row = rows.row(input)?;
    let first = word(&row, 0)? as usize;
    let per_chunk = word(&row, 4)? as usize;
    if first <= previous
        || (previous == 0 && first != 1)
        || first > chunks
        || per_chunk == 0
        || per_chunk > samples
        || word(&row, 8)? != 1
    {
        return Err(BAD.into());
    }
    Ok(Some(Run { first, per_chunk }))
}

fn chunks(
    input: &mut Input<'_, impl Read + Seek>,
    items: &[Atom],
    media: &[Range<usize>],
) -> Result<()> {
    let sizes = one(items, b"stsz")?;
    let head = input.prefix::<12>(sizes)?;
    let fixed = word(&head, 4)? as usize;
    let samples = word(&head, 8)? as usize;
    let payload = sizes.after(12)?;
    if head[..4] != [0; 4]
        || samples == 0
        || samples > MAX_ENTRIES
        || payload.len() != if fixed == 0 { samples * 4 } else { 0 }
    {
        return Err(BAD.into());
    }
    let mut sizes = if fixed == 0 {
        Some(Rows::new(payload.start, samples, 4, payload.len())?)
    } else {
        None
    };
    let mut offsets = items
        .iter()
        .copied()
        .filter(|item| matches!(&item.kind, b"stco" | b"co64"));
    let offset = offsets.next().ok_or(BAD)?;
    if offsets.next().is_some() {
        return Err(BAD.into());
    }
    let stride = if offset.kind == *b"stco" { 4 } else { 8 };
    let mut offsets = Rows::table(input, offset, stride)?;
    let mut runs = Rows::table(input, one(items, b"stsc")?, 12)?;
    let count = offsets.count;
    let mut run = read_run(input, &mut runs, 0, count, samples)?.ok_or(BAD)?;
    let mut next = read_run(input, &mut runs, run.first, count, samples)?;
    let mut sample = 0usize;
    let mut previous_end = 0usize;
    for chunk in 1..=count {
        if next.is_some_and(|n| n.first == chunk) {
            run = next.take().ok_or(BAD)?;
            next = read_run(input, &mut runs, run.first, count, samples)?;
        }
        let end_sample = sample.checked_add(run.per_chunk).ok_or(BAD)?;
        if end_sample > samples {
            return Err(BAD.into());
        }
        let row = offsets.row(input)?;
        let start = if stride == 4 {
            word(&row, 0)? as usize
        } else {
            usize::try_from(long(&row, 0)?).map_err(|_| BAD)?
        };
        let size = if let Some(sizes) = &mut sizes {
            let mut sum = 0usize;
            for _ in sample..end_sample {
                let value = word(&sizes.row(input)?, 0)? as usize;
                if value == 0 {
                    return Err(BAD.into());
                }
                sum = sum.checked_add(value).ok_or(BAD)?;
            }
            sum
        } else {
            fixed.checked_mul(run.per_chunk).ok_or(BAD)?
        };
        let end = start.checked_add(size).ok_or(BAD)?;
        if start < previous_end
            || !media
                .iter()
                .any(|range| start >= range.start && end <= range.end)
        {
            return Err(BAD.into());
        }
        sample = end_sample;
        previous_end = end;
    }
    if sample != samples || next.is_some() || runs.next != runs.count {
        return Err(BAD.into());
    }
    input.check()
}

fn track(
    input: &mut Input<'_, impl Read + Seek>,
    item: Atom,
    media: &[Range<usize>],
) -> Result<bool> {
    let track = input.children(item)?;
    if track
        .iter()
        .any(|item| !matches!(&item.kind, b"tkhd" | b"edts" | b"mdia" | b"udta" | b"free"))
    {
        return Err(BAD.into());
    }
    let mdia = input.children(one(&track, b"mdia")?)?;
    let handler = input.prefix::<12>(one(&mdia, b"hdlr")?)?;
    let audio = match &handler[8..12] {
        b"soun" => true,
        b"vide" => false,
        _ => return Err(BAD.into()),
    };
    let minf = input.children(one(&mdia, b"minf")?)?;
    let dinf = input.children(one(&minf, b"dinf")?)?;
    let reference = input.counted(one(&dinf, b"dref")?)?;
    if reference.kind != *b"url " || reference.len() != 4 || input.prefix::<4>(reference)? != [0, 0, 0, 1] {
        return Err(BAD.into());
    }
    let stbl = input.children(one(&minf, b"stbl")?)?;
    if stbl.iter().any(|item| {
        !matches!(
            &item.kind,
            b"stsd"
                | b"stts"
                | b"ctts"
                | b"stsc"
                | b"stsz"
                | b"stco"
                | b"co64"
                | b"stss"
                | b"sgpd"
                | b"sbgp"
                | b"sdtp"
        )
    }) {
        return Err(BAD.into());
    }
    sample_entry(input, one(&stbl, b"stsd")?, audio)?;
    chunks(input, &stbl, media)?;
    Ok(audio)
}

pub(super) fn verify(
    file: &mut (impl Read + Seek),
    size: u64,
    allow_video: bool,
    stop: &AtomicBool,
    metadata_limit: usize,
) -> Result<()> {
    super::super::check(stop)?;
    let length = usize::try_from(size).map_err(|_| BAD)?;
    if length > super::super::SOURCE_LIMIT
        || file.seek(SeekFrom::End(0)).map_err(|_| BAD)? != size
    {
        return Err(BAD.into());
    }
    let mut input = Input {
        file,
        size: length,
        stop,
    };
    let top = input.boxes(0..length)?;
    if top.first().map(|item| item.kind) != Some(*b"ftyp")
        || top.iter().any(|item| {
            !matches!(
                &item.kind,
                b"ftyp" | b"moov" | b"mdat" | b"free" | b"skip" | b"wide"
            )
        })
    {
        return Err(BAD.into());
    }
    let ftyp = one(&top, b"ftyp")?;
    if !(8..=256).contains(&ftyp.len()) || !ftyp.len().is_multiple_of(4) {
        return Err(BAD.into());
    }
    let moov = one(&top, b"moov")?;
    if moov.len() == 0 || moov.len() > metadata_limit {
        return Err("Таблицы контейнера MP4 превышают допустимый объём.".into());
    }
    let media: Vec<_> = top
        .iter()
        .filter(|item| item.kind == *b"mdat" && item.len() != 0)
        .map(|item| item.start..item.end)
        .collect();
    if media.is_empty() || media.len() > 16 {
        return Err(BAD.into());
    }
    let children = input.children(moov)?;
    if children
        .iter()
        .any(|item| !matches!(&item.kind, b"mvhd" | b"trak" | b"udta" | b"meta" | b"free"))
    {
        return Err(BAD.into());
    }
    let mut audio = 0;
    let mut video = 0;
    for item in children.iter().filter(|item| item.kind == *b"trak") {
        if track(&mut input, *item, &media)? {
            audio += 1;
        } else {
            video += 1;
        }
        if audio > 1 || video > usize::from(allow_video) {
            return Err(BAD.into());
        }
    }
    if audio != 1 {
        return Err(BAD.into());
    }
    input.check()
}
