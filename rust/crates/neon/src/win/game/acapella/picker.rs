//! Modeless choice list. Only a validated draft can be changed.
use pianino_neon::acapella::{
    binding::{Binding, SongIdentity},
    input::windows::Selection,
    profile::{Profile, TransportAction, command_label, key_label},
    voice_key::PhysicalKey,
};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) const PREVIOUS: usize = 0x960;
pub(crate) const NEXT: usize = 0x961;
pub(crate) const CANCEL: usize = 0x962;
pub(crate) const ROW: usize = 0x970;
const PAGE_SIZE: usize = 6;
const MAX_ROWS: usize = 256;
static OWNER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Vocal,
    Monitor,
    Target,
    Track,
    Voice,
    Interaction,
    Transport(TransportAction),
}

impl Kind {
    pub(crate) fn origin(self) -> usize {
        use super::*;
        match self {
            Self::Vocal => VOCAL,
            Self::Monitor => MONITOR,
            Self::Target => TARGET,
            Self::Track => TRACK_CHOOSE,
            Self::Voice => VOICE,
            Self::Interaction => INTERACTION,
            Self::Transport(TransportAction::Start) => COMMAND_START,
            Self::Transport(TransportAction::Pause) => COMMAND_PAUSE,
            Self::Transport(TransportAction::Stop) => COMMAND_STOP,
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Vocal => "Основной выход MP3",
            Self::Monitor => "Локальный монитор",
            Self::Target => "Игровое окно",
            Self::Track => "Сохранённые аудиодорожки",
            Self::Voice => "Клавиша голосового чата",
            Self::Interaction => "Клавиша взаимодействия",
            Self::Transport(TransportAction::Start) => "Клавиша старта",
            Self::Transport(TransportAction::Pause) => "Клавиша паузы",
            Self::Transport(TransportAction::Stop) => "Клавиша остановки",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Value {
    Endpoint(Option<String>),
    Target(Option<Selection>),
    FixtureTarget,
    Track(usize, SongIdentity),
    Key(PhysicalKey),
    Transport(Option<PhysicalKey>),
}

struct Row {
    value: Value,
    label: String,
    selected: bool,
}

pub(crate) struct Picker {
    pub(crate) kind: Kind,
    owner: u64,
    first: usize,
    rows: Vec<Row>,
}

fn clean_label(label: &str, index: usize) -> String {
    let text: String = label
        .chars()
        .filter(|c| !c.is_control())
        .take(160)
        .collect();
    if text.trim().is_empty() {
        format!("Звуковой выход {}", index + 1)
    } else {
        text
    }
}

pub(super) fn endpoint_caption(outputs: &[(String, String)], index: usize) -> String {
    let label = clean_label(&outputs[index].1, index);
    if outputs
        .iter()
        .enumerate()
        .any(|(i, (_, other))| i != index && clean_label(other, i) == label)
    {
        format!("#{} · {label}", index + 1)
    } else {
        label
    }
}

fn apply(kind: Kind, value: &Value, profile: &mut Profile) -> Result<bool, &'static str> {
    match (kind, value) {
        (Kind::Vocal, Value::Endpoint(id)) => profile.set_vocal(id.clone()),
        (Kind::Monitor, Value::Endpoint(id)) => {
            let mut next = profile.clone();
            next.monitor.clone_from(id);
            next.validate(&[])?;
            *profile = next;
            Ok(false)
        }
        (Kind::Voice, Value::Key(key)) => profile.set_voice(*key, &[]).map(|()| false),
        (Kind::Interaction, Value::Key(key)) => profile.set_interaction(*key, &[]).map(|()| false),
        (Kind::Transport(action), Value::Transport(key)) => {
            profile.set_command(action, *key, &[]).map(|()| false)
        }
        _ => Err("Выбор не относится к этой настройке."),
    }
}

impl Picker {
    pub(super) fn new(
        kind: Kind,
        profile: &Profile,
        outputs: Option<&[(String, String)]>,
    ) -> Result<Self, &'static str> {
        let mut rows = Vec::new();
        let mut push = |value, label: String, selected| {
            let mut candidate = profile.clone();
            if apply(kind, &value, &mut candidate).is_ok() {
                rows.push(Row {
                    value,
                    label,
                    selected,
                });
            }
        };
        match kind {
            Kind::Target => return Err("Используйте список игровых окон."),
            Kind::Track => return Err("Используйте библиотеку вокала."),
            Kind::Vocal | Kind::Monitor => {
                let outputs = outputs.ok_or("Сначала обновите список аудиоустройств.")?;
                if outputs.len() >= MAX_ROWS {
                    return Err("Слишком много аудиоустройств для одного списка.");
                }
                let current = if kind == Kind::Vocal {
                    &profile.vocal
                } else {
                    &profile.monitor
                };
                let other = if kind == Kind::Vocal {
                    &profile.monitor
                } else {
                    &profile.vocal
                };
                push(
                    Value::Endpoint(None),
                    if kind == Kind::Vocal {
                        "Не выбран"
                    } else {
                        "Без локального монитора"
                    }
                    .into(),
                    current.is_none(),
                );
                for (i, (id, _)) in outputs.iter().enumerate() {
                    if other.as_ref() == Some(id) || outputs[..i].iter().any(|(old, _)| old == id) {
                        continue;
                    }
                    push(
                        Value::Endpoint(Some(id.clone())),
                        endpoint_caption(outputs, i),
                        current.as_ref() == Some(id),
                    );
                }
            }
            Kind::Voice => {
                for key in profile.voice_choices(&[]) {
                    push(
                        Value::Key(key),
                        key_label(key),
                        key == profile.config.voice.physical(),
                    );
                }
            }
            Kind::Interaction => {
                for key in profile.interaction_choices(&[]) {
                    push(
                        Value::Key(key),
                        key_label(key),
                        key == profile.config.interaction,
                    );
                }
            }
            Kind::Transport(action) => {
                let current = match action {
                    TransportAction::Start => profile.commands.start,
                    TransportAction::Pause => profile.commands.pause,
                    TransportAction::Stop => profile.commands.stop,
                };
                for key in profile.command_choices(action, &[]) {
                    push(Value::Transport(key), command_label(key), key == current);
                }
            }
        }
        Self::from_rows(kind, rows)
    }

    /// This picker only selects a catalog cursor. It never binds, opens
    /// audio, changes a profile, or starts a performance.
    pub(super) fn tracks(
        tracks: &[Binding],
        visible: &[usize],
        current: Option<usize>,
    ) -> Result<Self, &'static str> {
        let rows = visible
            .iter()
            .copied()
            .map(|i| {
                let binding = tracks
                    .get(i)
                    .ok_or("Библиотека изменилась. Обновите список.")?;
                let path = binding.path();
                let part = |value: Option<&std::ffi::OsStr>| -> String {
                    value
                        .map(|value| {
                            value
                                .to_string_lossy()
                                .chars()
                                .filter(|c| !c.is_control())
                                .take(100)
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let name = part(path.file_name());
                let folder = part(path.parent().and_then(|dir| dir.file_name()));
                Ok(Row {
                    value: Value::Track(i, binding.song()),
                    label: format!("#{} · {name} · {folder}", i + 1),
                    selected: Some(i) == current,
                })
            })
            .collect::<Result<Vec<_>, &'static str>>()?;
        Self::from_rows(Kind::Track, rows)
    }

    pub(super) fn track_choice(
        &self,
        key: usize,
        tracks: &[Binding],
    ) -> Result<usize, &'static str> {
        if self.kind != Kind::Track || key < ROW || !self.enabled(key) {
            return Err("Вариант больше не виден.");
        }
        match &self.rows[key - ROW].value {
            Value::Track(index, song)
                if tracks
                    .get(*index)
                    .is_some_and(|track| track.song() == *song) =>
            {
                Ok(*index)
            }
            _ => Err("Библиотека изменилась. Выберите дорожку снова."),
        }
    }

    pub(super) fn targets(
        rows: Vec<Selection>,
        current: Option<&Selection>,
    ) -> Result<Self, &'static str> {
        if rows.len() > 64 {
            return Err("Список игровых окон превышает допустимый размер.");
        }
        let mut choices = vec![Row {
            value: Value::Target(None),
            label: "Снять выбор окна".into(),
            selected: current.is_none(),
        }];
        for (i, selection) in rows.into_iter().enumerate() {
            let selected = current.is_some_and(|old| selection.same_window(old));
            let label = format!("#{} · {}", i + 1, clean_label(&selection.label(), i));
            choices.push(Row {
                value: Value::Target(Some(selection)),
                label,
                selected,
            });
        }
        Self::from_rows(Kind::Target, choices)
    }

    /// Contains no HWND, thread ID, PID or other usable capability.
    /// The real application cannot enter this fixture through a normal run.
    pub(super) fn fixture_targets() -> Result<Self, &'static str> {
        let rows = (0..8)
            .map(|i| Row {
                value: Value::FixtureTarget,
                label: format!("Тестовое окно {i} · без игрового доступа"),
                selected: false,
            })
            .collect();
        Self::from_rows(Kind::Target, rows)
    }

