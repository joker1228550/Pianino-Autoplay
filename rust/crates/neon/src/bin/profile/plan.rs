//! A read-only, repeatable migration proposal. Never create the target,
//! apply settings, copy files, follow old references or start old software.
#[path = "audio_capture.rs"]
mod audio_capture;
#[path = "audio_evidence.rs"]
mod audio_evidence;
#[path = "cache_cleanup.rs"]
mod cache_cleanup;
#[path = "conflicts.rs"]
mod conflicts;
#[path = "current_bundle.rs"]
mod current_bundle;
#[path = "destination.rs"]
mod destination;
#[path = "diagnostic_export.rs"]
mod diagnostic_export;
#[path = "draft_archive.rs"]
mod draft_archive;
#[path = "draft_profile.rs"]
mod draft_profile;
#[path = "first_start.rs"]
mod first_start;
#[path = "legacy_library.rs"]
mod legacy_library;
#[path = "legacy_preservation.rs"]
mod legacy_preservation;
#[path = "loopback.rs"]
mod loopback;
#[path = "models.rs"]
mod models;
#[path = "native.rs"]
mod native;
#[path = "performance.rs"]
mod performance;
#[path = "preparation_status.rs"]
mod preparation_status;
#[path = "provenance.rs"]
mod provenance;
#[path = "publication.rs"]
mod publication;
#[cfg(test)]
#[path = "publication_tests.rs"]
mod publication_tests;
#[path = "recognition_link.rs"]
mod recognition_link;
#[path = "recognition_queue.rs"]
mod recognition_queue;
#[path = "recognition_status.rs"]
mod recognition_status;
#[path = "recovery_offer.rs"]
mod recovery_offer;
#[path = "revision.rs"]
mod revision;
#[path = "revision_check.rs"]
mod revision_check;
#[path = "settings_review.rs"]
mod settings_review;
#[path = "songs.rs"]
mod songs;
#[path = "stage_once.rs"]
mod stage_once;
#[path = "stock.rs"]
mod stock;
#[path = "storage.rs"]
mod storage;
#[path = "switch_lab.rs"]
mod switch_lab;
#[cfg(test)]
#[path = "ui_preferences_tests.rs"]
mod ui_preferences_tests;

use super::{Inventory, Probe, Roots, State, checked_path, state, verify};
use crate::shortcut_bindings::Bindings;
use pianino_midi::{legacy::JsonReader, project_file::sha256};
use pianino_neon::notifications::{LEGACY_UI_FILE, LEGACY_UI_LIMIT, validate_legacy_preferences};
use std::{
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

const TOTAL_LIMIT: u64 = 128 * 1024 * 1024;
const KEY_NAMES: [&str; 3] = ["StartHotkey", "PauseHotkey", "StopHotkey"];
const VERSION: &str = "PauseHotkeyMigrationVersion31710";

pub(super) struct Plan {
    lines: Vec<String>,
    pub(super) blocked: bool,
    payload: Option<revision::Payload>,
}

impl Plan {
    fn add(&mut self, line: String) {
        self.lines.push(line);
    }

    fn block(&mut self, line: String) {
        self.blocked = true;
        self.add(line);
    }

    fn fingerprint(&self) -> [u8; 32] {
        let mut data = b"pianino-profile-plan-v1\0".to_vec();
        data.push(u8::from(self.blocked));
        for line in &self.lines {
            data.extend_from_slice(&(line.len() as u64).to_le_bytes());
            data.extend_from_slice(line.as_bytes());
        }
        sha256(&data)
    }

    pub(super) fn print(&self) {
        for line in &self.lines {
            println!("{line}");
        }
        println!("План SHA-256: {}", hex(&self.fingerprint()));
        println!(
            "Состояние: {}. Ни один файл не записан. План не разрешает активацию.",
            if self.blocked {
                "Нужно проверить"
            } else {
                "Предпросмотр"
            }
        );
    }
}

fn hex(digest: &[u8; 32]) -> String {
    let mut result = String::with_capacity(64);
    for byte in digest {
        write!(result, "{byte:02x}").unwrap();
    }
    result
}

struct Budget(u64);
impl Budget {
    fn read(&mut self, probe: &Probe) -> Result<Vec<u8>, &'static str> {
        let State::File(size) = probe.state else {
            return Err("Необычный, отсутствующий или заблокированный файл.");
        };
        if size > 16 * 1024 * 1024 || size > self.0 {
            return Err("Превышен предел чтения плана.");
        }
        self.0 -= size;
        verify::read_stable(probe)
    }
}

