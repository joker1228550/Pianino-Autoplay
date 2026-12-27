//! Private-by-construction session telemetry, retained locally only.
//! No string fields originating from a device, command line, file, user,
//! song, exception or external service can enter the exportable journal.
//! Explicit user comments use a separate bounded local-only sidecar.
#[path = "diagnostics_faults.rs"]
pub(crate) mod faults;
#[path = "diagnostics_resources.rs"]
pub(crate) mod resources;

use pianino_midi::project_file::sha256;
use std::fmt::Write;

const MAGIC: &[u8; 8] = b"PNDIAG01";
const MAGIC_V2: &[u8; 8] = b"PNDIAG02";
const V1_PAYLOAD: usize = 38;
const V2_PAYLOAD: usize = 64;
const ROUTE_COUNT: usize = 89;
const MAX_ROUTES: u32 = 12;
pub(crate) const MAX_RAW_BYTES: u64 = 4 * 1024 * 1024;
const MAX_COMMENT_BYTES: u64 = 512 * 1024;
const CONTINUATION_MAGIC: &[u8; 8] = b"PNDIAGC2";
pub(crate) const MAX_SEGMENTS: usize = 8;
const CONTINUATION_HEADER: usize = 8 + 32 + 32 + 4 + 8 + 32;

const HEADER: usize = 41;
const RECORD: usize = 34;
const HASH: usize = 32;
pub(crate) const MAX_EXPORT: usize = 32 * 1024 * 1024;
const BAD: &str = "Повреждён или неизвестен формат технического журнала.";

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

fn build() -> [u8; 20] {
    let mut result = [0; 20];
    let Some(value) = option_env!("GITHUB_SHA") else {
        return result;
    };
    if value.len() != 40 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return result;
    }
    for (i, byte) in result.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16).unwrap();
    }
    result
}

fn arch() -> u8 {
    if cfg!(target_arch = "x86_64") {
        1
    } else if cfg!(target_arch = "aarch64") {
        2
    } else if cfg!(target_arch = "x86") {
        3
    } else {
        0
    }
}

fn os() -> u8 {
    if cfg!(windows) {
        1
    } else if cfg!(target_os = "linux") {
        2
    } else {
        0
    }
}

fn architecture(value: u8) -> &'static str {
    ["other", "x86_64", "aarch64", "x86"][usize::from(value)]
}

fn operating_system(value: u8) -> &'static str {
    ["other", "windows", "linux"][usize::from(value)]
}

fn build_label(value: &[u8]) -> String {
    if value.iter().all(|&b| b == 0) {
        "unidentified".into()
    } else {
        hex(value)
    }
}

pub(crate) fn environment() -> String {
    format!(
        "version={}\nbuild.git={}\narchitecture={}\nos={}\nrole=profile-tool\nnetwork=none\n",
        env!("CARGO_PKG_VERSION"),
        build_label(&build()),
        architecture(arch()),
        operating_system(os())
    )
}

/// Explicitly selected acceptance routes. T43 subroutes retain their
/// identity instead of being folded into the parent route.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Routes(u128);

impl Routes {
    pub(crate) fn parse(text: &str) -> Result<Self, &'static str> {
        if text.len() > 256 {
            return Err("Укажите до 12 маршрутов ТЗ.");
        }
        let mut bits = 0u128;
        for raw in text.split(|c: char| c == ',' || c == ';' || c.is_ascii_whitespace()) {
            if raw.is_empty() {
                continue;
            }
            let value = raw.to_ascii_uppercase();
            let Some(number) = value.strip_prefix('T') else {
                return Err("Маршрут: T01–T43 или T43.01–T43.46.");
            };
            let index = if let Some(sub) = number.strip_prefix("43.") {
                if sub.len() != 2 || !sub.bytes().all(|b| b.is_ascii_digit()) {
                    return Err("Неизвестный подмаршрут T43.");
                }
                let n = sub.parse::<usize>().map_err(|_| BAD)?;
                if !(1..=46).contains(&n) {
                    return Err("Неизвестный подмаршрут T43.");
                }
                42 + n
            } else {
                if !(1..=2).contains(&number.len()) || !number.bytes().all(|b| b.is_ascii_digit()) {
                    return Err("Неизвестный маршрут ТЗ.");
                }
                let n = number.parse::<usize>().map_err(|_| BAD)?;
                if !(1..=43).contains(&n) || n == 31 {
                    return Err("Неизвестный или снятый маршрут ТЗ.");
                }
                n - 1
            };
            bits |= 1u128 << index;
        }
        let routes = Self(bits);
        if routes.is_empty() || !routes.valid() {
            return Err("Укажите от 1 до 12 маршрутов ТЗ.");
        }
        Ok(routes)
    }

    fn valid(self) -> bool {
        self.0 >> ROUTE_COUNT == 0 && self.0.count_ones() <= MAX_ROUTES
    }

    pub(crate) fn is_empty(self) -> bool {
        self.0 == 0
    }

    fn indices(self) -> impl Iterator<Item = usize> {
        (0..ROUTE_COUNT).filter(move |&index| self.0 & (1u128 << index) != 0)
    }

    fn name(index: usize) -> String {
        if index < 43 {
            format!("T{:02}", index + 1)
        } else {
            format!("T43.{:02}", index - 42)
        }
    }

    pub(crate) fn label(self) -> String {
        if self.is_empty() {
            return "none".into();
        }
        self.indices().map(Self::name).collect::<Vec<_>>().join(",")
    }
}

/// These are observations deliberately entered by the user, never an
/// automatic hardware or release-acceptance verdict.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Finding {
    #[default]
    None = 0,
    Failure = 1,
    Passed = 2,
    Blocked = 3,
    Unverified = 4,
}

impl Finding {
    fn decode(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::None,
            1 => Self::Failure,
            2 => Self::Passed,
            3 => Self::Blocked,
            4 => Self::Unverified,
            _ => return None,
        })
    }

    fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Failure => "reported-failure",
            Self::Passed => "reported-pass",
            Self::Blocked => "reported-blocked",
            Self::Unverified => "reported-unverified",
        }
    }
}

pub(crate) fn private_comment(text: &str) -> Result<Option<String>, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if text.len() > 1024 || text.chars().count() > 256 || text.chars().any(char::is_control) {
        return Err("Комментарий: до 256 символов, без управляющих знаков.");
    }
    Ok(Some(text.to_owned()))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub phase: u8,
    pub mode: u8,
    pub dpi: u16,
    pub backend: u8,
    pub buffer_frames: u32,
    pub volume: u8,
    pub midi: u8,
    pub queue_phase: u8,
    pub queue_items: u16,
    pub flags: u16,
    pub speed: u8,
}

