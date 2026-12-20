//! A document remains editable when its selected audio bank is unavailable.
//! This metadata path never constructs substitute voices or changes the source.
use crate::{Bank, BankIssue, Preview, RATE, SONG_LIMIT, Song, Tone, bank_issue};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DocumentTiming {
    /// Exact prepared duration when available. For an unavailable bank or an
    /// empty keyboard projection, only the validated source timeline is known;
    /// this value makes no claim about an unheard release tail.
    pub frames: u64,
    pub unavailable: Option<BankIssue>,
}

pub fn document_timing(
    song: &Song,
    bank: &Bank,
    tone: Tone,
) -> Result<DocumentTiming, &'static str> {
    let unavailable = bank_issue(song);
    if unavailable.is_none() && !song.notes.is_empty() {
        return Ok(DocumentTiming {
            frames: Preview::prepare_tone(song, bank, 100, None, None, tone)?
                .status()
                .duration,
            unavailable,
        });
    }
    let frame = |tick| {
        song.tempo_map
            .tick_to_frame(tick, RATE)
            .filter(|&v| v <= SONG_LIMIT)
            .ok_or("preview exceeds four hours")
    };
    let frames = frame(song.duration_ticks)?;
    if song.notes.len() > pianino_midi::MAX_NOTES {
        return Err("invalid note count");
    }
    let mut previous = 0;
    for note in &song.notes {
        if note.pitch > 127
            || !(1..=127).contains(&note.velocity)
            || note.channel > 15
            || note.port > 127
        {
            return Err("invalid MIDI voice");
        }
        let start = frame(note.start_tick)?;
        let end = frame(note.end_tick)?;
        if note.end_tick < note.start_tick
            || note.end_tick > song.duration_ticks
            || start < previous
            || end < start
        {
            return Err("invalid source timeline");
        }
        previous = start;
    }
    Ok(DocumentTiming {
        frames,
        unavailable,
    })
}
