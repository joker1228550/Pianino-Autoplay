//! Pins from SongRecognitionWorker/advanced-runtime.lock.json, SHA-256
//! c351993f0a9e176d96cb8c3d6eb2660a19c07f75018ec2f6129c87b0ca7d9605.
//! Only the eight known byte strings are accepted. This layer returns
//! verified bytes; it does not construct a model from a safetensors file.
use super::tensors::Index;
use crate::check;
use pianino_midi::legacy::JsonReader;
use pianino_midi::project_file::sha256;
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
    sync::atomic::AtomicBool,
};

struct Pin {
    id: &'static str,
    revision: &'static str,
    config: (usize, &'static str),
    weights: (usize, &'static str),
}

const MODELS: [Pin; 4] = [
    Pin {
        id: "dettato",
        revision: "a0d1e354d282c4ed458b83b287065587979b053e",
        config: (
            915,
            "d56621d0485d9372c96a5a49279217bed7848b3a6c0290af44caf9f63facb0ff",
        ),
        weights: (
            61227952,
            "696d22c5341c6e3df1bdb5670cb7945b65aa36f06811dfa5dfe73dc06cd53be5",
        ),
    },
    Pin {
        id: "dettato-evidence",
        revision: "5633f28ee330a48bc31bdd3f9f98bb1a71206141",
        config: (
            251,
            "5052292c6442556ffc86a849842b227f8a78a31580caa69b63057b2462c769cd",
        ),
        weights: (
            19731388,
            "25f06767a6ad72a9d409701b11ae500bd54622b3d7ddde8dd51152a148a3833a",
        ),
    },
    Pin {
        id: "dettato-grouper",
        revision: "5a94cea2329f53228d7bcf1fd6a9f8d9778cc75b",
        config: (
            2229,
            "025e37426753b3b6b648d905d004bad94d4bce49f81511d7125fc37dd468e667",
        ),
        weights: (
            11603972,
            "4d46f18dc59201d4392b5ee31a3e0640ea89268cf1fa7b8b087dcd910193e07c",
        ),
    },
    Pin {
        id: "dettato-drums",
        revision: "97801f2328e32e4c87b12586aa81121f62cacacb",
        config: (
            1539,
            "99e1e546a015c9527cde1e58d52e0a6f00ba41f375c685604abd54dd4a0b61e2",
        ),
        weights: (
            20195244,
            "fbdf6243f721dc2e445270671a9361104028d331b6b9d4641ce24102cdef9613",
        ),
    },
];

/// The management layer shares the exact loader pins; it cannot authorize
/// another graph by supplying a different signed distribution manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePin {
    pub path: String,
    pub bytes: usize,
    pub sha256: &'static str,
}

pub fn file_pins() -> Vec<FilePin> {
    MODELS
        .iter()
        .flat_map(|pin| {
            [
                ("config.json", pin.config),
                ("model.safetensors", pin.weights),
            ]
            .into_iter()
            .map(move |(name, (bytes, sha256))| FilePin {
                path: format!("{}/{name}", pin.id),
                bytes,
                sha256,
            })
        })
        .collect()
}

pub struct Pair {
    pub id: &'static str,
    pub revision: &'static str,
    pub config: Vec<u8>,
    pub weights: Vec<u8>,
}

impl Pair {
    /// Verify the container structure without copying or evaluating weights.
    pub fn tensors(&self, cancel: &AtomicBool) -> Result<Index<'_>, String> {
        check(cancel)?;
        let mut config = JsonReader::new(
            std::str::from_utf8(&self.config).map_err(|_| "Некорректная конфигурация Dettato")?,
        );
        config.object(&[], |r, _| r.skip(0))?;
        config.finish()?;
        Index::parse(&self.weights, cancel)
    }
}

fn read(path: &Path, (size, hash): (usize, &str), cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    check(cancel)?;
    let error = || format!("Не пройдена проверка файла Dettato {}", path.display());
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == size as u64) {
        return Err(error());
    }
    let mut f = File::open(path).map_err(|_| error())?;
    let mut data = Vec::new();
    data.try_reserve_exact(size)
        .map_err(|_| "Недостаточно памяти для Dettato")?;
    data.resize(size, 0);
    for block in data.chunks_mut(1024 * 1024) {
        check(cancel)?;
        f.read_exact(block).map_err(|_| error())?;
    }
    if f.read(&mut [0]).map_err(|_| error())? != 0 {
        return Err(error());
    }
    check(cancel)?;
    let digest = sha256(&data);
    check(cancel)?;
    if digest
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect::<String>()
        != hash
    {
        return Err(error());
    }
    Ok(data)
}