impl Snapshot {
    fn valid(self) -> bool {
        self.phase <= 9
            && self.mode <= 4
            && (self.dpi == 0 || (48..=768).contains(&self.dpi))
            && self.backend <= 2
            && self.buffer_frames <= 1_000_000
            && self.volume <= 100
            && self.midi <= 4
            && (self.queue_phase <= 9 || self.queue_phase == 255)
            && (self.queue_items <= 10_000 || self.queue_items == u16::MAX)
            && self.flags & !0x01ff == 0
            && (self.speed == 0 || (25..=200).contains(&self.speed))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Started = 1,
    Changed = 2,
    Closed = 3,
    StartupFailed = 4,
    LoopFailed = 5,
    LostEvents = 6,
    ManualMarker = 7,
    ManualStart = 8,
    ManualStop = 9,
}

impl Kind {
    fn label(value: u8) -> Option<&'static str> {
        Some(match value {
            1 => "started",
            2 => "state-change",
            3 => "closed",
            4 => "startup-failed",
            5 => "message-loop-failed",
            6 => "lost-events",
            7 => "manual-marker",
            8 => "manual-start",
            9 => "manual-stop",
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Event {
    pub kind: Kind,
    pub time_ms: u64,
    pub state: Snapshot,
    pub lost: u32,
}

fn header_with_magic(time: u64, magic: &[u8; 8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(HEADER + HASH);
    bytes.extend(magic);
    bytes.extend(build());
    bytes.extend([3, 18, 7, arch(), os()]);
    bytes.extend(time.to_le_bytes());
    debug_assert_eq!(bytes.len(), HEADER);
    bytes.extend(sha256(&bytes));
    bytes
}

#[cfg(test)]
fn header(time: u64) -> Vec<u8> {
    header_with_magic(time, MAGIC)
}

fn record_body(sequence: u64, event: Event) -> Vec<u8> {
    let s = event.state;
    let mut data = Vec::with_capacity(RECORD + HASH);
    data.extend(sequence.to_le_bytes());
    data.extend(event.time_ms.to_le_bytes());
    data.extend([event.kind as u8, s.phase, s.mode]);
    data.extend(s.dpi.to_le_bytes());
    data.push(s.backend);
    data.extend(s.buffer_frames.to_le_bytes());
    data.extend([s.volume, s.midi, s.queue_phase]);
    data.extend(s.queue_items.to_le_bytes());
    data.extend(s.flags.to_le_bytes());
    data.push(s.speed);
    // Lost-event count is a separate, checksummed four-byte payload.
    data.extend(event.lost.to_le_bytes());
    data
}

#[cfg(test)]
fn record(sequence: u64, event: Event) -> Vec<u8> {
    let mut data = record_body(sequence, event);
    data.extend(sha256(&data));
    data
}

#[cfg(any(windows, test))]
struct Entry {
    event: Event,
    elapsed_ms: u64,
    routes: Routes,
    finding: Finding,
    comment: Option<String>,
    failure: Option<faults::Fault>,
}

#[cfg(any(windows, test))]
fn record_v2(sequence: u64, entry: &Entry) -> Vec<u8> {
    let mut data = record_body(sequence, entry.event);
    data.extend(entry.elapsed_ms.to_le_bytes());
    data.extend(entry.routes.0.to_le_bytes());
    data.push(entry.finding as u8);
    data.push(u8::from(entry.comment.is_some()));
    debug_assert_eq!(data.len(), V2_PAYLOAD);
    data.extend(sha256(&data));
    data
}

fn number16(bytes: &[u8], index: usize) -> u16 {
    u16::from_le_bytes(bytes[index..index + 2].try_into().unwrap())
}
fn number32(bytes: &[u8], index: usize) -> u32 {
    u32::from_le_bytes(bytes[index..index + 4].try_into().unwrap())
}
fn number64(bytes: &[u8], index: usize) -> u64 {
    u64::from_le_bytes(bytes[index..index + 8].try_into().unwrap())
}

pub(crate) struct Decoded {
    pub text: String,
    pub records: usize,
    pub incomplete: bool,
}

/// Chain identity binds a continuation to all complete preceding records.
/// Per-record hashes and PNDIAG01/02 single-file formats remain unchanged.
fn next_chain(previous: [u8; HASH], record: &[u8]) -> [u8; HASH] {
    // Every chain record has the fixed v2 wire width. Avoid a heap
    // temporary for every event in a multi-hour journal.
    let mut bytes = [0u8; HASH + V2_PAYLOAD + HASH];
    bytes[..HASH].copy_from_slice(&previous);
    bytes[HASH..].copy_from_slice(record);
    sha256(&bytes)
}

fn continuation_header(
    identity: [u8; HASH],
    previous: [u8; HASH],
    segment: usize,
    sequence: u64,
) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(CONTINUATION_HEADER);
    bytes.extend(CONTINUATION_MAGIC);
    bytes.extend(identity);
    bytes.extend(previous);
    bytes.extend((segment as u32).to_le_bytes());
    bytes.extend(sequence.to_le_bytes());
    bytes.extend(sha256(&bytes));
    debug_assert_eq!(bytes.len(), CONTINUATION_HEADER);
    bytes
}

/// Ordered segments of ONE journal, first PNDIAG02 and remaining files
/// exact chained prefixes. Borrow the verified segment bodies directly,
/// without a second full-size concatenated journal.
pub(crate) fn decode_segments(segments: &[&[u8]]) -> Result<Decoded, &'static str> {
    if segments.len() == 1 {
        return decode(segments[0]);
    }
    if segments.is_empty()
        || segments.len() > MAX_SEGMENTS
        || segments
            .iter()
            .any(|segment| segment.len() > MAX_RAW_BYTES as usize)
    {
        return Err(BAD);
    }
    let (header, _) = segments[0].split_at_checked(HEADER + HASH).ok_or(BAD)?;
    if &header[..8] != MAGIC_V2 || sha256(&header[..HEADER]) != header[HEADER..] {
        return Err(BAD);
    }
    let identity = sha256(header);
    let mut chain = identity;
    let mut sequence = 0u64;
    let mut last_kind = 0u8;
    let mut bodies = Vec::with_capacity(segments.len());
    let mut partial_header = false;
    let size = V2_PAYLOAD + HASH;
    for (index, segment) in segments.iter().enumerate() {
        let final_segment = index + 1 == segments.len();
        let body = if index == 0 {
            &segment[HEADER + HASH..]
        } else {
            if matches!(last_kind, 3..=5) {
                return Err(BAD);
            }
            let wanted = continuation_header(identity, chain, index, sequence);
            if segment.len() < wanted.len() {
                if final_segment && wanted.starts_with(segment) {
                    partial_header = true;
                    break;
                }
                return Err(BAD);
            }
            if !segment.starts_with(&wanted) {
                return Err(BAD);
            }
            chain = sha256(&wanted);
            &segment[wanted.len()..]
        };
        if !final_segment && (body.is_empty() || body.len() % size != 0) {
            return Err(BAD);
        }
        for record in body.chunks_exact(size) {
            // The shared typed decoder checks all payload hashes and
            // sequence numbers before returning any text.
            chain = next_chain(chain, record);
            sequence += 1;
            last_kind = record[16];
        }
        bodies.push(body);
    }
    let mut result = decode_bodies(header, &bodies, partial_header)?;
    writeln!(
        result.text,
        "segments={};continuation-partial={partial_header}",
        segments.len()
    )
    .unwrap();
    Ok(result)
}

// A legal eight-segment PNDIAG02 session can exceed the text/ZIP cap
// with the verbose two-line renderer. Keep every validated field in a
// fixed-width typed representation, not the original record/checksum.
const COMPACT_THRESHOLD: usize = 60_000;
const COMPACT_SCHEMA: &str = "event-record-format=typed-base64-v1;sequence=implicit-from-1;bytes=56;endian=little;fields=utc:u64,kind:u8,phase:u8,mode:u8,dpi:u16,backend:u8,buffer:u32,volume:u8,midi:u8,queue-phase:u8,queue-items:u16,flags:u16,speed:u8,lost:u32,elapsed:u64,routes:u128,finding:u8,comment-present:u8\n";

#[allow(clippy::too_many_arguments)]
fn compact_record(
    out: &mut String,
    utc: u64,
    kind: u8,
    state: Snapshot,
    lost: u32,
    elapsed: u64,
    routes: Routes,
    finding: Finding,
    comment: bool,
) {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut record = [0u8; 56];
    record[..8].copy_from_slice(&utc.to_le_bytes());
    record[8..11].copy_from_slice(&[kind, state.phase, state.mode]);
    record[11..13].copy_from_slice(&state.dpi.to_le_bytes());
    record[13] = state.backend;
    record[14..18].copy_from_slice(&state.buffer_frames.to_le_bytes());
    record[18..21].copy_from_slice(&[state.volume, state.midi, state.queue_phase]);
    record[21..23].copy_from_slice(&state.queue_items.to_le_bytes());
    record[23..25].copy_from_slice(&state.flags.to_le_bytes());
    record[25] = state.speed;
    record[26..30].copy_from_slice(&lost.to_le_bytes());
    record[30..38].copy_from_slice(&elapsed.to_le_bytes());
    record[38..54].copy_from_slice(&routes.0.to_le_bytes());
    record[54..56].copy_from_slice(&[finding as u8, u8::from(comment)]);
    out.push('@');
    for part in record.chunks(3) {
        let a = part[0];
        let b = part.get(1).copied().unwrap_or(0);
        let c = part.get(2).copied().unwrap_or(0);
        out.push(ALPHABET[usize::from(a >> 2)] as char);
        out.push(ALPHABET[usize::from((a & 3) << 4 | b >> 4)] as char);
        out.push(if part.len() > 1 {
            ALPHABET[usize::from((b & 15) << 2 | c >> 6)] as char
        } else {
            '='
        });
        out.push(if part.len() > 2 {
            ALPHABET[usize::from(c & 63)] as char
        } else {
            '='
        });
    }
    out.push('\n');
}

/// Validate every complete record before rendering it. A partial suffix
/// is reported explicitly. An invalid full record refuses the whole log.
/// Never export the original bytes or arbitrary strings from a journal.
pub(crate) fn decode(bytes: &[u8]) -> Result<Decoded, &'static str> {
    let (header, body) = bytes.split_at_checked(HEADER + HASH).ok_or(BAD)?;
    decode_bodies(header, &[body], false)
}

/// Shared single/rotated record reader. Non-final segment alignment and
/// chain headers are checked by decode_segments. No output escapes a
/// failed decode.
fn decode_bodies(
    h: &[u8],
    bodies: &[&[u8]],
    partial_header: bool,
) -> Result<Decoded, &'static str> {
    let v2 = &h[..8] == MAGIC_V2;
    if (!v2 && &h[..8] != MAGIC)
        || h[28..31] != [3, 18, 7]
        || h[31] > 3
        || h[32] > 2
        || sha256(&h[..HEADER]) != h[HEADER..]
    {
        return Err(BAD);
    }
    let mut text = format!(
        "origin=rust-session-journal-v{};version=3.18.7;build={};arch={};os={};started.utc-ms={}\n",
        if v2 { 2 } else { 1 },
        build_label(&h[8..28]),
        architecture(h[31]),
        operating_system(h[32]),
        number64(h, 33)
    );
    let payload = if v2 { V2_PAYLOAD } else { V1_PAYLOAD };
    let width = payload + HASH;
    let record_count = bodies.iter().try_fold(0usize, |total, body| {
        total.checked_add(body.len() / width).ok_or(BAD)
    })?;
    let partial_tail = partial_header || bodies.iter().any(|body| body.len() % width != 0);
    let compact = v2 && record_count > COMPACT_THRESHOLD;
    if compact {
        text.push_str(COMPACT_SCHEMA);
    }
    let chunks = bodies.iter().flat_map(|body| body.chunks_exact(width));
    let mut count = 0usize;
    let mut last = 0u8;
    let mut manual_open = false;
    let mut routes = Routes::default();
    let mut last_elapsed = 0u64;
    let mut findings = [[0u32; 4]; ROUTE_COUNT];
    for entry in chunks {
        if sha256(&entry[..payload]) != entry[payload..]
            || number64(entry, 0) != count as u64 + 1
            || matches!(last, 3..=5)
        {
            return Err(BAD);
        }
        let state = Snapshot {
            phase: entry[17],
            mode: entry[18],
            dpi: number16(entry, 19),
            backend: entry[21],
            buffer_frames: number32(entry, 22),
            volume: entry[26],
            midi: entry[27],
            queue_phase: entry[28],
            queue_items: number16(entry, 29),
            flags: number16(entry, 31),
            speed: entry[33],
        };
        let kind = entry[16];
        let name = Kind::label(kind).ok_or(BAD)?;
        let lost = number32(entry, RECORD);
        if !state.valid()
            || (kind == Kind::LostEvents as u8) != (lost != 0)
            || (count == 0 && !matches!(kind, 1 | 4))
            || (count != 0 && kind == 1)
        {
            return Err(BAD);
        }
        let (elapsed, entry_routes, finding, comment) = if v2 {
            let elapsed = number64(entry, V1_PAYLOAD);
            let entry_routes = Routes(u128::from_le_bytes(entry[46..62].try_into().unwrap()));
            let finding = Finding::decode(entry[62]).ok_or(BAD)?;
            if elapsed < last_elapsed || !entry_routes.valid() || entry[63] > 1 {
                return Err(BAD);
            }
            if kind == Kind::ManualMarker as u8 {
                if finding == Finding::None
                    || (entry_routes.is_empty() && finding != Finding::Failure)
                    || (entry[63] != 0 && entry_routes.is_empty())
                {
                    return Err(BAD);
                }
            } else if finding != Finding::None || entry[63] != 0 {
                return Err(BAD);
            }
            if kind == Kind::ManualStart as u8 {
                if entry_routes.is_empty() {
                    return Err(BAD);
                }
            } else if entry_routes != routes {
                return Err(BAD);
            }
            last_elapsed = elapsed;
            (elapsed, entry_routes, finding, entry[63] != 0)
        } else {
            (0, Routes::default(), Finding::None, false)
        };
        if kind == Kind::ManualStart as u8 {
            if manual_open {
                return Err(BAD);
            }
            manual_open = true;
            routes = entry_routes;
        } else if kind == Kind::ManualStop as u8 {
            if !manual_open {
                return Err(BAD);
            }
            manual_open = false;
            routes = Routes::default();
        }
        if finding != Finding::None {
            for index in entry_routes.indices() {
                let slot = &mut findings[index][finding as usize - 1];
                *slot = slot.saturating_add(1);
            }
        }
        count += 1;
        last = kind;
        if compact {
            compact_record(
                &mut text,
                number64(entry, 8),
                kind,
                state,
                lost,
                elapsed,
                entry_routes,
                finding,
                comment,
            );
        } else {
            // Enumerations have a documented finite domain; no secret-bearing
            // text, IDs, path hashes, frame positions or note data are retained.
            writeln!(
                text,
                "event={count};utc-ms={};kind={name};phase={};mode={};dpi={};backend={};buffer-frames={};volume={};midi={};queue-phase={};queue-items={};flags={};speed={};lost={lost}",
                number64(entry, 8),
                state.phase,
                state.mode,
                state.dpi,
                state.backend,
                state.buffer_frames,
                state.volume,
                state.midi,
                state.queue_phase,
                state.queue_items,
                state.flags,
                state.speed,
            )
            .unwrap();
            if v2 {
                // Keep the legacy state line stable; the extension contains
                // only typed route/result metadata. No comment bytes enter ZIP.
                writeln!(
                    text,
                    "event-detail={count};elapsed-ms={elapsed};routes={};result={};comment={}",
                    entry_routes.label(),
                    finding.label(),
                    if comment { "local-only" } else { "none" }
                )
                .unwrap();
            }
        }
        if text.len() > MAX_EXPORT {
            return Err("Технический журнал превышает предел экспорта; исходник сохранён.");
        }
    }
    if v2 {
        for (index, counts) in findings.iter().enumerate() {
            if counts.iter().any(|&n| n != 0) {
                writeln!(
                    text,
                    "manual.route={};reported-failure={};reported-pass={};reported-blocked={};reported-unverified={}",
                    Routes::name(index), counts[0], counts[1], counts[2], counts[3]
                )
                .unwrap();
            }
        }
        text.push_str("manual.results=user-reported-not-independent-acceptance\n");
    }
    let incomplete = manual_open || partial_tail || !matches!(last, 3..=5);
    if manual_open {
        writeln!(text, "manual-verification=interrupted").unwrap();
    }
    writeln!(
        text,
        "records={count};terminal={};partial-tail={}",
        matches!(last, 3..=5),
        partial_tail
    )
    .unwrap();
    Ok(Decoded {
        text,
        records: count,
        incomplete,
    })
}

#[cfg(any(windows, test))]
mod writer {
    use super::*;
    use std::{
        collections::VecDeque,
        fs::{self, File, OpenOptions},
        io::{self, Write as _},
        path::{Component, Path, PathBuf},
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering},
            mpsc::{self, SyncSender, TrySendError},
        },
        thread::{self, JoinHandle},
        time::{Instant, SystemTime, UNIX_EPOCH},
    };

    fn clock() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis().min(u128::from(u64::MAX)) as u64)
    }

    fn plain_directory(path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok_and(|meta| {
            if !meta.is_dir() || meta.file_type().is_symlink() {
                return false;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                meta.file_attributes() & 0x400 == 0
            }
            #[cfg(not(windows))]
            true
        })
    }

    fn ensure(path: &Path) -> io::Result<()> {
        let bad = || io::Error::other("Invalid diagnostic directory");
        if !path.is_absolute()
            || path.components().any(|c| c == Component::ParentDir)
            || path
                .to_str()
                .is_none_or(|s| s.chars().any(char::is_control))
        {
            return Err(bad());
        }
        #[cfg(windows)]
        {
            use std::path::Prefix;
            if !matches!(path.components().next(), Some(Component::Prefix(p))
                if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
            {
                return Err(bad());
            }
        }
        let mut missing = Vec::new();
        let mut current = path;
        loop {
            match fs::symlink_metadata(current) {
                Ok(_) if plain_directory(current) => break,
                Ok(_) => return Err(bad()),
                Err(e) if e.kind() == io::ErrorKind::NotFound => missing.push(current),
                Err(e) => return Err(e),
            }
            current = current.parent().ok_or_else(bad)?;
        }
        if !current.ancestors().all(plain_directory) {
            return Err(bad());
        }
        for folder in missing.into_iter().rev() {
            match fs::create_dir(folder) {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e),
            }
            if !plain_directory(folder) {
                return Err(bad());
            }
        }
        if !path.ancestors().all(plain_directory) {
            return Err(bad());
        }
        Ok(())
    }

    fn new_file(directory: &Path) -> io::Result<(File, File, PathBuf)> {
        ensure(directory)?;
        let canonical = fs::canonicalize(directory)?;
        let mut opts = OpenOptions::new();
        opts.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            opts.share_mode(3).custom_flags(0x02200000);
        }
        let guard = opts.open(directory)?;
        if !plain_directory(directory) || fs::canonicalize(directory)? != canonical {
            return Err(io::Error::other("Diagnostic root changed"));
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        for suffix in 0..64 {
            let path = directory.join(format!(
                "session-{stamp:032x}-{:08x}-{suffix:02x}.pndiag",
                std::process::id()
            ));
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            match opts.open(&path) {
                Ok(file) => return Ok((guard, file, path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("Diagnostic name exhausted"))
    }

    #[derive(Default)]
    struct Progress {
        bytes: AtomicU64,
        boundaries: AtomicU64,
        failed: AtomicBool,
        resource_failed: AtomicBool,
        recovered_failure: AtomicU16,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct Status {
        pub ready: bool,
        pub failed: bool,
        pub resource_failed: bool,
        pub active: bool,
        pub routes: Routes,
        pub pending: bool,
        pub seconds: u64,
        pub bytes: u64,
    }

    impl Status {
        pub(crate) fn label(self) -> String {
            let state = if self.failed {
                "Ошибка записи"
            } else if !self.ready {
                "Открытие журнала…"
            } else if self.pending {
                "Отметка ожидает записи"
            } else if self.resource_failed {
                if self.active {
                    "Запись идёт · нет метрик"
                } else {
                    "Запись завершена · нет метрик"
                }
            } else if self.active {
                "Ручная запись идёт"
            } else {
                "Ручная запись не идёт"
            };
            format!(
                "{state}\r\n{:02}:{:02}:{:02} · {} Б",
                self.seconds / 3600,
                self.seconds / 60 % 60,
                self.seconds % 60,
                self.bytes
            )
        }
    }

    fn private_new(path: &Path) -> io::Result<File> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(path)
    }

    fn segment_path(first: &Path, segment: usize) -> io::Result<PathBuf> {
        if segment == 0 || segment >= MAX_SEGMENTS {
            return Err(io::Error::other("Diagnostic segment limit"));
        }
        let stem = first
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| io::Error::other("Diagnostic identity"))?;
        Ok(first.with_file_name(format!("{stem}-s{segment:02x}.pndiag")))
    }

    fn run(
        directory: PathBuf,
        receiver: mpsc::Receiver<Entry>,
        progress: &Progress,
        started: Instant,
    ) -> io::Result<()> {
        run_with_limits(
            directory,
            receiver,
            progress,
            MAX_RAW_BYTES,
            MAX_COMMENT_BYTES,
            Some(started),
        )
    }

    #[cfg(windows)]
    fn receive_with_resources(
        receiver: &mpsc::Receiver<Entry>,
        sampler: &mut Option<resources::Sampler>,
        progress: &Progress,
        sequence: u64,
    ) -> Option<Entry> {
        loop {
            // The existing disk writer owns sampling even while idle;
            // sustained event traffic cannot starve the periodic timer.
            if let Some(sampler) = sampler.as_mut()
                && !sampler.poll(sequence)
            {
                progress.resource_failed.store(true, Ordering::Release);
            }
            match sampler.as_ref().and_then(resources::Sampler::wait) {
                Some(wait) => match receiver.recv_timeout(wait) {
                    Ok(entry) => return Some(entry),
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return None,
                },
                None => return receiver.recv().ok(),
            }
        }
    }

    fn run_with_limits(
        directory: PathBuf,
        receiver: mpsc::Receiver<Entry>,
        progress: &Progress,
        raw_limit: u64,
        comment_limit: u64,
        origin: Option<Instant>,
    ) -> io::Result<()> {
        // Recovery stays in this background owner. Read before creating this
        // session so the ordinary next restart cannot repeatedly announce it.
        ensure(&directory)?;
        if let Some(fault) = faults::previous(&directory) {
            progress
                .recovered_failure
                .store(fault.code(), Ordering::Release);
        }
        let (_guard, mut file, first_path) = new_file(&directory)?;
        let canonical = fs::canonicalize(&directory)?;
        let mut path = first_path.clone();
        let mut segment = 0usize;
        let header = header_with_magic(clock(), MAGIC_V2);
        let identity = sha256(&header);
        let mut chain = identity;
        file.write_all(&header)?;
        file.sync_all()?;
        let mut segment_bytes = header.len() as u64;
        progress.bytes.store(segment_bytes, Ordering::Release);
        let mut sequence = 0u64;
        let mut comments: Option<File> = None;
        let mut comment_bytes = 0u64;
        let mut failures: Option<File> = None;
        let mut failure_bytes = 0u64;
        let record_size = (V2_PAYLOAD + HASH) as u64;
        #[cfg(windows)]
        let mut sampler = origin.map(|origin| {
            resources::Sampler::new(first_path.with_extension("pnresource"), identity, origin)
        });
        #[cfg(not(windows))]
        let _ = origin;
        while let Some(entry) = {
            #[cfg(windows)]
            {
                receive_with_resources(&receiver, &mut sampler, progress, sequence)
            }
            #[cfg(not(windows))]
            {
                receiver.recv().ok()
            }
        } {
            let next = sequence
                .checked_add(1)
                .ok_or_else(|| io::Error::other("Diagnostic sequence exhausted"))?;
            let line = entry.comment.as_ref().map(|comment| {
                format!(
                    "event={next};routes={};result={}\n{}\n\n",
                    entry.routes.label(),
                    entry.finding.label(),
                    comment
                )
            });
            let line_bytes = line.as_ref().map_or(0, |line| line.len() as u64);
            if line_bytes > comment_limit {
                return Err(io::Error::other("Diagnostic comment size limit"));
            }
            if segment_bytes + record_size > raw_limit || comment_bytes + line_bytes > comment_limit
            {
                if sequence == 0 || segment + 1 >= MAX_SEGMENTS {
                    return Err(io::Error::other("Diagnostic journal segment limit"));
                }
                if !plain_directory(&directory) || fs::canonicalize(&directory)? != canonical {
                    return Err(io::Error::other("Diagnostic root changed"));
                }
                let next_segment = segment + 1;
                let prefix = continuation_header(identity, chain, next_segment, sequence);
                if prefix.len() as u64 + record_size > raw_limit {
                    return Err(io::Error::other("Diagnostic segment too small"));
                }
                file.sync_all()?;
                if let Some(output) = comments.take() {
                    output.sync_all()?;
                }
                let next_path = segment_path(&first_path, next_segment)?;
                let mut next_file = private_new(&next_path)?;
                next_file.write_all(&prefix)?;
                next_file.sync_all()?;
                chain = sha256(&prefix);
                segment_bytes = prefix.len() as u64;
                progress.bytes.fetch_add(segment_bytes, Ordering::Release);
                segment = next_segment;
                path = next_path;
                file = next_file;
                comment_bytes = 0;
            }
            // Explicitly typed comments remain private and separate. Flush
            // the comment first; only a synced raw record acknowledges it.
            if let Some(line) = line {
                if comments.is_none() {
                    if !plain_directory(&directory) || fs::canonicalize(&directory)? != canonical {
                        return Err(io::Error::other("Diagnostic root changed"));
                    }
                    comments = Some(private_new(&path.with_extension("pncomment.txt"))?);
                }
                let output = comments.as_mut().unwrap();
                output.write_all(line.as_bytes())?;
                output.sync_data()?;
                comment_bytes += line_bytes;
            }
            let bytes = record_v2(next, &entry);
            file.write_all(&bytes)?;
            file.sync_data()?;
            if let Some(fault) = entry.failure {
                if failures.is_none() {
                    if !plain_directory(&directory) || fs::canonicalize(&directory)? != canonical {
                        return Err(io::Error::other("Diagnostic root changed"));
                    }
                    let mut output = private_new(&first_path.with_extension("pnfault"))?;
                    let prefix = faults::header(identity);
                    output.write_all(&prefix)?;
                    failure_bytes = prefix.len() as u64;
                    failures = Some(output);
                }
                let record = faults::record(next, &bytes, fault);
                if failure_bytes + record.len() as u64 > faults::LIMIT {
                    return Err(io::Error::other("Diagnostic failure detail limit"));
                }
                let output = failures.as_mut().unwrap();
                output.write_all(&record)?;
                output.sync_data()?;
                failure_bytes += record.len() as u64;
            }
            chain = next_chain(chain, &bytes);
            sequence = next;
            segment_bytes += record_size;
            progress.bytes.fetch_add(record_size, Ordering::Release);
            #[cfg(windows)]
            if let Some(sampler) = &mut sampler {
                if !sampler.event(entry.event.kind, sequence, |path| {
                    if !plain_directory(&directory) || fs::canonicalize(&directory)? != canonical {
                        return Err(io::Error::other("Diagnostic root changed"));
                    }
                    private_new(path)
                }) {
                    progress.resource_failed.store(true, Ordering::Release);
                }
            }
            if matches!(
                entry.event.kind,
                Kind::ManualStart | Kind::ManualStop | Kind::ManualMarker
            ) {
                progress.boundaries.fetch_add(1, Ordering::Release);
            }
        }
        file.sync_all()
    }

    #[cfg(test)]
    pub(super) fn rotation_fixture(
        directory: PathBuf,
        entries: Vec<Entry>,
        raw_limit: u64,
        comment_limit: u64,
    ) -> io::Result<u64> {
        let (send, receive) = mpsc::channel();
        for entry in entries {
            send.send(entry)
                .map_err(|_| io::Error::other("fixture channel"))?;
        }
        drop(send);
        let progress = Progress::default();
        run_with_limits(
            directory,
            receive,
            &progress,
            raw_limit,
            comment_limit,
            None,
        )?;
        Ok(progress.bytes.load(Ordering::Acquire))
    }

    pub(crate) struct Logger {
        sender: Option<SyncSender<Entry>>,
        worker: Option<JoinHandle<io::Result<()>>>,
        previous: Option<Snapshot>,
        lost: u32,
        manual_open: bool,
        routes: Routes,
        started: Instant,
        progress: Arc<Progress>,
        boundaries: u64,
        manual_since: Option<Instant>,
        manual_seconds: u64,
        pending_failures: VecDeque<Entry>,
    }

    impl Logger {
        pub(crate) fn start(directory: PathBuf) -> Option<Self> {
            let (sender, receiver) = mpsc::sync_channel(256);
            let progress = Arc::new(Progress::default());
            let worker_progress = Arc::clone(&progress);
            let started = Instant::now();
            let worker = thread::Builder::new()
                .name("Pianino diagnostics".into())
                .spawn(move || {
                    let result = run(directory, receiver, &worker_progress, started);
                    if result.is_err() {
                        worker_progress.failed.store(true, Ordering::Release);
                    }
                    result
                })
                .ok()?;
            Some(Self {
                sender: Some(sender),
                worker: Some(worker),
                previous: None,
                lost: 0,
                manual_open: false,
                routes: Routes::default(),
                started,
                progress,
                boundaries: 0,
                manual_since: None,
                manual_seconds: 0,
                pending_failures: VecDeque::new(),
            })
        }

        fn envelope(
            &self,
            event: Event,
            routes: Routes,
            finding: Finding,
            comment: Option<String>,
        ) -> Entry {
            Entry {
                event,
                elapsed_ms: self.started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64,
                routes,
                finding,
                comment,
                failure: None,
            }
        }

        fn send(&mut self, event: Event) -> bool {
            self.send_entry(event, self.routes, Finding::None, None)
        }

        fn send_entry(
            &mut self,
            event: Event,
            routes: Routes,
            finding: Finding,
            comment: Option<String>,
        ) -> bool {
            if !self.flush_failures() {
                return false;
            }
            let entry = self.envelope(event, routes, finding, comment);
            match self.sender.as_ref().map(|sender| sender.try_send(entry)) {
                Some(Ok(())) => true,
                Some(Err(TrySendError::Full(_))) => false,
                _ => {
                    self.sender = None;
                    false
                }
            }
        }

        pub(crate) fn observe(&mut self, state: Snapshot) {
            self.flush_failures();
            if !state.valid() || self.previous == Some(state) {
                return;
            }
            let kind = if self.previous.is_none() {
                Kind::Started
            } else {
                Kind::Changed
            };
            if self.lost != 0
                && self.previous.is_some()
                && self.send(Event {
                    kind: Kind::LostEvents,
                    time_ms: clock(),
                    state,
                    lost: self.lost,
                })
            {
                self.lost = 0;
            }
            if self.send(Event {
                kind,
                time_ms: clock(),
                state,
                lost: 0,
            }) {
                self.previous = Some(state);
            } else {
                self.lost = self.lost.saturating_add(1);
            }
        }

        fn flush_failures(&mut self) -> bool {
            while let Some(entry) = self.pending_failures.pop_front() {
                match self.sender.as_ref().map(|sender| sender.try_send(entry)) {
                    Some(Ok(())) => (),
                    Some(Err(TrySendError::Full(entry))) => {
                        self.pending_failures.push_front(entry);
                        return false;
                    }
                    _ => {
                        self.sender = None;
                        self.progress.failed.store(true, Ordering::Release);
                        return false;
                    }
                }
            }
            true
        }

        /// Retain a real typed worker outcome without disk I/O or blocking a
        /// callback. Full queues keep at most 256 failures in order; the final
        /// post-pump finish drains these before its terminal event.
        pub(crate) fn record_failure(&mut self, fault: faults::Fault) -> bool {
            if !fault.valid() {
                return false;
            }
            let state = self.previous.unwrap_or_default();
            self.observe(state);
            if self.previous.is_none()
                || self.sender.is_none()
                || self.pending_failures.len() >= 256
            {
                self.lost = self.lost.saturating_add(1);
                return false;
            }
            let mut entry = self.envelope(
                Event {
                    kind: Kind::Changed,
                    time_ms: clock(),
                    state,
                    lost: 0,
                },
                self.routes,
                Finding::None,
                None,
            );
            entry.failure = Some(fault);
            self.pending_failures.push_back(entry);
            self.flush_failures();
            self.sender.is_some()
        }

        /// Only typed content from a fully validated, prior journal/sidecar
        /// can become a one-time startup notice. This method performs no I/O.
        pub(crate) fn take_recovered_failure(&mut self) -> Option<faults::Fault> {
            faults::Fault::from_code(self.progress.recovered_failure.swap(0, Ordering::AcqRel))
        }

        /// Queue an explicit, content-free marker even if the state has not changed.
        /// Success means queued, not yet synced by the background writer.
        pub(crate) fn mark(
            &mut self,
            state: Snapshot,
            finding: Finding,
            comment: Option<String>,
        ) -> bool {
            if finding == Finding::None
                || (!self.manual_open && (finding != Finding::Failure || comment.is_some()))
                || comment.as_ref().is_some_and(|c| {
                    private_comment(c).ok().flatten().as_deref() != Some(c.as_str())
                })
            {
                return false;
            }
            self.explicit(Kind::ManualMarker, state, self.routes, finding, comment)
        }

        pub(crate) fn manual_boundary(
            &mut self,
            start: bool,
            state: Snapshot,
            selected: Routes,
        ) -> bool {
            if self.manual_open == start || (start && (selected.is_empty() || !selected.valid())) {
                return false;
            }
            let kind = if start {
                Kind::ManualStart
            } else {
                Kind::ManualStop
            };
            let routes = if start { selected } else { self.routes };
            if !self.explicit(kind, state, routes, Finding::None, None) {
                return false;
            }
            self.manual_open = start;
            self.routes = if start { routes } else { Routes::default() };
            if start {
                self.manual_since = Some(Instant::now());
                self.manual_seconds = 0;
            } else if let Some(since) = self.manual_since.take() {
                self.manual_seconds = since.elapsed().as_secs();
            }
            true
        }

        pub(crate) fn status(&self) -> Status {
            // Only confirmed writes are counted. No file I/O or blocking in
            // the UI thread; monotonic time ignores system-clock corrections.
            let synced = self.progress.boundaries.load(Ordering::Acquire);
            let bytes = self.progress.bytes.load(Ordering::Acquire);
            Status {
                ready: bytes != 0,
                failed: self.progress.failed.load(Ordering::Acquire)
                    || self.worker.as_ref().is_some_and(JoinHandle::is_finished),
                resource_failed: self.progress.resource_failed.load(Ordering::Acquire),
                active: self.manual_open,
                routes: self.routes,
                pending: synced < self.boundaries,
                seconds: self
                    .manual_since
                    .map_or(self.manual_seconds, |t| t.elapsed().as_secs()),
                bytes,
            }
        }

        fn explicit(
            &mut self,
            kind: Kind,
            state: Snapshot,
            routes: Routes,
            finding: Finding,
            comment: Option<String>,
        ) -> bool {
            self.observe(state);
            if self.previous.is_none()
                || !state.valid()
                || self.progress.failed.load(Ordering::Acquire)
            {
                return false;
            }
            let queued = self.send_entry(
                Event {
                    kind,
                    time_ms: clock(),
                    state,
                    lost: 0,
                },
                routes,
                finding,
                comment,
            );
            if queued {
                self.boundaries = self.boundaries.saturating_add(1);
            } else {
                self.lost = self.lost.saturating_add(1);
            }
            queued
        }

        /// Only called after the window message pump is finished (never
        /// inside audio, a render callback or a key handler).
        pub(crate) fn finish(mut self, kind: Kind, state: Snapshot) -> bool {
            let mut good = true;
            if let Some(sender) = self.sender.take() {
                if self.previous.is_none() && kind != Kind::StartupFailed {
                    good &= sender
                        .send(self.envelope(
                            Event {
                                kind: Kind::Started,
                                time_ms: clock(),
                                state,
                                lost: 0,
                            },
                            Routes::default(),
                            Finding::None,
                            None,
                        ))
                        .is_ok();
                }
                while let Some(entry) = self.pending_failures.pop_front() {
                    good &= sender.send(entry).is_ok();
                }
                if self.lost != 0 && kind != Kind::StartupFailed {
                    good &= sender
                        .send(self.envelope(
                            Event {
                                kind: Kind::LostEvents,
                                time_ms: clock(),
                                state,
                                lost: self.lost,
                            },
                            self.routes,
                            Finding::None,
                            None,
                        ))
                        .is_ok();
                }
                good &= sender
                    .send(self.envelope(
                        Event {
                            kind,
                            time_ms: clock(),
                            state,
                            lost: 0,
                        },
                        self.routes,
                        Finding::None,
                        None,
                    ))
                    .is_ok();
            } else {
                good = false;
            }
            let written = self
                .worker
                .take()
                .is_some_and(|worker| worker.join().is_ok_and(|r| r.is_ok()));
            good && written
        }
    }

    #[test]
    fn queued_failure_survives_a_full_writer_queue_and_precedes_terminal_record() {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "pianino-failure-pressure-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let (sender, receiver) = mpsc::sync_channel(1);
        let progress = Arc::new(Progress::default());
        let mut logger = Logger {
            sender: Some(sender),
            worker: None,
            previous: None,
            lost: 0,
            manual_open: false,
            routes: Routes::default(),
            started: Instant::now(),
            progress: Arc::clone(&progress),
            boundaries: 0,
            manual_since: None,
            manual_seconds: 0,
            pending_failures: VecDeque::new(),
        };
        let fault = faults::Fault {
            operation: faults::Operation::Document,
            reason: faults::Reason::WorkerPanic,
        };
        assert!(logger.record_failure(fault));
        assert_eq!(logger.pending_failures.len(), 1);
        // The observer must not overtake a retained failure with a newer
        // timestamp; lost ordinary states are explicit in the terminal log.
        logger.observe(Snapshot {
            volume: 42,
            ..Snapshot::default()
        });
        assert!(logger.lost > 0);
        let target = directory.clone();
        let origin = logger.started;
        logger.worker = Some(thread::spawn(move || {
            run(target, receiver, &progress, origin)
        }));
        assert!(logger.finish(Kind::Closed, Snapshot::default()));
        let sidecar = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.extension().is_some_and(|ext| ext == "pnfault"))
            .unwrap();
        let raw = fs::read(sidecar.with_extension("pndiag")).unwrap();
        let decoded = decode(&raw).unwrap();
        assert!(!decoded.incomplete);
        assert!(decoded.text.contains("kind=lost-events"));
        assert_eq!(
            faults::report(&fs::read(sidecar).unwrap(), &[&raw])
                .unwrap()
                .last,
            Some(fault)
        );
        fs::remove_dir_all(directory).unwrap();
    }
}
#[cfg(any(windows, test))]
#[allow(unused_imports)]
pub(crate) use writer::{Logger, Status};

