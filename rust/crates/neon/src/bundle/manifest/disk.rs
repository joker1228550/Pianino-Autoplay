//! Exact active PlaylistIndex / PlaylistWorkspaceState v1 schemas.
//! Reference: pinned 3.18.7 PlaylistLibrary.cs and PlaylistWorkspace.cs.
//! The shared ZIP manifest grammar validates every retained entry.
use super::*;

pub(crate) struct DiskTrack {
    pub track: Track,
    // Only used to select an existing stable metadata identity. Not exported.
    pub source: String,
}

pub(crate) struct DiskIndex {
    pub tracks: Vec<DiskTrack>,
    pub trash: usize,
    pub repeat: String,
    pub shuffle: bool,
}

fn reader(data: &[u8], limit: usize) -> Read<Reader<'_>> {
    if data.len() > limit {
        return Err(TOO_BIG);
    }
    let text = std::str::from_utf8(data).map_err(|_| BAD_TRACK)?;
    Ok(Reader::new(text.strip_prefix('\u{feff}').unwrap_or(text)))
}

pub(crate) fn index(data: &[u8]) -> Read<DiskIndex> {
    let mut r = reader(data, 8 * 1024 * 1024)?;
    let mut rows = Vec::new();
    let mut ids = HashSet::new();
    let mut trash = 0usize;
    let mut repeat = String::new();
    let mut shuffle = false;
    r.object(
        &["Version", "Entries", "LegacyImported", "Repeat", "Shuffle"],
        |r, key| {
            match key {
                "Version" => {
                    if uint(r, 1)? != 1 {
                        return Err(BAD_TRACK);
                    }
                }
                "Entries" => r.array(|r| {
                    if rows.len() >= 10_000 {
                        return Err(BAD_TRACK);
                    }
                    let mut track = Track::default();
                    let mut source = String::new();
                    entry(r, &mut track, Some(&mut source))?;
                    if !valid_id(&track.id)
                        || track.ext != "autoplay"
                        || !valid_name(&track.title, 512)
                        || !ids.insert(track.id.to_ascii_lowercase())
                    {
                        return Err(BAD_TRACK);
                    }
                    rows.push(DiskTrack { track, source });
                    Ok(())
                })?,
                "LegacyImported" => {
                    r.boolean()?;
                }
                "Shuffle" => shuffle = r.boolean()?,
                "Repeat" => repeat = string(r, 32)?,
                "Trash" | "ExtendedTrash3130" => {
                    if !r.null() {
                        r.array(|r| {
                            trash += 1;
                            if trash > 10_000 {
                                return Err(BAD_TRACK);
                            }
                            r.skip(2)
                        })?;
                    }
                }
                _ => r.skip(1)?,
            }
            Ok(())
        },
    )?;
    r.finish()?;
    Ok(DiskIndex {
        tracks: rows,
        trash,
        repeat,
        shuffle,
    })
}

pub(crate) fn groups(data: &[u8]) -> Read<Vec<Group>> {
    let mut r = reader(data, 4 * 1024 * 1024)?;
    let mut groups = Vec::new();
    let mut left = MAX_LINKS;
    r.object(&["Version", "Collections"], |r, key| {
        match key {
            "Version" => {
                if uint(r, 1)? != 1 {
                    return Err(BAD_GROUP);
                }
            }
            "Collections" => r.array(|r| {
                if groups.len() >= 100 {
                    return Err(BAD_GROUP);
                }
                groups.push(group(r, &mut left)?);
                Ok(())
            })?,
            // Active collection, queue and session are not executed or copied.
            _ => r.skip(1)?,
        }
        Ok(())
    })?;
    r.finish()?;
    Ok(groups)
}

/// Only the opened identity and cue are portable. Search, sort, active
/// collection and pending queue are deliberately not returned.
pub(crate) struct SavedSession {
    pub opened: String,
    pub revision: i64,
    pub position_ms: f64,
}

