//! Shared update-channel values. No paths, transport, publisher keys or I/O.
//!
//! A saved policy is user intent, never package trust. The revision prevents a
//! late acquisition from reviving an earlier Automatic choice after it changed.

#[path = "channel/wire.rs"]
mod wire;
pub use wire::{Message, MessageFrame, OfferRef, Packet, Refusal};
#[path = "channel/client.rs"]
mod client;
pub use client::{Client, ClientError, ClientEvent, OfferState};
#[path = "channel/return_client.rs"]
mod return_client;
pub use return_client::ReturnClient;

pub const PREFERENCE_FILE: &str = "update-settings.v1";
pub const PREFERENCE_RELATIVE: &str = "PianinoStudio/NeonPreview/update-settings.v1";
pub const PREFERENCE_LIMIT: usize = 64;
pub const PREFERENCE_BYTES: usize = 17;
pub const MAX_PACKAGE_BYTES: u64 = 512 << 20;
const LEGACY_MAGIC: &[u8; 8] = b"PNUPREF1";
const MAGIC: &[u8; 8] = b"PNUPREF2";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Policy {
    Automatic = 0,
    #[default]
    NotifyOnly = 1,
    Off = 2,
}

impl Policy {
    pub const fn from_byte(value: u8) -> Result<Self, Error> {
        match value {
            0 => Ok(Self::Automatic),
            1 => Ok(Self::NotifyOnly),
            2 => Ok(Self::Off),
            _ => Err(Error::Preference),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Automatic,
    Manual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PolicyEpoch(u64);

impl PolicyEpoch {
    pub const fn new(value: u64) -> Result<Self, Error> {
        if value == 0 {
            Err(Error::Epoch)
        } else {
            Ok(Self(value))
        }
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PersistedPolicy {
    policy: Policy,
    revision: u64,
}

impl PersistedPolicy {
    /// Absence is a read-only NotifyOnly default. Legacy bytes retain revision
    /// zero until an explicit save; invalid/future bytes never become defaults.
    pub fn decode(raw: Option<&[u8]>) -> Result<Self, Error> {
        let Some(raw) = raw else {
            return Ok(Self::default());
        };
        if raw.len() == 9 && raw.starts_with(LEGACY_MAGIC) {
            return Ok(Self {
                policy: Policy::from_byte(raw[8])?,
                revision: 0,
            });
        }
        if raw.len() != PREFERENCE_BYTES || !raw.starts_with(MAGIC) {
            return Err(Error::Preference);
        }
        let policy = Policy::from_byte(raw[8])?;
        let revision = u64::from_le_bytes(raw[9..17].try_into().unwrap());
        if revision == 0 || revision == u64::MAX {
            return Err(Error::Epoch);
        }
        Ok(Self { policy, revision })
    }

    pub const fn policy(self) -> Policy {
        self.policy
    }

    pub const fn revision(self) -> u64 {
        self.revision
    }

    pub const fn epoch(self) -> PolicyEpoch {
        // Construction is private; decode/next reserve u64::MAX and never wrap.
        PolicyEpoch(self.revision + 1)
    }

    pub fn next(self, policy: Policy) -> Result<Self, Error> {
        let revision = self.revision.checked_add(1).ok_or(Error::Epoch)?;
        if revision == u64::MAX {
            return Err(Error::Epoch);
        }
        Ok(Self { policy, revision })
    }

    /// Only an explicitly advanced revision can be written in the new format.
    pub fn encode(self) -> Result<[u8; PREFERENCE_BYTES], Error> {
        if self.revision == 0 || self.revision == u64::MAX {
            return Err(Error::Epoch);
        }
        let mut raw = [0; PREFERENCE_BYTES];
        raw[..8].copy_from_slice(MAGIC);
        raw[8] = self.policy as u8;
        raw[9..].copy_from_slice(&self.revision.to_le_bytes());
        Ok(raw)
    }
}

/// Complete authenticated metadata identity retained by Setup. Receiving this
/// value in a UI message alone cannot create a verified archive or a Plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfferIdentity {
    pub sequence: u64,
    pub build: [u8; 20],
    pub package: [u8; 32],
    pub inventory: [u8; 32],
    pub length: u64,
}

impl OfferIdentity {
    pub const fn validate(self) -> Result<(), Error> {
        if self.sequence == 0 || self.length == 0 || self.length > MAX_PACKAGE_BYTES {
            Err(Error::Offer)
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Preference,
    Epoch,
    Offer,
    Length,
    Magic,
    Version,
    Tag,
    NonCanonical,
    Identity,
    Identifier,
    Return,
}

#[cfg(test)]
#[path = "channel/tests.rs"]
mod tests;
