use super::*;

#[test]
fn music_transfer_zip_has_a_separate_closed_inventory_and_bounded_inflation() {
    let files = BTreeMap::from([
        ("music-transfer.manifest".into(), b"manifest".to_vec()),
        ("library.pianino.zip".into(), b"library".to_vec()),
        ("music-transfer.txt".into(), b"receipt".to_vec()),
        ("source/library.json".into(), b"{}".to_vec()),
    ]);
    let bytes = write_music_transfer(&files).unwrap();
    assert_eq!(read_music_transfer(&bytes).unwrap(), files);
    assert!(read(&bytes).is_err());
    for path in [
        "settings.json",
        "../music-transfer.manifest",
        "source/library.json/extra",
        "source/original-midi/short.mid",
        "source/metadata/ABC.json",
    ] {
        let mut extra = files.clone();
        extra.insert(path.into(), b"data".to_vec());
        assert!(write_music_transfer(&extra).is_err());
    }
    let mut budget = Budget::default();
    assert!(
        budget
            .add_as(
                "music-transfer.manifest",
                4 * MIB + 1,
                Format::MusicTransfer
            )
            .is_err()
    );
    assert!(
        budget
            .add_as("library.pianino.zip", 0, Format::MusicTransfer)
            .is_err()
    );
    budget
        .add_as("library.pianino.zip", 128 * MIB, Format::MusicTransfer)
        .unwrap();
    budget
        .add_as(
            &format!("source/original-midi/{}.mid", "a".repeat(64)),
            128 * MIB,
            Format::MusicTransfer,
        )
        .unwrap();
    assert!(
        budget
            .add_as("music-transfer.manifest", 1, Format::MusicTransfer)
            .is_err()
    );
}

#[test]
fn model_zip_store_deflate_and_envelope_share_strict_transport() {
    let compressed = hex(MODEL_DEFLATE);
    let decoded = read_models(&compressed).unwrap();
    assert_eq!(
        decoded["basic-pitch-icassp-2022.onnx"],
        b"payload".repeat(40)
    );
    let stored = write_models(&decoded).unwrap();
    assert_eq!(read_models(&stored).unwrap(), decoded);
    assert_eq!(
        read_model_envelope(&stored).unwrap(),
        read_model_envelope(&compressed).unwrap()
    );
    assert_eq!(read_model_envelope(&stored).unwrap().len(), 3);
    assert!(read(&compressed).is_err());
    assert!(read_software(&compressed).is_err());
}

#[test]
fn model_zip_bounds_names_links_and_ambiguous_layout_fail_before_payload_decode() {
    let raw = hex(MODEL_DEFLATE);
    let c = central(&raw);
    for attr in [0x10, 0x400, 0xa1ff0000] {
        let mut changed = raw.clone();
        put(&mut changed, c + 38, attr);
        assert!(read_model_envelope(&changed).is_err());
    }
    for at in [6, 8, c + 8, c + 10, c + 30, c + 34] {
        let mut changed = raw.clone();
        changed[at] ^= 1;
        assert!(read_model_envelope(&changed).is_err(), "{at}");
    }
    let mut changed = raw.clone();
    changed.extend_from_slice(b"tail");
    assert!(read_model_envelope(&changed).is_err());
    let mut changed = raw.clone();
    let at = changed.len() - 12;
    changed[at..at + 2].copy_from_slice(&15u16.to_le_bytes());
    assert!(read_model_envelope(&changed).is_err());
    let mut files = read_models(&raw).unwrap();
    for name in [
        "../models.manifest",
        "dettato/../config.json",
        "C:/models.sig",
        "models.manifest:stream",
        "MODELS.MANIFEST",
        "dettato/",
        "models.ready",
        "unknown.exe",
    ] {
        files.insert(name.into(), b"unlisted".to_vec());
        assert!(write_models(&files).is_err(), "{name}");
        files.remove(name);
    }
    let mut budget = Budget::default();
    assert!(
        budget
            .add_as("models.manifest", 16 * 1024 + 1, Format::Models)
            .is_err()
    );
    assert!(budget.add_as("models.sig", 385, Format::Models).is_err());
    assert!(budget.add_as("models.sig", 0, Format::Models).is_err());
    budget.add_as("models.manifest", 1, Format::Models).unwrap();
    assert!(budget.add_as("models.manifest", 1, Format::Models).is_err());
    budget
        .add_as("dettato/model.safetensors", 128 * MIB, Format::Models)
        .unwrap();
    assert!(
        budget
            .add_as("NOTICE.txt", 17 * 1024, Format::Models)
            .is_err()
    );
}