pub(crate) fn session(data: &[u8]) -> Read<Option<SavedSession>> {
    let mut r = reader(data, 4 * 1024 * 1024)?;
    let mut result = None;
    r.object(&["Version", "Collections"], |r, key| {
        match key {
            "Version" => {
                if uint(r, 1)? != 1 {
                    return Err(BAD_GROUP);
                }
            }
            "Session" => {
                let mut saved = SavedSession {
                    opened: String::new(),
                    revision: 0,
                    position_ms: 0.0,
                };
                r.object(
                    &[
                        "Revision",
                        "SelectedId",
                        "OpenedId",
                        "Search",
                        "Sort",
                        "TopIndex",
                        "PositionMs",
                    ],
                    |r, key| {
                        match key {
                            "OpenedId" => {
                                saved.opened = string(r, 32)?;
                                if !saved.opened.is_empty() && !valid_id(&saved.opened) {
                                    return Err(BAD_GROUP);
                                }
                            }
                            "SelectedId" => {
                                let selected = string(r, 32)?;
                                if !selected.is_empty() && !valid_id(&selected) {
                                    return Err(BAD_GROUP);
                                }
                            }
                            "Revision" => {
                                saved.revision =
                                    r.number()?.parse::<i64>().map_err(|_| BAD_GROUP)?;
                                if saved.revision < 0 {
                                    return Err(BAD_GROUP);
                                }
                            }
                            "PositionMs" => {
                                saved.position_ms = r.real()?;
                                if !saved.position_ms.is_finite()
                                    || !(0.0..=86_400_000.0).contains(&saved.position_ms)
                                {
                                    return Err(BAD_GROUP);
                                }
                            }
                            "Search" => {
                                string(r, 512)?;
                            }
                            "Sort" => {
                                uint(r, 3)?;
                            }
                            "TopIndex" => {
                                uint(r, 10_000)?;
                            }
                            _ => r.skip(2)?,
                        }
                        Ok(())
                    },
                )?;
                result = Some(saved);
            }
            _ => r.skip(1)?,
        }
        Ok(())
    })?;
    r.finish()?;
    Ok(result)
}

#[derive(Default)]
pub(crate) struct Appearance {
    pub revision: i64,
    title: String,
    known: String,
    artist: String,
    album: String,
    year: String,
    pub user_cover: String,
    pub auto_cover: String,
    pub hidden: bool,
}

pub(crate) fn appearance(data: &[u8], identity: &str) -> Read<Appearance> {
    let mut r = reader(data, 32_768)?;
    let mut result = Appearance::default();
    r.object(&["Version", "Identity", "Revision"], |r, key| {
        match key {
            "Version" => {
                if uint(r, 1)? != 1 {
                    return Err(BAD_TRACK);
                }
            }
            "Identity" => {
                if string(r, 8192)? != identity {
                    return Err(BAD_TRACK);
                }
            }
            "Revision" => {
                result.revision = r.number()?.parse::<i64>().map_err(|_| BAD_TRACK)?;
                if result.revision < 0 {
                    return Err(BAD_TRACK);
                }
            }
            "UserTitle" => result.title = optional(r, 512)?,
            "KnownTitle" => result.known = optional(r, 512)?,
            "Artist" => result.artist = optional(r, 512)?,
            "Album" => result.album = optional(r, 512)?,
            "Year" => result.year = optional(r, 32)?,
            "UserCoverFile" => result.user_cover = optional(r, 128)?,
            "AutoCoverFile" => result.auto_cover = optional(r, 128)?,
            "CoverHidden" => result.hidden = r.boolean()?,
            _ => r.skip(1)?,
        }
        Ok(())
    })?;
    r.finish()?;
    Ok(result)
}

impl DiskTrack {
    pub(crate) fn expects_cover(&self) -> bool {
        self.track.extra.has_cover
    }

    pub(crate) fn apply_appearance(&mut self, value: Appearance, cover: Option<Digest>) {
        let extra = &mut self.track.extra;
        extra.user_title = !value.title.is_empty();
        extra.title = if extra.user_title {
            value.title
        } else {
            value.known
        };
        extra.artist = value.artist;
        extra.album = value.album;
        extra.year = value.year;
        extra.user_cover = cover.is_some() && !value.user_cover.is_empty();
        extra.cover_hidden = value.hidden;
        extra.has_cover = cover.is_some();
        self.track.cover = cover;
    }
}
