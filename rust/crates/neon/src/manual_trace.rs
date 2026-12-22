//! Explicit, local-only annotations for a manual verification session.
//! This format is separate from PNDIAG01: ordinary diagnostics never collect
//! typed comments. It contains only user-selected routes and a user-written
//! marker. Export must ask separately before including annotations.
use pianino_midi::project_file::sha256;

const MAGIC: &[u8; 8] = b"PNMANU01";
const HASH: usize = 32;
const HEADER: usize = 8 + 20 + 32 + 32;
pub const MAX_FILE: usize = 8 * 1024 * 1024;
pub const MAX_COMMENT: usize = 768;
const MAX_ROUTES: usize = 16;
const MAX_RECORD: usize = 8 + 8 + 8 + 1 + 1 + 2 * MAX_ROUTES + 2 + MAX_COMMENT;
const BAD: &str = "Некорректный журнал ручной проверки.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Route(u16);

impl Route {
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        let pair = |digits: &[u8]| -> Option<u16> {
            if digits.len() != 2 || !digits.iter().all(u8::is_ascii_digit) {
                return None;
            }
            Some(u16::from(digits[0] - b'0') * 10 + u16::from(digits[1] - b'0'))
        };
        match bytes {
            [b'T', a, b] => Self::from_code(pair(&[*a, *b])?),
            [b'T', b'4', b'3', b'.', a, b] => {
                Self::from_code(4300 + pair(&[*a, *b])?)
            }
            _ => None,
        }
    }

    fn from_code(code: u16) -> Option<Self> {
        (matches!(code, 1..=30 | 32..=43 | 4301..=4346)).then_some(Self(code))
    }

    pub fn label(self) -> String {
        if self.0 >= 4301 {
            format!("T43.{:02}", self.0 - 4300)
        } else {
            format!("T{:02}", self.0)
        }
    }
}

/// Session identity is unique to the explicit manual check; raw_header
/// binds it to its exact checksummed PNDIAG01 header, not a user path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub build: [u8; 20],
    pub raw_header: [u8; 32],
    pub session: [u8; 32],
}

impl Header {
    pub fn encode(&self) -> Result<Vec<u8>, &'static str> {
        if self.raw_header == [0; 32] || self.session == [0; 32] {
            return Err(BAD);
        }
        let mut bytes = Vec::with_capacity(HEADER + HASH);
        bytes.extend(MAGIC);
        bytes.extend(self.build);
        bytes.extend(self.raw_header);
        bytes.extend(self.session);
        bytes.extend(sha256(&bytes));
        Ok(bytes)
    }

    fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() != HEADER + HASH || &bytes[..8] != MAGIC
            || sha256(&bytes[..HEADER]) != bytes[HEADER..]
        {
            return Err(BAD);
        }
        let value = Self {
            build: bytes[8..28].try_into().map_err(|_| BAD)?,
            raw_header: bytes[28..60].try_into().map_err(|_| BAD)?,
            session: bytes[60..92].try_into().map_err(|_| BAD)?,
        };
        value.encode()?;
        Ok(value)
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Start = 1,
    Routes = 2,
    Marker = 3,
    Stop = 4,
}

impl Kind {
    fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            1 => Self::Start,
            2 => Self::Routes,
            3 => Self::Marker,
            4 => Self::Stop,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub sequence: u64,
    pub utc_ms: u64,
    pub elapsed_ms: u64,
    pub kind: Kind,
    pub routes: Vec<Route>,
    pub comment: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    New,
    Recording,
    Closed,
}

/// Validation is shared by the writer and reader. UTC may move backwards
/// due to a clock correction; the elapsed monotonic counter may not.
#[derive(Default)]
struct State {
    phase: Phase,
    sequence: u64,
    elapsed: u64,
    routes: Vec<Route>,
}

impl State {
    fn validate(&self, r: &Record) -> Result<(), &'static str> {
        if self.sequence.checked_add(1) != Some(r.sequence)
            || r.elapsed_ms < self.elapsed
            || r.routes.is_empty()
            || r.routes.len() > MAX_ROUTES
            || !r.routes.windows(2).all(|pair| pair[0] < pair[1])
            || r.comment.len() > MAX_COMMENT
            || r.comment.chars().any(char::is_control)
            || r.kind != Kind::Marker && !r.comment.is_empty()
        {
            return Err(BAD);
        }
        match (self.phase, r.kind) {
            (Phase::New, Kind::Start) if r.elapsed_ms == 0 => Ok(()),
            (Phase::Recording, Kind::Routes) if self.routes != r.routes => Ok(()),
            (Phase::Recording, Kind::Marker | Kind::Stop) if self.routes == r.routes => Ok(()),
            _ => Err(BAD),
        }
    }

    fn apply(&mut self, r: &Record) {
        self.sequence = r.sequence;
        self.elapsed = r.elapsed_ms;
        self.routes.clone_from(&r.routes);
        self.phase = if r.kind == Kind::Stop { Phase::Closed } else { Phase::Recording };
    }
}

