//! P09 configuration, isolated audition and explicitly armed performance.
//! UI never owns the live decoder or emits a keyboard edge.
use super::*;
mod binding_remove;
pub(super) mod controls;
mod draft_exit;
pub(crate) mod indicators;
pub(crate) mod picker;
mod preview;
mod tracks;
use pianino_neon::acapella::{
    audio::analysis::{Preparation, ScanDisplay, ScanProgress, VerifiedReport},
    binding::{Binding, Catalog, OffsetStep, Settings, SongIdentity, Store as Bindings},
    catalog_details, catalog_view,
    configuration::{self, Access, SavedVocal},
    input::windows::{Selection, selectable_windows},
    live::{self, Snapshot},
    manual_only_live as manual,
    midi_only::MidiCommands,
    midi_only_live as notes,
    profile::{Mode, Profile, Store as Profiles, TimingAdjustment, TransportAction},
    receipt,
    recovery::{self, RecoveryState},
    routes::StartRoute,
};
use pianino_output::OperationError;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
pub(in crate::win) use tracks::route as tracks_route;

static PANEL_OWNER: AtomicU64 = AtomicU64::new(1);

pub const ENTRY: usize = crate::shortcuts::P09_SETTINGS;
pub const ATTACH: usize = 0x921;
pub const REMOVE: usize = 0x922;
pub const ENABLED: usize = 0x923;
pub const VOLUME_DOWN: usize = 0x924;
pub const VOLUME_UP: usize = 0x925;
pub const OFFSET_DOWN: usize = 0x926;
pub const OFFSET_UP: usize = 0x927;
pub const NORMALIZE: usize = 0x928;
pub const MODE: usize = 0x929;
pub const VOCAL: usize = 0x92a;
pub const MONITOR: usize = 0x92b;
pub const REFRESH: usize = 0x92c;
pub const VOICE: usize = 0x92d;
pub const AUTO_E: usize = 0x92e;
pub const SAVE_TRACK: usize = 0x92f;
pub const SAVE_PROFILE: usize = 0x930;
pub const ANALYZE: usize = 0x931;
pub const PREVIEW: usize = 0x932;
pub const PREVIEW_STOP: usize = 0x933;
pub const SEEK_BACK: usize = 0x934;
pub const SEEK_FORWARD: usize = 0x935;
pub const SHOW_LIVE: usize = crate::shortcuts::P09_PERFORMANCE;
pub const TARGET: usize = 0x937;
pub const ARM: usize = StartRoute::Vocal.command();
pub const LIVE_STOP: usize = 0x939;
pub const OFFSET_STEP: usize = 0x93a;
pub const SHOW_CALIBRATION: usize = crate::shortcuts::P09_CALIBRATION;
pub const CORRECTION_DOWN: usize = 0x93c;
pub const CORRECTION_STEP: usize = 0x93d;
pub const CORRECTION_UP: usize = 0x93e;
pub const SEATING_DOWN: usize = 0x93f;
pub const SEATING_UP: usize = 0x940;
pub const LATE_DOWN: usize = 0x941;
pub const LATE_UP: usize = 0x942;
pub const RESET_TIMING: usize = 0x943;
pub const COMMAND_START: usize = 0x944;
pub const COMMAND_PAUSE: usize = 0x945;
pub const COMMAND_STOP: usize = 0x946;
pub const INTERACTION: usize = 0x947;
pub const CABLE_TEST: usize = 0x948;
pub const RELOCATE: usize = 0x949;
pub const SHOW_TRACKS: usize = 0x94a;
pub const TRACK_PREV: usize = 0x94b;
pub const TRACK_NEXT: usize = 0x94c;
pub const TRACK_USE: usize = 0x94d;
pub const TRACK_REFRESH: usize = 0x94e;
pub const EXPORT_REPORT: usize = 0x94f;
pub const ARM_MIDI: usize = StartRoute::Automatic.command();
pub const MODE_MANUAL: usize = 0x951;
pub const MODE_CHORDS: usize = 0x952;
pub const TRACK_CHOOSE: usize = 0x953;
pub const ARM_MANUAL: usize = StartRoute::Manual.command();
pub const TRACK_SEARCH: usize = 0x955;
pub const TRACK_ADD: usize = 0x956;
pub const TRACK_LINKS_PREV: usize = 0x957;
pub const TRACK_LINKS_NEXT: usize = 0x958;
pub const EXIT_DISCARD: usize = 0x959;
pub const EXIT_KEEP: usize = 0x95a;
pub const REMOVE_CONFIRM: usize = 0x95b;
pub const REMOVE_CANCEL: usize = 0x95c;

/// Explicit mode buttons never silently advance to the next mode.
pub(crate) fn mode_for_button(key: usize) -> Option<Mode> {
    match key {
        MODE => Some(Mode::Automatic),
        MODE_MANUAL => Some(Mode::Continuous),
        MODE_CHORDS => Some(Mode::Chords),
        _ => None,
    }
}
pub(crate) fn mode_button_label(key: usize, current: Mode) -> String {
    let label = match key {
        MODE => "Авто",
        MODE_MANUAL => "Вручную",
        MODE_CHORDS => "Аккорды",
        _ => return String::new(),
    };
    if mode_for_button(key) == Some(current) {
        format!("✓ {label}")
    } else {
        label.into()
    }
}
pub const BACK: usize = 27;
const PENDING_HINT: &str =
    "Параметры акапеллы перенесены. Нажмите «Найти» и выберите тот же аудиофайл.";

const FOCUS: &[usize] = &[
    ATTACH,
    RELOCATE,
    REMOVE,
    ENABLED,
    VOLUME_DOWN,
    VOLUME_UP,
    OFFSET_DOWN,
    OFFSET_STEP,
    OFFSET_UP,
    NORMALIZE,
    SHOW_TRACKS,
    ANALYZE,
    MODE,
    MODE_MANUAL,
    MODE_CHORDS,
    VOCAL,
    REFRESH,
    MONITOR,
    CABLE_TEST,
    VOICE,
    INTERACTION,
    AUTO_E,
    COMMAND_START,
    TARGET,
    SAVE_TRACK,
    SAVE_PROFILE,
    PREVIEW,
    PREVIEW_STOP,
    SEEK_BACK,
    SEEK_FORWARD,
    SHOW_CALIBRATION,
    SHOW_LIVE,
    BACK,
];
const LIVE_FOCUS: &[usize] = &[
    TARGET,
    ARM,
    ARM_MIDI,
    ARM_MANUAL,
    LIVE_STOP,
    BACK,
    EXPORT_REPORT,
];
const TRACK_FOCUS: &[usize] = &[
    TRACK_SEARCH,
    TRACK_PREV,
    TRACK_NEXT,
    TRACK_CHOOSE,
    TRACK_LINKS_PREV,
    TRACK_LINKS_NEXT,
    TRACK_USE,
    TRACK_REFRESH,
    TRACK_ADD,
    BACK,
];
const CALIBRATION_FOCUS: &[usize] = &[
    CABLE_TEST,
    CORRECTION_DOWN,
    CORRECTION_STEP,
    CORRECTION_UP,
    SEATING_DOWN,
    SEATING_UP,
    LATE_DOWN,
    LATE_UP,
    COMMAND_START,
    COMMAND_PAUSE,
    COMMAND_STOP,
    RESET_TIMING,
    SAVE_PROFILE,
    BACK,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Settings,
    Calibration,
    Live,
    Tracks,
}

impl Page {
    pub(crate) fn from_command(command: usize) -> Option<Self> {
        match command {
            ENTRY => Some(Self::Settings),
            SHOW_CALIBRATION => Some(Self::Calibration),
            SHOW_LIVE => Some(Self::Live),
            _ => None,
        }
    }