// Python zipfile, ZipInfo("library.json") and ZIP_DEFLATED. FIXED uses
// a non-seekable BytesIO, forcing bit 3 and a signed data descriptor.
// DYNAMIC uses a normal seekable stream with sizes in the local header.
const FIXED: &str = concat!(
    "504b0304140008000800000021000000000000000000000000000c0000006c6962726172",
    "792e6a736f6eab560acecf4b2f56b28a8ed5510a4b2d2acecccf53b232ac0500504b0708",
    "64fd14931a00000018000000504b010214031400080008000000210064fd14931a000000",
    "180000000c00000000000000000000008001000000006c6962726172792e6a736f6e504b",
    "050600000000010001003a000000540000000000",
);
const DYNAMIC: &str = concat!(
    "504b030414000000080000002100a87832bf2e000000e01500000c0000006c6962726172",
    "792e6a736f6eedc7b10900200c00b0573ca9e005824b9776d1ffbd4348b644aecaea31cf",
    "ddd961666666666666666666669fec01504b0102140314000000080000002100a87832bf",
    "2e000000e01500000c00000000000000000000008001000000006c6962726172792e6a73",
    "6f6e504b050600000000010001003a000000580000000000",
);

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn central(data: &[u8]) -> usize {
    dword(data, data.len() - 6) as usize
}

fn put(data: &mut [u8], at: usize, x: u32) {
    data[at..at + 4].copy_from_slice(&x.to_le_bytes());
}

#[test]
fn python_fixed_dynamic_and_both_descriptor_layouts() {
    assert_eq!(crc32(b"123456789"), 0xcbf43926);
    let mut zip = hex(FIXED);
    let expected = br#"{"Songs":[],"Version":1}"#;
    assert_eq!(read(&zip).unwrap()["library.json"], expected);
    let c = central(&zip);
    zip.drain(c - 16..c - 12);
    let offset = zip.len() - 6;
    put(&mut zip, offset, (c - 4) as u32);
    // UTF-8 bit and the deflate speed hints are allowed on both headers.
    zip[6] |= 2;
    zip[7] |= 8;
    zip[c - 4 + 8] |= 2;
    zip[c - 4 + 9] |= 8;
    assert_eq!(read(&zip).unwrap()["library.json"], expected);
    assert_eq!(
        read(&hex(DYNAMIC)).unwrap()["library.json"],
        b"Pianino Studio".repeat(400)
    );
}

#[test]
fn malformed_streams_and_descriptor_never_return_partial_output() {
    let zip = hex(FIXED);
    let c = central(&zip);
    for i in (c - 16..c).chain([
        0,
        6,
        8,
        14,
        18,
        22,
        26,
        28,
        30,
        42,
        c,
        c + 8,
        c + 16,
        c + 20,
        c + 24,
        c + 46,
    ]) {
        let mut bad = zip.clone();
        bad[i] ^= 1;
        assert!(read(&bad).is_err(), "byte {i}");
    }
    let zip = hex(DYNAMIC);
    let c = central(&zip);
    for size in [0, 5599, 5601, 16 * 1024 * 1024 + 1, u32::MAX] {
        let mut bad = zip.clone();
        put(&mut bad, 22, size);
        put(&mut bad, c + 24, size);
        assert!(read(&bad).is_err());
    }
    let mut stream = zip[42..c].to_vec();
    for end in 0..stream.len() {
        assert!(raw(&stream[..end], 5600).is_err());
    }
    stream.push(0);
    assert!(raw(&stream, 5600).is_err());
    assert!(raw(&stream, usize::MAX).is_err());
    assert!(raw(&[7], 0).is_err()); // BTYPE 3
    assert_eq!(raw(&[1, 0, 0, 255, 255], 0).unwrap(), b"");
}

