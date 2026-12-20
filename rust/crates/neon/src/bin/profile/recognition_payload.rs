//! Two immutable representations of one recognized attempt. The complete
//! transcription remains the origin; a piano projection never replaces it.
use super::*;

pub(super) const TRANSCRIPTION: &str = "transcription.mid";
pub(super) const STUDIO_MIDI: &str = "studio.mid";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StudioMode {
    Original,
    Projection,
    Drums,
    // A V1 archive never claimed to contain the writer's projection.
    LegacyProjection,
}
impl StudioMode {
    pub(super) fn text(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Projection => "projection",
            Self::Drums => "unavailable-drums",
            Self::LegacyProjection => "unavailable-legacy-projection",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "original" => Ok(Self::Original),
            "projection" => Ok(Self::Projection),
            "unavailable-drums" => Ok(Self::Drums),
            _ => Err(BAD.into()),
        }
    }

    pub(super) fn filename(self) -> Result<&'static str> {
        match self {
            Self::Original => Ok(TRANSCRIPTION),
            Self::Projection => Ok(STUDIO_MIDI),
            Self::Drums => Err("В результате только ударные. Полный MIDI доступен для экспорта; партии для клавиш нет.".into()),
            Self::LegacyProjection => Err("Прежний многопортовый результат не содержит проекцию для Студии. Полный MIDI доступен для экспорта.".into()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Studio {
    pub(super) mode: StudioMode,
    pub(super) melodic: u64,
    pub(super) merged: u64,
    pub(super) notes: u64,
    pub(super) size: u64,
    pub(super) result: Digest,
}

impl Studio {
    fn unavailable(mode: StudioMode, melodic: u64) -> Self {
        Self {
            mode,
            melodic,
            merged: 0,
            notes: 0,
            size: 0,
            result: [0; 32],
        }
    }

    pub(super) fn original(outcome: &Outcome, melodic: u64) -> Self {
        Self {
            mode: StudioMode::Original,
            melodic,
            merged: 0,
            notes: outcome.notes,
            size: outcome.size,
            result: outcome.result,
        }
    }

    pub(super) fn from_writer(output: &writer::Dettato, outcome: &Outcome) -> Result<Self> {
        let melodic = output.melodic_notes as u64;
        Ok(if let Some(bytes) = &output.studio {
            Self {
                mode: StudioMode::Projection,
                melodic,
                merged: output.merged_unisons as u64,
                notes: pianino_midi::parse(bytes).map_err(|_| BAD)?.notes.len() as u64,
                size: bytes.len() as u64,
                result: sha256(bytes),
            }
        } else if melodic == 0 {
            Self::unavailable(StudioMode::Drums, 0)
        } else {
            Self::original(outcome, melodic)
        })
    }

    pub(super) fn encode(self) -> String {
        format!(
            "studio.mode={}\nmelodic.notes={}\nstudio.merged-unisons={}\nstudio.notes={}\nstudio.bytes={}\nstudio.sha256={}\n",
            self.mode.text(),
            self.melodic,
            self.merged,
            self.notes,
            self.size,
            hex(&self.result)
        )
    }

    pub(super) fn decode<'a>(lines: &mut impl Iterator<Item = &'a str>) -> Result<Self> {
        let limit = EngineKind::Dettato.note_limit();
        Ok(Self {
            mode: StudioMode::parse(field(lines, "studio.mode=")?)?,
            melodic: number(field(lines, "melodic.notes=")?, limit)?,
            merged: number(field(lines, "studio.merged-unisons=")?, limit)?,
            notes: number(field(lines, "studio.notes=")?, limit)?,
            size: number(field(lines, "studio.bytes=")?, MAX_MIDI)?,
            result: revision_check::hash(field(lines, "studio.sha256=")?)?,
        })
    }

    pub(super) fn valid(self, full: &Outcome) -> bool {
        if full.phase != Phase::Ready || self.melodic > full.notes {
            return false;
        }
        match self.mode {
            StudioMode::Original => self.melodic > 0 && self == Self::original(full, self.melodic),
            StudioMode::Projection => {
                self.melodic > 0
                    && self.merged < self.melodic
                    && self.notes == self.melodic - self.merged
                    && self.size > 0
                    && self.size <= MAX_MIDI
                    && self.result != [0; 32]
                    && self.result != full.result
            }
            StudioMode::Drums => self == Self::unavailable(StudioMode::Drums, 0),
            StudioMode::LegacyProjection => false,
        }
    }
}

pub(super) struct ResultFiles {
    pub(super) transcription: Vec<u8>,
    pub(super) projection: Option<Vec<u8>>,
    pub(super) studio: Studio,
}

impl ResultFiles {
    pub(super) fn verify(
        outcome: &Outcome,
        transcription: Vec<u8>,
        projection: Option<Vec<u8>>,
    ) -> Result<Self> {
        if outcome.phase != Phase::Ready
            || transcription.len() as u64 != outcome.size
            || sha256(&transcription) != outcome.result
        {
            return Err(BAD.into());
        }
        let full = pianino_midi::parse(&transcription).map_err(|_| BAD)?;
        if full.notes.len() as u64 != outcome.notes {
            return Err(BAD.into());
        }
        let melodic = full.notes.iter().filter(|note| note.channel != 9).count() as u64;
        let multiport = full.notes.iter().any(|note| note.port != 0);
        let studio = if let Some(studio) = outcome.studio {
            if !studio.valid(outcome) || studio.melodic != melodic {
                return Err(BAD.into());
            }
            match studio.mode {
                StudioMode::Projection => {
                    let bytes = projection.as_ref().ok_or(BAD)?;
                    if !multiport
                        || bytes.len() as u64 != studio.size
                        || sha256(bytes) != studio.result
                    {
                        return Err(BAD.into());
                    }
                    let piano = pianino_midi::parse(bytes).map_err(|_| BAD)?;
                    if piano.notes.len() as u64 != studio.notes
                        || piano.ppq != full.ppq
                        || piano.duration_ticks != full.duration_ticks
                        || !piano.tempo_map.changes().eq(full.tempo_map.changes())
                        || piano
                            .notes
                            .iter()
                            .any(|note| note.port != 0 || note.channel != 0)
                    {
                        return Err(BAD.into());
                    }
                }
                StudioMode::Original if !multiport && projection.is_none() => {}
                StudioMode::Drums if projection.is_none() => {}
                _ => return Err(BAD.into()),
            }
            studio
        } else {
            if projection.is_some() {
                return Err(BAD.into());
            }
            if melodic == 0 {
                Studio::unavailable(StudioMode::Drums, 0)
            } else if multiport {
                Studio::unavailable(StudioMode::LegacyProjection, melodic)
            } else {
                Studio::original(outcome, melodic)
            }
        };
        Ok(Self {
            transcription,
            projection,
            studio,
        })
    }

    pub(super) fn read(outcome: &Outcome, path: &Path) -> Result<Self> {
        let transcription = read(&path.join(TRANSCRIPTION), MAX_MIDI)?;
        let projection = if outcome
            .studio
            .is_some_and(|s| s.mode == StudioMode::Projection)
        {
            Some(read(&path.join(STUDIO_MIDI), MAX_MIDI)?)
        } else {
            if state(&path.join(STUDIO_MIDI)) != State::Missing {
                return Err(BAD.into());
            }
            None
        };
        Self::verify(outcome, transcription, projection)
    }

    pub(super) fn selected(&self) -> Result<(&'static str, &[u8])> {
        let name = self.studio.mode.filename()?;
        let bytes = if name == STUDIO_MIDI {
            self.projection.as_deref().ok_or(BAD)?
        } else {
            &self.transcription
        };
        Ok((name, bytes))
    }
}