    pub(crate) fn focus_order(self) -> &'static [usize] {
        match self {
            Self::Settings => FOCUS,
            Self::Calibration => CALIBRATION_FOCUS,
            Self::Live => LIVE_FOCUS,
            Self::Tracks => TRACK_FOCUS,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ControlMode {
    Idle,
    Checking,
    Preview,
    PreviewStopping,
    CableTest,
    Live,
    Closing,
    Locked,
}

#[derive(Clone, Copy)]
struct Controls {
    page: Page,
    mode: ControlMode,
    track: bool,
    cue: bool,
    tracks: usize,
    saved_receipt: bool,
    access: Access,
    recovery_attention: bool,
}

impl Controls {
    fn navigation(self, command: usize) -> Option<Page> {
        (self.mode == ControlMode::Idle
            && (command != SHOW_CALIBRATION || self.access.profile_available()))
        .then(|| Page::from_command(command))
        .flatten()
    }

    fn enabled(self, key: usize) -> bool {
        if !self.page.focus_order().contains(&key) {
            return false;
        }
        match self.mode {
            ControlMode::Closing => false,
            ControlMode::Locked => key == EXPORT_REPORT && self.saved_receipt,
            ControlMode::Checking => key == BACK,
            ControlMode::PreviewStopping => matches!(key, BACK | PREVIEW_STOP),
            ControlMode::Preview => {
                matches!(key, BACK | PREVIEW_STOP | PREVIEW)
                    || self.cue && matches!(key, SEEK_BACK | SEEK_FORWARD)
            }
            ControlMode::CableTest => matches!(key, BACK | CABLE_TEST),
            ControlMode::Live => matches!(key, BACK | LIVE_STOP),
            ControlMode::Idle => match key {
                ARM => self.recovery_attention || self.access.vocal_issue().is_none(),
                ARM_MIDI | ARM_MANUAL => true,
                SHOW_CALIBRATION | MODE | MODE_MANUAL | MODE_CHORDS | VOCAL | MONITOR | REFRESH
                | VOICE | INTERACTION | AUTO_E | COMMAND_START | COMMAND_PAUSE | COMMAND_STOP
                | SAVE_PROFILE | CABLE_TEST | CORRECTION_DOWN | CORRECTION_STEP | CORRECTION_UP
                | SEATING_DOWN | SEATING_UP | LATE_DOWN | LATE_UP | RESET_TIMING
                    if !self.access.profile_available() =>
                {
                    false
                }
                ATTACH | RELOCATE | REMOVE | ENABLED | VOLUME_DOWN | VOLUME_UP | OFFSET_DOWN
                | OFFSET_STEP | OFFSET_UP | NORMALIZE | SHOW_TRACKS | TRACK_PREV | TRACK_NEXT
                | TRACK_CHOOSE | TRACK_USE | TRACK_REFRESH | TRACK_SEARCH | TRACK_ADD
                | TRACK_LINKS_PREV | TRACK_LINKS_NEXT | ANALYZE | SAVE_TRACK
                    if !self.access.binding_available() =>
                {
                    false
                }
                PREVIEW if self.access.vocal_issue().is_some() => false,
                RELOCATE | REMOVE | ENABLED | VOLUME_DOWN | VOLUME_UP | OFFSET_DOWN | OFFSET_UP
                | OFFSET_STEP | NORMALIZE | ANALYZE | PREVIEW => self.track,
                SEEK_BACK | SEEK_FORWARD | PREVIEW_STOP => self.cue,
                TRACK_CHOOSE | TRACK_USE => self.tracks != 0,
                TRACK_PREV | TRACK_NEXT => self.tracks > 1,
                LIVE_STOP => false,
                EXPORT_REPORT => self.saved_receipt,
                _ => true,
            },
        }
    }

    fn focus(self, current: usize) -> Option<usize> {
        if self.enabled(current) {
            Some(current)
        } else {
            self.page
                .focus_order()
                .iter()
                .copied()
                .find(|&key| self.enabled(key))
        }
    }

    fn next(self, current: usize, reverse: bool) -> Option<usize> {
        let order = self.page.focus_order();
        let first = order.iter().position(|&key| key == current);
        let step = if reverse { order.len() - 1 } else { 1 };
        let start = first.map_or(if reverse { order.len() - 1 } else { 0 }, |i| {
            (i + step) % order.len()
        });
        (0..order.len())
            .map(|i| order[(start + i * step) % order.len()])
            .find(|&key| self.enabled(key))
    }
}

enum ResultItem {
    Attachment(Binding, VerifiedReport),
    Relocated(Binding, VerifiedReport),
    Catalog {
        catalog: Catalog,
        details: Box<catalog_details::Snapshot>,
        analysis_fault: Option<String>,
    },
    CatalogAnalysis(u64, Binding, Result<u64, OperationError>),
    Analysis(VerifiedReport),
    Outputs(Result<Vec<(String, String)>, String>),
    Targets(Result<Vec<Selection>, String>),
}

impl ResultItem {
    /// Some inventory results retain a usable snapshot beside a failed
    /// selected-source analysis. A later Stop may discard that snapshot,
    /// but must not replace its actual failure with a cancellation notice.
    fn fault(&self) -> Option<&str> {
        match self {
            Self::Catalog { analysis_fault, .. } => analysis_fault.as_deref(),
            Self::CatalogAnalysis(_, _, Err(OperationError::Fault(error)))
            | Self::Outputs(Err(error))
            | Self::Targets(Err(error)) => Some(error),
            _ => None,
        }
    }
}

struct Job {
    stop: Arc<AtomicBool>,
    scan: Arc<ScanProgress>,
    thread: Option<JoinHandle<Result<ResultItem, OperationError>>>,
    tracks_origin: Option<usize>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// Only an ordinary window close may continue after an owned worker joins.
#[derive(Default)]
struct WindowClose {
    waiting: bool,
}

impl WindowClose {
    fn request(&mut self, work: bool, ordinary: bool, uncertain: bool) -> bool {
        self.waiting = ordinary && work;
        work || (!ordinary && uncertain)
    }

    fn ready(&mut self, work: bool, uncertain: bool) -> bool {
        if work {
            return false;
        }
        std::mem::take(&mut self.waiting) && !uncertain
    }
}

pub struct Panel {
    pub(crate) ui_owner: u64,
    pub title: String,
    pub profile: Profile,
    pub binding: Option<Binding>,
    pub report: Option<VerifiedReport>,
    pub status: String,
    pub error: bool,
    pub focus: usize,
    pub offset_step: OffsetStep,
    pub correction_step: OffsetStep,
    song: Option<SongIdentity>,
    vocal_access: Access,
    diagnostic_root: PathBuf,
    profiles: Profiles,
    bindings: Bindings,
    saved_profile: Option<Profile>,
    initial_profile: Box<Profile>,
    exit_pending: bool,
    removal_pending: bool,
    applied_mode: Option<Mode>,
    saved_binding: Option<Binding>,
    outputs: Option<Vec<(String, String)>>,
    pub(crate) picker: Option<picker::Picker>,
    pending_picker: Option<picker::Kind>,
    job: Option<Job>,
    scan_display: Option<ScanDisplay>,
    preview: Option<preview::Job>,
    pub preview_status: Option<pianino_output::Status>,
    preview_cue: u64,
    pub page: Page,
    pub live_status: Option<Snapshot>,
    pub midi_status: Option<notes::Snapshot>,
    midi_job: Option<notes::Job>,
    pub manual_status: Option<manual::Snapshot>,
    manual_job: Option<manual::Job>,
    pub(crate) midi_commands: MidiCommands,
    target: Option<Selection>,
    review: Arc<pianino_assist::majestic::Review>,
    mapping: keys::Mapping,
    live_job: Option<live::Job>,
    live_controls: Option<controls::Strip>,
    uncertain_cleanup: bool,
    window_close: WindowClose,
    saved_receipt: bool,
    pub recovery_state: RecoveryState,
    pub catalog: Catalog,
    // The retained source/query belongs on the heap, not the startup App stack.
    pub track_view: Box<catalog_view::View>,
    track_details: Box<catalog_details::Snapshot>,
    track_links_first: usize,
    track_composing: bool,
}

impl Panel {
    pub(super) fn open(
        link: Option<(crate::library::Id, [u8; 32])>,
        title: String,
        ci: bool,
        review: Arc<pianino_assist::majestic::Review>,
        mapping: keys::Mapping,
        ordinary_shortcuts: [u16; 3],
        requested: workspace::Mode,
    ) -> Result<Self, &'static str> {
        let root = music::directory(ci)
            .ok_or("Папка музыки недоступна.")?
            .join("P09");
        Self::open_at(
            root,
            link,
            title,
            review,
            mapping,
            ordinary_shortcuts,
            requested,
        )
    }

    fn open_at(
        root: PathBuf,
        link: Option<(crate::library::Id, [u8; 32])>,
        title: String,
        review: Arc<pianino_assist::majestic::Review>,
        mapping: keys::Mapping,
        ordinary_shortcuts: [u16; 3],
        requested: workspace::Mode,
    ) -> Result<Self, &'static str> {
        let song = link.map(|(id, digest)| SongIdentity { id, digest });
        let profiles = Profiles::new(&root);
        let bindings = Bindings::new(&root);
        let records = SavedVocal::load(&root, song);
        let saved_profile = records.profile;
        let saved_binding = records.binding;
        let vocal_access = records.access;
        let needs_relink = saved_binding.as_ref().is_some_and(Binding::needs_relink);
        let recovery_state = recovery::status(&root);
        let saved_receipt = receipt::load_summary(&root).is_ok();
        let mut profile = saved_profile.clone().unwrap_or_default();
        profile.mode = requested.p09(profile.mode)?;
        Ok(Self {
            ui_owner: PANEL_OWNER.fetch_add(1, Ordering::Relaxed),
            title,
            initial_profile: Box::new(profile.clone()),
            profile,
            exit_pending: false,
            removal_pending: false,
            binding: saved_binding.clone(),
            report: None,
            status: recovery_state
                .message()
                .or(vocal_access.vocal_issue())
                .unwrap_or(if needs_relink {
                    PENDING_HINT
                } else {
                    "1. Добавьте MP3. 2. Выберите режим, выход и окно. 3. Сохраните настройки и откройте запуск."
                })
                .into(),
            error: recovery_state != RecoveryState::Ready
                || vocal_access
                    .vocal_issue()
                    .is_some_and(|issue| issue != configuration::NO_LINK),
            focus: if needs_relink { RELOCATE } else { ATTACH },
            offset_step: OffsetStep::default(),
            correction_step: OffsetStep::Fine,
            song,
            vocal_access,
            diagnostic_root: root,
            profiles,
            bindings,
            saved_profile,
            applied_mode: None,
            saved_binding,
            outputs: None,
            picker: None,
            pending_picker: None,
            job: None,
            scan_display: None,
            preview: None,
            preview_status: None,
            preview_cue: 0,
            page: Page::Settings,
            live_status: None,
            midi_status: None,
            midi_job: None,
            manual_status: None,
            manual_job: None,
            midi_commands: MidiCommands::from_shortcuts(ordinary_shortcuts),
            target: None,
            review,
            mapping,
            live_job: None,
            live_controls: None,
            uncertain_cleanup: false,
            window_close: WindowClose::default(),
            saved_receipt,
            recovery_state,
            catalog: Catalog::default(),
            track_view: Box::default(),
            track_details: Box::default(),
            track_links_first: 0,
            track_composing: false,
        })
    }

    // Read-only owned-window CI observations. The caller exposes these
    // only under --ci; none of these queries opens a device or a target.
    pub(super) fn metric(&self, key: usize) -> isize {
        match key {
            129 => match self.page {
                Page::Settings => 0,
                Page::Calibration => 1,
                Page::Live => 2,
                Page::Tracks => 3,
            },
            130 => self.binding.is_some() as isize,
            131 => self
                .report
                .as_ref()
                .map_or(0, |r| r.analysis().frames as isize),
            132 => self
                .binding
                .as_ref()
                .map_or(-1, |b| b.settings.enabled as isize),
            133 => self
                .binding
                .as_ref()
                .map_or(-1, |b| b.settings.offset_ms as isize),
            134 => self.profile.correction_ms as isize,
            135 => self.profile.config.seating_ms as isize,
            136 => self.profile.max_late_ms as isize,
            137 => self.profile.commands.start.map_or(0, |key| key.0 as isize),
            138 => self.track_changed() as isize,
            139 => self.profile_changed() as isize,
            140 => self.busy() as isize,
            141 => self.live_active() as isize,
            142 => self.error as isize,
            143 => self.profile.config.interaction.0 as isize,
            144 => match self.recovery_state {
                RecoveryState::Ready => 0,
                RecoveryState::Interrupted => 1,
                RecoveryState::Unavailable => 2,
            },
            145 => self.catalog.tracks.len() as isize,
            146 => self.preview_position().map_or(-1, |(at, _)| at as isize),
            147 => self.focused().map_or(-1, |key| key as isize),
            148 => self.button_enabled(ENABLED) as isize,
            149 => self.button_enabled(TRACK_NEXT) as isize,
            152 => self.profile.config.voice.physical().0 as isize,
            153 => self.target.is_some() as isize,
            154 => self.track_view.current().map_or(0, |index| index as isize),
            155 => self
                .selected_track_details()
                .and_then(catalog_details::Details::frames)
                .map_or(0, |frames| frames as isize),
            156 => self
                .selected_track_details()
                .map_or(-1, |row| match row.availability {
                    catalog_details::Availability::Available => 0,
                    catalog_details::Availability::Missing => 1,
                    catalog_details::Availability::Unavailable => 2,
                    catalog_details::Availability::Changed => 3,
                    catalog_details::Availability::Verified => 4,
                    catalog_details::Availability::Unverified => 5,
                }),
            157 => self
                .selected_track_details()
                .map_or(0, |row| row.links.len() as isize),
            158 => self
                .selected_track_details()
                .map_or(0, |row| row.page_start(self.track_links_first) as isize),
            _ => -1,
        }
    }

    fn has_work(&self) -> bool {
        self.job.is_some() || self.preview.is_some() || self.live_active()
    }

    pub fn busy(&self) -> bool {
        self.has_work() || self.window_close.waiting
    }

    pub(in crate::win) fn blocks_update(&self) -> bool {
        self.busy() || self.uncertain_cleanup || self.picker.is_some()
    }

    fn controls(&self) -> Controls {
        let mode = if self.window_close.waiting {
            ControlMode::Closing
        } else if self.uncertain_cleanup {
            ControlMode::Locked
        } else if self.live_active() {
            ControlMode::Live
        } else if self.cable_test_active() {
            ControlMode::CableTest
        } else if self.preview_stopping() {
            ControlMode::PreviewStopping
        } else if self.preview_active() {
            ControlMode::Preview
        } else if self.job.is_some() {
            ControlMode::Checking
        } else {
            ControlMode::Idle
        };
        Controls {
            page: self.page,
            mode,
            track: self.binding.is_some(),
            cue: self.report.is_some() || self.preview_status.is_some(),
            tracks: self.track_view.rows().len(),
            saved_receipt: self.saved_receipt && self.manual_status.is_none(),
            access: self.vocal_access,
            recovery_attention: self.recovery_state != RecoveryState::Ready,
        }
    }

    pub fn button_enabled(&self, key: usize) -> bool {
        if self.removal_pending {
            self.removal_button_enabled(key)
        } else if self.exit_pending {
            self.exit_button_enabled(key)
        } else if let Some(picker) = &self.picker {
            !self.window_close.waiting && picker.enabled(key)
        } else {
            self.controls().enabled(key) && self.track_detail_button_enabled(key)
        }
    }

    /// Identify the same visible Save action used by pointer, keyboard and
    /// UIA before any profile write, so its local replacement can be built.
    pub(super) fn saving_mode(&self, command: usize) -> Option<Mode> {
        let command = if command == 13 {
            self.focused()?
        } else {
            command
        };
        (command == SAVE_PROFILE
            && self.picker.is_none()
            && !self.busy()
            && self.button_enabled(command))
        .then_some(self.profile.mode)
    }

    pub(super) fn take_applied_mode(&mut self) -> Option<Mode> {
        self.applied_mode.take()
    }

    pub(super) fn preparation_error(&mut self, error: &str) {
        self.notice(error, true);
    }

    pub fn focused(&self) -> Option<usize> {
        if self.removal_pending {
            self.removal_focus()
        } else if self.exit_pending {
            self.exit_focus()
        } else if let Some(picker) = &self.picker {
            Some(picker.focus(self.focus))
        } else {
            let focus = self.controls().focus(self.focus)?;
            self.button_enabled(focus).then_some(focus).or_else(|| {
                self.page
                    .focus_order()
                    .iter()
                    .copied()
                    .find(|&key| self.button_enabled(key))
            })
        }
    }

    pub(crate) fn picker_stamp(&self) -> Option<(u64, usize)> {
        self.picker.as_ref().map(picker::Picker::stamp)
    }

    pub(super) fn tab(&mut self, reverse: bool) {
        if self.removal_pending {
            self.removal_tab(reverse);
        } else if self.exit_pending {
            self.exit_tab(reverse);
        } else if let Some(picker) = &self.picker {
            self.focus = picker.next(self.focus, reverse);
        } else {
            let mut current = self.focus;
            for _ in 0..self.page.focus_order().len() {
                let Some(key) = self.controls().next(current, reverse) else {
                    break;
                };
                if self.button_enabled(key) {
                    self.focus = key;
                    break;
                }
                current = key;
            }
        }
    }

    pub fn preview_stopping(&self) -> bool {
        self.preview.as_ref().is_some_and(preview::Job::stopping)
    }

    pub fn checking(&self) -> bool {
        self.job.is_some()
    }

    pub fn preview_active(&self) -> bool {
        self.preview.is_some()
    }

    pub fn preview_position(&self) -> Option<(u64, u64)> {
        if self.cable_test_active() {
            return None;
        }
        if let Some(job) = &self.preview
            && let Some(position) = job.position()
        {
            return Some(position);
        }
        self.report.as_ref().map(|r| {
            let duration = r.analysis().frames;
            (self.preview_cue.min(duration), duration)
        })
    }

    /// Local cue changes alone do not open audio, write a profile,
    /// touch the MIDI transport or send any game input.
    pub(super) fn seek_vocal(&mut self, frame: u64) {
        if self.page != Page::Settings
            || self.window_close.waiting
            || self.uncertain_cleanup
            || self.job.is_some()
            || self.live_active()
            || self.cable_test_active()
            || self.preview_stopping()
        {
            return;
        }
        let Some((_, duration)) = self.preview_position() else {
            return;
        };
        let frame = frame.min(duration);
        if let Some(job) = &self.preview {
            job.seek_to(frame);
        } else {
            self.preview_cue = frame;
            self.preview_status = None;
        }
    }

    fn cue_by(&mut self, delta: i64) {
        if let Some((at, duration)) = self.preview_position() {
            self.seek_vocal(at.saturating_add_signed(delta).min(duration));
        }
    }

    pub fn cable_test_active(&self) -> bool {
        self.preview.as_ref().is_some_and(preview::Job::is_test)
    }

    pub fn preview_paused(&self) -> bool {
        self.preview.as_ref().is_some_and(preview::Job::paused)
    }

    pub(super) fn interrupt_preview(&self) {
        if let Some(job) = &self.preview {
            job.stop();
        }
    }

    pub(crate) fn chord_labels(
        &self,
        keys: pianino_neon::acapella::manual_sync::ChordKeys,
    ) -> String {
        keys.remaining_labels(self.mapping)
    }

    pub fn live_active(&self) -> bool {
        self.live_job.is_some() || self.midi_job.is_some() || self.manual_job.is_some()
    }

    pub fn live_stopping(&self) -> bool {
        self.live_job.as_ref().is_some_and(live::Job::stopping)
            || self.midi_job.as_ref().is_some_and(notes::Job::stopping)
            || self.manual_job.as_ref().is_some_and(manual::Job::stopping)
    }

    pub fn mode_hint(&self) -> &'static str {
        use pianino_neon::acapella::profile::Mode;
        match self.profile.mode {
            Mode::Automatic => {
                "Авто: Pianino играет MIDI. В выступлении выберите с вокалом или только MIDI."
            }
            Mode::Continuous => "Вручную: играйте ноты сами, вокал звучит без остановок.",
            Mode::Chords => "По аккордам: вокал ждёт, пока вы сыграете нужные ноты.",
        }
    }

