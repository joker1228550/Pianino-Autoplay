//! Every candidate edge is prepared before ARM. At runtime only an exact
//! still-future suffix may change; accepted keys and pending releases retain
//! their original deadlines, cursor and physical timing receipts.
use super::*;
use pianino_assist::Level;
use pianino_preview::practice::PreparedGameFixed;

pub(crate) struct AdaptiveSchedule {
    variants: Vec<[Vec<TimedEdge>; 5]>,
    starts: Vec<u64>,
    levels: Vec<Level>,
    ceiling: Level,
    timeline: Timeline,
    maximum_edges: usize,
    scratch: Option<KeyPlan>,
}

fn assist_timing() -> Timing {
    Timing {
        hold_ms: 15,
        key_gap_ms: 12,
        modifier_lead_ms: 8,
        max_notes_per_burst: 128,
        ..Timing::default()
    }
}

impl AdaptiveSchedule {
    pub fn new(
        prepared: &PreparedGameFixed,
        lead_ms: u16,
        stop: &AtomicBool,
    ) -> Result<Self, &'static str> {
        let plan = prepared.adaptive_plan().ok_or(INVALID)?;
        let lead_us = u64::from(lead_ms) * 1000;
        let origin = frames_ceil(lead_us)?;
        if lead_us < plan.required_lead_us() {
            return Err("До начала партии не хватает времени для подготовки Shift.");
        }
        let source_end = prepared
            .source_duration_frames()
            .checked_add(origin)
            .ok_or(INVALID)?;
        let mut maximum_end = source_end;
        let mut maximum_edges = 0;
        let mut variants = Vec::new();
        let mut starts = Vec::new();
        variants
            .try_reserve_exact(plan.phrase_count())
            .map_err(|_| INVALID)?;
        starts
            .try_reserve_exact(plan.phrase_count())
            .map_err(|_| INVALID)?;
        for phrase in 0..plan.phrase_count() {
            check(stop)?;
            let range = plan.phrase(phrase, plan.selected()).ok_or(INVALID)?.range();
            starts.push(frames_ceil(plan.source().notes()[range.start].start_us)?);
            let mut choices = Vec::with_capacity(5);
            for level in Level::ALL {
                let part = plan.phrase(phrase, level).ok_or(INVALID)?;
                let mut events = Vec::new();
                events
                    .try_reserve_exact(part.edges().len())
                    .map_err(|_| INVALID)?;
                for (index, edge) in part.edges().iter().enumerate() {
                    if index % 256 == 0 {
                        check(stop)?;
                    }
                    let us = u64::try_from(i128::from(edge.at_us) + i128::from(lead_us))
                        .map_err(|_| INVALID)?;
                    let event = TimedEdge {
                        frame: frames_ceil(us)?,
                        code: edge.code,
                        down: edge.down,
                    };
                    if level <= plan.selected() {
                        maximum_end = maximum_end.max(event.frame.checked_add(1).ok_or(INVALID)?);
                    }
                    events.push(event);
                }
                choices.push(events);
            }
            maximum_edges += choices[..=plan.selected() as usize]
                .iter()
                .map(Vec::len)
                .max()
                .ok_or(INVALID)?;
            variants.push(choices.try_into().map_err(|_| INVALID)?);
        }
        let timeline = Timeline::midi_only_with_lead_and_tail(
            prepared.source_duration_frames(),
            origin,
            maximum_end - source_end,
        )?;
        check(stop)?;
        let mut prepared = Self {
            levels: vec![plan.selected(); plan.phrase_count()],
            variants,
            starts,
            ceiling: plan.selected(),
            timeline,
            maximum_edges,
            scratch: None,
        };
        prepared.scratch = Some(prepared.assemble(&prepared.levels, stop)?);
        Ok(prepared)
    }

    pub fn maximum_edges(&self) -> usize {
        self.maximum_edges
    }

    pub fn initial(&self, stop: &AtomicBool) -> Result<KeyPlan, &'static str> {
        self.assemble(&self.levels, stop)
    }

    fn assemble(&self, levels: &[Level], stop: &AtomicBool) -> Result<KeyPlan, &'static str> {
        if levels.len() != self.variants.len() || levels.iter().any(|level| *level > self.ceiling) {
            return Err(INVALID);
        }
        let mut events = Vec::new();
        events
            .try_reserve_exact(self.maximum_edges)
            .map_err(|_| INVALID)?;
        let mut masks = Vec::new();
        masks
            .try_reserve_exact(self.maximum_edges / SEEK_BLOCK + 1)
            .map_err(|_| INVALID)?;
        let mut plan = KeyPlan {
            timeline: self.timeline,
            timing: assist_timing(),
            events,
            seek_masks: masks,
        };
        self.populate(&mut plan, levels, stop)?;
        Ok(plan)
    }

    fn populate(
        &self,
        plan: &mut KeyPlan,
        levels: &[Level],
        stop: &AtomicBool,
    ) -> Result<(), &'static str> {
        if levels.len() != self.variants.len()
            || levels.iter().any(|level| *level > self.ceiling)
            || plan.events.capacity() < self.maximum_edges
            || plan.seek_masks.capacity() < self.maximum_edges / SEEK_BLOCK + 1
        {
            return Err(INVALID);
        }
        let events = &mut plan.events;
        let masks = &mut plan.seek_masks;
        events.clear();
        masks.clear();
        masks.push(0);
        let mut held = 0u64;
        let mut previous = 0;
        for (index, level) in levels.iter().enumerate() {
            check(stop)?;
            for event in &self.variants[index][*level as usize] {
                if event.frame < previous || event.frame >= self.timeline.duration() {
                    return Err(INVALID);
                }
                let bit = 1u64 << event.code;
                if (held & bit != 0) == event.down {
                    return Err(INVALID);
                }
                if event.down {
                    held |= bit;
                } else {
                    held &= !bit;
                }
                previous = event.frame;
                events.push(*event);
                if events.len() % SEEK_BLOCK == 0 {
                    masks.push(held);
                }
            }
            if held != 0 {
                return Err(INVALID);
            }
        }
        if events.is_empty() || held != 0 {
            return Err(INVALID);
        }
        Ok(())
    }

    /// This owner is called only after scoring a fresh source watermark.
    /// No mutated live array is accepted as a new musical plan: each level
    /// selects one of the five immutable admitted phrase variants.
    pub fn replacement(
        &mut self,
        levels: &[Level],
        frozen_source_frame: u64,
        stop: &AtomicBool,
    ) -> Result<Option<KeyPlan>, &'static str> {
        if levels.len() != self.levels.len() {
            return Err(INVALID);
        }
        if levels == self.levels {
            return Ok(None);
        }
        let frozen = frozen_source_frame
            .checked_add(self.timeline.midi_start())
            .ok_or(INVALID)?;
        let shift_lead = frames_ceil(8_000)?;
        for (i, (old, new)) in self.levels.iter().zip(levels).enumerate() {
            if old == new {
                continue;
            }
            if *new > self.ceiling {
                return Err(INVALID);
            }
            // Even a Human-only phrase has an immutable visible owner/level.
            // It has no first Program edge from which to infer that boundary.
            if self.starts[i] <= frozen_source_frame {
                return Err("Изменение игровой партии затронуло уже показанную фразу.");
            }
            // A Shift preparation may precede its frozen note by 8 ms. Both
            // old and new variants must still lie beyond that exact bound.
            if [old, new].iter().any(|level| {
                self.variants[i][**level as usize]
                    .first()
                    .is_some_and(|edge| edge.frame.saturating_add(shift_lead) <= frozen)
            }) {
                return Err("Изменение игровой партии затронуло уже показанную фразу.");
            }
        }
        let mut scratch = self.scratch.take().ok_or(INVALID)?;
        self.populate(&mut scratch, levels, stop)?;
        Ok(Some(scratch))
    }

    pub fn commit(&mut self, levels: &[Level], reusable: KeyPlan) {
        self.levels.copy_from_slice(levels);
        self.scratch = Some(reusable);
    }
}

