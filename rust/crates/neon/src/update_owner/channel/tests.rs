use super::*;

#[test]
fn absence_and_legacy_policies_are_read_only_revision_zero() {
    let absent = PersistedPolicy::decode(None).unwrap();
    assert_eq!(absent.policy(), Policy::NotifyOnly);
    assert_eq!(absent.revision(), 0);
    assert_eq!(absent.epoch().get(), 1);
    assert_eq!(absent.encode(), Err(Error::Epoch));
    for (byte, policy) in [Policy::Automatic, Policy::NotifyOnly, Policy::Off]
        .into_iter()
        .enumerate()
    {
        let mut raw = b"PNUPREF1".to_vec();
        raw.push(byte as u8);
        let legacy = PersistedPolicy::decode(Some(&raw)).unwrap();
        assert_eq!(legacy.policy(), policy);
        assert_eq!(legacy.revision(), 0);
        assert_eq!(legacy.epoch(), absent.epoch());
        assert_eq!(legacy.encode(), Err(Error::Epoch));
    }
}

#[test]
fn explicit_saves_advance_epoch_even_when_a_previous_mode_returns() {
    let mut policy = PersistedPolicy::default();
    let mut epochs = Vec::new();
    for (index, mode) in [Policy::Automatic, Policy::Off, Policy::Automatic]
        .into_iter()
        .enumerate()
    {
        policy = policy.next(mode).unwrap();
        assert_eq!(policy.policy(), mode);
        assert_eq!(policy.revision(), index as u64 + 1);
        assert_eq!(policy.epoch().get(), index as u64 + 2);
        let raw = policy.encode().unwrap();
        assert_eq!(&raw[..8], b"PNUPREF2");
        assert_eq!(raw.len(), 17);
        assert_eq!(PersistedPolicy::decode(Some(&raw)), Ok(policy));
        epochs.push(policy.epoch());
    }
    assert!(epochs.windows(2).all(|pair| pair[0] < pair[1]));
    assert_ne!(epochs[0], epochs[2]);
}

#[test]
fn unknown_noncanonical_and_exhausted_policy_bytes_are_refused() {
    let value = PersistedPolicy::default().next(Policy::Automatic).unwrap();
    let raw = value.encode().unwrap();
    for length in 0..raw.len() {
        assert!(PersistedPolicy::decode(Some(&raw[..length])).is_err());
    }
    let mut trailing = raw.to_vec();
    trailing.push(0);
    assert!(PersistedPolicy::decode(Some(&trailing)).is_err());
    for index in [0, 7, 8] {
        let mut changed = raw;
        changed[index] = 255;
        assert!(PersistedPolicy::decode(Some(&changed)).is_err());
    }
    for revision in [0, u64::MAX] {
        let mut changed = raw;
        changed[9..].copy_from_slice(&revision.to_le_bytes());
        assert_eq!(PersistedPolicy::decode(Some(&changed)), Err(Error::Epoch));
    }
    let mut last = raw;
    last[9..].copy_from_slice(&(u64::MAX - 1).to_le_bytes());
    let last = PersistedPolicy::decode(Some(&last)).unwrap();
    assert_eq!(last.epoch().get(), u64::MAX);
    assert_eq!(last.next(Policy::Off), Err(Error::Epoch));
    assert_eq!(PolicyEpoch::new(0), Err(Error::Epoch));
}

fn launch() -> crate::update_owner::LaunchIdentity {
    crate::update_owner::LaunchIdentity {
        owner_pid: 11,
        supervisor_pid: 12,
        studio_pid: 13,
        owner_nonce: 14,
        launch_nonce: 15,
        current_package: [16; 32],
    }
}

fn identity() -> OfferIdentity {
    OfferIdentity {
        sequence: 2,
        build: [17; 20],
        package: [18; 32],
        inventory: [19; 32],
        length: 4096,
    }
}

fn reference() -> OfferRef {
    OfferRef::new(crate::update_owner::OfferId::new(20).unwrap(), identity()).unwrap()
}

fn frame(message: Message) -> Packet {
    Packet::Message(MessageFrame {
        identity: launch(),
        id: crate::update_owner::RequestId::new(21).unwrap(),
        epoch: PolicyEpoch::new(22).unwrap(),
        message,
    })
}

