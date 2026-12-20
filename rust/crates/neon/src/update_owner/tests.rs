use super::*;

fn identity() -> LaunchIdentity {
    LaunchIdentity {
        owner_pid: 11,
        supervisor_pid: 22,
        studio_pid: 33,
        owner_nonce: 0x0001_0203_0405_0607_0809_0a0b_0c0d_0e0f,
        launch_nonce: 0x1011_1213_1415_1617_1819_1a1b_1c1d_1e1f,
        current_package: [0x11; 32],
    }
}

fn offer() -> PreparedOffer {
    PreparedOffer {
        id: OfferId::new(0x2021_2223_2425_2627_2829_2a2b_2c2d_2e2f).unwrap(),
        package: [0x22; 32],
        sequence: 0x3031_3233_3435_3637,
    }
}

fn id(value: u64) -> RequestId {
    RequestId::new(value).unwrap()
}

fn request(value: u64, request: Request) -> RequestFrame {
    RequestFrame {
        identity: identity(),
        id: id(value),
        request,
    }
}

fn reply(dispatch: Dispatch) -> ReplyFrame {
    match dispatch {
        Dispatch::Reply(reply) => reply,
        Dispatch::Show(_) => panic!("unexpected show effect"),
    }
}

fn owner() -> Owner {
    Owner::new(identity(), Some(offer())).unwrap()
}

fn grant(owner: &mut Owner, number: u64) -> ReturnTicket {
    let response = reply(
        owner
            .receive(request(number, Request::BeginReturn(offer().id)))
            .unwrap(),
    );
    match response.reply {
        Reply::ReturnGranted(ticket) => ticket,
        _ => panic!("grant missing"),
    }
}

fn committed() -> (Owner, ReturnTicket) {
    let mut owner = owner();
    let ticket = grant(&mut owner, 1);
    let response = reply(
        owner
            .receive(request(2, Request::CommitReturn(ticket)))
            .unwrap(),
    );
    assert_eq!(response.reply, Reply::ReturnCommitted(ticket));
    (owner, ticket)
}

fn granted_client() -> (Owner, ClientState, ReturnTicket) {
    let mut owner = owner();
    let mut client = ClientState::new(identity()).unwrap();
    client.accept_status(owner.status()).unwrap();
    let request = client
        .begin_return(id(1), offer().id, 7, Activity::Idle)
        .unwrap();
    let response = reply(owner.receive(request).unwrap());
    let ClientEvent::ReturnGranted(ticket) = client.receive(response).unwrap() else {
        panic!("client grant missing");
    };
    (owner, client, ticket)
}

fn completion() -> Completion {
    Completion {
        identity: identity(),
        current_package: identity().current_package,
        prepared: offer(),
        studio: ProcessObservation::Exited {
            pid: identity().studio_pid,
            code: 0,
        },
        supervisor: ProcessObservation::Exited {
            pid: identity().supervisor_pid,
            code: 0,
        },
        job: JobObservation::Inactive,
        journal: JournalObservation::Cleared,
        snapshot: SnapshotObservation::Unchanged,
    }
}

fn finalized() -> GracefulFinalization {
    GracefulFinalization {
        close: CloseDecision::Accepted,
        window: WindowEnd::DestroyedAfterAcceptedClose,
        message_loop: LoopEnd::Normal,
        drains: DrainState::Completed,
        app: AppEnd::Dropped,
    }
}

fn unchanged<T: std::fmt::Debug>(before: &str, after: &T) {
    assert_eq!(before, format!("{after:?}"), "rejection changed state");
}

