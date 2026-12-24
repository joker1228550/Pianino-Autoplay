//! P01 / P08. An immutable SMF archive, a sparse edit layer, then a new
//! projection. Neither song indices nor pitches identify historical notes.
use crate::{
    Bookmarks, MAX_NOTES, Note, Song,
    mix::{Mix, Mixer},
    tracks::Catalog,
};
use std::sync::OnceLock;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    ops::Range,
    sync::Arc,
};

/// Scoped to the original archived file. Both fields are zero-based.
/// Ordinal counts *all* events in the track, including non-note messages.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct NoteId {
    pub track: u16,
    pub ordinal: u32,
}

#[derive(Clone, Debug)]
pub(super) struct EventRef {
    pub id: NoteId,
    pub bytes: Range<usize>,
}

#[derive(Debug)]
pub(super) struct Pair {
    pub on: EventRef,
    pub off: EventRef,
}

/// Absolute overrides in ticks and semitones. free preserves a note's
/// microtiming when quantizing a selection. excluded mutes the source.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Edit {
    pub grid: u32,
    pub strength: u8,
    pub velocity: Option<u8>,
    pub length: Option<u64>,
    pub offset: i64,
    pub transpose: i8,
    pub excluded: bool,
    pub free: bool,
}

impl Edit {
    /// Resolve ties to the earlier grid point and fraction-of-tick ties
    /// to the earlier integer tick. Reapply from the untouched source.
    pub fn position(self, original: u64) -> Result<u64, &'static str> {
        if self.strength > 100 || (self.strength != 0 && self.grid == 0) {
            return Err("Укажите шаг сетки и силу от 0 до 100%");
        }
        let mut start = i128::from(original);
        if !self.free && self.strength != 0 {
            let step = i128::from(self.grid);
            let left = start / step * step;
            let target = if (start - left) * 2 <= step {
                left
            } else {
                left + step
            };
            start = (start * 100 + (target - start) * i128::from(self.strength) + 49) / 100;
        }
        u64::try_from(start + i128::from(self.offset))
            .map_err(|_| "Начало ноты выходит за границы шкалы")
    }

    fn apply(self, original: &Note, song: &Song) -> Result<Note, &'static str> {
        if self.velocity.is_some_and(|v| !(1..=127).contains(&v)) {
            return Err("Сила нажатия должна быть от 1 до 127");
        }
        let pitch = i16::from(original.pitch) + i16::from(self.transpose);
        if !(-36..=36).contains(&self.transpose) || !(0..=127).contains(&pitch) {
            return Err("Проверьте перенос. Допустимы три октавы и высоты MIDI 0–127");
        }
        let mut note = original.clone();
        note.pitch = pitch as u8;
        note.velocity = self.velocity.unwrap_or(original.velocity);
        note.start_tick = self.position(original.start_tick)?;
        let length = self
            .length
            .unwrap_or(original.end_tick - original.start_tick);
        if length == 0 && (!self.excluded || self.length.is_some()) {
            return Err("Длительность ноты должна быть больше нуля");
        }
        note.end_tick = note.start_tick.checked_add(length).ok_or(OVERFLOW)?;
        let clock = &song.tempo_map;
        note.start_us = clock.tick_to_us(note.start_tick).ok_or(OVERFLOW)?;
        note.end_us = clock.tick_to_us(note.end_tick).ok_or(OVERFLOW)?;
        if length > 0 && note.end_us <= note.start_us {
            return Err("Нулевая длительность после пересчёта");
        }
        Ok(note)
    }
}

const OVERFLOW: &str = "Превышена допустимая длина композиции";
const UNKNOWN: &str = "Нота не найдена в исходном MIDI";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceInfo {
    /// Index into Project::original().notes. release can belong to another track.
    pub original: usize,
    pub release: NoteId,
    /// One-based original metric coordinates, absent without a reliable meter.
    pub bar: Option<u64>,
    pub beat: Option<u64>,
    /// Index into the current edited MIDI. Percussion stays in this view but
    /// does not contribute to the piano projection.
    pub index: Option<usize>,
    pub reason: Option<&'static str>,
    pub edited: Note,
    pub overlap: bool,
}

