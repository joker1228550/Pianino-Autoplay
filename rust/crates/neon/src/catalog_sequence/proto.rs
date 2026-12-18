use super::{Error, MAX_MARKERS, MAX_NOTES, ProtoFailure, check};
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

pub(super) struct Parsed {
    pub bpm: i32,
    pub master_volume: f64,
    pub instruments: HashMap<i32, Instrument>,
    pub notes: Vec<SourceNote>,
    pub markers: Vec<Marker>,
}

#[derive(Clone, Copy)]
pub(super) struct Instrument {
    pub volume: f64,
    pub detune: f64,
    pub stack: bool,
}
impl Default for Instrument {
    fn default() -> Self {
        Self {
            volume: 1.,
            detune: 0.,
            stack: false,
        }
    }
}

#[derive(Default)]
pub(super) struct SourceNote {
    pub pitch: i32,
    pub time: f64,
    pub length: f64,
    pub instrument: i32,
    pub volume: f64,
    pub annotation: bool,
    pub index: u32,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Marker {
    pub time: f64,
    pub setting: i32,
    pub instrument: i32,
    pub value: f64,
    pub blend: bool,
    pub index: u32,
}

pub(super) fn parse(data: &[u8], cancel: &AtomicBool) -> Result<Parsed, Error> {
    let mut out = Parsed {
        bpm: 110,
        master_volume: 1.,
        instruments: HashMap::new(),
        notes: Vec::new(),
        markers: Vec::new(),
    };
    let mut root = Reader::new(data, cancel);
    while let Some(field) = root.next()? {
        check(cancel)?;
        match field {
            1 => {
                let mut settings = root.message()?;
                while let Some(field) = settings.next()? {
                    match field {
                        1 => out.bpm = settings.integer()?,
                        3 => {
                            let mut entry = settings.message()?;
                            let mut key = 0;
                            // A present protobuf map entry defaults volume to
                            // zero. A completely absent instrument uses one.
                            let mut instrument = Instrument {
                                volume: 0.,
                                ..Instrument::default()
                            };
                            while let Some(field) = entry.next()? {
                                match field {
                                    1 => key = entry.integer()?,
                                    2 => {
                                        let mut values = entry.message()?;
                                        while let Some(field) = values.next()? {
                                            match field {
                                                1 => instrument.volume = values.float()?,
                                                9 => instrument.detune = values.float()?,
                                                21 => {
                                                    instrument.stack = true;
                                                    values.skip()?;
                                                }
                                                _ => values.skip()?,
                                            }
                                        }
                                    }
                                    _ => entry.skip()?,
                                }
                            }
                            out.instruments.insert(key, instrument);
                        }
                        4 => out.master_volume = 1. - settings.float()?,
                        _ => settings.skip()?,
                    }
                }
            }
            2 => {
                if out.notes.len() >= MAX_NOTES {
                    return Err(Error::TooManyNotes);
                }
                let mut item = root.message()?;
                let mut note = SourceNote {
                    index: out.notes.len() as u32,
                    ..SourceNote::default()
                };
                while let Some(field) = item.next()? {
                    match field {
                        1 => note.pitch = item.integer()?,
                        2 => note.time = item.float()?,
                        3 => note.length = item.float()?,
                        4 => note.instrument = item.integer()?,
                        5 => note.volume = item.float()?,
                        7 => {
                            note.annotation = true;
                            item.skip()?;
                        }
                        _ => item.skip()?,
                    }
                }
                if !note.time.is_finite()
                    || !note.length.is_finite()
                    || !note.volume.is_finite()
                    || !(0. ..=2_000_000.).contains(&note.time)
                    || !(0. ..=2_000_000.).contains(&note.length)
                    || !(0..=107).contains(&note.pitch)
                {
                    return Err(Error::InvalidNote);
                }
                out.notes.push(note);
            }
            3 => {
                if out.markers.len() >= MAX_MARKERS {
                    return Err(Error::TooManyMarkers);
                }
                let mut item = root.message()?;
                let mut marker = Marker {
                    index: out.markers.len() as u32,
                    ..Marker::default()
                };
                while let Some(field) = item.next()? {
                    match field {
                        1 => marker.time = item.float()?,
                        2 => marker.setting = item.integer()?,
                        3 => marker.instrument = item.integer()?,
                        4 => marker.value = item.float()?,
                        5 => marker.blend = item.integer()? != 0,
                        _ => item.skip()?,
                    }
                }
                if !marker.time.is_finite()
                    || !marker.value.is_finite()
                    || !(0. ..=2_000_000.).contains(&marker.time)
                {
                    return Err(Error::InvalidMarker);
                }
                out.markers.push(marker);
            }
            _ => root.skip()?,
        }
    }
    if !(10..=999).contains(&out.bpm)
        || !out.master_volume.is_finite()
        || out
            .instruments
            .values()
            .any(|v| !v.volume.is_finite() || !v.detune.is_finite() || v.detune.abs() > 120_000.)
    {
        return Err(Error::InvalidSettings);
    }
    if out
        .markers
        .iter()
        .any(|m| m.setting == 0 && !(10. ..=999.).contains(&m.value))
    {
        return Err(Error::InvalidTempoMarker);
    }
    check(cancel)?;
    Ok(out)
}

/// Fixed-schema, bounded protobuf reader. Unknown length-delimited fields are
/// skipped, never recursively expanded; each actual message has its own cap.
struct Reader<'a> {
    data: &'a [u8],
    position: usize,
    end: usize,
    wire: u8,
    fields: u32,
    cancel: &'a AtomicBool,
}
impl<'a> Reader<'a> {
    fn new(data: &'a [u8], cancel: &'a AtomicBool) -> Self {
        Self {
            data,
            position: 0,
            end: data.len(),
            wire: 0,
            fields: 0,
            cancel,
        }
    }
    fn failure(&self, kind: ProtoFailure) -> Error {
        Error::Protobuf {
            offset: self.position,
            kind,
        }
    }
    fn next(&mut self) -> Result<Option<u32>, Error> {
        if self.position == self.end {
            return Ok(None);
        }
        if self.fields & 1023 == 0 {
            check(self.cancel)?;
        }
        self.fields += 1;
        if self.fields > 2_000_000 {
            return Err(self.failure(ProtoFailure::FieldCount));
        }
        let tag = self.varint()?;
        let field = tag >> 3;
        if field == 0 || field > 0x1fff_ffff {
            return Err(self.failure(ProtoFailure::Tag));
        }
        self.wire = (tag & 7) as u8;
        Ok(Some(field as u32))
    }
    fn integer(&mut self) -> Result<i32, Error> {
        self.require(0)?;
        Ok(self.varint()? as i32)
    }
    fn float(&mut self) -> Result<f64, Error> {
        self.require(5)?;
        self.need(4)?;
        let bytes = self.data[self.position..self.position + 4]
            .try_into()
            .unwrap();
        self.position += 4;
        Ok(f64::from(f32::from_le_bytes(bytes)))
    }
    fn message(&mut self) -> Result<Self, Error> {
        self.require(2)?;
        let length = self.length()?;
        let out = Self {
            data: self.data,
            position: self.position,
            end: self.position + length,
            wire: 0,
            fields: 0,
            cancel: self.cancel,
        };
        self.position += length;
        Ok(out)
    }
    fn skip(&mut self) -> Result<(), Error> {
        let length = match self.wire {
            0 => {
                self.varint()?;
                return Ok(());
            }
            1 => 8,
            2 => self.length()?,
            5 => 4,
            _ => return Err(self.failure(ProtoFailure::UnsupportedWire)),
        };
        self.need(length)?;
        self.position += length;
        Ok(())
    }
    fn length(&mut self) -> Result<usize, Error> {
        let n = self.varint()?;
        if n > i32::MAX as u64 {
            return Err(self.failure(ProtoFailure::Length));
        }
        self.need(n as usize)?;
        Ok(n as usize)
    }
    fn require(&self, expected: u8) -> Result<(), Error> {
        if self.wire == expected {
            Ok(())
        } else {
            Err(self.failure(ProtoFailure::WrongWire))
        }
    }
    fn need(&self, length: usize) -> Result<(), Error> {
        if length <= self.end - self.position {
            Ok(())
        } else {
            Err(self.failure(ProtoFailure::Truncated))
        }
    }
    fn varint(&mut self) -> Result<u64, Error> {
        let mut value = 0u64;
        for i in 0..10 {
            self.need(1)?;
            let b = self.data[self.position];
            self.position += 1;
            if i == 9 && b > 1 {
                return Err(self.failure(ProtoFailure::VarintOverflow));
            }
            value |= u64::from(b & 127) << (i * 7);
            if b & 128 == 0 {
                return Ok(value);
            }
        }
        Err(self.failure(ProtoFailure::VarintOverflow))
    }
}
