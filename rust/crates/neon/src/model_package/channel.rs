//! A signed manifest offer, not an installation or an executable path.
//! Runtime trust remains in Package::authenticate and the pinned graph set.
use super::{Engine, Package, Receipt, TOTAL_LIMIT, manifest::valid_digest};

const BAD: &str = "Не подтверждён ответ подписанного канала моделей.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelOffer {
    pub engine: Engine,
    pub sequence: u64,
    pub manifest: String,
    pub files: usize,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfferRelation {
    NoCurrent,
    Newer,
    Same,
    Older,
    Conflict,
}

impl ChannelOffer {
    pub fn from_package(package: &Package) -> Self {
        let m = package.manifest();
        Self {
            engine: m.engine(),
            sequence: m.sequence(),
            manifest: package.digest(),
            files: m.entries().len(),
            bytes: m.total_bytes(),
        }
    }

    pub fn encode(&self) -> String {
        format!(
            "status=model-channel-verified\nengine={}\nsequence={}\nmanifest={}\nfiles={}\nbytes={}\narchive.bytes=unknown\nactivation=none\n",
            self.engine.name(),
            self.sequence,
            self.manifest,
            self.files,
            self.bytes
        )
    }

    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        if raw.len() > 1024 || raw.contains('\r') || !raw.ends_with('\n') {
            return Err(BAD);
        }
        let mut lines = raw.lines();
        let mut field = |key| lines.next().and_then(|l| l.strip_prefix(key)).ok_or(BAD);
        let number = |value: &str| -> Result<u64, &'static str> {
            let n: u64 = value.parse().map_err(|_| BAD)?;
            if n == 0 || n.to_string() != value {
                return Err(BAD);
            }
            Ok(n)
        };
        if field("status=")? != "model-channel-verified" {
            return Err(BAD);
        }
        let engine = match field("engine=")? {
            "basic-pitch" => Engine::BasicPitch,
            "dettato-native" => Engine::Dettato,
            _ => return Err(BAD),
        };
        let sequence = number(field("sequence=")?)?;
        let manifest = field("manifest=")?.to_owned();
        let files = usize::try_from(number(field("files=")?)?).map_err(|_| BAD)?;
        let bytes = number(field("bytes=")?)?;
        let minimum: u64 = engine.pins().iter().map(|(_, n, _)| *n).sum();
        let extra: u64 = engine.licenses().iter().map(|(_, n, _)| *n).sum();
        if !valid_digest(&manifest)
            || files != engine.pins().len() + engine.licenses().len()
            || !(minimum..=minimum + extra).contains(&bytes)
            || bytes > TOTAL_LIMIT
            || field("archive.bytes=")? != "unknown"
            || field("activation=")? != "none"
            || lines.next().is_some()
        {
            return Err(BAD);
        }
        let result = Self {
            engine,
            sequence,
            manifest,
            files,
            bytes,
        };
        if result.encode() != raw {
            return Err(BAD);
        }
        Ok(result)
    }

    pub fn relation(&self, current: Option<&Receipt>) -> OfferRelation {
        let Some(current) = current.filter(|r| r.engine == self.engine && r.installed) else {
            return OfferRelation::NoCurrent;
        };
        if self.sequence > current.sequence {
            OfferRelation::Newer
        } else if self.sequence < current.sequence {
            OfferRelation::Older
        } else if self.manifest == current.manifest
            && self.files == current.files
            && self.bytes == current.bytes
        {
            OfferRelation::Same
        } else {
            OfferRelation::Conflict
        }
    }

    pub fn matches_archive(&self, receipt: &Receipt) -> bool {
        !receipt.installed
            && receipt.archive_sha256.is_some()
            && self.engine == receipt.engine
            && self.sequence == receipt.sequence
            && self.manifest == receipt.manifest
            && self.files == receipt.files
            && self.bytes == receipt.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer() -> ChannelOffer {
        ChannelOffer {
            engine: Engine::BasicPitch,
            sequence: 2,
            manifest: "1".repeat(64),
            files: 3,
            bytes: 244048,
        }
    }

    #[test]
    fn signed_channel_receipt_is_canonical_and_does_not_invent_archive_size_or_activation() {
        let offer = offer();
        let raw = offer.encode();
        assert_eq!(ChannelOffer::parse(&raw).unwrap(), offer);
        for bad in [
            raw.replace("archive.bytes=unknown", "archive.bytes=244048"),
            raw.replace("sequence=2", "sequence=02"),
            raw.replace("activation=none", "activation=started"),
            raw.replace("engine=basic-pitch", "engine=transkun"),
            raw.replace("files=3", "files=4"),
            raw.replace("bytes=244048", "bytes=1"),
            raw.clone() + "url=https://elsewhere.org/\n",
        ] {
            assert!(ChannelOffer::parse(&bad).is_err());
        }
    }

    #[test]
    fn channel_downgrade_and_same_sequence_conflict_are_distinct_from_repair() {
        let offer = offer();
        let mut current = Receipt {
            installed: true,
            engine: offer.engine,
            sequence: 2,
            manifest: offer.manifest.clone(),
            files: offer.files,
            bytes: offer.bytes,
            path: "C:\\Models\\basic-pitch-icassp-2022.onnx".into(),
            archive_sha256: None,
        };
        assert_eq!(offer.relation(None), OfferRelation::NoCurrent);
        assert_eq!(offer.relation(Some(&current)), OfferRelation::Same);
        current.sequence = 1;
        assert_eq!(offer.relation(Some(&current)), OfferRelation::Newer);
        current.sequence = 3;
        assert_eq!(offer.relation(Some(&current)), OfferRelation::Older);
        current.sequence = 2;
        current.manifest = "2".repeat(64);
        assert_eq!(offer.relation(Some(&current)), OfferRelation::Conflict);
        current.engine = Engine::Dettato;
        assert_eq!(offer.relation(Some(&current)), OfferRelation::NoCurrent);
        current.engine = offer.engine;
        current.manifest = offer.manifest.clone();
        assert!(!offer.matches_archive(&current));
        current.installed = false;
        current.archive_sha256 = Some("3".repeat(64));
        assert!(offer.matches_archive(&current));
        current.bytes -= 1;
        assert!(!offer.matches_archive(&current));
    }
}
