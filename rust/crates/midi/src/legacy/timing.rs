//! Document-owned legacy timing. Raw pause keys precede whitespace and note
//! aliases; mappings and single-key hold retain the historical compiler rules.
use super::text;
use crate::{Project, notation};

mod codec;
#[cfg(test)]
mod tests;

pub(crate) use codec::{MAX_BYTES, decode, encode};
pub const MAX_DELAY: u32 = 3_600_000;
pub const STANDARD_PAUSES: [char; 3] = [';', ':', ','];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pause {
    pub character: char,
    pub milliseconds: u32,
    /// Explicit user changes survive later automatic timing suggestions.
    pub manual: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    pub normal_ms: u32,
    pub fast_ms: u32,
    pub hold_ms: u32,
    /// Strictly increasing raw UTF-16 characters, never note-normalized.
    pub delays: Vec<Pause>,
    /// Strictly increasing, normalized source characters.
    pub mappings: Vec<(char, char)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditableText {
    pub text: String,
    pub rules: Rules,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Slower,
    Faster,
}

impl Direction {
    fn factor(self) -> f64 {
        match self {
            Self::Slower => 1.1,
            Self::Faster => 1.0 / 1.1,
        }
    }

    fn decimal(self, value: u32) -> u32 {
        // C# converts these two double constants to decimal before multiplying
        // Normal/Fast: 1.1m and 0.909090909090909m. Work in integer units so
        // ties-to-even are independent of the host floating-point execution.
        let (numerator, denominator): (u128, u128) = match self {
            Self::Slower => (11, 10),
            Self::Faster => (909_090_909_090_909, 1_000_000_000_000_000),
        };
        let scaled = u128::from(value) * numerator;
        let q = scaled / denominator;
        let r = scaled % denominator;
        let up = r * 2 > denominator || (r * 2 == denominator && q % 2 == 1);
        (q + u128::from(up)).clamp(1, u128::from(MAX_DELAY)) as u32
    }
}

impl Rules {
    pub(super) fn from_legacy(
        normal_ms: u32,
        fast_ms: u32,
        hold_ms: u32,
        delays: &[(char, u32)],
        mappings: &[(char, char)],
    ) -> Result<Self, String> {
        text::validate(delays, mappings)?;
        let mut delays: Vec<_> = delays
            .iter()
            .map(|&(character, milliseconds)| Pause {
                character,
                milliseconds,
                manual: false,
            })
            .collect();
        delays.sort_by_key(|p| p.character);
        let mut mappings: Vec<_> = mappings
            .iter()
            .map(|&(from, to)| (text::normalize(from), text::normalize(to)))
            .collect();
        mappings.sort_by_key(|&(from, _)| from);
        let rules = Self {
            normal_ms,
            fast_ms,
            hold_ms,
            delays,
            mappings,
        };
        rules.validate()?;
        Ok(rules)
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(1..=MAX_DELAY).contains(&self.normal_ms)
            || !(1..=MAX_DELAY).contains(&self.fast_ms)
            || !(1..=10_000).contains(&self.hold_ms)
        {
            return Err("Обычный и быстрый шаг: 1–3 600 000 мс; удержание: 1–10 000 мс".into());
        }
        if self
            .delays
            .windows(2)
            .any(|p| p[0].character >= p[1].character)
            || self.mappings.windows(2).any(|p| p[0].0 >= p[1].0)
            || self
                .mappings
                .iter()
                .any(|&(a, b)| text::normalize(a) != a || text::normalize(b) != b)
        {
            return Err("Таблица пауз и замен должна быть упорядочена без повторов".into());
        }
        text::validate(&self.delay_pairs(), &self.mappings)
    }

    fn delay_pairs(&self) -> Vec<(char, u32)> {
        self.delays
            .iter()
            .map(|p| (p.character, p.milliseconds))
            .collect()
    }

    /// A single explicit command updates Normal/Fast and optionally the three
    /// existing conventional pauses. Manual markers never exempt a user nudge.
    pub fn nudge(&mut self, direction: Direction, include_pauses: bool) -> Result<bool, String> {
        self.validate()?;
        let normal = direction.decimal(self.normal_ms);
        let fast = direction.decimal(self.fast_ms);
        let changed = normal != self.normal_ms || fast != self.fast_ms;
        self.normal_ms = normal;
        self.fast_ms = fast;
        Ok((include_pauses && self.nudge_existing_pauses(direction)) || changed)
    }

    pub fn nudge_pauses(&mut self, direction: Direction) -> Result<bool, String> {
        self.validate()?;
        Ok(self.nudge_existing_pauses(direction))
    }

    fn nudge_existing_pauses(&mut self, direction: Direction) -> bool {
        let mut changed = false;
        for pause in &mut self.delays {
            if STANDARD_PAUSES.contains(&pause.character) {
                // This is deliberately binary64, matching the old custom-delay
                // path. In particular 55 * 1.1 rounds to 61, not decimal 60.
                let next = (f64::from(pause.milliseconds) * direction.factor())
                    .round_ties_even()
                    .clamp(0., f64::from(MAX_DELAY)) as u32;
                changed |= next != pause.milliseconds || !pause.manual;
                pause.milliseconds = next;
                pause.manual = true;
            }
        }
        changed
    }

    pub fn set_pause(&mut self, character: char, milliseconds: u32) -> Result<bool, String> {
        self.validate()?;
        text::validate(&[(character, milliseconds)], &[])?;
        match self
            .delays
            .binary_search_by_key(&character, |p| p.character)
        {
            Ok(i) => {
                let pause = &mut self.delays[i];
                let changed = pause.milliseconds != milliseconds || !pause.manual;
                pause.milliseconds = milliseconds;
                pause.manual = true;
                Ok(changed)
            }
            Err(i) => {
                if self.delays.len() >= 65_536 {
                    return Err("Слишком много задержек".into());
                }
                self.delays.insert(
                    i,
                    Pause {
                        character,
                        milliseconds,
                        manual: true,
                    },
                );
                Ok(true)
            }
        }
    }

    pub fn remove_pause(&mut self, character: char) -> bool {
        if let Some(i) = self.delays.iter().position(|p| p.character == character) {
            self.delays.remove(i);
            true
        } else {
            false
        }
    }

    pub fn clear_pauses(&mut self) -> bool {
        let changed = !self.delays.is_empty();
        self.delays.clear();
        changed
    }

    /// Recommendations are only eligible for a new non-exact text import.
    /// Deletion removes the manual protection, allowing a later recommendation.
    pub fn suggest_pause(
        &mut self,
        character: char,
        milliseconds: Option<u32>,
        exact: bool,
        append: bool,
        has_previous: bool,
    ) -> Result<bool, String> {
        self.validate()?;
        if exact || (append && has_previous) {
            return Ok(false);
        }
        let Some(milliseconds) = milliseconds else {
            return Ok(false);
        };
        if !STANDARD_PAUSES.contains(&character) {
            return Err("Автоматические рекомендации доступны только для ; : ,".into());
        }
        let index = self
            .delays
            .binary_search_by_key(&character, |p| p.character);
        if index.as_ref().is_ok_and(|&i| self.delays[i].manual) {
            return Ok(false);
        }
        text::validate(&[(character, milliseconds)], &[])?;
        match index {
            Ok(i) => {
                let changed = self.delays[i].milliseconds != milliseconds;
                self.delays[i].milliseconds = milliseconds;
                Ok(changed)
            }
            Err(i) => {
                if self.delays.len() >= 65_536 {
                    return Err("Слишком много задержек".into());
                }
                self.delays.insert(
                    i,
                    Pause {
                        character,
                        milliseconds,
                        manual: false,
                    },
                );
                Ok(true)
            }
        }
    }

    pub fn compile(&self, notation: &str) -> Result<Project, notation::Issue> {
        let fail = |message: String| notation::Issue {
            start: 0,
            end: 0,
            message,
        };
        if notation.len() > notation::MAX_BYTES {
            return Err(fail(
                "Текст превышает 2 000 000 байт UTF-8 для редактора".into(),
            ));
        }
        self.validate().map_err(fail)?;
        let parsed = text::compile_diagnostic(
            "3.1",
            notation,
            self.normal_ms,
            self.fast_ms,
            self.hold_ms,
            &self.delay_pairs(),
            &self.mappings,
        )
        .map_err(|error| error.issue(notation))?;
        notation::legacy_performance(&parsed).map_err(|message| fail(message.into()))
    }
}
