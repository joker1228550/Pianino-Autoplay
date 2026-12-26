//! Portable SMF 0, one piano. Keep the source PPQ and all tempo changes.
//! A sequencer-specific bitmap marks only generated note-ons. Bind it to the
//! entire exported SMF, so any external edits invalidate automatic restoration.
use super::{Clock, Layout, projection::Projection, sustain::Repeat};
use pianino_midi::{Note, Project, Song, project_file::sha256};

const TAG: &[u8; 7] = b"\x7dPNMS01";
const ABSOLUTE: &[u8; 7] = b"\x7dPNMS02";
const TAILS: &[u8; 7] = b"\x7dPNMS03";
const BAD: &str = "Не удалось представить игровую партию в MIDI";
pub(super) const TEMPO_LIMIT: &str = "Предложенный темп вне диапазона MIDI";
const RANGE: &str = "Слишком большой интервал в MIDI";

pub(super) struct Export {
    pub song: Song,
    pub bytes: Vec<u8>,
    pub order: Vec<usize>,
    pub generated: Vec<bool>,
    pub clipped: usize,
}
impl Export {
    pub fn safe_repeats(&self, layout: &Layout, measured: bool) -> bool {
        let tail = if measured { super::SOUND_US } else { 2_250_000 };
        let notes = &self.song.notes;
        let mut next = [u64::MAX; 512];
        let mut last = [None; 512];
        let key = |n: &Note| {
            let key = layout[usize::from(n.pitch)].unwrap();
            usize::from(key.code) * 2 + usize::from(key.shift)
        };
        for (n, &extra) in notes.iter().zip(&self.generated).rev() {
            let k = key(n);
            if extra {
                let limit = next[k].min(last[k].unwrap_or(n.end_us));
                if limit.saturating_sub(n.start_us) < tail
                    || n.end_us.saturating_sub(n.start_us) < 2_000_000
                {
                    return false;
                }
                last[k] = Some(limit)
            } else {
                if last[k].is_some() && n.end_us.saturating_sub(n.start_us) < 2_000_000 {
                    return false;
                }
                next[k] = n.start_us;
                last[k] = None;
            }
        }
        true
    }
}

fn vlq(out: &mut Vec<u8>, value: u64) -> Result<(), &'static str> {
    if value > 0x0fff_ffff {
        return Err(RANGE);
    }
    for shift in [21, 14, 7] {
        if value >> shift != 0 {
            out.push((value >> shift) as u8 | 128)
        }
    }
    out.push(value as u8 & 127);
    Ok(())
}

pub(super) fn position_at_least(song: &Song, us: u64) -> Result<u64, &'static str> {
    let (mut a, mut b) = (0, song.duration_ticks);
    while a < b {
        let t = a + (b - a) / 2;
        if song.tempo_map.tick_to_us(t).ok_or(BAD)? < us {
            a = t + 1
        } else {
            b = t
        }
    }
    if song.tempo_map.tick_to_us(a).ok_or(BAD)? < us {
        return Err(BAD);
    }
    Ok(a)
}

fn position(song: &Song, us: u64) -> Result<u64, &'static str> {
    let tick = position_at_least(song, us)?;
    if song.tempo_map.tick_to_us(tick) != Some(us) {
        return Err(BAD);
    }
    Ok(tick)
}

