use super::*;

const MAGIC: &[u8; 8] = b"PNOWNER\0";

// Little-endian fixed layout, including canonical zeroes in unused fields:
// 0 magic8; 8 version:u16; 10 tag:u16; 12 owner/supervisor/studio:u32[3];
// 24 owner_nonce:u128; 40 launch_nonce:u128; 56 current_package:[u8;32];
// 88 request ID or status revision:u64; 96 offer ID:u128;
// 112 target package:[u8;32]; 144 target sequence:u64;
// 152 ticket's BeginReturn request:u64; 160 status/rejection:u16;
// 162..192 reserved zeroes. Current and target digest slots never overlap.

impl Packet {
    pub fn encode(self) -> Result<[u8; FRAME_LEN], Error> {
        self.validate()?;
        let mut raw = [0_u8; FRAME_LEN];
        raw[..8].copy_from_slice(MAGIC);
        put(&mut raw, 8, VERSION.to_le_bytes());
        let (identity, id, tag) = match self {
            Self::Request(frame) => {
                let tag = match frame.request {
                    Request::ShowManager => 1,
                    Request::BeginReturn(id) => {
                        put(&mut raw, 96, id.get().to_le_bytes());
                        2
                    }
                    Request::CancelReturn(ticket) => {
                        put_ticket(&mut raw, ticket);
                        3
                    }
                    Request::CommitReturn(ticket) => {
                        put_ticket(&mut raw, ticket);
                        4
                    }
                };
                (frame.identity, frame.id.get(), tag)
            }
            Self::Reply(frame) => {
                let tag = match frame.reply {
                    Reply::ManagerShown => 101,
                    Reply::ManagerUnavailable => 102,
                    Reply::ReturnGranted(ticket) => {
                        put_ticket(&mut raw, ticket);
                        103
                    }
                    Reply::ReturnCancelled(ticket) => {
                        put_ticket(&mut raw, ticket);
                        104
                    }
                    Reply::ReturnCommitted(ticket) => {
                        put_ticket(&mut raw, ticket);
                        105
                    }
                    Reply::Rejected(reason) => {
                        put(&mut raw, 160, rejection_code(reason).to_le_bytes());
                        106
                    }
                };
                (frame.identity, frame.id.get(), tag)
            }
            Self::Status(frame) => {
                if let Some(offer) = frame.offer {
                    put_offer(&mut raw, offer);
                }
                let code: u16 = match frame.availability {
                    Availability::Available => 1,
                    Availability::Busy => 2,
                    Availability::Unavailable => 3,
                };
                put(&mut raw, 160, code.to_le_bytes());
                (frame.identity, frame.revision, 201)
            }
        };
        put(&mut raw, 10, (tag as u16).to_le_bytes());
        put(&mut raw, 12, identity.owner_pid.to_le_bytes());
        put(&mut raw, 16, identity.supervisor_pid.to_le_bytes());
        put(&mut raw, 20, identity.studio_pid.to_le_bytes());
        put(&mut raw, 24, identity.owner_nonce.to_le_bytes());
        put(&mut raw, 40, identity.launch_nonce.to_le_bytes());
        put(&mut raw, 56, identity.current_package);
        put(&mut raw, 88, id.to_le_bytes());
        Ok(raw)
    }

    /// One exact frame only: concatenated, truncated and oversized frames are
    /// invalid. Transport buffering must never silently drop trailing bytes.
    pub fn decode(raw: &[u8]) -> Result<Self, Error> {
        if raw.len() != FRAME_LEN {
            return Err(Error::Length);
        }
        if &raw[..8] != MAGIC {
            return Err(Error::Magic);
        }
        if u16::from_le_bytes(get(raw, 8)) != VERSION {
            return Err(Error::Version);
        }
        let tag = u16::from_le_bytes(get(raw, 10));
        let identity = LaunchIdentity {
            owner_pid: u32::from_le_bytes(get(raw, 12)),
            supervisor_pid: u32::from_le_bytes(get(raw, 16)),
            studio_pid: u32::from_le_bytes(get(raw, 20)),
            owner_nonce: u128::from_le_bytes(get(raw, 24)),
            launch_nonce: u128::from_le_bytes(get(raw, 40)),
            current_package: get(raw, 56),
        };
        let number = u64::from_le_bytes(get(raw, 88));
        let code = u16::from_le_bytes(get(raw, 160));
        let packet = match tag {
            1..=4 => {
                let request = match tag {
                    1 => Request::ShowManager,
                    2 => Request::BeginReturn(OfferId::new(u128::from_le_bytes(get(raw, 96)))?),
                    3 => Request::CancelReturn(ticket(raw, identity)?),
                    4 => Request::CommitReturn(ticket(raw, identity)?),
                    _ => unreachable!(),
                };
                Self::Request(RequestFrame {
                    identity,
                    id: RequestId::new(number)?,
                    request,
                })
            }
            101..=106 => {
                let reply = match tag {
                    101 => Reply::ManagerShown,
                    102 => Reply::ManagerUnavailable,
                    103 => Reply::ReturnGranted(ticket(raw, identity)?),
                    104 => Reply::ReturnCancelled(ticket(raw, identity)?),
                    105 => Reply::ReturnCommitted(ticket(raw, identity)?),
                    106 => Reply::Rejected(rejection(code)?),
                    _ => unreachable!(),
                };
                Self::Reply(ReplyFrame {
                    identity,
                    id: RequestId::new(number)?,
                    reply,
                })
            }
            201 => Self::Status(StatusFrame {
                identity,
                revision: number,
                availability: match code {
                    1 => Availability::Available,
                    2 => Availability::Busy,
                    3 => Availability::Unavailable,
                    _ => return Err(Error::State),
                },
                offer: if u128::from_le_bytes(get(raw, 96)) == 0 {
                    None
                } else {
                    Some(offer(raw)?)
                },
            }),
            _ => return Err(Error::Tag),
        };
        if packet.encode()?.as_slice() != raw {
            return Err(Error::NonCanonical);
        }
        Ok(packet)
    }

