use super::*;

#[test]
fn repeated_resume_restores_parameter_order_and_pedal_held_pairs_only() {
    let plan = plan(&[
        0, 0xb0, 0, 2, 0, 0xb0, 32, 3, 0, 0xc0, 68, 0, 0xb0, 101, 0, 0, 0xb0, 100, 0, 0, 0xb0, 6,
        12, 0, 0xb0, 96, 0, 0, 0xd0, 31, 0, 0x90, 60, 90, 2, 0xb0, 66, 127, 1, 0x80, 60, 8, 1,
        0x90, 64, 80, 2, 0x80, 64, 9, 20, 0xb0, 66, 0, 5, 0x90, 67, 70, 5, 0x80, 67, 10,
    ]);
    let f = Fixture::new();
    let log = record();
    let held_attacks = Cell::new(0);
    let pauses = Cell::new(0);
    f.play(
        &plan,
        0,
        &log,
        |message| {
            if message == [0x90, 60, 90] {
                held_attacks.set(held_attacks.get() + 1);
            }
            if message == [0x80, 64, 9] && pauses.get() == 0 {
                f.run.toggles.store(1, Release);
            }
            if message == [0x80, 60, 8] && held_attacks.get() == 2 && pauses.get() == 1 {
                f.run.toggles.store(3, Release);
            }
            Ok(())
        },
        |_, paused| {
            if paused {
                pauses.set(pauses.get() + 1);
                let token = f.run.toggles.load(Acquire);
                assert_eq!(f.run.applied.load(Acquire), token);
                f.run.toggles.store(token + 1, Release);
            }
        },
    )
    .unwrap();
    assert_eq!(pauses.get(), 2);
    assert_eq!(held_attacks.get(), 3);
    assert_eq!(notes(&log, 64), vec![[0x90, 64, 80], [0x80, 64, 9]]);
    assert_eq!(notes(&log, 67), vec![[0x90, 67, 70], [0x80, 67, 10]]);
    let messages = &log.borrow().messages;
    for start in messages
        .iter()
        .enumerate()
        .filter_map(|(i, &m)| (m == [0xb0, 0, 2]).then_some(i))
    {
        assert_eq!(
            &messages[start..start + 8],
            &[
                [0xb0, 0, 2],
                [0xb0, 32, 3],
                [0xc0, 68, 0],
                [0xb0, 101, 0],
                [0xb0, 100, 0],
                [0xb0, 6, 12],
                [0xb0, 96, 0],
                [0xd0, 31, 0],
            ]
        );
    }
    assert_eq!(messages.iter().filter(|&&m| m == [0xb0, 0, 2]).count(), 3);
}

#[test]
fn slider_scales_source_cc7_only_on_used_reserved_channels_and_pause_stays_silent() {
    let source = song(&[
        0, 0xff, 0x21, 1, 1, 0, 0x91, 48, 90, 0, 0xb2, 7, 80, 0, 0x92, 60, 90, 20, 0xb2, 7, 50, 20,
        0x82, 60, 9, 0, 0x81, 48, 0,
    ]);
    let unchanged = source.clone();
    let plan = Plan::prepare(&source, 1, Channels::new((1 << 2) | (1 << 3)).unwrap(), 100).unwrap();
    let f = Fixture::new();
    let log = record();
    let lowered = Cell::new(false);
    let paused_once = Cell::new(false);
    let paused_waits = Cell::new(0);
    let before_pause = Cell::new(0);
    f.play(
        &plan,
        0,
        &log,
        |message| {
            if message == [0xb2, 7, 20] && !paused_once.replace(true) {
                f.run.toggles.store(1, Release);
            }
            Ok(())
        },
        |_, paused| {
            if paused {
                paused_waits.set(paused_waits.get() + 1);
                if paused_waits.get() == 1 {
                    before_pause.set(log.borrow().messages.len());
                    f.volume.store(100, Release);
                } else {
                    assert_eq!(log.borrow().messages.len(), before_pause.get());
                    f.run.toggles.store(2, Release);
                }
            } else if !lowered.replace(true) {
                f.volume.store(40, Release);
            }
        },
    )
    .unwrap();
    assert_eq!(paused_waits.get(), 2);
    let log = log.borrow();
    assert!(log.messages.iter().all(|m| m[0] & 15 == 2));
    let volumes: Vec<_> = log
        .messages
        .iter()
        .filter_map(|m| (m[0] == 0xb2 && m[1] == 7).then_some(m[2]))
        .collect();
    assert_eq!(volumes, [65, 52, 32, 20, 100, 80, 50]);
    assert_eq!(source, unchanged);
}