#[test]
fn deterministic_store_all_formats_and_corrupted_final_song() {
    let mut files = BTreeMap::from([
        ("library.json".to_owned(), b"{}".to_vec()),
        (format!("covers/{}.image", "a".repeat(32)), vec![]),
        (format!("originals/{}.mid", "F".repeat(64)), vec![0, 255]),
    ]);
    for (i, ext) in ["mid", "midi", "pianino", "txt", "autoplay"]
        .iter()
        .enumerate()
    {
        files.insert(format!("songs/{i:032x}.{ext}"), vec![i as u8; 17]);
    }
    let mut zip = write(&files).unwrap();
    assert_eq!(read(&zip).unwrap(), files);
    assert_eq!(write(&files).unwrap(), zip);
    let c = central(&zip);
    zip[c - 1] ^= 128;
    assert!(read(&zip).unwrap_err().contains("CRC-32"));
}

#[test]
fn rejects_unsafe_names_case_aliases_directories_and_links() {
    let mut files = BTreeMap::from([("library.json".to_owned(), vec![])]);
    assert_eq!(write(&BTreeMap::new()).unwrap_err(), MANIFEST);
    let id = "a".repeat(32);
    for name in [
        "../library.json",
        "/library.json",
        "C:/library.json",
        "songs/",
        "songs/../library.json",
        "library.json\0",
        "song",
        "LIBRARY.JSON",
        "songs/abc.mid",
        &format!("songs\\{id}.mid"),
        &format!("songs/{id}.mid:stream"),
        &format!("songs/{id}.exe"),
        &format!("songs/{}é.mid", "b".repeat(30)),
        &format!("songs/{}.mid", "g".repeat(32)),
        &format!("covers/{id}.mid"),
        &format!("originals/{id}.mid"),
    ] {
        files.insert(name.to_string(), vec![]);
        assert_eq!(write(&files).unwrap_err(), NAME);
        files.remove(name);
    }
    files.insert(format!("songs/{id}.mid"), vec![]);
    files.insert(format!("songs/{}.mid", id.to_ascii_uppercase()), vec![]);
    assert_eq!(write(&files).unwrap_err(), DUPLICATE);
    let zip = hex(DYNAMIC);
    let c = central(&zip);
    for attrs in [0x10, 0x400, 0x40000000, 0xa1ff0000, 0x10000000] {
        let mut bad = zip.clone();
        put(&mut bad, c + 38, attrs);
        assert_eq!(read(&bad).unwrap_err(), NAME);
    }
    for bad_name in [b"../evil.json", b"\xffibrary.json", b"C:\\evil.json"] {
        let mut bad = zip.clone();
        bad[30..42].copy_from_slice(bad_name);
        bad[c + 46..c + 58].copy_from_slice(bad_name);
        assert_eq!(read(&bad).unwrap_err(), NAME);
    }
}

#[test]
fn strict_single_disk_layout_no_overlap_duplicates_or_unlisted_data() {
    let mut zip = write(&BTreeMap::from([
        ("library.json".to_owned(), vec![]),
        (format!("songs/{:032x}.mid", 1), vec![14]),
        (format!("songs/{:032x}.mid", 2), vec![56]),
    ]))
    .unwrap();
    for end in 0..zip.len() {
        assert!(read(&zip[..end]).is_err());
    }
    let c = central(&zip);
    let n = zip.len();
    let second = c + 46 + 12;
    let third = second + 46 + 42;
    for (at, value) in [
        (c + 42, 1),
        (second + 42, 0),
        (third + 42, u32::MAX),
        (n - 6, u32::MAX),
        (n - 10, u32::MAX),
        (n - 14, 0x75327532),
    ] {
        let mut bad = zip.clone();
        put(&mut bad, at, value);
        assert!(read(&bad).is_err());
    }
    for i in [
        c + 8,
        c + 10,
        c + 30,
        c + 32,
        c + 34,
        n - 18,
        n - 16,
        n - 14,
        n - 12,
        n - 2,
    ] {
        let mut bad = zip.clone();
        bad[i] ^= 1;
        assert!(read(&bad).is_err());
    }
    let mut bad = zip.clone();
    bad.copy_within(second + 46..second + 46 + 42, third + 46);
    assert_eq!(read(&bad).unwrap_err(), DUPLICATE);
    // The order in the directory is independent of the physical layout.
    zip[second..n - 22].rotate_left(third - second);
    assert_eq!(read(&zip).unwrap().len(), 3);
    zip.push(0);
    assert!(read(&zip).is_err());
}

