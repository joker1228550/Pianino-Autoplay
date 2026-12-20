//! The GUI's separate music profile is sealed after the ordinary importer
//! completes. The receipt never represents old settings or starts playback.
use super::{BAD, Digest, Manifest, hex, mapping};
use pianino_midi::project_file::sha256;

pub(crate) const NAME: &str = "music-profile.manifest";
pub(crate) const LOCK: &str = "session.lock";
pub(crate) const ENV: &str = "PIANINO_MUSIC_PROFILE";
pub(crate) const LIMIT: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Input {
    #[default]
    Legacy,
    Package,
}

impl Input {
    pub fn name(self) -> &'static str {
        match self {
            Self::Legacy => "legacy-library",
            Self::Package => "music-package",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Preview {
    pub package: Digest,
    pub active: usize,
    pub trash: usize,
    pub missing_automatic: usize,
    pub files: usize,
    pub published: bool,
}

impl Preview {
    #[allow(dead_code)] // The companion constructs receipts; Studio validates.
    pub fn of(manifest: &Manifest, published: bool) -> Result<Self, String> {
        Ok(Self {
            package: sha256(&manifest.encode()?),
            active: manifest.tracks,
            trash: manifest.trash,
            missing_automatic: manifest.missing_automatic,
            files: manifest.files.len(),
            published,
        })
    }

    pub fn encode(&self) -> Result<String, String> {
        if self.active == 0
            || self.active > 10_000
            || self.trash > 10_000
            || self.missing_automatic > 10_000
            || self.files < 3
            || self.files > super::MAX_FILES
        {
            return Err(BAD.into());
        }
        Ok(format!(
            "PIANINO-MUSIC-TRANSFER-1\nmanifest_sha256={}\nscope=music-only\nactive={}\ntrash={}\noptional_auto_missing={}\nfiles={}\npublished={}\nsettings_migrated=false\nautoplay=false\n",
            hex(&self.package),
            self.active,
            self.trash,
            self.missing_automatic,
            self.files,
            self.published
        ))
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > LIMIT {
            return Err(BAD.into());
        }
        let lines: Vec<_> = text.lines().collect();
        if lines.len() != 10
            || lines[0] != "PIANINO-MUSIC-TRANSFER-1"
            || lines[2] != "scope=music-only"
            || lines[8] != "settings_migrated=false"
            || lines[9] != "autoplay=false"
        {
            return Err(BAD.into());
        }
        let number = |at: usize, prefix: &str| -> Result<usize, String> {
            lines[at]
                .strip_prefix(prefix)
                .ok_or(BAD)?
                .parse()
                .map_err(|_| BAD.into())
        };
        let value = Self {
            package: mapping::digest(lines[1].strip_prefix("manifest_sha256=").ok_or(BAD)?)?,
            active: number(3, "active=")?,
            trash: number(4, "trash=")?,
            missing_automatic: number(5, "optional_auto_missing=")?,
            files: number(6, "files=")?,
            published: match lines[7] {
                "published=false" => false,
                "published=true" => true,
                _ => return Err(BAD.into()),
            },
        };
        if value.encode()? != text {
            return Err(BAD.into());
        }
        Ok(value)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Receipt {
    pub input: Input,
    pub preview: Preview,
    pub origin: Digest,
}

impl Receipt {
    pub fn encode(&self) -> Result<String, String> {
        if !self.preview.published {
            return Err(BAD.into());
        }
        Ok(format!(
            "PIANINO-MUSIC-PROFILE-1\ninput={}\norigin_sha256={}\n{}END-PIANINO-MUSIC-PROFILE-1\n",
            self.input.name(),
            hex(&self.origin),
            self.preview.encode()?
        ))
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > LIMIT {
            return Err(BAD.into());
        }
        let lines: Vec<_> = text.lines().collect();
        if lines.len() != 14
            || lines[0] != "PIANINO-MUSIC-PROFILE-1"
            || lines[13] != "END-PIANINO-MUSIC-PROFILE-1"
        {
            return Err(BAD.into());
        }
        let input = match lines[1] {
            "input=legacy-library" => Input::Legacy,
            "input=music-package" => Input::Package,
            _ => return Err(BAD.into()),
        };
        let value = Self {
            input,
            origin: mapping::digest(lines[2].strip_prefix("origin_sha256=").ok_or(BAD)?)?,
            preview: Preview::parse(&(lines[3..13].join("\n") + "\n"))?,
        };
        if value.encode()? != text {
            return Err(BAD.into());
        }
        Ok(value)
    }

    pub fn digest(&self) -> Result<String, String> {
        Ok(hex(&sha256(self.encode()?.as_bytes())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Receipt {
        Receipt {
            input: Input::Legacy,
            preview: Preview {
                package: [3; 32],
                active: 1,
                trash: 2,
                missing_automatic: 1,
                files: 8,
                published: true,
            },
            origin: [7; 32],
        }
    }

    #[test]
    fn music_receipts_preserve_exact_scope_and_distinguish_preview_from_ready_profile() {
        let receipt = sample();
        let text = receipt.encode().unwrap();
        assert_eq!(Receipt::parse(&text).unwrap(), receipt);
        assert_eq!(
            Preview::parse(&receipt.preview.encode().unwrap()).unwrap(),
            receipt.preview
        );
        for bad in [
            text.replace("input=legacy-library", "input=full-profile"),
            text.replace("settings_migrated=false", "settings_migrated=true"),
            text.replace("autoplay=false", "autoplay=true"),
            text.replace("published=true", "published=false"),
            text.replace("active=1", "active=01"),
            text.replace("active=1", "active=0"),
            text.replace("trash=2", "trash=10001"),
            text.replace("files=8", "files=20001"),
            format!("{text}extra\n"),
            text.replace('\n', "\r\n"),
        ] {
            assert!(Receipt::parse(&bad).is_err(), "{bad}");
        }
        let mut other = receipt.clone();
        other.input = Input::Package;
        assert_ne!(other.digest().unwrap(), receipt.digest().unwrap());
        other = receipt.clone();
        other.origin[0] ^= 1;
        assert_ne!(other.digest().unwrap(), receipt.digest().unwrap());
    }
}