fn payload(r: &Record) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(MAX_RECORD);
    bytes.extend(r.sequence.to_le_bytes());
    bytes.extend(r.utc_ms.to_le_bytes());
    bytes.extend(r.elapsed_ms.to_le_bytes());
    bytes.extend([r.kind as u8, r.routes.len() as u8]);
    for route in &r.routes {
        bytes.extend(route.0.to_le_bytes());
    }
    bytes.extend((r.comment.len() as u16).to_le_bytes());
    bytes.extend(r.comment.as_bytes());
    bytes
}

fn read_payload(bytes: &[u8]) -> Result<Record, &'static str> {
    if bytes.len() < 28 {
        return Err(BAD);
    }
    let count = usize::from(bytes[25]);
    if count == 0 || count > MAX_ROUTES || bytes.len() < 28 + 2 * count {
        return Err(BAD);
    }
    let end = 26 + 2 * count;
    let len = usize::from(u16::from_le_bytes(bytes[end..end + 2].try_into().map_err(|_| BAD)?));
    if len > MAX_COMMENT || bytes.len() != end + 2 + len {
        return Err(BAD);
    }
    let routes = bytes[26..end].chunks_exact(2).map(|pair| {
        Route::from_code(u16::from_le_bytes(pair.try_into().map_err(|_| BAD)?)).ok_or(BAD)
    }).collect::<Result<Vec<_>, _>>()?;
    Ok(Record {
        sequence: u64::from_le_bytes(bytes[..8].try_into().map_err(|_| BAD)?),
        utc_ms: u64::from_le_bytes(bytes[8..16].try_into().map_err(|_| BAD)?),
        elapsed_ms: u64::from_le_bytes(bytes[16..24].try_into().map_err(|_| BAD)?),
        kind: Kind::from_byte(bytes[24]).ok_or(BAD)?,
        routes,
        comment: std::str::from_utf8(&bytes[end + 2..]).map_err(|_| BAD)?.to_owned(),
    })
}

fn chained(previous: [u8; HASH], data: &[u8]) -> [u8; HASH] {
    let mut bytes = Vec::with_capacity(HASH + data.len());
    bytes.extend(previous);
    bytes.extend(data);
    sha256(&bytes)
}

/// The future background writer owns disk I/O and segment rotation; this
/// codec does not collect events, open files or authorize report sharing.
pub struct Encoder {
    state: State,
    previous: [u8; HASH],
    size: usize,
}

impl Encoder {
    pub fn begin(header: &Header) -> Result<(Self, Vec<u8>), &'static str> {
        let bytes = header.encode()?;
        Ok((Self {
            state: State::default(),
            previous: sha256(&bytes),
            size: bytes.len(),
        }, bytes))
    }

    pub fn append(&mut self, r: &Record) -> Result<Vec<u8>, &'static str> {
        self.state.validate(r)?;
        let body = payload(r);
        let mut data = Vec::with_capacity(4 + body.len() + HASH);
        data.extend((body.len() as u32).to_le_bytes());
        data.extend(body);
        let digest = chained(self.previous, &data);
        data.extend(digest);
        let next = self.size.checked_add(data.len()).ok_or(BAD)?;
        if next > MAX_FILE {
            return Err("Достигнут предел файла ручной проверки; требуется новый сегмент.");
        }
        self.previous = digest;
        self.size = next;
        self.state.apply(r);
        Ok(data)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Decoded {
    pub header: Header,
    pub records: Vec<Record>,
    pub incomplete: bool,
    pub partial_tail: bool,
}