fn unhex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks_exact(2)
        .map(|part| u8::from_str_radix(std::str::from_utf8(part).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn fixed_wire_golden_keeps_both_full_width_nonces_current_and_target_separate() {
    let packet = Packet::Status(owner().status());
    let golden = unhex(concat!(
        "504e4f574e4552000100c9000b0000001600000021000000",
        "0f0e0d0c0b0a09080706050403020100",
        "1f1e1d1c1b1a19181716151413121110",
        "1111111111111111111111111111111111111111111111111111111111111111",
        "0100000000000000",
        "2f2e2d2c2b2a29282726252423222120",
        "2222222222222222222222222222222222222222222222222222222222222222",
        "3736353433323130",
        "0000000000000000",
        "0100",
        "000000000000000000000000000000000000000000000000000000000000",
    ));
    assert_eq!(golden.len(), FRAME_LEN);
    assert_eq!(packet.encode().unwrap().as_slice(), golden);
    assert_eq!(Packet::decode(&golden).unwrap(), packet);
}

#[test]
fn all_message_variants_round_trip_and_no_frame_accepts_a_prefix_or_suffix() {
    let mut owner = owner();
    let ticket = grant(&mut owner, 1);
    let mut packets = vec![
        Packet::Request(request(1, Request::ShowManager)),
        Packet::Request(request(1, Request::BeginReturn(offer().id))),
        Packet::Request(request(2, Request::CancelReturn(ticket))),
        Packet::Request(request(2, Request::CommitReturn(ticket))),
    ];
    for response in [
        Reply::ManagerShown,
        Reply::ManagerUnavailable,
        Reply::ReturnGranted(ticket),
        Reply::ReturnCancelled(ticket),
        Reply::ReturnCommitted(ticket),
    ] {
        packets.push(Packet::Reply(ReplyFrame {
            identity: identity(),
            id: if matches!(response, Reply::ReturnGranted(_)) {
                id(1)
            } else {
                id(2)
            },
            reply: response,
        }));
    }
    for reason in [
        Rejection::Invalid,
        Rejection::ForeignLaunch,
        Rejection::Replayed,
        Rejection::Busy,
        Rejection::NoOffer,
        Rejection::WrongOffer,
        Rejection::WrongTicket,
        Rejection::WrongPhase,
        Rejection::Unavailable,
        Rejection::Exhausted,
        Rejection::StalePage,
        Rejection::IncompleteShutdown,
    ] {
        packets.push(Packet::Reply(ReplyFrame {
            identity: identity(),
            id: id(3),
            reply: Reply::Rejected(reason),
        }));
    }
    for availability in [
        Availability::Available,
        Availability::Busy,
        Availability::Unavailable,
    ] {
        packets.push(Packet::Status(StatusFrame {
            identity: identity(),
            revision: 7,
            availability,
            offer: if availability == Availability::Unavailable {
                None
            } else {
                Some(offer())
            },
        }));
    }
    for packet in packets {
        let raw = packet.encode().unwrap();
        assert_eq!(Packet::decode(&raw).unwrap(), packet);
        for length in 0..FRAME_LEN {
            assert_eq!(Packet::decode(&raw[..length]), Err(Error::Length));
        }
        let mut longer = raw.to_vec();
        longer.push(0);
        assert_eq!(Packet::decode(&longer), Err(Error::Length));
        longer.extend_from_slice(&raw);
        assert_eq!(Packet::decode(&longer), Err(Error::Length));
    }
}

#[test]
fn unknown_versions_tags_reserved_bytes_and_unused_payload_are_rejected() {
    let valid = Packet::Request(request(1, Request::ShowManager))
        .encode()
        .unwrap();
    for (at, byte) in [
        (0, b'X'),
        (8, 2),
        (9, 1),
        (96, 1),
        (112, 1),
        (144, 1),
        (152, 1),
        (160, 1),
        (162, 1),
        (191, 1),
    ] {
        let mut raw = valid;
        raw[at] = byte;
        assert!(Packet::decode(&raw).is_err(), "accepted mutation at {at}");
    }
    for tag in [0_u16, 5, 100, 107, 200, 202, u16::MAX] {
        let mut raw = valid;
        raw[10..12].copy_from_slice(&tag.to_le_bytes());
        assert_eq!(Packet::decode(&raw), Err(Error::Tag));
    }
    let mut raw = Packet::Reply(ReplyFrame {
        identity: identity(),
        id: id(1),
        reply: Reply::Rejected(Rejection::Busy),
    })
    .encode()
    .unwrap();
    raw[160..162].copy_from_slice(&13_u16.to_le_bytes());
    assert_eq!(Packet::decode(&raw), Err(Error::State));
}

#[test]
fn zero_identifiers_nonces_duplicate_pids_and_invalid_offers_are_rejected() {
    assert_eq!(RequestId::new(0), Err(Error::Identifier));
    assert_eq!(OfferId::new(0), Err(Error::Identifier));
    let valid = Packet::Status(owner().status()).encode().unwrap();
    for (at, count) in [
        (12, 4),
        (16, 4),
        (20, 4),
        (24, 16),
        (40, 16),
        (88, 8),
        (96, 16),
        (144, 8),
    ] {
        let mut raw = valid;
        raw[at..at + count].fill(0);
        assert!(Packet::decode(&raw).is_err(), "accepted zero field at {at}");
    }
    let mut identity = identity();
    identity.supervisor_pid = identity.owner_pid;
    assert_eq!(
        Owner::new(identity, Some(offer())).unwrap_err(),
        Error::Identity
    );
    let mut invalid = offer();
    invalid.sequence = 0;
    assert_eq!(
        Owner::new(self::identity(), Some(invalid)).unwrap_err(),
        Error::Offer
    );
    invalid = offer();
    invalid.package = self::identity().current_package;
    assert_eq!(
        Owner::new(self::identity(), Some(invalid)).unwrap_err(),
        Error::Offer
    );
}

#[test]
fn client_requires_exact_initial_status_and_rejects_stale_status_without_changes() {
    let mut client = ClientState::new(identity()).unwrap();
    assert_eq!(client.phase(), ClientPhase::Connecting);
    assert_eq!(client.show_manager(id(1)), Err(Rejection::Unavailable));
    assert_eq!(
        client.begin_return(id(1), offer().id, 7, Activity::Idle),
        Err(Rejection::Unavailable)
    );
    let initial = owner().status();
    for foreign in [
        LaunchIdentity {
            owner_pid: 44,
            ..identity()
        },
        LaunchIdentity {
            supervisor_pid: 44,
            ..identity()
        },
        LaunchIdentity {
            studio_pid: 44,
            ..identity()
        },
        LaunchIdentity {
            owner_nonce: 99,
            ..identity()
        },
        LaunchIdentity {
            launch_nonce: 99,
            ..identity()
        },
        LaunchIdentity {
            current_package: [9; 32],
            ..identity()
        },
    ] {
        let before = format!("{client:?}");
        assert_eq!(
            client.accept_status(StatusFrame {
                identity: foreign,
                ..initial
            }),
            Err(Rejection::ForeignLaunch)
        );
        unchanged(&before, &client);
    }
    client.accept_status(initial).unwrap();
    assert_eq!(client.phase(), ClientPhase::Attached);
    let before = format!("{client:?}");
    assert_eq!(client.accept_status(initial), Err(Rejection::Replayed));
    unchanged(&before, &client);
    let mut changed = offer();
    changed.sequence += 1;
    assert_eq!(
        client.accept_status(StatusFrame {
            revision: 2,
            offer: Some(changed),
            ..initial
        }),
        Err(Rejection::WrongOffer)
    );
    unchanged(&before, &client);
}

#[test]
fn show_stays_pending_until_the_actual_owned_window_is_observed() {
    let mut owner = owner();
    let Dispatch::Show(permit) = owner.receive(request(1, Request::ShowManager)).unwrap() else {
        panic!("ShowManager acknowledged before observing the window");
    };
    assert_eq!(permit.identity(), identity());
    assert_eq!(permit.request(), id(1));
    assert_eq!(owner.phase(), OwnerPhase::Showing(id(1)));
    let before = format!("{owner:?}");
    for observation in [
        ShowObservation::Visible {
            owner_pid: 99,
            hwnd: 7,
        },
        ShowObservation::Visible {
            owner_pid: identity().owner_pid,
            hwnd: 0,
        },
    ] {
        assert_eq!(
            owner.complete_show(&permit, observation),
            Err(Rejection::ForeignLaunch)
        );
        unchanged(&before, &owner);
    }
    let shown = owner
        .complete_show(
            &permit,
            ShowObservation::Visible {
                owner_pid: identity().owner_pid,
                hwnd: 777,
            },
        )
        .unwrap();
    assert_eq!(shown.reply, Reply::ManagerShown);
    assert_eq!(owner.phase(), OwnerPhase::Attached);
    let before = format!("{owner:?}");
    assert_eq!(
        owner.complete_show(
            &permit,
            ShowObservation::Visible {
                owner_pid: identity().owner_pid,
                hwnd: 777
            }
        ),
        Err(Rejection::WrongPhase)
    );
    unchanged(&before, &owner);
    assert_eq!(
        owner.finish(completion()),
        Err(CompletionError::NotCommitted)
    );
}

#[test]
fn foreign_stale_and_replayed_owner_requests_never_mutate_the_session() {
    let mut owner = owner();
    let begin = request(1, Request::BeginReturn(offer().id));
    let before = format!("{owner:?}");
    for foreign in [
        LaunchIdentity {
            owner_nonce: 99,
            ..identity()
        },
        LaunchIdentity {
            launch_nonce: 99,
            ..identity()
        },
        LaunchIdentity {
            studio_pid: 99,
            ..identity()
        },
        LaunchIdentity {
            current_package: [8; 32],
            ..identity()
        },
    ] {
        assert_eq!(
            owner.receive(RequestFrame {
                identity: foreign,
                ..begin
            }),
            Err(Rejection::ForeignLaunch)
        );
        unchanged(&before, &owner);
    }
    let ticket = grant(&mut owner, 1);
    let before = format!("{owner:?}");
    assert_eq!(owner.receive(begin), Err(Rejection::Replayed));
    unchanged(&before, &owner);
    let mut wrong = ticket;
    wrong.offer.sequence += 1;
    assert_eq!(
        owner.receive(request(2, Request::CommitReturn(wrong))),
        Err(Rejection::WrongTicket)
    );
    unchanged(&before, &owner);
    // The same request ID is still available after the failed foreign ticket.
    owner
        .receive(request(2, Request::CommitReturn(ticket)))
        .unwrap();
    assert_eq!(owner.phase(), OwnerPhase::AwaitingExit(ticket));
}

#[test]
fn cancellation_revokes_a_ticket_and_ordinary_exit_cannot_apply_a_saved_offer() {
    let mut owner = owner();
    let old = grant(&mut owner, 1);
    let cancelled = reply(
        owner
            .receive(request(2, Request::CancelReturn(old)))
            .unwrap(),
    );
    assert_eq!(cancelled.reply, Reply::ReturnCancelled(old));
    assert_eq!(
        owner.finish(completion()),
        Err(CompletionError::NotCommitted)
    );
    let before = format!("{owner:?}");
    assert_eq!(
        owner.receive(request(3, Request::CommitReturn(old))),
        Err(Rejection::WrongPhase)
    );
    unchanged(&before, &owner);
    let fresh = grant(&mut owner, 3);
    assert_ne!(old, fresh);
    let before = format!("{owner:?}");
    assert_eq!(
        owner.receive(request(4, Request::CommitReturn(old))),
        Err(Rejection::WrongTicket)
    );
    unchanged(&before, &owner);
    owner
        .receive(request(4, Request::CommitReturn(fresh)))
        .unwrap();
    assert_eq!(owner.finish(completion()).unwrap().ticket(), fresh);
}

#[test]
fn busy_missing_and_wrong_offers_never_grant_consent() {
    let mut owner = owner();
    owner.set_activity(Activity::Busy).unwrap();
    let before = format!("{owner:?}");
    assert_eq!(
        owner.receive(request(1, Request::BeginReturn(offer().id))),
        Err(Rejection::Busy)
    );
    unchanged(&before, &owner);
    // Showing the existing master is meaningful while it is busy.
    assert!(matches!(
        owner.receive(request(1, Request::ShowManager)),
        Ok(Dispatch::Show(_))
    ));
    let mut missing = Owner::new(identity(), None).unwrap();
    let before = format!("{missing:?}");
    assert_eq!(
        missing.receive(request(1, Request::BeginReturn(offer().id))),
        Err(Rejection::NoOffer)
    );
    unchanged(&before, &missing);
    let mut owner = self::owner();
    let before = format!("{owner:?}");
    assert_eq!(
        owner.receive(request(1, Request::BeginReturn(OfferId::new(7).unwrap()))),
        Err(Rejection::WrongOffer)
    );
    unchanged(&before, &owner);
}

#[test]
fn commit_is_consent_only_and_every_native_completion_boundary_is_required() {
    let (mut owner, ticket) = committed();
    assert_eq!(owner.phase(), OwnerPhase::AwaitingExit(ticket));
    let good = completion();
    let failures = [
        (
            Completion {
                identity: LaunchIdentity {
                    launch_nonce: 99,
                    ..identity()
                },
                ..good
            },
            CompletionError::ForeignLaunch,
        ),
        (
            Completion {
                current_package: [8; 32],
                ..good
            },
            CompletionError::CurrentChanged,
        ),
        (
            Completion {
                prepared: PreparedOffer {
                    sequence: offer().sequence + 1,
                    ..offer()
                },
                ..good
            },
            CompletionError::OfferChanged,
        ),
        (
            Completion {
                prepared: PreparedOffer {
                    package: [8; 32],
                    ..offer()
                },
                ..good
            },
            CompletionError::OfferChanged,
        ),
        (
            Completion {
                studio: ProcessObservation::Running { pid: 33 },
                ..good
            },
            CompletionError::StudioRunning,
        ),
        (
            Completion {
                studio: ProcessObservation::Exited { pid: 33, code: 1 },
                ..good
            },
            CompletionError::StudioFailed,
        ),
        (
            Completion {
                studio: ProcessObservation::Exited { pid: 99, code: 0 },
                ..good
            },
            CompletionError::ForeignLaunch,
        ),
        (
            Completion {
                supervisor: ProcessObservation::Running { pid: 22 },
                ..good
            },
            CompletionError::SupervisorRunning,
        ),
        (
            Completion {
                supervisor: ProcessObservation::Exited { pid: 22, code: 1 },
                ..good
            },
            CompletionError::SupervisorFailed,
        ),
        (
            Completion {
                supervisor: ProcessObservation::Exited { pid: 0, code: 0 },
                ..good
            },
            CompletionError::ForeignLaunch,
        ),
        (
            Completion {
                job: JobObservation::Active,
                ..good
            },
            CompletionError::JobActive,
        ),
        (
            Completion {
                journal: JournalObservation::Pending,
                ..good
            },
            CompletionError::JournalPending,
        ),
        (
            Completion {
                snapshot: SnapshotObservation::Changed,
                ..good
            },
            CompletionError::SnapshotChanged,
        ),
    ];
    let before = format!("{owner:?}");
    for (observed, expected) in failures {
        assert_eq!(owner.finish(observed), Err(expected));
        unchanged(&before, &owner);
    }
    owner.set_activity(Activity::Busy).unwrap();
    let before = format!("{owner:?}");
    assert_eq!(owner.finish(good), Err(CompletionError::Busy));
    unchanged(&before, &owner);
    owner.set_activity(Activity::Idle).unwrap();
    let permit = owner.finish(good).unwrap();
    assert_eq!(permit.identity(), identity());
    assert_eq!(permit.offer(), offer());
    assert_eq!(owner.phase(), OwnerPhase::Finalized);
    assert_eq!(owner.finish(good), Err(CompletionError::NotCommitted));
    assert_eq!(owner.status().availability, Availability::Unavailable);
}

#[test]
fn client_requires_same_page_idle_app_and_every_graceful_finalization_condition() {
    let (mut owner, mut client, _) = granted_client();
    let before = format!("{client:?}");
    assert_eq!(
        client.begin_closing(8, Activity::Idle),
        Err(Rejection::StalePage)
    );
    unchanged(&before, &client);
    assert_eq!(
        client.begin_closing(7, Activity::Busy),
        Err(Rejection::Busy)
    );
    unchanged(&before, &client);
    let permit = client.begin_closing(7, Activity::Idle).unwrap();
    assert_eq!(permit.page_generation(), 7);
    let good = finalized();
    let failures = [
        GracefulFinalization {
            close: CloseDecision::Cancelled,
            ..good
        },
        GracefulFinalization {
            close: CloseDecision::Blocked,
            ..good
        },
        GracefulFinalization {
            window: WindowEnd::StillOpen,
            ..good
        },
        GracefulFinalization {
            window: WindowEnd::UnexpectedDestroy,
            ..good
        },
        GracefulFinalization {
            message_loop: LoopEnd::Failed,
            ..good
        },
        GracefulFinalization {
            message_loop: LoopEnd::Running,
            ..good
        },
        GracefulFinalization {
            drains: DrainState::Pending,
            ..good
        },
        GracefulFinalization {
            drains: DrainState::Failed,
            ..good
        },
        GracefulFinalization {
            app: AppEnd::Alive,
            ..good
        },
    ];
    let before = format!("{client:?}");
    for observed in failures {
        assert_eq!(
            client.commit_return(id(2), &permit, observed),
            Err(Rejection::IncompleteShutdown)
        );
        unchanged(&before, &client);
    }
    let commit = client.commit_return(id(2), &permit, good).unwrap();
    assert_eq!(client.phase(), ClientPhase::CommitPending);
    let response = reply(owner.receive(commit).unwrap());
    assert_eq!(owner.phase(), OwnerPhase::AwaitingExit(permit.ticket()));
    assert_eq!(
        client.receive(response).unwrap(),
        ClientEvent::ReturnCommitted
    );
    assert_eq!(client.phase(), ClientPhase::Committed);
    assert_eq!(
        client.commit_return(id(3), &permit, good),
        Err(Rejection::WrongPhase)
    );
}

#[test]
fn cancelled_close_guard_cannot_commit_on_a_later_ordinary_close() {
    let (mut owner, mut client, _) = granted_client();
    let permit = client.begin_closing(7, Activity::Idle).unwrap();
    let cancel = client.cancel_return(id(2)).unwrap();
    assert_eq!(
        client
            .receive(reply(owner.receive(cancel).unwrap()))
            .unwrap(),
        ClientEvent::ReturnCancelled
    );
    assert_eq!(client.phase(), ClientPhase::Attached);
    let before = format!("{client:?}");
    assert_eq!(
        client.commit_return(id(3), &permit, finalized()),
        Err(Rejection::WrongPhase)
    );
    unchanged(&before, &client);
    assert_eq!(
        owner.finish(completion()),
        Err(CompletionError::NotCommitted)
    );
}

#[test]
fn delayed_grant_for_a_closed_page_can_only_be_cancelled() {
    let mut owner = owner();
    let mut client = ClientState::new(identity()).unwrap();
    client.accept_status(owner.status()).unwrap();
    let begin = client
        .begin_return(id(1), offer().id, 7, Activity::Idle)
        .unwrap();
    let before = format!("{client:?}");
    assert_eq!(client.abandon_page(8), Err(Rejection::StalePage));
    unchanged(&before, &client);
    assert_eq!(
        client.abandon_page(7).unwrap(),
        Abandonment::WaitingForGrant
    );
    assert!(matches!(
        client
            .receive(reply(owner.receive(begin).unwrap()))
            .unwrap(),
        ClientEvent::CancelRequired(_)
    ));
    assert_eq!(
        client.begin_closing(7, Activity::Idle),
        Err(Rejection::StalePage)
    );
    let cancel = client.cancel_return(id(2)).unwrap();
    assert_eq!(
        client
            .receive(reply(owner.receive(cancel).unwrap()))
            .unwrap(),
        ClientEvent::ReturnCancelled
    );
    assert_eq!(
        owner.finish(completion()),
        Err(CompletionError::NotCommitted)
    );
}

#[test]
fn foreign_stale_and_wrong_ticket_replies_cannot_change_client_state() {
    let mut owner = owner();
    let mut client = ClientState::new(identity()).unwrap();
    client.accept_status(owner.status()).unwrap();
    let begin = client
        .begin_return(id(1), offer().id, 7, Activity::Idle)
        .unwrap();
    let valid = reply(owner.receive(begin).unwrap());
    let Reply::ReturnGranted(ticket) = valid.reply else {
        panic!("grant missing");
    };
    let before = format!("{client:?}");
    let foreign_identity = LaunchIdentity {
        launch_nonce: 99,
        ..identity()
    };
    let foreign = ReturnTicket {
        identity: foreign_identity,
        ..ticket
    };
    assert_eq!(
        client.receive(ReplyFrame {
            identity: foreign_identity,
            reply: Reply::ReturnGranted(foreign),
            ..valid
        }),
        Err(Rejection::ForeignLaunch)
    );
    unchanged(&before, &client);
    let wrong = ReturnTicket {
        offer: PreparedOffer {
            sequence: offer().sequence + 1,
            ..offer()
        },
        ..ticket
    };
    assert_eq!(
        client.receive(ReplyFrame {
            reply: Reply::ReturnGranted(wrong),
            ..valid
        }),
        Err(Rejection::WrongTicket)
    );
    unchanged(&before, &client);
    let stale = ReturnTicket {
        begin: id(2),
        ..ticket
    };
    assert_eq!(
        client.receive(ReplyFrame {
            id: id(2),
            reply: Reply::ReturnGranted(stale),
            ..valid
        }),
        Err(Rejection::Replayed)
    );
    unchanged(&before, &client);
    client.receive(valid).unwrap();
    let before = format!("{client:?}");
    assert_eq!(client.receive(valid), Err(Rejection::WrongPhase));
    unchanged(&before, &client);
}

#[test]
fn tickets_and_close_permits_never_cross_launch_boundaries() {
    let (_, mut first, first_ticket) = granted_client();
    let first_close = first.begin_closing(7, Activity::Idle).unwrap();
    let second_identity = LaunchIdentity {
        launch_nonce: 99,
        ..identity()
    };
    let mut owner = Owner::new(second_identity, Some(offer())).unwrap();
    let mut second = ClientState::new(second_identity).unwrap();
    second.accept_status(owner.status()).unwrap();
    let begin = second
        .begin_return(id(1), offer().id, 7, Activity::Idle)
        .unwrap();
    second
        .receive(reply(owner.receive(begin).unwrap()))
        .unwrap();
    second.begin_closing(7, Activity::Idle).unwrap();
    let before = format!("{second:?}");
    assert_eq!(
        second.commit_return(id(2), &first_close, finalized()),
        Err(Rejection::ForeignLaunch)
    );
    unchanged(&before, &second);
    let before = format!("{owner:?}");
    let foreign = RequestFrame {
        identity: second_identity,
        id: id(2),
        request: Request::CommitReturn(first_ticket),
    };
    assert_eq!(Packet::Request(foreign).encode(), Err(Error::Identity));
    assert_eq!(owner.receive(foreign), Err(Rejection::Invalid));
    unchanged(&before, &owner);
}

#[test]
fn early_disconnect_revokes_consent_but_post_commit_eof_is_not_process_exit() {
    let mut early = owner();
    grant(&mut early, 1);
    early.peer_closed().unwrap();
    assert_eq!(early.phase(), OwnerPhase::Disconnected);
    assert_eq!(
        early.finish(completion()),
        Err(CompletionError::NotCommitted)
    );
    let (mut owner, ticket) = committed();
    let before = format!("{owner:?}");
    owner.peer_closed().unwrap();
    unchanged(&before, &owner);
    assert_eq!(owner.phase(), OwnerPhase::AwaitingExit(ticket));
    assert_eq!(
        owner.finish(Completion {
            studio: ProcessObservation::Running { pid: 33 },
            ..completion()
        }),
        Err(CompletionError::StudioRunning)
    );
    owner.finish(completion()).unwrap();
    let (mut revoked, _) = committed();
    revoked.disconnect().unwrap();
    assert_eq!(
        revoked.finish(completion()),
        Err(CompletionError::NotCommitted)
    );
}

#[test]
fn unavailable_status_and_show_failure_never_attach_a_ready_owner() {
    let mut owner = owner();
    let mut client = ClientState::new(identity()).unwrap();
    client.accept_status(owner.status()).unwrap();
    let request = client.show_manager(id(1)).unwrap();
    let Dispatch::Show(permit) = owner.receive(request).unwrap() else {
        panic!("show missing");
    };
    let response = owner
        .complete_show(&permit, ShowObservation::Unavailable)
        .unwrap();
    assert_eq!(
        client.receive(response).unwrap(),
        ClientEvent::ManagerUnavailable
    );
    assert_eq!(client.phase(), ClientPhase::Unavailable);
    assert_eq!(client.offer(), None);
    assert_eq!(client.availability(), Availability::Unavailable);
    assert_eq!(owner.phase(), OwnerPhase::Disconnected);
    let mut disconnected = ClientState::new(identity()).unwrap();
    disconnected.accept_status(owner.status()).unwrap();
    let before = format!("{disconnected:?}");
    assert_eq!(
        disconnected.accept_status(StatusFrame {
            revision: 99,
            ..self::owner().status()
        }),
        Err(Rejection::Unavailable)
    );
    unchanged(&before, &disconnected);
}

#[test]
fn request_sequence_never_wraps_and_terminal_states_cannot_be_reused() {
    let mut owner = owner();
    let Dispatch::Show(permit) = owner
        .receive(request(u64::MAX, Request::ShowManager))
        .unwrap()
    else {
        panic!("show missing");
    };
    owner
        .complete_show(
            &permit,
            ShowObservation::Visible {
                owner_pid: 11,
                hwnd: 7,
            },
        )
        .unwrap();
    let before = format!("{owner:?}");
    assert_eq!(
        owner.receive(request(1, Request::BeginReturn(offer().id))),
        Err(Rejection::Replayed)
    );
    unchanged(&before, &owner);
    let (mut owner, _) = committed();
    owner.finish(completion()).unwrap();
    let before = format!("{owner:?}");
    assert_eq!(
        owner.receive(request(3, Request::ShowManager)),
        Err(Rejection::Unavailable)
    );
    assert_eq!(
        owner.finish(completion()),
        Err(CompletionError::NotCommitted)
    );
    unchanged(&before, &owner);
}
