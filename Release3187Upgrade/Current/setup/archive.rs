//! Authenticate the original local Portable before parsing its bounded ZIP.
use super::{model, zip};
use crate::signed::{self, Schema};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

pub fn bad(text: impl Into<String>) -> io::Error {
    io::Error::other(text.into())
}

pub fn text(path: &Path) -> io::Result<String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| bad("Путь не представим в Unicode."))
}

pub fn absolute(path: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err(bad(
            "Укажите полный путь без '..' и относительных переходов.",
        ));
    }
    if path.exists() {
        if std::fs::symlink_metadata(path)?.file_attributes() & 0x400 != 0 {
            return Err(bad("Ссылки и точки повторного анализа в пути запрещены."));
        }
        let parent = if path.is_dir() {
            path
        } else {
            path.parent().ok_or_else(|| bad("Нет каталога пути."))?
        };
        let _pins = signed::pin_directory(parent)
            .ok_or_else(|| bad("Ссылки и точки повторного анализа в пути запрещены."))?;
        return std::fs::canonicalize(path);
    }
    let parent = path
        .parent()
        .ok_or_else(|| bad("Нет родительского каталога."))?;
    let name = path.file_name().ok_or_else(|| bad("Не указан каталог."))?;
    Ok(absolute(parent)?.join(name))
}

pub fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut file = open(path, limit)?;
    let length = file.metadata()?.len();
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length as usize)
        .map_err(|_| bad("Недостаточно памяти для локального пакета."))?;
    (&mut file).take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != length {
        return Err(bad("Размер файла изменился при чтении."));
    }
    Ok(bytes)
}

pub(super) fn open(path: &Path, limit: u64) -> io::Result<File> {
    let file = File::options()
        .read(true)
        .share_mode(1)
        .custom_flags(0x0020_0000)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || !(1..=limit).contains(&meta.len())
    {
        return Err(bad("Недопустимый тип или размер входного файла."));
    }
    Ok(file)
}

pub fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

pub fn fields(portable: &Path) -> io::Result<[String; 6]> {
    Ok([
        crate::native::ANCHOR.to_owned(),
        text(&sidecar(portable, ".key"))?,
        text(&sidecar(portable, ".pnup4"))?,
        text(&sidecar(portable, ".sig"))?,
        text(portable)?,
        "0".to_owned(),
    ])
}

pub struct Package {
    pub verified: signed::Verified,
    pub schema: Schema,
    pub bytes: Vec<u8>,
    pub manifest: Vec<u8>,
    pub signature: Vec<u8>,
    pub public: Vec<u8>,
    pub members: BTreeMap<String, Vec<u8>>,
    // No writable sharing until the plan has finished or been discarded.
    _pins: Vec<File>,
}

fn inventory(members: &BTreeMap<String, Vec<u8>>) -> io::Result<(Schema, String)> {
    let schema = Schema::detect(members.keys().map(String::as_str))
        .filter(|schema| matches!(schema, Schema::Legacy8 | Schema::Fonts15))
        .ok_or_else(|| bad("Неполный или неизвестный состав программы."))?;
    if !schema.build_matches(&members["build.json"]) {
        return Err(bad("Описание сборки не совпадает с составом программы."));
    }
    let mut ledger = String::from(schema.inventory_header());
    for &(name, _) in schema.payloads() {
        let data = &members[name];
        let digest = signed::hex(data).ok_or_else(|| bad("Ошибка SHA-256."))?;
        if !schema.font_matches(name, data.len() as u64, &digest) {
            return Err(bad(format!(
                "Недопустимый размер или изменённый ресурс программы: {name}"
            )));
        }
        ledger.push_str(&format!("{digest}  {name}\n"));
    }
    Ok((schema, ledger))
}

pub fn inspect(source: &Path) -> io::Result<Package> {
    if crate::native::ANCHOR.is_empty() {
        return Err(bad(model::UNCONFIGURED));
    }
    let source = absolute(source)?;
    let parent = source.parent().ok_or_else(|| bad("Нет каталога пакета."))?;
    let mut pins =
        signed::pin_directory(parent).ok_or_else(|| bad("Каталог пакета содержит ссылку."))?;
    let fields = fields(&source)?;
    for (name, maximum) in [
        (&fields[1], 384),
        (&fields[2], 1024),
        (&fields[3], 384),
        (&fields[4], 512 << 20),
    ] {
        pins.push(open(Path::new(name), maximum)?);
    }
    let verified = signed::inspect(&fields).ok_or_else(|| bad("Подпись или назначение локального пакета не совпадает с доверенным каналом. Нужен исходный Portable с его .key, .pnup4 и .sig; наружные Full/Update не подписаны."))?;
    let bytes = read(&source, verified.length)?;
    if signed::hex(&bytes).as_deref() != Some(&verified.package) {
        return Err(bad("Изменился подписанный архив."));
    }
    let members = zip::read_software(&bytes).map_err(bad)?;
    let (schema, ledger) = inventory(&members)?;
    if signed::hex(ledger.as_bytes()).as_deref() != Some(&verified.inventory) {
        return Err(bad(
            "Состав программы отличается от подписанного перечня файлов.",
        ));
    }
    Ok(Package {
        verified,
        schema,
        bytes,
        members,
        manifest: read(Path::new(&fields[2]), 1024)?,
        signature: read(Path::new(&fields[3]), 384)?,
        public: read(Path::new(&fields[1]), 384)?,
        _pins: pins,
    })
}