#[test]
fn per_member_and_total_limits_before_decompression() {
    for (name, limit) in [
        ("library.json".to_string(), 16),
        (format!("songs/{:032x}.mid", 0), 32),
        (format!("covers/{:032x}.image", 0), 2),
        (format!("originals/{:064x}.mid", 0), 128),
    ] {
        let mut budget = Budget::default();
        assert_eq!(budget.add(&name, limit * MIB + 1), Err(LIMIT));
        budget.add(&name, limit * MIB).unwrap();
    }
    let mut budget = Budget::default();
    for i in 0..8 {
        budget
            .add(&format!("originals/{i:064x}.mid"), 128 * MIB)
            .unwrap();
    }
    assert_eq!(budget.add("library.json", 1), Err(LIMIT));
    budget.add("library.json", 0).unwrap();
    assert_eq!(budget.finish().unwrap(), MAX_TOTAL);
}

// Python zipfile: eight ZipInfo entries, ZIP_DEFLATED, regular-file attributes.
// Deliberately tiny data exercises the production profile without executable fixtures.
const SOFTWARE_DEFLATED: &str = concat!(
    "504b030414000000080000002100a5855c571c0000001a000000120000005069616e696e6f5f53747564696f2e6578654bcb",
    "ac28292d4ab50ac84ccccbcccb8f0f2e294dc9ccd74bad480500504b03041400000008000000210031d65fc01d0000001b00",
    "0000130000007069616e696e6f2d70726f66696c652e6578654bcbac28292d4ab52ac84ccccbcccbd72d28ca4fcbcc49d54b",
    "ad480500504b030414000000080000002100664db2f112000000100000000800000062616e6b2e62696e4bcbac28292d4ab5",
    "4a4acccbd64bcacc0300504b0304140000000800000021003c6ed2c61c0000001a0000001200000057656256696577324c6f",
    "616465722e646c6c4bcbac28292d4ab50a4f4d0acb4c2d37f2c94f4c492dd24bc9c90100504b030414000000080000002100",
    "07be11b817000000150000000d000000524541444d455f52552e7478744bcbac28292d4ab50a727574f1758d0f0ad52ba928",
    "0100504b030414000000080000002100130eb93914000000120000000a0000006275696c642e6a736f6e4bcbac28292d4ab5",
    "4a2acdcc49d1cb2acecf0300504b030414000000080000002100f69f80e6210000001f0000001700000054484952445f5041",
    "5254595f4e4f54494345532e7478744bcbac28292d4ab50af1f00c72890f700c0a898cf7f30ff174760dd62ba9280100504b",
    "030414000000080000002100962b628618000000160000000e00000053484132353653554d532e7478744bcbac28292d4ab5",
    "0af6703432350b0ef50dd62ba9280100504b0102140314000000080000002100a5855c571c0000001a000000120000000000",
    "000000000000a481000000005069616e696e6f5f53747564696f2e657865504b010214031400000008000000210031d65fc0",
    "1d0000001b000000130000000000000000000000a4814c0000007069616e696e6f2d70726f66696c652e657865504b010214",
    "0314000000080000002100664db2f11200000010000000080000000000000000000000a4819a00000062616e6b2e62696e50",
    "4b01021403140000000800000021003c6ed2c61c0000001a000000120000000000000000000000a481d20000005765625669",
    "6577324c6f616465722e646c6c504b010214031400000008000000210007be11b817000000150000000d0000000000000000",
    "000000a4811e010000524541444d455f52552e747874504b0102140314000000080000002100130eb9391400000012000000",
    "0a0000000000000000000000a481600100006275696c642e6a736f6e504b0102140314000000080000002100f69f80e62100",
    "00001f000000170000000000000000000000a4819c01000054484952445f50415254595f4e4f54494345532e747874504b01",
    "02140314000000080000002100962b628618000000160000000e0000000000000000000000a481f201000053484132353653",
    "554d532e747874504b05060000000008000800eb010000360200000000",
);

fn software_files() -> BTreeMap<String, Vec<u8>> {
    SOFTWARE_LEGACY
        .iter()
        .map(|(name, _)| ((*name).to_owned(), format!("fixture:{name}").into_bytes()))
        .collect()
}