pub(super) fn encode(
    source: &Song,
    p: &Projection,
    repeats: &[Repeat],
    speed: u16,
    clock: Clock,
) -> Result<Export, &'static str> {
    if p.notes.len() + repeats.len() > pianino_midi::MAX_NOTES {
        return Err(BAD);
    }
    let mut starts: Vec<_> = p
        .notes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.start_tick, n.pitch, i, false))
        .collect();
    for r in repeats {
        let n = &p.notes[r.index];
        let tick = position(source, r.at_us)?;
        if !(n.start_tick < tick && tick < n.end_tick) {
            return Err(BAD);
        }
        starts.push((tick, n.pitch, r.index, true));
    }
    starts.sort_unstable();
    let order = starts.iter().map(|x| x.2).collect();
    let generated: Vec<_> = starts.iter().map(|x| x.3).collect();
    let mut events = Vec::with_capacity(2 * starts.len());
    let mut next = [None; 128];
    let mut clipped = 0;
    for &(on, pitch, i, _) in starts.iter().rev() {
        let n = &p.notes[i];
        let t = &mut next[pitch as usize];
        let mut end = n.end_tick;
        if let Some((when, j)) = *t
            && when < end
        {
            end = when;
            if j != i {
                clipped += 1
            }
        }
        if on >= end {
            return Err(BAD);
        }
        *t = Some((on, i));
        events.push((on, 0x90, pitch, n.velocity));
        events.push((end, 0x80, pitch, 0));
    }
    events.sort_unstable();
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01".to_vec();
    bytes.extend(source.ppq.to_be_bytes());
    bytes.extend(b"MTrk\0\0\0\0");
    let mut seal = None;
    if clock != Clock::Beats || !repeats.is_empty() {
        bytes.extend([0, 255, 127]);
        let count = generated.len().div_ceil(8);
        vlq(&mut bytes, (TAG.len() + 32 + count) as u64)?;
        bytes.extend(match clock {
            Clock::Beats => TAG,
            Clock::Onsets => ABSOLUTE,
            Clock::Tails => TAILS,
        });
        seal = Some(bytes.len());
        bytes.extend([0; 32]);
        for part in generated.chunks(8) {
            bytes.push(
                part.iter()
                    .enumerate()
                    .fold(0u8, |v, (i, &b)| v | ((b as u8) << i)),
            );
        }
    }
    let mut pos = 0;
    let mut changes = source.tempo_map.changes().peekable();
    for (tick, status, pitch, v) in events.into_iter().chain([(p.duration_ticks, 0, 0, 0)]) {
        while let Some((at, micros)) = changes.next_if(|x| x.0 <= tick) {
            let tempo = (u64::from(micros) * 100 + u64::from(speed) / 2) / u64::from(speed);
            if !(1..=0xffffff).contains(&tempo) {
                return Err(TEMPO_LIMIT);
            }
            vlq(&mut bytes, at.checked_sub(pos).ok_or(BAD)?)?;
            bytes.extend([0xff, 0x51, 3]);
            bytes.extend(&(tempo as u32).to_be_bytes()[1..]);
            pos = at;
        }
        vlq(&mut bytes, tick.checked_sub(pos).ok_or(BAD)?)?;
        bytes.extend(if status == 0 {
            [0xff, 47, 0]
        } else {
            [status, pitch, v]
        });
        pos = tick;
    }
    let len = (bytes.len() - 22) as u32;
    bytes[18..22].copy_from_slice(&len.to_be_bytes());
    if let Some(i) = seal {
        let digest = sha256(&bytes);
        bytes[i..i + 32].copy_from_slice(&digest)
    }
    let song = pianino_midi::parse(&bytes).map_err(|_| BAD)?;
    if song.notes.len() != generated.len() {
        return Err(BAD);
    }
    Ok(Export {
        song,
        bytes,
        order,
        generated,
        clipped,
    })
}

/// The legacy reader verifies the whole original projection before applying
/// key substitutions. Different pitches can then share one key. Follow the
/// exact segment indices, never "the last note of this pitch".
pub(super) fn recover_sheet(
    song: &Song,
    plan: &pianino_midi::legacy::Sustain,
) -> Option<(Song, Vec<Vec<usize>>)> {
    if plan.spans.is_empty() {
        return None;
    }
    let mut owner = vec![None; song.notes.len()];
    let mut base = song.clone();
    for span in &plan.spans {
        let first = base.notes.get_mut(span.first)?;
        let mut previous = span.first;
        if owner[span.first].replace(span).is_some() || span.repeats.is_empty() {
            return None;
        }
        for &i in &span.repeats {
            let next = song.notes.get(i)?;
            if i <= previous
                || owner[i].replace(span).is_some()
                || next.pitch != first.pitch
                || next.velocity != first.velocity
            {
                return None;
            }
            previous = i;
        }
        let end = &song.notes[previous];
        first.end_tick = end.end_tick;
        first.end_us = end.end_us;
        first.release_order = end.release_order;
        first.release_event_order = end.release_event_order;
        first.release_velocity = end.release_velocity;
    }
    let mut links = Vec::new();
    let mut indices = owner.into_iter().enumerate();
    base.notes.retain(|_| {
        let (i, span) = indices.next().unwrap();
        match span {
            Some(span) if span.first != i => return false,
            Some(span) => links.push(
                std::iter::once(i)
                    .chain(span.repeats.iter().copied())
                    .collect(),
            ),
            None => links.push(vec![i]),
        }
        true
    });
    Some((base, links))
}

