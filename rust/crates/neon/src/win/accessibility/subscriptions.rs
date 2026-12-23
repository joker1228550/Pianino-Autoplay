//! Root-scoped property event interest. The Win32 provider advice contract
//! is reference counted across clients. Unknown or inconsistent notification
//! streams fail open, not silent. Global focus and other event types retain
//! the existing behavior. No client identities or user data are retained.
use std::collections::BTreeMap;

const MAX_PROPERTIES: usize = 256;

#[derive(Default)]
pub(super) struct Interest {
    observed: bool,
    uncertain: bool,
    wildcard: u32,
    counts: BTreeMap<i32, u32>,
    adds: u32,
    removes: u32,
    emitted: u32,
    skipped: u32,
}

pub(super) enum Properties {
    All,
    Listed(Vec<i32>),
    Uncertain,
}

impl Interest {
    pub(super) fn apply(&mut self, added: bool, properties: Properties) {
        if added {
            self.adds = self.adds.saturating_add(1);
        } else {
            self.removes = self.removes.saturating_add(1);
        }
        if self.uncertain {
            return;
        }
        self.observed = true;
        let valid = match properties {
            Properties::All => {
                let next = if added {
                    self.wildcard.checked_add(1)
                } else {
                    self.wildcard.checked_sub(1)
                };
                if let Some(next) = next {
                    self.wildcard = next;
                    true
                } else {
                    false
                }
            }
            Properties::Listed(mut ids) => {
                if ids.is_empty() || ids.len() > MAX_PROPERTIES || ids.iter().any(|&id| id <= 0) {
                    false
                } else {
                    ids.sort_unstable();
                    ids.dedup();
                    let valid = if added {
                        self.counts.len()
                            + ids
                                .iter()
                                .filter(|id| !self.counts.contains_key(*id))
                                .count()
                            <= MAX_PROPERTIES
                            && ids
                                .iter()
                                .all(|id| self.counts.get(id).copied().unwrap_or(0) < u32::MAX)
                    } else {
                        ids.iter()
                            .all(|id| self.counts.get(id).is_some_and(|&n| n > 0))
                    };
                    if valid {
                        for id in ids {
                            if added {
                                *self.counts.entry(id).or_default() += 1;
                            } else if let Some(count) = self.counts.get_mut(&id) {
                                *count -= 1;
                                if *count == 0 {
                                    self.counts.remove(&id);
                                }
                            }
                        }
                    }
                    valid
                }
            }
            Properties::Uncertain => false,
        };
        if !valid {
            // Unknown advice history cannot authorize suppressing a real
            // assistive notification. Remain conservative for this root.
            self.uncertain = true;
            self.counts.clear();
            self.wildcard = 0;
        }
    }

    pub(super) fn allows(&self, id: i32) -> bool {
        !self.observed || self.uncertain || self.wildcard != 0 || self.counts.contains_key(&id)
    }

    pub(super) fn admit(&mut self, id: i32) -> bool {
        let allowed = self.allows(id);
        if !allowed {
            self.skipped = self.skipped.saturating_add(1);
        }
        allowed
    }

    pub(super) fn emitted(&mut self) {
        self.emitted = self.emitted.saturating_add(1);
    }

    pub(super) fn metric(&self, key: usize, id: isize) -> isize {
        match key {
            991 => self.adds as isize,
            992 => self.removes as isize,
            993 => {
                if self.uncertain {
                    2
                } else {
                    isize::from(self.observed)
                }
            }
            994 => i32::try_from(id).ok().map_or(-1, |id| {
                self.counts
                    .get(&id)
                    .copied()
                    .unwrap_or(0)
                    .saturating_add(self.wildcard) as isize
            }),
            995 => self.emitted as isize,
            996 => self.skipped as isize,
            _ => -1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(ids: &[i32]) -> Properties {
        Properties::Listed(ids.to_vec())
    }

    #[test]
    fn overlapping_clients_remove_only_their_own_interests() {
        let mut interest = Interest::default();
        assert!(interest.allows(30005));
        interest.apply(true, props(&[30045, 30045, 30005]));
        interest.apply(true, props(&[30045]));
        assert_eq!(interest.metric(994, 30045), 2);
        assert_eq!(interest.metric(994, 30005), 1);
        assert!(!interest.admit(30010));
        assert!(interest.admit(30045));
        interest.emitted();
        interest.apply(false, props(&[30005, 30045]));
        assert!(!interest.allows(30005));
        assert!(interest.allows(30045));
        interest.apply(false, props(&[30045]));
        assert!(!interest.allows(30045));
        assert_eq!(interest.metric(991, 0), 2);
        assert_eq!(interest.metric(992, 0), 2);
        assert_eq!(interest.metric(995, 0), 1);
        assert_eq!(interest.metric(996, 0), 1);
    }

    #[test]
    fn wildcard_unknown_underflow_and_bounded_history_never_suppress_unknown_events() {
        let mut interest = Interest::default();
        interest.apply(true, Properties::All);
        interest.apply(true, props(&[30005]));
        assert!(interest.allows(30045));
        interest.apply(false, Properties::All);
        assert!(!interest.allows(30045));
        assert!(interest.allows(30005));
        interest.apply(false, props(&[30045]));
        assert_eq!(interest.metric(993, 0), 2);
        assert!(interest.allows(30045));
        interest.apply(true, props(&[30005]));
        assert!(interest.allows(30045));
        for invalid in [
            Properties::Uncertain,
            props(&[]),
            props(&[0]),
            Properties::Listed((1..=257).collect()),
        ] {
            let mut state = Interest::default();
            state.apply(true, invalid);
            assert_eq!(state.metric(993, 0), 2);
            assert!(state.allows(30005));
        }
    }
}