pub fn retained(root: &Path, package: &str) -> PathBuf {
    root.join("packages").join(package).join("portable.zip")
}

pub fn pinned(root: &Path, package: &str) -> io::Result<(signed::Verified, Vec<File>)> {
    if crate::native::ANCHOR.is_empty() {
        return Err(bad(model::UNCONFIGURED));
    }
    let fields = fields(&retained(root, package))?;
    signed::pinned(&fields, &text(&root.join("releases").join(package))?)
        .ok_or_else(|| bad("Сохранённый пакет, подпись или файлы установленной версии изменились."))
}

#[cfg(test)]
pub(super) fn test_members(schema: Schema) -> BTreeMap<String, Vec<u8>> {
    let mut members: BTreeMap<_, _> = schema
        .payloads()
        .iter()
        .map(|(name, _)| (name.to_string(), b"setup payload\n".to_vec()))
        .collect();
    members.insert("build.json".into(), b"{}\n".to_vec());
    if schema == Schema::Fonts15 {
        macro_rules! asset {
            ($name:literal) => {
                (
                    concat!("fonts/", $name),
                    include_bytes!(concat!(
                        "../../../Release3180/Overlay/files/Tower Unite Instrument Autoplayer/GUI/Assets/Fonts3180/",
                        $name
                    )) as &[u8],
                )
            };
        }
        let assets = [
            asset!("Manrope-Bold.ttf"),
            asset!("Manrope-OFL.txt"),
            asset!("Manrope-Regular.ttf"),
            asset!("Manrope-SemiBold.ttf"),
            asset!("Unbounded-Medium.ttf"),
            asset!("Unbounded-OFL.txt"),
            asset!("font-provenance.json"),
        ];
        let fields: Vec<_> = assets
            .iter()
            .map(|(name, bytes)| format!("\"{name}\":\"{}\"", signed::hex(bytes).unwrap()))
            .collect();
        for (name, bytes) in assets {
            members.insert(name.into(), bytes.to_vec());
        }
        members.insert(
            "build.json".into(),
            format!(
                "{{\"portable_schema\":\"{}\",\"font_assets\":{{{}}}}}\n",
                schema.name(),
                fields.join(",")
            )
            .into_bytes(),
        );
    }
    members
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn software_setup_inventory_preserves_legacy_and_binds_all_seven_fonts() {
        // Independent Python hashlib frames pin the old eight-member order
        // and the new seven-font insertion before SHA256SUMS.txt.
        for (schema, header, expected) in [
            (
                Schema::Legacy8,
                "PNFILES2\n",
                "7ed75881a668e336186598f49ac50a233e6e944c02f83aa8bec60de04fb3981a",
            ),
            (
                Schema::Fonts15,
                "PNFILES3\n",
                "e9ef3cb8140f0fa24666600e484636b04c6c3a25bb422134594fc5d67ef7770c",
            ),
        ] {
            let members = test_members(schema);
            let (observed, ledger) = inventory(&members).unwrap();
            assert_eq!(observed, schema);
            assert!(ledger.starts_with(header));
            assert_eq!(ledger.lines().count(), members.len() + 1);
            assert!(ledger.ends_with("  SHA256SUMS.txt\n"));
            assert_eq!(signed::hex(ledger.as_bytes()).as_deref(), Some(expected));
        }
    }

    #[test]
    fn software_setup_inventory_rejects_changed_missing_extra_and_mislabeled_fonts() {
        let original = test_members(Schema::Fonts15);
        let mut changed = original.clone();
        changed.get_mut("fonts/Manrope-Regular.ttf").unwrap()[100] ^= 1;
        assert!(inventory(&changed).is_err());
        let mut changed = original.clone();
        changed.get_mut("fonts/Unbounded-OFL.txt").unwrap().pop();
        assert!(inventory(&changed).is_err());
        for name in ["fonts/Manrope-Bold.ttf", "fonts/font-provenance.json"] {
            let mut changed = original.clone();
            changed.remove(name);
            assert!(inventory(&changed).is_err());
        }
        for name in [
            "fonts/other.ttf",
            "fonts/",
            "fonts/deeper/other.ttf",
            "Other.txt",
        ] {
            let mut changed = original.clone();
            changed.insert(name.into(), b"unlisted bytes".to_vec());
            assert!(inventory(&changed).is_err());
        }
        let mut changed = original.clone();
        changed.insert("build.json".into(), b"{}\n".to_vec());
        assert!(inventory(&changed).is_err());
        let mut legacy = test_members(Schema::Legacy8);
        legacy.insert("build.json".into(), original["build.json"].clone());
        assert!(inventory(&legacy).is_err());
        assert!(inventory(&test_members(Schema::Historical6)).is_err());
    }
}
