//! Narrow, self-contained, non-fragmented ISO BMFF admission. Do not send
//! playlists, remote data references, encrypted or ambiguous tracks to the
//! operating-system media source. This is deliberately not a general MP4
//! parser or a decoder. Media Foundation still validates actual AAC and PCM.
use std::{
    io::{Read, Seek, SeekFrom},
    ops::Range,
    sync::atomic::AtomicBool,
};

const BAD: &str =
    "Нужен самостоятельный M4A/MP4: одна AAC-дорожка, без внешних ссылок, шифрования и фрагментов.";
const MAX_BOXES: usize = 8192;
const MAX_ENTRIES: usize = 2_500_000;
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy)]
struct Item<'a> {
    kind: [u8; 4],
    data: &'a [u8],
    start: usize,
}

fn word(bytes: &[u8], at: usize) -> Result<u32> {
    let end = at.checked_add(4).ok_or(BAD)?;
    Ok(u32::from_be_bytes(
        bytes.get(at..end).ok_or(BAD)?.try_into().unwrap(),
    ))
}

fn long(bytes: &[u8], at: usize) -> Result<u64> {
    let end = at.checked_add(8).ok_or(BAD)?;
    Ok(u64::from_be_bytes(
        bytes.get(at..end).ok_or(BAD)?.try_into().unwrap(),
    ))
}

fn boxes(data: &[u8], base: usize) -> Result<Vec<Item<'_>>> {
    let mut at = 0usize;
    let mut result = Vec::new();
    while at < data.len() {
        if result.len() >= MAX_BOXES || data.len() - at < 8 {
            return Err(BAD.into());
        }
        let kind = data[at + 4..at + 8].try_into().unwrap();
        let short = word(data, at)?;
        let (size, header) = match short {
            0 => return Err(BAD.into()),
            1 => (usize::try_from(long(data, at + 8)?).map_err(|_| BAD)?, 16),
            size => (size as usize, 8),
        };
        let end = at.checked_add(size).ok_or(BAD)?;
        if size < header || end > data.len() {
            return Err(BAD.into());
        }
        result.push(Item {
            kind,
            data: &data[at + header..end],
            start: base.checked_add(at + header).ok_or(BAD)?,
        });
        at = end;
    }
    Ok(result)
}

fn children(item: Item<'_>) -> Result<Vec<Item<'_>>> {
    boxes(item.data, item.start)
}

fn one<'a>(items: &[Item<'a>], kind: &[u8; 4]) -> Result<Item<'a>> {
    let mut found = items.iter().copied().filter(|item| &item.kind == kind);
    let item = found.next().ok_or(BAD)?;
    if found.next().is_some() {
        return Err(BAD.into());
    }
    Ok(item)
}

fn counted(item: Item<'_>, count: u32) -> Result<Vec<Item<'_>>> {
    if item.data.get(..4) != Some(&[0, 0, 0, 0]) || word(item.data, 4)? != count {
        return Err(BAD.into());
    }
    let list = boxes(item.data.get(8..).ok_or(BAD)?, item.start + 8)?;
    if list.len() != count as usize {
        return Err(BAD.into());
    }
    Ok(list)
}

// MPEG-4 descriptor lengths are variable-length (up to four 7-bit groups).
// Parse the standard AAC descriptor rather than allow an ES URL or arbitrary
// object type. No interpretation of payload bytes as commands or paths.
fn descriptor<'a>(bytes: &mut &'a [u8], tag: u8) -> Result<&'a [u8]> {
    if bytes.first() != Some(&tag) {
        return Err(BAD.into());
    }
    let mut size = 0usize;
    for i in 1..=4 {
        let value = *bytes.get(i).ok_or(BAD)?;
        size = (size << 7) | usize::from(value & 0x7f);
        if value & 0x80 == 0 {
            let start = i + 1;
            let end = start + size;
            let body = bytes.get(start..end).ok_or(BAD)?;
            *bytes = bytes.get(end..).ok_or(BAD)?;
            return Ok(body);
        }
    }
    Err(BAD.into())
}