    /// Cached readiness for paint and UI Automation, with no file/device
    /// probes. Arm still refreshes recovery state and the live worker
    /// verifies the selected target, source bytes and audio endpoints.
    pub(crate) fn readiness(&self) -> Result<(), &'static str> {
        if self.window_close.waiting {
            return Err("Ожидаем завершения сеанса перед закрытием.");
        }
        if self.uncertain_cleanup {
            return Err("Очистка прошлого сеанса не подтверждена.");
        }
        if let Some(issue) = self.vocal_access.vocal_issue() {
            return Err(issue);
        }
        if self.track_changed() || self.profile_changed() {
            return Err("Сначала сохраните привязку и профиль.");
        }
        if self.target.is_none() {
            return Err("Сначала выберите игровое окно.");
        }
        let binding = self
            .binding
            .as_ref()
            .filter(|b| b.settings.enabled)
            .ok_or("Включите сохранённую акапеллу для этой композиции.")?;
        if binding.needs_relink() {
            return Err("После переноса выберите соответствующий аудиофайл через «Найти».");
        }
        self.profile.validate(&[])?;
        let route = self.profile.route()?;
        indicators::check_inventory(
            route.vocal(),
            self.profile.monitor.as_deref(),
            self.outputs.as_deref(),
        )?;
        if self.review.report.speed != 100 {
            return Err("Исполнение с вокалом требует исходного темпа 100%.");
        }
        Ok(())
    }

    pub(crate) fn readiness_hint(&self) -> &'static str {
        if self.window_close.waiting {
            "Ожидаем завершения сеанса перед закрытием."
        } else if self.live_active() {
            "Сеанс активен. Управляйте им в выбранном игровом окне."
        } else if let Some(message) = self.recovery_state.message() {
            message
        } else {
            self.readiness().err().unwrap_or(
                "Настройки готовы к проверке. Подготовьте сеанс, затем нажмите Старт в игре.",
            )
        }
    }

    pub(crate) fn midi_readiness(&self) -> Result<(), &'static str> {
        if self.window_close.waiting {
            return Err("Ожидаем завершения сеанса перед закрытием.");
        }
        if self.uncertain_cleanup {
            return Err("Очистка прошлого сеанса не подтверждена.");
        }
        if self.target.is_none() {
            return Err("Сначала выберите игровое окно.");
        }
        self.review.midi()?;
        self.midi_commands.validate(&self.mapping.preparation())?;
        Ok(())
    }

    pub(crate) fn midi_readiness_hint(&self) -> &'static str {
        if self.window_close.waiting {
            "Ожидаем завершения сеанса перед закрытием."
        } else if self.live_active() {
            "Завершите текущий сеанс."
        } else if let Some(message) = self.recovery_state.message() {
            message
        } else {
            self.midi_readiness().err().unwrap_or(
                if self.midi_commands.has_unsupported() {
                    "Без MP3 и микрофона. Ctrl с нотной клавишей в игре заменяется управлением мышью."
                } else {
                    "Без MP3 и микрофона. Сядьте самостоятельно, затем нажмите Старт на панели или назначенную клавишу."
                },
            )
        }
    }

    pub(crate) fn manual_readiness(&self) -> Result<(), &'static str> {
        if self.window_close.waiting {
            return Err("Ожидаем завершения сеанса перед закрытием.");
        }
        if self.uncertain_cleanup {
            return Err("Очистка прошлого сеанса не подтверждена.");
        }
        if self.target.is_none() {
            return Err("Сначала выберите игровое окно.");
        }
        if self.review.song.notes.is_empty() {
            return Err("В партии нет нот для ручной игры.");
        }
        // No vocal/profile/export admission: observing a dense manual
        // chord does not require a valid automatic-key timing plan.
        self.midi_commands.validate(&self.mapping.preparation())
    }

    pub(crate) fn manual_readiness_hint(&self) -> &'static str {
        if self.window_close.waiting {
            "Ожидаем завершения сеанса перед закрытием."
        } else if self.live_active() {
            "Завершите текущий сеанс."
        } else if let Some(message) = self.recovery_state.message() {
            message
        } else {
            self.manual_readiness().err().unwrap_or(
                "Играйте по подсказке сами. Без автоматических нот, MP3, микрофона и посадки.",
            )
        }
    }

    pub(crate) fn preflight_lines(&self) -> Option<[indicators::PreflightLine; 3]> {
        if self.page != Page::Live
            || self.live_active()
            || self.live_status.is_some()
            || self.midi_status.is_some()
            || self.manual_status.is_some()
        {
            return None;
        }
        let recovered = self.recovery_state.message().map_or(Ok(()), Err);
        Some(
            indicators::Preflight {
                access: self.vocal_access,
                binding: self.binding.as_ref(),
                track_changed: self.track_changed(),
                profile_changed: self.profile_changed(),
                profile: &self.profile,
                outputs: self.outputs.as_deref(),
                vocal_gate: recovered.and_then(|()| self.readiness()),
                midi_gate: recovered.and_then(|()| self.midi_readiness()),
                midi_start: self.midi_commands.label(0),
            }
            .lines(),
        )
    }

    pub(crate) fn has_target(&self) -> bool {
        self.target.is_some()
    }

    pub fn target_label(&self) -> String {
        self.target
            .as_ref()
            .map_or_else(|| "Выбрать игровое окно".into(), Selection::label)
    }

    pub(in crate::win) fn request_window_close(&mut self, ordinary: bool) -> bool {
        let work = self.has_work();
        let defer = self
            .window_close
            .request(work, ordinary, self.uncertain_cleanup);
        if work {
            self.guard_close();
        } else if defer {
            self.notice(
                "Очистка P09 не подтверждена. Обновление заблокировано; проверьте клавиши и звук.",
                true,
            );
        }
        defer
    }

    pub(in crate::win) fn take_window_close(&mut self) -> bool {
        let work = self.has_work();
        self.window_close.ready(work, self.uncertain_cleanup)
    }

    pub(in crate::win) fn guard_close(&mut self) -> bool {
        if let Some(job) = &self.manual_job {
            job.stop();
            self.notice(
                "Останавливаем ручную игру · ожидаем завершения наблюдения.",
                false,
            );
            return true;
        }
        if let Some(job) = &self.midi_job {
            job.stop();
            self.notice("Останавливаем MIDI · ожидаем освобождения клавиш.", false);
            return true;
        }
        if let Some(job) = &self.live_job {
            job.stop();
            self.notice(
                "Остановка выступления · ожидаем освобождения клавиш и звука.",
                false,
            );
            return true;
        }
        if let Some(job) = &self.preview {
            job.stop();
            self.notice("Останавливаем локальное прослушивание…", false);
            return true;
        }
        if let Some(job) = &self.job {
            job.stop.store(true, Ordering::Release);
            self.notice("Отменяем проверку…", false);
            return true;
        }
        false
    }

    fn select_target(&mut self, ci: bool) -> Result<(), String> {
        if ci {
            if !Self::fixture_picker(ci) {
                return Err("Реальные окна не выбираются в автоматическом тесте.".into());
            }
            let picker = picker::Picker::fixture_targets()?;
            self.focus = picker.focus(TARGET);
            self.picker = Some(picker);
            return Ok(());
        }
        self.worker(|_, _| Ok(ResultItem::Targets(selectable_windows())))?;
        self.notice("Ищем видимые игровые окна…", false);
        Ok(())
    }

    fn require_recovered(&mut self) -> Result<(), String> {
        self.recovery_state = recovery::status(&self.diagnostic_root);
        self.recovery_state
            .message()
            .map_or(Ok(()), |s| Err(s.into()))
    }

    fn recover_or_arm(&mut self, hwnd: Handle, ci: bool, route: StartRoute) -> Result<(), String> {
        self.recovery_state = recovery::status(&self.diagnostic_root);
        if self.recovery_state == RecoveryState::Interrupted {
            if ci || self.uncertain_cleanup {
                return Err("Подтверждение восстановления заблокировано в этом сеансе.".into());
            }
            // No automatic key-up: an old OS key state may belong to a
            // physically held user key. The user verifies it manually.
            let prompt = wide(
                "Предыдущий сеанс P09 завершился без подтверждения очистки. Закройте игру и другие экземпляры Pianino Studio, проверьте отпускание клавиш и отсутствие звука на виртуальном выходе. Подтвердить ручную проверку? Это не запускает выступление и не отправляет клавиши.",
            );
            let title = wide("P09 · Восстановление");
            // SAFETY: both strings live through the call. Default No.
            let approved =
                unsafe { MessageBoxW(hwnd, prompt.as_ptr(), title.as_ptr(), 0x124) } == 6;
            if approved {
                recovery::acknowledge(&self.diagnostic_root, true)?;
                self.recovery_state = recovery::status(&self.diagnostic_root);
                self.target = None;
                self.notice(
                    "Ручная проверка подтверждена. Выберите игровое окно заново.",
                    false,
                );
            }
            return Ok(());
        }
        self.require_recovered()?;
        match route {
            StartRoute::Vocal => self.arm(hwnd, ci),
            StartRoute::Automatic => self.arm_midi(hwnd, ci),
            StartRoute::Manual => self.arm_manual(hwnd, ci),
        }
    }

    fn arm(&mut self, hwnd: Handle, ci: bool) -> Result<(), String> {
        if ci || self.uncertain_cleanup {
            return Err(
                "Игровой старт заблокирован: тестовый режим или неподтверждённая очистка.".into(),
            );
        }
        self.readiness()?;
        let target = self
            .target
            .clone()
            .ok_or("Сначала выберите игровое окно.")?;
        let binding = self.binding.clone().ok_or("Включите акапеллу.")?;
        let prompt = format!(
            "Выбранное окно: {}\n\nПроверьте голосовую клавишу и виртуальный микрофон в игре. Подтвердите, что правила вашего сервера разрешают выбранный способ исполнения.\n\nПосле подготовки перейдите в это окно. Нажмите «Старт» на компактной панели в правом верхнем углу или используйте назначенную клавишу: {}. Для панели нужен доступный курсор и оконный либо безрамочный режим. Голос будет удержан до посадки и конца исполнения. Разрешить только этот сеанс?",
            target.label(),
            pianino_neon::acapella::profile::command_label(self.profile.commands.start),
        );
        // SAFETY: explicit user confirmation; default is No. No focus
        // switching or input takes place inside the dialog.
        let approved = unsafe {
            MessageBoxW(
                hwnd,
                wide(&prompt).as_ptr(),
                wide("P09 · Выступление").as_ptr(),
                0x124,
            )
        } == 6;
        if !approved {
            return Ok(());
        }
        let mut live_controls = controls::Strip::new(&target, self.mapping, self.profile.mode)?;
        let job = live::Job::start(live::Request {
            diagnostic_root: self.diagnostic_root.clone(),
            expected: self.song.ok_or(configuration::NO_LINK)?,
            binding,
            profile: self.profile.clone(),
            review: Arc::clone(&self.review),
            mapping: self.mapping,
            target,
            authorized: approved,
        })?;
        live_controls.attach(job.ui_handle());
        self.live_status = Some(job.snapshot());
        self.midi_status = None;
        self.manual_status = None;
        self.scan_display = None;
        self.live_controls = Some(live_controls);
        self.live_job = Some(job);
        self.notice("Подготавливаем MIDI, вокал и выбранные устройства…", false);
        Ok(())
    }

    fn arm_midi(&mut self, hwnd: Handle, ci: bool) -> Result<(), String> {
        if ci || self.busy() || self.uncertain_cleanup {
            return Err("Игровой MIDI-старт недоступен в тестовом или активном сеансе.".into());
        }
        self.require_recovered()?;
        self.midi_readiness()?;
        let target = self
            .target
            .clone()
            .ok_or("Сначала выберите игровое окно.")?;
        let prompt = format!(
            "Выбранное окно: {}\n\nПодтвердите, что правила сервера разрешают этот способ исполнения.\n\nПерейдите в окно, самостоятельно сядьте за пианино, затем нажмите {}. Pianino отправит только музыкальные ноты, без автоматической посадки, микрофона или MP3. Разрешить только этот сеанс?",
            target.label(),
            self.midi_commands.start_hint(),
        );
        // SAFETY: explicit confirmation, default No; no activation here.
        let approved = unsafe {
            MessageBoxW(
                hwnd,
                wide(&prompt).as_ptr(),
                wide("Игра · Только MIDI").as_ptr(),
                0x124,
            )
        } == 6;
        if !approved {
            return Ok(());
        }
        let mut live_controls = controls::Strip::new(
            &target,
            self.mapping,
            pianino_neon::acapella::profile::Mode::Automatic,
        )?;
        let job = notes::Job::start(notes::Request {
            diagnostic_root: self.diagnostic_root.clone(),
            review: Arc::clone(&self.review),
            layout: self.mapping.preparation(),
            target,
            commands: self.midi_commands,
            max_late_ms: configuration::midi_lateness(self.saved_profile.as_ref()),
            authorized: approved,
        })?;
        live_controls.attach_midi(job.ui_handle());
        self.live_status = None;
        self.manual_status = None;
        self.midi_status = Some(job.snapshot());
        self.live_controls = Some(live_controls);
        self.midi_job = Some(job);
        self.notice(
            "Готовим только MIDI, без микрофона и аудиоустройств.",
            false,
        );
        Ok(())
    }

    fn arm_manual(&mut self, hwnd: Handle, ci: bool) -> Result<(), String> {
        if ci || self.busy() || self.uncertain_cleanup {
            return Err("Ручной игровой старт недоступен в тестовом или активном сеансе.".into());
        }
        self.require_recovered()?;
        self.manual_readiness()?;
        let target = self
            .target
            .clone()
            .ok_or("Сначала выберите игровое окно.")?;
        let prompt = format!(
            "Выбранное окно: {}\n\nПодтвердите, что правила сервера разрешают этот способ исполнения.\n\nСядьте за пианино самостоятельно, затем нажмите {}. Играйте ноты своими клавишами: подсказка ждёт полного аккорда. Pianino не отправляет нажатия, не включает микрофон, MP3 или посадку. При потере фокуса сеанс остановится. Разрешить только этот сеанс?",
            target.label(),
            self.midi_commands.start_hint(),
        );
        // SAFETY: explicit observer-only consent, default No. No target
        // activation, keyboard read or playback starts in this dialog.
        let approved = unsafe {
            MessageBoxW(
                hwnd,
                wide(&prompt).as_ptr(),
                wide("Игра · Вручную без MP3").as_ptr(),
                0x124,
            )
        } == 6;
        if !approved {
            return Ok(());
        }
        let mut live_controls = controls::Strip::new(&target, self.mapping, Mode::Chords)?;
        let job = manual::Job::start(manual::Request {
            diagnostic_root: self.diagnostic_root.clone(),
            review: Arc::clone(&self.review),
            mapping: self.mapping,
            target,
            commands: self.midi_commands,
            authorized: approved,
        })?;
        live_controls.attach_manual(job.ui_handle());
        self.live_status = None;
        self.midi_status = None;
        self.manual_status = Some(job.snapshot());
        // A manual observer does not write a vocal-performance receipt.
        // Keep the previous file intact, but never offer it as this run.
        self.saved_receipt = false;
        self.live_controls = Some(live_controls);
        self.manual_job = Some(job);
        self.notice(
            "Готовим ручную подсказку · без автоматических нот, MP3 и микрофона.",
            false,
        );
        Ok(())
    }

    pub fn track_changed(&self) -> bool {
        self.vocal_access.binding_available() && self.binding != self.saved_binding
    }

    pub fn profile_changed(&self) -> bool {
        self.vocal_access.profile_available() && self.saved_profile.as_ref() != Some(&self.profile)
    }

    pub(crate) fn live_indicators(&self) -> [indicators::Cell; 5] {
        indicators::cells(
            self.profile.mode,
            self.live_status.as_ref(),
            self.live_job.is_some(),
            self.profile.vocal.as_deref(),
            self.profile.monitor.as_deref(),
            self.outputs.as_deref(),
        )
    }

    pub fn endpoint_label(&self, id: Option<&str>, monitor: bool) -> String {
        let Some(id) = id else {
            return if monitor {
                "Выключен"
            } else {
                "Не выбран"
            }
            .into();
        };
        match &self.outputs {
            None => "Сохранённый выход · обновите список".into(),
            Some(outputs) => outputs.iter().position(|(key, _)| key == id).map_or_else(
                || "Сохранённый выход недоступен".into(),
                |index| picker::endpoint_caption(outputs, index),
            ),
        }
    }

    fn notice(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.error = error;
        self.restore_settings_hint();
    }

    fn restore_settings_hint(&mut self) {
        // Keep actionable pending/recovery guidance through neutral edits,
        // saves and navigation. Errors and an owner's progress take priority.
        if self.page != Page::Settings || self.error || self.busy() {
            return;
        }
        if let Some(message) = self.recovery_state.message() {
            self.status = message.into();
            self.error = true;
        } else if let Some(issue) = self.vocal_access.vocal_issue() {
            self.status = issue.into();
            self.error = issue != configuration::NO_LINK;
        } else if self.binding.as_ref().is_some_and(Binding::needs_relink) {
            self.status = PENDING_HINT.into();
        }
    }

    fn show_settings(&mut self, focus: usize) {
        self.track_composing = false;
        self.track_view.reset_composition();
        self.page = Page::Settings;
        self.focus = if self.binding.as_ref().is_some_and(Binding::needs_relink) {
            RELOCATE
        } else {
            focus
        };
        self.notice("Настройки акапеллы.", false);
    }

    fn worker(
        &mut self,
        task: impl FnOnce(&AtomicBool, &ScanProgress) -> Result<ResultItem, OperationError>
        + Send
        + 'static,
    ) -> Result<(), String> {
        if self.busy() {
            return Err("Дождитесь проверки или нажмите Esc.".into());
        }
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::clone(&stop);
        let scan = Arc::new(ScanProgress::default());
        let observed = Arc::clone(&scan);
        let thread = thread::Builder::new()
            .name("p09-settings".into())
            .spawn(move || task(&cancelled, &observed))
            .map_err(|_| "Не удалось запустить проверку P09.")?;
        self.job = Some(Job {
            stop,
            scan,
            thread: Some(thread),
            tracks_origin: (self.page == Page::Tracks).then_some(self.focus),
        });
        self.scan_display = None;
        self.notice("Проверяем…", false);
        Ok(())
    }

    pub(super) fn poll(&mut self) -> bool {
        if let Some(job) = &self.manual_job {
            let finished = job.finished();
            let snapshot = job.snapshot();
            if let Some(controls) = &mut self.live_controls
                && let Err(error) = controls.sync_manual(&snapshot)
            {
                job.fail(error);
                self.status = error.into();
                self.error = true;
            }
            let changed = self.manual_status.as_ref() != Some(&snapshot);
            self.manual_status = Some(snapshot.clone());
            if finished {
                self.live_controls = None;
                let (state, result) = self
                    .manual_job
                    .take()
                    .expect("finished manual")
                    .finish_with_snapshot();
                self.recovery_state = recovery::status(&self.diagnostic_root);
                self.manual_status = Some(state.clone());
                if !state.cleanup_confirmed {
                    self.uncertain_cleanup = true;
                    self.notice(
                        "Завершение ручного сеанса не подтверждено. Перезапустите приложение.",
                        true,
                    );
                } else {
                    match result {
                        Ok(()) => self.notice(
                            if state.completed {
                                "Ручная партия завершена. Наблюдение остановлено."
                            } else {
                                "Ручная игра остановлена."
                            },
                            false,
                        ),
                        Err(error) => self.notice(error, true),
                    }
                }
                return true;
            }
            if changed {
                let text = match snapshot.phase {
                    manual::Phase::Preparing => "Готовим подсказку ручной партии.",
                    manual::Phase::AwaitingStart => {
                        "Сядьте самостоятельно. Старт — на панели или назначенной клавишей."
                    }
                    manual::Phase::Playing => {
                        "Играйте сами: подсказка в игре ждёт все ноты аккорда."
                    }
                    manual::Phase::Paused => {
                        "Ручная игра на паузе. Сыгранная часть аккорда сохранена."
                    }
                    manual::Phase::Seeking => "Выбираем аккорд на паузе.",
                    manual::Phase::Cleaning => "Завершаем наблюдение ручной игры.",
                    manual::Phase::Closed => "Ручной сеанс завершён.",
                };
                self.notice(
                    snapshot.error.as_deref().unwrap_or(text),
                    snapshot.error.is_some(),
                );
            }
            return changed;
        }
        if let Some(job) = &self.midi_job {
            let finished = job.finished();
            let snapshot = job.snapshot();
            if let Some(controls) = &mut self.live_controls
                && let Err(error) = controls.sync_midi(&snapshot)
            {
                job.fail(error);
                self.status = error.into();
                self.error = true;
            }
            let changed = self.midi_status.as_ref() != Some(&snapshot);
            self.midi_status = Some(snapshot.clone());
            if finished {
                self.live_controls = None;
                let job = self.midi_job.take().expect("finished MIDI");
                let (final_state, result) = job.finish_with_snapshot();
                self.recovery_state = recovery::status(&self.diagnostic_root);
                self.midi_status = Some(final_state.clone());
                if !final_state.cleanup_confirmed {
                    self.uncertain_cleanup = true;
                    self.notice("Очистка MIDI не подтверждена. Проверьте клавиши и перезапустите приложение.", true);
                } else {
                    match result {
                        Ok(()) => self.notice(
                            if final_state.completed {
                                "MIDI завершено. Все клавиши освобождены."
                            } else {
                                "MIDI остановлено. Клавиши освобождены."
                            },
                            false,
                        ),
                        Err(error) => self.notice(error, true),
                    }
                }
                return true;
            }
            if changed {
                let text = match snapshot.phase {
                    notes::Phase::Preparing => "Готовим музыкальную последовательность.",
                    notes::Phase::AwaitingStart => {
                        "Сядьте за пианино: Старт на панели или назначенная клавиша."
                    }
                    notes::Phase::Playing => "Воспроизведение MIDI · без микрофона.",
                    notes::Phase::Paused => "MIDI на паузе.",
                    notes::Phase::Seeking => "Перемотка MIDI без нажатий нот.",
                    notes::Phase::Cleaning => "Освобождаем клавиши.",
                    notes::Phase::Closed => "MIDI завершается.",
                };
                self.notice(
                    snapshot.error.as_deref().unwrap_or(text),
                    snapshot.error.is_some(),
                );
            }
            return changed;
        }
        if let Some(job) = &self.live_job {
            let snapshot = job.snapshot();
            if let Some(controls) = &mut self.live_controls
                && let Err(error) = controls.sync(&snapshot)
            {
                job.fail(error);
                self.status = error.into();
                self.error = true;
            }
            let scan = job.preparation_progress(&snapshot);
            let stopping = job.stopping();
            let changed = self.live_status.as_ref() != Some(&snapshot) || self.scan_display != scan;
            self.scan_display = scan;
            self.live_status = Some(snapshot.clone());
            if job.finished() {
                self.live_controls = None;
                self.scan_display = None;
                let job = self.live_job.take().expect("finished performance");
                let (snapshot, result) = job.finish_with_snapshot();
                self.saved_receipt = snapshot.receipt_saved == Some(true);
                self.live_status = Some(snapshot.clone());
                self.recovery_state = recovery::status(&self.diagnostic_root);
                if !snapshot.cleanup_confirmed {
                    self.uncertain_cleanup = true;
                    self.notice("Очистка не подтверждена. Новое выступление заблокировано. Проверьте клавиши и перезапустите приложение.", true);
                } else {
                    match result {
                        Ok(()) => self.notice(
                            if snapshot.completed {
                                "Выступление завершено. Клавиши и звук освобождены."
                            } else {
                                "Сеанс остановлен."
                            },
                            false,
                        ),
                        Err(error) => self.notice(error, true),
                    }
                }
                if snapshot.receipt_saved == Some(false) {
                    self.status.push_str(" · Отчёт P09 не сохранён.");
                    self.error = true;
                }
                return true;
            }
            if changed && (!stopping || snapshot.error.is_some()) {
                if let Some(scan) = scan {
                    self.notice(scan.label(), false);
                    return true;
                }
                let message = match snapshot.phase {
                    live::Phase::Preparing => "Подготовка MIDI, вокала и устройств.",
                    live::Phase::AwaitingStart => {
                        "Готово. Перейдите в выбранное окно: «Старт» на панели или назначенная клавиша."
                    }
                    live::Phase::Running(pianino_neon::acapella::launch::Stage::ManualReady) => {
                        "Голос удерживается. Сядьте за пианино: «Сел за пианино» на панели или клавиша старта."
                    }
                    live::Phase::Running(pianino_neon::acapella::launch::Stage::CleanupFailed) => {
                        "Очистка не подтверждена · повторяем Stop."
                    }
                    live::Phase::Running(_) => "Выступление · состояние и позиция ниже.",
                    live::Phase::Closed => "Сеанс завершает работу.",
                };
                self.notice(
                    snapshot.error.as_deref().unwrap_or(message),
                    snapshot.error.is_some(),
                );
            }
            return changed;
        }
        if let Some(job) = &self.preview {
            // Check completion before taking the last publication; if
            // the worker finishes during observation, join next tick.
            let finished = job.finished();
            let (status, report, prepared) = job.observe();
            let stopping = job.stopping();
            let received_report = report.is_some();
            let scan = if !finished && !stopping && !prepared && status.is_none() {
                job.scan_display()
            } else {
                None
            };
            let first_status = self.preview_status.is_none() && status.is_some();
            let mut changed = status != self.preview_status;
            self.preview_status = status;
            if let Some(report) = report
                && !stopping
                && self.binding.as_ref().is_some_and(|b| report.matches(b))
            {
                self.preview_cue = self.preview_cue.min(report.analysis().frames);
                self.report = Some(report);
                changed = true;
            }
            if let Some(scan) = scan {
                if self.scan_display != Some(scan) {
                    self.scan_display = Some(scan);
                    self.notice(scan.label(), false);
                    changed = true;
                }
            } else if !stopping && prepared {
                let was_scanning = self.scan_display.take().is_some();
                if was_scanning || received_report || first_status {
                    self.notice(
                        if status.is_some() {
                            "Локальное прослушивание · без игрового ввода и кабеля."
                        } else {
                            "Аудио проверено · открываем локальный выход."
                        },
                        false,
                    );
                    changed = true;
                }
            }
            if finished {
                self.scan_display = None;
                let job = self.preview.take().expect("finished preview");
                let test = job.is_test();
                let complete = status.is_some_and(|s| s.state == pianino_output::State::Finished);
                let (cleaned, result) = job.finish_with_cleanup();
                self.recovery_state = recovery::status(&self.diagnostic_root);
                if !cleaned {
                    self.uncertain_cleanup = true;
                    self.notice(
                        "Очистка аудиовыхода не подтверждена. Перезапустите приложение.",
                        true,
                    );
                } else {
                    match result {
                        Ok(()) => self.notice(
                            match (test, complete) {
                                (true, true) => "Тестовый PCM отправлен. Проверьте вход виртуального микрофона вручную.",
                                (true, false) => "Тест сигнала остановлен.",
                                (false, true) => "Предпрослушивание завершено.",
                                (false, false) => "Предпрослушивание остановлено.",
                            },
                            false,
                        ),
                        Err(error) => self.notice(error, true),
                    }
                }
                if test {
                    self.preview_status = None;
                } else {
                    self.preview_cue = if complete {
                        status.map_or(0, |s| s.duration)
                    } else {
                        0
                    };
                }
                return true;
            }
            return changed;
        }
        let Some(job) = &self.job else {
            return false;
        };
        if !job.thread.as_ref().is_some_and(JoinHandle::is_finished) {
            if !job.stop.load(Ordering::Acquire)
                && let Some(scan) = job.scan.display()
                && self.scan_display != Some(scan)
            {
                self.scan_display = Some(scan);
                self.notice(scan.label(), false);
                return true;
            }
            return false;
        }
        self.scan_display = None;
        let job = self.job.take().expect("finished worker");
        self.finish(job);
        true
    }

    fn finish(&mut self, mut job: Job) {
        // Only called for a completed worker. No wait on file hashing.
        let thread = job.thread.take().expect("completed worker");
        let result = thread
            .join()
            .unwrap_or_else(|_| Err("Проверка прервалась.".into()));
        let pending_picker = self.pending_picker.take();
        let tracks_origin = job.tracks_origin.filter(|_| self.page == Page::Tracks);
        // Escape prevents even an already completed success from replacing
        // the draft. It cannot reclassify a decoder, storage or endpoint
        // failure which the owned worker has already returned.
        if job.stop.load(Ordering::Acquire) {
            if let Some(focus) = tracks_origin {
                self.focus = focus;
            }
            let fault = match &result {
                Err(OperationError::Fault(error)) => Some(error.as_str()),
                Ok(item) => item.fault(),
                Err(OperationError::Cancelled) => None,
            };
            self.notice(
                fault.unwrap_or("Проверка отменена. Настройки не изменены."),
                fault.is_some(),
            );
            return;
        }
        match result {
            Ok(ResultItem::Attachment(binding, report)) => {
                self.binding = Some(binding);
                self.report = Some(report);
                self.preview_status = None;
                self.preview_cue = 0;
                if tracks_origin.is_some() {
                    self.show_settings(SAVE_TRACK);
                }
                let hint = if self.binding.as_ref().is_some_and(|b| b.settings.enabled) {
                    "Дорожка декодирована. Сохраните привязку."
                } else {
                    "Дорожка готова. Включите акапеллу и сохраните привязку."
                };
                self.notice(hint, false);
            }
            Ok(ResultItem::Relocated(binding, report)) => {
                self.binding = Some(binding);
                self.report = Some(report);
                self.preview_status = None;
                self.preview_cue = 0;
                if tracks_origin.is_some() {
                    self.show_settings(SAVE_TRACK);
                }
                self.notice(
                    "Исходная дорожка найдена по SHA-256. Сохраните новый путь.",
                    false,
                );
            }
            Ok(ResultItem::Catalog {
                catalog, details, ..
            }) => {
                let count = catalog.tracks.len();
                let skipped = catalog.skipped;
                let truncated = catalog.truncated;
                self.track_view.refresh(&catalog.tracks);
                self.catalog = catalog;
                self.track_details = details;
                self.track_links_first = 0;
                self.ui_owner = PANEL_OWNER.fetch_add(1, Ordering::Relaxed);
                self.notice(
                    format!(
                        "Дорожек: {count} · пропущено: {skipped}{}",
                        if truncated {
                            " · достигнут предел списка"
                        } else {
                            ""
                        }
                    ),
                    false,
                );
            }
            Ok(ResultItem::CatalogAnalysis(owner, source, result)) => {
                if owner == self.ui_owner
                    && self.page == Page::Tracks
                    && self
                        .selected_track_details()
                        .is_some_and(|row| row.matches(&source))
                {
                    let result = match result {
                        Ok(frames) => Ok(frames),
                        Err(OperationError::Fault(error)) => Err(error),
                        Err(OperationError::Cancelled) => {
                            self.notice("Проверка отменена. Настройки не изменены.", false);
                            return;
                        }
                    };
                    let message = result.as_ref().err().cloned();
                    self.track_details.record_analysis(&source, result);
                    if let Some(error) = message {
                        self.notice(error, true);
                    } else {
                        self.notice("Длительность выбранной дорожки рассчитана по PCM. Привязка не изменена.", false);
                    }
                }
            }
            Ok(ResultItem::Analysis(report)) => {
                self.preview_cue = self.preview_cue.min(report.analysis().frames);
                self.report = Some(report);
                self.notice("Звуковая волна и длительность рассчитаны по PCM.", false);
            }
            Ok(ResultItem::Outputs(Ok(outputs))) => {
                let count = outputs.len();
                let available = |id: &str| outputs.iter().any(|(key, _)| key == id);
                let missing = self
                    .profile
                    .vocal
                    .as_deref()
                    .is_some_and(|id| !available(id))
                    || self
                        .profile
                        .monitor
                        .as_deref()
                        .is_some_and(|id| !available(id));
                self.outputs = Some(outputs);
                self.notice(
                    if missing {
                        format!(
                            "Выходов: {count}. Сохранённое устройство недоступно. Выбор сохранён."
                        )
                    } else {
                        format!("Выходов: {count}. Проверьте основной выход и отдельный монитор.")
                    },
                    missing,
                );
                if let Some(kind) = pending_picker
                    && !self.window_close.waiting
                    && let Err(error) = self.open_picker(kind)
                {
                    self.notice(error, true);
                }
            }
            Ok(ResultItem::Outputs(Err(error))) => {
                self.outputs = None;
                self.notice(error, true);
            }
            Ok(ResultItem::Targets(Ok(rows))) => {
                if !self.window_close.waiting {
                    let empty = rows.is_empty();
                    if self
                        .target
                        .as_ref()
                        .is_some_and(|old| !rows.iter().any(|row| row.same_window(old)))
                    {
                        self.target = None;
                    }
                    match picker::Picker::targets(rows, self.target.as_ref()) {
                        Ok(picker) => {
                            self.focus = picker.focus(TARGET);
                            self.picker = Some(picker);
                            if empty {
                                self.notice(
                                    "Доступных игровых окон нет. Можно снять выбор или вернуться и обновить список.",
                                    false,
                                );
                            }
                        }
                        Err(error) => self.notice(error, true),
                    }
                }
            }
            Ok(ResultItem::Targets(Err(error))) => self.notice(error, true),
            Err(OperationError::Fault(error)) => self.notice(error, true),
            Err(OperationError::Cancelled) => {
                self.notice("Проверка отменена. Настройки не изменены.", false);
            }
        }
    }

    // Explicit CI-only inventory for a native selector test. No physical
    // endpoint is opened, and the ordinary arming guards remain active.
    fn fixture_picker(ci: bool) -> bool {
        ci && std::env::var_os("PIANINO_P09_EXPLICIT_PICKER").as_deref()
            == Some(std::ffi::OsStr::new("1"))
    }

    fn refresh_outputs(&mut self, ci: bool, next: Option<picker::Kind>) -> Result<(), String> {
        self.outputs = None;
        self.pending_picker = None;
        let fixture = Self::fixture_picker(ci);
        self.worker(move |_, _| {
            let outputs = if fixture {
                Ok((0..10)
                    .map(|i| (format!("ci-output-{i}"), format!("Fixture output {i}")))
                    .collect())
            } else {
                pianino_output::wasapi::Wasapi::active_endpoints()
            };
            Ok(ResultItem::Outputs(outputs))
        })?;
        self.pending_picker = next;
        self.notice("Получаем список аудиовыходов Windows…", false);
        Ok(())
    }

    fn open_picker(&mut self, kind: picker::Kind) -> Result<(), String> {
        let picker = picker::Picker::new(kind, &self.profile, self.outputs.as_deref())?;
        self.focus = picker.focus(kind.origin());
        self.picker = Some(picker);
        Ok(())
    }

    fn choose_output(&mut self, ci: bool, monitor: bool) -> Result<(), String> {
        let kind = if monitor {
            picker::Kind::Monitor
        } else {
            picker::Kind::Vocal
        };
        if self.outputs.is_none() {
            self.refresh_outputs(ci, Some(kind))
        } else {
            self.open_picker(kind)
        }
    }

    fn choose_voice(&mut self, ci: bool) -> Result<(), String> {
        if ci && !Self::fixture_picker(ci) {
            let choices = self.profile.voice_choices(&[]);
            if choices.is_empty() {
                return Err("Нет свободной голосовой клавиши.".into());
            }
            let selected = choices
                .iter()
                .position(|&key| key == self.profile.config.voice.physical());
            self.profile.set_voice(
                choices[selected.map_or(0, |i| (i + 1) % choices.len())],
                &[],
            )?;
            self.notice(
                "Назначьте эту же кнопку голосового чата в игре и сохраните профиль.",
                false,
            );
            Ok(())
        } else {
            self.open_picker(picker::Kind::Voice)
        }
    }

    fn choose_interaction(&mut self, ci: bool) -> Result<(), String> {
        if ci && !Self::fixture_picker(ci) {
            self.profile.cycle_interaction(&[])?;
            self.notice(
                "Сверьте клавишу взаимодействия в игре и сохраните профиль.",
                false,
            );
            Ok(())
        } else {
            self.open_picker(picker::Kind::Interaction)
        }
    }

    fn choose_command(&mut self, ci: bool, action: TransportAction) -> Result<(), String> {
        if ci && !Self::fixture_picker(ci) {
            self.profile.cycle_command(action, &[])?;
            self.notice(
                "«Нет» оставляет только кнопку на панели. Сохраните профиль.",
                false,
            );
            Ok(())
        } else {
            self.open_picker(picker::Kind::Transport(action))
        }
    }

    fn picker_command(&mut self, ci: bool, mut command: usize) {
        if command == 9 {
            self.tab(false);
            return;
        }
        if command == 13 {
            let Some(focus) = self.focused() else {
                return;
            };
            command = focus;
        }
        if command == BACK {
            command = picker::CANCEL;
        }
        let Some(picker) = &mut self.picker else {
            return;
        };
        if !picker.enabled(command) {
            return;
        }
        if picker.turn(command) {
            self.focus = picker.focus(0);
            return;
        }
        let kind = picker.kind;
        if command == picker::CANCEL {
            self.picker = None;
            self.focus = kind.origin();
            self.notice("Выбор отменён. Настройки не изменены.", false);
            return;
        }
        if kind == picker::Kind::Track {
            let result = picker.track_choice(command, &self.catalog.tracks);
            self.picker = None;
            self.focus = TRACK_CHOOSE;
            match result {
                Ok(index) => {
                    self.select_catalog_track(index);
                    self.notice(
                        "Дорожка выбрана. Нажмите «Привязать», чтобы проверить файл.",
                        false,
                    );
                }
                Err(error) => self.notice(error, true),
            }
            return;
        }
        if kind == picker::Kind::Target {
            let result = picker.target_choice(command, ci);
            self.picker = None;
            self.focus = TARGET;
            match result {
                Ok(target) => {
                    self.target = target;
                    self.notice(
                        if self.target.is_some() {
                            "Окно выбрано. Проверьте название на странице запуска."
                        } else {
                            "Выбор окна снят."
                        },
                        false,
                    );
                }
                Err(error) => self.notice(error, true),
            }
            return;
        }
        let result = picker.apply(command, &mut self.profile);
        self.picker = None;
        self.focus = kind.origin();
        match result {
            Ok(reset) => {
                let hint = match kind {
                    picker::Kind::Vocal | picker::Kind::Monitor if reset => {
                        "Выход изменён · поправка сброшена. Проверьте синхронизацию."
                    }
                    picker::Kind::Vocal | picker::Kind::Monitor => {
                        "Выход выбран. Нажмите «Тест выхода», затем сохраните профиль."
                    }
                    picker::Kind::Voice => {
                        "Назначьте эту же кнопку голосового чата в игре и сохраните профиль."
                    }
                    picker::Kind::Interaction => {
                        "Сверьте клавишу взаимодействия в игре и сохраните профиль."
                    }
                    picker::Kind::Transport(_) => {
                        "Сохраните профиль. «Нет» оставляет только кнопку панели."
                    }
                    picker::Kind::Target | picker::Kind::Track => {
                        unreachable!("catalog and target selection handled separately")
                    }
                };
                self.notice(hint, false);
            }
            Err(error) => self.notice(error, true),
        }
    }

    fn select_catalog_track(&mut self, index: usize) {
        if self.track_view.select(index, &self.catalog.tracks) {
            // A retained Bind button must never apply to a different track.
            self.ui_owner = PANEL_OWNER.fetch_add(1, Ordering::Relaxed);
            self.track_links_first = 0;
        }
        if let Err(error) = self.analyze_selected_track() {
            self.notice(error, true);
        }
    }

    fn settings(&mut self) -> Result<&mut Settings, String> {
        self.binding
            .as_mut()
            .map(|b| &mut b.settings)
            .ok_or_else(|| "Сначала выберите вокальную дорожку.".into())
    }

    fn export_report(&mut self, hwnd: Handle, ci: bool) -> Result<(), String> {
        if !self.controls().enabled(EXPORT_REPORT) {
            return Err("Завершите сеанс и дождитесь сохранения отчёта P09.".into());
        }
        let summary = receipt::load_summary(&self.diagnostic_root)?;
        let Some(path) = document::pick_p09_report(hwnd, ci)? else {
            return Ok(());
        };
        crate::bundle::create(&path, summary.as_bytes())?;
        self.notice("Отчёт P09 сохранён. Он содержит состояния и измерения без названий файлов, аудио и данных устройств.", false);
        Ok(())
    }

    fn action(&mut self, hwnd: Handle, ci: bool, command: usize) -> Result<(), String> {
        match command {
            ENTRY => self.show_settings(ATTACH),
            SHOW_CALIBRATION => {
                self.page = Page::Calibration;
                self.focus = CORRECTION_STEP;
                self.notice(
                    "Ручная настройка задержек. Голос включается за 1000 мс до взаимодействия.",
                    false,
                );
            }
            SHOW_LIVE => {
                self.page = Page::Live;
                self.focus = TARGET;
                self.saved_receipt = self.manual_status.is_none()
                    && receipt::load_summary(&self.diagnostic_root).is_ok();
                self.recovery_state = recovery::status(&self.diagnostic_root);
                self.notice(
                    self.recovery_state
                        .message()
                        .unwrap_or("Выберите окно игры и явный запуск: с вокалом, автоматический MIDI или вручную без MP3."),
                    self.recovery_state != RecoveryState::Ready,
                );
            }
            TARGET => self.select_target(ci)?,
            CABLE_TEST => {
                if ci {
                    return Err("Физический тест выхода заблокирован в CI.".into());
                }
                if self.busy() || self.uncertain_cleanup {
                    return Err("Сначала завершите текущую работу или очистку.".into());
                }
                self.require_recovered()?;
                let route = self.profile.route()?;
                let prompt = format!(
                    "Основной выход: {}\n\nБудет отправлен тихий тестовый тон 440 Гц длительностью 1 секунду только на выбранное устройство. Закройте голосовой чат или отключите передачу микрофона. Pianino не нажимает клавиши, не захватывает микрофон и не подтверждает слышимость. Выполнить тест?",
                    self.endpoint_label(Some(route.vocal()), false)
                );
                // SAFETY: both strings live through the call. Default No.
                let approved = unsafe {
                    MessageBoxW(
                        hwnd,
                        wide(&prompt).as_ptr(),
                        wide("P09 · Тест выхода").as_ptr(),
                        0x124,
                    )
                } == 6;
                if approved {
                    self.preview = Some(preview::Job::start_test(
                        route,
                        self.diagnostic_root.clone(),
                    )?);
                    self.preview_status = None;
                    self.notice(
                        "Тест основного выхода · без голосовой клавиши. Esc — стоп.",
                        false,
                    );
                }
            }
            PREVIEW => {
                if ci {
                    return Err("Физическое прослушивание заблокировано в CI.".into());
                }
                self.require_recovered()?;
                let binding = self.binding.clone().ok_or("Сначала выберите дорожку.")?;
                let route = self.profile.monitor_route()?;
                let initial = self
                    .preview_position()
                    .map(|(at, duration)| (if at == duration { 0 } else { at }, duration));
                let job = preview::Job::start(
                    binding,
                    route,
                    self.diagnostic_root.clone(),
                    initial,
                    self.report.clone(),
                )?;
                self.preview_cue = initial.map_or(0, |(at, _)| at);
                self.preview_status = None;
                self.preview = Some(job);
                self.scan_display = None;
                self.notice(
                    "Локальное прослушивание · без игрового ввода и кабеля.",
                    false,
                );
            }
            ATTACH | TRACK_ADD => {
                let Some(path) = document::pick_vocal(hwnd, ci)? else {
                    return Ok(());
                };
                let song = self.song.ok_or(configuration::NO_LINK)?;
                let settings = self
                    .binding
                    .as_ref()
                    .map_or_else(Settings::default, |b| b.settings);
                let pending = self.binding.clone().filter(Binding::needs_relink);
                self.worker(move |stop, scan| {
                    if let Some(binding) = pending {
                        let (binding, reader) =
                            Preparation::tracked(stop, scan).relocate_typed(binding, path)?;
                        return Ok(ResultItem::Relocated(binding, reader.verified_report()?));
                    }
                    let (binding, reader) =
                        Preparation::tracked(stop, scan).attach_typed(song, path, settings)?;
                    Ok(ResultItem::Attachment(binding, reader.verified_report()?))
                })?;
            }
            SHOW_TRACKS | TRACK_REFRESH => {
                self.page = Page::Tracks;
                self.track_composing = false;
                self.track_view.reset_composition();
                self.focus = if command == SHOW_TRACKS {
                    TRACK_SEARCH
                } else {
                    TRACK_REFRESH
                };
                self.ui_owner = PANEL_OWNER.fetch_add(1, Ordering::Relaxed);
                let root = self.diagnostic_root.clone();
                let view = self.track_view.as_ref().clone();
                self.worker(move |stop, scan| tracks::read_catalog(root, view, stop, scan))?;
            }
            TRACK_SEARCH => {
                self.focus = TRACK_SEARCH;
                self.track_view.select_all();
            }
            TRACK_PREV | TRACK_NEXT => {
                if let Some(index) = self.track_view.neighbour(command == TRACK_PREV) {
                    self.select_catalog_track(index);
                }
            }
            TRACK_CHOOSE => {
                let picker = picker::Picker::tracks(
                    &self.catalog.tracks,
                    self.track_view.rows(),
                    self.track_view.current(),
                )?;
                self.focus = picker.focus(TRACK_CHOOSE);
                self.picker = Some(picker);
            }
            TRACK_LINKS_PREV | TRACK_LINKS_NEXT => {
                self.turn_track_links(command == TRACK_LINKS_PREV);
            }
            TRACK_USE => {
                let selected = self
                    .track_view
                    .selected(&self.catalog.tracks)
                    .cloned()
                    .ok_or("Нет выбранной дорожки.")?;
                let song = self.song.ok_or(configuration::NO_LINK)?;
                let settings = self
                    .binding
                    .as_ref()
                    .map_or_else(Settings::default, |b| b.settings);
                let pending = self.binding.clone().filter(Binding::needs_relink);
                self.worker(move |stop, scan| {
                    if let Some(binding) = pending {
                        let (binding, reader) = Preparation::tracked(stop, scan)
                            .relocate_typed(binding, selected.path().to_path_buf())?;
                        return Ok(ResultItem::Relocated(binding, reader.verified_report()?));
                    }
                    let (binding, reader) =
                        Preparation::tracked(stop, scan).reuse_typed(&selected, song, settings)?;
                    Ok(ResultItem::Attachment(binding, reader.verified_report()?))
                })?;
            }
            RELOCATE => {
                let binding = self
                    .binding
                    .clone()
                    .ok_or("Нет сохранённой привязки для восстановления пути.")?;
                let Some(path) = document::pick_vocal(hwnd, ci)? else {
                    return Ok(());
                };
                self.worker(move |stop, scan| {
                    let (binding, reader) =
                        Preparation::tracked(stop, scan).relocate_typed(binding, path)?;
                    Ok(ResultItem::Relocated(binding, reader.verified_report()?))
                })?;
            }
            ANALYZE => {
                let binding = self.binding.clone().ok_or("Сначала выберите дорожку.")?;
                self.worker(move |stop, scan| {
                    let reader = Preparation::tracked(stop, scan).open_typed(binding)?;
                    Ok(ResultItem::Analysis(reader.verified_report()?))
                })?;
            }
            SEEK_BACK => self.cue_by(-5 * i64::from(pianino_preview::RATE)),
            SEEK_FORWARD => self.cue_by(5 * i64::from(pianino_preview::RATE)),
            PREVIEW_STOP => self.seek_vocal(0),
            REMOVE => self.request_binding_removal(),
            ENABLED => {
                let settings = self.settings()?;
                settings.enabled = !settings.enabled;
                let hint = if settings.enabled {
                    "Акапелла включена в черновике. Сохраните привязку."
                } else {
                    "Акапелла отключена в черновике. Сохраните привязку."
                };
                self.notice(hint, false);
            }
            VOLUME_DOWN | VOLUME_UP => {
                let settings = self.settings()?;
                settings.volume = if command == VOLUME_DOWN {
                    settings.volume.saturating_sub(5)
                } else {
                    settings.volume.saturating_add(5).min(100)
                };
            }
            CORRECTION_STEP => self.correction_step = self.correction_step.next(),
            CORRECTION_DOWN | CORRECTION_UP => {
                let step = self.correction_step.milliseconds();
                let delta = if command == CORRECTION_UP {
                    step
                } else {
                    -step
                };
                self.profile
                    .adjust_timing(TimingAdjustment::Correction(delta));
            }
            SEATING_DOWN | SEATING_UP => {
                let delta = if command == SEATING_UP { 50 } else { -50 };
                self.profile.adjust_timing(TimingAdjustment::Seating(delta));
            }
            LATE_DOWN | LATE_UP => {
                let delta = if command == LATE_UP { 1 } else { -1 };
                self.profile.adjust_timing(TimingAdjustment::Late(delta));
            }
            COMMAND_START | COMMAND_PAUSE | COMMAND_STOP => {
                let action = match command {
                    COMMAND_START => TransportAction::Start,
                    COMMAND_PAUSE => TransportAction::Pause,
                    _ => TransportAction::Stop,
                };
                self.choose_command(ci, action)?;
            }
            RESET_TIMING => {
                let defaults = Profile::default();
                self.profile.correction_ms = defaults.correction_ms;
                self.profile.config.seating_ms = defaults.config.seating_ms;
                self.profile.max_late_ms = defaults.max_late_ms;
                self.notice("Задержки сброшены в черновике. Сохраните профиль.", false);
            }
            OFFSET_STEP => self.offset_step = self.offset_step.next(),
            OFFSET_DOWN | OFFSET_UP => {
                let step = self.offset_step;
                let settings = self.settings()?;
                settings.offset_ms = step.adjust(settings.offset_ms, command == OFFSET_UP);
            }
            NORMALIZE => {
                let settings = self.settings()?;
                settings.normalize = !settings.normalize;
            }
            MODE | MODE_MANUAL | MODE_CHORDS => {
                self.profile.mode = mode_for_button(command).expect("explicit mode");
                self.notice(self.mode_hint(), false);
            }
            VOCAL => self.choose_output(ci, false)?,
            MONITOR => self.choose_output(ci, true)?,
            REFRESH => self.refresh_outputs(ci, None)?,
            VOICE => self.choose_voice(ci)?,
            INTERACTION => self.choose_interaction(ci)?,
            AUTO_E => {
                self.profile.config.automatic_interaction =
                    !self.profile.config.automatic_interaction
            }
            SAVE_TRACK => {
                if let Some(issue) = self.vocal_access.binding_issue {
                    return Err(issue.into());
                }
                match (&self.binding, &self.saved_binding) {
                    (Some(next), old) => self.bindings.save(next, old.as_ref())?,
                    (None, Some(old)) => self.bindings.remove(old)?,
                    (None, None) => {}
                }
                self.saved_binding.clone_from(&self.binding);
                self.notice("Привязка сохранена. Исходные файлы не изменены.", false);
            }
            SAVE_PROFILE => {
                if let Some(issue) = self.vocal_access.profile_issue {
                    return Err(issue.into());
                }
                self.profiles
                    .save(&self.profile, self.saved_profile.as_ref())?;
                self.saved_profile = Some(self.profile.clone());
                self.applied_mode = Some(self.profile.mode);
                self.notice(
                    "Профиль сохранён. Режим применится при возврате в Студию; запуск остаётся отдельным действием.",
                    false,
                );
            }
            _ => return Ok(()),
        }
        self.restore_settings_hint();
        Ok(())
    }

    /// True closes only this view after any changed drafts are resolved.
    pub(super) fn command(&mut self, hwnd: Handle, ci: bool, mut command: usize) -> bool {
        // While a real window close owns cancellation, no late UIA,
        // mouse or keyboard command may start or replace another job.
        if self.window_close.waiting {
            return false;
        }
        if self.removal_pending {
            self.removal_command(command);
            return false;
        }
        if self.exit_pending {
            return self.exit_command(hwnd, ci, command);
        }
        if self.picker.is_some() {
            self.picker_command(ci, command);
            return false;
        }
        if self.cable_test_active() {
            if matches!(command, BACK | CABLE_TEST) || command == 13 && self.focus == CABLE_TEST {
                self.guard_close();
            }
            return false;
        }
        if Page::from_command(command).is_some() {
            // A navigation command reuses this draft. Active owners keep
            // their page and Stop/cancel authority until they finish.
            if self.controls().navigation(command).is_some()
                && let Err(error) = self.action(hwnd, ci, command)
            {
                self.notice(error, true);
            }
            return false;
        }
        if command == 9 {
            self.tab(false);
            return false;
        }
        if command == 13 {
            let Some(key) = self.focused() else {
                return false;
            };
            command = key;
        }
        if !self.button_enabled(command) {
            return false;
        }
        if self.page == Page::Tracks {
            if !TRACK_FOCUS.contains(&command) {
                return false;
            }
            self.focus = command;
            if command == BACK {
                if let Some(job) = &self.job {
                    job.stop.store(true, Ordering::Release);
                    self.notice("Отмена проверки…", false);
                } else {
                    self.show_settings(SHOW_TRACKS);
                }
            } else if self.busy() {
                self.notice("Библиотека обновляется.", false);
            } else if let Err(error) = self.action(hwnd, ci, command) {
                self.notice(error, true);
            }
            return false;
        }
        // A pending target inventory on Live retains the same owner as
        // the settings worker. Back cancels it before any page navigation.
        if self.job.is_some() && self.page == Page::Live {
            if command == BACK {
                self.guard_close();
            }
            return false;
        }
        if self.page == Page::Calibration {
            if !CALIBRATION_FOCUS.contains(&command) {
                return false;
            }
            self.focus = command;
            if command == BACK {
                self.show_settings(SHOW_CALIBRATION);
            } else if let Err(error) = self.action(hwnd, ci, command) {
                self.notice(error, true);
            }
            return false;
        }
        if self.page == Page::Live {
            if !LIVE_FOCUS.contains(&command) {
                return false;
            }
            self.focus = command;
            if self.live_active() {
                if matches!(command, BACK | LIVE_STOP) {
                    self.guard_close();
                }
                return false;
            }
            if self.uncertain_cleanup && command != EXPORT_REPORT {
                return false;
            }
            let result = match command {
                BACK => {
                    self.show_settings(SHOW_LIVE);
                    Ok(())
                }
                TARGET => self.select_target(ci),
                ARM | ARM_MIDI | ARM_MANUAL => self.recover_or_arm(
                    hwnd,
                    ci,
                    StartRoute::from_command(command).expect("explicit launch command"),
                ),
                EXPORT_REPORT => self.export_report(hwnd, ci),
                _ => Ok(()),
            };
            if let Err(error) = result {
                self.notice(error, true);
            }
            return false;
        }
        if let Some(job) = &self.preview {
            match command {
                BACK | PREVIEW_STOP => {
                    job.stop();
                    self.notice("Останавливаем локальное прослушивание…", false);
                }
                PREVIEW => job.toggle_pause(),
                SEEK_BACK => job.seek_by(-5 * i64::from(pianino_preview::RATE)),
                SEEK_FORWARD => job.seek_by(5 * i64::from(pianino_preview::RATE)),
                _ => {}
            }
            if FOCUS.contains(&command) {
                self.focus = command;
            }
            return false;
        }
        if command == BACK {
            if self.guard_close() {
                return false;
            }
            return self.request_draft_exit();
        }
        if !FOCUS.contains(&command) {
            return false;
        }
        self.focus = command;
        if self.busy() {
            self.notice(
                "Проверка ещё выполняется. Esc отменяет проверку; черновик сохраняется.",
                false,
            );
            return false;
        }
        self.error = false;
        if let Err(error) = self.action(hwnd, ci, command) {
            self.notice(error, true);
        }
        false
    }
}

