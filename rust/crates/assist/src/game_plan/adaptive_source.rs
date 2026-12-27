//! Preserve a Session's five assignments while projecting their events onto
//! its exact playback-frame clock. This admits data, never live game input.
use super::*;

impl GameAdaptivePlan {
    /// The caller retains the original LocalPlan and supplies the same folded
    /// notes on its canonical frame clock. Owners and phrase boundaries are
    /// copied exactly; no difficulty allocator runs during this projection.
    #[allow(clippy::too_many_arguments)]
    pub fn from_virtual_canonical(
        local: &LocalPlan,
        notes: &[PartNote],
        mapping: &Layout,
        skill: Option<&Skill>,
        timing: GameVirtualTiming,
        lookahead_ms: u32,
        stop: &AtomicBool,
    ) -> Result<Self, GamePlanError> {
        admission(notes.len(), MAX_ADAPTIVE_NOTES, timing.offset_ms, stop)?;
        let horizon = commit_horizon_ms(Some(lookahead_ms))
            .map_err(|_| GamePlanError::new(GameIssue::InvalidLookahead))?;
        if timing.speed_percent != 100
            || notes.len() != local.notes().len()
            || notes.iter().zip(local.notes()).any(|(exact, original)| {
                exact.id != original.id
                    || exact.pitch != original.pitch
                    || exact.melody != original.melody
                    || exact.piano_supported != original.piano_supported
                    || exact.input != Skill::virtual_fingering(exact.pitch)
            })
        {
            return Err(GamePlanError::new(GameIssue::InvalidAssignment));
        }
        skill_mapping(mapping)?;
        if skill.is_some_and(|value| value.offset_ms().to_bits() != timing.offset_ms.to_bits()) {
            return Err(GamePlanError::new(GameIssue::InvalidOffset));
        }
        mapping_aliases(notes, mapping, stop)?;
        let selected = local
            .levels()
            .first()
            .copied()
            .ok_or_else(|| GamePlanError::new(GameIssue::MissingPart))?;
        if local.levels().iter().any(|&level| level != selected)
            || local.owners() != local.fixed(selected)
        {
            return Err(GamePlanError::new(GameIssue::ChangedPlan));
        }
        let baseline = Skill::default();
        for level in Level::ALL {
            human_mapping(notes, local.fixed(level), mapping, stop)?;
            let human: Vec<_> = notes
                .iter()
                .zip(local.fixed(level))
                .filter_map(|(note, owner)| (*owner == Owner::Human).then_some(*note))
                .collect();
            LocalPlan::verify_virtual_skill_part(&human, skill.unwrap_or(&baseline), 100)
                .map_err(|error| GamePlanError::new(GameIssue::Local(error)))?;
        }
        let mut variants = Vec::with_capacity(local.parts().len());
        let mut checked = 0;
        let mut previous_end = None;
        let (mut minimum_human, mut minimum_program) = (0, 0);
        for (phrase, range) in local.parts().iter().enumerate() {
            check(stop)?;
            let part_notes = notes
                .get(range.clone())
                .filter(|notes| !notes.is_empty())
                .ok_or_else(|| GamePlanError::new(GameIssue::InvalidAssignment))?;
            let start = part_notes[0].start_us;
            let end = part_notes.iter().map(|note| note.end_us).max().unwrap();
            if previous_end.is_some_and(|end| start.saturating_sub(end) < 1_200_000) {
                let mut error = GamePlanError::new(GameIssue::UnsafeBoundary);
                error.phrase = Some(phrase);
                error.checked_variants = checked;
                return Err(error);
            }
            previous_end = Some(end);
            let mut parts = Vec::with_capacity(5);
            for level in Level::ALL {
                checked += 1;
                let part = prepare_part(
                    part_notes,
                    &local.fixed(level)[range.clone()],
                    mapping,
                    timing.offset_ms,
                    range.clone(),
                    false,
                    stop,
                )
                .map_err(|mut error| {
                    error.phrase = Some(phrase);
                    error.level = Some(level);
                    error.checked_variants = checked;
                    error
                })?;
                parts.push(part);
            }
            minimum_human += parts.iter().map(|part| part.report.human).min().unwrap();
            minimum_program += parts.iter().map(|part| part.report.program).min().unwrap();
            variants.push(parts.try_into().expect("five canonical variants checked"));
        }
        if minimum_human == 0 || minimum_program == 0 {
            let mut error = GamePlanError::new(GameIssue::MissingPart);
            error.report.human = minimum_human;
            error.report.program = minimum_program;
            error.checked_variants = checked;
            return Err(error);
        }
        check(stop)?;
        Ok(Self {
            source: GameSource {
                notes: notes.to_vec(),
                mapping: *mapping,
                offset_ms: timing.offset_ms,
                measured: skill.map(Skill::identity_bytes),
                speed: Some(100),
            },
            selected,
            commit_ahead_ms: horizon,
            variants,
            minimum_human,
            minimum_program,
        })
    }
}
