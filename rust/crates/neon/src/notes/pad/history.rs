//! Rule edits share the text pad's chronological bounded history. A tempo
//! command stores only changed values; it never copies the score text or
//! unchanged pause entries/mappings into the undo stack.
use pianino_midi::{
    legacy::timing::{Pause, Rules},
    project_file::writing::Dialect,
};

type Entries<T> = Vec<(char, Option<T>, Option<T>)>;

#[derive(Clone, Debug)]
pub(super) struct RuleChange {
    normal: (u32, u32),
    fast: (u32, u32),
    hold: (u32, u32),
    delays: Entries<Pause>,
    mappings: Entries<(char, char)>,
}

fn differences<T: Clone + PartialEq>(
    before: &[T],
    after: &[T],
    key: impl Fn(&T) -> char,
) -> Entries<T> {
    let mut changes = Vec::new();
    let (mut a, mut b) = (0, 0);
    while a < before.len() || b < after.len() {
        match (before.get(a), after.get(b)) {
            (Some(old), Some(new)) if key(old) == key(new) => {
                if old != new {
                    changes.push((key(old), Some(old.clone()), Some(new.clone())));
                }
                a += 1;
                b += 1;
            }
            (Some(old), new) if new.is_none_or(|new| key(old) < key(new)) => {
                changes.push((key(old), Some(old.clone()), None));
                a += 1;
            }
            (_, Some(new)) => {
                changes.push((key(new), None, Some(new.clone())));
                b += 1;
            }
            _ => unreachable!("both lists exhausted"),
        }
    }
    changes
}

fn restore<T: Clone>(
    values: &mut Vec<T>,
    changes: &Entries<T>,
    key: impl Fn(&T) -> char,
    forward: bool,
) {
    if changes.is_empty() {
        return;
    }
    // A merge keeps clearing/restoring a large valid pause table linear.
    // Repeated Vec::remove(0) would make undoing Clear quadratic.
    let mut next = Vec::with_capacity(values.len().saturating_add(changes.len()));
    let mut old = values.iter().peekable();
    for (character, before, after) in changes {
        while old.peek().is_some_and(|entry| key(entry) < *character) {
            next.push(old.next().unwrap().clone());
        }
        if old.peek().is_some_and(|entry| key(entry) == *character) {
            old.next();
        }
        if let Some(value) = if forward { after } else { before } {
            next.push(value.clone());
        }
    }
    next.extend(old.cloned());
    *values = next;
}

impl RuleChange {
    pub(super) fn between(before: &Rules, after: &Rules) -> Self {
        Self {
            normal: (before.normal_ms, after.normal_ms),
            fast: (before.fast_ms, after.fast_ms),
            hold: (before.hold_ms, after.hold_ms),
            delays: differences(&before.delays, &after.delays, |pause| pause.character),
            mappings: differences(&before.mappings, &after.mappings, |mapping| mapping.0),
        }
    }
    pub(super) fn size(&self) -> usize {
        self.delays.capacity() * std::mem::size_of::<(char, Option<Pause>, Option<Pause>)>()
            + self.mappings.capacity()
                * std::mem::size_of::<(char, Option<(char, char)>, Option<(char, char)>)>()
    }
    pub(super) fn apply(&self, dialect: &mut Dialect, forward: bool) {
        let Dialect::LegacyTextV1(rules) = dialect else {
            unreachable!("legacy history cannot change dialect")
        };
        let value = |pair: (u32, u32)| if forward { pair.1 } else { pair.0 };
        rules.normal_ms = value(self.normal);
        rules.fast_ms = value(self.fast);
        rules.hold_ms = value(self.hold);
        restore(
            &mut rules.delays,
            &self.delays,
            |pause| pause.character,
            forward,
        );
        restore(
            &mut rules.mappings,
            &self.mappings,
            |mapping| mapping.0,
            forward,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::Pad;
    use super::*;

    #[test]
    fn rule_delta_does_not_copy_text_or_unchanged_pause_entries() {
        let rules = Rules {
            normal_ms: 120,
            fast_ms: 43,
            hold_ms: 25,
            delays: ('\u{100}'..='\u{200}')
                .map(|character| Pause {
                    character,
                    milliseconds: 42,
                    manual: false,
                })
                .collect(),
            mappings: vec![('q', 'w')],
        };
        let mut p = Pad::with_dialect("q".repeat(32_000), Dialect::LegacyTextV1(rules.clone()));
        let mut changed = rules.clone();
        changed.normal_ms = 132;
        p.set_legacy_rules(changed.clone()).unwrap();
        assert!(p.history_bytes < 1024);
        let first = p.history_bytes;
        changed.set_pause(';', 0).unwrap();
        p.set_legacy_rules(changed.clone()).unwrap();
        assert!(p.history_bytes - first < 1024);
        assert!(p.undo() && p.undo());
        assert_eq!(p.dialect(), &Dialect::LegacyTextV1(rules));
        assert_eq!(p.text().len(), 32_000);
        assert!(p.redo() && p.redo());
        assert_eq!(p.dialect(), &Dialect::LegacyTextV1(changed.clone()));
        let previous = p.dialect().clone();
        changed.clear_pauses();
        p.set_legacy_rules(changed).unwrap();
        assert!(p.undo());
        assert_eq!(p.dialect(), &previous);
        assert!(p.redo());
        let Dialect::LegacyTextV1(rules) = p.dialect() else {
            panic!()
        };
        assert!(rules.delays.is_empty());
        assert_eq!(rules.mappings, [('q', 'w')]);
    }
}