#[cfg(test)]
mod control_tests {
    use super::*;

    #[test]
    fn explicit_mode_buttons_are_distinct_and_do_not_cycle() {
        let modes = [Mode::Automatic, Mode::Continuous, Mode::Chords];
        let keys = [MODE, MODE_MANUAL, MODE_CHORDS];
        for (key, mode) in keys.into_iter().zip(modes) {
            assert_eq!(mode_for_button(key), Some(mode));
            assert!(mode_button_label(key, mode).starts_with('✓'));
            assert_eq!(mode_for_button(key), Some(mode));
        }
        assert_eq!(mode_for_button(BACK), None);
    }

    #[test]
    fn ordinary_window_close_waits_for_join_and_continues_exactly_once() {
        let mut close = WindowClose::default();
        assert!(!close.ready(false, false));
        assert!(!close.request(false, true, false));
        assert!(close.request(true, true, false));
        assert!(close.waiting);
        for _ in 0..3 {
            assert!(!close.ready(true, false));
            assert!(close.request(true, true, false));
        }
        // A stopped worker is still owned until the UI joins it.
        assert!(!close.ready(true, true));
        assert!(close.ready(false, false));
        assert!(!close.ready(false, false));
        assert!(!close.waiting);
    }

    #[test]
    fn updater_close_never_becomes_ordinary_exit_and_uncertain_cleanup_blocks_it() {
        let mut close = WindowClose::default();
        assert!(close.request(true, false, false));
        assert!(!close.waiting);
        assert!(!close.ready(false, false));
        assert!(close.request(true, true, false));
        assert!(close.request(true, false, false));
        assert!(!close.ready(false, false));
        assert!(close.request(true, true, false));
        assert!(!close.ready(false, true));
        assert!(!close.waiting);
        assert!(close.request(false, false, true));
        assert!(!close.ready(false, true));
        // Explicit ordinary restart remains possible after the user has
        // seen the terminal failure; do not silently restart or apply.
        assert!(!close.request(false, true, true));
    }

