//! Content identity for an in-memory musical version. This is not a file
//! signature or a statement that the user accepted the version. The encoded
//! notes use the existing practice identity, while shared tempo/meter/control
//! maps are compared exactly without keeping a second copy of all notes.
use crate::{MAX_NOTES, Song, TempoMap, project_file::Sha256};

const BAD: &str = "Не удалось сверить музыкальную версию";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongIdentity {
    notes: [u8; 32],
    tempo: TempoMap,
}

impl SongIdentity {
    pub fn new(song: &Song) -> Result<Self, &'static str> {
        Ok(Self {
            notes: note_identity(song)?,
            tempo: song.tempo_map.clone(),
        })
    }

    pub fn matches(&self, song: &Song) -> bool {
        self.tempo == song.tempo_map && note_identity(song).is_ok_and(|digest| digest == self.notes)
    }
}

// Keep this representation identical to the former local practice helper.
// Every original event participates, including events folded for playback.
fn note_identity(song: &Song) -> Result<[u8; 32], &'static str> {
    if song.notes.len() > MAX_NOTES {
        return Err(BAD);
    }
    let mut digest = Sha256::new();
    let mut append = |bytes: &[u8]| digest.update(bytes).map_err(|_| BAD);
    append(b"PN-PRACTICE-SOURCE-1")?;
    for field in [song.format, song.track_count, song.ppq] {
        append(&field.to_le_bytes())?;
    }
    for field in [
        song.duration_ticks,
        song.duration_us,
        song.notes.len() as u64,
    ] {
        append(&field.to_le_bytes())?;
    }
    for n in &song.notes {
        let mut row = [0u8; 55];
        row[..5].copy_from_slice(&[n.pitch, n.velocity, n.release_velocity, n.channel, n.port]);
        row[5..7].copy_from_slice(&n.track.to_le_bytes());
        for (slot, value) in row[7..23].chunks_exact_mut(4).zip([
            n.attack_order,
            n.attack_event_order,
            n.release_order,
            n.release_event_order,
        ]) {
            slot.copy_from_slice(&value.to_le_bytes());
        }
        for (slot, value) in
            row[23..]
                .chunks_exact_mut(8)
                .zip([n.start_tick, n.end_tick, n.start_us, n.end_us])
        {
            slot.copy_from_slice(&value.to_le_bytes());
        }
        append(&row)?;
    }
    Ok(digest.finish())
}