#[derive(Debug)]
struct Archive {
    catalog: OnceLock<Result<Catalog, &'static str>>,
    bytes: Vec<u8>,
    song: Song,
    ids: Vec<NoteId>,
    index: BTreeMap<NoteId, usize>,
    pairs: Vec<Pair>,
    sheet: Option<crate::legacy::Parsed>,
}

type Edits = BTreeMap<NoteId, Edit>;
#[derive(Debug)]
enum Delta {
    Music {
        notes: Vec<(NoteId, Edit, Edit)>,
        mix: Option<(Arc<Mixer>, Arc<Mixer>)>,
    },
    Bookmarks(Arc<Bookmarks>, Arc<Bookmarks>),
}
impl Delta {
    fn len(&self) -> usize {
        match self {
            Self::Music { notes, mix } => {
                notes.len() + mix.as_ref().map_or(0, |(a, b)| a.weight() + b.weight())
            }
            // Only one new mask per step, at most 31,250 bytes. The
            // existing 256-step limit also bounds this part of history.
            Self::Bookmarks(..) => 1,
        }
    }
}
type Step = Arc<Delta>;

#[derive(Debug)]
struct Projection {
    song: Song,
    track_octaves: Option<(i8, i8)>,
    order: Vec<usize>,
    info: Vec<SourceInfo>,
    groups: Vec<Range<usize>>,
    members: Vec<NoteId>,
}