    pub(super) fn validate(self) -> Result<(), Error> {
        match self {
            Self::Request(frame) => {
                frame.identity.validate()?;
                if let Request::CancelReturn(ticket) | Request::CommitReturn(ticket) = frame.request
                {
                    ticket.validate(frame.identity)?;
                    if frame.id <= ticket.begin {
                        return Err(Error::Ticket);
                    }
                }
            }
            Self::Reply(frame) => {
                frame.identity.validate()?;
                match frame.reply {
                    Reply::ReturnGranted(ticket) => {
                        ticket.validate(frame.identity)?;
                        if frame.id != ticket.begin {
                            return Err(Error::Ticket);
                        }
                    }
                    Reply::ReturnCancelled(ticket) | Reply::ReturnCommitted(ticket) => {
                        ticket.validate(frame.identity)?;
                        if frame.id <= ticket.begin {
                            return Err(Error::Ticket);
                        }
                    }
                    _ => {}
                }
            }
            Self::Status(frame) => {
                frame.identity.validate()?;
                if frame.revision == 0 {
                    return Err(Error::Identifier);
                }
                if let Some(offer) = frame.offer {
                    offer.validate(frame.identity)?;
                    if frame.availability == Availability::Unavailable {
                        return Err(Error::State);
                    }
                }
            }
        }
        Ok(())
    }
}

fn put<const N: usize>(raw: &mut [u8; FRAME_LEN], at: usize, bytes: [u8; N]) {
    raw[at..at + N].copy_from_slice(&bytes);
}

fn get<const N: usize>(raw: &[u8], at: usize) -> [u8; N] {
    // Called only after the exact frame length check, at fixed known offsets.
    raw[at..at + N].try_into().expect("fixed owner field")
}

fn put_offer(raw: &mut [u8; FRAME_LEN], offer: PreparedOffer) {
    put(raw, 96, offer.id.get().to_le_bytes());
    put(raw, 112, offer.package);
    put(raw, 144, offer.sequence.to_le_bytes());
}

fn put_ticket(raw: &mut [u8; FRAME_LEN], ticket: ReturnTicket) {
    put_offer(raw, ticket.offer);
    put(raw, 152, ticket.begin.get().to_le_bytes());
}

fn offer(raw: &[u8]) -> Result<PreparedOffer, Error> {
    Ok(PreparedOffer {
        id: OfferId::new(u128::from_le_bytes(get(raw, 96)))?,
        package: get(raw, 112),
        sequence: u64::from_le_bytes(get(raw, 144)),
    })
}

fn ticket(raw: &[u8], identity: LaunchIdentity) -> Result<ReturnTicket, Error> {
    Ok(ReturnTicket {
        identity,
        offer: offer(raw)?,
        begin: RequestId::new(u64::from_le_bytes(get(raw, 152)))?,
    })
}

fn rejection_code(reason: Rejection) -> u16 {
    match reason {
        Rejection::Invalid => 1,
        Rejection::ForeignLaunch => 2,
        Rejection::Replayed => 3,
        Rejection::Busy => 4,
        Rejection::NoOffer => 5,
        Rejection::WrongOffer => 6,
        Rejection::WrongTicket => 7,
        Rejection::WrongPhase => 8,
        Rejection::Unavailable => 9,
        Rejection::Exhausted => 10,
        Rejection::StalePage => 11,
        Rejection::IncompleteShutdown => 12,
    }
}

fn rejection(code: u16) -> Result<Rejection, Error> {
    Ok(match code {
        1 => Rejection::Invalid,
        2 => Rejection::ForeignLaunch,
        3 => Rejection::Replayed,
        4 => Rejection::Busy,
        5 => Rejection::NoOffer,
        6 => Rejection::WrongOffer,
        7 => Rejection::WrongTicket,
        8 => Rejection::WrongPhase,
        9 => Rejection::Unavailable,
        10 => Rejection::Exhausted,
        11 => Rejection::StalePage,
        12 => Rejection::IncompleteShutdown,
        _ => return Err(Error::State),
    })
}
