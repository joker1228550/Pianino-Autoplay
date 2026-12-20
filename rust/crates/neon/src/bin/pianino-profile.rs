//! Discover legacy roots and explicitly stage a verified, inactive revision.
//! The operator supplies the application and LocalAppData roots explicitly.
#[path = "../bundle.rs"]
#[allow(dead_code)]
mod bundle;
#[path = "../catalog_destination.rs"]
#[allow(dead_code)]
mod catalog_destination;
#[path = "../catalog_project.rs"]
#[allow(dead_code)]
mod catalog_project;
#[path = "../current_bundle.rs"]
#[allow(dead_code)]
mod current_bundle;
#[cfg(any(windows, test))]
#[path = "../desktop_settings.rs"]
#[allow(dead_code)]
mod desktop_settings;
#[path = "../diagnostics.rs"]
#[allow(dead_code)]
mod diagnostics;
#[cfg(test)]
#[path = "../keys.rs"]
#[allow(dead_code)]
mod keys;
#[path = "../legacy_restore.rs"]
#[allow(dead_code)]
mod legacy_restore;
#[path = "../library.rs"]
#[allow(dead_code)]
mod library;
#[cfg(any(windows, test))]
#[path = "../midi_import_settings.rs"]
#[allow(dead_code)]
mod midi_import_settings;
#[path = "../music_transfer.rs"]
#[allow(dead_code)]
mod music_transfer;
#[path = "../notes.rs"]
#[allow(dead_code)]
mod notes;
#[path = "profile/plan.rs"]
mod plan;
#[path = "../queue.rs"]
#[allow(dead_code)]
mod queue;
#[path = "../recovery.rs"]
#[allow(dead_code)]
mod recovery;
#[path = "../session.rs"]
#[allow(dead_code)]
mod session;
#[path = "../shortcuts.rs"]
#[allow(dead_code)]
mod shortcuts;
use bundle::{image as profile_image, manifest as profile_manifest, zip as profile_zip};
#[path = "../shortcut_bindings.rs"]
#[allow(dead_code)]
mod shortcut_bindings;
#[path = "../text_commands.rs"]
#[allow(dead_code)]
mod text_commands;
#[path = "profile/verify.rs"]
mod verify;
use std::{
    ffi::OsString,
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Default, PartialEq, Eq)]
struct Overrides {
    common: Option<PathBuf>,
    settings: Option<PathBuf>,
    playlist: Option<PathBuf>,
    browser: Option<PathBuf>,
    logs: Option<PathBuf>,
}

#[derive(Debug)]
struct StageRequest {
    once: bool,
    directory: PathBuf,
    fingerprint: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct RecoverJson {
    settings: bool,
    library: bool,
    workspace: bool,
}

#[derive(Debug)]
struct Roots {
    app: PathBuf,
    local: PathBuf,
    common: PathBuf,
    settings: PathBuf,
    playlist: PathBuf,
    browser: Option<PathBuf>,
    logs: PathBuf,
    explicit: bool,
    verify: bool,
    plan: Option<PathBuf>,
    stage: Option<StageRequest>,
    use_backup: bool,
    recover: RecoverJson,
    keep_active_library: bool,
}

fn checked_path(path: &Path) -> Result<PathBuf, &'static str> {
    let text = path.to_str().ok_or("Путь должен быть Unicode.")?;
    if !path.is_absolute() || text.chars().any(char::is_control) {
        return Err("Укажите полный локальный путь.");
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if !matches!(path.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return Err("Сетевые пути и пути устройств не поддерживаются.");
        }
    }
    for part in path.components() {
        match part {
            Component::ParentDir => return Err("Путь не должен содержать .."),
            Component::Normal(name) => {
                let name = name.to_str().ok_or("Путь должен быть Unicode.")?;
                if cfg!(windows) && (name.contains(':') || name.ends_with(['.', ' '])) {
                    return Err("Неоднозначное имя файла Windows.");
                }
            }
            _ => {}
        }
    }
    Ok(path.components().collect())
}