impl Projection {
    fn build(
        a: &Archive,
        edits: &Edits,
        layer: Option<(&Catalog, &Mix)>,
    ) -> Result<Self, &'static str> {
        let mut info = Vec::with_capacity(a.ids.len());
        let mut order = Vec::with_capacity(a.ids.len());
        for (i, note) in a.song.notes.iter().enumerate() {
            let edit = edits.get(&a.ids[i]).copied().unwrap_or_default();
            let mut edited = if edit == Edit::default() {
                note.clone()
            } else {
                edit.apply(note, &a.song)?
            };
            let mut muted = false;
            if let Some((c, m)) = layer
                && edited.channel != 9
            {
                let id = c.ids[i];
                muted = !m.enabled(id);
                if !muted && !edit.excluded {
                    edited.pitch = edited
                        .pitch
                        .checked_add_signed(m.octave(id) * 12)
                        .filter(|&p| p < 128)
                        .ok_or("Перенос выводит ноту за диапазон MIDI. Уменьшите сдвиг октавы")?;
                }
            }
            let reason = if edit.excluded {
                Some("Исключено вручную")
            } else if muted {
                Some("Дорожка выключена в варианте")
            } else if edited.start_us == edited.end_us {
                Some("Нулевая длительность")
            } else {
                order.push(i);
                (edited.channel == 9)
                    .then_some("Ударные остаются в MIDI. В фортепианную партию не входят")
            };
            let metric = a.song.tempo_map.bar_beat(note.start_tick);
            info.push(SourceInfo {
                original: i,
                release: a.pairs.get(i).map_or(a.ids[i], |pair| pair.off.id),
                bar: metric.map(|x| x.0),
                beat: metric.map(|x| x.1),
                edited,
                index: None,
                reason,
                overlap: false,
            });
        }
        // Stable file order for simultaneous notes, even after dragging
        // notes that originally began at different times to the same tick.
        order.sort_unstable_by_key(|&i| (info[i].edited.start_tick, a.ids[i]));
        // Keep the highest melodic attack per exact tick, retaining the
        // strongest velocity on ties. Already held voices keep their releases.
        if layer.is_some_and(|(_, m)| m.light) {
            let mut start = 0;
            while start < order.len() {
                let mut end = start + 1;
                while end < order.len()
                    && info[order[start]].edited.start_tick == info[order[end]].edited.start_tick
                {
                    end += 1;
                }
                let chord = &order[start..end];
                start = end;
                let lead = chord
                    .iter()
                    .copied()
                    .filter(|&i| info[i].edited.channel != 9)
                    .max_by_key(|&i| {
                        let n = &info[i].edited;
                        (n.pitch, n.velocity, std::cmp::Reverse(i))
                    });
                for &i in chord {
                    if info[i].edited.channel != 9 && Some(i) != lead {
                        info[i].reason = Some("Пропущено в облегчённом аккорде")
                    }
                }
            }
            order.retain(|&i| info[i].edited.channel == 9 || info[i].reason.is_none());
        }
        let duration = order.iter().fold(a.song.duration_ticks, |end, &i| {
            end.max(info[i].edited.end_tick)
        });
        let mut song = Song {
            format: a.song.format,
            track_count: a.song.track_count,
            ppq: a.song.ppq,
            duration_ticks: duration,
            duration_us: a.song.tempo_map.tick_to_us(duration).ok_or(OVERFLOW)?,
            tempo_map: a.song.tempo_map.clone(),
            notes: Vec::with_capacity(order.len()),
        };
        for (index, &i) in order.iter().enumerate() {
            info[i].index = Some(index);
            song.notes.push(info[i].edited.clone());
        }
        // Compute this metadata once per successfully published musical
        // projection, never in paint/UIA. It describes configured melodic
        // tracks including muted ones, not per-note transposition.
        let track_octaves = if a.sheet.is_some() {
            None
        } else if let Some((catalog, mix)) = layer
            && !mix.octaves.is_empty()
        {
            let mut offsets = catalog
                .voices
                .iter()
                .filter(|voice| !voice.drums)
                .map(|voice| mix.octave(voice.id));
            offsets.next().map(|first| {
                offsets.fold((first, first), |(lo, hi), octave| {
                    (lo.min(octave), hi.max(octave))
                })
            })
        } else {
            a.song
                .notes
                .iter()
                .any(|note| note.channel != 9)
                .then_some((0, 0))
        };
        let mut result = Self {
            song,
            track_octaves,
            order,
            info,
            groups: Vec::new(),
            members: Vec::new(),
        };
        result.link(&a.ids);
        Ok(result)
    }

    // A compact reverse index. Exact unisons use one physical attack, but
    // MIDI voices remain separate so that source audio stays reproducible.
    // Only distinct onsets can conflict. Preserve intentional repeated notes.
    fn link(&mut self, ids: &[NoteId]) {
        let mut longest = [None::<usize>; 128];
        let mut overlaps = vec![false; self.order.len()];
        let mut i = 0;
        let mut sorted = Vec::new();
        self.groups = vec![0..0; self.order.len()];
        self.members.reserve(self.order.len());
        while i < self.order.len() {
            let at = self.song.notes[i].start_us;
            sorted.clear();
            while i < self.order.len() && self.song.notes[i].start_us == at {
                if self.song.notes[i].channel != 9 {
                    sorted.push(i);
                }
                i += 1;
            }
            sorted.sort_unstable_by_key(|&index| (self.song.notes[index].pitch, index));
            for indices in
                sorted.chunk_by(|&l, &r| self.song.notes[l].pitch == self.song.notes[r].pitch)
            {
                let start = self.members.len();
                let mut held = indices[0];
                for &j in indices {
                    self.groups[j] = start..start + indices.len();
                    self.members.push(ids[self.order[j]]);
                    if self.song.notes[j].end_us > self.song.notes[held].end_us {
                        held = j;
                    }
                }
                let slot = &mut longest[usize::from(self.song.notes[held].pitch)];
                if let Some(old) = *slot {
                    if self.song.notes[old].end_us > at {
                        overlaps[start] = true;
                        overlaps[self.groups[old].start] = true;
                    }
                    if self.song.notes[old].end_us >= self.song.notes[held].end_us {
                        continue;
                    }
                }
                *slot = Some(held);
            }
        }
        // Propagate conflict markers to every member of a merged attack.
        for (i, g) in self.groups.iter().enumerate() {
            if !g.is_empty() {
                self.info[self.order[i]].overlap = overlaps[g.start];
            }
        }
    }
}

/// Cloning a project for a draft shares the immutable archive, projection
/// and edit data. A new projection becomes visible only on a successful edit.
#[derive(Debug, Clone)]
pub struct Project {
    archive: Arc<Archive>,
    view: Arc<Projection>,
    edits: Arc<Edits>,
    mixer: Arc<Mixer>,
    bookmarks: Arc<Bookmarks>,
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    stored: usize,
    revision: u64,
}

