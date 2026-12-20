//! Strict ZIP transport for the existing signed model domain. ZIP structure
//! grants no trust; only the unchanged compiled publisher verification does.
use super::{INVALID, Package, hex};
use crate::model_zip as zip;
use pianino_midi::project_file::sha256;
use std::collections::BTreeMap;

pub struct Archive {
    package: Package,
    files: BTreeMap<String, Vec<u8>>,
    digest: String,
}

fn exact_members(package: &Package, files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let metadata = package.metadata();
    if files.len() != package.manifest().entries().len() + metadata.len()
        || metadata
            .iter()
            .any(|(name, raw)| files.get(*name).map(Vec::as_slice) != Some(*raw))
    {
        return Err(INVALID.into());
    }
    for entry in package.manifest().entries() {
        let bytes = files.get(&entry.name).ok_or(INVALID)?;
        if bytes.len() as u64 != entry.bytes || hex(&sha256(bytes)) != entry.sha256 {
            return Err(INVALID.into());
        }
    }
    Ok(())
}

impl Archive {
    /// Authenticate the small envelope before inflating any payload. Retain
    /// owned verified bytes so an install never reopens an unchecked ZIP path.
    pub fn authenticate(bytes: &[u8]) -> Result<Self, String> {
        let metadata = zip::read_model_envelope(bytes)?;
        let get = |name| metadata.get(name).map(Vec::as_slice).ok_or(INVALID);
        let package = Package::authenticate(
            get(super::MANIFEST_FILE)?,
            get(super::PUBLIC_FILE)?,
            get(super::SIGNATURE_FILE)?,
        )?;
        let files = zip::read_models(bytes)?;
        exact_members(&package, &files)?;
        Ok(Self {
            package,
            files,
            digest: hex(&sha256(bytes)),
        })
    }

    pub fn package(&self) -> &Package {
        &self.package
    }
    pub fn files(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.files
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model_package::Entry;

    #[test]
    fn model_archive_inventory_matches_every_authenticated_byte_and_no_extra_name() {
        let payload = b"test-only storage payload".to_vec();
        let package = Package::storage_fixture(vec![Entry {
            name: "basic-pitch-icassp-2022.onnx".into(),
            bytes: payload.len() as u64,
            sha256: hex(&sha256(&payload)),
        }]);
        let mut files: BTreeMap<_, _> = package
            .metadata()
            .into_iter()
            .map(|(n, b)| (n.into(), b.to_vec()))
            .collect();
        files.insert("basic-pitch-icassp-2022.onnx".into(), payload);
        exact_members(&package, &files).unwrap();
        for name in files.keys().cloned().collect::<Vec<_>>() {
            let mut changed = files.clone();
            changed.get_mut(&name).unwrap()[0] ^= 1;
            assert!(exact_members(&package, &changed).is_err(), "{name}");
            changed.remove(&name);
            assert!(exact_members(&package, &changed).is_err(), "missing {name}");
        }
        files.insert("NOTICE.txt".into(), b"unlisted".to_vec());
        assert!(exact_members(&package, &files).is_err());
    }

    #[test]
    fn model_zip_envelope_is_read_without_inflating_untrusted_payload() {
        let files = BTreeMap::from([
            ("models.manifest".into(), b"unsigned".to_vec()),
            ("models.sig".into(), vec![3; 384]),
            ("publisher.rsa".into(), vec![7; 384]),
            ("basic-pitch-icassp-2022.onnx".into(), b"payload".to_vec()),
        ]);
        let bytes = zip::write_models(&files).unwrap();
        assert_eq!(zip::read_models(&bytes).unwrap(), files);
        let envelope = zip::read_model_envelope(&bytes).unwrap();
        assert_eq!(envelope.len(), 3);
        assert!(!envelope.contains_key("basic-pitch-icassp-2022.onnx"));
        assert!(Archive::authenticate(&bytes).is_err());
        let mut corrupted = bytes.clone();
        let at = corrupted.windows(7).position(|v| v == b"payload").unwrap();
        corrupted[at] ^= 1;
        assert_eq!(zip::read_model_envelope(&corrupted).unwrap(), envelope);
        assert!(zip::read_models(&corrupted).is_err());
        assert!(Archive::authenticate(&corrupted).is_err());
    }
}