pub(super) fn repeat_map<'a>(bytes: &'a [u8], song: &Song) -> Option<(&'a [u8], Clock)> {
    // Require the exact, canonical header, VLQ, marker and checksum. Never
    // infer a generated attack from pitch, note length or spacing alone.
    let count = song.notes.len().div_ceil(8);
    let mut prefix = vec![0, 255, 127];
    vlq(&mut prefix, (TAG.len() + 32 + count) as u64).ok()?;
    let tag = bytes.get(22 + prefix.len()..)?.first_chunk::<7>()?;
    let clock = match tag {
        TAG => Clock::Beats,
        ABSOLUTE => Clock::Onsets,
        TAILS => Clock::Tails,
        _ => return None,
    };
    prefix.extend(tag);
    if !bytes.get(22..)?.starts_with(&prefix) {
        return None;
    }
    let i = 22 + prefix.len();
    let digest = bytes.get(i..i + 32)?;
    let flags = bytes.get(i + 32..i + 32 + count)?;
    let mut copy = bytes.to_vec();
    copy[i..i + 32].fill(0);
    if sha256(&copy) != digest {
        return None;
    }
    Some((flags, clock))
}

/// The flags index original attacks. A light arrangement can remove the
/// head, middle or end of a chain, and other rows can move into its old
/// positions. Only merge a chain when every member is still present.
pub(super) fn recover(project: &Project, flags: &[u8]) -> Option<(Song, Vec<Vec<usize>>)> {
    if flags.iter().all(|&b| b == 0) {
        return None;
    }
    let original = &project.original().notes;
    let song = project.song();
    let mut last = [None::<usize>; 128];
    let mut leader = Vec::with_capacity(original.len());
    let mut complete = vec![true; original.len()];
    let mut owners = vec![usize::MAX; song.notes.len()];
    for (i, n) in original.iter().enumerate() {
        let previous = last[n.pitch as usize].replace(i);
        let head = if flags[i / 8] & (1 << (i % 8)) == 0 {
            i
        } else {
            let prev = previous?;
            let prior = &original[prev];
            if prior.end_tick != n.start_tick
                || prior.velocity != n.velocity
                || prior.channel != n.channel
                || prior.port != n.port
                || prior.track != n.track
            {
                return None;
            }
            leader[prev]
        };
        leader.push(head);
        let id = project.ids()[i];
        if let Some(row) = project.info(id)?.index {
            owners[row] = head;
        } else {
            complete[head] = false;
        }
    }
    let mut base = song.clone();
    base.notes.clear();
    let mut links: Vec<Vec<usize>> = Vec::new();
    let mut joined = vec![None::<usize>; original.len()];
    for (row, n) in song.notes.iter().enumerate() {
        let head = owners[row];
        if *complete.get(head)?
            && let Some(index) = joined[head]
        {
            let src = &mut base.notes[index];
            if src.pitch != n.pitch || src.end_tick != n.start_tick || src.velocity != n.velocity {
                return None;
            }
            src.end_tick = n.end_tick;
            src.end_us = n.end_us;
            src.release_order = n.release_order;
            src.release_event_order = n.release_event_order;
            src.release_velocity = n.release_velocity;
            links[index].push(row);
        } else {
            joined[head] = Some(base.notes.len());
            base.notes.push(n.clone());
            links.push(vec![row]);
        }
    }
    Some((base, links))
}
