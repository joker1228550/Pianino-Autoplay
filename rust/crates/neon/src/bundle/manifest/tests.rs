use super::*;

const ID: &str = "1234567890abcdef1234567890abcdef";
const OLD: &str = r#"{
  "Collections": [],
  "Songs": [{
    "OriginalIncluded":false, "Title":"Обложка", "Artist":"Музыкант", "Album":"\uD83C\uDFB9", "Year":"2025",
    "UserTitle":true, "UserCover":true, "CoverHidden":false,
    "FileHash":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "CoverHash":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    "Entry":{
      "FileName":"1234567890abcdef1234567890abcdef.autoplay",
      "Id":"1234567890abcdef1234567890abcdef", "Title":"Этюд \"A\"",
      "ContentHash":"cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
      "Source":"C:\\Users\\secret\\private.mid","LastError":"Failed to read D:\\secret",
      "OriginalMidiSha256":"dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd",
      "IsFavourite":true,"Tags":["Гамма","🌙"],"HasMetadata":true,"MetadataVersion":2,
      "DurationMs":1250.5,"Notes":5,"TempoPercent":95.5,"ExecutionProfileName":"Пианино",
      "Kind":"MIDI","HasCover":true,"TitleIsCustom":true,"TrackOctaveMask3184":127,
      "VerifiedInGame":true,"VerifiedAtUtc":"\/Date(1710050000123)\/","AddedUtc":"\/Date(-123)\/"
    }
  }],
  "Version":1
}"#;

fn one() -> Manifest {
    Manifest {
        tracks: vec![Track {
            id: ID.into(),
            ext: "autoplay".into(),
            title: "🎵 «Воздух» \\ \"".into(),
            checked: true,
            digest: [6; 32],
            ..Track::default()
        }],
        groups: vec![],
    }
}

