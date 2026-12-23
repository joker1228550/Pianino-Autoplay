//! Exact reverse-creation-order matching at a Dettato context boundary.
//! Small lists use the historical scan. Dense lists use a range maximum
//! over sorted onsets, keeping the same f64 comparison and creation IDs.
use super::{Event, Key, Note, check};
use std::{collections::BTreeMap, sync::atomic::AtomicBool};

const INDEX_AT: usize = 64;

#[derive(Clone, Copy)]
pub(super) enum Mode {
    SustainAny,
    SustainNear,
    Duplicate,
}

impl Mode {
    fn eligible(self, note: &Note, start: f64, onset: f64) -> bool {
        match self {
            Self::SustainAny => note.end >= start - 0.04,
            Self::SustainNear => {
                note.end >= start - 0.04 && (note.start - onset).abs() <= 0.04
            }
            Self::Duplicate => (note.start - onset).abs() <= 0.04,
        }
    }

    fn column(self) -> usize {
        usize::from(!matches!(self, Self::Duplicate))
    }
}

/// Two maxima: every previous owner and only owners eligible for sustain.
/// Zero means absent; the stored value is creation index + 1.
struct Index {
    entries: Vec<(f64, usize)>,
    tree: Vec<[usize; 2]>,
    leaves: usize,
}

impl Index {
    fn new(ids: &[usize], notes: &[Event], start: f64, stop: &AtomicBool) -> Result<Self, String> {
        check(stop)?;
        let mut entries = Vec::with_capacity(ids.len());
        for &id in ids {
            entries.push((notes[id].note.start, id));
        }
        entries.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        check(stop)?;
        let leaves = entries.len().next_power_of_two();
        let mut tree = vec![[0; 2]; 2 * leaves];
        for (i, &(_, id)) in entries.iter().enumerate() {
            tree[leaves + i] = [
                id + 1,
                if notes[id].note.end >= start - 0.04 {
                    id + 1
                } else {
                    0
                },
            ];
        }
        for i in (1..leaves).rev() {
            tree[i] = [
                tree[2 * i][0].max(tree[2 * i + 1][0]),
                tree[2 * i][1].max(tree[2 * i + 1][1]),
            ];
        }
        check(stop)?;
        Ok(Self {
            entries,
            tree,
            leaves,
        })
    }

    fn query(&self, onset: f64, mode: Mode) -> Option<usize> {
        let column = mode.column();
        if matches!(mode, Mode::SustainAny) {
            return self.tree[1][column].checked_sub(1);
        }
        // Do not replace the original absolute difference test with
        // onset +/- 0.04: that would change floating-point boundary ties.
        let mut left = self.leaves
            + self
                .entries
                .partition_point(|(at, _)| *at < onset && (*at - onset).abs() > 0.04);
        let mut right = self.leaves
            + self
                .entries
                .partition_point(|(at, _)| *at <= onset || (*at - onset).abs() <= 0.04);
        let mut latest = 0;
        while left < right {
            if left % 2 != 0 {
                latest = latest.max(self.tree[left][column]);
                left += 1;
            }
            if right % 2 != 0 {
                right -= 1;
                latest = latest.max(self.tree[right][column]);
            }
            left /= 2;
            right /= 2;
        }
        latest.checked_sub(1)
    }

    fn extended(&mut self, id: usize, note: &Note, start: f64) {
        if note.end < start - 0.04 {
            return;
        }
        let Ok(position) = self.entries.binary_search_by(|(at, i)| {
            at.total_cmp(&note.start).then(i.cmp(&id))
        }) else {
            return;
        };
        let mut i = self.leaves + position;
        if self.tree[i][1] != 0 {
            return;
        }
        self.tree[i][1] = id + 1;
        while i > 1 {
            i /= 2;
            let next = self.tree[2 * i][1].max(self.tree[2 * i + 1][1]);
            if self.tree[i][1] == next {
                break;
            }
            self.tree[i][1] = next;
        }
    }
}

#[derive(Default)]
pub(super) struct Lookup {
    dense: BTreeMap<Key, Index>,
}

