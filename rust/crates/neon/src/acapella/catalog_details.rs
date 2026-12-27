//! Read-only G05 details. Workers probe bounded catalog sources; painting
//! uses this finished snapshot and never opens or decodes an audio file.
use super::binding::{Binding, Catalog, SongIdentity};
use pianino_output::OperationError;
use std::{collections::HashMap, fs::File, io, sync::atomic::AtomicBool};

pub const LINK_PAGE: usize = 3;
const CANCELLED: &str = "Чтение библиотеки вокала отменено.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Available,
    Missing,
    Unavailable,
    Changed,
    Verified,
    Unverified,
}

impl Availability {
    pub fn label(self) -> &'static str {
        match self {
            Self::Available => "Доступность: файл доступен",
            Self::Missing => "Доступность: файл не найден",
            Self::Unavailable => "Доступность: файл недоступен",
            Self::Changed => "Доступность: размер файла изменился",
            Self::Verified => "Доступность: файл и PCM проверены",
            Self::Unverified => "Доступность: проверка не завершена",
        }
    }
}

pub struct Composition {
    pub song: SongIdentity,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub song: SongIdentity,
    pub label: String,
}

pub struct Details {
    source: Binding,
    pub availability: Availability,
    frames: Option<u64>,
    pub issue: String,
    pub links: Vec<Link>,
}

impl Details {
    pub fn matches(&self, source: &Binding) -> bool {
        self.source.same_audio_source(source)
    }

    pub fn frames(&self) -> Option<u64> {
        self.frames
    }

    pub fn duration_label(&self) -> String {
        self.frames.map_or_else(
            || "Длительность: не рассчитана · Обновить".into(),
            |frames| {
                let millis = frames * 1000 / u64::from(pianino_preview::RATE);
                format!(
                    "Длительность: {:02}:{:02}.{:03} · PCM",
                    millis / 60_000,
                    millis / 1000 % 60,
                    millis % 1000
                )
            },
        )
    }

    pub fn can_analyze(&self) -> bool {
        matches!(
            self.availability,
            Availability::Available | Availability::Unverified
        )
    }

    pub fn page_start(&self, offset: usize) -> usize {
        if self.links.is_empty() {
            0
        } else {
            (offset / LINK_PAGE * LINK_PAGE).min((self.links.len() - 1) / LINK_PAGE * LINK_PAGE)
        }
    }

    pub fn page_label(&self, offset: usize) -> String {
        if self.links.is_empty() {
            "Связанные композиции: нет сохранённых связей".into()
        } else {
            let first = self.page_start(offset);
            format!(
                "Связанные композиции: {}–{} из {}",
                first + 1,
                (first + LINK_PAGE).min(self.links.len()),
                self.links.len()
            )
        }
    }
}

#[derive(Default)]
pub struct Snapshot {
    rows: Vec<Details>,
}

fn availability(source: &Binding) -> Availability {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
    }
    match options.open(source.path()) {
        Ok(file) => match file.metadata() {
            Ok(meta) if meta.is_file() && meta.len() == source.source_bytes() => {
                Availability::Available
            }
            Ok(meta) if meta.is_file() => Availability::Changed,
            _ => Availability::Unavailable,
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Availability::Missing,
        Err(_) => Availability::Unavailable,
    }
}

impl Snapshot {
    /// Probe readability and saved size only. SHA-256 and actual PCM duration
    /// belong to one explicitly selected source, never to the whole catalog.
    /// A missing/corrupt library index is distinct from an absent composition.
    pub fn read(
        catalog: &Catalog,
        known: Option<&[Composition]>,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        Self::read_typed(catalog, known, stop).map_err(|error| match error {
            OperationError::Cancelled => CANCELLED.into(),
            OperationError::Fault(error) => error,
        })
    }

    pub fn read_typed(
        catalog: &Catalog,
        known: Option<&[Composition]>,
        stop: &AtomicBool,
    ) -> Result<Self, OperationError> {
        Self::read_with(catalog, known, stop, availability)
    }

