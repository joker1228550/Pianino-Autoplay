//! PNLEARN1 keeps its original row envelope. Only new comparison identities
//! use this domain; old plan hashes and historical rows are never rewritten.
use pianino_midi::project_file::sha256;
use std::ops::Range;

/// Capture before Start. Neither a later profile edit nor a renamed title
/// may substitute different musical/input settings when the row is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Binding {
    pub source: [u8; 32],
    pub project: [u8; 32],
    pub input: [u8; 32],
    /// A selected, confirmed calibration. None is distinct from a measured
    /// zero adjustment; selection does not prove the endpoint accepted it.
    pub calibration: Option<(i64, u64)>,
    pub range: Range<u64>,
    pub fragment: bool,
    pub hints: bool,
}

pub(crate) fn input_identity(
    layout: u8,
    keys: &[Option<(i32, i32, i32)>; 128],
    skill: Option<&[u8]>,
) -> [u8; 32] {
    let mut input = b"PianinoStudio.AdaptiveInput.v1\0".to_vec();
    input.push(layout);
    for key in keys {
        input.push(u8::from(key.is_some()));
        if let Some((code, modifier, position)) = key {
            input.extend(code.to_le_bytes());
            input.extend(modifier.to_le_bytes());
            input.extend(position.to_le_bytes());
        }
    }
    input.push(u8::from(skill.is_some()));
    if let Some(skill) = skill {
        input.extend((skill.len() as u32).to_le_bytes());
        input.extend(skill);
    }
    sha256(&input)
}