#[test]
fn software_reads_store_and_deflate_without_relaxing_other_profiles() {
    let files = software_files();
    let stored = write_as(&files, Format::Software).unwrap();
    let deflated = hex(SOFTWARE_DEFLATED);
    for archive in [&stored, &deflated] {
        assert_eq!(read_software(archive).unwrap(), files);
        assert!(read(archive).is_err());
        assert!(read_diagnostics(archive).is_err());
        assert!(read_audio_evidence(archive).is_err());
        assert!(read_preservation(archive).is_err());
    }
    assert!(read_software(&hex(FIXED)).is_err());
    assert_eq!(Format::Software.file_limit(), 15);
    assert_eq!(Format::Software.archive_limit(), 512 * MIB);
}

#[test]
fn software_requires_complete_nonempty_inventory_with_own_limits() {
    let mut files = software_files();
    files.remove("build.json");
    assert!(write_as(&files, Format::Software).is_err());
    for name in [
        "BUILD.JSON",
        "../build.json",
        "build.json:stream",
        "extra.exe",
    ] {
        files.insert(name.into(), vec![1]);
        assert_eq!(write_as(&files, Format::Software).unwrap_err(), NAME);
        files.remove(name);
    }
    files.insert("build.json".into(), vec![]);
    assert_eq!(write_as(&files, Format::Software).unwrap_err(), LIMIT);
    for (name, limit) in SOFTWARE {
        let mut budget = Budget::default();
        assert_eq!(budget.add_as(name, limit + 1, Format::Software), Err(LIMIT));
        budget.add_as(name, limit, Format::Software).unwrap();
    }
    let mut budget = Budget::default();
    for name in ["Pianino_Studio.exe", "pianino-profile.exe", "bank.bin"] {
        let limit = Format::Software.member_limit(name).unwrap();
        budget.add_as(name, limit, Format::Software).unwrap();
    }
    assert_eq!(budget.add_as("build.json", 1, Format::Software), Err(LIMIT));
    assert!(budget.finish_as(Format::Software).is_err());
}

#[test]
fn software_rejects_untrusted_zip_structure_before_returning_files() {
    let zip = hex(SOFTWARE_DEFLATED);
    let c = central(&zip);
    for at in [0, 6, 8, 30, 48, c + 8, c + 10, c + 46] {
        let mut bad = zip.clone();
        bad[at] ^= 1;
        assert!(read_software(&bad).is_err(), "byte {at}");
    }
    let mut bad = zip.clone();
    bad[30] = b'p';
    bad[c + 46] = b'p';
    assert_eq!(read_software(&bad).unwrap_err(), NAME);
    for attrs in [0x10, 0x400, 0xa1ff0000] {
        let mut bad = zip.clone();
        put(&mut bad, c + 38, attrs);
        assert_eq!(read_software(&bad).unwrap_err(), NAME);
    }
    for size in [0, 64 * MIB as u32 + 1, u32::MAX] {
        let mut bad = zip.clone();
        put(&mut bad, 22, size);
        put(&mut bad, c + 24, size);
        assert_eq!(read_software(&bad).unwrap_err(), LIMIT);
    }
    let mut bad = zip;
    let n = bad.len();
    bad[n - 14] = 9;
    bad[n - 12] = 9;
    assert_eq!(read_software(&bad).unwrap_err(), LIMIT);
}

#[test]
fn software_font_inventory_is_complete_bounded_and_allows_no_other_paths() {
    let files: BTreeMap<_, _> = SOFTWARE
        .iter()
        .map(|(name, _)| ((*name).to_owned(), format!("fixture:{name}").into_bytes()))
        .collect();
    let archive = write_as(&files, Format::Software).unwrap();
    assert_eq!(read_software(&archive).unwrap(), files);
    assert!(read(&archive).is_err());
    assert!(read_software_historical(&archive).is_err());
    for (name, _) in &SOFTWARE[7..14] {
        let mut missing = files.clone();
        missing.remove(*name);
        assert!(write_as(&missing, Format::Software).is_err());
    }
    for name in [
        "fonts",
        "fonts/",
        "fonts/other.ttf",
        "fonts/manrope-bold.ttf",
        "fonts/../Manrope-Bold.ttf",
        "fonts/sub/Manrope-Bold.ttf",
        "fonts\\Manrope-Bold.ttf",
    ] {
        let mut bad = files.clone();
        bad.remove("fonts/Manrope-Bold.ttf");
        bad.insert(name.into(), vec![1]);
        assert_eq!(write_as(&bad, Format::Software).unwrap_err(), NAME);
    }
    // Eight known names are insufficient if one legacy payload was replaced
    // by a font. Only either whole inventory is eligible.
    let mut mixed = software_files();
    mixed.remove("THIRD_PARTY_NOTICES.txt");
    mixed.insert("fonts/Manrope-Bold.ttf".into(), vec![1]);
    assert!(write_as(&mixed, Format::Software).is_err());
}

