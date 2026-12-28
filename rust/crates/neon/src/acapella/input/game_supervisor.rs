//! Game-only independent input owner. Preparation retains an exact target;
//! explicit ARM starts one child-owned observer, collision gate and typed
//! writer. This module never delegates to the P9I2 boolean protocol.
//!
//! G9H1 clocks are relative to the child's observer origin. Receiving a
//! timestamp does not establish an offset to the parent's Instant. Capture
//! transport has distinct sealed types and cannot create native capture
//! provenance. No Studio action enables this owner yet.

use pianino_assist::majestic::{Key, Layout};

#[cfg_attr(not(windows), allow(dead_code))]
pub mod capture;
pub use protocol::{ObservedFailure, ObservedFinal, ObservedReady, TargetIdentity, TerminalCause};
#[cfg_attr(not(windows), allow(dead_code))]
mod channel;
#[cfg(windows)]
mod hello;
#[cfg(any(windows, test))]
pub(crate) mod owner;
pub mod performance;
#[cfg_attr(not(windows), allow(dead_code))]
mod protocol;
#[cfg(windows)]
mod runtime;
#[cfg(windows)]
mod worker;

#[cfg(windows)]
pub use runtime::{Armed, CancelHandle, Prepared, StartFailure, prepare};

/// Unique within this launcher; authority also requires its exact retained
/// child and private pipe. Numeric generations are not persistent or global
/// identities and must never be used to reopen a process by PID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaunchGeneration(u64);

impl LaunchGeneration {
    pub fn id(self) -> u64 {
        self.0
    }

    fn checked(value: u64) -> Result<Self, Error> {
        (value != 0).then_some(Self(value)).ok_or(Error::Identity)
    }

    #[cfg(windows)]
    fn fresh() -> Result<Self, Error> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
            value.checked_add(1)
        })
        .map(Self)
        .map_err(|_| Error::Identity)
    }

    #[cfg(test)]
    pub(crate) fn fixture(value: u64) -> Self {
        Self::checked(value).expect("nonzero fixture generation")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Frame,
    Identity,
    Mapping,
    Phase,
    Sequence,
    Clock,
    Capture,
    Capacity,
    Disconnected,
    Timeout,
    Cancelled,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Frame => "Неверное сообщение игрового владельца.",
            Self::Identity => "Сообщение относится к другому игровому владельцу.",
            Self::Mapping => "Физическая раскладка игрового владельца не совпадает.",
            Self::Phase => "Игровой владелец не находится в требуемой фазе.",
            Self::Sequence => "Нарушена последовательность сообщений игрового владельца.",
            Self::Clock => "Нарушена последовательность времени игрового ввода.",
            Self::Capture => "Пакет игрового ввода не прошёл проверку.",
            Self::Capacity => "Ограниченная очередь игрового владельца переполнена.",
            Self::Disconnected => "Связь с игровым владельцем прервана; доставка неизвестна.",
            Self::Timeout => "Игровой владелец не подтвердил операцию вовремя.",
            Self::Cancelled => "Игровой владелец остановлен.",
        })
    }
}

impl std::error::Error for Error {}

/// Immutable exact mapping, including every unmapped pitch. A code is a
/// physical US piano scan, never a fingering ordinal or virtual-key number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping([u8; 256]);

impl Mapping {
    pub fn new(layout: &Layout) -> Result<Self, Error> {
        let mut bytes = [0; 256];
        for (pitch, key) in layout.iter().enumerate() {
            if let Some(key) = key {
                if !piano_scan(key.code) {
                    return Err(Error::Mapping);
                }
                bytes[pitch * 2] = key.code;
                bytes[pitch * 2 + 1] = u8::from(key.shift);
            }
        }
        Self::decode(&bytes)
    }

    fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let bytes: [u8; 256] = bytes.try_into().map_err(|_| Error::Mapping)?;
        let mut seen = [[false; 64]; 2];
        let mut nonempty = false;
        for pair in bytes.chunks_exact(2) {
            if pair[0] == 0 && pair[1] == 0 {
                continue;
            }
            if !piano_scan(pair[0]) || pair[1] > 1 {
                return Err(Error::Mapping);
            }
            let previous = &mut seen[usize::from(pair[1])][usize::from(pair[0])];
            if *previous {
                return Err(Error::Mapping);
            }
            *previous = true;
            nonempty = true;
        }
        if !nonempty {
            return Err(Error::Mapping);
        }
        Ok(Self(bytes))
    }

    pub fn layout(&self) -> Layout {
        std::array::from_fn(|pitch| {
            (self.0[pitch * 2] != 0).then_some(Key {
                code: self.0[pitch * 2],
                shift: self.0[pitch * 2 + 1] == 1,
            })
        })
    }

    fn contains(&self, code: u8, pitch: Option<u8>) -> bool {
        if matches!(code, 42 | 54) {
            return pitch.is_none();
        }
        piano_scan(code)
            && match pitch {
                Some(pitch) => pitch < 128 && self.0[usize::from(pitch) * 2] == code,
                None => self.0.chunks_exact(2).any(|pair| pair[0] == code),
            }
    }
}

const fn piano_scan(code: u8) -> bool {
    matches!(code, 2..=11 | 16..=25 | 30..=38 | 44..=50)
}

#[cfg(any(windows, test))]
fn retired_performance_flag(arg: &std::ffi::OsStr) -> bool {
    [
        "--game-performance-owner-v1",
        "--game-performance-owner-v2",
        "--game-performance-owner-v3",
    ]
    .iter()
    .any(|flag| arg == *flag)
}

/// Helper dispatch runs before any Studio/profile/window initialization.
/// Merely including a malformed helper flag must never fall through to UI.
#[cfg(windows)]
pub fn dispatch_helper() -> Option<i32> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let performance = args.iter().any(|arg| arg == performance::FLAG);
    let retired_performance = args.iter().any(|arg| retired_performance_flag(arg));
    if !performance && !retired_performance && !args.iter().any(|arg| arg == runtime::FLAG) {
        return None;
    }
    Some(if args.len() != 1 || retired_performance {
        2
    } else if performance {
        performance::run_stdio()
    } else {
        worker::run_stdio()
    })
}

#[cfg(all(windows, test))]
mod native_tests;
#[cfg(test)]
mod tests;
