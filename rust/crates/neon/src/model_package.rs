//! Authenticated distributions of the exact graphs already accepted by the
//! native loaders. A manifest never grants permission to execute a new graph.
//! Production trust is compiled separately from the package it authenticates.
use pianino_midi::project_file::sha256;

mod manifest;
pub use manifest::{Engine, Entry, Manifest};
mod receipt;
pub use receipt::Receipt;
mod selection;
pub use selection::{ModelChoice, ModelHistory};
mod channel;
pub use channel::{ChannelOffer, OfferRelation};
mod archive;
pub use archive::Archive;

#[cfg(windows)]
#[allow(dead_code)]
#[path = "../../../../Release3187Upgrade/Current/signed.rs"]
mod publisher;

pub const MANIFEST_FILE: &str = "models.manifest";
pub const SIGNATURE_FILE: &str = "models.sig";
pub const PUBLIC_FILE: &str = "publisher.rsa";
pub const READY_FILE: &str = "models.ready";
pub const MANIFEST_LIMIT: usize = 16 * 1024;
pub const TOTAL_LIMIT: u64 = 128 * 1024 * 1024;
pub const ARCHIVE_LIMIT: u64 = 130 * 1024 * 1024;
pub const NO_PUBLISHER: &str = "Ключ издателя моделей ещё не настроен в этой сборке. Неподписанные пакеты не устанавливаются; уже проверенные локальные модели доступны прежним способом.";
const INVALID: &str = "Подпись, состав или совместимость пакета моделей не подтверждены.";

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// No public constructor accepts an unchecked manifest or a caller-supplied
/// trust anchor. All production callers use the same compiled authority.
#[derive(Clone)]
pub struct Package {
    manifest: Manifest,
    raw: Vec<u8>,
    public: Vec<u8>,
    signature: Vec<u8>,
}

impl Package {
    pub fn authenticate(raw: &[u8], public: &[u8], signature: &[u8]) -> Result<Self, String> {
        let trusted = option_env!("PN_MODEL_ANCHOR")
            .filter(|value| manifest::valid_digest(value))
            .ok_or(NO_PUBLISHER)?;
        Self::authenticate_with(trusted, raw, public, signature)
    }

    fn authenticate_with(
        trusted: &str,
        raw: &[u8],
        public: &[u8],
        signature: &[u8],
    ) -> Result<Self, String> {
        if !manifest::valid_digest(trusted)
            || public.len() != 384
            || signature.len() != 384
            || raw.is_empty()
            || raw.len() > MANIFEST_LIMIT
            || hex(&sha256(public)) != trusted
        {
            return Err(INVALID.into());
        }
        #[cfg(windows)]
        {
            // Reuse the updater's CNG RSA3072/SHA-256/PKCS#1 verification.
            // Domain and engine rules below are specific to model packages.
            publisher::authentic(public, raw, signature).ok_or(INVALID)?;
            let manifest = Manifest::parse(raw, trusted)?;
            Ok(Self {
                manifest,
                raw: raw.to_vec(),
                public: public.to_vec(),
                signature: signature.to_vec(),
            })
        }
        #[cfg(not(windows))]
        Err("Проверка подписи пакета моделей выполняется средствами Windows CNG.".into())
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn digest(&self) -> String {
        hex(&sha256(&self.raw))
    }

    pub fn metadata(&self) -> [(&'static str, &[u8]); 3] {
        [
            (MANIFEST_FILE, &self.raw),
            (SIGNATURE_FILE, &self.signature),
            (PUBLIC_FILE, &self.public),
        ]
    }

    pub fn ready(&self) -> Vec<u8> {
        format!(
            "PNMODEL-INSTALLED-1\nmanifest={}\nengine={}\nsequence={}\nbytes={}\n",
            self.digest(),
            self.manifest.engine.name(),
            self.manifest.sequence,
            self.manifest.total_bytes(),
        )
        .into_bytes()
    }

    pub fn accepts_repair(&self, replacement: &Self) -> bool {
        self.manifest.engine == replacement.manifest.engine
            && self.manifest.publisher == replacement.manifest.publisher
            && replacement.manifest.sequence >= self.manifest.sequence
    }

    #[cfg(test)]
    pub fn storage_fixture(entries: Vec<Entry>) -> Self {
        // Test-only storage fixtures do not pretend to establish publisher
        // trust. They exercise byte copying and transaction interruption only.
        let manifest = Manifest {
            engine: Engine::BasicPitch,
            sequence: 1,
            publisher: "1".repeat(64),
            entries,
        };
        let raw = manifest.encode().into_bytes();
        Self {
            manifest,
            raw,
            public: vec![0; 384],
            signature: vec![0; 384],
        }
    }
}

#[cfg(test)]
mod tests;