pub fn ids() -> [&'static str; 4] {
    MODELS.each_ref().map(|pin| pin.id)
}

/// Fail cheaply on an incomplete set before allocating any tensor storage.
/// Metadata is not a trust receipt; load_pair still hashes every byte.
pub fn preflight(root: &Path, cancel: &AtomicBool) -> Result<(), String> {
    check(cancel)?;
    for pin in &MODELS {
        check(cancel)?;
        let dir = root.join(pin.id);
        if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            return Err(format!("Нет каталога модели Dettato {}", pin.id));
        }
        for (name, size) in [
            ("config.json", pin.config.0),
            ("model.safetensors", pin.weights.0),
        ] {
            let path = dir.join(name);
            if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() == size as u64) {
                return Err(format!(
                    "Не пройдена проверка файла Dettato {}",
                    path.display()
                ));
            }
        }
    }
    check(cancel)
}

/// Read the exact pinned configuration without allocating model weights.
/// Explicit frontend diagnostics use this path; normal graph loading is unchanged.
pub fn load_config(root: &Path, id: &str, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    check(cancel)?;
    let pin = MODELS
        .iter()
        .find(|p| p.id == id)
        .ok_or("Неизвестная модель Dettato")?;
    let dir = root.join(pin.id);
    if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
        return Err(format!("Нет каталога модели Dettato {}", pin.id));
    }
    read(&dir.join("config.json"), pin.config, cancel)
}

/// Load a single pinned pair. Its graph must be constructed from these
/// exact owned bytes, never by reopening the path after validation.
pub fn load_pair(root: &Path, id: &str, cancel: &AtomicBool) -> Result<Pair, String> {
    check(cancel)?;
    let pin = MODELS
        .iter()
        .find(|p| p.id == id)
        .ok_or("Неизвестная модель Dettato")?;
    let dir = root.join(pin.id);
    if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
        return Err(format!("Нет каталога модели Dettato {}", pin.id));
    }
    Ok(Pair {
        id: pin.id,
        revision: pin.revision,
        config: read(&dir.join("config.json"), pin.config, cancel)?,
        weights: read(&dir.join("model.safetensors"), pin.weights, cancel)?,
    })
}

/// Compatibility helper for callers that explicitly need all raw pairs.
/// Native graph loading uses one pair at a time instead.
pub fn load(root: &Path, cancel: &AtomicBool) -> Result<Vec<Pair>, String> {
    preflight(root, cancel)?;
    ids()
        .into_iter()
        .map(|id| load_pair(root, id, cancel))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_eight_pins_are_mandatory_and_wrong_hash_is_rejected() {
        assert_eq!(
            MODELS
                .iter()
                .map(|m| m.config.0 + m.weights.0)
                .sum::<usize>(),
            112_763_490
        );
        let cancel = AtomicBool::new(false);
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(load(root, &cancel).is_err());
        assert!(preflight(root, &cancel).is_err());
        assert!(load_pair(root, "unknown", &cancel).is_err());
        assert_eq!(
            ids(),
            [
                "dettato",
                "dettato-evidence",
                "dettato-grouper",
                "dettato-drums"
            ]
        );
        // Bound the live raw asset bytes in the serial loader (not RSS).
        assert_eq!(
            MODELS.iter().map(|m| m.config.0 + m.weights.0).max(),
            Some(61_228_867)
        );
        let path = root.join("Cargo.toml");
        let size = fs::metadata(&path).unwrap().len() as usize;
        assert!(read(&path, (size, MODELS[0].config.1), &cancel).is_err());
        assert!(read(&path, (size + 1, MODELS[0].config.1), &cancel).is_err());
        cancel.store(true, std::sync::atomic::Ordering::Release);
        assert_eq!(load(root, &cancel).err().as_deref(), Some(crate::CANCELLED));
        assert_eq!(
            load_pair(root, "dettato", &cancel).err().as_deref(),
            Some(crate::CANCELLED)
        );
        assert_eq!(
            preflight(root, &cancel).err().as_deref(),
            Some(crate::CANCELLED)
        );
    }
}
