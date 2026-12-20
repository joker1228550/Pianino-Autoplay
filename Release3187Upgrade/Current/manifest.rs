//! Explicit PNUP4 inventories. Current readers select exact eight/fifteen-file
//! contracts; the six-file historical inventory requires an explicit path.
//! This internal-test signature covers the exact inner Portable, not the
//! unsigned Full/Update transport envelope or a production publisher channel.

#[allow(dead_code)]
#[path = "../../rust/crates/midi/src/legacy/json/reader.rs"]
mod json;

pub const LEGACY_PAYLOADS: [(&str, u64); 8] = [
    ("Pianino_Studio.exe", 64 << 20),
    ("pianino-profile.exe", 64 << 20),
    ("bank.bin", 128 << 20),
    ("WebView2Loader.dll", 2 << 20),
    ("README_RU.txt", 64 << 10),
    ("build.json", 64 << 10),
    ("THIRD_PARTY_NOTICES.txt", 256 << 10),
    ("SHA256SUMS.txt", 4 << 10),
];
pub const HISTORICAL_PAYLOADS: [(&str, u64); 6] = [
    ("Pianino_Studio.exe", 64 << 20),
    ("pianino-profile.exe", 64 << 20),
    ("bank.bin", 128 << 20),
    ("README_RU.txt", 64 << 10),
    ("build.json", 8 << 10),
    ("SHA256SUMS.txt", 2 << 10),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FontAsset {
    pub name: &'static str,
    pub bytes: u64,
    pub digest: &'static str,
}

// The provenance document describes these bytes; it cannot authorize a new
// font or license. Keep this sorted order identical to rust_contract.py.
pub const FONT_ASSETS: [FontAsset; 7] = [
    FontAsset {
        name: "fonts/Manrope-Bold.ttf",
        bytes: 146104,
        digest: "484d10f0683e9e9f588de978f70cd3ad17cb3522bc0ca6efc4491c83429d323c",
    },
    FontAsset {
        name: "fonts/Manrope-OFL.txt",
        bytes: 4387,
        digest: "58172e0c0fac2cda8a37b348164bb55e44b0e69051e557e92b1d3f6910141f7b",
    },
    FontAsset {
        name: "fonts/Manrope-Regular.ttf",
        bytes: 143112,
        digest: "d23d6eedf51dd495138aa1a83588027d4a63549cdfcc2fa5e0d8e84e09cf4cb1",
    },
    FontAsset {
        name: "fonts/Manrope-SemiBold.ttf",
        bytes: 145104,
        digest: "f43edb46a08e1538413ea2383ef01ed93cdab191a2c57d2489d9590985858cf7",
    },
    FontAsset {
        name: "fonts/Unbounded-Medium.ttf",
        bytes: 344508,
        digest: "8ace04d59ab94e4dee1013a7ff336c1fc50bf14eaa0dac6dc4517ff591a56831",
    },
    FontAsset {
        name: "fonts/Unbounded-OFL.txt",
        bytes: 4383,
        digest: "37a475d6c62e6a536d5bd1f617f975368e47a1469da28a13f069f9774fa2cb23",
    },
    FontAsset {
        name: "fonts/font-provenance.json",
        bytes: 2750,
        digest: "6951f45b67c4566bb9fbdd24facdb90d6ba8dde50bfa2f017af497b520b3840a",
    },
];

pub const PAYLOADS: [(&str, u64); 15] = [
    LEGACY_PAYLOADS[0],
    LEGACY_PAYLOADS[1],
    LEGACY_PAYLOADS[2],
    LEGACY_PAYLOADS[3],
    LEGACY_PAYLOADS[4],
    LEGACY_PAYLOADS[5],
    LEGACY_PAYLOADS[6],
    (FONT_ASSETS[0].name, 1 << 20),
    (FONT_ASSETS[1].name, 16 << 10),
    (FONT_ASSETS[2].name, 1 << 20),
    (FONT_ASSETS[3].name, 1 << 20),
    (FONT_ASSETS[4].name, 1 << 20),
    (FONT_ASSETS[5].name, 16 << 10),
    (FONT_ASSETS[6].name, 16 << 10),
    LEGACY_PAYLOADS[7],
];
pub const TOTAL_LIMIT: u64 = 256 << 20;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Schema {
    Historical6,
    Legacy8,
    Fonts15,
}

impl Schema {
    pub fn name(self) -> &'static str {
        match self {
            Self::Historical6 => "pianino-rust-portable-6-v1",
            Self::Legacy8 => "pianino-rust-portable-8-v1",
            Self::Fonts15 => "pianino-rust-portable-15-v1",
        }
    }

    pub fn inventory_header(self) -> &'static str {
        match self {
            Self::Historical6 => "PNFILES1\n",
            Self::Legacy8 => "PNFILES2\n",
            Self::Fonts15 => "PNFILES3\n",
        }
    }

    pub fn payloads(self) -> &'static [(&'static str, u64)] {
        match self {
            Self::Historical6 => &HISTORICAL_PAYLOADS,
            Self::Legacy8 => &LEGACY_PAYLOADS,
            Self::Fonts15 => &PAYLOADS,
        }
    }

    fn matches(self, names: &[&str]) -> bool {
        names.len() == self.payloads().len()
            && self
                .payloads()
                .iter()
                .all(|(name, _)| names.iter().filter(|found| *found == name).count() == 1)
    }

    pub fn detect<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        let names: Vec<_> = names.into_iter().take(PAYLOADS.len() + 1).collect();
        [Self::Legacy8, Self::Fonts15]
            .into_iter()
            .find(|schema| schema.matches(&names))
    }

    pub fn detect_historical6<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        let names: Vec<_> = names
            .into_iter()
            .take(HISTORICAL_PAYLOADS.len() + 1)
            .collect();
        Self::Historical6
            .matches(&names)
            .then_some(Self::Historical6)
    }

    /// All files obey their original bounds. Font bytes additionally have
    /// an independent exact release pin, including licenses and provenance.
    pub fn font_matches(self, name: &str, bytes: u64, digest: &str) -> bool {
        let Some((_, maximum)) = self.payloads().iter().find(|(n, _)| *n == name) else {
            return false;
        };
        (1..=*maximum).contains(&bytes)
            && lower_hex(digest, 64)
            && FONT_ASSETS
                .iter()
                .find(|asset| asset.name == name)
                .is_none_or(|asset| {
                    self == Self::Fonts15 && bytes == asset.bytes && digest == asset.digest
                })
    }

    /// Read only the schema/font binding. Other build fields remain valid
    /// JSON extensions; none can authorize a different payload or font pin.
    pub fn build_matches(self, raw: &[u8]) -> bool {
        let maximum = self
            .payloads()
            .iter()
            .find(|(name, _)| *name == "build.json")
            .unwrap()
            .1;
        if raw.is_empty() || raw.len() as u64 > maximum {
            return false;
        }
        let Ok(text) = std::str::from_utf8(raw) else {
            return false;
        };
        let mut reader = json::Reader::new(text);
        let required: &[&str] = if self == Self::Fonts15 {
            &["portable_schema", "font_assets"]
        } else {
            &[]
        };
        reader
            .object(required, |reader, name| {
                match name {
                    "portable_schema" if reader.string()? == self.name() => (),
                    "font_assets" if self == Self::Fonts15 => {
                        let names: Vec<_> = FONT_ASSETS.iter().map(|asset| asset.name).collect();
                        reader.object(&names, |reader, name| {
                            let asset = FONT_ASSETS
                                .iter()
                                .find(|asset| asset.name == name)
                                .ok_or("Неизвестный шрифт")?;
                            (reader.string()? == asset.digest)
                                .then_some(())
                                .ok_or("Другой шрифт")
                        })?;
                    }
                    "portable_schema" | "font_assets" => return Err("Другая схема пакета"),
                    _ => reader.skip(0)?,
                }
                Ok(())
            })
            .and_then(|()| reader.finish())
            .is_ok()
    }
}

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
        assert_eq!(names.len(), 15);
        assert_eq!(names[3], "WebView2Loader.dll");
        assert_eq!(names[6], "THIRD_PARTY_NOTICES.txt");
        assert_eq!(&PAYLOADS[..7], &LEGACY_PAYLOADS[..7]);
        assert_eq!(&names[7..14], FONT_ASSETS.map(|asset| asset.name));
        assert!(names[7..14].windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(names[14], "SHA256SUMS.txt");
        let limit = |name| PAYLOADS.iter().find(|(n, _)| *n == name).unwrap().1;
        assert!((9117..=65536).contains(&limit("build.json")));
        assert!(limit("THIRD_PARTY_NOTICES.txt") >= 49140);
        assert!(PAYLOADS.iter().all(|(_, maximum)| *maximum <= TOTAL_LIMIT));
        assert_eq!(Schema::Fonts15.inventory_header(), "PNFILES3\n");
        assert_eq!(Schema::Legacy8.inventory_header(), "PNFILES2\n");
        assert_eq!(Schema::Historical6.inventory_header(), "PNFILES1\n");
        assert_eq!(
            HISTORICAL_PAYLOADS[4..],
            [("build.json", 8 << 10), ("SHA256SUMS.txt", 2 << 10)]
        );
    }

    #[test]
    fn exact_sets_select_a_schema_and_historical_six_needs_explicit_reading() {
        for schema in [Schema::Legacy8, Schema::Fonts15] {
            let names: Vec<_> = schema.payloads().iter().map(|(name, _)| *name).collect();
            assert_eq!(Schema::detect(names.iter().copied()), Some(schema));
            assert_eq!(Schema::detect(names.iter().copied().rev()), Some(schema));
            for index in 0..names.len() {
                let mut bad = names.clone();
                bad.remove(index);
                assert!(Schema::detect(bad).is_none());
                let mut bad = names.clone();
                bad[index] = "fonts/other.ttf";
                assert!(Schema::detect(bad).is_none());
            }
            let mut duplicate = names.clone();
            duplicate[0] = names[1];
            assert!(Schema::detect(duplicate).is_none());
            assert!(Schema::detect_historical6(names).is_none());
        }
        let names = HISTORICAL_PAYLOADS.map(|(name, _)| name);
        assert!(Schema::detect(names).is_none());
        assert_eq!(Schema::detect_historical6(names), Some(Schema::Historical6));
    }

    fn font_build() -> String {
        let bindings = FONT_ASSETS
            .iter()
            .map(|asset| format!("\"{}\":\"{}\"", asset.name, asset.digest))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"portable_schema\":\"{}\",\"font_assets\":{{{bindings}}},\"other\":[true,{{\"nested\":null}}]}}",
            Schema::Fonts15.name()
        )
    }

    #[test]
    fn fonts_require_exact_metadata_and_cannot_masquerade_as_legacy() {
        let valid = font_build();
        assert!(Schema::Fonts15.build_matches(valid.as_bytes()));
        assert!(!Schema::Legacy8.build_matches(valid.as_bytes()));
        assert!(Schema::Legacy8.build_matches(br#"{"commit":"legacy"}"#));
        assert!(
            Schema::Legacy8.build_matches(br#"{"portable_schema":"pianino-rust-portable-8-v1"}"#)
        );
        for bad in [
            "{}".to_owned(),
            valid.replace("portable-15", "portable-8"),
            valid.replace("font_assets", "fonts"),
            valid.replace(FONT_ASSETS[0].digest, &"0".repeat(64)),
            valid.replace(FONT_ASSETS[0].name, "fonts/other.ttf"),
            valid.replace("\"font_assets\":{", "\"font_assets\":{\"extra\":\"value\","),
            valid.replace("\"other\":", "\"font_assets\":{},\"other\":"),
            format!("{valid} false"),
        ] {
            assert!(!Schema::Fonts15.build_matches(bad.as_bytes()), "{bad}");
        }
        for asset in FONT_ASSETS {
            let pair = format!("\"{}\":\"{}\"", asset.name, asset.digest);
            let bad = valid
                .replace(&format!("{pair},"), "")
                .replace(&format!(",{pair}"), "");
            assert_ne!(bad, valid);
            assert!(!Schema::Fonts15.build_matches(bad.as_bytes()));
        }
        assert!(!Schema::Legacy8.build_matches(br#"{"font_assets":{}}"#));
    }

    #[test]
    fn independent_font_pins_include_licenses_and_provenance() {
        for asset in FONT_ASSETS {
            assert!(Schema::Fonts15.font_matches(asset.name, asset.bytes, asset.digest));
            assert!(!Schema::Legacy8.font_matches(asset.name, asset.bytes, asset.digest));
            assert!(!Schema::Fonts15.font_matches(asset.name, asset.bytes + 1, asset.digest));
            assert!(!Schema::Fonts15.font_matches(asset.name, asset.bytes, &"0".repeat(64)));
        }
        for name in [
            "fonts/",
            "fonts/../Manrope-Bold.ttf",
            "fonts/sub/Manrope-Bold.ttf",
            "fonts/manrope-bold.ttf",
            "fonts/unlisted.ttf",
        ] {
            assert!(!Schema::Fonts15.font_matches(name, 1, &"0".repeat(64)));
        }
        assert!(Schema::Fonts15.font_matches("Pianino_Studio.exe", 1, &"a".repeat(64)));
        assert!(!Schema::Fonts15.font_matches("Pianino_Studio.exe", 0, &"a".repeat(64)));
    }
}
