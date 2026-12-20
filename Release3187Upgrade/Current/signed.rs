//! PNUP4 internal-test verifier for exact eight/fifteen-file Portables.
//! The caller supplies a trusted anchor and minimum release sequence. The
//! unsigned Full/Update outer archive is checked separately by the packager.
#[path = "manifest.rs"]
mod manifest;
pub use manifest::{Schema, Verified};
use std::ffi::c_void;
use std::fs::File;
use std::io::Read;
use std::ptr::{null, null_mut};

type Handle = *mut c_void;

#[repr(C)]
struct Padding {
    name: *const u16,
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(
        out: *mut Handle,
        name: *const u16,
        provider: *const u16,
        flags: u32,
    ) -> i32;
    fn BCryptCloseAlgorithmProvider(handle: Handle, flags: u32) -> i32;
    fn BCryptHash(
        alg: Handle,
        secret: *const u8,
        key_len: u32,
        data: *const u8,
        len: u32,
        digest: *mut u8,
        n: u32,
    ) -> i32;
    fn BCryptImportKeyPair(
        alg: Handle,
        parent: Handle,
        kind: *const u16,
        key: *mut Handle,
        bytes: *const u8,
        len: u32,
        flags: u32,
    ) -> i32;
    fn BCryptDestroyKey(handle: Handle) -> i32;
    fn BCryptVerifySignature(
        key: Handle,
        info: *const Padding,
        hash: *const u8,
        n: u32,
        sig: *const u8,
        size: u32,
        flags: u32,
    ) -> i32;
}

fn wide(name: &str) -> Vec<u16> {
    name.encode_utf16().chain(Some(0)).collect()
}

struct Algorithm(Handle);
impl Algorithm {
    fn open(name: &str) -> Option<Self> {
        let mut raw = null_mut();
        // SAFETY: local handle slot and NUL-terminated input live through the call.
        let status =
            unsafe { BCryptOpenAlgorithmProvider(&mut raw, wide(name).as_ptr(), null(), 0) };
        (status == 0 && !raw.is_null()).then(|| Self(raw))
    }
}
impl Drop for Algorithm {
    fn drop(&mut self) {
        // SAFETY: one successful open per owner.
        unsafe {
            BCryptCloseAlgorithmProvider(self.0, 0);
        }
    }
}

fn hash(data: &[u8]) -> Option<[u8; 32]> {
    let algo = Algorithm::open("SHA256")?;
    let len = u32::try_from(data.len()).ok()?;
    let mut digest = [0; 32];
    // SAFETY: SHA-256 without a secret. Both buffers are bounded by their lengths.
    let status = unsafe {
        BCryptHash(
            algo.0,
            null(),
            0,
            data.as_ptr(),
            len,
            digest.as_mut_ptr(),
            32,
        )
    };
    (status == 0).then_some(digest)
}

pub(crate) fn hex(data: &[u8]) -> Option<String> {
    Some(hash(data)?.iter().map(|b| format!("{b:02x}")).collect())
}

pub(crate) fn authentic(modulus: &[u8], payload: &[u8], signature: &[u8]) -> Option<()> {
    if modulus.len() != 384 || modulus[0] < 128 || signature.len() != 384 {
        return None;
    }
    let digest = hash(payload)?;
    let algo = Algorithm::open("RSA")?;
    let mut blob = Vec::new();
    for part in [0x31415352_u32, 3072, 3, 384, 0, 0] {
        blob.extend(part.to_le_bytes());
    }
    blob.extend([1, 0, 1]);
    blob.extend(modulus);
    let mut key = null_mut();
    let name = wide("SHA256");
    let pad = Padding {
        name: name.as_ptr(),
    };
    // SAFETY: fixed RSA1 header, exponent 65537 and exact big-endian modulus.
    // No pointer is retained by CNG. Destroy the imported key on either outcome.
    unsafe {
        if BCryptImportKeyPair(
            algo.0,
            null_mut(),
            wide("RSAPUBLICBLOB").as_ptr(),
            &mut key,
            blob.as_ptr(),
            blob.len() as u32,
            0,
        ) != 0
            || key.is_null()
        {
            return None;
        }
        let status =
            BCryptVerifySignature(key, &pad, digest.as_ptr(), 32, signature.as_ptr(), 384, 2);
        BCryptDestroyKey(key);
        (status == 0).then_some(())
    }
}

fn bounded(path: &str, limit: u64) -> Option<Vec<u8>> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || !(1..=limit).contains(&meta.len()) {
        return None;
    }
    let mut data = Vec::new();
    File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() as u64 == meta.len()).then_some(data)
}

pub(crate) fn inspect(args: &[String]) -> Option<Verified> {
    let [trusted, key_file, document, signature, zip, floor] = args else {
        return None;
    };
    let floor = manifest::decimal(floor)?;
    let key = bounded(key_file, 384)?;
    let raw = bounded(document, 1024)?;
    let verified = envelope(trusted, &key, &raw, &bounded(signature, 384)?, floor)?;
    let bytes = bounded(zip, verified.length)?;
    if bytes.len() as u64 != verified.length || hex(&bytes)? != verified.package {
        return None;
    }
    Some(verified)
}