// Canonicalize the existing ancestor and keep missing components. No target
// directory is created. The result is only an overlap check for a preview.
fn directory_identity(path: &Path) -> Result<PathBuf, &'static str> {
    let mut parent = path;
    let mut missing = Vec::new();
    loop {
        match state(parent) {
            State::Directory => break,
            State::Missing => {
                missing.push(parent.file_name().ok_or("Нет доступного корня.")?);
                parent = parent.parent().ok_or("Нет доступного корня.")?;
            }
            _ => return Err("Корень занят, перенаправлен или не является папкой."),
        }
    }
    let mut result = fs::canonicalize(parent).map_err(|_| "Не удалось определить корень.")?;
    for part in missing.into_iter().rev() {
        result.push(part);
    }
    Ok(result)
}

fn comparable(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(path.to_string_lossy().replace('/', "\\").to_uppercase())
    }
    #[cfg(not(windows))]
    {
        path
    }
}

fn target_check(roots: &Roots, target: &Path) -> Result<(), &'static str> {
    let target = comparable(directory_identity(target)?);
    let historical_settings = roots.local.join("PianinoAutoplay");
    let historical_songs = roots.local.join("PianinoStudio/playlist");
    for source in [
        Some(&roots.app),
        Some(&roots.common),
        Some(&roots.settings),
        Some(&roots.playlist),
        Some(&roots.logs),
        roots.browser.as_ref(),
        Some(&historical_settings),
        Some(&historical_songs),
    ]
    .into_iter()
    .flatten()
    {
        let source = comparable(directory_identity(source)?);
        if target.starts_with(&source) || source.starts_with(&target) {
            return Err("Целевой профиль пересекается с прежним корнем.");
        }
    }
    Ok(())
}

#[derive(Debug, Default)]
struct KeyDraft {
    keys: [Option<u16>; 3],
    version: Option<u8>,
    invalid: bool,
    withheld: usize,
    deferred: usize,
    unknown: usize,
}

fn function_key(value: &str) -> Option<u16> {
    let value = value.trim();
    let digits = value
        .strip_prefix('F')
        .or_else(|| value.strip_prefix('f'))?;
    let n: u16 = digits.parse().ok()?;
    ((1..=24).contains(&n) && digits == n.to_string()).then_some(111 + n)
}

#[derive(Debug, PartialEq, Eq)]
struct Candidate {
    bindings: Bindings,
    defaulted: usize,
    upgraded: bool,
}

impl KeyDraft {
    fn visit(&mut self, key: &str, value: &str) {
        if let Some(i) = KEY_NAMES.iter().position(|&name| name == key) {
            self.keys[i] = function_key(value);
            self.invalid |= self.keys[i].is_none();
        } else if key == VERSION {
            self.version = match value.trim() {
                "0" => Some(0),
                "1" => Some(1),
                _ => None,
            };
            self.invalid |= self.version.is_none();
        } else if key == "GetSongBpmApiKey" {
            // No secret value, or unknown property value, enters the plan.
            self.withheld += 1;
        } else if matches!(
            key,
            "SettingsMigrationVersion"
                | "SpeedMultiplier"
                | "SingleKeyHoldMs"
                | "ChordInternalDelayMs"
                | "MaxNotesPerBurst"
                | "BurstGapMs"
                | "HasRunBefore"
                | "LoopEnabled"
                | "CustomizedPauseCharacters"
                | "LastSongTitle"
                | "LastSongSource"
                | "LastSongSourceKind"
                | "CurrentPlaylistEntryPath"
                | "AutoMidiOctave"
                | "MidiOctaveOffset"
                | "ApplyTempoToCustomization"
                | "DraftNotation"
                | "OutputChoice"
                | "LastExternalOutputRoute"
                | "MidiOutputDeviceName"
                | "AutoTuneKeyboard"
                | "KeyboardMode"
                | "TempoChangesExplicitlyAllowed"
        ) {
            self.deferred += 1;
        } else {
            self.unknown += 1;
        }
    }

    fn candidate(&self) -> Result<Candidate, &'static str> {
        if self.invalid {
            return Err("Неподдерживаемая клавиша или версия назначений.");
        }
        let defaults = [0x71, 0x72, 0x73];
        let mut keys = std::array::from_fn::<_, 3, _>(|i| self.keys[i].unwrap_or(defaults[i]));
        // Exact historical exception from StudioHotkeyDefaults31710.Resolve.
        // Other collisions are left for explicit review, not silently fixed.
        let upgraded = self.version.unwrap_or(0) == 0 && keys[0] == 0x71 && keys[2] == 0x72;
        if upgraded {
            keys[2] = 0x73;
        }
        let mut bindings = Bindings::empty();
        for (i, key) in keys.into_iter().enumerate() {
            bindings
                .set(i, key)
                .map_err(|_| "Назначения конфликтуют или недоступны в Rust.")?;
        }
        Ok(Candidate {
            bindings,
            defaulted: self.keys.iter().filter(|key| key.is_none()).count(),
            upgraded,
        })
    }
}