#[test]
fn old_fields_survive_without_local_paths_or_an_implied_attachment() {
    let mut m = parse(OLD.as_bytes()).unwrap();
    let t = &m.tracks[0];
    assert!(!is_native(&m) && !t.checked && t.favorite);
    assert_eq!(t.id, ID);
    assert_eq!(t.title, "Этюд \"A\"");
    assert_eq!(t.tags, ["Гамма", "🌙"]);
    assert_eq!(t.original, None);
    assert_eq!(t.original_hash(), Some([0xdd; 32]));
    assert_eq!(t.cover, Some([0xbb; 32]));
    assert_eq!(t.extra.content_hash, Some([0xcc; 32]));
    assert_eq!(t.digest, [0xaa; 32]);
    let b = encode(&m).unwrap();
    let json = std::str::from_utf8(&b).unwrap();
    for private in ["secret", "private.mid", "Source", "LastError"] {
        assert!(!json.contains(private));
    }
    assert!(json.contains(r#""VerifiedAtUtc":"\/Date(1710050000123)\/""#));
    let again = parse(&b).unwrap();
    assert_eq!(encode(&again).unwrap(), b);
    let e = &again.tracks[0].extra;
    assert!(
        e.in_game
            && e.user_title
            && e.user_cover
            && e.has_cover
            && e.custom_title
            && e.has_metadata
    );
    assert_eq!(e.tempo, Some(95.5));
    assert_eq!(e.octave_mask, Some(127));
    assert_eq!(e.album, "🎹");
    assert_eq!(e.added, Some(-123));
    m.tracks[0].original = Some([0xdd; 32]);
    let included = parse(&encode(&m).unwrap()).unwrap();
    assert_eq!(included.tracks[0].original, Some([0xdd; 32]));
    m.tracks[0].original = Some([0xee; 32]);
    assert!(encode(&m).is_err());
}

#[test]
fn optional_legacy_fields_and_studio_check_are_independent() {
    let minimal = r#"{"Version":1,"Songs":[{"Entry":{"Id":"1234567890abcdef1234567890abcdef",
        "FileName":"1234567890abcdef1234567890abcdef.autoplay","Title":"Июль","Tags":null,
        "ContentHash":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
        "FileHash":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}"#;
    let m = parse(minimal.as_bytes()).unwrap();
    assert!(m.groups.is_empty() && m.tracks[0].tags.is_empty());
    let data = encode(&one()).unwrap();
    assert!(data.starts_with(br#"{"Version":1,"#));
    let out = parse(&data).unwrap();
    assert!(out.tracks[0].checked && !out.tracks[0].extra.in_game);
    assert_eq!(out.tracks[0].title, one().tracks[0].title);
    assert_eq!(encode(&out).unwrap(), data);
}

#[test]
fn v2_keeps_order_and_prevents_disguising_native_files_as_legacy() {
    let mut m = one();
    for (i, ext) in ["txt", "mid", "midi", "pianino"].iter().enumerate() {
        m.tracks.push(Track {
            id: format!("{i:032x}"),
            ext: (*ext).into(),
            digest: [i as u8; 32],
            title: "Та же пьеса".into(),
            ..Track::default()
        });
    }
    let ids: Vec<_> = m.tracks.iter().map(|t| t.id.clone()).collect();
    m.groups.push(Group {
        id: format!("{:032x}", 555),
        name: "День".into(),
        members: ids.iter().rev().cloned().collect(),
    });
    assert!(is_native(&m));
    let mut data = encode(&m).unwrap();
    let read = parse(&data).unwrap();
    assert_eq!(read.groups[0].members, m.groups[0].members);
    assert_eq!(
        read.tracks.iter().map(|t| t.id.clone()).collect::<Vec<_>>(),
        ids
    );
    assert_eq!(encode(&read).unwrap(), data);
    assert!(data.starts_with(br#"{"Version":2,"#));
    data[11] = b'1';
    assert!(parse(&data).is_err());
}

#[test]
fn duplicate_ids_stale_links_bad_names_and_invalid_attributes_fail() {
    let mut m = one();
    let mut dup = m.tracks[0].clone();
    dup.id.make_ascii_uppercase();
    m.tracks.push(dup);
    assert!(encode(&m).is_err());
    m.tracks.pop();
    let mut g = Group {
        id: "f".repeat(32),
        name: "🎵".into(),
        members: vec![ID.into()],
    };
    m.groups = vec![g.clone(), g.clone()];
    assert!(encode(&m).is_err());
    for bad in [ID, "00000000000000000000000000000001", "../song"] {
        g.members.push(bad.into());
        m.groups = vec![g.clone()];
        assert!(encode(&m).is_err());
        g.members.pop();
    }
    for (src, dst) in [
        ("\"Version\":1", "\"Version\":1.00000000000000001"),
        ("\"Version\":1", r#""Version":1,"\u0056ersion":1"#),
        ("\"Version\":1", "\"Version\":3"),
        (".autoplay", ".mid"),
        (".autoplay", ".AUTOPLAY"),
        (".autoplay", "/a.mid"),
        ("\"Notes\":5", "\"Notes\":-1"),
        ("\"DurationMs\":1250.5", "\"DurationMs\":1e400"),
        ("\"TempoPercent\":95.5", "\"TempoPercent\":0"),
        ("\"MetadataVersion\":2", "\"MetadataVersion\":3"),
        ("\"TrackOctaveMask3184\":127", "\"TrackOctaveMask3184\":128"),
        ("1710050000123", "-62135596800000"),
        ("aaaaaaaa", "AAAAAAAA"),
        ("bbbbbbbb", "?bbbbbbb"),
        ("dddddddd", "+1dddddd"),
        ("Гамма", " "),
        ("Гамма", &"🎵".repeat(21)),
        ("Гамма", r"\ud800"),
        ("\"IsFavourite\":true", "\"IsFavourite\":1"),
    ] {
        let bad = OLD.replacen(src, dst, 1);
        assert_ne!(bad, OLD);
        assert!(
            parse(bad.as_bytes()).is_err(),
            "unexpectedly accepted {dst}"
        );
    }
    let no_hash = OLD
        .replace(&"d".repeat(64), "")
        .replace("Included\":false", "Included\":true");
    assert!(parse(no_hash.as_bytes()).is_err());
}

#[test]
fn count_size_utf16_and_version_boundaries() {
    let mut m = one();
    m.tracks[0].tags = vec!["🎵".repeat(20); 24];
    assert!(!is_native(&m));
    m.tracks[0].tags[0].push('a');
    assert!(is_native(&m));
    m.tracks[0].tags.push("x".into());
    assert!(encode(&m).is_err());
    m.tracks[0].tags.clear();
    m.groups = (0..100)
        .map(|i| Group {
            id: format!("{i:032x}"),
            name: format!("Подборка {i}"),
            members: vec![],
        })
        .collect();
    assert!(!is_native(&m));
    m.groups[0].name = "🎹".repeat(51);
    assert!(is_native(&m));
    m.groups[0].name = "1".into();
    m.groups.extend((100..256).map(|i| Group {
        id: format!("{i:032x}"),
        name: format!("Подборка {i}"),
        members: vec![],
    }));
    assert!(is_native(&m));
    assert_eq!(parse(&encode(&m).unwrap()).unwrap().groups.len(), 256);
    m.groups.push(Group {
        id: "e".repeat(32),
        name: "Лишняя".into(),
        members: vec![],
    });
    assert!(encode(&m).is_err());
    assert!(parse(&vec![b' '; MAX_BYTES + 1]).is_err());
    assert!(parse(&[0xff]).is_err());
    let data = encode(&one()).unwrap();
    for n in 0..data.len() {
        assert!(parse(&data[..n]).is_err());
    }
}

#[test]
fn ten_thousand_songs_and_link_budget() {
    let mut m = one();
    m.tracks = (0..10_000u32)
        .map(|n| Track {
            id: format!("{n:032x}"),
            digest: pianino_midi::project_file::sha256(&n.to_le_bytes()),
            ext: "autoplay".into(),
            title: "Партия".into(),
            ..Track::default()
        })
        .collect();
    let members: Vec<_> = m.tracks.iter().map(|t| t.id.clone()).collect();
    m.groups = (0..10)
        .map(|i| Group {
            id: format!("{i:032x}"),
            name: format!("Группа {i}"),
            members: members.clone(),
        })
        .collect();
    let b = encode(&m).unwrap();
    let restored = parse(&b).unwrap();
    assert_eq!(restored.tracks.len(), 10_000);
    assert_eq!(restored.groups[9].members, members);
    m.groups.push(Group {
        id: "f".repeat(32),
        name: "Не входит".into(),
        members: vec![members[0].clone()],
    });
    assert!(encode(&m).is_err());
    m.groups.clear();
    m.tracks.push(one().tracks.remove(0));
    assert!(encode(&m).is_err());
}
