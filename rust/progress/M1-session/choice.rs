//! Exercise two views of one session record using the production reader/writer.
use crate::session::{Choice, Pin, Request, Store};
use std::{fs, path::Path};

pub fn capture_row(dir: &Path, shown: Choice, newer: Choice, pin: Pin) -> Request {
    let path = dir.join("studio.pns");
    let initial = fs::read(&path).unwrap();
    let mut writer = Store::open(dir.to_owned()).unwrap();
    writer.save(Some(shown), None).unwrap();
    let mut window = Store::open(dir.to_owned()).unwrap();
    let displayed = Request::Displayed(window.opened().unwrap());
    assert_eq!(window.draft(), Some(pin));

    // A second owner writes a newer position while the first still shows C.
    writer.save(Some(newer), None).unwrap();
    assert!(window.save(Some(shown), None).is_err());
    assert_eq!(window.opened(), Some(shown));
    let current = Store::open(dir.to_owned()).unwrap();
    assert_eq!(Request::Latest.resolve(current.opened()), Some(newer));
    assert_eq!(displayed.resolve(current.opened()), Some(shown));
    assert_eq!(current.draft(), Some(pin));
    assert_eq!(fs::read(&path).unwrap(), initial);
    displayed
}

pub fn reject_damage(dir: &Path) {
    let path = dir.join("studio.pns");
    let initial = fs::read(&path).unwrap();
    let mut previous = Store::open(dir.to_owned()).unwrap();
    let mut edited = previous.opened().unwrap();
    edited.frame = 0;
    let mut broken = initial.clone();
    broken[17] ^= 1;
    let truncated = initial[..initial.len() - 1].to_vec();
    let mut extended = initial.clone();
    extended.push(0);
    for data in [broken, truncated, extended] {
        fs::write(&path, &data).unwrap();
        assert!(Store::open(dir.to_owned()).is_err());
        assert!(previous.save(Some(edited), None).is_err());
        assert_eq!(fs::read(&path).unwrap(), data);
    }
    fs::write(&path, initial).unwrap();
    let restored = Store::open(dir.to_owned()).unwrap();
    assert_eq!(restored.opened(), previous.opened());
    assert_eq!(restored.draft(), previous.draft());
    assert!(!path.with_extension("pns.writing").exists());
}