/// The exact same authentication boundary is used before network acquisition
/// and before local ZIP inspection. The caller supplies its compiled anchor;
/// metadata can neither replace that anchor nor authorize unsigned ZIP bytes.
pub(crate) fn envelope(
    trusted: &str,
    key: &[u8],
    raw: &[u8],
    signature: &[u8],
    floor: u64,
) -> Option<Verified> {
    if key.len() != 384 || raw.is_empty() || raw.len() > 1024 || hex(key)? != trusted {
        return None;
    }
    authentic(key, raw, signature)?;
    manifest::parse(raw, trusted, floor)
}

pub(crate) fn pin_directory(path: &std::path::Path) -> Option<Vec<File>> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    if !path.is_absolute()
        || path.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
    {
        return None;
    }
    let mut locks = Vec::new();
    // Pin every ancestor, not just the final directory. A junction above
    // a correctly hashed executable must not redirect its launch later.
    for ancestor in path.ancestors().filter(|p| p.has_root()) {
        let file = File::options()
            .read(true)
            .share_mode(3)
            .custom_flags(0x0020_0000 | 0x0200_0000)
            .open(ancestor)
            .ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
            return None;
        }
        locks.push(file);
    }
    Some(locks)
}

fn pin_file(path: &std::path::Path) -> Option<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let file = File::options()
        .read(true)
        .share_mode(1)
        .custom_flags(0x0020_0000)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    (meta.is_file() && meta.file_attributes() & 0x400 == 0).then_some(file)
}

/// Retain the signed package, inputs, every staged payload and their path
/// ancestors until the child exits. File hashes come from these exact handles.
pub(crate) fn pinned(args: &[String], folder: &str) -> Option<(Verified, Vec<File>)> {
    use std::path::Path;
    if args.len() != 6 {
        return None;
    }
    let root = Path::new(folder);
    let mut locks = pin_directory(root)?;
    for path in &args[1..5] {
        let path = Path::new(path);
        locks.extend(pin_directory(path.parent()?)?);
        locks.push(pin_file(path)?);
    }
    let verified = inspect(args)?;
    let mut names = Vec::new();
    let mut fonts_seen = false;
    for (index, entry) in std::fs::read_dir(root).ok()?.enumerate() {
        if index > manifest::LEGACY_PAYLOADS.len() {
            return None;
        }
        let entry = entry.ok()?;
        let name = entry.file_name();
        let name = name.to_str()?;
        if name == "fonts" {
            if fonts_seen {
                return None;
            }
            fonts_seen = true;
            // The child itself is pinned before following any of its paths.
            // A root lease alone would not prevent renaming this directory.
            let fonts = root.join("fonts");
            locks.extend(pin_directory(&fonts)?);
            for (index, child) in std::fs::read_dir(&fonts).ok()?.enumerate() {
                if index >= manifest::FONT_ASSETS.len() {
                    return None;
                }
                let child = child.ok()?;
                let name = child.file_name();
                let name = format!("fonts/{}", name.to_str()?);
                if !manifest::FONT_ASSETS.iter().any(|asset| asset.name == name) {
                    return None;
                }
                names.push(name);
            }
        } else if manifest::LEGACY_PAYLOADS
            .iter()
            .any(|(allowed, _)| *allowed == name)
        {
            names.push(name.to_owned());
        } else {
            return None;
        }
    }
    let schema = Schema::detect(names.iter().map(String::as_str))?;
    if (schema == Schema::Fonts15) != fonts_seen {
        return None;
    }
    let mut total = 0_u64;
    let mut ledger = String::from(schema.inventory_header());
    for &(name, limit) in schema.payloads() {
        let mut file = pin_file(&root.join(name))?;
        let len = file.metadata().ok()?.len();
        total = total.checked_add(len)?;
        if !(1..=limit).contains(&len) || total > manifest::TOTAL_LIMIT {
            return None;
        }
        let mut data = Vec::new();
        (&mut file).take(len + 1).read_to_end(&mut data).ok()?;
        if data.len() as u64 != len {
            return None;
        }
        let digest = hex(&data)?;
        if !schema.font_matches(name, len, &digest)
            || name == "build.json" && !schema.build_matches(&data)
        {
            return None;
        }
        ledger.push_str(&format!("{digest}  {name}\n"));
        locks.push(file);
    }
    if hex(ledger.as_bytes())? != verified.inventory {
        return None;
    }
    Some((verified, locks))
}

fn hold(args: &[String], folder: &str) -> Option<()> {
    use std::io::Write;
    let (verified, locks) = pinned(args, folder)?;
    let mut output = std::io::stdout().lock();
    writeln!(output, "{}", verified.receipt()).ok()?;
    output.flush().ok()?;
    let mut token = [0];
    std::io::stdin().read_exact(&mut token).ok()?;
    drop(locks);
    (token == [1]).then_some(())
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [mode, folder, rest @ ..] = args.as_slice()
        && mode == "--hold"
    {
        if hold(rest, folder).is_none() {
            std::process::exit(3);
        }
        return;
    }
    match inspect(&args) {
        Some(verified) => println!("{}", verified.receipt()),
        None => std::process::exit(3),
    }
}