fn aac_config(data: &[u8]) -> Result<()> {
    if data.get(..4) != Some(&[0, 0, 0, 0]) {
        return Err(BAD.into());
    }
    let mut outer = &data[4..];
    let es = descriptor(&mut outer, 3)?;
    // No stream dependency, URL, OCR reference or alternate descriptor.
    if !outer.is_empty() || es.len() < 3 || es[2] != 0 {
        return Err(BAD.into());
    }
    let mut es = &es[3..];
    let decoder = descriptor(&mut es, 4)?;
    if decoder.len() < 13 || decoder[0] != 0x40 || decoder[1] >> 2 != 5 {
        return Err(BAD.into());
    }
    let mut decoder = &decoder[13..];
    let config = descriptor(&mut decoder, 5)?;
    // AAC-LC AudioSpecificConfig, common 2- or 5-byte form; native decoder
    // separately verifies the sample rate and channel count. No HE-AAC claim.
    if !(2..=16).contains(&config.len()) || config[0] >> 3 != 2 || !decoder.is_empty() {
        return Err(BAD.into());
    }
    if descriptor(&mut es, 6)? != [2] || !es.is_empty() {
        return Err(BAD.into());
    }
    Ok(())
}

fn sample_entry(table: Item<'_>, audio: bool) -> Result<()> {
    let entries = counted(table, 1)?;
    let entry = entries[0];
    if entry.data.get(..8) != Some(&[0, 0, 0, 0, 0, 0, 0, 1]) {
        return Err(BAD.into());
    }
    let start = if audio {
        if &entry.kind != b"mp4a" || entry.data.get(8..10) != Some(&[0, 0]) {
            return Err(BAD.into());
        }
        28
    } else {
        // Only a conventional H.264 video track is admitted. Never decode it.
        if &entry.kind != b"avc1" {
            return Err(BAD.into());
        }
        78
    };
    let fields = boxes(entry.data.get(start..).ok_or(BAD)?, entry.start + start)?;
    if audio {
        if fields
            .iter()
            .any(|item| !matches!(&item.kind, b"esds" | b"btrt"))
        {
            return Err(BAD.into());
        }
        aac_config(one(&fields, b"esds")?.data)?;
    } else if fields.iter().any(|item| {
        !matches!(
            &item.kind,
            b"avcC" | b"btrt" | b"pasp" | b"colr" | b"clap" | b"fiel"
        )
    }) || one(&fields, b"avcC")?.data.first() != Some(&1)
    {
        return Err(BAD.into());
    }
    Ok(())
}

fn table(item: Item<'_>, stride: usize) -> Result<(&[u8], usize)> {
    if item.data.get(..4) != Some(&[0, 0, 0, 0]) {
        return Err(BAD.into());
    }
    let count = word(item.data, 4)? as usize;
    let payload = item.data.get(8..).ok_or(BAD)?;
    if count == 0 || count > MAX_ENTRIES || payload.len() != count * stride {
        return Err(BAD.into());
    }
    Ok((payload, count))
}

