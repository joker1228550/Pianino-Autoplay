#[cfg(any(windows, test))]
use super::{INVALID, MANIFEST_LIMIT, TOTAL_LIMIT};
use pianino_midi::project_file::sha256;
use pianino_recognition::{BASIC_PITCH_BYTES, BASIC_PITCH_SHA256, dettato::assets};
#[cfg(any(windows, test))]
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    BasicPitch,
    Dettato,
}

impl Engine {
    pub fn name(self) -> &'static str {
        match self {
            Self::BasicPitch => "basic-pitch",
            Self::Dettato => "dettato-native",
        }
    }

    pub fn model_path(self) -> &'static str {
        match self {
            Self::BasicPitch => "basic-pitch-icassp-2022.onnx",
            Self::Dettato => ".",
        }
    }

    pub fn licenses(self) -> Vec<(String, u64, String)> {
        let mut files = vec![
            (
                "LICENSE.txt".into(),
                64 * 1024,
                match self {
                    Self::BasicPitch => {
                        "929c910bae2152fa87199a5d0660e09263419b7eee6d4b301d05ee2aaf211c37"
                    }
                    Self::Dettato => {
                        "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30"
                    }
                }
                .into(),
            ),
            (
                "NOTICE.txt".into(),
                64 * 1024,
                super::hex(&sha256(include_bytes!("../../../recognition/NOTICE.md"))),
            ),
        ];
        if self == Self::Dettato {
            files.push((
                "Dettato-NOTICE.txt".into(),
                64 * 1024,
                "29c3755aadce82fbc1b927bc469135c91f37eb91370822164f69ecf8753906bb".into(),
            ));
        }
        files
    }

    pub fn pins(self) -> Vec<(String, u64, &'static str)> {
        match self {
            Self::BasicPitch => vec![(
                self.model_path().into(),
                BASIC_PITCH_BYTES as u64,
                BASIC_PITCH_SHA256,
            )],
            Self::Dettato => assets::file_pins()
                .into_iter()
                .map(|p| (p.path, p.bytes as u64, p.sha256))
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub(super) engine: Engine,
    pub(super) sequence: u64,
    pub(super) publisher: String,
    pub(super) entries: Vec<Entry>,
}

pub(super) fn valid_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

#[cfg(any(windows, test))]
fn decimal(s: &str) -> Result<u64, String> {
    let n: u64 = s.parse().map_err(|_| INVALID)?;
    if n == 0 || n.to_string() != s {
        return Err(INVALID.into());
    }
    Ok(n)
}

impl Manifest {
    pub fn engine(&self) -> Engine {
        self.engine
    }
    pub fn sequence(&self) -> u64 {
        self.sequence
    }
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn total_bytes(&self) -> u64 {
        self.entries.iter().map(|e| e.bytes).sum()
    }

    #[cfg(any(windows, test))]
    pub(super) fn parse(raw: &[u8], trusted: &str) -> Result<Self, String> {
        if raw.is_empty() || raw.len() > MANIFEST_LIMIT || !valid_digest(trusted) {
            return Err(INVALID.into());
        }
        let text = std::str::from_utf8(raw).map_err(|_| INVALID)?;
        if text.contains('\r') || !text.ends_with('\n') {
            return Err(INVALID.into());
        }
        let mut lines = text.lines();
        for expected in [
            "PNMODEL1",
            "PianinoStudio.Rust.Models",
            "windows-x86_64",
            env!("CARGO_PKG_VERSION"),
            "RSA3072-SHA256-PKCS1",
        ] {
            if lines.next() != Some(expected) {
                return Err(INVALID.into());
            }
        }
        if lines.next() != Some(trusted) {
            return Err(INVALID.into());
        }
        let engine = match lines.next() {
            Some("basic-pitch") => Engine::BasicPitch,
            Some("dettato-native") => Engine::Dettato,
            _ => return Err(INVALID.into()),
        };
        let sequence = decimal(lines.next().ok_or(INVALID)?)?;
        let mut expected: BTreeMap<_, _> = engine
            .pins()
            .into_iter()
            .map(|(name, bytes, hash)| (name, (bytes, hash.to_owned(), false)))
            .collect();
        for (name, limit, digest) in engine.licenses() {
            expected.insert(name, (limit, digest, true));
        }
        let mut entries = Vec::new();
        let mut total = 0u64;
        for (name, (size, pin, bounded)) in expected {
            let row = lines
                .next()
                .ok_or(INVALID)?
                .strip_prefix("file=")
                .ok_or(INVALID)?;
            let parts: Vec<_> = row.split(';').collect();
            if parts.len() != 3 || parts[0] != name || !valid_digest(parts[2]) {
                return Err(INVALID.into());
            }
            let bytes = decimal(parts[1])?;
            if (bounded && bytes > size) || (!bounded && bytes != size) || parts[2] != pin {
                return Err(INVALID.into());
            }
            total = total
                .checked_add(bytes)
                .filter(|n| *n <= TOTAL_LIMIT)
                .ok_or(INVALID)?;
            entries.push(Entry {
                name,
                bytes,
                sha256: parts[2].into(),
            });
        }
        if lines.next().is_some() {
            return Err(INVALID.into());
        }
        let result = Self {
            engine,
            sequence,
            publisher: trusted.into(),
            entries,
        };
        if result.encode().as_bytes() != raw {
            return Err(INVALID.into());
        }
        Ok(result)
    }

    #[cfg(any(windows, test))]
    pub(super) fn encode(&self) -> String {
        let mut text = format!(
            "PNMODEL1\nPianinoStudio.Rust.Models\nwindows-x86_64\n{}\nRSA3072-SHA256-PKCS1\n{}\n{}\n{}\n",
            env!("CARGO_PKG_VERSION"),
            self.publisher,
            self.engine.name(),
            self.sequence
        );
        for entry in &self.entries {
            text += &format!("file={};{};{}\n", entry.name, entry.bytes, entry.sha256);
        }
        text
    }
}
