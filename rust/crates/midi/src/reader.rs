use super::{
    ControlMessage, Error, Event, Key, MAX_EVENTS, MAX_FILE_BYTES, MAX_METER_EVENTS, MAX_NOTES,
    MAX_TEMPO_EVENTS, MAX_TRACKS, Message, NoteId, meter::Signature,
};

pub(super) struct Input {
    pub format: u16,
    pub track_count: u16,
    pub ppq: u16,
    pub end_tick: u64,
    pub events: Vec<Event>,
    pub attacks: usize,
    pub meters_valid: bool,
    meters: usize,
    tempos: usize,
    total: usize,
}

/// Chunk lengths are validated before making a subreader. A truncated VLQ
/// or payload at a track boundary cannot consume bytes from the next track.
struct Cursor<'a> {
    rest: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        if n > self.rest.len() {
            return Err(Error::at(self.offset, "truncated chunk or event"));
        }
        let (data, remaining) = self.rest.split_at(n);
        self.rest = remaining;
        self.offset += n;
        Ok(data)
    }

    fn byte(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }

    fn data(&mut self) -> Result<u8, Error> {
        let offset = self.offset;
        let b = self.byte()?;
        if b >= 128 {
            return Err(Error::at(offset, "expected 7-bit data"));
        }
        Ok(b)
    }

    fn word(&mut self) -> Result<u16, Error> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    fn chunk(&mut self) -> Result<Cursor<'a>, Error> {
        let b = self.take(4)?;
        let length = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        let offset = self.offset;
        let n = usize::try_from(length).map_err(|_| Error::at(offset, "chunk length overflow"))?;
        Ok(Cursor {
            rest: self.take(n)?,
            offset,
        })
    }

    fn vlq(&mut self) -> Result<u32, Error> {
        let mut value = 0;
        for _ in 0..4 {
            let byte = self.byte()?;
            value = (value << 7) | u32::from(byte & 127);
            if byte < 128 {
                return Ok(value);
            }
        }
        Err(Error::at(self.offset - 4, "VLQ exceeds four bytes"))
    }

    fn payload(&mut self) -> Result<&'a [u8], Error> {
        let n = usize::try_from(self.vlq()?)
            .map_err(|_| Error::at(self.offset, "event length overflow"))?;
        self.take(n)
    }
}

pub(super) fn read(bytes: &[u8]) -> Result<Input, Error> {
    scan::<true>(bytes, |_, _, _| Ok(()), |_| Ok(()))
}

/// Observe the validated channel stream in file order, including messages
/// omitted from the piano view. Never collect a second copy of that view.
pub(super) enum Detail<'a> {
    Sequencer(&'a [u8]),
    Channel {
        port: u8,
        status: u8,
        data1: u8,
        data2: u8,
    },
}

pub(super) fn inspect<'a>(
    bytes: &'a [u8],
    visit: impl FnMut(u64, NoteId, Detail<'a>) -> Result<(), &'static str>,
) -> Result<(), Error> {
    scan::<false>(bytes, visit, |_| Ok(())).map(drop)
}

/// The full validated stream, including metadata, SysEx and track endings.
/// Encoded bytes omit delta time; channel data also supplies resolved running
/// status so an edited ordering never borrows a previous event's status.
pub(super) struct RawEvent<'a> {
    pub tick: u64,
    pub id: NoteId,
    pub port: u8,
    pub bytes: &'a [u8],
    pub message: RawMessage<'a>,
}

pub(super) enum RawMessage<'a> {
    Channel([u8; 3]),
    Meta(u8, &'a [u8]),
    SysEx,
}

pub(super) fn inspect_raw<'a>(
    bytes: &'a [u8],
    visit: impl FnMut(RawEvent<'a>) -> Result<(), &'static str>,
) -> Result<(), Error> {
    scan::<false>(bytes, |_, _, _| Ok(()), visit).map(drop)
}

fn scan<'a, const COLLECT: bool>(
    bytes: &'a [u8],
    mut visit: impl FnMut(u64, NoteId, Detail<'a>) -> Result<(), &'static str>,
    mut raw: impl FnMut(RawEvent<'a>) -> Result<(), &'static str>,
) -> Result<Input, Error> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(Error::at(0, "file size limit"));
    }
    let mut file = Cursor {
        rest: bytes,
        offset: 0,
    };
    if file.take(4)? != b"MThd" {
        return Err(Error::at(0, "missing MThd header"));
    }
    let mut header = file.chunk()?;
    let format = header.word()?;
    let track_count = header.word()?;
    let ppq = header.word()?;
    if format > 1 {
        return Err(Error::at(8, "only SMF 0 and 1 are supported"));
    }
    if track_count == 0 || track_count > MAX_TRACKS || (format == 0 && track_count != 1) {
        return Err(Error::at(10, "invalid track count"));
    }
    if ppq == 0 || ppq & 0x8000 != 0 {
        return Err(Error::at(12, "expected nonzero PPQ (SMPTE unsupported)"));
    }
    let mut input = Input {
        format,
        track_count,
        ppq,
        end_tick: 0,
        events: Vec::new(),
        attacks: 0,
        meters_valid: true,
        meters: 0,
        tempos: 0,
        total: 0,
    };
    let mut track = 0;
    while !file.rest.is_empty() {
        let offset = file.offset;
        let id = file.take(4)?;
        let chunk = file.chunk()?;
        if id == b"MThd" {
            return Err(Error::at(offset, "duplicate header"));
        }
        if id != b"MTrk" {
            continue; // Unknown complete chunks are length-delimited in SMF.
        }
        if track >= track_count {
            return Err(Error::at(offset, "excess MTrk chunk"));
        }
        read_track::<COLLECT>(chunk, track, &mut input, &mut visit, &mut raw)?;
        track += 1;
    }
    if track != track_count {
        return Err(Error::at(file.offset, "missing MTrk chunk"));
    }
    Ok(input)
}

