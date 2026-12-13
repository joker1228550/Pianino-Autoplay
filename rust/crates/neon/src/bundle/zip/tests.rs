use super::*;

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