fn key_preview(bytes: &[u8]) -> Result<KeyDraft, &'static str> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| "Настройки не являются UTF-8.")?;
    let mut reader = JsonReader::new(text);
    let mut draft = KeyDraft::default();
    let schema = verify::settings(&mut reader, |key, value| draft.visit(key, value))?;
    reader.finish()?;
    if !matches!(schema, verify::Schema::Settings { .. }) {
        return Err("Конверт настроек не поддерживается.");
    }
    Ok(draft)
}

#[derive(Debug, PartialEq, Eq)]
enum KeysStatus {
    New,
    Already,
    Conflict,
    Unreadable,
}

fn compare_keys(candidate: &Candidate, existing: Option<&[u8]>) -> KeysStatus {
    let Some(existing) = existing else {
        return KeysStatus::New;
    };
    match Bindings::decode(existing) {
        Some(bindings) if bindings.0[..3] == candidate.bindings.0[..3] => KeysStatus::Already,
        Some(_) => KeysStatus::Conflict,
        None => KeysStatus::Unreadable,
    }
}

fn probe(path: PathBuf, role: &'static str) -> Probe {
    Probe {
        state: state(&path),
        path,
        role,
    }
}

fn plan_keys(plan: &mut Plan, budget: &mut Budget, draft: &KeyDraft, target: &Path) {
    plan.add(format!(
        "Настройки: отложено={}, неизвестно={}, исключено секретов={}",
        draft.deferred, draft.unknown, draft.withheld
    ));
    let candidate = match draft.candidate() {
        Ok(value) => value,
        Err(reason) => {
            plan.block(format!("Клавиши: {reason}"));
            return;
        }
    };
    let [start, pause, stop] =
        std::array::from_fn(|i| crate::shortcut_bindings::name(candidate.bindings.0[i]));
    plan.add(format!(
        "Клавиши: запуск={start}; пауза={pause}; стоп={stop}; defaults={}; legacy_upgrade={}",
        candidate.defaulted, candidate.upgraded
    ));
    plan.add(format!(
        "Кандидат shortcuts.v1 SHA-256={}",
        hex(&sha256(&candidate.bindings.bytes()))
    ));
    let destination = probe(target.join("shortcuts.v1"), "rust-shortcuts");
    let existing = match destination.state {
        State::Missing => None,
        State::File(size) if size <= 4096 => match budget.read(&destination) {
            Ok(bytes) => {
                plan.add(format!("Текущие клавиши SHA-256={}", hex(&sha256(&bytes))));
                Some(bytes)
            }
            Err(reason) => {
                plan.block(format!("Клавиши Rust: {reason}"));
                return;
            }
        },
        _ => {
            plan.block("Клавиши Rust: недоступный или слишком большой файл.".into());
            return;
        }
    };
    let status = compare_keys(&candidate, existing.as_deref());
    let line = format!("Клавиши Rust: {status:?}; другие назначения не заменяются.");
    if matches!(status, KeysStatus::Conflict | KeysStatus::Unreadable) {
        plan.block(line);
    } else {
        if let Some(payload) = &mut plan.payload {
            payload.shortcuts = Some(existing.unwrap_or_else(|| candidate.bindings.bytes()));
        }
        plan.add(line);
    }
}

pub(super) fn materialize(path: &Path, expected: &str, output: &Path) -> Result<(), String> {
    native::materialize(path, expected, output)
}

pub(super) fn check_native(path: &Path, expected: &str) -> Result<(), String> {
    native::check(path, expected)
}

pub(super) fn check_revision(path: &Path, expected: &str) -> Result<(), &'static str> {
    revision_check::check(path, expected)
}

pub(super) fn build(
    roots: &Roots,
    inventory: &Inventory,
    target: &Path,
    backup: bool,
) -> Result<Plan, &'static str> {
    build_inner(roots, inventory, target, backup, false)
}

pub(super) fn build_candidate(
    roots: &Roots,
    inventory: &Inventory,
    target: &Path,
    backup: bool,
) -> Result<Plan, &'static str> {
    build_inner(roots, inventory, target, backup, true)
}

pub(super) fn stage(
    roots: &Roots,
    target: &Path,
    backup: bool,
    plan: Plan,
    destination: &Path,
    expected: &str,
) -> Result<(), &'static str> {
    if roots.stage.as_ref().is_some_and(|request| request.once) {
        stage_once::run(roots, target, backup, plan, destination, expected)
    } else {
        revision::stage(roots, target, backup, plan, destination, expected)
    }
}

// A recovery request can replace an absent or truncated primary only.
// A syntactically valid file with a foreign schema still needs review.
fn valid_json(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let mut reader = JsonReader::new(text);
    reader.skip(0).is_ok() && reader.finish().is_ok()
}

