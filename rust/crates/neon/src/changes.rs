//! Bidirectional navigation over one immutable preparation draft.
//! Every projected note owns one disjoint set of source indices. All of its
//! generated attacks share that same Arc, even for restored legacy repeats.
use pianino_assist::majestic::Review;
use pianino_midi::{MAX_NOTES, Song};
use std::sync::Arc;

const BAD: &str = "Не удалось сопоставить исходные ноты с игровой партией";

struct Group {
    inputs: Arc<[usize]>,
    start: usize,
    count: usize,
}

pub struct Changes {
    // Group and position within its inputs. An excluded note has no group.
    links: Vec<Option<(usize, usize)>>,
    groups: Vec<Group>,
    // One contiguous slice per group, in export order within each slice.
    outputs: Vec<usize>,
    differences: Vec<usize>,
    selected: usize,
    offset: usize,
}

fn cycle(index: usize, delta: i32, len: usize) -> usize {
    // A signed step may be i32::MIN. All indices are bounded by MAX_NOTES.
    (index as i64 + i64::from(delta)).rem_euclid(len as i64) as usize
}

impl Changes {
    pub fn new(source: &Song, r: &Review) -> Result<Self, &'static str> {
        let n = source.notes.len();
        let m = r.song.notes.len();
        if !(1..=MAX_NOTES).contains(&n)
            || !(1..=MAX_NOTES).contains(&m)
            || r.report.original != n
            || source.ppq != r.song.ppq
            || r.sources.len() != m
            || r.generated.len() != m
            || r.report.after.peak_index >= m
        {
            return Err(BAD);
        }
        let mut links: Vec<Option<(usize, usize)>> = vec![None; n];
        let mut groups: Vec<Group> = Vec::new();
        // Index an input list only once. Revisiting a group is constant time.
        for (ids, &repeat) in r.sources.iter().zip(&r.generated) {
            let &head = ids.first().ok_or(BAD)?;
            if let Some((id, _)) = *links.get(head).ok_or(BAD)? {
                let group = &mut groups[id];
                if !repeat || !Arc::ptr_eq(&group.inputs, ids) {
                    return Err(BAD);
                }
                group.count += 1;
            } else {
                if repeat {
                    return Err(BAD);
                }
                for (j, &i) in ids.iter().enumerate() {
                    if links
                        .get_mut(i)
                        .ok_or(BAD)?
                        .replace((groups.len(), j))
                        .is_some()
                    {
                        return Err(BAD);
                    }
                }
                groups.push(Group {
                    inputs: Arc::clone(ids),
                    start: 0,
                    count: 1,
                });
            }
        }
        let mut base = 0;
        for g in &mut groups {
            g.start = base;
            base += g.count;
            g.count = 0;
        }
        let mut outputs = vec![0; m];
        let mut peak = None;
        for (j, ids) in r.sources.iter().enumerate() {
            let (id, _) = links[ids[0]].ok_or(BAD)?;
            let group = &mut groups[id];
            outputs[group.start + group.count] = j;
            if j == r.report.after.peak_index && !r.report.after.fits() {
                peak = Some((ids[0], group.count));
            }
            group.count += 1;
        }
        // The encoder keeps PPQ and applies a global slowdown via tempo.
        // Compare musical ticks to isolate changes made to individual notes.
        let differences: Vec<_> = source
            .notes
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let Some((id, _)) = links[i] else {
                    return Some(i);
                };
                let g = &groups[id];
                let b = &r.song.notes[outputs[g.start]];
                (g.inputs.len() > 1
                    || g.count > 1
                    || a.pitch != b.pitch
                    || a.start_tick != b.start_tick
                    || a.end_tick != b.end_tick)
                    .then_some(i)
            })
            .collect();
        let (selected, offset) =
            peak.unwrap_or_else(|| (differences.first().copied().unwrap_or(0), 0));
        Ok(Self {
            links,
            groups,
            outputs,
            differences,
            selected,
            offset,
        })
    }
    /// Both sides start at the same musical tick. Search through the original
    /// tempo maps instead of assuming a fixed quarter length or a real meter.
    /// The end is a wall-time cap, even when the proposed tempo is very slow.
    pub fn excerpt(
        &self,
        source: &Song,
        r: &Review,
        after: bool,
        duration: u64,
    ) -> Result<std::ops::Range<u64>, &'static str> {
        let index = self.output().ok_or("У ноты нет фортепианной пары")?;
        let center = r.song.notes[index].start_tick;
        let rate = pianino_preview::RATE;
        let frame = |song: &Song, tick| song.tempo_map.tick_to_frame(tick, rate).ok_or(BAD);
        let lead = u64::from(rate) * 350 / 1000;
        let mut first = 0;
        for side in [source, &r.song] {
            let minimum = frame(side, center)?.saturating_sub(lead);
            let mut upper = center;
            while first < upper {
                let middle = first + (upper - first) / 2;
                if frame(side, middle)? < minimum {
                    first = middle + 1;
                } else {
                    upper = middle;
                }
            }
        }
        let side = if after { &r.song } else { source };
        let focus = frame(side, center)?;
        if focus >= duration {
            return Err("Нажатие за пределами звучания фрагмента");
        }
        let start = frame(side, first)?;
        let end = focus
            .saturating_add(u64::from(rate) * 2250 / 1000)
            .min(duration);
        Ok(start..end)
    }
    pub fn source(&self) -> usize {
        self.selected
    }
    fn current(&self) -> Option<(&Group, usize)> {
        self.links[self.selected].map(|(id, index)| (&self.groups[id], index))
    }
    pub fn output(&self) -> Option<usize> {
        self.current()
            .map(|(g, _)| self.outputs[g.start + self.offset])
    }
    pub fn position(&self) -> (usize, usize) {
        self.current()
            .map_or((0, 0), |(g, _)| (self.offset, g.count))
    }
    pub fn group(&self) -> (usize, usize) {
        self.current().map_or((0, 0), |(g, i)| (i, g.inputs.len()))
    }
    pub fn choose(&mut self, i: usize) {
        if i < self.links.len() {
            self.selected = i;
            self.offset = 0;
        }
    }
    pub fn attack(&mut self, delta: i32) {
        if let Some((g, _)) = self.current() {
            self.offset = cycle(self.offset, delta, g.count);
        }
    }
    pub fn relative(&mut self, delta: i32) {
        if let Some((g, i)) = self.current() {
            self.selected = g.inputs[cycle(i, delta, g.inputs.len())];
        }
    }
    pub fn different(&self, i: usize) -> bool {
        self.differences.binary_search(&i).is_ok()
    }
    pub fn changed(&mut self, delta: i32) {
        if delta == 0 || self.differences.is_empty() {
            return;
        }
        let at = self
            .differences
            .partition_point(|&i| i < self.selected || (delta > 0 && i == self.selected));
        let jump = if delta > 0 { delta - 1 } else { delta };
        let next = cycle(at, jump, self.differences.len());
        self.choose(self.differences[next]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Mapping;
    use pianino_assist::majestic::{Tempo, prepare};
    use pianino_midi::Project;
    const MIDI: &[u8] = include_bytes!("../../../fixtures/t08-majestic.mid");
    const DENSE: &[u8] = include_bytes!("../../../fixtures/t08-dense.mid");
    const OWNED: &[u8] = include_bytes!("../../../fixtures/t08-owned.autoplay");
    const OLD: &[u8] = include_bytes!("../../../fixtures/t08-unmarked.autoplay");

    fn draft(bytes: &[u8], tempo: Tempo) -> (Project, Review) {
        let p = Project::open(bytes).unwrap();
        let r = prepare(&p, &Mapping::Virtual.preparation(), tempo).unwrap();
        (p, r)
    }
    #[test]
    fn both_versions_follow_the_selected_repeat_and_stop_within_their_duration() {
        let (p, r) = draft(MIDI, Tempo::Keep);
        let mut c = Changes::new(p.song(), &r).unwrap();
        assert_eq!(c.excerpt(p.song(), &r, true, 8000).unwrap(), 0..8000);
        c.attack(1);
        let trigger = r
            .song
            .tempo_map
            .tick_to_frame(r.song.notes[7].start_tick, 44100)
            .unwrap();
        assert!(trigger > 44100);
        for after in [false, true] {
            let range = c.excerpt(p.song(), &r, after, 999999).unwrap();
            assert!(range.start >= trigger - 15435 && range.start < trigger);
            assert_eq!(range.end, trigger + 99225);
            assert_eq!(
                c.excerpt(p.song(), &r, after, trigger + 500).unwrap().end,
                trigger + 500
            );
            assert!(c.excerpt(p.song(), &r, after, trigger).is_err());
            c.relative(1);
            assert_eq!(range, c.excerpt(p.song(), &r, after, 999999).unwrap());
        }
        c.choose(13);
        assert!(c.excerpt(p.song(), &r, false, 999999).is_err());
    }
    #[test]
    fn slowed_down_excerpts_share_the_first_tick_even_without_a_meter() {
        for (bytes, tempo) in [
            (DENSE, Tempo::AllowSlower),
            (OWNED, Tempo::Keep),
            (OLD, Tempo::Keep),
            (MIDI, Tempo::Keep),
        ] {
            let (p, r) = draft(bytes, tempo);
            let mut c = Changes::new(p.song(), &r).unwrap();
            for i in 0..p.song().notes.len() {
                c.choose(i);
                let Some(output) = c.output() else {
                    continue;
                };
                let center = r.song.notes[output].start_tick;
                let mut first = 0;
                for (after, song) in [(false, p.song()), (true, &r.song)] {
                    let range = c.excerpt(p.song(), &r, after, u64::MAX).unwrap();
                    let frame = |tick| song.tempo_map.tick_to_frame(tick, 44100).unwrap();
                    assert!(range.contains(&frame(center)));
                    assert!(range.end - range.start <= 114660);
                    let (mut a, mut b) = (0, center);
                    while a < b {
                        let m = a + (b - a) / 2;
                        if frame(m) < range.start {
                            a = m + 1
                        } else {
                            b = m
                        }
                    }
                    assert_eq!(frame(a), range.start);
                    first = first.max(a);
                }
                // Several ticks may fall into one PCM frame. The two
                // preimages must intersect, not necessarily start together.
                for (after, song) in [(false, p.song()), (true, &r.song)] {
                    assert_eq!(
                        song.tempo_map.tick_to_frame(first, 44100).unwrap(),
                        c.excerpt(p.song(), &r, after, u64::MAX).unwrap().start
                    );
                }
            }
        }
    }

    #[test]
    fn merged_octaves_and_interleaved_repeats_keep_the_selected_attack() {
        let (p, r) = draft(MIDI, Tempo::Keep);
        let mut c = Changes::new(p.song(), &r).unwrap();
        assert_eq!((c.source(), c.output()), (0, Some(0)));
        assert_eq!((c.group(), c.position()), ((0, 2), (0, 3)));
        c.attack(-1);
        assert_eq!(c.output(), Some(14));
        c.relative(-1);
        assert_eq!((c.source(), c.group(), c.output()), (2, (1, 2), Some(14)));
        c.attack(2);
        c.relative(1);
        assert_eq!((c.source(), c.position(), c.output()), (0, (1, 3), Some(7)));
        c.choose(usize::MAX);
        assert_eq!(c.output(), Some(7));
        c.attack(i32::MIN);
        assert_eq!(c.output(), Some(14));
        assert!(c.different(0) && c.different(2) && c.different(5) && c.different(21));
        assert!(!c.different(6) && !c.different(usize::MAX));
    }
    #[test]
    fn excluded_drums_have_no_output_and_differences_wrap_from_unchanged_notes() {
        let (p, r) = draft(MIDI, Tempo::Keep);
        let mut c = Changes::new(p.song(), &r).unwrap();
        c.choose(6);
        c.changed(-1);
        assert_eq!(c.source(), 5);
        c.changed(1);
        assert_eq!(c.source(), 13);
        c.relative(1);
        c.attack(-1);
        assert_eq!((c.source(), c.output()), (13, None));
        assert_eq!((c.group(), c.position()), ((0, 0), (0, 0)));
        c.changed(2);
        assert_eq!(c.source(), 0);
        c.changed(-1);
        assert_eq!(c.source(), 21);
        c.choose(6);
        c.changed(1);
        assert_eq!(c.source(), 13);
    }
    #[test]
    fn failed_timing_selects_the_peak_and_slowdown_alone_is_not_a_note_edit() {
        let (p, r) = draft(DENSE, Tempo::Keep);
        let mut c = Changes::new(p.song(), &r).unwrap();
        assert_eq!(
            (c.source(), c.output()),
            (20, Some(r.report.after.peak_index))
        );
        c.changed(i32::MIN);
        assert_eq!(c.source(), 20);
        let (p, mut r) = draft(DENSE, Tempo::AllowSlower);
        assert_eq!(r.report.speed, 46);
        let c = Changes::new(p.song(), &r).unwrap();
        assert_eq!(c.source(), 0);
        assert!(c.differences.is_empty());
        r.song.notes[7].end_tick -= 1;
        let c = Changes::new(p.song(), &r).unwrap();
        assert_eq!(c.source(), 7);
        assert!(c.different(7));
    }
    #[test]
    fn restored_groups_and_repeats_are_traversable_from_every_source() {
        for fixture in [OWNED, OLD] {
            let (p, r) = draft(fixture, Tempo::Keep);
            let mut c = Changes::new(p.song(), &r).unwrap();
            for (j, ids) in r.sources.iter().enumerate() {
                for (k, &i) in ids.iter().enumerate() {
                    c.choose(i);
                    assert_eq!(c.group(), (k, ids.len()));
                    let linked: Vec<_> = r
                        .sources
                        .iter()
                        .enumerate()
                        .filter(|(_, a)| a.contains(&i))
                        .map(|(o, _)| o)
                        .collect();
                    let offset = linked.iter().position(|&o| o == j).unwrap();
                    c.attack(offset as i32);
                    assert_eq!(c.position(), (offset, linked.len()));
                    c.relative(i32::MAX);
                    assert_eq!(c.output(), Some(j));
                    assert!(ids.contains(&c.source()));
                }
            }
        }
    }
    #[test]
    fn rejects_broken_or_ambiguous_groups() {
        let (p, mut r) = draft(OWNED, Tempo::Keep);
        for ids in [vec![], vec![usize::MAX], vec![1, 1], vec![1, 2], vec![0]] {
            r.sources[1] = ids.into();
            assert!(Changes::new(p.song(), &r).is_err());
        }
        r.sources[1] = Arc::from([1]);
        r.generated[2] = false;
        assert!(Changes::new(p.song(), &r).is_err());
        r.generated.pop();
        assert!(Changes::new(p.song(), &r).is_err());
    }
    #[test]
    fn large_shared_group_stores_only_one_index_per_output() {
        let (p, mut r) = draft(OLD, Tempo::Keep);
        let mut s = p.song().clone();
        let n = 32_768;
        s.notes.resize(n, s.notes[0].clone());
        r.report.original = n;
        r.song.notes.resize(n, r.song.notes[0].clone());
        let ids: Arc<[usize]> = (0..n).collect();
        r.sources = vec![ids; n];
        r.generated = vec![true; n];
        r.generated[0] = false;
        let mut c = Changes::new(&s, &r).unwrap();
        assert_eq!((c.groups.len(), c.outputs.len(), c.links.len()), (1, n, n));
        c.relative(-1);
        c.attack(-1);
        assert_eq!((c.source(), c.output()), (n - 1, Some(n - 1)));
    }
}