/// A torn suffix preserves complete authenticated records. A complete
/// malformed record, invalid order or changed checksum refuses the log.
pub fn decode(bytes: &[u8]) -> Result<Decoded, &'static str> {
    if bytes.len() > MAX_FILE || bytes.len() < HEADER + HASH {
        return Err(BAD);
    }
    let head = &bytes[..HEADER + HASH];
    let header = Header::decode(head)?;
    let mut previous = sha256(head);
    let mut state = State::default();
    let mut position = head.len();
    let mut records = Vec::new();
    while position < bytes.len() {
        let remain = &bytes[position..];
        if remain.len() < 4 {
            break;
        }
        let size = u32::from_le_bytes(remain[..4].try_into().map_err(|_| BAD)?) as usize;
        if !(28..=MAX_RECORD).contains(&size) {
            return Err(BAD);
        }
        let end = 4 + size;
        if remain.len() < end + HASH {
            break;
        }
        let digest = chained(previous, &remain[..end]);
        if digest != remain[end..end + HASH] {
            return Err(BAD);
        }
        let r = read_payload(&remain[4..end])?;
        state.validate(&r)?;
        state.apply(&r);
        records.push(r);
        previous = digest;
        position += end + HASH;
    }
    let partial_tail = position != bytes.len();
    Ok(Decoded {
        header,
        records,
        partial_tail,
        incomplete: partial_tail || state.phase != Phase::Closed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> Header {
        Header { build: [1; 20], raw_header: [2; 32], session: [3; 32] }
    }

    fn record(sequence: u64, elapsed_ms: u64, kind: Kind, routes: &[&str], comment: &str) -> Record {
        Record {
            sequence,
            utc_ms: 1000 - elapsed_ms, // Simulate a wall-clock correction.
            elapsed_ms,
            kind,
            routes: routes.iter().map(|text| Route::parse(text).unwrap()).collect(),
            comment: comment.into(),
        }
    }

    #[test]
    fn route_domain_covers_active_spec_and_p09_not_withdrawn_t31() {
        for bad in ["T00", "T31", "T44", "T43.00", "T43.47", "T1", "T18.1", "t01", " T01"] {
            assert!(Route::parse(bad).is_none(), "{bad}");
        }
        for n in (1..=43).filter(|n| *n != 31) {
            let label = format!("T{n:02}");
            assert_eq!(Route::parse(&label).unwrap().label(), label);
        }
        for n in 1..=46 {
            let label = format!("T43.{n:02}");
            assert_eq!(Route::parse(&label).unwrap().label(), label);
        }
    }

    #[test]
    fn exact_route_changes_and_unicode_marker_survive_torn_suffix() {
        let (mut encoder, mut bytes) = Encoder::begin(&header()).unwrap();
        let events = [
            record(1, 0, Kind::Start, &["T24", "T43.01"], ""),
            record(2, 100, Kind::Routes, &["T43.30"], ""),
            record(3, 200, Kind::Marker, &["T43.30"], "Нота застряла после паузы"),
            record(4, 300, Kind::Stop, &["T43.30"], ""),
        ];
        for r in &events {
            bytes.extend(encoder.append(r).unwrap());
        }
        assert_eq!(decode(&bytes).unwrap(), Decoded {
            header: header(), records: events.to_vec(), incomplete: false, partial_tail: false,
        });
        let mut torn = bytes.clone();
        torn.pop();
        let recovered = decode(&torn).unwrap();
        assert_eq!(recovered.records, events[..3]);
        assert!(recovered.incomplete && recovered.partial_tail);
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        assert!(decode(&bytes).is_err());
        assert!(encoder.append(&record(5, 400, Kind::Marker, &["T43.30"], "")).is_err());
    }

    #[test]
    fn refuses_mixed_route_context_unbounded_notes_and_bad_order_without_mutation() {
        let (mut e, mut bytes) = Encoder::begin(&header()).unwrap();
        assert!(e.append(&record(1, 0, Kind::Start, &["T24", "T24"], "")).is_err());
        assert!(e.append(&record(1, 0, Kind::Start, &["T24"], "not a marker")).is_err());
        bytes.extend(e.append(&record(1, 0, Kind::Start, &["T24"], "")).unwrap());
        for bad in [
            record(2, 10, Kind::Marker, &["T01"], ""),
            record(3, 10, Kind::Marker, &["T24"], ""),
            record(2, 10, Kind::Marker, &["T24"], "newline\n"),
            record(2, 10, Kind::Marker, &["T24"], &"x".repeat(MAX_COMMENT + 1)),
        ] {
            assert!(e.append(&bad).is_err());
        }
        bytes.extend(e.append(&record(2, 10, Kind::Marker, &["T24"], "ok")).unwrap());
        assert!(e.append(&record(3, 9, Kind::Stop, &["T24"], "")).is_err());
        let recovered = decode(&bytes).unwrap();
        assert_eq!(recovered.records.len(), 2);
        assert!(recovered.incomplete && !recovered.partial_tail);
    }
}