fn build_inner(
    roots: &Roots,
    inventory: &Inventory,
    target: &Path,
    backup: bool,
    capture: bool,
) -> Result<Plan, &'static str> {
    checked_path(target)?;
    target_check(roots, target)?;
    let mut plan = Plan {
        lines: Vec::new(),
        blocked: false,
        payload: capture.then(revision::Payload::default),
    };
    plan.add(format!("Целевой профиль (без записи): {target:?}"));
    plan.add(format!("Источник настроек: {:?}", roots.settings));
    plan.add(format!("Источник композиций: {:?}", roots.playlist));
    let recover = &roots.recover;
    let backup = backup || recover.settings;
    plan.add(format!("Явно выбрана резервная копия: {backup}"));
    plan.add(format!(
        "Сохранить активную библиотеку отдельно: {}",
        roots.keep_active_library
    ));
    let mut skipped = Vec::new();
    let mut select = |root: &Path, file: &str, recovering: bool| {
        if recovering {
            let source = root.join(format!("{file}.bak"));
            plan.add(format!("Восстановление без замены оригинала: {source:?}"));
            skipped.push(root.join(file));
            source
        } else {
            root.join(file)
        }
    };
    let selected = if backup && !recover.settings {
        roots.settings.join("settings.json.bak")
    } else {
        select(&roots.settings, "settings.json", recover.settings)
    };
    let index = select(&roots.playlist, "library.json", recover.library);
    let workspace = select(&roots.playlist, "workspace.json", recover.workspace);
    let mut draft = None;
    let mut selected_settings = None;
    let mut disk_index = None;
    let mut disk_workspace = None;
    let ui_preferences = roots.settings.join(LEGACY_UI_FILE);
    let mut budget = Budget(TOTAL_LIMIT);
    for entry in inventory.probes.iter().filter(|p| verify::eligible(p)) {
        if entry.path.file_name().is_some_and(|name| {
            name == "catalog-download-queue.json" || name == "catalog-download-queue.json.bak"
        }) {
            plan.add(format!(
                "Excluded active queue: {:?} {:?}",
                entry.path, entry.state
            ));
            continue;
        }
        if entry.state == State::Missing {
            plan.add(format!("Missing: {:?}", entry.path));
            continue;
        }
        if entry.path == ui_preferences
            && matches!(entry.state, State::File(size) if size > LEGACY_UI_LIMIT as u64)
        {
            plan.block(
                "Настройки интерфейса превышают предел 8192 байта; исходный файл сохранён.".into(),
            );
            continue;
        }
        let bytes = match budget.read(entry) {
            Ok(bytes) => bytes,
            Err(reason) => {
                plan.block(format!("Недоступно: {:?}; {reason}", entry.path));
                continue;
            }
        };
        let schema = verify::classify(entry, &bytes);
        plan.add(format!(
            "Файл: {:?}; {} bytes; SHA-256={}; {schema:?}",
            entry.path,
            bytes.len(),
            hex(&sha256(&bytes))
        ));
        if skipped.contains(&entry.path) {
            if schema != verify::Schema::Invalid || valid_json(&bytes) {
                plan.block("Исправный JSON не восстанавливается.".into());
            } else {
                plan.add("Повреждённый JSON оставлен в исходном профиле.".into());
            }
            continue;
        }
        if matches!(
            schema,
            verify::Schema::Invalid
                | verify::Schema::Unsupported
                | verify::Schema::Migration {
                    completed: false,
                    ..
                }
        ) {
            plan.block("Нужно проверить схему или состояние журнала.".into());
        }
        if entry.path == ui_preferences {
            match validate_legacy_preferences(&bytes) {
                Ok(_) => {
                    plan.add("Проверенный neon-ui3180.json переносится дословно только в новую рабочую копию.".into());
                    if let Some(payload) = &mut plan.payload {
                        payload.ui_preferences = Some(bytes);
                    }
                }
                Err(reason) => plan.block(format!("Настройки интерфейса: {reason}")),
            }
        } else if entry.path == index {
            disk_index = Some(bytes);
        } else if entry.path == workspace {
            disk_workspace = Some(bytes);
        } else if entry.path == selected {
            match key_preview(&bytes) {
                Ok(preview) => {
                    draft = Some(preview);
                    selected_settings = Some(bytes);
                }
                Err(_) => plan.block("Выбранные настройки не распознаны.".into()),
            }
        }
    }
    if recover.library && disk_index.is_none() {
        plan.block("Резервный индекс library.json.bak недоступен.".into());
    }
    if recover.workspace && disk_workspace.is_none() {
        plan.block("Резервный индекс workspace.json.bak недоступен.".into());
    }
    if let Some(draft) = draft {
        plan_keys(&mut plan, &mut budget, &draft, target);
    } else {
        plan.block(
            "Нет проверенных выбранных настроек; замена резервной копией не автоматическая.".into(),
        );
    }
    if let Some(bytes) = selected_settings {
        match settings_review::Review::build(&bytes, backup, disk_index.as_deref()) {
            Ok(review) => {
                plan.add(review.summary());
                let review = review.encode()?;
                plan.add(format!("Журнал настроек SHA-256={}", hex(&sha256(&review))));
                if let Some(payload) = &mut plan.payload {
                    payload.settings_review = Some(review);
                }
            }
            Err(reason) => plan.block(format!("Журнал настроек: {reason}")),
        }
    }
    let incoming = legacy_library::prepare(
        roots,
        disk_index.as_deref(),
        disk_workspace.as_deref(),
        &mut plan,
        &mut budget,
    );
    conflicts::review(roots, target, incoming.as_ref(), &mut plan, &mut budget);
    legacy_preservation::prepare(
        roots,
        disk_index.as_deref(),
        disk_workspace.as_deref(),
        incoming.as_ref(),
        &mut plan,
        &mut budget,
    );
    songs::scan(&roots.playlist, &mut plan, &mut budget);
    plan.add(format!(
        "Прочитано по бюджету: {} байт.",
        TOTAL_LIMIT - budget.0
    ));
    plan.add(
        "Прочитаны только именованные вложения библиотеки; прочий кэш, браузер, логи и фоновые задания не обследованы."
            .into(),
    );
    plan.add(
        "Старый индекс не активируется. При наличии корзины исходные индекс, workspace и её файлы сохраняются в отдельном ZIP; ссылки очереди остаются неактивными. Задания, позиции и неутверждённые настройки не исполняются. Повтор/перемешивание — только пустая новая очередь.".into(),
    );
    Ok(plan)
}

