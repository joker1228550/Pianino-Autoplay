//! Session-scoped Windows non-injected piano input for a future Game Assist
//! owner. This is an observation boundary, not hardware authentication, a
//! scorer, or permission to start a live game. The Chords polling route is
//! deliberately independent of this source.
//!
//! A consumer must process each returned batch before advancing its musical
//! clock beyond that batch's watermark. Capture time uses the caller's common
//! `Instant` origin; it is not the timestamp of eventual UI/worker delivery.
//! Pause, seek and lost focus require a new capture epoch and a fresh baseline.
//! Any non-injected Ctrl/Alt/Win event closes the epoch before another batch can
//! be published; releasing a command modifier does not silently resume it.
//! Its optional program gate publishes possible ownership before sending;
//! callback collisions are checked before a human event enters this source.

#[cfg(any(windows, test))]
mod capture;
#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
pub use capture::StopHandle;

pub const QUEUE_CAPACITY: usize = 256;

/// Both the owning session and this particular observation lifetime must
/// match. A Stop handle or queued batch from an earlier epoch cannot operate
/// a newly opened source, including a source opened after pause or seek.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    session: u64,
    epoch: u64,
}

impl Token {
    pub fn session(self) -> u64 {
        self.session
    }
    pub fn epoch(self) -> u64 {
        self.epoch
    }
    #[cfg(test)]
    pub(crate) fn fixture(session: u64, epoch: u64) -> Self {
        Self { session, epoch }
    }
}

/// A fresh Windows event which passed the LLKHF_INJECTED and
/// LLKHF_LOWER_IL_INJECTED filters. No public constructor can turn polling
/// state or a program edge into this type. This does not prove a particular
/// physical device, and the future owner still decides scoring eligibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapturedEdge {
    token: Token,
    sequence: u64,
    at_ns: u64,
    code: u8,
    down: bool,
    pitch: Option<u8>,
    alt_context: bool,
}

impl CapturedEdge {
    #[cfg(test)]
    pub(crate) fn fixture(
        token: Token,
        sequence: u64,
        at_ns: u64,
        pitch: Option<u8>,
        down: bool,
    ) -> Self {
        Self {
            token,
            sequence,
            at_ns,
            code: if pitch.is_some() { 30 } else { 0x2a },
            down,
            pitch,
            alt_context: false,
        }
    }

    pub fn token(self) -> Token {
        self.token
    }
    pub fn sequence(self) -> u64 {
        self.sequence
    }
    pub fn at_ns(self) -> u64 {
        self.at_ns
    }
    pub fn code(self) -> u8 {
        self.code
    }
    pub fn down(self) -> bool {
        self.down
    }
    /// Releases keep the pitch resolved at the original non-injected Down,
    /// even if either Shift was released first. Shift itself has no pitch.
    pub fn pitch(self) -> Option<u8> {
        self.pitch
    }
    pub fn alt_context(self) -> bool {
        self.alt_context
    }
    /// Necessary, not sufficient, for scoring: the owner must also validate
    /// its active epoch, transport phase and clock. Command modifiers
    /// terminate the source at capture time; Alt context is also rejected.
    pub fn note_attack(self) -> Option<u8> {
        (self.down && !self.alt_context)
            .then_some(self.pitch)
            .flatten()
    }
}

/// The sole producer has published every accepted event earlier than this
/// time. Future callbacks cannot introduce a smaller capture timestamp.
/// Equal timestamps remain legal; the rhythm engine accepts nondecreasing
/// time. The watermark never authorizes `advance(Instant::now())` instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Watermark {
    token: Token,
    through_ns: u64,
}

impl Watermark {
    #[cfg(test)]
    pub(crate) fn fixture(token: Token, through_ns: u64) -> Self {
        Self { token, through_ns }
    }

    pub fn token(self) -> Token {
        self.token
    }
    pub fn through_ns(self) -> u64 {
        self.through_ns
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum InputError {
    Stopped = 1,
    FocusLost,
    Overflow,
    ClockReversed,
    ObserverUnavailable,
    InvalidEvent,
    StaleToken,
    InvalidMapping,
    InvalidSession,
    CommandModifier,
    ProgramCollision,
    ProgramDelivery,
}

impl InputError {
    pub(crate) fn invalidates_capture(self) -> bool {
        matches!(
            self,
            Self::FocusLost
                | Self::ObserverUnavailable
                | Self::ClockReversed
                | Self::InvalidEvent
                | Self::Overflow
        )
    }

    pub(crate) fn stored_status(value: u8) -> Result<(), Self> {
        match value {
            0 => Ok(()),
            1 => Err(Self::Stopped),
            2 => Err(Self::FocusLost),
            3 => Err(Self::Overflow),
            4 => Err(Self::ClockReversed),
            6 => Err(Self::InvalidEvent),
            10 => Err(Self::CommandModifier),
            11 => Err(Self::ProgramCollision),
            12 => Err(Self::ProgramDelivery),
            _ => Err(Self::ObserverUnavailable),
        }
    }
}

impl std::fmt::Display for InputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Stopped => "Наблюдение за игровыми клавишами остановлено.",
            Self::FocusLost => "Выбранное игровое окно потеряло фокус или было заменено.",
            Self::Overflow => "Очередь игровых нажатий переполнена; требуется новый запуск.",
            Self::ClockReversed => "Нарушена последовательность времени игровых нажатий.",
            Self::ObserverUnavailable => "Наблюдение за игровым вводом недоступно.",
            Self::InvalidEvent => "Нарушена последовательность игровых нажатий.",
            Self::StaleToken => "Наблюдение относится к другой сессии или её прежнему этапу.",
            Self::InvalidMapping => "Нужна однозначная физическая раскладка игрового пианино.",
            Self::InvalidSession => "Нужна действующая сессия игрового исполнения.",
            Self::CommandModifier => {
                "Нажата командная клавиша Ctrl, Alt или Win; требуется новый запуск."
            }
            Self::ProgramCollision => {
                "Наблюдаемая клавиатура пересеклась с программным сопровождением."
            }
            Self::ProgramDelivery => "Программное событие не получило точного подтверждения.",
        })
    }
}

impl std::error::Error for InputError {}

#[cfg(test)]
mod tests;
