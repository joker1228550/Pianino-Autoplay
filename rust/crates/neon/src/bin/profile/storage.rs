//! Bounded, read-only storage accounting. Classify only fixed, documented
//! areas; unknown files stay protected. Logical bytes are not allocated
//! disk space. Do not follow links or open the contents of personal files.
use super::{destination, hex};
use crate::{State, checked_path, redirected, state};
use pianino_midi::project_file::sha256;
use std::{collections::BTreeMap, fmt::Write as _, fs, path::Path};

const MAX_ENTRIES: usize = 100_000;
const MAX_DEPTH: usize = 32;
const BAD: &str = "Не удалось обследовать выбранное хранилище.";

#[derive(Clone, Copy)]
enum Mode {
    Native,
    Legacy,
}

impl Mode {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "native" => Ok(Self::Native),
            "legacy-app" => Ok(Self::Legacy),
            _ => Err("Укажите native или legacy-app.".into()),
        }
    }
}

/// The exact .NET 3.18.7 Windows portable scope, independent of where the
/// whole installation was moved. External overrides are NOT guessed.
/// Path identity framing is from pinned UpdateDownloadCache.ProfileScope.
pub(super) fn portable_scope() -> String {
    let settings = "APP:USERDATA";
    let playlist = "APP:USERDATA/PLAYLIST";
    let framed = format!(
        "pianino-cache-scope-1\n{}:{settings}{}:{playlist}",
        settings.len(),
        playlist.len()
    );
    hex(&sha256(framed.as_bytes()))[..32].to_owned()
}

fn category(mode: Mode, path: &Path, scope: &str) -> &'static str {
    let parts: Vec<_> = path
        .iter()
        .map(|part| part.to_str().unwrap_or("").to_ascii_lowercase())
        .collect();
    let part = |i: usize| parts.get(i).map(String::as_str).unwrap_or("");
    match mode {
        Mode::Native => match part(0) {
            "music" => "music",
            "versions" => "versions",
            "models" | "model" => "models",
            "recordings" => "recordings",
            "results" => "results",
            "exports" => "exports",
            "diagnostics" if part(1) == "game-audio" => "recordings",
            "diagnostics" if part(1) == "analysis" => "results",
            "diagnostics" | "logs" => "diagnostics",
            "downloads" => "downloads",
            "temporary" | "temp" => "temporary",
            "cache" => "cache",
            "shortcuts.v1" | "settings-review.v1" | "neon-ui3180.json" => "settings",
            _ => "unknown-protected",
        },
        Mode::Legacy => match part(0) {
            "userdata" => match part(1) {
                "playlist" => "music",
                "workspace" => match part(2) {
                    "original-midi" => "original-midi",
                    "metadata" => "metadata",
                    "song-recognition" => "recognition-protected",
                    "versions" => "versions",
                    _ => "workspace-protected",
                },
                "diagnostics" if part(2) == "game-audio" => "recordings",
                "diagnostics" if part(2) == "analysis" => "results",
                "logs" | "diagnostics" => "diagnostics",
                "exports" => "exports",
                "updates" => "updates-protected",
                "browser" => "browser-protected",
                _ => "settings-protected",
            },
            "cache" if part(1) == "profiles" && part(2) == scope => match part(3) {
                "catalog" => "catalog-cache",
                "covers" => "cover-cache",
                "temporary" => "temporary",
                "downloads" => "downloads",
                "updates" => "updates-protected",
                "worker-environment" => "runtime-protected",
                "song-recognition" => "recognition-protected",
                "webview2" => "browser-protected",
                _ => "cache-protected",
            },
            "cache" if part(1) == "profiles" => "other-profile-protected",
            "cache" => "cache-protected",
            "models" | "songrecognitionworker" => "models-runtime-protected",
            "playlist" => "stock-music",
            _ => "installation-protected",
        },
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Usage {
    files: u64,
    bytes: u64,
}

#[derive(Default)]
struct Scan {
    groups: BTreeMap<&'static str, Usage>,
    entries: usize,
    links: u64,
    unavailable: u64,
    limited: bool,
}

impl Scan {
    fn visit(&mut self, root: &Path, folder: &Path, mode: Mode, scope: &str, depth: usize) {
        if depth > MAX_DEPTH {
            self.limited = true;
            return;
        }
        let Ok(guard) = destination::Directory::acquire(folder) else {
            self.unavailable += 1;
            return;
        };
        let Ok(entries) = fs::read_dir(folder) else {
            self.unavailable += 1;
            return;
        };
        for item in entries {
            if self.entries >= MAX_ENTRIES {
                self.limited = true;
                break;
            }
            self.entries += 1;
            let Ok(item) = item else {
                self.unavailable += 1;
                continue;
            };
            if guard.check().is_err() {
                self.unavailable += 1;
                return;
            }
            let path = item.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                self.unavailable += 1;
                continue;
            };
            if redirected(&meta) {
                self.links += 1;
            } else if meta.is_dir() {
                self.visit(root, &path, mode, scope, depth + 1);
            } else if meta.is_file() {
                // Every logical directory entry is counted once. No claim
                // about compression, sparse blocks or physical hard links.
                if !matches!(state(&path), State::File(n) if n == meta.len()) {
                    self.unavailable += 1;
                    continue;
                }
                let Ok(relative) = path.strip_prefix(root) else {
                    self.unavailable += 1;
                    continue;
                };
                let usage = self
                    .groups
                    .entry(category(mode, relative, scope))
                    .or_default();
                usage.files += 1;
                usage.bytes = usage.bytes.saturating_add(meta.len());
            } else {
                self.unavailable += 1;
            }
        }
        if guard.check().is_err() {
            self.unavailable += 1;
        }
    }
}

