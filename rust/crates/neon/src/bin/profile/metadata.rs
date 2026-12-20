//! Resolve the pinned 3.18.x metadata identities without opening Source.
//! The only files read are the selected profile's records and named covers.
use super::{Budget, Files, Read, hex, required};
use crate::{Roots, State, profile_image, profile_manifest::disk, state};
use pianino_midi::project_file::sha256;
use std::path::Path;

const PATH_REVIEW: &str = "Старый ключ сведений требует отдельной проверки.";
const WEB_REVIEW: &str = "Веб-ключ сведений требует отдельной проверки.";

fn fold_windows(value: &str) -> Read<String> {
    // Exact common ASCII/Russian subset of .NET Framework's invariant
    // casing. Reject other alphabets rather than guess a cache identity.
    if !value.chars().all(|c| {
        (c.is_ascii() && !c.is_control()) || matches!(c, '\u{0410}'..='\u{044f}' | 'Ё' | 'ё')
    }) {
        return Err(PATH_REVIEW);
    }
    Ok(value.to_uppercase())
}

fn windows_path(value: &str) -> Read<String> {
    let path = value.replace('/', "\\");
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    let b = path.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1..3] != *b":\\" {
        return Err(PATH_REVIEW);
    }
    let rest = path[3..].trim_end_matches('\\');
    if !rest.is_empty()
        && rest.split('\\').any(|part| {
            part.is_empty()
                || part == "."
                || part == ".."
                || part.ends_with(['.', ' '])
                || part.contains([':', '"', '<', '>', '|', '*', '?'])
        })
    {
        return Err(PATH_REVIEW);
    }
    fold_windows(path.trim_end_matches('\\'))
}

fn native_path(path: &Path) -> Read<String> {
    let value = path.to_str().ok_or(PATH_REVIEW)?;
    if cfg!(windows) {
        windows_path(value)
    } else {
        Ok(value.trim_end_matches('/').into())
    }
}

// UpdateDownloadCache.ProfileScope: use logical selected roots, not the
// filesystem's canonical spelling, and frame UTF-16 lengths as in .NET.
pub(super) fn cache_scope(roots: &Roots) -> Read<String> {
    let app = native_path(&roots.app)?;
    let sep = if cfg!(windows) { '\\' } else { '/' };
    let prefix = format!("{app}{sep}");
    let scope_part = |path: &Path| -> Read<String> {
        let path = native_path(path)?;
        let part = if path == app {
            "app:.".into()
        } else if let Some(relative) = path.strip_prefix(&prefix) {
            format!("app:{}", relative.replace('\\', "/"))
        } else {
            format!("absolute:{path}")
        };
        if cfg!(windows) {
            fold_windows(&part)
        } else {
            Ok(part)
        }
    };
    let settings = scope_part(&roots.settings)?;
    let playlist = scope_part(&roots.playlist)?;
    let data = format!(
        "pianino-cache-scope-1\n{}:{settings}{}:{playlist}",
        settings.encode_utf16().count(),
        playlist.encode_utf16().count()
    );
    Ok(hex(&sha256(data.as_bytes()))[..32].into())
}

// Only canonical ASCII URLs whose normalization is unambiguous. No URL is
// requested, parsed as a local path, printed, or exported from this module.
fn web_key(source: &str) -> Read<Option<(bool, String)>> {
    let Some((scheme, rest)) = source.split_once("://") else {
        return Ok(None);
    };
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https") {
        return Err(WEB_REVIEW);
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = rest[..end].to_ascii_lowercase();
    let port = if scheme == "https" { ":443" } else { ":80" };
    let host = authority.strip_suffix(port).unwrap_or(&authority);
    if host.is_empty()
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
        || host
            .split('.')
            .any(|label| label.is_empty() || label.starts_with('-') || label.ends_with('-'))
    {
        return Err(WEB_REVIEW);
    }
    let recognized = matches!(
        host,
        "onlinesequencer.net"
            | "www.onlinesequencer.net"
            | "virtualpiano.net"
            | "www.virtualpiano.net"
    );
    let host = if host == "www.onlinesequencer.net" {
        "onlinesequencer.net"
    } else {
        host
    };
    let tail = &rest[end..];
    if !tail.bytes().all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(
                c,
                b'/' | b'-' | b'_' | b'.' | b'~' | b'?' | b'&' | b'=' | b'#'
            )
    }) {
        return Err(WEB_REVIEW);
    }
    let tail = tail.split('#').next().unwrap_or_default();
    let path = tail.split('?').next().unwrap_or_default();
    if path.split('/').any(|p| p == "." || p == "..") || path.contains("//") {
        return Err(WEB_REVIEW);
    }
    let stable_web = recognized && scheme == "https";
    if host == "onlinesequencer.net" {
        let id = path
            .strip_prefix('/')
            .unwrap_or(path)
            .split('/')
            .next()
            .unwrap_or_default();
        if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(Some((
                stable_web,
                format!("url:https://onlinesequencer.net/{id}"),
            )));
        }
    }
    let slash = if tail.starts_with('/') { "" } else { "/" };
    Ok(Some((
        stable_web,
        format!("url:{scheme}://{host}{slash}{tail}"),
    )))
}

