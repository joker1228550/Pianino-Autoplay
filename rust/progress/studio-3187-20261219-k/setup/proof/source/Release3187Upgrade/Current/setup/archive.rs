//! Authenticate the original local Portable before parsing its bounded ZIP.
use super::{model, zip};
use crate::signed;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

pub const NAMES: [&str; 8] = [
    "Pianino_Studio.exe",
    "pianino-profile.exe",
    "bank.bin",
    "WebView2Loader.dll",
    "README_RU.txt",
    "build.json",
    "THIRD_PARTY_NOTICES.txt",
    "SHA256SUMS.txt",
];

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

fn open(path: &Path, limit: u64) -> io::Result<File> {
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
    pub bytes: Vec<u8>,
    pub manifest: Vec<u8>,
    pub signature: Vec<u8>,
    pub public: Vec<u8>,
    pub members: BTreeMap<String, Vec<u8>>,
    // No writable sharing until the plan has finished or been discarded.
    _pins: Vec<File>,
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
    let mut ledger = String::from("PNFILES2\n");
    for name in NAMES {
        let data = members
            .get(name)
            .ok_or_else(|| bad("Неполный состав программы."))?;
        ledger.push_str(&format!(
            "{}  {name}\n",
            signed::hex(data).ok_or_else(|| bad("Ошибка SHA-256."))?
        ));
    }
    if signed::hex(ledger.as_bytes()).as_deref() != Some(&verified.inventory) {
        return Err(bad("Состав программы отличается от подписанного PNFILES2."));
    }
    Ok(Package {
        verified,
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