    pub(super) fn target_choice(
        &self,
        key: usize,
        ci: bool,
    ) -> Result<Option<Selection>, &'static str> {
        if self.kind != Kind::Target || key < ROW || !self.enabled(key) {
            return Err("Вариант больше не виден.");
        }
        match &self.rows[key - ROW].value {
            Value::Target(None) => Ok(None),
            Value::Target(Some(selection)) if !ci => selection
                .refresh()
                .map(Some)
                .ok_or("Окно изменилось или закрылось. Выберите его снова."),
            Value::FixtureTarget | Value::Target(Some(_)) => {
                Err("Игровое окно не назначается в автоматическом тесте.")
            }
            _ => Err("Выбор не относится к игровому окну."),
        }
    }

    fn from_rows(kind: Kind, rows: Vec<Row>) -> Result<Self, &'static str> {
        if rows.is_empty() || rows.len() > MAX_ROWS {
            return Err("Нет допустимых вариантов.");
        }
        let first = rows.iter().position(|row| row.selected).unwrap_or(0) / PAGE_SIZE * PAGE_SIZE;
        Ok(Self {
            kind,
            owner: OWNER.fetch_add(1, Ordering::Relaxed),
            first,
            rows,
        })
    }

    pub(crate) fn stamp(&self) -> (u64, usize) {
        (self.owner, self.first)
    }

    pub(crate) fn visible(&self) -> std::ops::Range<usize> {
        self.first..(self.first + PAGE_SIZE).min(self.rows.len())
    }

    pub(crate) fn count_label(&self) -> String {
        format!(
            "{}–{} из {}",
            self.first + 1,
            self.visible().end,
            self.rows.len()
        )
    }

    pub(crate) fn enabled(&self, key: usize) -> bool {
        match key {
            CANCEL => true,
            PREVIOUS => self.first != 0,
            NEXT => self.visible().end < self.rows.len(),
            ROW.. => self.visible().contains(&(key - ROW)),
            _ => false,
        }
    }

    pub(crate) fn label(&self, key: usize) -> Option<String> {
        Some(match key {
            CANCEL => "Отмена".into(),
            PREVIOUS => "Предыдущая".into(),
            NEXT => "Следующая".into(),
            ROW.. => {
                let row = self.rows.get(key - ROW)?;
                if row.selected {
                    format!("✓ {}", row.label)
                } else {
                    row.label.clone()
                }
            }
            _ => return None,
        })
    }

    pub(crate) fn id(key: usize) -> String {
        match key {
            PREVIOUS => "previous".into(),
            NEXT => "next".into(),
            CANCEL => "cancel".into(),
            ROW.. => format!("row.{}", key - ROW),
            _ => "unknown".into(),
        }
    }

    pub(super) fn focus(&self, key: usize) -> usize {
        if self.enabled(key) {
            key
        } else {
            self.visible()
                .find(|&i| self.rows[i].selected)
                .map_or(ROW + self.first, |i| ROW + i)
        }
    }

    pub(super) fn next(&self, current: usize, reverse: bool) -> usize {
        let keys: Vec<_> = self
            .visible()
            .map(|i| ROW + i)
            .chain([PREVIOUS, NEXT, CANCEL])
            .filter(|&key| self.enabled(key))
            .collect();
        let step = if reverse { keys.len() - 1 } else { 1 };
        let index = keys.iter().position(|&key| key == current);
        keys[index.map_or(if reverse { keys.len() - 1 } else { 0 }, |i| {
            (i + step) % keys.len()
        })]
    }

    pub(super) fn turn(&mut self, key: usize) -> bool {
        if !self.enabled(key) {
            return false;
        }
        match key {
            PREVIOUS => self.first -= PAGE_SIZE,
            NEXT => self.first += PAGE_SIZE,
            _ => return false,
        }
        // Returning to an earlier page is a new authority generation.
        self.owner = OWNER.fetch_add(1, Ordering::Relaxed);
        true
    }

    pub(super) fn apply(&self, key: usize, profile: &mut Profile) -> Result<bool, &'static str> {
        if key < ROW || !self.enabled(key) {
            return Err("Вариант больше не виден.");
        }
        apply(self.kind, &self.rows[key - ROW].value, profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paged_endpoint_choices_preserve_identity_conflicts_and_calibration() {
        let outputs: Vec<_> = (0..10)
            .map(|i| (format!("id-{i}"), "Same name".into()))
            .collect();
        let mut profile = Profile::default();
        profile.set_vocal(Some("id-0".into())).unwrap();
        profile.monitor = Some("id-1".into());
        profile.correction_ms = 42;
        let before = profile.clone();
        let mut picker = Picker::new(Kind::Vocal, &profile, Some(&outputs)).unwrap();
        assert_eq!(profile, before);
        assert_eq!(picker.label(ROW + 1).unwrap(), "✓ #1 · Same name");
        assert_eq!(picker.label(ROW + 2).unwrap(), "#3 · Same name");
        assert!(!picker.enabled(ROW + 6));
        assert!(picker.apply(ROW + 6, &mut profile).is_err());
        let old = picker.stamp();
        assert!(picker.turn(NEXT));
        assert_ne!(old, picker.stamp());
        assert!(picker.turn(PREVIOUS));
        assert_ne!(old, picker.stamp());
        assert!(picker.turn(NEXT));
        assert!(!picker.enabled(ROW + 1));
        assert!(picker.apply(ROW + 6, &mut profile).unwrap());
        assert_eq!(profile.vocal.as_deref(), Some("id-6"));
        assert_eq!(profile.monitor, before.monitor);
        assert_eq!(profile.correction_ms, 0);
        assert_eq!(profile.config, before.config);
    }

    #[test]
    fn vocal_catalog_picker_rejects_hidden_and_changed_rows() {
        use pianino_neon::acapella::binding::Settings;
        use std::{fs, sync::atomic::AtomicBool};
        let dir = std::env::temp_dir().join(format!("pn-picker-vocal-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let stop = AtomicBool::new(false);
        let mut tracks = Vec::new();
        for i in 0..8u64 {
            let folder = dir.join(format!("part-{i}"));
            fs::create_dir(&folder).unwrap();
            let path = folder.join("Same.mp3");
            fs::write(&path, b"fixture audio identity").unwrap();
            tracks.push(
                Binding::attach(
                    SongIdentity {
                        id: i + 1,
                        digest: [i as u8; 32],
                    },
                    path,
                    Settings::default(),
                    &stop,
                )
                .unwrap(),
            );
        }
        let mut picker =
            Picker::tracks(&tracks, &(0..tracks.len()).collect::<Vec<_>>(), Some(0)).unwrap();
        assert_eq!(picker.label(ROW).unwrap(), "✓ #1 · Same.mp3 · part-0");
        assert!(picker.track_choice(ROW + 7, &tracks).is_err());
        let first = picker.stamp();
        assert!(picker.turn(NEXT));
        assert_ne!(picker.stamp(), first);
        assert_eq!(picker.track_choice(ROW + 7, &tracks).unwrap(), 7);
        let mut changed = tracks.clone();
        changed.swap(6, 7);
        assert!(picker.track_choice(ROW + 7, &changed).is_err());
        assert!(picker.track_choice(ROW + 7, &tracks[..7]).is_err());
        assert!(picker.track_choice(CANCEL, &tracks).is_err());
        assert!(picker.turn(PREVIOUS));
        assert_ne!(picker.stamp(), first);
        assert!(Picker::tracks(&[], &[], None).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn empty_target_inventory_still_offers_explicit_clear_without_a_native_capability() {
        let picker = Picker::targets(Vec::new(), None).unwrap();
        assert_eq!(picker.visible().collect::<Vec<_>>(), vec![0]);
        assert_eq!(picker.label(ROW).as_deref(), Some("✓ Снять выбор окна"));
        assert_eq!(picker.target_choice(ROW, false).unwrap(), None);
        assert_eq!(picker.target_choice(ROW, true).unwrap(), None);
        assert!(picker.target_choice(ROW + 1, false).is_err());
        assert!(picker.target_choice(CANCEL, false).is_err());
    }

    #[test]
    fn fixture_targets_never_create_a_native_target() {
        let mut picker = Picker::fixture_targets().unwrap();
        for _ in 0..2 {
            for row in picker.visible() {
                assert!(picker.target_choice(ROW + row, true).is_err());
                assert!(picker.target_choice(ROW + row, false).is_err());
            }
            picker.turn(NEXT);
        }
        assert!(picker.target_choice(CANCEL, true).is_err());
    }

    #[test]
    fn keys_share_profile_validation_and_cancel_has_no_mutation() {
        let mut profile = Profile::default();
        let before = profile.clone();
        let voice = Picker::new(Kind::Voice, &profile, None).unwrap();
        assert!(
            voice
                .rows
                .iter()
                .all(|row| matches!(&row.value, Value::Key(key)
            if pianino_neon::acapella::voice_key::VOICE_CHOICES.contains(&key.0)))
        );
        assert!(voice.apply(CANCEL, &mut profile).is_err());
        assert_eq!(profile, before);
        let picker = Picker::new(Kind::Transport(TransportAction::Start), &profile, None).unwrap();
        assert!(
            picker
                .rows
                .iter()
                .any(|row| row.value == Value::Transport(None))
        );
        assert_eq!(profile, before);
    }
}