#[test]
fn software_historical_six_is_explicit_and_retains_its_original_limits() {
    let files: BTreeMap<_, _> = SOFTWARE_HISTORICAL
        .iter()
        .map(|(name, _)| ((*name).to_owned(), format!("fixture:{name}").into_bytes()))
        .collect();
    let archive = write_as(&files, Format::SoftwareHistorical).unwrap();
    assert_eq!(read_software_historical(&archive).unwrap(), files);
    assert!(read_software(&archive).is_err());
    let legacy = write_as(&software_files(), Format::Software).unwrap();
    assert!(read_software_historical(&legacy).is_err());
    for (name, limit) in [("build.json", 8 * 1024), ("SHA256SUMS.txt", 2 * 1024)] {
        let mut budget = Budget::default();
        assert_eq!(
            budget.add_as(name, limit + 1, Format::SoftwareHistorical),
            Err(LIMIT)
        );
        budget
            .add_as(name, limit, Format::SoftwareHistorical)
            .unwrap();
    }
}

// Independent Python zipfile DEFLATE model transport fixture.
const MODEL_DEFLATE: &str = concat!(
    "504b030414000000080000002100c3e8feef0d000000180100001c00000062617369632d7069",
    "7463682d6963617373702d323032322e6f6e6e782b48acccc94f4c2918a5502900504b030414",
    "000000080000002100d4e443ac13000000110000000f0000006d6f64656c732e6d616e696665",
    "73742bcd2bce4ccf4b4d5148cbac28292d4ae50200504b030414000000080000002100e11788",
    "a607000000800100000a0000006d6f64656c732e7369672b2e1e05030900504b030414000000",
    "080000002100d8260de407000000800100000d0000007075626c69736865722e7273612b2818",
    "05030900504b0102140314000000080000002100c3e8feef0d000000180100001c0000000000",
    "000000000000a4810000000062617369632d70697463682d6963617373702d323032322e6f6e",
    "6e78504b0102140314000000080000002100d4e443ac13000000110000000f00000000000000",
    "00000000a481470000006d6f64656c732e6d616e6966657374504b0102140314000000080000",
    "002100e11788a607000000800100000a0000000000000000000000a481870000006d6f64656c",
    "732e736967504b0102140314000000080000002100d8260de407000000800100000d00000000",
    "00000000000000a481b60000007075626c69736865722e727361504b05060000000004000400",
    "fa000000e80000000000",
);

#[test]
fn cancellable_zip_keeps_exact_store_deflate_and_error_contracts() {
    let stop = AtomicBool::new(false);
    let files = BTreeMap::from([
        ("library.json".into(), b"{}".to_vec()),
        (format!("originals/{:064x}.mid", 1), vec![0x5a; 512 * 1024]),
    ]);
    let stored = write(&files).unwrap();
    assert_eq!(write_cancellable(&files, &stop).unwrap(), stored);
    assert_eq!(read_cancellable(&stored, &stop).unwrap(), files);
    for fixture in [FIXED, DYNAMIC] {
        let bytes = hex(fixture);
        assert_eq!(
            read_cancellable(&bytes, &stop).unwrap(),
            read(&bytes).unwrap()
        );
    }
    let mut broken = stored.clone();
    let end = central(&broken);
    broken[end - 1] ^= 1;
    assert_eq!(read_cancellable(&broken, &stop), read(&broken));
    stop.store(true, Ordering::Release);
    assert_eq!(
        read_cancellable(&stored, &stop).unwrap_err(),
        "Проверка отменена."
    );
    assert_eq!(
        write_cancellable(&files, &stop).unwrap_err(),
        "Проверка отменена."
    );

    for writing in [false, true] {
        let count = std::cell::Cell::new(0usize);
        let run = |fail| {
            let mut checkpoint = || {
                count.set(count.get() + 1);
                if Some(count.get()) == fail {
                    Err("fixture cancelled")
                } else {
                    Ok(())
                }
            };
            if writing {
                write_as_checked(&files, Format::Library, &mut checkpoint).map(|_| ())
            } else {
                read_selected_checked(&stored, Format::Library, |_| true, &mut checkpoint)
                    .map(|_| ())
            }
        };
        run(None).unwrap();
        let checkpoints = count.get();
        assert!(checkpoints > 20);
        for target in 1..=checkpoints {
            count.set(0);
            assert_eq!(run(Some(target)).unwrap_err(), "fixture cancelled");
        }
    }
}