    #[test]
    fn controls_match_session_ownership_and_skip_unavailable_actions() {
        let mut c = Controls {
            page: Page::Settings,
            mode: ControlMode::Idle,
            track: false,
            cue: false,
            tracks: 0,
            saved_receipt: false,
            access: Access::default(),
            recovery_attention: false,
        };
        assert_eq!(c.next(ATTACH, false), Some(SHOW_TRACKS));
        assert_eq!(c.next(ATTACH, true), Some(BACK));
        assert!(!c.enabled(ENABLED));
        assert!(!c.enabled(PREVIEW));
        assert!(c.enabled(VOICE));
        assert!(c.enabled(COMMAND_START));
        assert!(c.enabled(TARGET));
        c.track = true;
        c.cue = true;
        assert_eq!(c.next(ATTACH, false), Some(RELOCATE));
        assert!(c.enabled(PREVIEW));
        assert!(c.enabled(SEEK_FORWARD));
        c.mode = ControlMode::Checking;
        assert_eq!(c.focus(ATTACH), Some(BACK));
        assert_eq!(c.next(BACK, false), Some(BACK));
        assert_eq!(c.next(BACK, true), Some(BACK));
        c.mode = ControlMode::Preview;
        assert!(c.enabled(PREVIEW));
        assert!(c.enabled(PREVIEW_STOP));
        assert!(c.enabled(SEEK_BACK));
        assert!(!c.enabled(SAVE_TRACK));
        assert!(!c.enabled(VOICE));
        assert!(!c.enabled(COMMAND_START));
        assert!(!c.enabled(TARGET));
        c.mode = ControlMode::PreviewStopping;
        assert!(!c.enabled(PREVIEW));
        assert!(!c.enabled(SEEK_BACK));
        c.mode = ControlMode::Closing;
        for key in FOCUS {
            assert!(!c.enabled(*key));
        }
        assert_eq!(c.focus(BACK), None);
        c.mode = ControlMode::Locked;
        assert_eq!(c.focus(BACK), None);
        c.mode = ControlMode::Idle;
        c.page = Page::Tracks;
        assert!(!c.enabled(TRACK_USE));
        assert!(!c.enabled(TRACK_CHOOSE));
        c.tracks = 1;
        assert!(c.enabled(TRACK_USE));
        assert!(c.enabled(TRACK_CHOOSE));
        assert!(!c.enabled(TRACK_NEXT));
        c.tracks = 2;
        assert!(c.enabled(TRACK_NEXT));
        c.mode = ControlMode::Checking;
        assert_eq!(c.focus(TRACK_USE), Some(BACK));
        c.page = Page::Live;
        c.mode = ControlMode::Live;
        c.saved_receipt = true;
        assert!(!c.enabled(EXPORT_REPORT));
        assert!(!c.enabled(ARM));
        assert!(!c.enabled(ARM_MIDI));
        assert!(!c.enabled(ARM_MANUAL));
        assert!(c.enabled(LIVE_STOP));
        c.mode = ControlMode::Locked;
        assert!(c.enabled(EXPORT_REPORT));
        assert_eq!(c.focus(ARM), Some(EXPORT_REPORT));
        assert!(!c.enabled(ARM));
        assert!(!c.enabled(TARGET));
        assert!(!c.enabled(BACK));
        c.mode = ControlMode::Idle;
        assert!(c.enabled(EXPORT_REPORT));
        assert!(c.enabled(ARM_MIDI));
        assert!(c.enabled(ARM_MANUAL));
        assert_eq!(c.next(ARM_MIDI, false), Some(ARM_MANUAL));
        assert_eq!(c.next(ARM_MANUAL, true), Some(ARM_MIDI));
        c.page = Page::Calibration;
        c.mode = ControlMode::CableTest;
        assert!(c.enabled(CABLE_TEST));
        assert!(!c.enabled(SAVE_PROFILE));
    }

