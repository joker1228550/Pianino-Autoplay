//! A fresh outer Full/Update delivery folder. Neither the 15-file Portable
//! nor the historical three-file software candidate gains resource members.
use super::*;

pub(crate) const DELIVERY_SCHEMA: &str = "pianino-rust-delivery-v1";
pub(crate) const DELIVERY_NAME: &str = "delivery.json";
pub(crate) const SOFTWARE_NAME: &str = "software.candidate.zip";
pub(crate) const RESOURCE_DIRECTORY: &str = "resources/current-bundle";
pub(crate) const MAX_SOFTWARE: usize = MAX_ARCHIVE + 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Full,
    Update,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Delivery {
    pub kind: Kind,
    pub software: FilePin,
    pub current: Option<Pin>,
}
impl Delivery {
    pub fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > 4_096 {
            return Err(BAD);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
        let mut r = Reader::new(text);
        let mut kind = Kind::Update;
        let mut software = FilePin {
            bytes: 0,
            sha256: [0; 32],
        };
        let mut current = None;
        r.object(
            &[
                "schema",
                "kind",
                "software_file",
                "software_bytes",
                "software_sha256",
                "current_bundle",
            ],
            |r, key| {
                match key {
                    "schema" if r.string()?.as_ref() == DELIVERY_SCHEMA => (),
                    "kind" => {
                        kind = match r.string()?.as_ref() {
                            "full" => Kind::Full,
                            "update" => Kind::Update,
                            _ => return Err(BAD),
                        }
                    }
                    "software_file" if r.string()?.as_ref() == SOFTWARE_NAME => (),
                    "software_bytes" => software.bytes = codec::number(r, MAX_SOFTWARE)?,
                    "software_sha256" => software.sha256 = digest(&r.string()?)?,
                    "current_bundle" => {
                        if !r.null() {
                            current = Some(Pin::read(r)?);
                        }
                    }
                    _ => return Err(BAD),
                }
                Ok(())
            },
        )?;
        r.finish()?;
        let value = Self {
            kind,
            software,
            current,
        };
        if value.encode()?.as_slice() != bytes {
            return Err(BAD);
        }
        Ok(value)
    }
    pub fn encode(self) -> Result<Vec<u8>, &'static str> {
        if !(1..=MAX_SOFTWARE).contains(&self.software.bytes)
            || (self.kind == Kind::Full) != self.current.is_some()
            || self
                .current
                .is_some_and(|pin| !(1..=MAX_MANIFEST).contains(&pin.manifest.bytes))
        {
            return Err(BAD);
        }
        let kind = match self.kind {
            Kind::Full => "full",
            Kind::Update => "update",
        };
        let current = self.current.map_or_else(|| "null".into(), Pin::encode);
        Ok(format!(
            "{{\"schema\":\"{DELIVERY_SCHEMA}\",\"kind\":\"{kind}\",\"software_file\":\"{SOFTWARE_NAME}\",\"software_bytes\":{},\"software_sha256\":\"{}\",\"current_bundle\":{current}}}\n",
            self.software.bytes, hex(&self.software.sha256)
        ).into_bytes())
    }
}
