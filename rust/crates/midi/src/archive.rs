//! Compact, immutable inspection of the complete validated SMF stream.
//! This is not the editable piano projection and never supplies export bytes.
use crate::{Error, NoteId, reader};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Channel([u8; 3]),
    Meta(u8),
    SysEx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub tick: u64,
    pub id: NoteId,
    pub port: u8,
    pub message: Message,
}

/// One bounded record per source event, including metadata and track endings.
/// The shared reader enforces the file/track/event limits and resolves running
/// status. Sorting preserves the source track and ordinal at simultaneous ticks.
pub struct Index {
    events: Vec<Event>,
}
impl Index {
    pub fn read(bytes: &[u8]) -> Result<Self, Error> {
        let mut events = Vec::new();
        reader::inspect_raw(bytes, |event| {
            events.push(Event {
                tick: event.tick,
                id: event.id,
                port: event.port,
                message: match event.message {
                    reader::RawMessage::Channel(data) => Message::Channel(data),
                    reader::RawMessage::Meta(kind, _) => Message::Meta(kind),
                    reader::RawMessage::SysEx => Message::SysEx,
                },
            });
            Ok(())
        })?;
        events.sort_unstable_by_key(|event| (event.tick, event.id));
        Ok(Self { events })
    }
    pub fn events(&self) -> &[Event] {
        &self.events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        let track = [
            0, 0xff, 0x21, 1, 7, // port selection is itself retained
            0, 0xff, 0x51, 3, 7, 0xa1, 0x20, 0, 0xc2,
            9, // program, followed by running status
            0, 10, 0, 0xf0, 2, 1, 0xf7, 0, 0x92, 60, 80, 96, 0x82, 60, 0, 0, 0xff, 0x2f, 0,
        ];
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk".to_vec();
        bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&track);
        bytes
    }

    #[test]
    fn inspection_keeps_metadata_sysex_ports_and_resolved_running_status() {
        let bytes = fixture();
        let before = bytes.clone();
        let index = Index::read(&bytes).unwrap();
        let events = index.events();
        assert_eq!(events.len(), 8);
        assert_eq!(events[0].message, Message::Meta(0x21));
        assert_eq!(events[1].message, Message::Meta(0x51));
        assert_eq!(events[3].message, Message::Channel([0xc2, 10, 0]));
        assert_eq!(events[3].port, 7);
        assert_eq!(events[4].message, Message::SysEx);
        assert_eq!(events[6].tick, 96);
        assert_eq!(events[7].message, Message::Meta(0x2f));
        assert_eq!(bytes, before);
    }

    #[test]
    fn inspection_refuses_a_partial_or_over_limit_source_without_partial_index() {
        let mut bytes = fixture();
        bytes.pop();
        assert!(Index::read(&bytes).is_err());
        assert!(Index::read(&vec![0; crate::MAX_FILE_BYTES + 1]).is_err());
    }

    #[test]
    fn merged_order_keeps_track_and_original_ordinal_at_equal_ticks() {
        let a = [0, 0xc0, 1, 96, 0xff, 0x2f, 0];
        let b = [0, 0xc1, 2, 48, 0xc1, 3, 48, 0xff, 0x2f, 0];
        let mut bytes = b"MThd\0\0\0\x06\0\x01\0\x02\0\x60".to_vec();
        for track in [&a[..], &b[..]] {
            bytes.extend_from_slice(b"MTrk");
            bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
            bytes.extend_from_slice(track);
        }
        let index = Index::read(&bytes).unwrap();
        let observed: Vec<_> = index
            .events()
            .iter()
            .map(|e| (e.tick, e.id.track, e.id.ordinal))
            .collect();
        assert_eq!(
            observed,
            [(0, 0, 0), (0, 1, 0), (48, 1, 1), (96, 0, 1), (96, 1, 2)]
        );
    }
}