// The exact pre-streaming implementation is retained only as an A/B oracle.
// It deliberately materializes a second archive-sized buffer.
fn previous_write(
    files: &BTreeMap<String, Vec<u8>>,
    format: Format,
    mut checkpoint: impl FnMut() -> Result<(), &'static str>,
) -> Result<Vec<u8>, String> {
    checkpoint()?;
    if files.len() > format.file_limit() {
        return Err(LIMIT.into());
    }
    let mut budget = Budget::default();
    let mut overhead = 22;
    for (name, bytes) in files {
        checkpoint()?;
        budget.add_as(name, bytes.len(), format)?;
        overhead += 30 + 46 + 2 * name.len();
    }
    let len = budget.finish_as(format)? + overhead;
    let mut out = Vec::new();
    out.try_reserve_exact(len).map_err(|_| MEMORY)?;
    let mut central = Vec::new();
    for (name, bytes) in files {
        checkpoint()?;
        let offset = out.len() as u32;
        let size = (bytes.len() as u32).to_le_bytes();
        let mut local = [0u8; 30];
        local[..4].copy_from_slice(b"PK\x03\x04");
        local[4] = 20;
        local[12] = 33; // 1980-01-01
        local[14..18].copy_from_slice(&crc32_checked(bytes, &mut checkpoint)?.to_le_bytes());
        local[18..22].copy_from_slice(&size);
        local[22..26].copy_from_slice(&size);
        local[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&local);
        out.extend_from_slice(name.as_bytes());
        for chunk in bytes.chunks(64 * 1024) {
            checkpoint()?;
            out.extend_from_slice(chunk);
        }
        let mut h = [0u8; 46];
        h[..4].copy_from_slice(b"PK\x01\x02");
        h[4] = 20;
        h[6..32].copy_from_slice(&local[4..30]);
        h[42..].copy_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(&h);
        central.extend_from_slice(name.as_bytes());
    }
    let offset = out.len() as u32;
    for chunk in central.chunks(64 * 1024) {
        checkpoint()?;
        out.extend_from_slice(chunk);
    }
    out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    for _ in 0..2 {
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    }
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(&[0; 2]);
    debug_assert_eq!(out.len(), len);
    checkpoint()?;
    Ok(out)
}

#[test]
fn prepared_export_matches_previous_zip_bytes_and_rejects_short_writer() {
    let files = BTreeMap::from([
        ("library.json".into(), b"{}".to_vec()),
        (format!("songs/{:032x}.mid", 1), vec![1; 2 * MIB]),
        (format!("covers/{:032x}.image", 2), vec![2; 77]),
        (format!("originals/{:064x}.mid", 3), vec![3; 129]),
    ]);
    let expected = previous_write(&files, Format::Library, || Ok(())).unwrap();
    let plan = PreparedStore::new(files, &AtomicBool::new(false)).unwrap();
    assert_eq!(plan.len(), expected.len());
    let mut actual = Vec::new();
    plan.write_to(&mut actual).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(read(&actual).unwrap(), plan.files);

    struct Refuse(usize);
    impl Write for Refuse {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.0 == 0 {
                return Err(std::io::Error::other("fixture refusal"));
            }
            let n = buf.len().min(self.0);
            self.0 -= n;
            Ok(n)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    for boundary in [0, 1, 30, 65_536, plan.len() - 1] {
        assert_eq!(plan.write_to(Refuse(boundary)).unwrap_err(), WRITE);
    }
}

// The standalone Setup includes this ZIP module but has no MIDI project_file.
// Keep the application-only memory benchmark (and its helpers) out of Setup tests.
#[cfg(all(target_os = "linux", not(current_setup)))]
fn peak_working_bytes() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| {
            line.strip_prefix("VmHWM:")
                .and_then(|value| value.split_whitespace().next())
        })
        .unwrap()
        .parse::<u64>()
        .unwrap()
        * 1024
}

