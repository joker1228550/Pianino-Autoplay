//! Bind the runtime's scoring variants to the stronger accepted-Review proof.
//! Every physical edge and interval comes from that proof. Failed admission
//! leaves the old immutable plan unchanged; no target or device is opened.
use super::*;
use crate::{
    game_plan::{Choice, GameAssistPlan, KeyEdge},
    majestic::Timing,
};
use std::collections::HashMap;

impl Prepared {
    pub fn accepted_timing(&self) -> Option<Timing> {
        self.accepted_timing
    }

    pub fn certify_accepted(&mut self, proof: &GameAssistPlan) -> Result<(), Failure> {
        let bad = || Scope::default().failure(Issue::AcceptedPlan);
        let settings = proof.settings();
        if self.notes() != proof.notes()
            || self.horizon_ms != proof.commit_horizon_ms()
            || (self.offset_ms * 1000.0).round() as i64 != settings.offset_us
            || self.fixed_level
                != match settings.choice {
                    Choice::Fixed(level) => Some(level),
                    _ => None,
                }
        {
            return Err(bad());
        }
        // A matching ordinal is insufficient: the runtime must expose the
        // same physical key and Shift mode that the accepted proof checked.
        for note in self.notes() {
            if let Some(input) = note.input {
                let physical = proof.physical_layout()[usize::from(note.pitch)].ok_or_else(bad)?;
                if self
                    .projection
                    .key(input.key)
                    .map(|key| key.scan_code().code())
                    != Some(physical.code)
                    || input.shift != physical.shift
                {
                    return Err(bad());
                }
            }
        }
        let mut replacements: Vec<[Option<Box<[Edge]>>; 5]> = (0..self.phrases.len())
            .map(|_| std::array::from_fn(|_| None))
            .collect();
        let convert = |edge: &KeyEdge| -> Result<Edge, Failure> {
            Ok(Edge {
                at_us: edge.at_us,
                key: if edge.code == 0x2a {
                    PhysicalKey::LeftShift
                } else {
                    PhysicalKey::Piano(PianoKey::from_scan_code(edge.code).ok_or_else(bad)?)
                },
                action: if edge.down { Action::Down } else { Action::Up },
                note_id: edge.note_id,
            })
        };
        match settings.choice {
            Choice::Fixed(level) => {
                let fixed = proof.fixed().ok_or_else(bad)?;
                let mut owner = Vec::new();
                let mut by_id = HashMap::new();
                for (i, phrase) in self.phrases.iter().enumerate() {
                    owner.extend_from_slice(phrase.variant(level).ok_or_else(bad)?.owners());
                    for note in &self.notes[phrase.range.clone()] {
                        by_id.insert(note.id, i);
                    }
                }
                if owner != fixed.owners() {
                    return Err(bad());
                }
                let mut rows: Vec<Vec<Edge>> =
                    (0..self.phrases.len()).map(|_| Vec::new()).collect();
                let mut shifted = None;
                for (index, edge) in fixed.edges().iter().enumerate() {
                    let phrase = if let Some(id) = edge.note_id {
                        let phrase = *by_id.get(&id).ok_or_else(bad)?;
                        if shifted.is_some_and(|prior| prior != phrase) {
                            return Err(bad());
                        }
                        phrase
                    } else if edge.code == 0x2a && edge.down {
                        let id = fixed.edges()[index + 1..]
                            .iter()
                            .find_map(|next| next.note_id)
                            .ok_or_else(bad)?;
                        let phrase = *by_id.get(&id).ok_or_else(bad)?;
                        if shifted.replace(phrase).is_some() {
                            return Err(bad());
                        }
                        phrase
                    } else if edge.code == 0x2a {
                        shifted.take().ok_or_else(bad)?
                    } else {
                        return Err(bad());
                    };
                    rows[phrase].push(convert(edge)?);
                }
                if shifted.is_some() {
                    return Err(bad());
                }
                for (i, edges) in rows.into_iter().enumerate() {
                    replacements[i][level as usize] = Some(edges.into_boxed_slice());
                }
            }
            Choice::Adaptive { ceiling } => {
                if proof.phrases().len() != self.phrases.len() {
                    return Err(bad());
                }
                for (i, phrase) in self.phrases.iter().enumerate() {
                    if proof.phrases()[i] != phrase.range {
                        return Err(bad());
                    }
                    for level in Level::ALL.into_iter().filter(|level| *level <= ceiling) {
                        let checked = proof.phrase(i, level).ok_or_else(bad)?;
                        if phrase.variant(level).ok_or_else(bad)?.owners() != checked.owners() {
                            return Err(bad());
                        }
                        replacements[i][level as usize] = Some(
                            checked
                                .edges()
                                .iter()
                                .map(convert)
                                .collect::<Result<Vec<_>, _>>()?
                                .into_boxed_slice(),
                        );
                    }
                }
            }
        }
        for (phrase, variants) in self.phrases.iter().zip(&replacements) {
            for edges in variants.iter().flatten() {
                if edges.first().is_some_and(|edge| {
                    edge.at_us < phrase.start_us as i64 - i64::from(self.horizon_ms) * 1000
                }) {
                    return Err(bad());
                }
            }
        }
        // Commit only after every ownership, edge, and commitment boundary
        // has passed. Variants above the selected ceiling are never published.
        for (phrase, replacements) in self.phrases.iter_mut().zip(replacements) {
            for (slot, edges) in phrase.variants.iter_mut().zip(replacements) {
                if let Some(edges) = edges {
                    slot.as_mut().expect("validated accepted variant").edges = edges;
                } else {
                    *slot = None;
                }
            }
        }
        self.accepted_timing = Some(settings.timing);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Fingering, PartProfile,
        game_plan::Settings,
        majestic::{Key, Layout, ManualTiming, TimingChoice},
    };

