//! This exact ignored test is executed by the native gate after running the
//! pinned original CLR fixture. Missing evidence is an error, never a skip.
use super::{Preferences, Range};
use pianino_midi::legacy::JsonReader;
use std::{collections::BTreeMap, fs, path::Path};

fn text(path: &Path) -> String {
    let bytes = fs::read(path).expect("original CLR vector file is required");
    assert!(bytes.len() <= 65536);
    String::from_utf8(
        bytes
            .strip_prefix(b"\xef\xbb\xbf")
            .unwrap_or(&bytes)
            .to_vec(),
    )
    .unwrap()
}
fn rectangle(reader: &mut JsonReader<'_>) -> Result<[i32; 4], &'static str> {
    let mut values = vec![];
    reader.array(|r| {
        if values.len() >= 4 {
            return Err("rectangle bound");
        }
        values.push(
            r.number()?
                .parse::<i32>()
                .map_err(|_| "rectangle integer")?,
        );
        Ok(())
    })?;
    values.try_into().map_err(|_| "rectangle length")
}

#[test]
#[ignore = "requires the native pinned original CLR HUD fixture"]
fn original_clr_schema_range_and_geometry_vectors_agree() {
    let root = std::env::var_os("PIANINO_LEGACY_HUD_FIXTURE")
        .map(std::path::PathBuf::from)
        .expect("direct original CLR fixture must be supplied");
    assert!(root.is_absolute() && root.is_dir());
    let json = text(&root.join("vectors.json"));
    let mut reader = JsonReader::new(&json);
    let mut settings = BTreeMap::new();
    let mut placed = vec![];
    let mut ranges = vec![];
    let mut normalized = 0;
    reader
        .object(
            &[
                "schema",
                "settings",
                "bounds",
                "ranges",
                "invalid_pitch_rejections",
            ],
            |r, key| {
                match key {
                    "schema" => assert_eq!(r.string()?, "pianino.legacy-hud.clr-vectors.v1"),
                    "settings" => r.array(|r| {
                        assert!(settings.len() < 9);
                        let mut name = String::new();
                        let mut file = None;
                        let mut value = None;
                        r.object(&["name", "origin", "file", "value"], |r, k| {
                            match k {
                                "name" => name = r.string()?.into_owned(),
                                "file" => {
                                    if !r.null() {
                                        file = Some(r.string()?.into_owned());
                                    }
                                }
                                "value" => {
                                    value = Some(Preferences::parse(r.raw_value()?.as_bytes())?)
                                }
                                _ => r.skip(0)?,
                            }
                            Ok(())
                        })?;
                        let value = value.unwrap();
                        if matches!(
                            name.as_str(),
                            "default"
                                | "import"
                                | "versionless-factory"
                                | "versionless-custom"
                                | "clamp-low"
                                | "clamp-high"
                        ) {
                            let file = file.as_ref().unwrap();
                            assert_eq!(Path::new(file).file_name().unwrap(), file.as_str());
                            assert_eq!(
                                Preferences::parse(text(&root.join(file)).as_bytes()).unwrap(),
                                value,
                                "original Load: {name}"
                            );
                            normalized += 1;
                        } else {
                            assert!(matches!(
                                name.as_str(),
                                "nonfinite" | "invalid-json" | "missing-file"
                            ));
                            assert_eq!(value, Preferences::default());
                        }
                        assert!(settings.insert(name, value).is_none());
                        Ok(())
                    })?,
                    "bounds" => r.array(|r| {
                        assert!(placed.len() < 54);
                        let mut name = String::new();
                        let mut area = [0; 4];
                        let mut expected = [0; 4];
                        let mut count = 0usize;
                        r.object(&["setting", "viewport", "white_count", "bounds"], |r, k| {
                            match k {
                                "setting" => name = r.string()?.into_owned(),
                                "viewport" => area = rectangle(r)?,
                                "bounds" => expected = rectangle(r)?,
                                "white_count" => {
                                    count = r.number()?.parse().map_err(|_| "white count")?
                                }
                                _ => r.skip(0)?,
                            }
                            Ok(())
                        })?;
                        assert!(matches!(count, 10 | 36));
                        placed.push((name, area, count, expected));
                        Ok(())
                    })?,
                    "ranges" => r.array(|r| {
                        assert!(ranges.len() < 6);
                        let mut pitches = vec![];
                        let mut first = 0usize;
                        let mut count = 0usize;
                        r.object(
                            &["name", "pitches", "first_white", "white_count"],
                            |r, k| {
                                match k {
                                    "pitches" => r.array(|r| {
                                        assert!(pitches.len() < 128);
                                        pitches
                                            .push(r.number()?.parse::<u8>().map_err(|_| "pitch")?);
                                        Ok(())
                                    })?,
                                    "first_white" => {
                                        first = r.number()?.parse().map_err(|_| "first white")?
                                    }
                                    "white_count" => {
                                        count = r.number()?.parse().map_err(|_| "white count")?
                                    }
                                    _ => r.skip(0)?,
                                }
                                Ok(())
                            },
                        )?;
                        ranges.push((pitches, first, count));
                        Ok(())
                    })?,
                    "invalid_pitch_rejections" => assert_eq!(r.number()?, "2"),
                    _ => r.skip(0)?,
                }
                Ok(())
            },
        )
        .unwrap();
    reader.finish().unwrap();
    assert_eq!(settings.len(), 9);
    assert_eq!(normalized, 6);
    assert_eq!(placed.len(), 54);
    assert_eq!(ranges.len(), 6);
    for (name, area, count, expected) in placed {
        assert_eq!(
            settings[&name].bounds(area, count),
            Some(expected),
            "original Place: {name} {area:?} {count}"
        );
    }
    let white = |pitch: &u8| !matches!(pitch % 12, 1 | 3 | 6 | 8 | 10);
    for (pitches, first, count) in ranges {
        let actual = Range::score(
            pitches.iter().min().copied().unwrap_or(255),
            pitches.iter().max().copied().unwrap_or(0),
        );
        assert_eq!(
            (36..actual.first).filter(white).count(),
            first,
            "original ForPitches: {pitches:?}"
        );
        assert_eq!(actual.whites, count, "original ForPitches: {pitches:?}");
        assert_eq!((actual.first..=actual.last).filter(white).count(), count);
    }
    assert!(Preferences::parse(text(&root.join("hud-invalid.json")).as_bytes()).is_err());
    assert!(
        crate::desktop_settings::legacy_hud::Review::load(&root.join("hud-missing.json")).is_err()
    );
    println!(
        "LEGACY_HUD_ORACLE settings=6 bounds=54 ranges=6 settings_refused=2 original_pitch_refused=2"
    );
}
