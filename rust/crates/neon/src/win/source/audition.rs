//! Source audition is a full musical arrangement. Only an explicit keyboard
//! training context projects out percussion; neither path edits archived data.
use pianino_midi::{NoteId, Project, Song};
use pianino_preview::{Preview, RATE, Tone, bank::Bank};
use std::{borrow::Cow, ops::Range};

#[path = "audition/owner.rs"]
pub(crate) mod owner;

pub(crate) struct Prepared {
    pub song: Song,
    pub duration: u64,
    pub range: Option<Range<u64>>,
}

impl Prepared {
    pub(crate) fn project(
        project: &Project,
        original: bool,
        bank: &Bank,
        tone: Tone,
        keyboard_only: bool,
        passage: impl FnOnce(u64) -> Result<Option<Range<u64>>, String>,
    ) -> Result<Self, String> {
        let source = if original {
            project.original()
        } else {
            project.song()
        };
        let (song, duration) = prepare(source, bank, tone, keyboard_only)?;
        Ok(Self {
            song: song.into_owned(),
            duration,
            range: passage(duration)?,
        })
    }
}

pub(super) fn prepare<'a>(
    song: &'a Song,
    bank: &Bank,
    tone: Tone,
    keyboard_only: bool,
) -> Result<(Cow<'a, Song>, u64), String> {
    let song = if keyboard_only && song.notes.iter().any(|n| n.channel == 9) {
        let mut projection = song.clone();
        projection.notes.retain(|n| n.channel != 9);
        Cow::Owned(projection)
    } else {
        Cow::Borrowed(song)
    };
    if song.notes.is_empty() {
        return Err(if keyboard_only {
            "В этой версии нет мелодических нот для тренировки"
        } else {
            "В этой версии нет звучащих нот"
        }
        .into());
    }
    if let Some(issue) = pianino_preview::bank_issue(&song) {
        return Err(issue.to_string());
    }
    let duration = Preview::prepare_tone(&song, bank, 100, None, None, tone)
        .map_err(|_| "Эту версию нельзя воспроизвести. Проверьте число голосов и длительность")?
        .status()
        .duration;
    Ok((song, duration))
}

// Stable source IDs span exclusions/reordering. Include both sides so a
// note muted on one side still locates the passage. Percussion is a one-shot:
// its upper release bound starts at the attack, independent of MIDI key-up.
pub(super) fn range(
    before: &Project,
    after: &Project,
    ids: &[NoteId],
    duration: u64,
    keyboard_only: bool,
) -> Result<Range<u64>, &'static str> {
    let frame = |tick| {
        before
            .song()
            .tempo_map
            .tick_to_frame(tick, RATE)
            .ok_or("Слишком длинный фрагмент")
    };
    let (mut first, mut last) = (u64::MAX, 0);
    for project in [before, after] {
        for &id in ids {
            let info = project.info(id).ok_or("Выбранная нота не найдена")?;
            let note = &info.edited;
            if info.index.is_none()
                || keyboard_only && note.channel == 9
                || note.channel != 9 && note.start_tick == note.end_tick
            {
                continue;
            }
            let start = frame(note.start_tick)?;
            first = first.min(start);
            let end = if note.channel == 9 {
                start.saturating_add(pianino_preview::MAX_TAIL)
            } else {
                frame(note.end_tick)?.saturating_add(pianino_preview::RELEASE)
            };
            last = last.max(end);
        }
    }
    if first == u64::MAX {
        return Err("В выделении нет звучащих нот");
    }
    let start = first.saturating_sub(u64::from(RATE) / 3);
    let end = last.min(duration);
    if start >= end {
        return Err("Фрагмент выходит за границы звучания этой версии");
    }
    Ok(start..end)
}

#[cfg(test)]
#[path = "audition/tests.rs"]
mod tests;