#[cfg(test)]
pub(crate) fn maximum_rotation_test_artifact(directory: &std::path::Path) -> std::io::Result<u64> {
    use std::fs;
    fs::create_dir_all(directory)?;
    let stem = "session-00000000000000000000000000000000-00000001-00";
    let header = header_with_magic(1_800_000_000_000, MAGIC_V2);
    let identity = sha256(&header);
    let mut chain = identity;
    let mut sequence = 0u64;
    let size = V2_PAYLOAD + HASH;
    let first_capacity = (MAX_RAW_BYTES as usize - header.len()) / size;
    let next_capacity = (MAX_RAW_BYTES as usize - CONTINUATION_HEADER) / size;
    let total = (first_capacity + (MAX_SEGMENTS - 1) * next_capacity) as u64;
    let selected = Routes::parse("T18,T43.05").unwrap();
    for index in 0..MAX_SEGMENTS {
        let mut bytes = if index == 0 {
            header.clone()
        } else {
            continuation_header(identity, chain, index, sequence)
        };
        chain = sha256(&bytes);
        let capacity = if index == 0 {
            first_capacity
        } else {
            next_capacity
        };
        for _ in 0..capacity {
            sequence += 1;
            let (kind, routes, finding) = match sequence {
                1 => (Kind::Started, Routes::default(), Finding::None),
                2 => (Kind::ManualStart, selected, Finding::None),
                3 => (Kind::ManualMarker, selected, Finding::Failure),
                n if n == total - 2 => (Kind::ManualMarker, selected, Finding::Passed),
                n if n == total - 1 => (Kind::ManualStop, selected, Finding::None),
                n if n == total => (Kind::Closed, Routes::default(), Finding::None),
                _ => (Kind::Changed, selected, Finding::None),
            };
            let entry = Entry {
                event: Event {
                    kind,
                    time_ms: 1_800_000_000_000 + sequence,
                    state: Snapshot::default(),
                    lost: 0,
                },
                elapsed_ms: sequence * 10,
                routes,
                finding,
                comment: (sequence == 3).then(|| "PRIVATE-MAX-VOLUME-COMMENT".into()),
                failure: None,
            };
            let record = record_v2(sequence, &entry);
            chain = next_chain(chain, &record);
            bytes.extend(record);
        }
        let name = if index == 0 {
            format!("{stem}.pndiag")
        } else {
            format!("{stem}-s{index:02x}.pndiag")
        };
        fs::write(directory.join(name), bytes)?;
    }
    fs::write(
        directory.join(format!("{stem}.pncomment.txt")),
        b"PRIVATE-MAX-VOLUME-COMMENT",
    )?;
    assert_eq!(sequence, total);
    Ok(total)
}

