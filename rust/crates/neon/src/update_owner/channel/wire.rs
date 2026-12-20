//! PNUPCH1 is an opt-in envelope on the existing bounded transport. It never
//! changes PNOWNER v1 bytes or its decoder. Return messages delegate to the
//! original state machine in a separate, explicitly prepared channel session.
use super::{Error, MAX_PACKAGE_BYTES, OfferIdentity, Policy, PolicyEpoch, Trigger};
use crate::update_owner::{self as owner, LaunchIdentity, OfferId, PreparedOffer, RequestId};

const MAGIC: &[u8; 8] = b"PNUPCH1\0";
const VERSION: u16 = 1;
const RETURN_TAG: u16 = 1000;

/// A launch-local reference to metadata retained by Setup. It contains only
/// bounded display values; it is neither a file path nor an installation Plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfferRef {
    pub id: OfferId,
    pub sequence: u64,
    pub build: [u8; 20],
    pub length: u64,
}

impl OfferRef {
    pub fn new(id: OfferId, identity: OfferIdentity) -> Result<Self, Error> {
        identity.validate()?;
        Ok(Self {
            id,
            sequence: identity.sequence,
            build: identity.build,
            length: identity.length,
        })
    }

    pub const fn validate(self) -> Result<(), Error> {
        if self.sequence == 0 || self.length == 0 || self.length > MAX_PACKAGE_BYTES {
            Err(Error::Offer)
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unconfigured,
    Disabled,
    Busy,
    StalePolicy,
    StaleOffer,
    Cancelled,
    Invalid,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Hello,
    HelloAck { configured: bool },
    Sync { policy: Policy },
    Synced,
    Check { policy: Policy, trigger: Trigger },
    Fetch { policy: Policy, offer: OfferRef },
    PrepareReturn { offer: OfferRef },
    Cancel { request: RequestId },
    NoUpdate,
    Available(OfferRef),
    Staged(OfferRef),
    ReturnReady(PreparedOffer),
    Cancelled,
    Progress { received: u64, total: u64 },
    Rejected(Refusal),
}

impl Message {
    pub const fn is_request(self) -> bool {
        matches!(
            self,
            Self::Hello
                | Self::Sync { .. }
                | Self::Check { .. }
                | Self::Fetch { .. }
                | Self::PrepareReturn { .. }
                | Self::Cancel { .. }
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageFrame {
    pub identity: LaunchIdentity,
    pub id: RequestId,
    pub epoch: PolicyEpoch,
    pub message: Message,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Packet {
    Message(MessageFrame),
    /// This is a separate channel-return session. It must never be fed into
    /// an old peer's active PNOWNER session or used before ReturnReady.
    Return(owner::Packet),
}

impl Packet {
    pub fn encode(self) -> Result<[u8; owner::FRAME_LEN], Error> {
        if let Self::Return(packet) = self {
            let mut raw = packet.encode().map_err(|_| Error::Return)?;
            raw[..8].copy_from_slice(MAGIC);
            let tag = u16::from_le_bytes(get(&raw, 10));
            put(&mut raw, 10, (tag + RETURN_TAG).to_le_bytes());
            return Ok(raw);
        }
        let Self::Message(frame) = self else {
            unreachable!()
        };
        frame.identity.validate().map_err(|_| Error::Identity)?;
        let mut raw = [0; owner::FRAME_LEN];
        raw[..8].copy_from_slice(MAGIC);
        put(&mut raw, 8, VERSION.to_le_bytes());
        put(&mut raw, 12, frame.identity.owner_pid.to_le_bytes());
        put(&mut raw, 16, frame.identity.supervisor_pid.to_le_bytes());
        put(&mut raw, 20, frame.identity.studio_pid.to_le_bytes());
        put(&mut raw, 24, frame.identity.owner_nonce.to_le_bytes());
        put(&mut raw, 40, frame.identity.launch_nonce.to_le_bytes());
        put(&mut raw, 56, frame.identity.current_package);
        put(&mut raw, 88, frame.id.get().to_le_bytes());
        put(&mut raw, 96, frame.epoch.get().to_le_bytes());
        let tag: u16 = match frame.message {
            Message::Hello => 1,
            Message::Sync { policy } => {
                raw[104] = policy as u8;
                2
            }
            Message::Check { policy, trigger } => {
                raw[104] = policy as u8;
                raw[105] = match trigger {
                    Trigger::Automatic => 1,
                    Trigger::Manual => 2,
                };
                3
            }
            Message::Fetch { policy, offer } => {
                raw[104] = policy as u8;
                put_offer(&mut raw, offer)?;
                4
            }
            Message::Cancel { request } => {
                put(&mut raw, 112, request.get().to_le_bytes());
                5
            }
            Message::PrepareReturn { offer } => {
                put_offer(&mut raw, offer)?;
                6
            }
            Message::HelloAck { configured } => {
                raw[106] = if configured { 1 } else { 2 };
                101
            }
            Message::Synced => 102,
            Message::NoUpdate => 103,
            Message::Available(offer) => {
                put_offer(&mut raw, offer)?;
                104
            }
            Message::Staged(offer) => {
                put_offer(&mut raw, offer)?;
                105
            }
            Message::Cancelled => 106,
            Message::Rejected(reason) => {
                raw[106] = refusal_code(reason);
                107
            }
            Message::Progress { received, total } => {
                if total == 0 || total > MAX_PACKAGE_BYTES || received > total {
                    return Err(Error::Offer);
                }
                put(&mut raw, 112, received.to_le_bytes());
                put(&mut raw, 120, total.to_le_bytes());
                108
            }
            Message::ReturnReady(offer) => {
                offer.validate(frame.identity).map_err(|_| Error::Offer)?;
                put(&mut raw, 112, offer.id.get().to_le_bytes());
                put(&mut raw, 128, offer.package);
                put(&mut raw, 160, offer.sequence.to_le_bytes());
                109
            }
        };
        put(&mut raw, 10, tag.to_le_bytes());
        Ok(raw)
    }

    pub fn decode(raw: &[u8]) -> Result<Self, Error> {
        if raw.len() != owner::FRAME_LEN {
            return Err(Error::Length);
        }
        if &raw[..8] != MAGIC {
            return Err(Error::Magic);
        }
        if u16::from_le_bytes(get(raw, 8)) != VERSION {
            return Err(Error::Version);
        }
        let tag = u16::from_le_bytes(get(raw, 10));
        if tag >= RETURN_TAG {
            let mut legacy = [0; owner::FRAME_LEN];
            legacy.copy_from_slice(raw);
            legacy[..8].copy_from_slice(b"PNOWNER\0");
            put(&mut legacy, 10, (tag - RETURN_TAG).to_le_bytes());
            return owner::Packet::decode(&legacy)
                .map(Self::Return)
                .map_err(|_| Error::Return);
        }
        let identity = LaunchIdentity {
            owner_pid: u32::from_le_bytes(get(raw, 12)),
            supervisor_pid: u32::from_le_bytes(get(raw, 16)),
            studio_pid: u32::from_le_bytes(get(raw, 20)),
            owner_nonce: u128::from_le_bytes(get(raw, 24)),
            launch_nonce: u128::from_le_bytes(get(raw, 40)),
            current_package: get(raw, 56),
        };
        let id = request(raw, 88)?;
        let epoch = PolicyEpoch::new(u64::from_le_bytes(get(raw, 96)))?;
        let policy = || Policy::from_byte(raw[104]);
        let message = match tag {
            1 => Message::Hello,
            2 => Message::Sync { policy: policy()? },
            3 => Message::Check {
                policy: policy()?,
                trigger: match raw[105] {
                    1 => Trigger::Automatic,
                    2 => Trigger::Manual,
                    _ => return Err(Error::Tag),
                },
            },
            4 => Message::Fetch {
                policy: policy()?,
                offer: offer(raw)?,
            },
            5 => Message::Cancel {
                request: request(raw, 112)?,
            },
            6 => Message::PrepareReturn { offer: offer(raw)? },
            101 => Message::HelloAck {
                configured: match raw[106] {
                    1 => true,
                    2 => false,
                    _ => return Err(Error::Tag),
                },
            },
            102 => Message::Synced,
            103 => Message::NoUpdate,
            104 => Message::Available(offer(raw)?),
            105 => Message::Staged(offer(raw)?),
            106 => Message::Cancelled,
            107 => Message::Rejected(refusal(raw[106])?),
            108 => Message::Progress {
                received: u64::from_le_bytes(get(raw, 112)),
                total: u64::from_le_bytes(get(raw, 120)),
            },
            109 => Message::ReturnReady(PreparedOffer {
                id: OfferId::new(u128::from_le_bytes(get(raw, 112))).map_err(|_| Error::Offer)?,
                package: get(raw, 128),
                sequence: u64::from_le_bytes(get(raw, 160)),
            }),
            _ => return Err(Error::Tag),
        };
        let value = Self::Message(MessageFrame {
            identity,
            id,
            epoch,
            message,
        });
        if value.encode()? != raw {
            return Err(Error::NonCanonical);
        }
        Ok(value)
    }

    pub fn is_channel(raw: &[u8]) -> bool {
        raw.starts_with(MAGIC)
    }
}

fn put<const N: usize>(raw: &mut [u8], at: usize, value: [u8; N]) {
    raw[at..at + N].copy_from_slice(&value);
}
fn get<const N: usize>(raw: &[u8], at: usize) -> [u8; N] {
    raw[at..at + N].try_into().unwrap()
}
fn request(raw: &[u8], at: usize) -> Result<RequestId, Error> {
    RequestId::new(u64::from_le_bytes(get(raw, at))).map_err(|_| Error::Identifier)
}
fn put_offer(raw: &mut [u8], value: OfferRef) -> Result<(), Error> {
    value.validate()?;
    put(raw, 112, value.id.get().to_le_bytes());
    put(raw, 128, value.sequence.to_le_bytes());
    put(raw, 136, value.build);
    put(raw, 156, value.length.to_le_bytes());
    Ok(())
}
fn offer(raw: &[u8]) -> Result<OfferRef, Error> {
    let value = OfferRef {
        id: OfferId::new(u128::from_le_bytes(get(raw, 112))).map_err(|_| Error::Offer)?,
        sequence: u64::from_le_bytes(get(raw, 128)),
        build: get(raw, 136),
        length: u64::from_le_bytes(get(raw, 156)),
    };
    value.validate()?;
    Ok(value)
}
fn refusal_code(value: Refusal) -> u8 {
    match value {
        Refusal::Unconfigured => 1,
        Refusal::Disabled => 2,
        Refusal::Busy => 3,
        Refusal::StalePolicy => 4,
        Refusal::StaleOffer => 5,
        Refusal::Cancelled => 6,
        Refusal::Invalid => 7,
        Refusal::Unavailable => 8,
    }
}
fn refusal(value: u8) -> Result<Refusal, Error> {
    Ok(match value {
        1 => Refusal::Unconfigured,
        2 => Refusal::Disabled,
        3 => Refusal::Busy,
        4 => Refusal::StalePolicy,
        5 => Refusal::StaleOffer,
        6 => Refusal::Cancelled,
        7 => Refusal::Invalid,
        8 => Refusal::Unavailable,
        _ => return Err(Error::Tag),
    })
}