pub(super) fn report_text(root: &Path, mode: &str) -> Result<String, String> {
    checked_path(root)?;
    let mode = Mode::parse(mode)?;
    let guard = destination::Directory::acquire(root).map_err(|_| BAD)?;
    let scope = portable_scope();
    let mut scan = Scan::default();
    scan.visit(root, root, mode, &scope, 0);
    guard.check()?;
    let mut report = String::from("PIANINO-STORAGE-USAGE-1\n");
    let mut total = Usage::default();
    for (name, value) in scan.groups {
        total.files += value.files;
        total.bytes = total.bytes.saturating_add(value.bytes);
        writeln!(
            report,
            "category={name};files={};logical-bytes={}",
            value.files, value.bytes
        )
        .unwrap();
    }
    writeln!(
        report,
        "total.files={}\ntotal.logical-bytes={}\nskipped.links={}\nskipped.unavailable={}\nlimited={}\ncomplete={}\nallocation=not-measured\nsnapshot=non-atomic\nwrites=none",
        total.files, total.bytes, scan.links, scan.unavailable, scan.limited,
        !scan.limited && scan.unavailable == 0 && scan.links == 0
    ).unwrap();
    Ok(report)
}

pub(super) fn report(root: &Path, mode: &str) -> Result<(), String> {
    print!("{}", report_text(root, mode)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn usage_counts_fixed_areas_and_unknown_without_following_links() {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "pn-usage-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let scope = portable_scope();
        for (path, data) in [
            ("UserData/playlist/keep.mid".to_owned(), b"abc".as_slice()),
            (
                "UserData/workspace/original-midi/one.mid".to_owned(),
                b"12345".as_slice(),
            ),
            (
                "UserData/workspace/song-recognition/checkpoint".to_owned(),
                b"abcde".as_slice(),
            ),
            (
                format!("Cache/profiles/{scope}/covers/cover.image"),
                b"12".as_slice(),
            ),
            (
                "Cache/profiles/other/covers/keep".to_owned(),
                b"9876".as_slice(),
            ),
        ] {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, data).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("UserData"), root.join("link")).unwrap();
        let mut scan = Scan::default();
        scan.visit(&root, &root, Mode::Legacy, &scope, 0);
        assert_eq!(scan.groups["music"].bytes, 3);
        assert_eq!(scan.groups["original-midi"].bytes, 5);
        assert_eq!(scan.groups["recognition-protected"].bytes, 5);
        assert_eq!(scan.groups["cover-cache"].bytes, 2);
        assert_eq!(scan.groups["other-profile-protected"].bytes, 4);
        assert_eq!(scan.groups.values().map(|v| v.bytes).sum::<u64>(), 19);
        #[cfg(unix)]
        assert_eq!(scan.links, 1);
        assert_eq!(scan.unavailable, 0);
        assert!(!scan.limited);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn protected_classes_do_not_rely_on_extensions() {
        let scope = portable_scope();
        assert_eq!(
            category(Mode::Native, Path::new("Music/asset.tmp"), &scope),
            "music"
        );
        assert_eq!(
            category(Mode::Native, Path::new("Versions/old.pending"), &scope),
            "versions"
        );
        assert_eq!(
            category(Mode::Native, Path::new("unknown/image.png"), &scope),
            "unknown-protected"
        );
        assert_eq!(
            category(Mode::Native, Path::new("neon-ui3180.json"), &scope),
            "settings"
        );
        assert_eq!(
            category(Mode::Native, Path::new("neon-ui3180.json.bak"), &scope),
            "unknown-protected"
        );
    }

    #[test]
    fn actual_native_usage_report_keeps_exact_wire_without_opening_settings() {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "pn-native-usage-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        // Accounting reads metadata only; even opaque/corrupt settings are
        // counted without importing or exposing their private contents.
        const UI: &[u8] = b"private\xffsentinel";
        fs::write(root.join("neon-ui3180.json"), UI).unwrap();
        fs::write(root.join("unknown.json"), b"keep").unwrap();
        let wire = report_text(&root, "native").unwrap();
        assert_eq!(
            wire,
            format!(
                "PIANINO-STORAGE-USAGE-1\ncategory=settings;files=1;logical-bytes={}\ncategory=unknown-protected;files=1;logical-bytes=4\ntotal.files=2\ntotal.logical-bytes={}\nskipped.links=0\nskipped.unavailable=0\nlimited=false\ncomplete=true\nallocation=not-measured\nsnapshot=non-atomic\nwrites=none\n",
                UI.len(),
                UI.len() + 4
            )
        );
        assert!(!wire.contains("private") && !wire.contains("neon-ui3180.json"));
        assert_eq!(fs::read(root.join("neon-ui3180.json")).unwrap(), UI);
        fs::remove_dir_all(root).unwrap();
    }
}
