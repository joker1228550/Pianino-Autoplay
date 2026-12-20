//! User update choices and observations from the inherited owner channel.
//!
//! A preference expresses intent. It cannot supply publisher trust, a source
//! URL, an installation owner or permission to fetch, stage or execute a file.
//! All requests are decisions only; this module performs no background work.

#[path = "updates/preferences.rs"]
mod preferences;

pub use preferences::{SETTINGS_FILE, Snapshot, Store, StoreError};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Mode {
    Automatic = 0,
    #[default]
    NotifyOnly = 1,
    Off = 2,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::NotifyOnly, Self::Off];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Загружать автоматически",
            Self::NotifyOnly => "Только уведомлять",
            Self::Off => "Не проверять",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Automatic => {
                "При настроенном канале загружать обновления в фоне и устанавливать проверенный пакет при следующем запуске."
            }
            Self::NotifyOnly => {
                "При настроенном канале сообщать о новой версии. Загрузку и установку запускать вручную."
            }
            Self::Off => "Не проверять в фоне. Ручная проверка остаётся доступна.",
        }
    }

    /// The requested future policy; channel availability is checked separately.
    pub const fn automatic_policy(self) -> AutomaticPolicy {
        match self {
            Self::Automatic => AutomaticPolicy::DownloadForNextLaunch,
            Self::NotifyOnly => AutomaticPolicy::Notify,
            Self::Off => AutomaticPolicy::Disabled,
        }
    }

    const fn from_byte(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Automatic),
            1 => Some(Self::NotifyOnly),
            2 => Some(Self::Off),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomaticPolicy {
    DownloadForNextLaunch,
    Notify,
    Disabled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Automatic,
    Manual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Unconfigured,
    /// Supplied only after launch-bound capability negotiation with Setup.
    Inherited,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Idle,
    Busy,
}

/// Observation supplied by the inherited owner bridge, never an executable path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OwnerState {
    #[default]
    Absent,
    Unavailable,
    Busy,
    /// The exact owner has completed the launch-bound handshake. A prepared
    /// offer is only a capability; applying it still requires a new handoff.
    Attached {
        prepared: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    ChannelUnconfigured,
    Busy,
    OwnerAbsent,
    ManagerUnavailable,
}

impl Reason {
    pub const fn message(self) -> &'static str {
        match self {
            Self::ChannelUnconfigured => {
                "Канал обновлений не настроен. Проверка и получение обновлений недоступны."
            }
            Self::Busy => {
                "Сейчас выполняется другая операция. Повторите действие после её завершения."
            }
            Self::OwnerAbsent => "Мастер установки для этого запуска Studio не определён.",
            Self::ManagerUnavailable => "Связанный мастер обновлений сейчас недоступен.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagerStatus {
    Available { prepared: bool },
    Blocked(Reason),
}

impl ManagerStatus {
    pub const fn message(self) -> &'static str {
        match self {
            Self::Available { prepared: false } => {
                "Связанный мастер установки доступен. Проверенное обновление пока не подготовлено."
            }
            Self::Available { prepared: true } => {
                "Обновление проверено. Для установки нажмите «Перезапустить и обновить»."
            }
            Self::Blocked(reason) => reason.message(),
        }
    }

    pub const fn can_show(self) -> bool {
        matches!(self, Self::Available { .. })
    }

    pub const fn can_restart(self) -> bool {
        matches!(self, Self::Available { prepared: true })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckDecision {
    /// Automatic checks are disabled by the user's mode. No check took place.
    NotScheduled,
    /// No check took place and no later work has been queued.
    Blocked(Reason),
    /// The native adapter may queue a bounded request to the negotiated owner.
    RequestOwner,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    mode: Mode,
    activity: Activity,
    owner: OwnerState,
    channel: Channel,
}

impl Default for Model {
    fn default() -> Self {
        Self::new(Mode::default())
    }
}

impl Model {
    pub const fn new(mode: Mode) -> Self {
        Self {
            mode,
            activity: Activity::Idle,
            owner: OwnerState::Absent,
            channel: Channel::Unconfigured,
        }
    }

    pub const fn mode(&self) -> Mode {
        self.mode
    }

    pub const fn channel(&self) -> Channel {
        self.channel
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }

    pub fn set_channel(&mut self, channel: Channel) {
        self.channel = channel;
    }

    /// Activity must cover all owning operations, including pending writes;
    /// it is not just the playback state used for quiet notifications.
    pub fn set_context(&mut self, activity: Activity, owner: OwnerState) {
        self.activity = activity;
        self.owner = owner;
    }

    pub const fn check_request(&self, trigger: Trigger) -> CheckDecision {
        if matches!(trigger, Trigger::Automatic)
            && matches!(self.mode().automatic_policy(), AutomaticPolicy::Disabled)
        {
            CheckDecision::NotScheduled
        } else {
            // Manual requests remain meaningful even in Off mode. Without a
            // configured channel they report the actual reason, never success.
            match self.channel() {
                Channel::Unconfigured => CheckDecision::Blocked(Reason::ChannelUnconfigured),
                Channel::Inherited => match self.manager_status() {
                    ManagerStatus::Available { .. } => CheckDecision::RequestOwner,
                    ManagerStatus::Blocked(reason) => CheckDecision::Blocked(reason),
                },
            }
        }
    }

    /// UI availability only. Requests still go through the exact owner bridge;
    /// this model never launches an executable or authorizes a package itself.
    pub const fn manager_status(&self) -> ManagerStatus {
        if matches!(self.activity, Activity::Busy) || matches!(self.owner, OwnerState::Busy) {
            ManagerStatus::Blocked(Reason::Busy)
        } else {
            match self.owner {
                OwnerState::Absent => ManagerStatus::Blocked(Reason::OwnerAbsent),
                OwnerState::Unavailable => ManagerStatus::Blocked(Reason::ManagerUnavailable),
                OwnerState::Busy => ManagerStatus::Blocked(Reason::Busy),
                OwnerState::Attached { prepared } => ManagerStatus::Available { prepared },
            }
        }
    }
}

#[cfg(test)]
#[path = "updates/tests.rs"]
mod tests;
