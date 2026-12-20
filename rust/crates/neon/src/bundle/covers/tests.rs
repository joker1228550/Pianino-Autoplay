use super::*;
use crate::bundle::{
    self,
    attachments::{ORIGINAL, PNG, assets},
    manifest, zip,
};

#[path = "roles.rs"]
mod roles;

const RED: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0,
    0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 120, 34, 194, 2, 0, 2, 220,
    0, 253, 138, 211, 108, 212, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
static STOP: AtomicBool = AtomicBool::new(false);
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Temp {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("pn-art-choice-{}", bundle::token()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn dir(&self) -> PathBuf {
        self.0.join("Музыка 🎹")
    }
    fn external(&self) -> Library {
        let mut lib = Library::open(self.dir()).unwrap();
        let path = self.0.join("Этюд.mid");
        fs::write(&path, ORIGINAL).unwrap();
        lib.add(vec![(path, sha256(ORIGINAL))]).unwrap();
        lib
    }
    fn imported(&self) -> Library {
        let mut lib = Library::open(self.dir()).unwrap();
        let archive = self.0.join("import.zip");
        fs::write(
            &archive,
            zip::write(&assets(PNG, ORIGINAL, true, false)).unwrap(),
        )
        .unwrap();
        bundle::import(&lib, archive, &STOP)
            .unwrap()
            .apply(&mut lib)
            .unwrap();
        lib
    }
    fn export(&self, lib: &mut Library) -> Vec<u8> {
        let dest = self.0.join(format!("{}.zip", bundle::token()));
        bundle::export(lib, None, dest.clone(), &STOP)
            .unwrap()
            .apply(lib)
            .unwrap();
        fs::read(dest).unwrap()
    }
}

fn save(lib: &Library, mode: Mode, png: Option<&[u8]>) -> Result<(), String> {
    save_cancelable(lib.directory(), &lib.songs()[0], mode, png, &STOP)
}
fn read_choice(lib: &Library) -> Stored {
    load(lib.directory(), &lib.songs()[0]).unwrap()
}

#[test]
fn manual_hide_reset_and_zip_export_preserve_song_original_and_default() {
    let f = Temp::new();
    let mut lib = f.imported();
    let initial = f.export(&mut lib);
    let index = f.dir().join("music.pnlib");
    let old_index = fs::read(&index).unwrap();
    let song = &lib.songs()[0].path;
    let info = song.with_extension("info");
    let info_bytes = fs::read(&info).unwrap();
    assert_eq!(
        read_choice(&lib),
        Stored {
            mode: Mode::Auto,
            bytes: Some(PNG.to_vec())
        }
    );
    assert!(!f.dir().join("pn-covers").exists());
    save(&lib, Mode::Manual, Some(RED)).unwrap();
    assert_eq!(
        automatic(lib.directory(), &lib.songs()[0])
            .unwrap()
            .as_deref(),
        Some(PNG)
    );
    let mut lib = Library::open(f.dir()).unwrap();
    assert_eq!(
        read_choice(&lib),
        Stored {
            mode: Mode::Manual,
            bytes: Some(RED.to_vec())
        }
    );
    for hidden in [false, true] {
        if hidden {
            save(&lib, Mode::Hidden, None).unwrap();
        }
        assert_eq!(
            read_choice(&lib).mode,
            if hidden { Mode::Hidden } else { Mode::Manual }
        );
        let bytes = f.export(&mut lib);
        let files = zip::read(&bytes).unwrap();
        let doc = manifest::parse(&files["library.json"]).unwrap();
        let t = &doc.tracks[0];
        let json = std::str::from_utf8(&files["library.json"]).unwrap();
        assert!(json.contains(&format!(r#""UserCover":{}"#, !hidden)));
        assert!(json.contains(&format!(r#""HasCover":{}"#, !hidden)));
        assert_eq!(t.cover_hidden(), hidden);
        assert_eq!(files[&bundle::original_key(&sha256(ORIGINAL))], ORIGINAL);
        assert_eq!(t.cover, (!hidden).then(|| sha256(RED)));
        assert_eq!(
            files.get(&bundle::cover_key(t)).map(Vec::as_slice),
            (!hidden).then_some(RED)
        );
        let path = f.0.join(format!("copy-{hidden}.zip"));
        fs::write(&path, &bytes).unwrap();
        let mut copy = Library::open(f.0.join(format!("copy-{hidden}"))).unwrap();
        bundle::import(&copy, path, &STOP)
            .unwrap()
            .apply(&mut copy)
            .unwrap();
        assert_eq!(
            read_choice(&copy).bytes.as_deref(),
            (!hidden).then_some(RED)
        );
        assert_eq!(f.export(&mut copy), bytes);
        assert_eq!(fs::read(&info).unwrap(), info_bytes);
        assert_eq!(fs::read(info.with_extension("image")).unwrap(), PNG);
        assert_eq!(fs::read(&index).unwrap(), old_index);
    }
    save(&lib, Mode::Auto, None).unwrap();
    assert_eq!(read_choice(&lib).bytes.as_deref(), Some(PNG));
    assert_eq!(f.export(&mut lib), initial);
    assert_eq!(fs::read(&index).unwrap(), old_index);
}

#[test]
fn local_choice_survives_rename_reimport_undo_and_profile_move() {
    let f = Temp::new();
    let mut lib = f.imported();
    save(&lib, Mode::Manual, Some(RED)).unwrap();
    let id = lib.songs()[0].id;
    lib.rename(id, "Исправлено").unwrap();
    let result = bundle::import(&lib, f.0.join("import.zip"), &STOP)
        .unwrap()
        .apply(&mut lib)
        .unwrap();
    assert_eq!(result.existing, 1);
    lib.remove(&[id]).unwrap();
    lib.undo().unwrap();
    let before = f.export(&mut lib);
    let moved = f.0.join("Перенос");
    fs::rename(f.dir(), &moved).unwrap();
    let mut lib = Library::open(moved).unwrap();
    assert_eq!(read_choice(&lib).bytes.as_deref(), Some(RED));
    assert_eq!(f.export(&mut lib), before);
    save(&lib, Mode::Auto, None).unwrap();
    assert_eq!(read_choice(&lib).bytes.as_deref(), Some(PNG));
}

#[test]
fn cancelled_busy_stale_or_changed_source_preserves_last_choice() {
    let f = Temp::new();
    let mut lib = f.external();
    let old = lib.songs()[0].clone();
    let path = file(&f.dir(), &old);
    let stage = path.with_extension("writing");
    save(&lib, Mode::Manual, Some(RED)).unwrap();
    let original = fs::read(&path).unwrap();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    save(&lib, Mode::Manual, Some(RED)).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
    assert!(save_cancelable(&f.dir(), &old, Mode::Hidden, None, &AtomicBool::new(true)).is_err());
    fs::write(&stage, b"someone else").unwrap();
    assert_eq!(save(&lib, Mode::Hidden, None).unwrap_err(), BUSY);
    assert_eq!(fs::read(&stage).unwrap(), b"someone else");
    fs::remove_file(&stage).unwrap();
    fs::write(&old.path, b"changed").unwrap();
    assert_eq!(save(&lib, Mode::Hidden, None).unwrap_err(), CHANGED);
    lib.refresh(old.id, sha256(b"changed")).unwrap();
    assert_eq!(
        read_choice(&lib),
        Stored {
            mode: Mode::Auto,
            bytes: None
        }
    );
    fs::write(&old.path, ORIGINAL).unwrap();
    assert_eq!(
        save_cancelable(&f.dir(), &old, Mode::Hidden, None, &STOP).unwrap_err(),
        CHANGED
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(!stage.exists());
}

#[test]
fn invalid_local_or_rehashed_foreign_cover_is_never_published() {
    let f = Temp::new();
    let mut lib = f.external();
    let song = &lib.songs()[0];
    let mut wide = RED.to_vec();
    wide[16..20].copy_from_slice(&513u32.to_be_bytes());
    let crc = pianino_midi::deflate::crc32(&wide[12..29]);
    wide[29..33].copy_from_slice(&crc.to_be_bytes());
    assert!(image::valid(&wide));
    for data in [ORIGINAL, &RED[1..], &wide, &vec![0; MAX_PNG + 1]] {
        assert!(save(&lib, Mode::Manual, Some(data)).is_err());
    }
    assert!(save(&lib, Mode::Auto, Some(RED)).is_err());
    assert!(save(&lib, Mode::Manual, None).is_err());
    assert!(!lib.directory().join("pn-covers").exists());
    save(&lib, Mode::Manual, Some(RED)).unwrap();
    let path = file(&f.dir(), song);
    let raw = fs::read(&path).unwrap();
    for n in 0..raw.len() {
        assert!(parse(song, &raw[..n]).is_err());
    }
    for i in [0, 8, 16, 48, 49] {
        let mut data = raw[..raw.len() - 32].to_vec();
        data[i] ^= 1;
        data.extend(sha256(&data));
        assert!(parse(song, &data).is_err());
    }
    let mut corrupt = raw.clone();
    corrupt[HEADER] ^= 1;
    fs::write(&path, &corrupt).unwrap();
    assert!(load(&f.dir(), song).is_err());
    let dest = f.0.join("bad.zip");
    assert!(bundle::export(&lib, None, dest.clone(), &STOP).is_err());
    assert!(!dest.exists());
    assert!(save(&lib, Mode::Hidden, None).is_err());
    assert_eq!(fs::read(&path).unwrap(), corrupt);
    fs::write(&path, &raw).unwrap();
    let bytes = f.export(&mut lib);
    let data = zip::read(&bytes).unwrap();
    assert!(
        data.iter()
            .any(|(k, v)| k.starts_with("covers/") && v == RED)
    );
}

#[test]
fn damaged_original_prevents_reset_but_leaves_manual_choice_intact() {
    let f = Temp::new();
    let lib = f.imported();
    save(&lib, Mode::Manual, Some(RED)).unwrap();
    let path = lib.songs()[0].path.with_extension("image");
    fs::write(&path, RED).unwrap();
    assert!(save(&lib, Mode::Auto, None).is_err());
    assert_eq!(read_choice(&lib).bytes.as_deref(), Some(RED));
    assert!(bundle::export(&lib, None, f.0.join("export.zip"), &STOP).is_err());
    assert_eq!(fs::read(&path).unwrap(), RED);
}

#[cfg(unix)]
#[test]
fn refuse_redirected_storage_and_import_directory() {
    use std::os::unix::fs::symlink;
    let f = Temp::new();
    let lib = f.imported();
    let song = &lib.songs()[0];
    let folder = lib.directory().join("pn-covers");
    let elsewhere = f.0.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    symlink(&elsewhere, &folder).unwrap();
    assert!(load(lib.directory(), song).is_err());
    assert!(save(&lib, Mode::Manual, Some(RED)).is_err());
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    fs::remove_file(&folder).unwrap();
    fs::create_dir(&folder).unwrap();
    let path = file(lib.directory(), song);
    symlink(&song.path, &path).unwrap();
    assert!(save(&lib, Mode::Hidden, None).is_err());
    assert!(load(lib.directory(), song).is_err());
    fs::remove_file(&path).unwrap();
    let dir = song.path.parent().unwrap();
    let other = f.0.join("other");
    fs::rename(dir, &other).unwrap();
    symlink(&other, dir).unwrap();
    assert!(automatic(lib.directory(), song).is_err());
    assert!(bundle::export(&lib, None, f.0.join("export.zip"), &STOP).is_err());
}

const WEB: &str = "HTTPS · img.example.org";
const RELEASE: &str = "MusicBrainz · Аня и Лея · Этюд 🎹 · 11111111-2222-3333-4444-555555555555";

#[test]
fn origin_changes_independently_of_pixels_and_stays_out_of_zip() {
    let f = Temp::new();
    let mut lib = f.imported();
    let dir = f.dir();
    let song = lib.songs()[0].clone();
    let path = file(&dir, &song);
    let assign = |label| save_with_origin(&dir, &song, Mode::Manual, Some(RED), Some(label), &STOP);
    assert_eq!(origin(&dir, &song).unwrap(), None);
    save(&lib, Mode::Manual, Some(RED)).unwrap();
    let old = fs::read(&path).unwrap();
    assert_eq!(&old[..8], b"PNCOVER1");
    let archive = f.export(&mut lib);
    let mut last = old.clone();
    for label in [
        WEB,
        "Страница · onlinesequencer.net",
        "Страница · www.virtualpiano.net",
        "Изображение страницы · onlinesequencer.net",
        "Изображение страницы · www.virtualpiano.net",
        ARCHIVE_ORIGIN,
        RELEASE,
    ] {
        assign(label).unwrap();
        let raw = fs::read(&path).unwrap();
        assert_ne!(last, raw);
        assert_eq!(&raw[..8], b"PNCOVER2");
        let (body, checksum) = raw.split_at(raw.len() - 32);
        assert_eq!(sha256(body), checksum);
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        assign(label).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
        let mut reopened = Library::open(dir.clone()).unwrap();
        let (saved, attribution) = load_with_origin(&dir, &reopened.songs()[0]).unwrap();
        assert_eq!(saved.bytes.as_deref(), Some(RED));
        assert_eq!(attribution.as_deref(), Some(label));
        assert_eq!(origin(&dir, &song).unwrap(), attribution);
        assert_eq!(f.export(&mut reopened), archive);
        last = raw;
    }
    save(&lib, Mode::Manual, Some(RED)).unwrap();
    assert_eq!(fs::read(&path).unwrap(), old);
    assert_eq!(origin(&dir, &song).unwrap(), None);
    for mode in [Mode::Hidden, Mode::Auto] {
        assign(RELEASE).unwrap();
        save(&lib, mode, None).unwrap();
        let (stored, label) = load_with_origin(&dir, &song).unwrap();
        assert_eq!(stored.mode, mode);
        assert_eq!(label, None);
    }
    assert!(!path.exists());
}

#[test]
fn source_label_rejects_urls_credentials_invalid_ids_and_oversize_attribution() {
    let f = Temp::new();
    let lib = f.external();
    let (dir, song) = (lib.directory(), &lib.songs()[0]);
    let assign = |mode, png, label| save_with_origin(dir, song, mode, png, Some(label), &STOP);
    let oversized = RELEASE.replace("Этюд", &"a".repeat(MAX_ORIGIN));
    for label in [
        "",
        "file:///tmp/cover.png",
        "https://img.example.org",
        "Страница · virtualpiano.net/path",
        "Страница · onlinesequencer.net.example.org",
        "Страница · img.example.org",
        "Изображение страницы · img.example.org",
        "Изображение страницы · onlinesequencer.net/path",
        "Архив · выбрано вручную · https://example.org",
        "HTTPS · https://example.org/path",
        "HTTPS · img.example.org?token=secret",
        "HTTPS · img.example.org:443",
        "HTTPS · user:password@slides.example.org",
        "HTTPS · 10.0.0.1",
        "HTTPS · .example.org",
        "HTTPS · img.example.local",
        "HTTPS · abc.localhost",
        "HTTPS · img.example.org\n",
        "HTTPS · -invalid.org",
        "HTTPS · invalid-.org",
        "MusicBrainz · Исполнитель · Альбом · ../invalid",
        "MusicBrainz · https://example.org/?token=123 · 11111111-2222-3333-4444-555555555555",
        "MusicBrainz · Автор · 00000000-0000-0000-0000-000000000000",
        &oversized,
    ] {
        assert_eq!(
            assign(Mode::Manual, Some(RED), label).unwrap_err(),
            INVALID_ORIGIN
        );
    }
    for mode in [Mode::Auto, Mode::Hidden] {
        assert_eq!(assign(mode, None, WEB).unwrap_err(), INVALID_ORIGIN);
    }
    assert!(!dir.join("pn-covers").exists());
    let mut exact = RELEASE.to_owned();
    exact.insert_str(
        "MusicBrainz · ".len(),
        &"a".repeat(MAX_ORIGIN - exact.len()),
    );
    assign(Mode::Manual, Some(RED), &exact).unwrap();
    assert_eq!(origin(dir, song).unwrap(), Some(exact));
}

#[test]
fn damaged_attribution_and_forged_lengths_never_publish_or_erase_a_choice() {
    let f = Temp::new();
    let lib = f.external();
    let (dir, song) = (lib.directory(), &lib.songs()[0]);
    let path = file(dir, song);
    save_with_origin(dir, song, Mode::Manual, Some(RED), Some(WEB), &STOP).unwrap();
    let raw = fs::read(&path).unwrap();
    for n in 0..raw.len() {
        assert!(parse(song, &raw[..n]).is_err());
    }
    let (body, _) = raw.split_at(raw.len() - 32);
    let mut broken = raw.clone();
    broken[HEADER + 2 + WEB.len() - 1] = b'x';
    fs::write(&path, &broken).unwrap();
    assert!(origin(dir, song).is_err());
    assert!(load(dir, song).is_err());
    assert!(bundle::export(&lib, None, f.0.join("damaged.zip"), &STOP).is_err());
    assert!(save(&lib, Mode::Auto, None).is_err());
    assert_eq!(fs::read(&path).unwrap(), broken);
    for mutation in [0, 1, 2, 3, 4, 5] {
        let mut forged = body.to_vec();
        match mutation {
            0 => forged.truncate(HEADER + 1),
            1 => forged[HEADER..HEADER + 2].copy_from_slice(&u16::MAX.to_le_bytes()),
            2 => forged[HEADER + 2] = 255,
            3 => forged[HEADER + 2 + WEB.len() - 1] = b'?',
            4 => forged[48] = 2,
            _ => forged[HEADER..HEADER + 2].fill(0),
        }
        forged.extend(sha256(&forged));
        assert!(parse(song, &forged).is_err());
    }
}

#[test]
fn cancellation_or_existing_writer_cannot_change_only_an_origin() {
    let f = Temp::new();
    let lib = f.external();
    let (dir, song) = (lib.directory(), &lib.songs()[0]);
    let path = file(dir, song);
    let assign =
        |label, stop| save_with_origin(dir, song, Mode::Manual, Some(RED), Some(label), stop);
    assign(RELEASE, &STOP).unwrap();
    let before = fs::read(&path).unwrap();
    let cancelled = AtomicBool::new(true);
    assert!(assign(WEB, &cancelled).is_err());
    let stage = path.with_extension("writing");
    fs::write(&stage, b"preserve").unwrap();
    assert_eq!(assign(WEB, &STOP).unwrap_err(), BUSY);
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::read(&stage).unwrap(), b"preserve");
    assert_eq!(origin(dir, song).unwrap().as_deref(), Some(RELEASE));
}
