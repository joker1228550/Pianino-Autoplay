//! Explicit, immutable decoder settings. Old callers use `BasicPitch::default`
//! and retain their exact numerical path. New jobs choose an engine explicitly;
//! the default for a new job is Dettato. Dettato's pinned model configuration is
//! deliberately not replaced by Basic Pitch thresholds.

const BAD: &str = "Проверьте параметры: пороги 0,05–0,95; длина ноты 20–1000 мс; MIDI 21–108; предел потоков 1–8.";

/// Keep the original double-precision threshold. NumPy's vector comparison
/// casts it to f32, while its Python heap compares f64; those differ at 0.3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probability(u64);

impl Probability {
    pub fn new(value: f64) -> Result<Self, &'static str> {
        if !value.is_finite() || !(0.05..=0.95).contains(&value) {
            return Err(BAD);
        }
        Ok(Self(value.to_bits()))
    }

    pub fn value(self) -> f64 {
        f64::from_bits(self.0)
    }

    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let text = text.trim();
        if text.is_empty() || text.len() > 32 || text.contains(',') && text.contains('.') {
            return Err(BAD);
        }
        Self::new(text.replace(',', ".").parse().map_err(|_| BAD)?)
    }

    fn wire(text: &str) -> Result<Self, &'static str> {
        if text.len() != 16
            || !text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(BAD);
        }
        let bits = u64::from_str_radix(text, 16).map_err(|_| BAD)?;
        Self::new(f64::from_bits(bits))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Milliseconds(u64);

impl Milliseconds {
    pub fn new(value: f64) -> Result<Self, &'static str> {
        if !value.is_finite() || !(20.0..=1000.0).contains(&value) {
            return Err(BAD);
        }
        Ok(Self(value.to_bits()))
    }

    pub fn value(self) -> f64 {
        f64::from_bits(self.0)
    }

    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let text = text.trim();
        if text.is_empty() || text.len() > 32 || text.contains(',') && text.contains('.') {
            return Err(BAD);
        }
        Self::new(text.replace(',', ".").parse().map_err(|_| BAD)?)
    }

    fn wire(text: &str) -> Result<Self, &'static str> {
        if text.len() != 16
            || !text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(BAD);
        }
        Self::new(f64::from_bits(
            u64::from_str_radix(text, 16).map_err(|_| BAD)?,
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BasicPitch {
    pub onset: Probability,
    pub frame: Probability,
    pub minimum_ms: Milliseconds,
    pub midi_min: u8,
    pub midi_max: u8,
    pub infer_onsets: bool,
    pub melodia: bool,
    pub suppress_quiet_tail: bool,
    pub threads: u8,
}

impl Default for BasicPitch {
    fn default() -> Self {
        Self {
            onset: Probability(0.5f64.to_bits()),
            frame: Probability(0.3f64.to_bits()),
            minimum_ms: Milliseconds(80.0f64.to_bits()),
            midi_min: 21,
            midi_max: 108,
            infer_onsets: true,
            melodia: true,
            suppress_quiet_tail: true,
            threads: 2,
        }
    }
}

impl BasicPitch {
    pub fn validate(self) -> Result<Self, &'static str> {
        Probability::new(self.onset.value())?;
        Probability::new(self.frame.value())?;
        Milliseconds::new(self.minimum_ms.value())?;
        if !(21..=108).contains(&self.midi_min)
            || !(self.midi_min..=108).contains(&self.midi_max)
            || !(1..=8).contains(&self.threads)
        {
            return Err(BAD);
        }
        Ok(self)
    }

    pub fn minimum_frames(self) -> usize {
        // Preserve Python's operation order and half-to-even rounding.
        (self.minimum_ms.value() * 22050. / 1000. / 256.).round_ties_even() as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dettato {
    pub suppress_quiet_tail: bool,
    pub threads: u8,
}

impl Default for Dettato {
    fn default() -> Self {
        Self {
            suppress_quiet_tail: true,
            threads: 2,
        }
    }
}

/// The engine is part of the settings identity, never a fallback after error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Options {
    BasicPitch(BasicPitch),
    Dettato(Dettato),
}

impl Default for Options {
    fn default() -> Self {
        Self::Dettato(Dettato::default())
    }
}

impl Options {
    pub fn engine(self) -> &'static str {
        match self {
            Self::BasicPitch(_) => "basic-pitch",
            Self::Dettato(_) => "dettato-native",
        }
    }

    pub fn for_engine(engine: &str) -> Result<Self, &'static str> {
        match engine {
            "basic-pitch" => Ok(Self::BasicPitch(BasicPitch::default())),
            "dettato-native" => Ok(Self::default()),
            _ => Err("Неизвестный движок распознавания."),
        }
    }

    /// Missing AnalysisEngine in an old job has the historical BP meaning.
    pub fn legacy_engine(engine: Option<&str>) -> Result<Self, &'static str> {
        Self::for_engine(engine.unwrap_or("basic-pitch"))
    }

    pub fn validate(self) -> Result<Self, &'static str> {
        match self {
            Self::BasicPitch(value) => {
                value.validate()?;
            }
            Self::Dettato(value) if !(1..=8).contains(&value.threads) => return Err(BAD),
            _ => (),
        }
        Ok(self)
    }

    /// One bounded canonical argument also stored verbatim in JOB-4. Binary64
    /// bits avoid locale, decimal reformatting and silent rounding on restart.
    pub fn encode(self) -> String {
        match self {
            Self::BasicPitch(value) => format!(
                "PNRO1:basic-pitch:{:016x}:{:016x}:{:016x}:{}:{}:{}:{}:{}:{}",
                value.onset.0,
                value.frame.0,
                value.minimum_ms.0,
                value.midi_min,
                value.midi_max,
                u8::from(value.infer_onsets),
                u8::from(value.melodia),
                u8::from(value.suppress_quiet_tail),
                value.threads
            ),
            Self::Dettato(value) => format!(
                "PNRO1:dettato-native:pinned-config:{}:{}",
                u8::from(value.suppress_quiet_tail),
                value.threads
            ),
        }
    }

    pub fn decode(raw: &str) -> Result<Self, &'static str> {
        if raw.len() > 256 || !raw.is_ascii() {
            return Err(BAD);
        }
        let fields: Vec<_> = raw.split(':').collect();
        let value = match fields.as_slice() {
            ["PNRO1", "dettato-native", "pinned-config", tail, threads] => Self::Dettato(Dettato {
                suppress_quiet_tail: flag(tail)?,
                threads: threads.parse().map_err(|_| BAD)?,
            }),
            [
                "PNRO1",
                "basic-pitch",
                onset,
                frame,
                minimum,
                low,
                high,
                infer,
                melodia,
                tail,
                threads,
            ] => Self::BasicPitch(BasicPitch {
                onset: Probability::wire(onset)?,
                frame: Probability::wire(frame)?,
                minimum_ms: Milliseconds::wire(minimum)?,
                midi_min: low.parse().map_err(|_| BAD)?,
                midi_max: high.parse().map_err(|_| BAD)?,
                infer_onsets: flag(infer)?,
                melodia: flag(melodia)?,
                suppress_quiet_tail: flag(tail)?,
                threads: threads.parse().map_err(|_| BAD)?,
            }),
            _ => return Err(BAD),
        };
        value.validate()?;
        if value.encode() != raw {
            return Err(BAD);
        }
        Ok(value)
    }

    pub fn label(self) -> String {
        match self {
            Self::Dettato(p) => format!(
                "Dettato · пороги закреплённых моделей · тихий хвост {} · до {} потоков",
                yes(p.suppress_quiet_tail),
                p.threads
            ),
            Self::BasicPitch(p) => format!(
                "Basic Pitch · атака {} · удержание {} · от {} мс · MIDI {}–{} · новые атаки {} · мелодия {} · тихий хвост {} · до {} потоков",
                p.onset.value(),
                p.frame.value(),
                p.minimum_ms.value(),
                p.midi_min,
                p.midi_max,
                yes(p.infer_onsets),
                yes(p.melodia),
                yes(p.suppress_quiet_tail),
                p.threads
            ),
        }
    }
}