#[test]
fn channel_frames_roundtrip_and_are_never_valid_old_owner_frames() {
    use crate::update_owner as old;
    let messages = [
        Message::Hello,
        Message::HelloAck { configured: true },
        Message::HelloAck { configured: false },
        Message::Sync {
            policy: Policy::Off,
        },
        Message::Synced,
        Message::Check {
            policy: Policy::Automatic,
            trigger: Trigger::Automatic,
        },
        Message::Check {
            policy: Policy::Off,
            trigger: Trigger::Manual,
        },
        Message::Fetch {
            policy: Policy::NotifyOnly,
            offer: reference(),
        },
        Message::PrepareReturn { offer: reference() },
        Message::Cancel {
            request: old::RequestId::new(3).unwrap(),
        },
        Message::NoUpdate,
        Message::Available(reference()),
        Message::Staged(reference()),
        Message::Cancelled,
        Message::Progress {
            received: 10,
            total: 100,
        },
        Message::ReturnReady(old::PreparedOffer {
            id: reference().id,
            package: identity().package,
            sequence: identity().sequence,
        }),
        Message::Rejected(Refusal::Unconfigured),
        Message::Rejected(Refusal::Disabled),
        Message::Rejected(Refusal::Busy),
        Message::Rejected(Refusal::StalePolicy),
        Message::Rejected(Refusal::StaleOffer),
        Message::Rejected(Refusal::Cancelled),
        Message::Rejected(Refusal::Invalid),
        Message::Rejected(Refusal::Unavailable),
    ];
    for message in messages {
        let value = frame(message);
        let raw = value.encode().unwrap();
        assert_eq!(raw.len(), old::FRAME_LEN);
        assert_eq!(Packet::decode(&raw), Ok(value));
        assert_eq!(old::Packet::decode(&raw), Err(old::Error::Magic));
        for length in 0..raw.len() {
            assert_eq!(Packet::decode(&raw[..length]), Err(Error::Length));
        }
        let mut excess = raw.to_vec();
        excess.push(0);
        assert_eq!(Packet::decode(&excess), Err(Error::Length));
        let mut reserved = raw;
        reserved[191] = 1;
        assert_eq!(Packet::decode(&reserved), Err(Error::NonCanonical));
    }
}

#[test]
fn channel_identity_counters_and_offer_bounds_are_canonical() {
    let raw = frame(Message::Hello).encode().unwrap();
    for (start, end) in [(12, 16), (24, 40), (40, 56), (88, 96), (96, 104)] {
        let mut changed = raw;
        changed[start..end].fill(0);
        assert!(Packet::decode(&changed).is_err());
    }
    for at in [8, 10, 104, 105, 106, 108, 112, 164] {
        let mut changed = raw;
        changed[at] = 255;
        assert!(Packet::decode(&changed).is_err(), "unexpected field {at}");
    }
    let mut offer = identity();
    offer.length = MAX_PACKAGE_BYTES;
    assert!(OfferRef::new(reference().id, offer).is_ok());
    offer.length += 1;
    assert_eq!(OfferRef::new(reference().id, offer), Err(Error::Offer));
    assert!(
        frame(Message::Progress {
            received: 2,
            total: 1
        })
        .encode()
        .is_err()
    );
}

#[test]
fn channel_return_uses_the_unchanged_old_codec_in_a_distinct_envelope() {
    use crate::update_owner as old;
    let value = old::Packet::Request(old::RequestFrame {
        identity: launch(),
        id: old::RequestId::new(23).unwrap(),
        request: old::Request::BeginReturn(reference().id),
    });
    let original = value.encode().unwrap();
    assert_eq!(old::Packet::decode(&original), Ok(value));
    assert_eq!(Packet::decode(&original), Err(Error::Magic));
    let wrapped = Packet::Return(value).encode().unwrap();
    assert_eq!(Packet::decode(&wrapped), Ok(Packet::Return(value)));
    assert_eq!(old::Packet::decode(&wrapped), Err(old::Error::Magic));
    assert_eq!(&wrapped[12..], &original[12..]);
    assert_eq!(&wrapped[8..10], &original[8..10]);
    let mut invalid = wrapped;
    invalid[191] = 1;
    assert_eq!(Packet::decode(&invalid), Err(Error::Return));
}

