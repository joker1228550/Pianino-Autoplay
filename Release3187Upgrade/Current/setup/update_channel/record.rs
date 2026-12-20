//! Bounded inert marker. Parsing it supplies no trust; actual signed metadata
//! and original ZIP are re-inspected before any prepared Plan is reconstructed.
use super::{Context, bad, digest, identity, policy};
use crate::{signed, update_owner::channel::Policy};
use std::io;

pub(super) const LIMIT: u64 = 1536;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Record {
    pub generation: u128,
    pub channel: String,
    pub installation: String,
    pub current: String,
    pub high_water: u64,
    pub automatic: bool,
    pub policy_raw: Option<Vec<u8>>,
    pub release: signed::Verified,
}

fn hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn number(value: &str) -> io::Result<u64> {
    let parsed = value
        .parse::<u64>()
        .map_err(|_| bad("Неверное число сохранённого обновления."))?;
    if parsed == 0 || parsed.to_string() != value {
        return Err(bad("Неверное число сохранённого обновления."));
    }
    Ok(parsed)
}

impl Record {
    pub(super) fn new(
        context: &Context,
        policy: &policy::Snapshot,
        release: &signed::Verified,
        automatic: bool,
        source: &str,
    ) -> io::Result<Self> {
        let selected = context.accepted.selection.as_ref().unwrap();
        let record = Self {
            generation: super::store::nonce()?,
            channel: digest(source.as_bytes())?,
            installation: context.installation()?,
            current: selected.current.package.clone(),
            high_water: selected.high_water,
            automatic,
            policy_raw: policy.raw().map(<[u8]>::to_vec),
            release: release.clone(),
        };
        record.validate()?;
        Ok(record)
    }

    fn validate(&self) -> io::Result<()> {
        identity(&self.release)?;
        let policy = policy::Snapshot::from_raw(self.policy_raw.clone())?;
        if self.generation == 0
            || !hex(&self.channel, 64)
            || !hex(&self.installation, 64)
            || !hex(&self.current, 64)
            || self.high_water == 0
            || self.release.sequence <= self.high_water
            || self.release.package == self.current
            || self.automatic && policy.value().policy() != Policy::Automatic
        {
            return Err(bad(
                "Сохранённое обновление не соответствует установке и режиму.",
            ));
        }
        Ok(())
    }

    pub(super) fn frame(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let policy = self.policy_raw.as_ref().map_or_else(
            || "-".into(),
            |raw| {
                raw.iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>()
            },
        );
        let raw = format!(
            "PNUPSTG1\n{:032x}\n{}\n{}\n{}\n{}\n{}\n{policy}\n{}\n{}\n{}\n{}\n{}\n",
            self.generation,
            self.channel,
            self.installation,
            self.current,
            self.high_water,
            u8::from(self.automatic),
            self.release.sequence,
            self.release.build,
            self.release.length,
            self.release.package,
            self.release.inventory
        )
        .into_bytes();
        if raw.len() as u64 > LIMIT {
            return Err(bad("Слишком большое сохранённое описание."));
        }
        Ok(raw)
    }

    pub(super) fn parse(raw: &[u8]) -> io::Result<Self> {
        if raw.len() as u64 > LIMIT {
            return Err(bad("Слишком большое сохранённое описание."));
        }
        let text = std::str::from_utf8(raw)
            .map_err(|_| bad("Неверная кодировка сохранённого обновления."))?;
        let fields: Vec<_> = text.split('\n').collect();
        let [
            "PNUPSTG1",
            generation,
            channel,
            installation,
            current,
            high_water,
            automatic,
            policy_raw,
            sequence,
            build,
            length,
            package,
            inventory,
            "",
        ] = fields.as_slice()
        else {
            return Err(bad("Неизвестное сохранённое описание обновления."));
        };
        if !hex(generation, 32) {
            return Err(bad("Неверная принадлежность сохранённого обновления."));
        }
        let policy_raw = if *policy_raw == "-" {
            None
        } else {
            if policy_raw.is_empty()
                || policy_raw.len() > 128
                || policy_raw.len() % 2 != 0
                || !hex(policy_raw, policy_raw.len())
            {
                return Err(bad("Неверный сохранённый режим обновления."));
            }
            Some(
                policy_raw
                    .as_bytes()
                    .chunks_exact(2)
                    .map(|pair| {
                        u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16)
                            .map_err(|_| bad("Неверный сохранённый режим обновления."))
                    })
                    .collect::<io::Result<Vec<_>>>()?,
            )
        };
        let value = Self {
            generation: u128::from_str_radix(generation, 16)
                .map_err(|_| bad("Неверная принадлежность сохранённого обновления."))?,
            channel: (*channel).into(),
            installation: (*installation).into(),
            current: (*current).into(),
            high_water: number(high_water)?,
            automatic: match *automatic {
                "0" => false,
                "1" => true,
                _ => return Err(bad("Неизвестный тип получения.")),
            },
            policy_raw,
            release: signed::Verified {
                sequence: number(sequence)?,
                build: (*build).into(),
                length: number(length)?,
                package: (*package).into(),
                inventory: (*inventory).into(),
            },
        };
        value.validate()?;
        Ok(value)
    }

    pub(super) fn matches(&self, context: &Context, source: &str) -> io::Result<bool> {
        let selected = context.accepted.selection.as_ref().unwrap();
        Ok(self.channel == digest(source.as_bytes())?
            && self.installation == context.installation()?
            && self.current == selected.current.package
            && self.high_water == selected.high_water)
    }
}
