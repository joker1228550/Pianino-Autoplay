//! The selected take's provenance, held independently of live preferences.
//! Its byte layout stays identical to the existing PNREVIEW1 Context digest.
use super::{ReviewContext, Training, keys};

#[derive(Clone)]
pub(crate) struct ReviewBinding {
    source: [u8; 32],
    project: [u8; 32],
    layout: keys::Mapping,
    timing: (i64, u64),
    skill: Option<Vec<u8>>,
}

impl ReviewBinding {
    pub(super) fn current(training: &Training) -> Self {
        Self {
            source: training.source,
            project: training.review_project.unwrap_or([0; 32]),
            layout: training.layout,
            timing: training.timing,
            skill: training.skill.as_ref().map(|skill| skill.identity_bytes()),
        }
    }

    pub(super) fn capture(training: &Training) -> Option<Self> {
        training
            .review_project
            .filter(|_| training.source != [0; 32])
            .map(|_| {
                let mut binding = Self::current(training);
                let (layout, skill) = training.take_input();
                binding.layout = layout;
                binding.skill = skill.map(|skill| skill.identity_bytes());
                binding
            })
    }

    /// Only the owner can update this before Session's first scoring frame.
    /// Project, mapping and skill always remain those selected for the take.
    pub(super) fn calibrate(&mut self, timing: (i64, u64)) {
        self.timing = timing;
    }

    pub(super) fn context(&self) -> ReviewContext {
        let mut input = b"Pianino.AttemptInput.v1\0".to_vec();
        input.push(match self.layout {
            keys::Mapping::Studio => 0,
            keys::Mapping::Virtual => 1,
        });
        for key in self.layout.record_keys() {
            input.push(u8::from(key.is_some()));
            if let Some((code, modifier, position)) = key {
                input.extend(code.to_le_bytes());
                input.extend(modifier.to_le_bytes());
                input.extend(position.to_le_bytes());
            }
        }
        input.extend(self.timing.0.to_le_bytes());
        input.extend(self.timing.1.to_le_bytes());
        input.push(u8::from(self.skill.is_some()));
        if let Some(skill) = &self.skill {
            input.extend((skill.len() as u32).to_le_bytes());
            input.extend(skill);
        }
        ReviewContext {
            source_digest: self.source,
            project_digest: self.project,
            input_digest: pianino_midi::project_file::sha256(&input),
        }
    }
}