#[test]
fn rapid_pause_resume_cannot_leave_half_the_used_channels_at_the_old_volume() {
    let source = song(&[
        0, 0x90, 60, 90, 0, 0x92, 64, 80, 20, 0x80, 60, 0, 0, 0x82, 64, 0,
    ]);
    let plan = Plan::prepare(&source, 0, Channels::new(5).unwrap(), 100).unwrap();
    let f = Fixture::new();
    let log = record();
    let changed = Cell::new(false);
    let interrupted = Cell::new(false);
    f.play(
        &plan,
        0,
        &log,
        |message| {
            if message == [0xb0, 7, 50] && !interrupted.replace(true) {
                // Both UI commands arrive between two channels' slider writes.
                f.run.toggles.store(2, Release);
            }
            Ok(())
        },
        |_, paused| {
            assert!(!paused);
            if !changed.replace(true) {
                f.volume.store(50, Release);
            }
        },
    )
    .unwrap();
    let log = log.borrow();
    for channel in [0, 2] {
        assert_eq!(
            log.messages
                .iter()
                .rev()
                .find(|m| m[0] == 0xb0 | channel && m[1] == 7),
            Some(&[0xb0 | channel, 7, 50])
        );
        assert_eq!(
            log.messages
                .iter()
                .filter(|m| m[0] == 0x90 | channel)
                .count(),
            1
        );
    }
    assert!(interrupted.get() && log.closed);
}

#[test]
fn possibly_delivered_note_failure_is_released_and_device_closes_before_error_return() {
    let plan = plan(&[
        0, 0x90, 60, 90, 10, 0x90, 64, 80, 10, 0x80, 60, 0, 0, 0x80, 64, 0,
    ]);
    let f = Fixture::new();
    let log = record();
    let error = f
        .play(
            &plan,
            0,
            &log,
            |message| {
                if message == [0x90, 60, 90] {
                    Err("endpoint write failed after possible delivery".into())
                } else {
                    Ok(())
                }
            },
            |_, _| {},
        )
        .unwrap_err();
    assert_eq!(error, "endpoint write failed after possible delivery");
    assert_eq!(notes(&log, 60), vec![[0x90, 60, 90], [0x80, 60, 0]]);
    assert!(notes(&log, 64).is_empty());
    assert!(log.borrow().closed && log.borrow().phase_at_close.unwrap().busy());
    assert_eq!(f.run.progress.load(Acquire) >> 1, 0);
}

#[test]
fn cleanup_failure_preserves_unresolved_count_and_disconnect_while_paused_is_observed() {
    let plan = plan(&[0, 0x90, 60, 90, 50, 0x80, 60, 0]);
    let f = Fixture::new();
    let log = record();
    let trace = Trace::new(31, 0, plan.channels());
    let error = drive(
        &plan,
        0,
        &f.run,
        &f.gate,
        &f.volume,
        || {
            Ok(Session::new(
                f.endpoint(&log, |message| {
                    if message == [0x90, 60, 90] {
                        f.gate.cancel();
                    }
                    if message == [0x80, 60, 0] {
                        Err("release failed".into())
                    } else {
                        Ok(())
                    }
                }),
                plan.channels(),
            ))
        },
        clock(|_, _| {}),
        Some(&trace),
    )
    .unwrap_err();
    assert!(error.contains("незавершённых нот 1"));
    assert_eq!(
        notes(&log, 60),
        vec![[0x90, 60, 90], [0x80, 60, 0], [0x80, 60, 0]]
    );
    assert!(log.borrow().closed);
    assert_eq!((trace.metric(2, 0), trace.metric(3, 0)), (1, 1));

    let f = Fixture::new();
    let log = record();
    let error = f
        .play(
            &plan,
            0,
            &log,
            |message| {
                if message == [0x90, 60, 90] {
                    f.run.toggles.store(1, Release);
                }
                Ok(())
            },
            |_, paused| {
                if paused {
                    log.borrow_mut().healthy = false;
                }
            },
        )
        .unwrap_err();
    assert!(error.contains("Соединение"));
    assert!(log.borrow().closed);
    assert_eq!(log.borrow().phase_at_close, Some(Phase::Paused));
    assert_eq!(notes(&log, 60), vec![[0x90, 60, 90], [0x80, 60, 0]]);
}

#[test]
fn diagnostic_trace_records_actual_session_messages_and_final_owned_cleanup() {
    let plan = plan(&[0, 0x90, 60, 90, 12, 0x80, 60, 9]);
    let f = Fixture::new();
    let trace = Arc::new(Trace::new(0xffff_fe01, 0, plan.channels()));
    assert!(f.run.trace.set(trace.clone()).is_ok());
    drive(
        &plan,
        0,
        &f.run,
        &f.gate,
        &f.volume,
        || {
            Ok(Session::new(
                trace::TraceSink(trace.clone()),
                plan.channels(),
            ))
        },
        clock(|_, _| {}),
        Some(&trace),
    )
    .unwrap();
    assert_eq!(
        (trace.metric(2, 0), trace.metric(3, 0), trace.metric(4, 0)),
        (1, 0, 0)
    );
    assert_eq!(
        (trace.metric(5, 0), trace.metric(6, 0), trace.metric(7, 0)),
        (0, 1, 0xffff_fe01)
    );
    let messages: Vec<_> = (0..trace.metric(0, 0) as usize)
        .map(|i| trace.metric(1, i) as u32)
        .collect();
    assert!(messages.contains(&Message::new([0x90, 60, 90]).unwrap().packed()));
    assert!(messages.contains(&Message::new([0x80, 60, 9]).unwrap().packed()));
    assert_eq!(
        messages.last(),
        Some(&Message::new([0xd0, 0, 0]).unwrap().packed())
    );
    assert_eq!(trace.metric(1, messages.len()), -1);
    assert_eq!(f.run.read().0, Phase::Finished);
}
