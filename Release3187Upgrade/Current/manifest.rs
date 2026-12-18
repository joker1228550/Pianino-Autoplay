//! Explicit PNUP4 / PNFILES2 contract for the current eight-file Portable.
//! This internal-test signature covers the exact inner Portable, not the
//! unsigned Full/Update transport envelope or a production publisher channel.

pub const PAYLOADS: [(&str, u64); 8] = [
    ("Pianino_Studio.exe", 64 << 20),
    ("pianino-profile.exe", 64 << 20),
    ("bank.bin", 128 << 20),
    ("WebView2Loader.dll", 2 << 20),
    ("README_RU.txt", 64 << 10),
    ("build.json", 64 << 10),
    ("THIRD_PARTY_NOTICES.txt", 256 << 10),
    ("SHA256SUMS.txt", 4 << 10),
];
pub const INVENTORY_HEADER: &str = "PNFILES2\n";
pub const TOTAL_LIMIT: u64 = 256 << 20;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Verified {
    pub sequence: u64,
    pub build: String,
    pub length: u64,
    pub package: String,
    pub inventory: String,
}

impl Verified {
    pub fn receipt(&self) -> String {
        format!("VERIFIED {} {} {}", self.sequence, self.build, self.package)
    }
}

pub fn lower_hex(text: &str, length: usize) -> bool {
    text.len() == length
        && text
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub fn decimal(text: &str) -> Option<u64> {
    let value = text.parse::<u64>().ok()?;
    (value.to_string() == text).then_some(value)
}

// The caller verifies the original bytes with the pinned public key before
// accepting this parsed result. Do not trim, normalize newlines or accept PNUP3.
pub fn parse(raw: &[u8], trusted: &str, floor: u64) -> Option<Verified> {
    if raw.is_empty() || raw.len() > 1024 || !lower_hex(trusted, 64) {
        return None;
    }
    let fields: Vec<_> = std::str::from_utf8(raw).ok()?.split('\n').collect();
    let [
        "PNUP4",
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
        package,
        inventory,
        "",
    ] = fields.as_slice()
    else {
        return None;
    };
    let sequence = decimal(sequence)?;
    let length = decimal(length)?;
    if *kid != trusted
        || sequence <= floor
        || !(1..=512 << 20).contains(&length)
        || !lower_hex(build, 40)
        || !lower_hex(package, 64)
        || !lower_hex(inventory, 64)
    {
        return None;
    }
    Some(Verified {
        sequence,
        build: build.to_string(),
        length,
        package: package.to_string(),
        inventory: inventory.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(sequence: &str) -> String {
        format!(
            "PNUP4\nPianinoStudio.Rust\nwindows-x86_64\ninternal-test\nportable\n3.18.7\nRSA3072-SHA256-PKCS1\n{}\n{sequence}\n{}\n27109678\n{}\n{}\n",
            "a".repeat(64),
            "b".repeat(40),
            "c".repeat(64),
            "d".repeat(64)
        )
    }

    #[test]
    fn schema_purpose_key_sequence_and_exact_bytes_are_not_interchangeable() {
        let key = "a".repeat(64);
        let valid = sample("12");
        let value = parse(valid.as_bytes(), &key, 11).unwrap();
        assert_eq!(value.sequence, 12);
        assert!(parse(valid.as_bytes(), &key, 12).is_none());
        assert!(parse(valid.as_bytes(), &"e".repeat(64), 11).is_none());
        for bad in [
            sample("012"),
            sample("+12"),
            sample("0"),
            valid.replace("PNUP4", "PNUP3"),
            valid.replace("portable", "update"),
            valid.replace("internal-test", "production"),
            valid.replace('\n', "\r\n"),
            valid.trim_end().to_owned(),
            format!("{valid}\n"),
            valid.replace(&"c".repeat(64), &"C".repeat(64)),
        ] {
            assert!(parse(bad.as_bytes(), &key, 0).is_none(), "{bad:?}");
        }
        assert!(parse(sample("18446744073709551616").as_bytes(), &key, 0).is_none());
    }

    #[test]
    fn current_build_and_browser_payloads_have_separate_bounded_contract() {
        let names: Vec<_> = PAYLOADS.iter().map(|(name, _)| *name).collect();
        assert_eq!(names.len(), 8);
        assert_eq!(names[3], "WebView2Loader.dll");
        assert_eq!(names[6], "THIRD_PARTY_NOTICES.txt");
        let limit = |name| PAYLOADS.iter().find(|(n, _)| *n == name).unwrap().1;
        assert!((9117..=65536).contains(&limit("build.json")));
        assert!(limit("THIRD_PARTY_NOTICES.txt") >= 49140);
        assert!(PAYLOADS.iter().all(|(_, maximum)| *maximum <= TOTAL_LIMIT));
        assert_eq!(INVENTORY_HEADER, "PNFILES2\n");
    }
}