#[cfg(all(windows, not(current_setup)))]
fn peak_working_bytes() -> u64 {
    #[repr(C)]
    struct Counters {
        cb: u32,
        faults: u32,
        peak_working: usize,
        working: usize,
        peak_paged_pool: usize,
        paged_pool: usize,
        peak_nonpaged_pool: usize,
        nonpaged_pool: usize,
        pagefile: usize,
        peak_pagefile: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            data: *mut Counters,
            cb: u32,
        ) -> i32;
    }
    // SAFETY: initialized writable PROCESS_MEMORY_COUNTERS with exact size.
    let mut data: Counters = unsafe { std::mem::zeroed() };
    data.cb = std::mem::size_of::<Counters>() as u32;
    let cb = data.cb;
    assert_ne!(
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut data, cb) },
        0
    );
    data.peak_working as u64
}

#[cfg(all(any(target_os = "linux", windows), not(current_setup)))]
#[test]
#[ignore = "separate process for each actual 128 MiB memory measurement"]
fn measured_archive_export_peak_memory() {
    use pianino_midi::project_file::sha256_reader;
    use std::{fs::File, time::Instant};

    let mode = std::env::var("PIANINO_ARCHIVE_MEMORY_MODE").unwrap();
    let target = std::env::var_os("PIANINO_ARCHIVE_MEMORY_OUTPUT").unwrap();
    let stop = AtomicBool::new(false);
    let mut files = BTreeMap::from([("library.json".into(), b"{}".to_vec())]);
    for i in 0..8 {
        files.insert(format!("originals/{i:064x}.mid"), vec![i as u8; 16 * MIB]);
    }
    let start = Instant::now();
    let mut out = File::options()
        .create_new(true)
        .write(true)
        .open(&target)
        .unwrap();
    let len = if mode == "previous" {
        let bytes = previous_write(&files, Format::Library, || Ok(())).unwrap();
        out.write_all(&bytes).unwrap();
        std::hint::black_box(&files);
        bytes.len()
    } else {
        assert_eq!(mode, "stream");
        let plan = PreparedStore::new(files, &stop).unwrap();
        plan.write_to(&mut out).unwrap();
        plan.len()
    };
    out.sync_all().unwrap();
    drop(out);
    let elapsed = start.elapsed().as_nanos();
    let hash = sha256_reader(File::open(&target).unwrap(), &stop).unwrap();
    let hash: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(std::fs::metadata(&target).unwrap().len(), len as u64);
    println!(
        "ARCHIVE_MEMORY mode={mode} bytes={len} sha256={hash} peak_working_bytes={} elapsed_ns={elapsed}",
        peak_working_bytes()
    );
}

#[test]
fn reviewed_retry_materializes_only_requested_members_of_the_same_archive() {
    let name = format!("covers/{:032x}.image", 3);
    let files = BTreeMap::from([
        ("library.json".into(), b"{}".to_vec()),
        (name.clone(), vec![1; 257]),
        (format!("songs/{:032x}.mid", 4), vec![2; 2 * MIB]),
    ]);
    let raw = write(&files).unwrap();
    assert_eq!(read(&raw).unwrap(), files);
    let stop = AtomicBool::new(false);
    let names = std::collections::HashSet::from([name.as_str()]);
    let selected = read_reviewed_members(&raw, &names, &stop).unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[&name], files[&name]);
    assert!(
        read_reviewed_members(
            &raw,
            &std::collections::HashSet::from(["library.json", "unknown"]),
            &stop
        )
        .is_err()
    );
    let mut broken = raw.clone();
    let offset = central(&broken);
    broken[offset] ^= 1;
    assert!(read_reviewed_members(&broken, &names, &stop).is_err());
    stop.store(true, Ordering::Release);
    assert!(read_reviewed_members(&raw, &names, &stop).is_err());
}