impl Driver {
    pub(crate) fn game_event_due(&self, frame: u64) -> bool {
        self.plan
            .events
            .get(self.next)
            .is_some_and(|event| event.frame <= frame)
    }

    pub(crate) fn replace_future_game_plan(
        &mut self,
        plan: KeyPlan,
        frame: u64,
    ) -> Result<KeyPlan, &'static str> {
        if self.failed
            || self.paused
            || self.restore_notes != 0
            || plan.timeline != self.plan.timeline
            || plan.events.len() < self.next
            || plan.events[..self.next] != self.plan.events[..self.next]
            || !plan
                .events
                .iter()
                .take_while(|event| event.frame <= frame)
                .eq(self
                    .plan
                    .events
                    .iter()
                    .take_while(|event| event.frame <= frame))
            || plan.held_before(self.next) != self.held
        {
            return Err(
                "Нельзя заменить уже исполненную или ожидающую освобождения игровую партию.",
            );
        }
        Ok(std::mem::replace(&mut self.plan, plan))
    }

    /// A fresh native watermark is sampled by the owner before each call.
    /// Exactly one accepted edge can consume it; after ACK the owner must
    /// drain capture, update the scorer and revalidate the future plan again.
    pub(crate) fn advance_game_edge(
        &mut self,
        frame: u64,
        clock: impl Fn() -> u64,
        mut emit: impl FnMut(PhysicalKey, Edge) -> Result<(), String>,
    ) -> Result<bool, String> {
        let result = (|| {
            if self.paused || self.restore_notes != 0 {
                return Err(INVALID.into());
            }
            self.observe_frame(&mut || Ok(frame))?;
            let Some(event) = self.plan.events.get(self.next).copied() else {
                return Ok(false);
            };
            if event.frame > frame {
                return Ok(false);
            }
            self.check_due(event, frame)?;
            if (self.held & (1u64 << event.code) != 0) == event.down {
                return Err(INVALID.into());
            }
            if !self.ready(event, clock()) {
                self.wait_for_restore(frame)?;
                return Ok(false);
            }
            self.deliver(event, &clock, &mut emit)?;
            if event.code == SHIFT {
                self.logical_shift = event.down;
            }
            self.next += 1;
            self.delivered += 1;
            Ok(true)
        })();
        if result.is_err() {
            self.failed = true;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_preview::practice::Session;

    #[test]
    fn visible_human_only_phrase_keeps_its_level_when_neither_variant_has_program_edges() {
        let mut song = pianino_midi::parse(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/p09/assist-adaptive-exercise.mid"
        )))
        .unwrap();
        song.notes
            .retain(|note| note.start_us >= 10_000_000 || note.pitch == 60);
        for (index, note) in song.notes.iter_mut().take(12).enumerate() {
            let tick = 1000 + index as u64 * 600;
            note.start_tick = tick;
            note.end_tick = tick + 100;
            note.start_us = tick * 1000;
            note.end_us = (tick + 100) * 1000;
        }
        let session = Session::new_virtual_adaptive(&song, "expert", 100, None).unwrap();
        let prepared = session
            .prepare_game_adaptive_virtual(
                &song,
                &crate::keys::Mapping::Virtual.preparation(),
                (0., 0),
                &AtomicBool::new(false),
            )
            .unwrap();
        let mut schedule = AdaptiveSchedule::new(&prepared, 400, &AtomicBool::new(false)).unwrap();
        assert!(schedule.variants[0][Level::Expert as usize].is_empty());
        assert!(schedule.variants[0][Level::Hard as usize].is_empty());
        let before = schedule.levels.clone();
        let mut changed = before.clone();
        changed[0] = Level::Hard;
        assert!(
            schedule
                .replacement(&changed, u64::from(RATE) * 17 / 4, &AtomicBool::new(false))
                .is_err()
        );
        assert_eq!(schedule.levels, before);
        assert!(schedule.scratch.is_some());
    }
}
