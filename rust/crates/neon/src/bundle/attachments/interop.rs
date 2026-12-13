//! Fixture endpoints for the isolated .NET Framework 4.8 reference runner.
//! Only test builds include these endpoints. No legacy code runs in Neon.
use super::*;

const OTHER: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
const DUET: &str = "Мой дуэт";

fn with_source_stream() -> Files {
    // Use the tested zlib/gzip source stream alongside the MIDI attachment.
    let stream = include_str!("../../../../../fixtures/t05-streams.autoplay")
        .split_once(r#""SourceData": ""#)
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let mut files = assets(PNG, ORIGINAL, true, false);
    let mut doc = manifest::parse(&files["library.json"]).unwrap();
    let track = &mut doc.tracks[0];
    let score = files.get_mut(&song_key(track)).unwrap();
    *score = std::str::from_utf8(score)
        .unwrap()
        .replacen(
            r#""SourceData":"""#,
            &format!(r#""SourceData":"{stream}""#),
            1,
        )
        .into_bytes();
    track.digest = sha256(score);
    files.insert("library.json".into(), manifest::encode(&doc).unwrap());
    files
}

fn write_archives(folder: &Path) {
    let f = Fixture::new();
    let mut lib = f.open();
    let incoming = with_source_stream();
    let plan = import(&lib, f.save(&incoming), &STOP).unwrap();
    assert!(!plan.apply(&mut lib).unwrap().incomplete());
    lib.rename(1, DUET).unwrap();
    let other = f.0.join("Финал.autoplay");
    fs::write(&other, OTHER).unwrap();
    lib.add(vec![(other, sha256(OTHER))]).unwrap();
    lib.favorite(&[2], true).unwrap();
    let scene = lib.create_set("Сцена", &[1, 2]).unwrap();
    lib.shift_song(Some(scene), 2, false).unwrap();
    lib.create_set("Пауза", &[]).unwrap();
    for (native, name) in [(false, "rust.zip"), (true, "neon2.zip")] {
        if native {
            let path = f.0.join("Текст.txt");
            fs::write(&path, b"q [qw").unwrap();
            lib.add(vec![(path, sha256(b"q [qw"))]).unwrap();
        }
        let summary = export(&lib, None, folder.join(name), &STOP)
            .unwrap()
            .apply(&mut lib)
            .unwrap();
        assert_eq!(summary.native, native);
        assert_eq!(summary.sets, 2);
    }
}

// A second isolated restore of a real-score corpus. Match by content hash,
// not by new native IDs, and verify the independent order of every group.
fn check_corpus(archive: &Path) {
    let data = fs::read(archive).unwrap();
    let files = zip::read(&data).unwrap();
    let expected = manifest::parse(&files["library.json"]).unwrap();
    assert_eq!((expected.tracks.len(), expected.groups.len()), (128, 3));
    let fixture = Fixture::new();
    let mut lib = fixture.open();
    for (added, existing) in [(128, 0), (0, 128)] {
        let summary = import(&lib, archive.to_owned(), &STOP)
            .unwrap()
            .apply(&mut lib)
            .unwrap();
        assert_eq!((summary.added, summary.existing), (added, existing));
        assert!(!summary.incomplete());
        lib = fixture.open();
        let ids = lib.ordered_ids(None);
        assert_eq!(ids.len(), expected.tracks.len());
        let mut mapped = std::collections::HashMap::new();
        for (id, row) in ids.iter().zip(&expected.tracks) {
            let song = lib.songs().iter().find(|s| s.id == *id).unwrap();
            assert_eq!(song.digest, row.digest);
            assert_eq!(song.title, row.title);
            assert_eq!(song.favorite, row.favorite);
            assert_eq!(lib.tags(*id), row.tags);
            assert_eq!(lib.checked(*id), row.checked);
            assert_eq!(fs::read(&song.path).unwrap(), files[&song_key(row)]);
            mapped.insert(row.id.as_str(), *id);
        }
        assert_eq!(lib.sets().len(), expected.groups.len());
        for group in &expected.groups {
            let set = lib.sets().iter().find(|s| s.title == group.name).unwrap();
            let order: Vec<_> = group
                .members
                .iter()
                .map(|id| mapped[id.as_str()])
                .collect();
            assert_eq!(lib.ordered_ids(Some(set.id)), order);
        }
    }
    assert_eq!(fs::read(archive).unwrap(), data);
    println!("CORPUS_RESTORE_OK tracks=128 collections=3 repeated=128");
}

fn check_return(archive: &Path, legacy: bool, disk: bool) {
    let f = Fixture::new();
    let mut lib = f.open();
    for (added, existing) in [(2, 0), (0, 2)] {
        let summary = import(&lib, archive.to_owned(), &STOP)
            .unwrap()
            .apply(&mut lib)
            .unwrap();
        assert_eq!((summary.added, summary.existing), (added, existing));
        assert!(!summary.incomplete());
        lib = f.open();
        assert_eq!(lib.songs().len(), 2);
        // The old writer drops empty collections and does not serialize
        // the new CheckedInStudio bit. Do not map it to VerifiedInGame.
        assert_eq!(lib.sets().len(), if legacy && !disk { 1 } else { 2 });
        let scene = lib.sets().iter().find(|s| s.title == "Сцена").unwrap();
        assert_eq!(lib.ordered_ids(Some(scene.id)), [2, 1]);
        assert_eq!(lib.ordered_ids(None), [1, 2]);
        assert_eq!(lib.songs()[0].title, DUET);
        assert_eq!(lib.songs()[1].title, "Финал");
        assert!(lib.songs()[1].favorite);
        assert_eq!(lib.tags(1), ["тема"]);
        assert_eq!(lib.checked(1), !legacy);
    }
    let output = f.0.join("return.zip");
    export(&lib, None, output.clone(), &STOP)
        .unwrap()
        .apply(&mut lib)
        .unwrap();
    let files = zip::read(&fs::read(output).unwrap()).unwrap();
    let m = manifest::parse(&files["library.json"]).unwrap();
    let t = &m.tracks[0];
    let original = with_source_stream();
    assert_eq!(files.len(), 5);
    assert_eq!(
        files[&song_key(t)],
        original[&format!("songs/{ID}.autoplay")]
    );
    assert_eq!(files[&song_key(&m.tracks[1])], OTHER);
    assert_eq!(files[&cover_key(t)], PNG);
    assert_eq!(files[&original_key(&sha256(ORIGINAL))], ORIGINAL);
    let json = std::str::from_utf8(&files["library.json"]).unwrap();
    assert_eq!(json.matches(r#""Title":"Мой дуэт""#).count(), 2);
    assert!(!json.contains(r#""VerifiedInGame":true"#));
    assert!(!json.contains("Сумерки"));
    println!(
        "INTEROP_OK legacy={legacy} songs=2 collections={} name={DUET} cover={} midi={} score1={} score2={}",
        lib.sets().len(),
        hex(&sha256(PNG)),
        hex(&sha256(ORIGINAL)),
        hex(&t.digest),
        hex(&m.tracks[1].digest)
    );
}

#[test]
fn portable_and_native_archives_have_distinct_compatibility_boundaries() {
    let fixture = Fixture::new();
    write_archives(&fixture.0);
    check_return(&fixture.0.join("rust.zip"), false, false);
    let mut lib = fixture.open();
    let plan = import(&lib, fixture.0.join("neon2.zip"), &STOP).unwrap();
    assert_eq!(plan.apply(&mut lib).unwrap().added, 3);
    assert_eq!(lib.sets().len(), 2);
}

#[test]
#[ignore = "Isolated 3.18.7 reference only. See baseline/tools/interop/run.ps1"]
fn legacy_exchange() {
    let path = PathBuf::from(std::env::var_os("PIANINO_INTEROP_DIR").unwrap());
    assert!(path.is_absolute() && path.is_dir());
    match std::env::var("PIANINO_INTEROP_PHASE").unwrap().as_str() {
        "send" => write_archives(&path),
        "receive" => check_return(&path.join("legacy.zip"), true, false),
        "disk" => check_return(&path.join("Candidate/library.pianino.zip"), true, true),
        "corpus" => check_corpus(&path.join("Candidate/library.pianino.zip")),
        _ => panic!("unexpected exchange phase"),
    }
}
