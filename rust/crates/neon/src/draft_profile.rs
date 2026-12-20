//! Canonical, path-free contracts for an explicitly selected archive batch.
//! A proposal identifies immutable inputs. A session receipt additionally
//! identifies the initial copy, without claiming that later edits are equal
//! to that copy. Neither contract contains a command or a filesystem path.
use pianino_midi::project_file::{sha256, writing};
use std::{collections::BTreeSet, fmt::Write};

pub const MAX_ARCHIVES: usize = 8;
pub const MAX_PROJECTS: usize = 32;
pub const MAX_SELECTED_BYTES: u64 = 128 * 1024 * 1024;
pub const REPORT_LIMIT: usize = 16 * 1024;
const PLAN: &str = "PIANINO-DRAFT-PROFILE-PLAN-1\n";
const SESSION: &str = "PIANINO-DRAFT-PROFILE-1\n";
const BAD: &str = "Пакет проектов не подтверждён. Повторите просмотр плана.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub archive: [u8; 32],
    pub origin: String,
    pub member: String,
    pub bytes: u64,
    pub project: [u8; 32],
}

impl Selection {
    pub fn label(&self) -> String {
        let origin = if self.origin == "previous" {
            "Прежний черновик".to_owned()
        } else {
            let mut parts = self.origin.split(':');
            let _ = parts.next();
            let kind = match parts.next() {
                Some("primary") => "основной индекс",
                _ => "резервный индекс",
            };
            format!("Версия {} · {kind}", parts.next().unwrap_or("?"))
        };
        format!(
            "{origin} · {}",
            member_label(&self.member).unwrap_or("проект")
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub base_plan: [u8; 32],
    pub revision: [u8; 32],
    pub selections: Vec<Selection>,
}

impl Plan {
    pub fn archive_count(&self) -> usize {
        self.selections
            .iter()
            .map(|s| s.archive)
            .collect::<BTreeSet<_>>()
            .len()
    }

    pub fn total_bytes(&self) -> u64 {
        self.selections.iter().map(|s| s.bytes).sum()
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        if self.base_plan == [0; 32]
            || self.revision == [0; 32]
            || self.selections.is_empty()
            || self.selections.len() > MAX_PROJECTS
            || self.archive_count() > MAX_ARCHIVES
        {
            return Err(BAD.into());
        }
        let mut selected = BTreeSet::new();
        let mut origins = std::collections::BTreeMap::new();
        let mut total = 0u64;
        let mut output = format!(
            "{PLAN}base.plan={}\nbase.revision={}\n",
            hex(&self.base_plan),
            hex(&self.revision)
        );
        for (index, selection) in self.selections.iter().enumerate() {
            total = total.checked_add(selection.bytes).ok_or(BAD)?;
            if selection.archive == [0; 32]
                || selection.project == [0; 32]
                || selection.bytes == 0
                || selection.bytes > writing::MAX_BYTES as u64
                || total > MAX_SELECTED_BYTES
                || member_label(&selection.member).is_none()
                || !valid_origin(&selection.origin)
                || !selected.insert((selection.archive, selection.member.as_str()))
                || origins
                    .insert(selection.archive, selection.origin.as_str())
                    .is_some_and(|origin| origin != selection.origin)
            {
                return Err(BAD.into());
            }
            writeln!(
                output,
                "selection={:02};{};{};{};{};{}",
                index + 1,
                hex(&selection.archive),
                selection.origin,
                selection.member,
                selection.bytes,
                hex(&selection.project)
            )
            .unwrap();
        }
        output.push_str("startup=empty-studio\nactivation=explicit\nscope=new-profile\n");
        if output.len() > REPORT_LIMIT {
            return Err(BAD.into());
        }
        Ok(output.into_bytes())
    }

    pub fn parse_report(report: &str) -> Result<Self, String> {
        if report.len() > REPORT_LIMIT {
            return Err(BAD.into());
        }
        let mut lines = report.strip_prefix(PLAN).ok_or(BAD)?.split_terminator('\n');
        let base_plan = hash(field(lines.next(), "base.plan=")?)?;
        let revision = hash(field(lines.next(), "base.revision=")?)?;
        let mut selections = Vec::new();
        for line in lines.by_ref() {
            if line == "startup=empty-studio" {
                break;
            }
            if selections.len() == MAX_PROJECTS {
                return Err(BAD.into());
            }
            let mut fields = line.strip_prefix("selection=").ok_or(BAD)?.split(';');
            let ordinal = fields.next().ok_or(BAD)?;
            if ordinal != format!("{:02}", selections.len() + 1) {
                return Err(BAD.into());
            }
            let selection = Selection {
                archive: hash(fields.next().ok_or(BAD)?)?,
                origin: fields.next().ok_or(BAD)?.into(),
                member: fields.next().ok_or(BAD)?.into(),
                bytes: number(fields.next().ok_or(BAD)?, MAX_SELECTED_BYTES)?,
                project: hash(fields.next().ok_or(BAD)?)?,
            };
            if fields.next().is_some() {
                return Err(BAD.into());
            }
            selections.push(selection);
        }
        let plan = Self {
            base_plan,
            revision,
            selections,
        };
        if plan.encode()? != report.as_bytes() {
            return Err(BAD.into());
        }
        Ok(plan)
    }

    pub fn digest(&self) -> String {
        // Parsed or constructed plans must be validated before use. Invalid
        // caller-created values cannot masquerade as a confirmed proposal.
        self.encode()
            .map(|bytes| hex(&sha256(&bytes)))
            .unwrap_or_default()
    }

    pub fn applied_manifest(&self, native: [u8; 32]) -> Result<Vec<u8>, String> {
        let proposal = self.encode()?;
        let mut receipt = format!(
            "PIANINO-APPLIED-DRAFT-PROFILE-1\nnative.sha256={}\nplan.sha256={}\n",
            hex(&native),
            hex(&sha256(&proposal))
        );
        for selection in &self.selections {
            writeln!(
                receipt,
                "manual={};{};{}",
                hex(&selection.archive),
                selection.member,
                hex(&selection.project)
            )
            .unwrap();
        }
        receipt.push_str("startup=empty-studio\nactivation=none\nscope=initial-copy-only\n");
        Ok(receipt.into_bytes())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionReceipt {
    pub plan: Plan,
    pub native: [u8; 32],
    pub applied: [u8; 32],
}

impl SessionReceipt {
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        if self.native == [0; 32]
            || self.applied != sha256(&self.plan.applied_manifest(self.native)?)
        {
            return Err(BAD.into());
        }
        let plan = self.plan.encode()?;
        let mut bytes = format!(
            "{SESSION}plan.bytes={}\nplan.sha256={}\nnative.sha256={}\napplied.sha256={}\nprofile=PianinoStudio/NeonPreview\nstartup=empty-studio\nactivation=explicit\nscope=mutable-profile\n",
            plan.len(), hex(&sha256(&plan)), hex(&self.native), hex(&self.applied)
        ).into_bytes();
        bytes.extend(plan);
        if bytes.len() > REPORT_LIMIT {
            return Err(BAD.into());
        }
        Ok(bytes)
    }

    pub fn parse_report(report: &str) -> Result<Self, String> {
        if report.len() > REPORT_LIMIT {
            return Err(BAD.into());
        }
        let mut fields = report.strip_prefix(SESSION).ok_or(BAD)?.splitn(9, '\n');
        let size = number(field(fields.next(), "plan.bytes=")?, REPORT_LIMIT as u64)?;
        let expected = hash(field(fields.next(), "plan.sha256=")?)?;
        let native = hash(field(fields.next(), "native.sha256=")?)?;
        let applied = hash(field(fields.next(), "applied.sha256=")?)?;
        for line in [
            "profile=PianinoStudio/NeonPreview",
            "startup=empty-studio",
            "activation=explicit",
            "scope=mutable-profile",
        ] {
            if fields.next() != Some(line) {
                return Err(BAD.into());
            }
        }
        let body = fields.next().ok_or(BAD)?;
        if body.len() as u64 != size || sha256(body.as_bytes()) != expected {
            return Err(BAD.into());
        }
        let receipt = Self {
            plan: Plan::parse_report(body)?,
            native,
            applied,
        };
        if receipt.encode()? != report.as_bytes() {
            return Err(BAD.into());
        }
        Ok(receipt)
    }

    pub fn digest(&self) -> String {
        self.encode()
            .map(|bytes| hex(&sha256(&bytes)))
            .unwrap_or_default()
    }
}

pub fn member_label(name: &str) -> Option<&'static str> {
    Some(match name {
        "primary.pianino" => "основной текст и партия",
        "primary-score.pianino" => "основная партия",
        "primary-midi.pianino" => "основной MIDI",
        "backup.pianino" => "резервный текст и партия",
        "backup-score.pianino" => "резервная партия",
        "backup-midi.pianino" => "резервный MIDI",
        _ => return None,
    })
}

fn valid_origin(origin: &str) -> bool {
    if origin == "previous" {
        return true;
    }
    let mut parts = origin.split(':');
    parts.next() == Some("history")
        && matches!(parts.next(), Some("primary" | "backup"))
        && parts.next().is_some_and(crate::history_transfer::valid_id)
        && parts.next().is_none()
}

fn field<'a>(line: Option<&'a str>, prefix: &str) -> Result<&'a str, String> {
    line.and_then(|line| line.strip_prefix(prefix))
        .ok_or_else(|| BAD.into())
}

fn number(value: &str, limit: u64) -> Result<u64, String> {
    if value.is_empty()
        || value.len() > 20
        || !value.bytes().all(|b| b.is_ascii_digit())
        || (value.len() > 1 && value.starts_with('0'))
    {
        return Err(BAD.into());
    }
    value
        .parse::<u64>()
        .ok()
        .filter(|value| *value <= limit)
        .ok_or_else(|| BAD.into())
}

fn hash(value: &str) -> Result<[u8; 32], String> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(BAD.into());
    }
    let mut result = [0; 32];
    for (out, pair) in result.iter_mut().zip(value.as_bytes().chunks_exact(2)) {
        let digit = |byte: u8| {
            if byte <= b'9' {
                byte - b'0'
            } else {
                byte - b'a' + 10
            }
        };
        *out = 16 * digit(pair[0]) + digit(pair[1]);
    }
    Ok(result)
}

fn hex(value: &[u8; 32]) -> String {
    value.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
#[path = "draft_profile_tests.rs"]
mod tests;