fn flag(value: &str) -> Result<bool, &'static str> {
    match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(BAD),
    }
}

fn yes(value: bool) -> &'static str {
    if value { "вкл." } else { "выкл." }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_engine_and_missing_historical_engine_have_distinct_defaults() {
        assert_eq!(Options::default(), Options::Dettato(Dettato::default()));
        assert_eq!(
            Options::legacy_engine(None).unwrap(),
            Options::BasicPitch(BasicPitch::default())
        );
        assert!(Options::legacy_engine(Some("unknown")).is_err());
        let p = BasicPitch::default();
        assert_eq!(
            (p.onset.value(), p.frame.value(), p.minimum_frames()),
            (0.5, 0.3, 7)
        );
        assert_eq!(
            (
                p.midi_min,
                p.midi_max,
                p.infer_onsets,
                p.melodia,
                p.suppress_quiet_tail
            ),
            (21, 108, true, true, true)
        );
        assert!(f64::from(p.frame.value() as f32) > p.frame.value());
    }

    #[test]
    fn canonical_options_roundtrip_and_unknown_or_ambiguous_values_refuse() {
        for option in [
            Options::default(),
            Options::BasicPitch(BasicPitch::default()),
        ] {
            assert_eq!(Options::decode(&option.encode()).unwrap(), option);
        }
        let original = Options::BasicPitch(BasicPitch::default()).encode();
        for bad in [
            original.replace("PNRO1", "PNRO2"),
            original.clone() + ":extra",
            original.replace("4054000000000000", "4033000000000000"),
            original.replace("4054000000000000", "408f480000000000"),
            original.replace(":21:108:", ":20:108:"),
            original.replace(":21:108:", ":90:89:"),
            original.replace("3fe0000000000000", "7ff8000000000000"),
            original.replace("3fe0000000000000", "8000000000000000"),
            original.replace("3fd3333333333333", "3ff0000000000001"),
            original.clone() + "\n",
            original + ":3",
        ] {
            assert!(Options::decode(&bad).is_err(), "{bad}");
        }
        for bad in ["NaN", "inf", "-0", "1.0000001", "-0.1", "0,5.0", ""] {
            assert!(Probability::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(
            Probability::parse("0,3").unwrap(),
            BasicPitch::default().frame
        );
    }
}