impl Binding {
    pub fn encode(
        &self,
        speed: u8,
        ceiling: u8,
        level: u8,
        timing: Option<(f64, u64)>,
        assigned: &[bool],
    ) -> Vec<u8> {
        let mut plan = b"PianinoStudio.AdaptivePractice.v2\0".to_vec();
        plan.extend(self.source);
        plan.extend(self.project);
        plan.extend(self.input);
        plan.push(u8::from(self.calibration.is_some()));
        if let Some((offset_us, identity)) = self.calibration {
            plan.extend(offset_us.to_le_bytes());
            plan.extend(identity.to_le_bytes());
        }
        plan.extend(self.range.start.to_le_bytes());
        plan.extend(self.range.end.to_le_bytes());
        plan.extend([u8::from(self.fragment), u8::from(self.hints)]);
        // The session freezes this value on its first observed frame, after
        // endpoint validation. No frame, uncalibrated playback, and a
        // confirmed calibration with a zero offset are three distinct cases.
        plan.push(u8::from(timing.is_some()));
        if let Some((offset_ms, identity)) = timing {
            plan.extend(offset_ms.to_bits().to_le_bytes());
            plan.push(u8::from(identity != 0));
            if identity != 0 {
                plan.extend(identity.to_le_bytes());
            }
        }
        plan.extend([speed, ceiling, level]);
        plan.extend((assigned.len() as u64).to_le_bytes());
        plan.extend(assigned.iter().copied().map(u8::from));
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding() -> Binding {
        Binding {
            source: [1; 32],
            project: [2; 32],
            input: input_identity(0, &crate::keys::Mapping::Studio.record_keys(), None),
            calibration: None,
            range: 0..44_100,
            fragment: false,
            hints: true,
        }
    }

    #[test]
    fn v2_matches_independent_fixture_and_exact_timing_cases() {
        let detail = crate::session::attempt_review::Detail::decode(include_bytes!(
            "../../../../fixtures/attempt-review-short.pnreview"
        ))
        .unwrap();
        let mut bound = Binding {
            source: detail.context.source_digest,
            project: detail.context.project_digest,
            range: 176_400..211_680,
            fragment: true,
            ..binding()
        };
        let assigned = [false, false, false, false, false, false, false, true, true];
        let identity = |bound: &Binding, timing| {
            super::super::hex(&sha256(&bound.encode(100, 1, 1, timing, &assigned)))
        };
        assert_eq!(
            identity(&bound, Some((0.0, 0))),
            "ce7bfa2b8ae648b70d8908c53e9228463c6ba7bb4c6f4df8af941f85bd958075"
        );
        for (selected, applied, expected) in [
            (
                (0, 7),
                (0.0, 7),
                "462c18f7317664dcc08a863584d8c572318a74fc6e4d0105f83a00e90cb7774d",
            ),
            (
                (0, 8),
                (0.0, 7),
                "a1ca1c5f3faad773051cf3cb4adb40afd40e37c30b83dad809accd045d1836c8",
            ),
            (
                (1, 7),
                (0.0, 7),
                "a2b3d973bb4e2ab19f9a82306c9eb619e7281ede850775c112b27a19bea44c4d",
            ),
            (
                (0, 7),
                (0.0, 8),
                "e42f0d84013c6bc4e815d55f8ddc3e85bd936bb86d08a1d9bc6175f344bcfc95",
            ),
            (
                (125, 7),
                (-12.3456789, 7),
                "14301f5bb8dac1946b953cfedf6af345a28f80a84a1184c206f0c0b4b61f00ee",
            ),
            (
                (125, 7),
                (0.0, 0),
                "b544908eafceb4a5e77bebf3ca426fbc7a40124ed0e810f466c93ff45c80be00",
            ),
        ] {
            bound.calibration = Some(selected);
            assert_eq!(identity(&bound, Some(applied)), expected);
        }
    }

    #[test]
    fn every_input_fact_changes_identity_without_inventing_a_skill() {
        let keys = crate::keys::Mapping::Studio.record_keys();
        let initial = input_identity(0, &keys, None);
        assert_ne!(initial, input_identity(1, &keys, None));
        assert_ne!(initial, input_identity(0, &keys, Some(&[])));
        let mut changed = keys;
        changed[60].as_mut().unwrap().1 = 1;
        assert_ne!(initial, input_identity(0, &changed, None));
        changed = keys;
        changed[60] = None;
        assert_ne!(initial, input_identity(0, &changed, None));
        let skill = pianino_assist::fixed::Skill::default().identity_bytes();
        let measured = input_identity(0, &keys, Some(&skill));
        assert_ne!(initial, measured);
        let mut revised = skill;
        revised[0] ^= 1;
        assert_ne!(measured, input_identity(0, &keys, Some(&revised)));
    }

    #[test]
    fn every_start_binding_and_exact_applied_timing_separates_comparisons() {
        let initial = binding();
        let encode = |bound: &Binding, timing| bound.encode(100, 1, 1, timing, &[false, true]);
        let plan = encode(&initial, Some((0.0, 0)));
        let mut variants = Vec::new();
        let mut changed = initial.clone();
        changed.source[0] ^= 1;
        variants.push(changed);
        let mut changed = initial.clone();
        changed.project[0] ^= 1;
        variants.push(changed);
        let mut changed = initial.clone();
        changed.input[0] ^= 1;
        variants.push(changed);
        let mut changed = initial.clone();
        changed.calibration = Some((0, 7));
        variants.push(changed);
        let mut changed = initial.clone();
        changed.range.start = 1;
        variants.push(changed);
        let mut changed = initial.clone();
        changed.range.end += 1;
        variants.push(changed);
        let mut changed = initial.clone();
        changed.fragment = true;
        variants.push(changed);
        let mut changed = initial.clone();
        changed.hints = false;
        variants.push(changed);
        for changed in variants {
            assert_ne!(sha256(&plan), sha256(&encode(&changed, Some((0.0, 0)))));
        }
        for timing in [
            None,
            Some((0.0, 7)),
            Some((0.000_000_1, 0)),
            Some((-0.0, 0)),
        ] {
            assert_ne!(sha256(&plan), sha256(&encode(&initial, timing)));
        }
        let calibrated = Binding {
            calibration: Some((0, 7)),
            ..initial.clone()
        };
        for calibration in [Some((0, 8)), Some((1, 7)), None] {
            let changed = Binding {
                calibration,
                ..calibrated.clone()
            };
            assert_ne!(
                encode(&calibrated, Some((0.0, 7))),
                encode(&changed, Some((0.0, 7)))
            );
        }
        assert_ne!(
            plan,
            initial.encode(85, 1, 1, Some((0.0, 0)), &[false, true])
        );
        assert_ne!(
            plan,
            initial.encode(100, 2, 1, Some((0.0, 0)), &[false, true])
        );
        assert_ne!(
            plan,
            initial.encode(100, 1, 2, Some((0.0, 0)), &[false, true])
        );
        assert_ne!(
            plan,
            initial.encode(100, 1, 1, Some((0.0, 0)), &[true, false])
        );
        assert_ne!(
            plan,
            initial.encode(100, 1, 1, Some((0.0, 0)), &[false, true, false])
        );
    }
}