#[cfg(test)]
pub(crate) fn rotation_test_artifact(directory: std::path::PathBuf) -> std::io::Result<u64> {
    let selected = Routes::parse("T18").unwrap();
    let make = |kind, elapsed_ms, routes, finding, comment: Option<&str>| Entry {
        event: Event {
            kind,
            time_ms: 100,
            state: Snapshot::default(),
            lost: 0,
        },
        elapsed_ms,
        routes,
        finding,
        comment: comment.map(str::to_owned),
        failure: None,
    };
    writer::rotation_fixture(
        directory,
        vec![
            make(Kind::Started, 0, Routes::default(), Finding::None, None),
            make(Kind::ManualStart, 10, selected, Finding::None, None),
            make(
                Kind::ManualMarker,
                20,
                selected,
                Finding::Failure,
                Some("PRIVATE-ROTATION-COMMENT"),
            ),
            make(Kind::ManualStop, 30, selected, Finding::None, None),
            make(Kind::Closed, 40, Routes::default(), Finding::None, None),
        ],
        330,
        512,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
    };

    #[test]
    fn actual_rotation_preserves_sequence_route_findings_and_private_comments() {
        static NEXT_ROTATION: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "pn-diag-rotation-{}-{}",
            std::process::id(),
            NEXT_ROTATION.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&base).unwrap();
        let routes = Routes::parse("T18,T43.05").unwrap();
        let make = |kind, elapsed_ms, routes, finding, comment: Option<&str>| Entry {
            event: Event {
                kind,
                time_ms: 100,
                state: Snapshot::default(),
                lost: 0,
            },
            elapsed_ms,
            routes,
            finding,
            comment: comment.map(str::to_owned),
            failure: None,
        };
        for (index, (raw_limit, comment_limit)) in [(330, 512), (4096, 110)].into_iter().enumerate()
        {
            let directory = base.join(index.to_string());
            let events = vec![
                make(Kind::Started, 0, Routes::default(), Finding::None, None),
                make(Kind::ManualStart, 10, routes, Finding::None, None),
                make(
                    Kind::ManualMarker,
                    20,
                    routes,
                    Finding::Failure,
                    Some("PRIVATE-FIXTURE-AAAAAAAAAAAAAAA"),
                ),
                make(
                    Kind::ManualMarker,
                    30,
                    routes,
                    Finding::Passed,
                    Some("PRIVATE-FIXTURE-BBBBBBBBBBBBBBB"),
                ),
                make(Kind::ManualStop, 40, routes, Finding::None, None),
                make(Kind::Closed, 50, Routes::default(), Finding::None, None),
            ];
            let written =
                writer::rotation_fixture(directory.clone(), events, raw_limit, comment_limit)
                    .unwrap();
            let mut files = fs::read_dir(&directory)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "pndiag"))
                .collect::<Vec<_>>();
            files.sort_by_key(|path| {
                let name = path.file_stem().unwrap().to_str().unwrap();
                name.rsplit_once("-s")
                    .map_or(0, |(_, s)| usize::from_str_radix(s, 16).unwrap())
            });
            assert!(files.len() > 1);
            let data = files
                .iter()
                .map(|path| fs::read(path).unwrap())
                .collect::<Vec<_>>();
            assert_eq!(
                written,
                data.iter().map(|bytes| bytes.len() as u64).sum::<u64>()
            );
            assert!(data.iter().all(|bytes| bytes.len() as u64 <= raw_limit));
            let refs = data.iter().map(Vec::as_slice).collect::<Vec<_>>();
            let result = decode_segments(&refs).unwrap();
            assert_eq!(result.records, 6);
            assert!(!result.incomplete);
            assert!(
                result
                    .text
                    .contains("manual.route=T18;reported-failure=1;reported-pass=1")
            );
            assert!(!result.text.contains("PRIVATE-FIXTURE"));
            // Even a correctly chained empty continuation after a real
            // terminal record is invalid, not another completed segment.
            let identity = sha256(&refs[0][..HEADER + HASH]);
            let mut chain = identity;
            let mut count = 0;
            for (index, bytes) in refs.iter().enumerate() {
                let offset = if index == 0 {
                    HEADER + HASH
                } else {
                    chain = sha256(&bytes[..CONTINUATION_HEADER]);
                    CONTINUATION_HEADER
                };
                for record in bytes[offset..].chunks_exact(V2_PAYLOAD + HASH) {
                    chain = next_chain(chain, record);
                    count += 1;
                }
            }
            let extra = continuation_header(identity, chain, refs.len(), count);
            let mut invalid = refs.clone();
            invalid.push(&extra);
            assert!(decode_segments(&invalid).is_err());
            *invalid.last_mut().unwrap() = &extra[..5];
            assert!(decode_segments(&invalid).is_err());
            let private = fs::read_dir(&directory)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| {
                    path.file_name()
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .ends_with(".pncomment.txt")
                })
                .map(|path| {
                    let raw = fs::read_to_string(path).unwrap();
                    assert!(raw.len() as u64 <= comment_limit);
                    raw
                })
                .collect::<Vec<_>>()
                .join("");
            assert!(private.contains("event=3;") && private.contains("event=4;"));
            assert!(
                private.contains("PRIVATE-FIXTURE-AAAA")
                    && private.contains("PRIVATE-FIXTURE-BBBB")
            );
            // Missing/reordered continuation or modified complete record refuses the chain.
            let mut swapped = refs.clone();
            swapped.swap(0, 1);
            assert!(decode_segments(&swapped).is_err());
            if refs.len() > 2 {
                let mut missing = refs.clone();
                missing.remove(1);
                assert!(decode_segments(&missing).is_err());
            }
            let last = refs.last().unwrap();
            let mut torn = refs.clone();
            *torn.last_mut().unwrap() = &last[..last.len() - 1];
            let partial = decode_segments(&torn).unwrap();
            assert!(partial.incomplete && partial.records == 5);
            let mut corrupt = last.to_vec();
            let tail = corrupt.len() - 1;
            corrupt[tail] ^= 1;
            *torn.last_mut().unwrap() = &corrupt;
            assert!(decode_segments(&torn).is_err());
        }
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn borrowed_segments_match_flat_wire_and_reject_corrupt_records() {
        let header = header_with_magic(100, MAGIC_V2);
        let identity = sha256(&header);
        let mut records = Vec::new();
        for n in 0..129 {
            let kind = match n {
                0 => Kind::Started,
                128 => Kind::Closed,
                _ => Kind::Changed,
            };
            records.push(record_v2(
                n + 1,
                &Entry {
                    event: Event {
                        kind,
                        time_ms: 100 + n,
                        state: Snapshot::default(),
                        lost: 0,
                    },
                    elapsed_ms: n,
                    routes: Routes::default(),
                    finding: Finding::None,
                    comment: None,
                    failure: None,
                },
            ));
        }
        let mut flat = header.clone();
        for row in &records {
            flat.extend(row);
        }
        let oracle = decode(&flat).unwrap();
        for split in [1, 17, 63, 128] {
            let mut first = header.clone();
            let mut chain = identity;
            for row in &records[..split] {
                first.extend(row);
                chain = next_chain(chain, row);
            }
            let prefix = continuation_header(identity, chain, 1, split as u64);
            let mut second = prefix.clone();
            for row in &records[split..] {
                second.extend(row);
            }
            let proof = decode_segments(&[&first, &second]).unwrap();
            assert_eq!(proof.records, oracle.records);
            assert_eq!(proof.incomplete, oracle.incomplete);
            assert_eq!(
                proof.text,
                format!("{}segments=2;continuation-partial=false\n", oracle.text)
            );
            let partial = decode_segments(&[&first, &prefix[..prefix.len() - 1]]).unwrap();
            assert_eq!(partial.records, split);
            assert!(partial.incomplete);
            assert!(partial.text.contains("partial-tail=true"));
            let last = second.len() - 1;
            second[last] ^= 1;
            assert!(decode_segments(&[&first, &second]).is_err());
        }
    }

    #[test]
    fn route_validation_and_private_comment_are_bounded() {
        assert_eq!(
            Routes::parse("t43.46, T1; T18 T18").unwrap().label(),
            "T01,T18,T43.46"
        );
        for bad in [
            "",
            "T00",
            "T31",
            "T44",
            "T43.00",
            "T43.47",
            "T18.01",
            "T43.1",
            "other",
            "T1 T2 T3 T4 T5 T6 T7 T8 T9 T10 T11 T12 T13",
        ] {
            assert!(Routes::parse(bad).is_err(), "{bad}");
        }
        assert!(private_comment("a\nb").is_err());
        assert!(private_comment(&"x".repeat(257)).is_err());
        assert_eq!(
            private_comment("  note  ").unwrap().as_deref(),
            Some("note")
        );
    }

    #[test]
    fn v2_reader_refuses_changed_routes_nonmonotonic_clock_and_forged_result() {
        let a = Routes::parse("T18,T43.05").unwrap();
        let b = Routes::parse("T24").unwrap();
        let make = |kind, elapsed_ms, routes, finding| Entry {
            event: Event {
                kind,
                time_ms: 100,
                state: Snapshot::default(),
                lost: 0,
            },
            elapsed_ms,
            routes,
            finding,
            comment: None,
            failure: None,
        };
        let encode = |entries: &[Entry]| {
            let mut raw = header_with_magic(100, MAGIC_V2);
            for (i, entry) in entries.iter().enumerate() {
                raw.extend(record_v2(i as u64 + 1, entry));
            }
            raw
        };
        let started = || make(Kind::Started, 0, Routes::default(), Finding::None);
        let start = || make(Kind::ManualStart, 10, a, Finding::None);
        let end = || make(Kind::ManualStop, 30, a, Finding::None);
        let close = || make(Kind::Closed, 40, Routes::default(), Finding::None);
        let good = encode(&[
            started(),
            start(),
            make(Kind::ManualMarker, 20, a, Finding::Blocked),
            end(),
            close(),
        ]);
        let decoded = decode(&good).unwrap();
        assert!(!decoded.incomplete);
        assert!(
            decoded
                .text
                .contains("routes=T18,T43.05;result=reported-blocked")
        );
        assert!(
            decoded
                .text
                .contains("manual.route=T18;reported-failure=0;reported-pass=0;reported-blocked=1")
        );
        assert!(
            decode(&encode(&[
                started(),
                start(),
                make(Kind::ManualMarker, 20, b, Finding::Passed)
            ]))
            .is_err()
        );
        assert!(
            decode(&encode(&[
                started(),
                start(),
                make(Kind::ManualMarker, 9, a, Finding::Failure)
            ]))
            .is_err()
        );
        assert!(
            decode(&encode(&[
                started(),
                make(Kind::Changed, 20, Routes::default(), Finding::Passed)
            ]))
            .is_err()
        );
        assert!(
            decode(&encode(&[
                started(),
                start(),
                make(Kind::Closed, 40, a, Finding::None)
            ]))
            .unwrap()
            .incomplete
        );
        assert!(decode(&good[..good.len() - 1]).unwrap().incomplete);
    }

    #[test]
    fn journal_checks_all_records_without_accepting_an_arbitrary_suffix() {
        let state = Snapshot {
            dpi: 120,
            backend: 2,
            buffer_frames: 512,
            volume: 65,
            queue_items: 2,
            ..Snapshot::default()
        };
        let mut bytes = header(123);
        for (index, kind) in [Kind::Started, Kind::Changed, Kind::Closed]
            .into_iter()
            .enumerate()
        {
            bytes.extend(record(
                index as u64 + 1,
                Event {
                    kind,
                    time_ms: 124 + index as u64,
                    state,
                    lost: 0,
                },
            ));
        }
        let decoded = decode(&bytes).unwrap();
        assert_eq!(decoded.records, 3);
        assert!(!decoded.incomplete);
        assert!(decoded.text.contains("dpi=120;backend=2;buffer-frames=512"));
        let partial = decode(&bytes[..bytes.len() - 1]).unwrap();
        assert_eq!(partial.records, 2);
        assert!(partial.incomplete);
        bytes[HEADER + HASH + 21] ^= 1;
        assert!(decode(&bytes).is_err());
        assert!(decode(b"cookie=PRIVATE").is_err());
    }

    #[test]
    fn decoder_preserves_an_unfinished_manual_check_without_calling_it_complete() {
        let state = Snapshot::default();
        let mut bytes = header(789);
        for (i, kind) in [Kind::Started, Kind::ManualStart, Kind::Closed]
            .into_iter()
            .enumerate()
        {
            bytes.extend(record(
                i as u64 + 1,
                Event {
                    kind,
                    time_ms: 790 + i as u64,
                    state,
                    lost: 0,
                },
            ));
        }
        let decoded = decode(&bytes).unwrap();
        assert!(decoded.incomplete);
        assert!(decoded.text.contains("manual-verification=interrupted"));
    }

    #[test]
    fn manual_status_distinguishes_queued_synced_and_writer_failure() {
        use std::time::{Duration, Instant};
        let dir = std::env::temp_dir().join(format!("pn-diag-status-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let wait = |check: &dyn Fn() -> bool| {
            let until = Instant::now() + Duration::from_secs(5);
            while !check() {
                assert!(Instant::now() < until, "diagnostics writer did not settle");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let mut logger = Logger::start(dir.clone()).unwrap();
        let routes = Routes::parse("T18, T43.05").unwrap();
        assert!(logger.manual_boundary(true, Snapshot::default(), routes));
        wait(&|| logger.status().ready && !logger.status().pending);
        let active = logger.status();
        assert!(active.active && !active.failed && active.bytes >= 73 + 2 * 96);
        assert!(active.label().contains("Ручная запись идёт"));
        assert!(logger.mark(Snapshot::default(), Finding::Failure, None));
        assert!(logger.manual_boundary(false, Snapshot::default(), Routes::default()));
        wait(&|| !logger.status().pending && logger.status().bytes >= active.bytes + 2 * 96);
        assert!(!logger.status().active);
        assert!(logger.status().label().contains("Ручная запись не идёт"));
        assert!(logger.finish(Kind::Closed, Snapshot::default()));
        let invalid = dir.join("not-a-directory");
        fs::write(&invalid, b"protected").unwrap();
        let broken = Logger::start(invalid.clone()).unwrap();
        wait(&|| broken.status().failed);
        assert!(!broken.status().ready);
        assert!(broken.status().label().contains("Ошибка записи"));
        assert!(!broken.finish(Kind::Closed, Snapshot::default()));
        assert_eq!(fs::read(&invalid).unwrap(), b"protected");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn actual_local_writer_keeps_entire_session_and_distinct_files() {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pn-diag-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let mut first = Logger::start(dir.clone()).unwrap();
        first.observe(Snapshot::default());
        first.observe(Snapshot {
            phase: 2,
            ..Snapshot::default()
        });
        first.observe(Snapshot {
            phase: 2,
            ..Snapshot::default()
        });
        let routes = Routes::parse("T18,T43.05").unwrap();
        assert!(first.manual_boundary(true, Snapshot::default(), routes));
        assert!(!first.manual_boundary(true, Snapshot::default(), routes));
        assert!(first.mark(
            Snapshot {
                phase: 2,
                ..Snapshot::default()
            },
            Finding::Failure,
            Some("PRIVATE_COMMENT_TEST".into())
        ));
        assert!(first.mark(Snapshot::default(), Finding::Passed, None));
        assert!(first.manual_boundary(false, Snapshot::default(), Routes::default()));
        assert!(!first.manual_boundary(false, Snapshot::default(), Routes::default()));
        assert!(first.finish(Kind::Closed, Snapshot::default()));
        let second = Logger::start(dir.clone()).unwrap();
        assert!(second.finish(Kind::StartupFailed, Snapshot::default()));
        let logs: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().and_then(|s| s.to_str()) == Some("pndiag"))
            .map(|path| decode(&fs::read(path).unwrap()).unwrap())
            .collect();
        assert_eq!(logs.len(), 2);
        assert!(
            logs.iter()
                .all(|log| !log.text.contains("PRIVATE_COMMENT_TEST"))
        );
        assert!(logs.iter().any(|log| {
            log.text
                .contains("manual.route=T18;reported-failure=1;reported-pass=1")
                && log
                    .text
                    .contains("manual.route=T43.05;reported-failure=1;reported-pass=1")
                && log.text.contains("comment=local-only")
        }));
        let notes = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.to_string_lossy().ends_with(".pncomment.txt"))
            .collect::<Vec<_>>();
        assert_eq!(notes.len(), 1);
        assert!(
            fs::read_to_string(&notes[0])
                .unwrap()
                .contains("PRIVATE_COMMENT_TEST")
        );
        assert!(logs.iter().all(|log| !log.incomplete));
        assert!(logs.iter().any(|log| {
            log.text.contains("kind=manual-start;")
                && log.text.contains("kind=manual-marker;phase=2;")
                && log.text.contains("kind=manual-stop;")
        }));
        assert!(
            logs.iter()
                .any(|log| log.text.contains("kind=startup-failed"))
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