    #[test]
    fn unreadable_vocal_records_cannot_block_midi_or_authorize_a_vocal_save() {
        let mut controls = Controls {
            page: Page::Settings,
            mode: ControlMode::Idle,
            track: false,
            cue: false,
            tracks: 0,
            saved_receipt: false,
            access: Access {
                profile_issue: Some("damaged profile"),
                binding_issue: Some(configuration::NO_LINK),
            },
            recovery_attention: false,
        };
        for key in [
            ATTACH,
            SHOW_TRACKS,
            SAVE_TRACK,
            SAVE_PROFILE,
            MODE,
            MODE_MANUAL,
            MODE_CHORDS,
            VOICE,
            PREVIEW,
            SHOW_CALIBRATION,
        ] {
            assert!(
                !controls.enabled(key),
                "unexpected vocal authority for {key}"
            );
        }
        assert!(controls.enabled(SHOW_LIVE));
        assert!(controls.enabled(TARGET));
        assert_eq!(controls.navigation(SHOW_CALIBRATION), None);
        assert_eq!(controls.navigation(SHOW_LIVE), Some(Page::Live));
        controls.page = Page::Live;
        assert!(!controls.enabled(ARM));
        assert!(controls.enabled(ARM_MIDI));
        assert!(controls.enabled(ARM_MANUAL));
        controls.recovery_attention = true;
        assert!(controls.enabled(ARM)); // recovery only, no vocal admission
        assert!(controls.enabled(ARM_MIDI));
        assert!(controls.enabled(ARM_MANUAL));
        controls.mode = ControlMode::Locked;
        assert!(!controls.enabled(ARM));
        assert!(!controls.enabled(ARM_MIDI));
        assert!(!controls.enabled(ARM_MANUAL));
    }