fn policy(mode: Policy) -> PersistedPolicy {
    PersistedPolicy::default().next(mode).unwrap()
}

fn reply(request: MessageFrame, message: Message) -> MessageFrame {
    MessageFrame { message, ..request }
}

fn negotiated(mode: Policy) -> Client {
    let mut value = Client::new(launch(), policy(mode)).unwrap();
    let hello = value.hello().unwrap();
    assert_eq!(
        value.receive(reply(hello, Message::HelloAck { configured: true })),
        Ok(ClientEvent::Negotiated { configured: true })
    );
    value
}

#[test]
fn scheduler_waits_for_owner_ack_and_off_never_sends_automatic_work() {
    let mut client = Client::new(launch(), policy(Policy::Automatic)).unwrap();
    assert_eq!(client.automatic(true).unwrap(), None);
    assert_eq!(
        client.check(Trigger::Manual),
        Err(ClientError::Unconfigured)
    );
    let hello = client.hello().unwrap();
    assert_eq!(client.automatic(true).unwrap(), None);
    assert_eq!(
        client.receive(reply(hello, Message::Staged(reference()))),
        Err(ClientError::Invalid)
    );
    client
        .receive(reply(hello, Message::HelloAck { configured: false }))
        .unwrap();
    assert_eq!(client.automatic(true).unwrap(), None);
    assert_eq!(
        client.check(Trigger::Manual),
        Err(ClientError::Unconfigured)
    );
    for mode in [Policy::Automatic, Policy::NotifyOnly, Policy::Off] {
        let mut client = negotiated(mode);
        assert_eq!(client.automatic(false).unwrap(), None);
        let automatic = client.automatic(true).unwrap();
        if mode == Policy::Off {
            assert_eq!(automatic, None);
            assert!(client.check(Trigger::Manual).is_ok());
        } else {
            let request = automatic.unwrap();
            assert_eq!(
                request.message,
                Message::Check {
                    policy: mode,
                    trigger: Trigger::Automatic
                }
            );
            client.receive(reply(request, Message::NoUpdate)).unwrap();
            assert_eq!(client.automatic(true).unwrap(), None);
        }
    }
}

#[test]
fn notification_and_manual_checks_never_become_automatic_install_consent() {
    for (mode, trigger) in [
        (Policy::NotifyOnly, Trigger::Automatic),
        (Policy::Automatic, Trigger::Manual),
        (Policy::Off, Trigger::Manual),
    ] {
        let mut client = negotiated(mode);
        let request = client.check(trigger).unwrap();
        assert_eq!(
            client.receive(reply(request, Message::Staged(reference()))),
            Err(ClientError::Invalid)
        );
        client
            .receive(reply(request, Message::Available(reference())))
            .unwrap();
        assert_eq!(client.automatic(true).unwrap(), None);
        let fetched = client.fetch(reference()).unwrap();
        assert_eq!(
            client.receive(reply(fetched, Message::Staged(reference()))),
            Ok(ClientEvent::Staged {
                offer: reference(),
                automatic: false
            })
        );
    }
    let mut client = negotiated(Policy::Automatic);
    let request = client.automatic(true).unwrap().unwrap();
    assert_eq!(
        client.receive(reply(request, Message::Available(reference()))),
        Err(ClientError::Invalid)
    );
    assert_eq!(client.pending_id(), Some(request.id));
    assert_eq!(
        client.receive(reply(request, Message::Staged(reference()))),
        Ok(ClientEvent::Staged {
            offer: reference(),
            automatic: true
        })
    );
}

#[test]
fn saved_policy_change_retires_download_even_if_automatic_is_selected_again() {
    let mut client = negotiated(Policy::Automatic);
    let original = client.automatic(true).unwrap().unwrap();
    let off = client.policy().next(Policy::Off).unwrap();
    let sync = client.set_policy(off).unwrap().unwrap();
    assert_eq!(
        client.receive(reply(original, Message::Staged(reference()))),
        Ok(ClientEvent::Ignored)
    );
    assert_eq!(client.offer(), None);
    client.receive(reply(sync, Message::Synced)).unwrap();
    assert_eq!(client.automatic(true).unwrap(), None);
    let auto = off.next(Policy::Automatic).unwrap();
    let sync = client.set_policy(auto).unwrap().unwrap();
    client.receive(reply(sync, Message::Synced)).unwrap();
    let latest = client.automatic(true).unwrap().unwrap();
    assert_ne!(latest.epoch, original.epoch);
    assert_eq!(
        client.receive(reply(original, Message::Staged(reference()))),
        Ok(ClientEvent::Ignored)
    );
    assert_eq!(client.offer(), None);
}