// Bind every sample byte to a real local mdat extent. No sparse external
// references, out-of-file chunk offsets, impossible stsc runs or silent
// acceptance of a truncated encoded tail.
fn chunks(items: &[Item<'_>], media: &[Range<usize>]) -> Result<()> {
    let sizes = one(items, b"stsz")?.data;
    if sizes.get(..4) != Some(&[0, 0, 0, 0]) {
        return Err(BAD.into());
    }
    let fixed = word(sizes, 4)? as usize;
    let samples = word(sizes, 8)? as usize;
    let payload = sizes.get(12..).ok_or(BAD)?;
    if samples == 0
        || samples > MAX_ENTRIES
        || payload.len() != if fixed == 0 { samples * 4 } else { 0 }
    {
        return Err(BAD.into());
    }
    let mut offsets = items
        .iter()
        .copied()
        .filter(|item| matches!(&item.kind, b"stco" | b"co64"));
    let offset = offsets.next().ok_or(BAD)?;
    if offsets.next().is_some() {
        return Err(BAD.into());
    }
    let stride = if &offset.kind == b"stco" { 4 } else { 8 };
    let (offsets, count) = table(offset, stride)?;
    let (runs, run_count) = table(one(items, b"stsc")?, 12)?;
    let mut previous = 0;
    for row in runs.chunks_exact(12) {
        let first = word(row, 0)? as usize;
        let per_chunk = word(row, 4)? as usize;
        if first <= previous
            || (previous == 0 && first != 1)
            || first > count
            || per_chunk == 0
            || per_chunk > samples
            || word(row, 8)? != 1
        {
            return Err(BAD.into());
        }
        previous = first;
    }
    let mut run = 0usize;
    let mut sample = 0usize;
    let mut previous_end = 0usize;
    for (i, bytes) in offsets.chunks_exact(stride).enumerate() {
        if run + 1 < run_count && word(runs, (run + 1) * 12)? as usize == i + 1 {
            run += 1;
        }
        let per_chunk = word(runs, run * 12 + 4)? as usize;
        let end_sample = sample.checked_add(per_chunk).ok_or(BAD)?;
        if end_sample > samples {
            return Err(BAD.into());
        }
        let start = if stride == 4 {
            word(bytes, 0)? as usize
        } else {
            usize::try_from(long(bytes, 0)?).map_err(|_| BAD)?
        };
        let mut size = 0usize;
        if fixed != 0 {
            size = fixed.checked_mul(per_chunk).ok_or(BAD)?;
        } else {
            for n in sample..end_sample {
                let value = word(payload, n * 4)? as usize;
                if value == 0 {
                    return Err(BAD.into());
                }
                size = size.checked_add(value).ok_or(BAD)?;
            }
        }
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
    if sample != samples {
        return Err(BAD.into());
    }
    Ok(())
}

fn track(item: Item<'_>, media: &[Range<usize>]) -> Result<bool> {
    let track = children(item)?;
    if track
        .iter()
        .any(|item| !matches!(&item.kind, b"tkhd" | b"edts" | b"mdia" | b"udta" | b"free"))
    {
        return Err(BAD.into());
    }
    let mdia = children(one(&track, b"mdia")?)?;
    let handler = one(&mdia, b"hdlr")?.data;
    let audio = match handler.get(8..12) {
        Some(b"soun") => true,
        Some(b"vide") => false,
        _ => return Err(BAD.into()),
    };
    let minf = children(one(&mdia, b"minf")?)?;
    let dinf = children(one(&minf, b"dinf")?)?;
    let references = counted(one(&dinf, b"dref")?, 1)?;
    if references[0].kind != *b"url " || references[0].data != [0, 0, 0, 1] {
        return Err(BAD.into());
    }
    let stbl = children(one(&minf, b"stbl")?)?;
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
    sample_entry(one(&stbl, b"stsd")?, audio)?;
    chunks(&stbl, media)?;
    Ok(audio)
}

pub(super) fn verify(bytes: &[u8], allow_video: bool) -> Result<()> {
    let top = boxes(bytes, 0)?;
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
    let ftyp = one(&top, b"ftyp")?.data;
    if ftyp.len() < 8 || ftyp.len() > 256 || !ftyp.len().is_multiple_of(4) {
        return Err(BAD.into());
    }
    let media: Vec<_> = top
        .iter()
        .filter(|item| &item.kind == b"mdat" && !item.data.is_empty())
        .map(|item| item.start..item.start + item.data.len())
        .collect();
    if media.is_empty() || media.len() > 16 {
        return Err(BAD.into());
    }
    verify_tracks(one(&top, b"moov")?, &media, allow_video)
}

fn verify_tracks(item: Item<'_>, media: &[Range<usize>], allow_video: bool) -> Result<()> {
    let moov = children(item)?;
    if moov
        .iter()
        .any(|item| !matches!(&item.kind, b"mvhd" | b"trak" | b"udta" | b"meta" | b"free"))
    {
        return Err(BAD.into());
    }
    let mut audio = 0;
    let mut video = 0;
    for item in moov.iter().filter(|item| &item.kind == b"trak") {
        if track(*item, media)? {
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
    Ok(())
}

/// Same track/sample-table verifier as the slice route, but skip all mdat
/// and free/skip payloads by absolute file offset. The retained metadata is
/// bounded separately. The independent file digest still covers every byte.
pub(super) fn verify_reader(
    file: &mut (impl Read + Seek),
    size: u64,
    allow_video: bool,
    stop: &AtomicBool,
) -> Result<()> {
    verify_reader_with_limit(file, size, allow_video, stop, 64 * 1024 * 1024)
}

/// Local queues may already contain valid large moov tables. Keep their
/// historical source bound; the network-only route uses a smaller limit.
pub(super) fn verify_reader_with_limit(
    file: &mut (impl Read + Seek),
    size: u64,
    allow_video: bool,
    stop: &AtomicBool,
    metadata_limit: usize,
) -> Result<()> {
    let size = usize::try_from(size).map_err(|_| BAD)?;
    if size > super::SOURCE_LIMIT {
        return Err(BAD.into());
    }
    let mut at = 0usize;
    let mut count = 0usize;
    let mut ftyp = false;
    let mut moov = None;
    let mut media = Vec::new();
    while at < size {
        super::check(stop)?;
        count += 1;
        if count > MAX_BOXES || size - at < 8 {
            return Err(BAD.into());
        }
        let mut raw = [0u8; 16];
        file.seek(SeekFrom::Start(at as u64)).map_err(|_| BAD)?;
        file.read_exact(&mut raw[..8]).map_err(|_| BAD)?;
        let kind: [u8; 4] = raw[4..8].try_into().unwrap();
        let (length, header) = match word(&raw, 0)? {
            0 => return Err(BAD.into()),
            1 => {
                if size - at < 16 {
                    return Err(BAD.into());
                }
                file.read_exact(&mut raw[8..]).map_err(|_| BAD)?;
                (usize::try_from(long(&raw, 8)?).map_err(|_| BAD)?, 16)
            }
            n => (n as usize, 8),
        };
        let end = at.checked_add(length).ok_or(BAD)?;
        if length < header || end > size || (count == 1 && kind != *b"ftyp") {
            return Err(BAD.into());
        }
        let start = at + header;
        match &kind {
            b"ftyp"
                if !ftyp
                    && (8..=256).contains(&(end - start))
                    && (end - start).is_multiple_of(4) =>
            {
                ftyp = true;
            }
            b"moov" if moov.is_none() => {
                let len = end - start;
                if len == 0 || len > metadata_limit {
                    return Err("Таблицы контейнера MP4 превышают допустимый объём.".into());
                }
                let mut bytes = Vec::new();
                bytes.try_reserve_exact(len).map_err(|_| BAD)?;
                bytes.resize(len, 0);
                for block in bytes.chunks_mut(64 * 1024) {
                    super::check(stop)?;
                    file.read_exact(block).map_err(|_| BAD)?;
                }
                moov = Some((bytes, start));
            }
            b"mdat" => {
                if start < end {
                    if media.len() >= 16 {
                        return Err(BAD.into());
                    }
                    media.push(start..end);
                }
            }
            b"free" | b"skip" | b"wide" => {}
            _ => return Err(BAD.into()),
        }
        at = end;
    }
    if !ftyp || media.is_empty() {
        return Err(BAD.into());
    }
    let (bytes, start) = moov.ok_or(BAD)?;
    super::check(stop)?;
    verify_tracks(
        Item {
            kind: *b"moov",
            data: &bytes,
            start,
        },
        &media,
        allow_video,
    )?;
    super::check(stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atom(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut result = ((data.len() + 8) as u32).to_be_bytes().to_vec();
        result.extend(kind);
        result.extend(data);
        result
    }

    fn join(kind: &[u8; 4], atoms: &[Vec<u8>]) -> Vec<u8> {
        atom(kind, &atoms.concat())
    }

    fn counted_atom(kind: &[u8; 4], entry: Vec<u8>) -> Vec<u8> {
        let mut value = vec![0, 0, 0, 0, 0, 0, 0, 1];
        value.extend(entry);
        atom(kind, &value)
    }

    fn words(kind: &[u8; 4], values: &[u32]) -> Vec<u8> {
        atom(
            kind,
            &values
                .iter()
                .flat_map(|v| v.to_be_bytes())
                .collect::<Vec<_>>(),
        )
    }

    fn fixture() -> Vec<u8> {
        let ftyp = atom(b"ftyp", b"isom\0\0\0\0isom");
        let mdat = atom(b"mdat", &[1, 2, 3, 4]);
        let offset = (ftyp.len() + 8) as u32;
        let config = [
            0, 0, 0, 0, 3, 25, 0, 1, 0, 4, 17, 0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 2,
            0x12, 0x10, 6, 1, 2,
        ];
        let mut sample = vec![0; 28];
        sample[7] = 1;
        sample.extend(atom(b"esds", &config));
        let reference = counted_atom(b"dref", atom(b"url ", &[0, 0, 0, 1]));
        let stbl = join(
            b"stbl",
            &[
                counted_atom(b"stsd", atom(b"mp4a", &sample)),
                words(b"stsz", &[0, 0, 1, 4]),
                words(b"stsc", &[0, 1, 1, 1, 1]),
                words(b"stco", &[0, 1, offset]),
            ],
        );
        let minf = join(b"minf", &[join(b"dinf", &[reference]), stbl]);
        let mdia = join(b"mdia", &[atom(b"hdlr", b"\0\0\0\0\0\0\0\0soun"), minf]);
        [ftyp, mdat, join(b"moov", &[join(b"trak", &[mdia])])].concat()
    }

    #[test]
    fn seekable_parser_matches_slice_and_reads_no_media_payload() {
        use std::io::Cursor;
        struct Counted {
            file: Cursor<Vec<u8>>,
            count: usize,
        }
        impl Read for Counted {
            fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                let n = self.file.read(out)?;
                self.count += n;
                Ok(n)
            }
        }
        impl Seek for Counted {
            fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
                self.file.seek(pos)
            }
        }
        let stop = AtomicBool::new(false);
        for (source, video) in [
            (
                include_bytes!("../../../../fixtures/recognition/synthetic-aac.m4a").as_slice(),
                false,
            ),
            (
                include_bytes!("../../../../fixtures/recognition/synthetic-aac.mp4").as_slice(),
                true,
            ),
        ] {
            let mut bytes = source.to_vec();
            // A legal trailing metadata box must not cause a full-file read.
            bytes.extend(atom(b"free", &vec![0u8; 1024 * 1024]));
            let size = bytes.len() as u64;
            let mut file = Counted {
                file: Cursor::new(bytes.clone()),
                count: 0,
            };
            assert!(verify(&bytes, video).is_ok());
            verify_reader(&mut file, size, video, &stop).unwrap();
            assert!(file.count < 16384);
            for (old, new) in [(b"url ", b"urn "), (b"mp4a", b"enca"), (b"mdat", b"moof")] {
                let mut bad = bytes.clone();
                let at = bad.windows(4).position(|v| v == old).unwrap();
                bad[at..at + 4].copy_from_slice(new);
                assert!(verify(&bad, video).is_err());
                assert!(verify_reader(&mut Cursor::new(bad), size, video, &stop).is_err());
            }
            assert!(verify_reader(&mut Cursor::new(bytes), size - 1, video, &stop).is_err());
        }
    }

    #[test]
    fn actual_synthetic_aac_containers_and_wrong_extension_are_distinguished() {
        let m4a = include_bytes!("../../../../fixtures/recognition/synthetic-aac.m4a");
        let mp4 = include_bytes!("../../../../fixtures/recognition/synthetic-aac.mp4");
        assert!(verify(m4a, false).is_ok());
        assert!(verify(mp4, true).is_ok());
        assert!(verify(mp4, false).is_err());
        for raw in [&m4a[..], &mp4[..]] {
            assert!(verify(&raw[..raw.len() - 1], true).is_err());
            let mut protected = raw.to_vec();
            let at = protected.windows(4).position(|x| x == b"mp4a").unwrap();
            protected[at..at + 4].copy_from_slice(b"enca");
            assert!(verify(&protected, true).is_err());
        }
    }

    #[test]
    fn only_self_contained_unencrypted_single_track_sample_tables_are_admitted() {
        let bytes = fixture();
        assert!(verify(&bytes, false).is_ok());
        for (old, new) in [
            (b"url ".as_slice(), b"urn ".as_slice()),
            (b"mp4a".as_slice(), b"enca".as_slice()),
            (b"mdat".as_slice(), b"moof".as_slice()),
            (b"soun".as_slice(), b"vide".as_slice()),
            (b"stco".as_slice(), b"free".as_slice()),
        ] {
            let mut bad = bytes.clone();
            let start = bad.windows(old.len()).position(|x| x == old).unwrap();
            bad[start..start + old.len()].copy_from_slice(new);
            assert!(verify(&bad, true).is_err());
        }
        let mut outside = bytes.clone();
        let at = outside.windows(4).position(|x| x == b"stco").unwrap();
        outside[at + 12..at + 16].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(verify(&outside, true).is_err());
        assert!(verify(&bytes[..bytes.len() - 1], true).is_err());
        let mut bad_url = bytes.clone();
        let at = bad_url.windows(4).position(|x| x == b"url ").unwrap();
        bad_url[at + 7] = 0;
        assert!(verify(&bad_url, true).is_err());
    }
}