impl Project {
    pub fn new(bytes: &[u8]) -> Result<Self, &'static str> {
        Self::restore(bytes, Edits::new())
    }

    pub fn restore(bytes: &[u8], edits: Edits) -> Result<Self, &'static str> {
        let mut pairs = Vec::new();
        let song = crate::decode(bytes, Some(&mut pairs)).map_err(|e| e.reason)?;
        let ids = pairs.iter().map(|p| p.on.id).collect();
        Self::assemble(bytes, edits, song, ids, pairs, None)
    }

    /// Content-based opening. The existing SMF-only constructor stays strict.
    pub fn open(bytes: &[u8]) -> Result<Self, String> {
        if bytes.starts_with(b"MThd") {
            return Self::new(bytes).map_err(Into::into);
        }
        Self::restore_sheet(bytes, Edits::new())
    }

    pub(super) fn restore_sheet(bytes: &[u8], edits: Edits) -> Result<Self, String> {
        let parsed = crate::legacy::parse(bytes)?;
        let song = parsed.score()?;
        // There are no SMF offsets for old documents. Identify the keyboard
        // voice by its position after stable import, even for identical keys.
        let ids = (0..song.notes.len())
            .map(|i| NoteId {
                track: 0,
                ordinal: i as u32,
            })
            .collect();
        Self::assemble(bytes, edits, song, ids, Vec::new(), Some(parsed)).map_err(Into::into)
    }

    pub fn sheet(&self) -> Option<&crate::legacy::Parsed> {
        self.archive.sheet.as_ref()
    }

    fn assemble(
        bytes: &[u8],
        edits: Edits,
        song: Song,
        ids: Vec<NoteId>,
        pairs: Vec<Pair>,
        sheet: Option<crate::legacy::Parsed>,
    ) -> Result<Self, &'static str> {
        let index: BTreeMap<_, _> = ids.iter().enumerate().map(|(i, &id)| (id, i)).collect();
        for (id, e) in &edits {
            if !index.contains_key(id) {
                return Err(UNKNOWN);
            }
            if *e == Edit::default() {
                return Err("Пустая запись в сохранённых правках");
            }
        }
        let archive = Arc::new(Archive {
            catalog: OnceLock::new(),
            bytes: bytes.to_vec(),
            song,
            ids,
            index,
            pairs,
            sheet,
        });
        let view = Arc::new(Projection::build(&archive, &edits, None)?);
        Ok(Self {
            archive,
            view,
            edits: Arc::new(edits),
            mixer: Arc::default(),
            bookmarks: Arc::default(),
            undo: VecDeque::new(),
            redo: Vec::new(),
            stored: 0,
            revision: 0,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.archive.bytes
    }
    pub fn original(&self) -> &Song {
        &self.archive.song
    }
    pub fn song(&self) -> &Song {
        &self.view.song
    }
    pub fn ids(&self) -> &[NoteId] {
        &self.archive.ids
    }
    pub fn id_at(&self, index: usize) -> Option<NoteId> {
        self.view.order.get(index).map(|&i| self.archive.ids[i])
    }
    pub fn info(&self, id: NoteId) -> Option<&SourceInfo> {
        self.archive.index.get(&id).map(|&i| &self.view.info[i])
    }
    /// Original status/data and delta bytes, including running status as
    /// actually stored. An event encoded without a status stays that way.
    pub fn event_bytes(&self, id: NoteId) -> Option<(&[u8], &[u8])> {
        let pair = self.archive.pairs.get(*self.archive.index.get(&id)?)?;
        Some((
            &self.bytes()[pair.on.bytes.clone()],
            &self.bytes()[pair.off.bytes.clone()],
        ))
    }
    /// All sources of one piano attack, from any participating voice's
    /// index in song(). Empty for percussion or a missing index.
    pub fn sources(&self, index: usize) -> &[NoteId] {
        self.view
            .groups
            .get(index)
            .map_or(&[], |g| &self.view.members[g.clone()])
    }
    pub fn edit(&self, id: NoteId) -> Edit {
        self.edits.get(&id).copied().unwrap_or_default()
    }
    pub fn edits(&self) -> &BTreeMap<NoteId, Edit> {
        &self.edits
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Cloned readers can prove that both the archive and current musical
    /// state still belong to their captured snapshot. A revision number
    /// alone cannot distinguish two differently edited sibling clones.
    /// History is deliberately not part of this view identity: consumers
    /// must apply a new operation to the current owner to preserve its stack.
    pub fn shares_snapshot(&self, other: &Self) -> bool {
        self.revision == other.revision
            && Arc::ptr_eq(&self.archive, &other.archive)
            && Arc::ptr_eq(&self.view, &other.view)
            && Arc::ptr_eq(&self.edits, &other.edits)
            && Arc::ptr_eq(&self.mixer, &other.mixer)
            && Arc::ptr_eq(&self.bookmarks, &other.bookmarks)
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn export_warning(&self) -> Option<&'static str> {
        (!self.edits.is_empty() || !self.mixer.is_empty() || !self.bookmarks.is_empty())
            .then_some("Сохраняйте проект .pianino, чтобы сохранить исходник и правки")
    }

    pub fn catalog(&self) -> Result<&Catalog, &'static str> {
        self.archive
            .catalog
            .get_or_init(|| crate::tracks::catalog(self))
            .as_ref()
            .map_err(|s| *s)
    }
    pub fn mix(&self) -> &Mixer {
        &self.mixer
    }

    /// Minimum/maximum configured octave among original melodic voices.
    /// None means no melodic voice (or a non-MIDI sheet). The projection
    /// keeps this value in step with undo, redo, mix and saved restoration.
    /// Constant-time read, independent of source size and note count.
    pub fn track_octave_range(&self) -> Option<(i8, i8)> {
        self.view.track_octaves
    }
    pub fn bookmarks(&self) -> &Bookmarks {
        &self.bookmarks
    }
    pub(crate) fn restore_bookmarks(&mut self, bookmarks: Bookmarks) {
        self.bookmarks = Arc::new(bookmarks);
    }
    /// Store original row indices in a zero-based slot. None clears it.
    /// This affects project history, never the current playback projection.
    pub fn set_bookmark(
        &mut self,
        slot: usize,
        rows: Option<&BTreeSet<usize>>,
    ) -> Result<bool, &'static str> {
        let Some(next) = self.bookmarks.changed(slot, rows, self.ids().len())? else {
            return Ok(false);
        };
        self.record(Delta::Bookmarks(self.bookmarks.clone(), Arc::new(next)))
    }
    fn project_view(&self, edits: &Edits, mixer: &Mixer) -> Result<Arc<Projection>, &'static str> {
        let layer = if mixer.current.active() {
            Some((self.catalog()?, &mixer.current))
        } else {
            None
        };
        let view = Projection::build(&self.archive, edits, layer)?;
        if layer.is_some() && view.song.notes.iter().all(|n| n.channel == 9) {
            return Err("В выбранных дорожках нет звучащих нот");
        }
        Ok(Arc::new(view))
    }
    pub(crate) fn restore_mix(&mut self, mixer: Mixer) -> Result<(), &'static str> {
        if !mixer.is_empty() {
            mixer.check(self.catalog()?)?;
        }
        let view = self.project_view(&self.edits, &mixer)?;
        self.mixer = Arc::new(mixer);
        self.view = view;
        Ok(())
    }
    pub fn set_mix(&mut self, mixer: Mixer) -> Result<bool, &'static str> {
        if &mixer == self.mix() {
            return Ok(false);
        }
        if !mixer.is_empty() {
            mixer.check(self.catalog()?)?;
        }
        self.commit(Vec::new(), Some(mixer))
    }

    /// Each selection is one atomic undo step. A default override removes
    /// the sparse record. Reject duplicate selectors even for a no-op.
    pub fn set(&mut self, updates: &[(NoteId, Edit)]) -> Result<bool, &'static str> {
        if updates.len() > MAX_NOTES {
            return Err("Слишком много правок");
        }
        let mut seen = vec![false; self.ids().len()];
        let mut step = Vec::with_capacity(updates.len());
        for &(id, new) in updates {
            let &index = self.archive.index.get(&id).ok_or(UNKNOWN)?;
            if seen[index] {
                return Err("Одна нота выбрана дважды");
            }
            seen[index] = true;
            let old = self.edit(id);
            if old != new {
                step.push((id, old, new));
            }
        }
        if step.is_empty() {
            return Ok(false);
        }
        self.commit(step, None)
    }
    fn commit(
        &mut self,
        mut notes: Vec<(NoteId, Edit, Edit)>,
        mixer: Option<Mixer>,
    ) -> Result<bool, &'static str> {
        notes.shrink_to_fit();
        self.record(Delta::Music {
            notes,
            mix: mixer.map(|m| (self.mixer.clone(), Arc::new(m))),
        })
    }

    fn record(&mut self, step: Delta) -> Result<bool, &'static str> {
        self.apply(&step, true)?;
        self.redo.clear();
        self.stored += step.len();
        self.undo.push_back(Arc::new(step));
        // Bound retained deltas, without splitting a multi-note operation.
        while self.undo.len() > 256 || (self.stored > 2 * MAX_NOTES && self.undo.len() > 1) {
            self.stored -= self.undo.pop_front().expect("non-empty history").len();
        }
        Ok(true)
    }

    fn apply(&mut self, delta: &Delta, forward: bool) -> Result<(), &'static str> {
        let (step, mix) = match delta {
            Delta::Bookmarks(before, after) => {
                self.revision = self.revision.checked_add(1).ok_or(OVERFLOW)?;
                self.bookmarks = Arc::clone(if forward { after } else { before });
                return Ok(());
            }
            Delta::Music { notes, mix } => (notes, mix),
        };
        let mixer = mix
            .as_ref()
            .map_or(&self.mixer, |(a, b)| if forward { b } else { a });
        let updates = step
            .iter()
            .map(|&(id, before, after)| (id, if forward { after } else { before }));
        // Bulk initialization and whole-project reset can build their
        // ordered sparse map directly, without cloning the previous one.
        let edits = if step.is_empty() {
            self.edits.clone()
        } else if self.edits.is_empty() || step.len() == self.ids().len() {
            Arc::new(updates.filter(|&(_, e)| e != Edit::default()).collect())
        } else {
            let mut next = (*self.edits).clone();
            for (id, edit) in updates {
                if edit == Edit::default() {
                    next.remove(&id);
                } else {
                    next.insert(id, edit);
                }
            }
            Arc::new(next)
        };
        let view = if step.is_empty() && mixer.current == self.mixer.current {
            self.view.clone()
        } else {
            self.project_view(&edits, mixer)?
        };
        self.revision = self.revision.checked_add(1).ok_or(OVERFLOW)?;
        self.edits = edits;
        self.mixer = mixer.clone();
        self.view = view;
        Ok(())
    }

    pub fn undo(&mut self) -> Result<bool, &'static str> {
        let Some(step) = self.undo.back().cloned() else {
            return Ok(false);
        };
        self.apply(&step, false)?;
        self.undo.pop_back();
        self.stored -= step.len();
        self.redo.push(step);
        Ok(true)
    }

    pub fn redo(&mut self) -> Result<bool, &'static str> {
        let Some(step) = self.redo.last().cloned() else {
            return Ok(false);
        };
        self.apply(&step, true)?;
        self.redo.pop();
        self.stored += step.len();
        self.undo.push_back(step);
        Ok(true)
    }

    pub fn reset(&mut self) -> Result<bool, &'static str> {
        if self.edits.is_empty() && !self.mixer.current.active() {
            return Ok(false);
        }
        let clear = self
            .edits
            .iter()
            .map(|(&id, &edit)| (id, edit, Edit::default()))
            .collect();
        let mixer = self.mixer.current.active().then(|| Mixer {
            current: Mix::default(),
            slots: self.mixer.slots.clone(),
        });
        self.commit(clear, mixer)
    }
}