pub(super) fn switch_command(args: &[std::ffi::OsString]) -> Option<Result<(), String>> {
    if let Some(result) = models::command(args) {
        return Some(result);
    }
    if let Some(result) = legacy_library::music_command(args) {
        return Some(result);
    }
    if let Some(result) = current_bundle::command(args) {
        return Some(result);
    }
    if let Some(result) = draft_profile::command(args) {
        return Some(result);
    }
    if let Some(result) = loopback::command(args) {
        return Some(result);
    }
    if let Some(result) = audio_capture::command(args) {
        return Some(result);
    }
    if args.first()?.to_str()? == "--import-skill" {
        return Some(performance::import_skill(&args[1..]).map_err(String::from));
    }
    if args.first()?.to_str()? == "--import-performance" {
        return Some(performance::import(&args[1..]).map_err(String::from));
    }
    if args.first()?.to_str()? == "--import-stock" {
        return Some(stock::import(&args[1..]).map_err(String::from));
    }
    if let Some(result) = recognition_link::command(args) {
        return Some(result);
    }
    if let Some(result) = recognition_queue::command(args) {
        return Some(result);
    }
    if let Some(result) = recovery_offer::draft_history_command(args) {
        return Some(result);
    }
    let command = args.first()?.to_str()?;
    if command == "--export-preserved-playlist" && args.len() == 2 && args[1] == "--help" {
        println!(
            "Использование: pianino-profile --export-preserved-playlist <нативная ревизия> <SHA-256 native.manifest> <новая папка>\nСоздаёт проверенную отдельную копию исходного плейлиста с корзиной и неактивной очередью. Существующие папки не заменяет, профиль не выбирает, воспроизведение не запускает."
        );
        return Some(Ok(()));
    }
    let count = match command {
        "--inspect-session" | "--inspect-saved-draft" => 2,
        "--prepare-session" | "--resume-session" => 4,
        "--plan-diagnostics" if args.len() == 5 => 5,
        "--inspect-preparation" | "--plan-diagnostics" | "--plan-audio-evidence" => 4,
        "--export-audio-evidence" => 6,
        "--check-audio-evidence" => 3,
        "--inspect-audio-take" | "--inspect-recognition" => 2,
        "--export-diagnostics" if args.len() == 7 => 7,
        "--export-diagnostics" => 6,
        "--check-diagnostics" => 3,
        "--storage-usage"
        | "--plan-cache-cleanup"
        | "--review-cache-cleanup"
        | "--review-cache-cleanup-v2" => 3,
        "--list-legacy-versions-v1" => 3,
        "--apply-cache-cleanup" => 5,
        "--init-switch-lab" | "--plan-legacy-draft" | "--plan-legacy-draft-v2" => 2,
        "--switch-status" if args.len() == 3 => 3,
        "--switch-status" => 2,
        "--rollback-lab" | "--check-first-start" | "--check-recovery" | "--check-legacy-draft" => 3,
        "--recover-switch-lab"
        | "--export-preserved-playlist"
        | "--prepare-first-start"
        | "--prepare-selected-start"
        | "--stage-legacy-draft"
        | "--stage-legacy-draft-v2"
        | "--plan-legacy-version"
        | "--plan-legacy-version-v2" => 4,
        "--switch-lab" | "--plan-recovery" => 5,
        "--apply-recovery"
        | "--check-applied-recovery"
        | "--stage-legacy-version"
        | "--stage-legacy-version-v2" => 6,
        "--stage-recovery" => 7,
        _ => return None,
    };
    if args.len() != count {
        if command == "--export-preserved-playlist" {
            return Some(Err("Использование: pianino-profile --export-preserved-playlist <нативная ревизия> <SHA-256 native.manifest> <новая папка>".into()));
        }
        return Some(Err("Неверное число аргументов стенда переключения.".into()));
    }
    let path = Path::new(&args[1]);
    let text = |index: usize| {
        args[index]
            .to_str()
            .ok_or_else(|| "Нужен Unicode аргумент.".to_owned())
    };
    Some((|| match command {
        "--inspect-session" => first_start::inspect_session(path),
        "--inspect-saved-draft" => draft_archive::inspect_saved(path),
        "--prepare-session" => first_start::session(path, text(2)?, Some(text(3)?), true),
        "--resume-session" => first_start::session(path, text(2)?, Some(text(3)?), false),
        "--inspect-preparation" => preparation_status::report(path, text(2)?, text(3)?),
        "--plan-diagnostics" | "--export-diagnostics" => {
            let attempt = (args[3] != "-").then(|| Path::new(&args[3]));
            let selection = text(2)?;
            let extended = args.len()
                == if command == "--plan-diagnostics" {
                    5
                } else {
                    7
                };
            let recognition = (extended && args[4] != "-").then(|| Path::new(&args[4]));
            if command == "--plan-diagnostics" {
                diagnostic_export::plan(path, selection, attempt, recognition)
            } else {
                let index = if extended { 5 } else { 4 };
                diagnostic_export::export(
                    path,
                    selection,
                    attempt,
                    recognition,
                    text(index)?,
                    Path::new(&args[index + 1]),
                )
            }
        }
        "--check-diagnostics" => diagnostic_export::check(path, text(2)?),
        "--inspect-audio-take" => audio_evidence::inspect(path),
        "--inspect-recognition" => recognition_status::report(path),
        "--plan-audio-evidence" | "--export-audio-evidence" => {
            let queue = (args[2] != "-").then(|| Path::new(&args[2]));
            let selection = text(3)?;
            if command == "--plan-audio-evidence" {
                audio_evidence::plan(path, queue, selection)
            } else {
                audio_evidence::export(path, queue, selection, text(4)?, Path::new(&args[5]))
            }
        }
        "--check-audio-evidence" => audio_evidence::check(path, text(2)?),
        "--storage-usage" => storage::report(path, text(2)?),
        "--plan-cache-cleanup" => cache_cleanup::plan(path, text(2)?),
        "--review-cache-cleanup" => cache_cleanup::review(path, text(2)?),
        "--review-cache-cleanup-v2" => cache_cleanup::review_exact(path, text(2)?),
        "--apply-cache-cleanup" => {
            let cancel = (args[4] != "-").then(|| Path::new(&args[4]));
            cache_cleanup::apply(path, text(2)?, text(3)?, cancel)
        }
        "--init-switch-lab" => switch_lab::init(path),
        "--switch-status" => switch_lab::status(
            path,
            if args.len() == 3 {
                Some(text(2)?)
            } else {
                None
            },
        ),
        "--switch-lab" => switch_lab::select(path, text(2)?, text(3)?, text(4)?),
        "--rollback-lab" => switch_lab::rollback(path, text(2)?),
        "--recover-switch-lab" => switch_lab::recover(path, text(2)?, text(3)?),
        "--prepare-first-start" => first_start::prepare(path, text(2)?, Path::new(&args[3]), None),
        "--export-preserved-playlist" => {
            native::export_preserved(path, text(2)?, Path::new(&args[3]))
        }
        "--prepare-selected-start" => {
            switch_lab::prepare_start(path, text(2)?, Path::new(&args[3]))
        }
        "--check-first-start" => first_start::check(path, text(2)?),
        "--plan-recovery" => {
            recovery_offer::plan(path, text(2)?, Path::new(&args[3]), Path::new(&args[4]))
        }
        "--stage-recovery" => recovery_offer::stage(
            path,
            text(2)?,
            Path::new(&args[3]),
            Path::new(&args[4]),
            Path::new(&args[5]),
            text(6)?,
        ),
        "--check-recovery" => recovery_offer::check(path, text(2)?),
        "--list-legacy-versions-v1" => draft_archive::list_versions(path, text(2)?),
        "--plan-legacy-draft" => draft_archive::plan(path, None),
        "--stage-legacy-draft" => draft_archive::stage(path, None, text(2)?, Path::new(&args[3])),
        "--plan-legacy-draft-v2" => draft_archive::plan_v2(path, None),
        "--stage-legacy-draft-v2" => {
            draft_archive::stage_v2(path, None, text(2)?, Path::new(&args[3]))
        }
        "--check-legacy-draft" => draft_archive::check(path, text(2)?),
        "--plan-legacy-version" => draft_archive::plan(path, Some((text(2)?, text(3)?))),
        "--stage-legacy-version" => draft_archive::stage(
            path,
            Some((text(2)?, text(3)?)),
            text(4)?,
            Path::new(&args[5]),
        ),
        "--plan-legacy-version-v2" => draft_archive::plan_v2(path, Some((text(2)?, text(3)?))),
        "--stage-legacy-version-v2" => draft_archive::stage_v2(
            path,
            Some((text(2)?, text(3)?)),
            text(4)?,
            Path::new(&args[5]),
        ),
        "--apply-recovery" | "--check-applied-recovery" => recovery_offer::apply(
            path,
            text(2)?,
            Path::new(&args[3]),
            text(4)?,
            Path::new(&args[5]),
            command == "--check-applied-recovery",
        ),
        _ => unreachable!(),
    })())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Overrides;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "pianino-plan-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            fs::create_dir_all(dir.join("App/UserData/playlist")).unwrap();
            fs::create_dir(dir.join("Local")).unwrap();
            Self(dir)
        }

        fn roots(&self) -> Roots {
            Roots::new(
                self.0.join("App"),
                self.0.join("Local"),
                Overrides::default(),
            )
            .unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn settings(release: &str, values: &str) -> String {
        format!(
            r#"{{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings","Release":"{release}","Values":{values}}}"#
        )
    }

    fn build_fixture(f: &Fixture, backup: bool) -> Plan {
        let roots = f.roots();
        build(
            &roots,
            &Inventory::discover(&roots),
            &f.0.join("Rust"),
            backup,
        )
        .unwrap()
    }

    #[test]
    fn eight_legacy_transport_profiles_match_shared_native_codec() {
        for release in ["3.18.4.0", "3.18.5.0", "3.18.6.0", "3.18.7.0"] {
            for (values, keys) in [
                (
                    r#"{"StartHotkey":"F2","PauseHotkey":"F3","StopHotkey":"F4"}"#,
                    [113, 114, 115],
                ),
                (
                    r#"{"StartHotkey":"F6","PauseHotkey":"F4","StopHotkey":"F3","PauseHotkeyMigrationVersion31710":"1"}"#,
                    [117, 115, 114],
                ),
            ] {
                let draft = key_preview(settings(release, values).as_bytes()).unwrap();
                let candidate = draft.candidate().unwrap();
                assert_eq!(candidate.bindings.0[..3], keys);
                assert_eq!(candidate.bindings.count(), 3);
                let saved = candidate.bindings.bytes();
                assert_eq!(Bindings::decode(&saved), Some(candidate.bindings));
                assert_eq!(compare_keys(&candidate, Some(&saved)), KeysStatus::Already);
            }
        }
    }

    #[test]
    fn historical_pair_only_is_upgraded_and_invalid_keys_require_review() {
        let old = r#"{"StartHotkey":"F2","StopHotkey":"F3","PauseHotkey":"F3","PauseHotkeyMigrationVersion31710":"0"}"#;
        let candidate = key_preview(settings("3.18.7", old).as_bytes())
            .unwrap()
            .candidate()
            .unwrap();
        assert!(candidate.upgraded);
        assert_eq!(candidate.bindings, Bindings::default());
        for values in [
            r#"{"StartHotkey":"A"}"#,
            r#"{"StartHotkey":"F25"}"#,
            r#"{"StartHotkey":"F4","StopHotkey":"F4"}"#,
            r#"{"StartHotkey":"F2","StopHotkey":"F3","PauseHotkeyMigrationVersion31710":"1"}"#,
            r#"{"PauseHotkeyMigrationVersion31710":"future"}"#,
        ] {
            assert!(
                key_preview(settings("3.18.7", values).as_bytes())
                    .unwrap()
                    .candidate()
                    .is_err()
            );
        }
        let candidate = key_preview(settings("3.18.7", "{}").as_bytes())
            .unwrap()
            .candidate()
            .unwrap();
        assert_eq!(candidate.defaulted, 3);
        assert_eq!(candidate.bindings, Bindings::default());
    }

    #[test]
    fn existing_native_shortcuts_are_never_replaced_even_if_extended() {
        let candidate = key_preview(settings("3.18.7", "{}").as_bytes())
            .unwrap()
            .candidate()
            .unwrap();
        let mut current = Bindings::default();
        current
            .set(6, crate::shortcut_bindings::CTRL + 0x4f)
            .unwrap();
        assert_eq!(
            compare_keys(&candidate, Some(&current.bytes())),
            KeysStatus::Already
        );
        current.set(0, 117).unwrap();
        assert_eq!(
            compare_keys(&candidate, Some(&current.bytes())),
            KeysStatus::Conflict
        );
        assert_eq!(
            compare_keys(&candidate, Some(b"broken")),
            KeysStatus::Unreadable
        );
        assert_eq!(compare_keys(&candidate, None), KeysStatus::New);
    }

    #[test]
    fn plan_is_repeatable_no_secrets_and_no_automatic_backup_selection() {
        let f = Fixture::new();
        let roots = f.roots();
        let primary = roots.settings.join("settings.json");
        let backup = roots.settings.join("settings.json.bak");
        let data = settings(
            "3.18.7",
            r#"{"StartHotkey":"F6","GetSongBpmApiKey":"SECRET_SENTINEL","LastSongSource":"PRIVATE_URL","Future":"PRIVATE_UNKNOWN"}"#,
        );
        fs::write(&primary, &data).unwrap();
        fs::write(&backup, settings("3.18.6", "{}")).unwrap();
        let first = build_fixture(&f, false);
        assert!(!first.blocked);
        let lines = first.lines.join("\n");
        assert!(lines.contains("запуск=F6"));
        assert!(lines.contains("неизвестно=1"));
        assert!(!lines.contains("SECRET_SENTINEL") && !lines.contains("PRIVATE_"));
        assert_eq!(first.fingerprint(), build_fixture(&f, false).fingerprint());
        assert_ne!(first.fingerprint(), build_fixture(&f, true).fingerprint());
        assert!(!f.0.join("Rust").exists());
        assert_eq!(fs::read_to_string(&primary).unwrap(), data);
        fs::write(&primary, b"damaged").unwrap();
        let broken = build_fixture(&f, false);
        assert!(broken.blocked);
        assert!(!broken.lines.join("\n").contains("запуск=F2"));
        let chosen = build_fixture(&f, true);
        assert!(chosen.blocked); // damaged primary is still reported
        assert!(chosen.lines.join("\n").contains("запуск=F2"));
    }

    #[test]
    fn damaged_primary_requires_valid_explicit_backup_and_keeps_other_gates() {
        let f = Fixture::new();
        let mut roots = f.roots();
        roots.recover.settings = true;
        let active = f.0.join("Rust");
        let plan = || build(&roots, &Inventory::discover(&roots), &active, false).unwrap();
        let main = roots.settings.join("settings.json");
        let copy = roots.settings.join("settings.json.bak");
        fs::write(&main, b"{").unwrap();
        assert!(plan().blocked);
        fs::write(&copy, b"{").unwrap();
        assert!(plan().blocked);
        fs::write(&copy, settings("3.18.7", "{}")).unwrap();
        assert!(!plan().blocked);
        fs::write(&main, b"{}").unwrap();
        assert!(plan().blocked);
        fs::write(&main, settings("3.18.8", "{}")).unwrap();
        assert!(plan().blocked);
        fs::write(&main, b"{").unwrap();
        fs::write(roots.settings.join("history.json"), b"{").unwrap();
        assert!(plan().blocked);
        assert!(!active.exists());
    }

    #[test]
    fn existing_target_and_incomplete_journal_are_conflicts_not_writes() {
        let f = Fixture::new();
        let roots = f.roots();
        fs::write(
            roots.settings.join("settings.json"),
            settings("3.18.7", "{}"),
        )
        .unwrap();
        let target = f.0.join("Rust");
        fs::create_dir_all(target.join("Music")).unwrap();
        let mut keys = Bindings::default();
        keys.set(0, 117).unwrap();
        fs::write(target.join("shortcuts.v1"), keys.bytes()).unwrap();
        fs::write(target.join("Music/music.pnlib"), b"keep").unwrap();
        fs::write(roots.settings.join("storage-migration3174.json"),
            br#"{"SchemaVersion":1,"ApplicationDirectory":"C:\\App","Completed":false,"Mappings":[]}"#).unwrap();
        let plan = build_fixture(&f, false);
        assert!(plan.blocked);
        assert!(plan.lines.join("\n").contains("Conflict"));
        assert_eq!(fs::read(target.join("shortcuts.v1")).unwrap(), keys.bytes());
        assert_eq!(fs::read(target.join("Music/music.pnlib")).unwrap(), b"keep");
        assert!(
            build(
                &roots,
                &Inventory::discover(&roots),
                &roots.app.join("Rust"),
                false
            )
            .is_err()
        );
        assert!(build(&roots, &Inventory::discover(&roots), &f.0, false).is_err());
    }
}