impl Lookup {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn find(
        &mut self,
        key: Key,
        previous: &BTreeMap<Key, Vec<usize>>,
        notes: &[Event],
        start: f64,
        onset: f64,
        mode: Mode,
        stop: &AtomicBool,
    ) -> Result<Option<usize>, String> {
        let Some(ids) = previous.get(&key) else {
            return Ok(None);
        };
        if ids.len() < INDEX_AT {
            return Ok(ids
                .iter()
                .rev()
                .copied()
                .find(|&id| mode.eligible(&notes[id].note, start, onset)));
        }
        use std::collections::btree_map::Entry;
        let index = match self.dense.entry(key) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => e.insert(Index::new(ids, notes, start, stop)?),
        };
        Ok(index.query(onset, mode))
    }

    pub(super) fn extended(&mut self, key: Key, id: usize, note: &Note, start: f64) {
        if let Some(index) = self.dense.get_mut(&key) {
            index.extended(id, note, start);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{hint::black_box, time::Instant};

    const MODES: [Mode; 3] = [Mode::SustainAny, Mode::SustainNear, Mode::Duplicate];

    fn event(start: f64, end: f64) -> Event {
        Event {
            note: Note {
                start,
                end,
                pitch: 60,
                velocity: 80,
            },
            program: 0,
            drum: false,
            name: None,
        }
    }

    // Historical reverse scan is independent of the candidate data structure.
    fn oracle(ids: &[usize], notes: &[Event], start: f64, onset: f64, mode: Mode) -> Option<usize> {
        ids.iter().rev().copied().find(|&id| {
            let n = notes[id].note;
            match mode {
                Mode::SustainAny => n.end >= start - 0.04,
                Mode::SustainNear => n.end >= start - 0.04 && (n.start - onset).abs() <= 0.04,
                Mode::Duplicate => (n.start - onset).abs() <= 0.04,
            }
        })
    }

    #[test]
    fn dense_lookup_matches_reverse_scan_across_ties_and_extensions() {
        let stop = AtomicBool::new(false);
        let key = (0, false, 60);
        for count in [1, 63, 64, 65, 1024] {
            let mut notes = (0..count)
                .map(|i| {
                    let start = 15.5 + ((i * 37) % 100) as f64 / 200.;
                    let end = 15.93 + ((i * 13) % 10) as f64 / 100.;
                    event(start, end.max(start + 0.001))
                })
                .collect::<Vec<_>>();
            let ids = (0..count).filter(|i| i % 7 != 1).collect::<Vec<_>>();
            let previous = BTreeMap::from([(key, ids.clone())]);
            let mut index = Lookup::default();
            let boundary = 16.;
            for round in 0..3 {
                for i in 0..160 {
                    let at = 15.45 + i as f64 / 200.;
                    // Test representable neighbors at the same endpoint.
                    for onset in [at, f64::from_bits(at.to_bits() - 1), f64::from_bits(at.to_bits() + 1)] {
                        for mode in MODES {
                            assert_eq!(
                                index.find(key, &previous, &notes, boundary, onset, mode, &stop).unwrap(),
                                oracle(&ids, &notes, boundary, onset, mode)
                            );
                        }
                    }
                }
                for &id in ids.iter().skip(round).step_by(5) {
                    notes[id].note.end = 18.;
                    index.extended(key, id, &notes[id].note, boundary);
                }
            }
        }
    }

    #[test]
    fn index_refuses_cancelled_build() {
        let notes = vec![event(15.8, 16.1); 128];
        let ids = (0..notes.len()).collect::<Vec<_>>();
        let stop = AtomicBool::new(true);
        assert!(Index::new(&ids, &notes, 16., &stop).is_err());
    }

    #[test]
    #[ignore = "paired dense boundary component timings"]
    fn measured_dense_boundary_lookup() {
        let stop = AtomicBool::new(false);
        let notes = (0..16000)
            .map(|i| event(15.7 + (i % 50) as f64 / 1000., 16.1))
            .collect::<Vec<_>>();
        let ids = (0..notes.len()).collect::<Vec<_>>();
        let queries = (0..256)
            .map(|i| (if i % 2 == 0 { 12.5 } else { 15.73 }, Mode::SustainNear))
            .collect::<Vec<_>>();
        for pair in 0..5 {
            let measure = |indexed: bool| {
                let at = Instant::now();
                let results = if indexed {
                    let index = Index::new(&ids, &notes, 16., &stop).unwrap();
                    queries.iter().map(|&(on, mode)| index.query(on, mode)).collect::<Vec<_>>()
                } else {
                    queries.iter().map(|&(on, mode)| oracle(&ids, &notes, 16., on, mode)).collect::<Vec<_>>()
                };
                (at.elapsed().as_nanos(), black_box(results))
            };
            let (old, new) = if pair % 2 == 0 {
                let a = measure(false);
                let b = measure(true);
                (a, b)
            } else {
                let b = measure(true);
                let a = measure(false);
                (a, b)
            };
            assert_eq!(old.1, new.1);
            println!("PN_BOUNDARY_INDEX_PAIR pair={pair} owners=16000 queries=256 scan_ns={} index_build_and_query_ns={}", old.0, new.0);
        }
    }
}