#[test]
fn cancelled_or_foreign_delayed_responses_cannot_publish_an_offer() {
    let mut client = negotiated(Policy::Automatic);
    let request = client.automatic(true).unwrap().unwrap();
    let mut foreign = reply(request, Message::Staged(reference()));
    foreign.identity.launch_nonce += 1;
    assert_eq!(client.receive(foreign), Err(ClientError::Foreign));
    let mut stale = reply(request, Message::Staged(reference()));
    stale.epoch = PolicyEpoch::new(request.epoch.get() + 1).unwrap();
    assert_eq!(client.receive(stale), Err(ClientError::Stale));
    assert_eq!(client.pending_id(), Some(request.id));
    let cancel = client.cancel().unwrap();
    assert_eq!(
        cancel.message,
        Message::Cancel {
            request: request.id
        }
    );
    assert_eq!(
        client.receive(reply(request, Message::Staged(reference()))),
        Ok(ClientEvent::Ignored)
    );
    assert_eq!(client.offer(), None);
    assert_eq!(
        client.receive(reply(cancel, Message::Cancelled)),
        Ok(ClientEvent::Cancelled)
    );
    client.disconnect();
    assert_eq!(client.check(Trigger::Manual), Err(ClientError::Unavailable));
    assert_eq!(
        client.receive(reply(cancel, Message::Cancelled)),
        Err(ClientError::Unavailable)
    );
    assert_eq!(client.automatic(true).unwrap(), None);
}

#[test]
fn progress_is_bound_to_one_download_and_return_ready_is_not_close_consent() {
    let mut client = negotiated(Policy::Automatic);
    let request = client.automatic(true).unwrap().unwrap();
    client
        .receive(reply(
            request,
            Message::Progress {
                received: 10,
                total: 100,
            },
        ))
        .unwrap();
    for (received, total) in [(9, 100), (11, 101), (101, 100)] {
        assert_eq!(
            client.receive(reply(request, Message::Progress { received, total })),
            Err(ClientError::Invalid)
        );
    }
    client
        .receive(reply(request, Message::Staged(reference())))
        .unwrap();
    let ready = client.prepare_return(reference()).unwrap();
    let offer = crate::update_owner::PreparedOffer {
        id: reference().id,
        package: identity().package,
        sequence: identity().sequence,
    };
    assert_eq!(
        client.receive(reply(ready, Message::ReturnReady(offer))),
        Ok(ClientEvent::ReturnReady(offer))
    );
    assert!(client.busy());
    assert_eq!(client.check(Trigger::Manual), Err(ClientError::Busy));
    assert_eq!(client.cancel(), Err(ClientError::Busy));
    // The native adapter must still perform the original BeginReturn, close,
    // drain, Commit and owner-side completion gates in its isolated session.
    client.return_cancelled();
    assert!(!client.busy());
    let cancel = client.cancel().unwrap();
    assert_eq!(
        cancel.message,
        Message::Cancel {
            request: request.id
        }
    );
}