    #[test]
    fn navigation_commands_only_change_pages_when_no_work_owns_the_panel() {
        let mut controls = Controls {
            page: Page::Settings,
            mode: ControlMode::Idle,
            track: false,
            cue: false,
            tracks: 0,
            saved_receipt: false,
            access: Access::default(),
            recovery_attention: false,
        };
        for page in [Page::Settings, Page::Calibration, Page::Live, Page::Tracks] {
            controls.page = page;
            for (command, destination) in [
                (ENTRY, Page::Settings),
                (SHOW_CALIBRATION, Page::Calibration),
                (SHOW_LIVE, Page::Live),
            ] {
                controls.mode = ControlMode::Idle;
                assert_eq!(controls.navigation(command), Some(destination));
                for mode in [
                    ControlMode::Checking,
                    ControlMode::Preview,
                    ControlMode::PreviewStopping,
                    ControlMode::CableTest,
                    ControlMode::Live,
                    ControlMode::Closing,
                    ControlMode::Locked,
                ] {
                    controls.mode = mode;
                    assert_eq!(controls.navigation(command), None);
                }
            }
        }
        controls.mode = ControlMode::Idle;
        for command in [
            ARM,
            LIVE_STOP,
            CABLE_TEST,
            PREVIEW,
            SAVE_PROFILE,
            EXPORT_REPORT,
        ] {
            assert_eq!(controls.navigation(command), None);
        }
    }
}