fn read_track<'a, const COLLECT: bool>(
    mut c: Cursor<'a>,
    track: u16,
    input: &mut Input,
    visit: &mut impl FnMut(u64, NoteId, Detail<'a>) -> Result<(), &'static str>,
    raw: &mut impl FnMut(RawEvent<'a>) -> Result<(), &'static str>,
) -> Result<(), Error> {
    let mut tick = 0u64;
    let mut running = None;
    let mut port = 0;
    let track_start = input.total;
    while !c.rest.is_empty() {
        let offset = c.offset;
        // Count every event in the track, including metadata, controllers,
        // running-status events and messages omitted from the piano view.
        let id = NoteId {
            track,
            ordinal: (input.total - track_start) as u32,
        };
        input.total += 1;
        if input.total > MAX_EVENTS {
            return Err(Error::at(offset, "event count limit"));
        }
        tick = tick
            .checked_add(u64::from(c.vlq()?))
            .ok_or_else(|| Error::at(offset, "tick overflow"))?;
        let body = c.rest;
        let event_port = port;
        let first = c.byte()?;
        let (message, representation) = match first {
            0xff => {
                running = None;
                let kind = c.data()?;
                let data = c.payload()?;
                let message = match kind {
                    0x2f => {
                        if !data.is_empty() || !c.rest.is_empty() {
                            return Err(Error::at(offset, "invalid or non-final End of Track"));
                        }
                        input.end_tick = input.end_tick.max(tick);
                        None
                    }
                    0x51 => {
                        if data.len() != 3 {
                            return Err(Error::at(offset, "invalid tempo length"));
                        }
                        let value = u32::from_be_bytes([0, data[0], data[1], data[2]]);
                        if value == 0 {
                            return Err(Error::at(offset, "zero tempo"));
                        }
                        input.tempos += 1;
                        if input.tempos > MAX_TEMPO_EVENTS {
                            return Err(Error::at(offset, "tempo event limit"));
                        }
                        Some(Message::Tempo(value))
                    }
                    0x58 => {
                        // Meter is optional. A broken or excessive map disables
                        // bar labels without preventing playback of valid notes.
                        input.meters += 1;
                        if let Some(signature) =
                            Signature::read(data).filter(|_| input.meters <= MAX_METER_EVENTS)
                        {
                            Some(Message::Meter(signature))
                        } else {
                            input.meters_valid = false;
                            None
                        }
                    }
                    0x21 => {
                        if data.len() != 1 || data[0] >= 128 {
                            return Err(Error::at(offset, "invalid MIDI port"));
                        }
                        port = data[0];
                        None
                    }
                    0x7f => {
                        visit(tick, id, Detail::Sequencer(data))
                            .map_err(|reason| Error::at(offset, reason))?;
                        None
                    }
                    _ => None,
                };
                (message, RawMessage::Meta(kind, data))
            }
            0xf0 | 0xf7 => {
                running = None;
                c.payload()?;
                (None, RawMessage::SysEx)
            }
            0xf1..=0xf6 | 0xf8..=0xfe => {
                return Err(Error::at(offset, "unsupported system status"));
            }
            _ => {
                let (status, data1) = if first < 128 {
                    (
                        running.ok_or_else(|| Error::at(offset, "missing running status"))?,
                        first,
                    )
                } else {
                    running = Some(first);
                    (first, c.data()?)
                };
                let kind = status & 0xf0;
                let data2 = if matches!(kind, 0xc0 | 0xd0) {
                    0
                } else {
                    c.data()?
                };
                visit(
                    tick,
                    id,
                    Detail::Channel {
                        port,
                        status,
                        data1,
                        data2,
                    },
                )
                .map_err(|reason| Error::at(offset, reason))?;
                let key = Key {
                    channel: status & 15,
                    pitch: data1,
                    port,
                };
                let message = match kind {
                    0x90 if data2 != 0 => {
                        input.attacks += 1;
                        if input.attacks > MAX_NOTES {
                            return Err(Error::at(offset, "note count limit"));
                        }
                        Message::Attack(key, data2)
                    }
                    0x80 | 0x90 => Message::Release(key, data2),
                    // Retain all channel controllers for explicit MIDI
                    // output. Each PCM renderer supports its own subset.
                    0xb0 => {
                        Message::Control(port, key.channel, ControlMessage::Change(data1, data2))
                    }
                    0xa0 => Message::Control(
                        port,
                        key.channel,
                        ControlMessage::PolyPressure(data1, data2),
                    ),
                    0xc0 => Message::Control(port, key.channel, ControlMessage::Program(data1)),
                    0xd0 => {
                        Message::Control(port, key.channel, ControlMessage::ChannelPressure(data1))
                    }
                    0xe0 => Message::Control(
                        port,
                        key.channel,
                        ControlMessage::PitchBend(u16::from(data1) | (u16::from(data2) << 7)),
                    ),
                    _ => unreachable!("validated channel status"),
                };
                (Some(message), RawMessage::Channel([status, data1, data2]))
            }
        };
        let end = matches!(representation, RawMessage::Meta(0x2f, _));
        raw(RawEvent {
            tick,
            id,
            port: event_port,
            bytes: &body[..body.len() - c.rest.len()],
            message: representation,
        })
        .map_err(|reason| Error::at(offset, reason))?;
        if end {
            return Ok(());
        }
        if COLLECT && let Some(message) = message {
            input.events.push(Event {
                tick,
                offset: offset as u32,
                end_offset: c.offset as u32,
                id,
                message,
            });
        }
    }
    Err(Error::at(c.offset, "missing End of Track"))
}