    fn source() -> (LocalPlan, Projection, Layout) {
        let notes = [false, true].map(|shift| PartNote {
            id: u64::from(shift),
            pitch: 60 + u8::from(shift),
            start_us: u64::from(shift) * 1_000_000,
            end_us: u64::from(shift) * 1_000_000 + 100_000,
            input: Some(Fingering { key: 0, shift }),
            melody: true,
            piano_supported: true,
        });
        let profile = PartProfile {
            notes_per_second: 8.0,
            held_keys: 1,
            repeat_ms: 100.0,
            lowest: 36,
            highest: 96,
            travel_us: 0,
            shift_us: 0,
            chords: vec![],
        };
        let local = LocalPlan::prepare(&notes, &profile, 100, Some(Level::Expert)).unwrap();
        let mut keys = [None; 128];
        keys[0] = PianoKey::from_scan_code(2);
        let mut layout = [None; 128];
        layout[60] = Some(Key {
            code: 2,
            shift: false,
        });
        layout[61] = Some(Key {
            code: 2,
            shift: true,
        });
        (local, Projection::new(keys).unwrap(), layout)
    }

    fn settings(choice: Choice) -> Settings {
        let manual = ManualTiming {
            hold_ms: 24,
            modifier_lead_ms: 120,
            max_notes_per_burst: 6,
            burst_gap_ms: 19,
        };
        Settings {
            choice,
            offset_us: 0,
            lookahead_ms: 3000,
            timing: Timing {
                choice: TimingChoice::Manual(manual),
                hold_ms: 24,
                key_gap_ms: 24,
                modifier_lead_ms: 120,
                max_notes_per_burst: 6,
                burst_gap_ms: 19,
                dispatch_checked: true,
                ..Timing::default()
            },
        }
    }

    #[test]
    fn live_edges_preserve_accepted_manual_timing_in_fixed_and_adaptive_modes() {
        let (local, projection, layout) = source();
        let stop = AtomicBool::new(false);
        for choice in [
            Choice::Fixed(Level::Expert),
            Choice::Adaptive {
                ceiling: Level::Medium,
            },
        ] {
            let exact = GameAssistPlan::prepare(&local, &layout, settings(choice), &stop).unwrap();
            let mut runtime = match choice {
                Choice::Fixed(level) => Prepared::prepare_fixed_cancellable(
                    &local,
                    &projection,
                    0.0,
                    3000,
                    level,
                    &stop,
                ),
                Choice::Adaptive { .. } => Prepared::prepare(&local, &projection, 0.0, 3000),
            }
            .unwrap();
            assert_eq!(runtime.accepted_timing(), None);
            runtime.certify_accepted(&exact).unwrap();
            assert_eq!(runtime.accepted_timing(), Some(exact.settings().timing));
            let level = choice.level();
            let edges = runtime.variant(0, level).unwrap().edges();
            assert_eq!(edges[0].at_us(), 880_000);
            assert_eq!(edges[0].key(), PhysicalKey::LeftShift);
            let proven = exact
                .fixed()
                .or_else(|| exact.phrase(0, level))
                .unwrap()
                .edges();
            assert_eq!(edges.len(), proven.len());
            for (edge, proof) in edges.iter().zip(proven) {
                assert_eq!(edge.at_us(), proof.at_us);
                assert_eq!(edge.key().scan_code().code(), proof.code);
                assert_eq!(edge.note_id(), proof.note_id);
            }
            if matches!(choice, Choice::Adaptive { .. }) {
                assert!(runtime.variant(0, Level::Hard).is_none());
            }
        }
    }

    #[test]
    fn equal_ordinal_with_a_different_physical_key_cannot_admit_the_proof() {
        let (local, _, layout) = source();
        let mut wrong = [None; 128];
        wrong[0] = PianoKey::from_scan_code(3);
        let wrong = Projection::new(wrong).unwrap();
        let stop = AtomicBool::new(false);
        let exact = GameAssistPlan::prepare(
            &local,
            &layout,
            settings(Choice::Adaptive {
                ceiling: Level::Expert,
            }),
            &stop,
        )
        .unwrap();
        let mut runtime = Prepared::prepare(&local, &wrong, 0.0, 3000).unwrap();
        assert_eq!(
            runtime.certify_accepted(&exact).unwrap_err().issue,
            Issue::AcceptedPlan
        );
        assert_eq!(runtime.accepted_timing(), None);
    }

    #[test]
    fn rejected_acceptance_keeps_the_existing_edge_plan_and_provenance() {
        let (local, projection, layout) = source();
        let stop = AtomicBool::new(false);
        let mut runtime = Prepared::prepare(&local, &projection, 0.0, 3000).unwrap();
        let before = runtime.variant(0, Level::Expert).unwrap().edges().to_vec();
        let mut changed = settings(Choice::Adaptive {
            ceiling: Level::Expert,
        });
        changed.offset_us = 1;
        let exact = GameAssistPlan::prepare(&local, &layout, changed, &stop).unwrap();
        assert_eq!(
            runtime.certify_accepted(&exact).unwrap_err().issue,
            Issue::AcceptedPlan
        );
        assert_eq!(runtime.accepted_timing(), None);
        assert_eq!(runtime.variant(0, Level::Expert).unwrap().edges(), before);
        assert!(runtime.variant(0, Level::Hard).is_some());
    }
}
