//! Test channel only. Detached internal manifest verification, no installation.
//! Trust anchor and high-water mark come from the caller, never from the ZIP.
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

fn hex(data: &[u8]) -> Option<String> {
    Some(hash(data)?.iter().map(|b| format!("{b:02x}")).collect())
}

fn authentic(modulus: &[u8], payload: &[u8], signature: &[u8]) -> Option<()> {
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

fn inspect(args: &[String]) -> Option<(String, String)> {
    let [trusted, key_file, manifest, signature, zip, floor] = args else {
        return None;
    };
    let key = bounded(key_file, 384)?;
    if hex(&key)? != *trusted {
        return None;
    }
    let raw = bounded(manifest, 1024)?;
    authentic(&key, &raw, &bounded(signature, 384)?)?;
    // Read fields only after verifying the exact bytes, including the final LF.
    let fields: Vec<_> = std::str::from_utf8(&raw).ok()?.split('\n').collect();
    let [
        "PNUP3",
        "PianinoStudio.Rust",
        "windows-x86_64",
        "internal-test",
        "portable",
        "3.18.7",
        "RSA3072-SHA256-PKCS1",
        kid,
        sequence,
        build,
        length,
        expected,
        inventory,
        "",
    ] = fields.as_slice()
    else {
        return None;
    };
    let number = sequence.parse::<u64>().ok()?;
    let size = length.parse::<u64>().ok()?;
    if *kid != trusted.as_str()
        || number <= floor.parse::<u64>().ok()?
        || number.to_string() != *sequence
        || size.to_string() != *length
        || !(1..=512 << 20).contains(&size)
        || inventory.len() != 64
        || !inventory
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || build.len() != 40
        || !build
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return None;
    }
    let bytes = bounded(zip, size)?;
    if bytes.len() as u64 != size || hex(&bytes)? != *expected {
        return None;
    }
    let receipt = format!("VERIFIED {number} {build} {expected}");
    Some((receipt, inventory.to_string()))
}

// Keep the package and the six staged payloads read-only during the caller's
// byte comparison and child creation. The parent owns the pipe lifetime.
pub(crate) fn pinned(args: &[String], folder: &str) -> Option<(String, Vec<File>)> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::path::Path;

    fn pin(path: &Path, directory: bool) -> Option<File> {
        let file = File::options()
            .read(true)
            .share_mode(1)
            .custom_flags(0x0020_0000 | 0x0200_0000)
            .open(path)
            .ok()?;
        let meta = file.metadata().ok()?;
        if meta.file_attributes() & 0x400 != 0 || meta.is_dir() != directory {
            return None;
        }
        Some(file)
    }

    let root = Path::new(folder);
    let zip = Path::new(args.get(4)?);
    let mut locks = vec![
        pin(root.parent()?, true)?,
        pin(root, true)?,
        pin(zip.parent()?, true)?,
        pin(zip, false)?,
    ];
    let (receipt, inventory) = inspect(args)?;
    let payloads = [
        ("Pianino_Studio.exe", 64 << 20),
        ("pianino-profile.exe", 64 << 20),
        ("bank.bin", 128 << 20),
        ("README_RU.txt", 65536),
        ("build.json", 8192),
        ("SHA256SUMS.txt", 2048),
    ];
    let mut seen = 0;
    for entry in std::fs::read_dir(root).ok()? {
        let name = entry.ok()?.file_name();
        if !payloads.iter().any(|(n, _)| name == *n) {
            return None;
        }
        seen += 1;
    }
    if seen != payloads.len() {
        return None;
    }
    // Hash bytes from the exact handles held through process creation.
    // The ZIP identity alone cannot authenticate an extracted directory.
    let mut ledger = String::from("PNFILES1\n");
    for (name, limit) in payloads {
        let mut file = pin(&root.join(name), false)?;
        let len = file.metadata().ok()?.len();
        if !(1..=limit).contains(&len) {
            return None;
        }
        let mut data = Vec::new();
        (&mut file).take(len + 1).read_to_end(&mut data).ok()?;
        if data.len() as u64 != len {
            return None;
        }
        ledger.push_str(&format!("{}  {name}\n", hex(&data)?));
        locks.push(file);
    }
    if hex(ledger.as_bytes())? != inventory {
        return None;
    }
    Some((receipt, locks))
}

fn hold(args: &[String], folder: &str) -> Option<()> {
    use std::io::Write;
    let (receipt, locks) = pinned(args, folder)?;
    let mut output = std::io::stdout().lock();
    writeln!(output, "{receipt}").ok()?;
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
        Some((receipt, _)) => println!("{receipt}"),
        None => std::process::exit(3),
    }
}