fn stable_identity(row: &disk::DiskTrack) -> Read<String> {
    if let Some((true, key)) = web_key(&row.source)? {
        return Ok(key);
    }
    Ok(row.track.original_hash().map_or_else(
        || format!("entry:{}", row.track.id),
        |hash| format!("content:sha256:{}", hex(&hash)),
    ))
}

fn legacy_file(value: &str) -> Read<String> {
    // A Windows provenance path can be hashed even on the Unix test host.
    // It is NEVER passed to a filesystem operation.
    let bytes = value.as_bytes();
    if cfg!(windows) || bytes.get(1) == Some(&b':') || value.starts_with(r"\\?\") {
        let path = windows_path(value)?;
        return Ok(format!("file:{}", path.replace('\\', "/")));
    }
    if !value.starts_with('/')
        || value.contains('\\')
        || value.split('/').any(|p| p == "." || p == "..")
        || value.contains("//")
        || value.chars().any(char::is_control)
    {
        return Err(PATH_REVIEW);
    }
    Ok(format!("file:{}", value.to_uppercase()))
}

fn fallback_identity(roots: &Roots, row: &disk::DiskTrack) -> Read<String> {
    if let Some((_, key)) = web_key(&row.source)? {
        return Ok(key);
    }
    if !row.source.trim().is_empty() {
        return legacy_file(&row.source);
    }
    let owned = row.track.original_hash().map_or_else(
        || roots.playlist.join(format!("{}.autoplay", row.track.id)),
        |hash| {
            roots
                .settings
                .join("workspace/original-midi")
                .join(format!("{}.mid", hex(&hash)))
        },
    );
    legacy_file(owned.to_str().ok_or(PATH_REVIEW)?)
}

#[derive(Default)]
pub(super) struct Evidence {
    bytes: Vec<u8>,
    pub(super) fallback: usize,
    pub(super) automatic: usize,
    pub(super) snapshots: Files,
    pub(super) cached_images: Files,
    pub(super) missing_automatic: Vec<(String, String)>,
}

impl Evidence {
    fn record(&mut self, identity: &str, data: Option<&[u8]>) {
        self.bytes.extend_from_slice(&sha256(identity.as_bytes()));
        self.bytes.push(u8::from(data.is_some()));
        if let Some(data) = data {
            self.bytes.extend_from_slice(&sha256(data));
        }
    }

    pub(super) fn digest(&self) -> [u8; 32] {
        sha256(&self.bytes)
    }

    pub(super) fn notices(&self) -> Vec<String> {
        if self.missing_automatic.is_empty() {
            return Vec::new();
        }
        let mut lines = vec![format!(
            "Автоматический кэш изображений: отсутствует {}; музыка и сведения сохранены. Пользовательские обложки остаются обязательными вложениями.",
            self.missing_automatic.len()
        )];
        for (id, name) in &self.missing_automatic {
            lines.push(format!(
                "OPTIONAL-AUTO-CACHE-1 entry={id}; file={name}; state=missing; action=preserve-metadata-without-image"
            ));
        }
        lines
    }
}

fn stored(
    root: &Path,
    identity: &str,
    budget: &mut Budget,
    evidence: &mut Evidence,
) -> Read<Option<disk::Appearance>> {
    let key = hex(&sha256(identity.as_bytes()));
    let path = root.join(format!("{key}.json"));
    if state(&path) == State::Missing {
        if state(&path.with_extension("json.bak")) != State::Missing {
            return Err("Резервные сведения требуют явного выбора.");
        }
        evidence.record(identity, None);
        return Ok(None);
    }
    let data = required(&path, budget)?;
    let value = disk::appearance(&data, identity)?;
    evidence.record(identity, Some(&data));
    evidence.snapshots.insert(format!("{key}.json"), data);
    Ok(Some(value))
}