    fn read_with(
        catalog: &Catalog,
        known: Option<&[Composition]>,
        stop: &AtomicBool,
        mut probe: impl FnMut(&Binding) -> Availability,
    ) -> Result<Self, OperationError> {
        OperationError::check_stop(stop)?;
        let names: HashMap<_, _> = known
            .unwrap_or_default()
            .iter()
            .map(|row| (row.song.id, row))
            .collect();
        let mut rows = Vec::with_capacity(catalog.tracks.len());
        for source in &catalog.tracks {
            OperationError::check_stop(stop)?;
            let state = probe(source);
            OperationError::check_stop(stop)?;
            let links = catalog
                .linked_songs(source)
                .iter()
                .map(|&song| {
                    let label = match names.get(&song.id) {
                        Some(row) if row.song.digest == song.digest => {
                            format!("{} · #{}", row.title, song.id)
                        }
                        Some(row) => {
                            format!("{} · #{} · другая версия композиции", row.title, song.id)
                        }
                        None if known.is_some() => {
                            format!("Композиция #{} · нет в текущей библиотеке", song.id)
                        }
                        None => format!("Композиция #{} · библиотека недоступна", song.id),
                    };
                    Link { song, label }
                })
                .collect();
            rows.push(Details {
                source: source.clone(),
                availability: state,
                frames: None,
                issue: String::new(),
                links,
            });
        }
        OperationError::check_stop(stop)?;
        Ok(Self { rows })
    }

    pub fn get(&self, source: &Binding) -> Option<&Details> {
        self.rows
            .iter()
            .find(|row| row.source.same_audio_source(source))
    }