fn pick(value: Option<PathBuf>, fallback: PathBuf) -> Result<PathBuf, &'static str> {
    checked_path(&value.unwrap_or(fallback))
}

impl Roots {
    fn new(app: PathBuf, local: PathBuf, o: Overrides) -> Result<Self, &'static str> {
        let app = checked_path(&app)?;
        let local = checked_path(&local)?;
        let explicit = o != Overrides::default();
        let common = pick(o.common, app.join("UserData"))?;
        let settings = pick(o.settings, common.clone())?;
        let playlist = pick(o.playlist, common.join("playlist"))?;
        let logs = pick(o.logs, common.join("logs"))?;
        let browser = o.browser.as_deref().map(checked_path).transpose()?;
        Ok(Self {
            app,
            local,
            common,
            settings,
            playlist,
            browser,
            logs,
            explicit,
            verify: false,
            plan: None,
            stage: None,
            use_backup: false,
            recover: RecoverJson::default(),
            keep_active_library: false,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Missing,
    Directory,
    File(u64),
    Blocked,
}

// Do not follow reparse points, even in a parent of an explicitly selected
// directory. This is a metadata-only snapshot, not authority for later I/O.
fn redirected(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn state(path: &Path) -> State {
    let mut ancestors: Vec<_> = path.ancestors().collect();
    ancestors.reverse();
    for part in ancestors {
        let meta = match fs::symlink_metadata(part) {
            Ok(m) => m,
            Err(e) if e.kind() == ErrorKind::NotFound => return State::Missing,
            Err(_) => return State::Blocked,
        };
        if redirected(&meta) {
            return State::Blocked;
        }
        if part == path {
            return if meta.is_dir() {
                State::Directory
            } else if meta.is_file() {
                State::File(meta.len())
            } else {
                State::Blocked
            };
        }
        if !meta.is_dir() {
            return State::Blocked;
        }
    }
    State::Blocked
}

#[derive(Debug)]
struct Probe {
    role: &'static str,
    path: PathBuf,
    state: State,
}

#[derive(Debug)]
struct Inventory {
    probes: Vec<Probe>,
    historical: bool,
}

impl Inventory {
    fn add(&mut self, role: &'static str, path: PathBuf) -> State {
        let status = state(&path);
        self.probes.push(Probe {
            role,
            path,
            state: status,
        });
        status
    }

    fn known_files(&mut self, role: &'static str, root: &Path, names: &[&str]) {
        for name in names {
            self.add(role, root.join(name));
            self.add(role, root.join(format!("{name}.bak")));
        }
    }

    fn discover(roots: &Roots) -> Self {
        let mut out = Self {
            probes: Vec::new(),
            historical: false,
        };
        out.add("application", roots.app.clone());
        let marker = out.add("portable-marker", roots.app.join("portable.mode"));
        out.add("profile", roots.common.clone());
        out.add("settings", roots.settings.clone());
        out.add("playlist", roots.playlist.clone());
        out.add("logs", roots.logs.clone());
        if let Some(browser) = &roots.browser {
            out.add("browser-root-only", browser.clone());
        }
        // Cache scope and browser data are not scanned. This also avoids
        // copying credentials, cookies and executable environments.
        out.add("cache-root-only", roots.app.join("Cache"));
        out.add("stock-playlist", roots.app.join("playlist"));
        let journal = out.add(
            "legacy-migration-journal",
            roots.settings.join("storage-migration3174.json"),
        );
        let journal_backup = out.add(
            "legacy-migration-journal",
            roots.settings.join("storage-migration3174.json.bak"),
        );
        out.add(
            "legacy-migration-lock",
            roots.settings.join("storage-migration3174.lock"),
        );
        out.add(
            "preserved-conflicts",
            roots.settings.join("migration-preserved"),
        );
        out.known_files(
            "settings-file",
            &roots.settings,
            &[
                "settings.json",
                "lastsession.autoplay",
                "current-song.json",
                "previous-studio.json",
                "history.json",
                "execution-profiles.json",
                "manual-overlay31710.json",
                "preview-audio.json",
                "last-game.json",
                "last-playback.json",
                "neon-ui3180.json",
                "neon-performance3187.json",
                "neon-performance-results3187.json",
                "interface.json",
            ],
        );
        out.known_files(
            "playlist-file",
            &roots.playlist,
            &[
                "library.json",
                "workspace.json",
                "session.json",
                "view.json",
                "catalog-download-queue.json",
            ],
        );
        for (role, root, name) in [
            ("originals", &roots.settings, "workspace/original-midi"),
            ("metadata", &roots.settings, "workspace/metadata"),
            ("recognition", &roots.settings, "workspace/song-recognition"),
            ("diagnostics", &roots.common, "diagnostics"),
            ("exports", &roots.common, "exports"),
            ("catalog", &roots.playlist, "catalog"),
        ] {
            out.add(role, root.join(name));
        }
        // Historical roots are only separate candidates, never fallback
        // sources. An explicit override or any migration marker (even a
        // blocked or malformed one) suppresses this branch conservatively.
        if !roots.explicit
            && marker == State::Missing
            && journal == State::Missing
            && journal_backup == State::Missing
        {
            out.historical = true;
            out.add("historical-settings", roots.local.join("PianinoAutoplay"));
            out.add(
                "historical-playlist",
                roots.local.join("PianinoStudio").join("playlist"),
            );
        }
        out
    }
}

const FLAGS: [&str; 5] = [
    "--profile",
    "--settings",
    "--playlist",
    "--browser",
    "--logs",
];
const LEGACY_ENV: [&str; 5] = [
    "PIANINO_PROFILE_ROOT",
    "PIANINO_SETTINGS_PROFILE",
    "PIANINO_PLAYLIST_PROFILE",
    "PIANINO_BROWSER_PROFILE",
    "PIANINO_LOGS_PROFILE",
];

fn parse(
    args: impl IntoIterator<Item = OsString>,
    env: impl Fn(&str) -> Option<OsString>,
) -> Result<Roots, &'static str> {
    let mut args = args.into_iter();
    let app = args.next().ok_or("Не указан каталог App.")?;
    let local = args.next().ok_or("Не указан каталог LocalAppData.")?;
    let mut choices: [Option<PathBuf>; 5] = Default::default();
    let mut inherit = false;
    let mut verify_files = false;
    let mut plan = None;
    let mut stage = None;
    let mut use_backup = false;
    let mut recover = RecoverJson::default();
    let mut keep_active_library = false;
    while let Some(flag) = args.next() {
        let name = flag.to_str().ok_or("Неизвестный параметр.")?;
        if name == "--plan" {
            if plan.is_some() {
                return Err("Повторный параметр.");
            }
            let path = args.next().ok_or("Не указан целевой профиль Rust.")?;
            plan = Some(checked_path(Path::new(&path))?);
            continue;
        }
        if matches!(name, "--stage" | "--stage-once") {
            if stage.is_some() {
                return Err("Повторный параметр.");
            }
            let path = args.next().ok_or("Не указан каталог ревизии.")?;
            let fingerprint = args
                .next()
                .and_then(|value| value.into_string().ok())
                .ok_or("Не указан SHA-256 подтверждённого плана.")?;
            if fingerprint.len() != 64 || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("Некорректный SHA-256 плана.");
            }
            stage = Some(StageRequest {
                once: name == "--stage-once",
                directory: checked_path(Path::new(&path))?,
                fingerprint: fingerprint.to_ascii_lowercase(),
            });
            continue;
        }
        if name == "--keep-active-library" {
            if keep_active_library {
                return Err("Повторный параметр.");
            }
            keep_active_library = true;
            continue;
        }
        if name == "--recover-json" {
            let item = args.next().and_then(|v| v.into_string().ok());
            let selected = match item.as_deref() {
                Some("settings") => &mut recover.settings,
                Some("library") => &mut recover.library,
                Some("workspace") => &mut recover.workspace,
                _ => return Err("Выберите settings, library или workspace."),
            };
            if *selected {
                return Err("Повторный выбор резервной копии.");
            }
            *selected = true;
            continue;
        }
        if name == "--use-backup" {
            if use_backup {
                return Err("Повторный параметр.");
            }
            use_backup = true;
            continue;
        }
        if name == "--verify" {
            if verify_files {
                return Err("Повторный параметр.");
            }
            verify_files = true;
            continue;
        }
        if name == "--legacy-env" {
            if inherit {
                return Err("Повторный параметр.");
            }
            inherit = true;
            continue;
        }
        let i = FLAGS
            .iter()
            .position(|&known| known == name)
            .ok_or("Неизвестный параметр.")?;
        if choices[i].is_some() {
            return Err("Повторный параметр.");
        }
        choices[i] = Some(PathBuf::from(args.next().ok_or("Не указан путь.")?));
    }
    if inherit {
        if choices.iter().any(Option::is_some) {
            return Err("Не смешивайте явные пути и --legacy-env.");
        }
        choices = LEGACY_ENV.map(|name| {
            env(name)
                .filter(|v| !v.to_str().is_some_and(|s| s.trim().is_empty()))
                .map(PathBuf::from)
        });
    }
    let [common, settings, playlist, browser, logs] = choices;
    let mut roots = Roots::new(
        app.into(),
        local.into(),
        Overrides {
            common,
            settings,
            playlist,
            browser,
            logs,
        },
    )?;
    if verify_files && plan.is_some() {
        return Err("Выберите --verify или --plan.");
    }
    if recover != RecoverJson::default() && plan.is_none() {
        return Err("--recover-json требует --plan.");
    }
    if recover.settings && use_backup {
        return Err("Настройки уже выбраны через --use-backup.");
    }
    if use_backup && plan.is_none() {
        return Err("--use-backup требует --plan.");
    }
    if keep_active_library && plan.is_none() {
        return Err("--keep-active-library требует --plan.");
    }
    if stage.is_some() && plan.is_none() {
        return Err("--stage и --stage-once требуют --plan.");
    }
    roots.verify = verify_files;
    roots.stage = stage;
    roots.plan = plan;
    roots.use_backup = use_backup;
    roots.recover = recover;
    roots.keep_active_library = keep_active_library;
    Ok(roots)
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(result) = plan::switch_command(&args) {
        if let Err(reason) = result {
            eprintln!("Стенд переключения: {reason}");
            std::process::exit(3);
        }
        return;
    }
    let mut args = args.into_iter().peekable();
    if args
        .peek()
        .is_some_and(|arg| arg == "--materialize-library")
    {
        args.next();
        let path = args.next();
        let hash = args.next().and_then(|value| value.into_string().ok());
        let output = args.next();
        if let (Some(path), Some(hash), Some(output), None) = (path, hash, output, args.next()) {
            if let Err(reason) = plan::materialize(Path::new(&path), &hash, Path::new(&output)) {
                eprintln!("Нативная библиотека не готова: {reason}");
                std::process::exit(3);
            }
            return;
        }
        eprintln!(
            "Использование: pianino-profile --materialize-library <ревизия> <SHA-256 манифеста> <новый каталог>"
        );
        std::process::exit(2);
    }
    if args.peek().is_some_and(|arg| arg == "--check-native") {
        args.next();
        let path = args.next();
        let hash = args.next().and_then(|value| value.into_string().ok());
        if let (Some(path), Some(hash), None) = (path, hash, args.next()) {
            if let Err(reason) = plan::check_native(Path::new(&path), &hash) {
                eprintln!("Нативная библиотека не подтверждена: {reason}");
                std::process::exit(3);
            }
            return;
        }
        eprintln!("Использование: pianino-profile --check-native <каталог> <SHA-256 манифеста>");
        std::process::exit(2);
    }
    if args.peek().is_some_and(|arg| arg == "--check-revision") {
        args.next();
        let path = args.next();
        let hash = args.next().and_then(|value| value.into_string().ok());
        if let (Some(path), Some(hash), None) = (path, hash, args.next()) {
            if let Err(reason) = plan::check_revision(Path::new(&path), &hash) {
                eprintln!("Ревизия не подтверждена: {reason}");
                std::process::exit(3);
            }
            return;
        }
        eprintln!("Использование: pianino-profile --check-revision <каталог> <SHA-256 манифеста>");
        std::process::exit(2);
    }
    let roots = match parse(args, |name| std::env::var_os(name)) {
        Ok(roots) => roots,
        Err(message) => {
            eprintln!(
                "{message}\nИспользование: pianino-profile <App> <LocalAppData> \
                 [--profile путь] [--settings путь] [--playlist путь] \
                 [--browser путь] [--logs путь] или --legacy-env; \
                 [--verify | --plan <NeonPreview> [--use-backup] [--keep-active-library] \
                 [--recover-json settings|library|workspace] \
                 [--stage <новый каталог> <SHA-256 плана> | \
                 --stage-once <каталог попыток> <SHA-256 плана>]]"
            );
            std::process::exit(2);
        }
    };
    let result = Inventory::discover(&roots);
    println!("Pianino · предварительная инвентаризация (без записи)");
    println!("Явный профиль: {}", roots.explicit);
    println!("Исторические кандидаты: {}", result.historical);
    if roots.browser.is_none() {
        println!("Кэш браузера не обследован: автоматический scope пока не вычисляется.");
    }
    for probe in &result.probes {
        println!("{}\t{:?}\t{:?}", probe.role, probe.state, probe.path);
    }
    if let Some(target) = &roots.plan {
        let proposed = if roots.stage.is_some() {
            plan::build_candidate(&roots, &result, target, roots.use_backup)
        } else {
            plan::build(&roots, &result, target, roots.use_backup)
        };
        match proposed {
            Ok(plan) => {
                plan.print();
                if plan.blocked {
                    std::process::exit(3);
                }
                if let Some(request) = &roots.stage {
                    if let Err(reason) = plan::stage(
                        &roots,
                        target,
                        roots.use_backup,
                        plan,
                        &request.directory,
                        &request.fingerprint,
                    ) {
                        eprintln!("Ревизия не готова: {reason}");
                        std::process::exit(3);
                    }
                    if !request.once {
                        println!("Создана неактивная ревизия. Активный индекс не изменён.");
                    }
                }
            }
            Err(reason) => {
                eprintln!("План не построен: {reason}");
                std::process::exit(3);
            }
        }
    } else if roots.verify {
        let failed = verify::report(&result);
        println!("Перенос не выполнен. Отчёт не является разрешением на запись.");
        if failed {
            std::process::exit(3);
        }
    } else {
        println!("Содержимое, схемы, SHA-256, блокировки и перенос ещё не проверены.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "pianino-profile-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            fs::create_dir(root.join("App")).unwrap();
            fs::create_dir(root.join("Local")).unwrap();
            Self(root)
        }

        fn roots(&self, o: Overrides) -> Roots {
            Roots::new(self.0.join("App"), self.0.join("Local"), o).unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn defaults_and_historical_candidates_are_distinct_and_read_only() {
        let f = Fixture::new();
        let roots = f.roots(Overrides::default());
        assert_eq!(roots.common, f.0.join("App/UserData"));
        assert_eq!(roots.settings, roots.common);
        assert_eq!(roots.playlist, roots.common.join("playlist"));
        assert_eq!(roots.logs, roots.common.join("logs"));
        fs::create_dir(roots.local.join("PianinoAutoplay")).unwrap();
        let report = Inventory::discover(&roots);
        assert!(report.historical);
        assert!(!roots.common.exists());
        assert!(
            report
                .probes
                .iter()
                .any(|p| { p.role == "historical-settings" && p.state == State::Directory })
        );
        assert!(report.probes.iter().any(|p| p.role == "stock-playlist"));
        assert!(!roots.app.join("portable.mode").exists());
        assert!(!roots.app.join("Cache").exists());
    }

    #[test]
    fn portable_and_migration_markers_suppress_historical_roots() {
        let f = Fixture::new();
        let roots = f.roots(Overrides::default());
        fs::create_dir(&roots.common).unwrap();
        let marker = roots.app.join("portable.mode");
        fs::write(&marker, b"").unwrap();
        let report = Inventory::discover(&roots);
        assert!(!report.historical);
        assert!(
            !report
                .probes
                .iter()
                .any(|p| p.role.starts_with("historical-"))
        );
        fs::remove_file(marker).unwrap();
        let journal = roots.settings.join("storage-migration3174.json");
        let data = b"{ deliberately invalid";
        fs::write(&journal, data).unwrap();
        assert!(!Inventory::discover(&roots).historical);
        assert_eq!(fs::read(journal).unwrap(), data);
    }

    #[test]
    fn split_roots_do_not_scan_default_or_historical_data() {
        let f = Fixture::new();
        let settings = f.0.join("Other settings");
        let playlist = f.0.join("Other songs");
        let logs = f.0.join("Other logs");
        let browser = f.0.join("Other browser");
        fs::create_dir(&settings).unwrap();
        fs::write(settings.join("settings.json"), b"source").unwrap();
        let roots = f.roots(Overrides {
            settings: Some(settings.clone()),
            playlist: Some(playlist.clone()),
            logs: Some(logs.clone()),
            browser: Some(browser.clone()),
            ..Overrides::default()
        });
        assert!(roots.explicit);
        assert_eq!(roots.settings, settings);
        assert_eq!(roots.playlist, playlist);
        assert_eq!(roots.logs, logs);
        assert_eq!(roots.browser, Some(browser));
        let report = Inventory::discover(&roots);
        assert!(!report.historical);
        assert!(report.probes.iter().any(|p| {
            p.role == "settings-file"
                && p.path == settings.join("settings.json")
                && p.state == State::File(6)
        }));
        assert!(!report.probes.iter().any(|p| {
            p.path == roots.common.join("settings.json") || p.role.starts_with("historical-")
        }));
        assert_eq!(fs::read(settings.join("settings.json")).unwrap(), b"source");
        assert!(!playlist.exists());
    }

    #[test]
    fn common_override_and_explicit_environment_preserve_root_identity() {
        let f = Fixture::new();
        let root = f.0.join("External");
        let app = f.0.join("App").into_os_string();
        let local = f.0.join("Local").into_os_string();
        let r = parse(
            [app.clone(), local.clone(), "--legacy-env".into()],
            |key| match key {
                "PIANINO_PROFILE_ROOT" => Some(root.clone().into_os_string()),
                "PIANINO_SETTINGS_PROFILE" => Some("   ".into()),
                _ => None,
            },
        )
        .unwrap();
        assert!(r.explicit);
        assert_eq!(r.common, root);
        assert_eq!(r.settings, root);
        assert_eq!(r.playlist, root.join("playlist"));
        assert!(!Inventory::discover(&r).historical);
        let r = parse([app, local], |_| Some(root.clone().into_os_string())).unwrap();
        assert!(!r.explicit);
        assert_eq!(r.common, f.0.join("App/UserData"));
    }

    #[test]
    fn bad_paths_and_ambiguous_overrides_fail_closed() {
        let f = Fixture::new();
        let app = f.0.join("App").into_os_string();
        let local = f.0.join("Local").into_os_string();
        assert!(checked_path(Path::new("relative")).is_err());
        assert!(checked_path(&f.0.join("../other")).is_err());
        assert!(parse([app.clone(), local.clone(), "--settings".into()], |_| None).is_err());
        let bad = [
            app.clone(),
            local.clone(),
            "--profile".into(),
            f.0.clone().into_os_string(),
            "--profile".into(),
            f.0.clone().into_os_string(),
        ];
        assert!(parse(bad, |_| None).is_err());
        let mixed = [
            app,
            local,
            "--profile".into(),
            f.0.clone().into_os_string(),
            "--legacy-env".into(),
        ];
        assert!(parse(mixed, |_| None).is_err());
        #[cfg(windows)]
        for path in [r"\\host\share", r"C:\data:stream", r"C:\dir."] {
            assert!(checked_path(Path::new(path)).is_err());
        }
    }

    #[test]
    fn recovery_uses_only_explicit_named_plan_inputs() {
        let f = Fixture::new();
        let run = |flags: &[&str]| {
            let base = [f.0.join("App"), f.0.join("Local")];
            let args = base.into_iter().map(PathBuf::into_os_string);
            let flags = flags.iter().map(|&flag| OsString::from(flag));
            parse(args.chain(flags), |_| None)
        };
        assert!(run(&["--recover-json", "settings"]).is_err());
        let plan = |flags: &[&str]| {
            let target = f.0.join("Rust");
            let mut args = vec!["--plan", target.to_str().unwrap()];
            args.extend_from_slice(flags);
            run(&args)
        };
        assert!(plan(&["--recover-json", "settings", "--use-backup"]).is_err());
        assert!(plan(&["--recover-json", "library", "--recover-json", "library"]).is_err());
        assert!(plan(&["--recover-json", "other"]).is_err());
        let flags = ["--recover-json", "library", "--recover-json", "workspace"];
        let selected = plan(&flags).unwrap().recover;
        assert!(selected.library && selected.workspace && !selected.settings);
    }

    #[test]
    fn stage_requires_explicit_plan_directory_and_digest() {
        let f = Fixture::new();
        let app = f.0.join("App").into_os_string();
        let local = f.0.join("Local").into_os_string();
        let target = f.0.join("Rust").into_os_string();
        let dest = f.0.join("Candidate").into_os_string();
        let hash = "a".repeat(64);
        let args = [
            app.clone(),
            local.clone(),
            "--plan".into(),
            target,
            "--stage".into(),
            dest.clone(),
            hash.clone().into(),
        ];
        let roots = parse(args.clone(), |_| None).unwrap();
        assert_eq!(roots.stage.unwrap().fingerprint, hash);
        let mut again = args.clone();
        again[4] = "--stage-once".into();
        let retry = parse(again.clone(), |_| None).unwrap();
        assert!(retry.stage.unwrap().once);
        let both = again.into_iter().chain(args[4..].iter().cloned());
        assert!(parse(both, |_| None).is_err());
        let mut invalid = args;
        invalid[6] = "wrong".into();
        assert!(parse(invalid, |_| None).is_err());
        assert!(parse([app, local, "--stage".into(), dest, hash.into()], |_| None).is_err());
        assert!(!f.0.join("Candidate").exists());
    }

    #[test]
    fn existing_file_cannot_be_used_as_ancestor() {
        let f = Fixture::new();
        let file = f.0.join("ordinary");
        fs::write(&file, b"keep").unwrap();
        assert_eq!(state(&file), State::File(4));
        assert_eq!(state(&file.join("child")), State::Blocked);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_root_and_marker_are_not_followed() {
        use std::os::unix::fs::symlink;
        let f = Fixture::new();
        let roots = f.roots(Overrides::default());
        symlink(&roots.local, &roots.common).unwrap();
        assert_eq!(state(&roots.common), State::Blocked);
        assert_eq!(state(&roots.common.join("settings.json")), State::Blocked);
        let report = Inventory::discover(&roots);
        assert!(!report.historical);
        symlink(roots.local.join("missing"), roots.app.join("portable.mode")).unwrap();
        assert_eq!(state(&roots.app.join("portable.mode")), State::Blocked);
    }
}