fn cover_name<'a>(name: &'a str, key: &str, user: bool) -> Read<&'a str> {
    let kind = if user { "user" } else { "auto" };
    name.strip_prefix(&format!("{kind}-{key}-"))
        .and_then(|s| s.strip_suffix(".image"))
        .filter(|s| {
            s.len() == 16
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .ok_or("Недопустимое имя обложки.")
}

pub(super) fn apply(
    roots: &Roots,
    row: &mut disk::DiskTrack,
    files: &mut Files,
    budget: &mut Budget,
    evidence: &mut Evidence,
) -> Read<()> {
    let root = roots.settings.join("workspace/metadata");
    let stable = stable_identity(row)?;
    let mut selected = stable.clone();
    let mut value = stored(&root, &stable, budget, evidence)?;
    // A committed stable record always wins. The legacy reader only adopts
    // a previous positive revision when the stable revision is absent/zero.
    if value.as_ref().is_none_or(|v| v.revision == 0) && state(&root) != State::Missing {
        let fallback = fallback_identity(roots, row)?;
        if fallback != stable {
            if let Some(previous) = stored(&root, &fallback, budget, evidence)? {
                if previous.revision > 0 {
                    selected = fallback;
                    value = Some(previous);
                    evidence.fallback += 1;
                }
            }
        }
    }
    let Some(value) = value else {
        if row.expects_cover() {
            return Err("Сведения или обложка отсутствуют.");
        }
        return Ok(());
    };
    let key = hex(&sha256(selected.as_bytes()));
    let user = !value.user_cover.is_empty();
    let auto = !value.auto_cover.is_empty();
    // Validate stored names even when the user deliberately hid the image.
    if user {
        cover_name(&value.user_cover, &key, true)?;
    }
    if auto {
        cover_name(&value.auto_cover, &key, false)?;
    }
    let cover = if value.hidden && !user {
        None
    } else if user || auto {
        let (name, folder) = if user {
            (&value.user_cover, root.join("covers"))
        } else {
            let scope = cache_scope(roots)?;
            evidence.record(&format!("cache-scope:{scope}"), None);
            (
                &value.auto_cover,
                roots.app.join("Cache/profiles").join(scope).join("covers"),
            )
        };
        let short = cover_name(name, &key, user)?;
        let path = folder.join(name);
        if !user && state(&path) == State::Missing {
            // Automatic page images are a regenerable cache. Bind absence
            // into the proposal so appearance/disappearance invalidates it.
            // Permission failures, redirections and corrupt files still fail.
            evidence.record(name, None);
            evidence
                .missing_automatic
                .push((row.track.id.clone(), name.clone()));
            None
        } else {
            // A hidden manual image is still personal data. Preserve its
            // exact asset and binding while retaining CoverHidden in metadata.
            let data = required(&path, budget)?;
            let digest = sha256(&data);
            if data.len() > 2 * 1024 * 1024
                || !profile_image::valid(&data)
                || !hex(&digest).starts_with(short)
            {
                return Err("Обложка не прошла проверку.");
            }
            evidence.record(name, Some(&data));
            if !user {
                evidence.cached_images.insert(name.clone(), data.clone());
            }
            files.insert(format!("covers/{}.image", row.track.id), data);
            if !user {
                evidence.automatic += 1;
            }
            Some(digest)
        }
    } else if row.expects_cover() {
        return Err("Обложка из индекса отсутствует.");
    } else {
        None
    };
    row.apply_appearance(value, cover);
    Ok(())
}

#[cfg(test)]
#[path = "metadata_cache_tests.rs"]
mod cache_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Overrides;
    use std::path::PathBuf;

    #[test]
    fn url_keys_preserve_case_and_do_not_accept_ambiguous_forms() {
        assert_eq!(
            web_key("HTTPS://WWW.ONLINESEQUENCER.NET:443/123/Track?x=1#part").unwrap(),
            Some((true, "url:https://onlinesequencer.net/123".into()))
        );
        assert_eq!(
            web_key("https://virtualpiano.net/Music/AbC/?x=Y#part").unwrap(),
            Some((true, "url:https://virtualpiano.net/Music/AbC/?x=Y".into()))
        );
        assert_eq!(
            web_key("http://onlinesequencer.net/123").unwrap(),
            Some((false, "url:https://onlinesequencer.net/123".into()))
        );
        for url in [
            "https://user@onlinesequencer.net/123",
            "https://onlinesequencer.net:444/123",
            "https://virtualpiano.net/a/../b",
            "https://virtualpiano.net/a%2Fb",
        ] {
            assert!(web_key(url).is_err());
        }
    }

    #[test]
    fn old_path_keys_are_lexical_and_fail_closed() {
        assert_eq!(
            legacy_file(r"C:\Old\Музыка\Утро.mid").unwrap(),
            "file:C:/OLD/МУЗЫКА/УТРО.MID"
        );
        for path in [
            r"C:\Old\..\Music\song.mid",
            r"C:\Old\song.mid:stream",
            "relative.mid",
            r"\\server\share\song.mid",
        ] {
            assert!(legacy_file(path).is_err());
        }
    }

    #[test]
    fn portable_scope_is_independent_of_install_location() {
        let (a, b, local) = if cfg!(windows) {
            (r"C:\Pianino", r"D:\Pianino", r"C:\Local")
        } else {
            ("/old/Pianino", "/new/Pianino", "/local")
        };
        let roots = |app: &str| {
            Roots::new(
                PathBuf::from(app),
                PathBuf::from(local),
                Overrides::default(),
            )
            .unwrap()
        };
        let first = cache_scope(&roots(a)).unwrap();
        assert_eq!(first, cache_scope(&roots(b)).unwrap());
        let (settings, playlist) = if cfg!(windows) {
            ("APP:USERDATA", "APP:USERDATA/PLAYLIST")
        } else {
            ("app:UserData", "app:UserData/playlist")
        };
        let expected = format!(
            "pianino-cache-scope-1\n{}:{settings}{}:{playlist}",
            settings.len(),
            playlist.len()
        );
        assert_eq!(first, hex(&sha256(expected.as_bytes()))[..32]);
    }
}