#[test]
fn retired_prepare_return_only_creates_a_dormant_status_consumer() {
    let mut client = negotiated(Policy::Automatic);
    let check = client.automatic(true).unwrap().unwrap();
    client
        .receive(reply(check, Message::Staged(reference())))
        .unwrap();
    let prepare = client.prepare_return(reference()).unwrap();
    let cancel = client.cancel().unwrap();
    let offer = crate::update_owner::PreparedOffer {
        id: reference().id,
        package: identity().package,
        sequence: identity().sequence,
    };
    let ready = reply(prepare, Message::ReturnReady(offer));
    assert_eq!(
        client.receive(ready),
        Ok(ClientEvent::DormantReturnReady(offer))
    );
    assert!(!client.return_active());
    assert_eq!(client.pending_id(), Some(cancel.id));
    assert_eq!(client.receive(ready), Ok(ClientEvent::Ignored));
    client.receive(reply(cancel, Message::Cancelled)).unwrap();
    assert!(matches!(client.offer(), Some(OfferState::Staged { .. })));
    let prepare = client.prepare_return(reference()).unwrap();
    client
        .receive(reply(prepare, Message::ReturnReady(offer)))
        .unwrap();
    let cancel = client.abandon_ready().unwrap();
    assert_eq!(
        cancel.message,
        Message::Cancel {
            request: prepare.id
        }
    );
    assert!(!client.return_active());
    client.receive(reply(cancel, Message::Cancelled)).unwrap();
    assert!(client.prepare_return(reference()).is_ok());
}

#[test]
fn dormant_return_client_requires_real_status_and_retains_replay_counters() {
    use crate::update_owner as old;
    let offer = old::PreparedOffer {
        id: reference().id,
        package: identity().package,
        sequence: identity().sequence,
    };
    let mut session = ReturnClient::new(launch()).unwrap();
    let mut owner = old::Owner::new(launch(), Some(offer)).unwrap();
    session.observe(offer).unwrap();
    assert_eq!(
        session.client().unwrap().phase(),
        old::ClientPhase::Connecting
    );
    let id = |value| old::RequestId::new(value).unwrap();
    assert!(
        session
            .client_mut()
            .unwrap()
            .begin_return(id(1), offer.id, 1, old::Activity::Idle)
            .is_err()
    );
    let original = owner.status();
    session.accept_status(original).unwrap();
    let begin = session
        .client_mut()
        .unwrap()
        .begin_return(id(1), offer.id, 1, old::Activity::Idle)
        .unwrap();
    let old::Dispatch::Reply(granted) = owner.receive(begin).unwrap() else {
        panic!("missing grant")
    };
    session.client_mut().unwrap().receive(granted).unwrap();
    let cancel = session.client_mut().unwrap().cancel_return(id(2)).unwrap();
    let old::Dispatch::Reply(cancelled) = owner.receive(cancel).unwrap() else {
        panic!("missing cancellation")
    };
    session.client_mut().unwrap().receive(cancelled).unwrap();
    session.observe(offer).unwrap();
    assert_eq!(
        session.client().unwrap().phase(),
        old::ClientPhase::Attached
    );
    assert_eq!(
        session.accept_status(original),
        Err(old::Rejection::Replayed)
    );
    assert_eq!(
        session
            .client_mut()
            .unwrap()
            .begin_return(id(1), offer.id, 3, old::Activity::Idle),
        Err(old::Rejection::Replayed)
    );
    let mut changed = offer;
    changed.package[0] ^= 1;
    assert_eq!(session.observe(changed), Err(old::Rejection::WrongOffer));
    session
        .client_mut()
        .unwrap()
        .begin_return(id(3), offer.id, 3, old::Activity::Idle)
        .unwrap();
    changed.id = old::OfferId::new(30).unwrap();
    assert_eq!(session.observe(changed), Err(old::Rejection::Busy));
}

#[test]
fn failed_fetch_retires_available_and_requires_new_observation() {
    let mut client = negotiated(Policy::NotifyOnly);
    let check = client.check(Trigger::Manual).unwrap();
    client
        .receive(reply(check, Message::Available(reference())))
        .unwrap();
    let fetch = client.fetch(reference()).unwrap();
    assert_eq!(
        client.receive(reply(fetch, Message::Rejected(Refusal::Unavailable))),
        Ok(ClientEvent::Refused(Refusal::Unavailable))
    );
    assert_eq!(client.offer(), None);
    assert_eq!(client.fetch(reference()), Err(ClientError::Stale));
    let retry = client.check(Trigger::Manual).unwrap();
    assert!(retry.id > fetch.id);
    assert_eq!(
        client.receive(reply(fetch, Message::Staged(reference()))),
        Ok(ClientEvent::Ignored)
    );
    assert_eq!(client.offer(), None);
    client
        .receive(reply(retry, Message::Available(reference())))
        .unwrap();
    assert!(client.fetch(reference()).is_ok());
}