    /// Measurement display only: this never authorizes binding or playback.
    /// The caller supplies the actual worker result for this exact source.
    pub fn record_analysis(&mut self, source: &Binding, result: Result<u64, String>) -> bool {
        let Some(row) = self
            .rows
            .iter_mut()
            .find(|row| row.source.same_audio_source(source))
        else {
            return false;
        };
        row.frames = None;
        match result {
            Ok(frames) if frames != 0 && frames <= super::audio::MAX_PERFORMANCE_FRAMES => {
                row.frames = Some(frames);
                row.availability = Availability::Verified;
                row.issue.clear();
            }
            Ok(_) => {
                row.availability = Availability::Unverified;
                row.issue = "Не удалось подтвердить длительность PCM.".into();
            }
            Err(error) => {
                row.availability = Availability::Unverified;
                row.issue = error;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::{
        binding::{Settings, Store},
        test_fs::TestDir,
    };
    use std::{fs, sync::atomic::Ordering};

    fn track(root: &TestDir, id: u64, name: &str) -> Binding {
        Binding::attach(
            SongIdentity {
                id,
                digest: [id as u8; 32],
            },
            root.file(name, b"saved source bytes"),
            Settings::default(),
            &AtomicBool::new(false),
        )
        .unwrap()
    }

    #[test]
    fn metadata_catalog_keeps_every_owner_of_exact_source_without_touching_records() {
        let root = TestDir::new("g05-linked");
        let store = Store::new(&root.0);
        let stop = AtomicBool::new(false);
        let first = track(&root, 1, "one.wav");
        let mut bindings = vec![first.clone()];
        for id in 2..=7 {
            bindings.push(
                first
                    .reuse_for(
                        SongIdentity {
                            id,
                            digest: [id as u8; 32],
                        },
                        Settings {
                            volume: id as u8,
                            ..Settings::default()
                        },
                        &stop,
                    )
                    .unwrap(),
            );
        }
        let second = track(&root, 8, "two.wav");
        bindings.push(second.clone());
        for binding in &bindings {
            store.save(binding, None).unwrap();
        }
        let catalog = store.catalog(&stop).unwrap();
        assert_eq!(catalog.tracks.len(), 2);
        assert_eq!(
            catalog.linked_songs(&first),
            bindings[..7].iter().map(Binding::song).collect::<Vec<_>>()
        );
        assert_eq!(catalog.linked_songs(&second), [second.song()]);
        for binding in bindings {
            assert_eq!(store.load(binding.song()).unwrap(), Some(binding));
        }
        fs::remove_file(first.path()).unwrap();
        let again = store.catalog(&stop).unwrap();
        assert_eq!(again.linked_songs(&first).len(), 7);
        assert!(!first.path().exists());
    }

    #[test]
    fn worker_probe_distinguishes_missing_changed_and_unreadable_sources_without_decoding() {
        let root = TestDir::new("g05-probe");
        let store = Store::new(&root.0);
        let tracks = [
            track(&root, 1, "available.wav"),
            track(&root, 2, "missing.wav"),
            track(&root, 3, "changed.wav"),
            track(&root, 4, "directory.wav"),
        ];
        for track in &tracks {
            store.save(track, None).unwrap();
        }
        fs::remove_file(tracks[1].path()).unwrap();
        fs::write(tracks[2].path(), b"changed length").unwrap();
        fs::remove_file(tracks[3].path()).unwrap();
        fs::create_dir(tracks[3].path()).unwrap();
        let catalog = store.catalog(&AtomicBool::new(false)).unwrap();
        let snapshot = Snapshot::read(&catalog, Some(&[]), &AtomicBool::new(false)).unwrap();
        for (source, state) in tracks.iter().zip([
            Availability::Available,
            Availability::Missing,
            Availability::Changed,
            Availability::Unavailable,
        ]) {
            let row = snapshot.get(source).unwrap();
            assert_eq!(row.availability, state);
            assert_eq!(row.frames(), None);
        }
        assert_eq!(fs::read(tracks[0].path()).unwrap(), b"saved source bytes");
        assert_eq!(fs::read(tracks[2].path()).unwrap(), b"changed length");
        assert!(tracks[3].path().is_dir());
    }

    #[test]
    fn names_require_both_song_identity_parts_and_all_links_remain_pageable() {
        let root = TestDir::new("g05-link-versions");
        let store = Store::new(&root.0);
        let stop = AtomicBool::new(false);
        let source = track(&root, 1, "source.wav");
        for id in 1..=7 {
            let binding = source
                .reuse_for(
                    SongIdentity {
                        id,
                        digest: [id as u8; 32],
                    },
                    Settings::default(),
                    &stop,
                )
                .unwrap();
            store.save(&binding, None).unwrap();
        }
        let catalog = store.catalog(&stop).unwrap();
        let known = [
            Composition {
                song: source.song(),
                title: "Exact title".into(),
            },
            Composition {
                song: SongIdentity {
                    id: 2,
                    digest: [99; 32],
                },
                title: "Changed title".into(),
            },
        ];
        let snapshot = Snapshot::read(&catalog, Some(&known), &stop).unwrap();
        let row = snapshot.get(&source).unwrap();
        assert_eq!(row.links[0].label, "Exact title · #1");
        assert_eq!(
            row.links[1].label,
            "Changed title · #2 · другая версия композиции"
        );
        assert_eq!(
            row.links[2].label,
            "Композиция #3 · нет в текущей библиотеке"
        );
        assert_eq!(row.page_label(0), "Связанные композиции: 1–3 из 7");
        assert_eq!(row.page_label(3), "Связанные композиции: 4–6 из 7");
        assert_eq!(row.page_label(999), "Связанные композиции: 7–7 из 7");
        let unreadable = Snapshot::read(&catalog, None, &stop).unwrap();
        assert!(
            unreadable.get(&source).unwrap().links[0]
                .label
                .ends_with("библиотека недоступна")
        );
    }

    #[test]
    fn cancelled_scan_never_publishes_partial_details_and_refresh_discards_old_duration() {
        let root = TestDir::new("g05-details-cancel");
        let store = Store::new(&root.0);
        let source = track(&root, 1, "one.wav");
        let other = track(&root, 2, "two.wav");
        store.save(&source, None).unwrap();
        store.save(&other, None).unwrap();
        let stop = AtomicBool::new(false);
        let catalog = store.catalog(&stop).unwrap();
        let mut calls = 0;
        assert_eq!(
            Snapshot::read_with(&catalog, Some(&[]), &stop, |_| {
                calls += 1;
                stop.store(true, Ordering::Release);
                Availability::Available
            })
            .err(),
            Some(OperationError::Cancelled)
        );
        assert_eq!(calls, 1);
        stop.store(false, Ordering::Release);
        let mut snapshot = Snapshot::read(&catalog, Some(&[]), &stop).unwrap();
        assert!(snapshot.record_analysis(
            &source,
            Ok(u64::from(pianino_preview::RATE) * 2 + u64::from(pianino_preview::RATE) / 4)
        ));
        assert_eq!(
            snapshot.get(&source).unwrap().duration_label(),
            "Длительность: 00:02.250 · PCM"
        );
        assert_eq!(snapshot.get(&other).unwrap().frames(), None);
        assert!(!snapshot.record_analysis(&track(&root, 3, "other.wav"), Ok(1)));
        let again = Snapshot::read(&catalog, Some(&[]), &stop).unwrap();
        assert_eq!(again.get(&source).unwrap().frames(), None);
        assert_eq!(fs::read(source.path()).unwrap(), b"saved source bytes");
    }
}
