use super::*;

fn edge(at_us: u64, code: u8, down: bool) -> KeyDeadline {
    KeyDeadline { at_us, code, down }
}

fn timing() -> Timing {
    Timing {
        mode: Profile::Reliable,
        hold_ms: 20,
        key_gap_ms: 12,
        modifier_lead_ms: 8,
        max_notes_per_burst: 128,
        burst_gap_ms: 6,
        ..Timing::default()
    }
}

fn plan(edges: &[KeyDeadline]) -> KeyPlan {
    KeyPlan::from_deadlines_with_timeline(edges, u64::from(RATE) * 5, timing(), Timeline::midi_only)
        .unwrap()
}

fn frame(at_us: u64) -> u64 {
    frames_ceil(at_us).unwrap()
}

#[test]
fn future_replacement_preserves_held_key_ack_minima_and_never_replays_the_prefix() {
    let original = [
        edge(0, SHIFT, true),
        edge(8_000, 30, true),
        edge(40_000, 30, false),
        edge(40_000, SHIFT, false),
        edge(80_000, 31, true),
        edge(120_000, 31, false),
    ];
    let replacement = [
        edge(0, SHIFT, true),
        edge(8_000, 30, true),
        edge(40_000, 30, false),
        edge(40_000, SHIFT, false),
        edge(80_000, 32, true),
        edge(120_000, 32, false),
    ];
    let mut driver = plan(&original).driver(20).unwrap();
    let mut sent = Vec::new();
    let mut advance = |driver: &mut Driver, at_us, now| {
        driver
            .advance(
                frame(at_us),
                || now,
                |key, edge| {
                    sent.push((key.0, edge));
                    Ok(())
                },
            )
            .unwrap();
    };
    advance(&mut driver, 0, 100);
    advance(&mut driver, 8_000, 108);
    let before = driver.stats();
    driver
        .replace_future(plan(&replacement), frame(40_000))
        .unwrap();
    assert_eq!(driver.stats(), before);
    assert_eq!(driver.held, (1u64 << SHIFT) | (1u64 << 30));
    assert_eq!(driver.down_at[30], Some(108));
    assert!(driver.logical_shift);

    // The new plan must not reset the acknowledged start of the old hold.
    advance(&mut driver, 40_000, 127);
    assert_eq!(driver.stats().delivered, 2);
    advance(&mut driver, 40_000, 128);
    assert_eq!(driver.stats().delivered, 4);
    // The old Shift release still imposes its physical eight-ms lead.
    advance(&mut driver, 80_000, 135);
    assert_eq!(driver.stats().delivered, 4);
    advance(&mut driver, 80_000, 136);
    advance(&mut driver, 120_000, 155);
    assert_eq!(driver.stats().delivered, 5);
    advance(&mut driver, 120_000, 156);
    assert!(driver.finished());
    assert_eq!(
        sent,
        [
            (42, Edge::Down),
            (30, Edge::Down),
            (30, Edge::Up),
            (42, Edge::Up),
            (32, Edge::Down),
            (32, Edge::Up)
        ]
    );
}

#[test]
fn replacement_keeps_the_previous_release_and_burst_ack_clocks() {
    let original = [
        edge(0, 30, true),
        edge(20_000, 30, false),
        edge(25_000, 31, true),
        edge(50_000, 31, false),
    ];
    let replacement = [
        edge(0, 30, true),
        edge(20_000, 30, false),
        edge(25_000, 30, true),
        edge(50_000, 30, false),
    ];
    let mut driver = plan(&original).driver(20).unwrap();
    driver.advance(0, || 100, |_, _| Ok(())).unwrap();
    driver
        .advance(frame(20_000), || 120, |_, _| Ok(()))
        .unwrap();
    driver
        .replace_future(plan(&replacement), frame(20_000))
        .unwrap();
    driver
        .advance(
            frame(25_000),
            || 131,
            |_, _| panic!("old key-up ACK still requires its complete 12-ms gap"),
        )
        .unwrap();
    let mut sent = Vec::new();
    for (at, now) in [(25_000, 132), (50_000, 152)] {
        driver
            .advance(
                frame(at),
                || now,
                |key, edge| {
                    sent.push((key.0, edge));
                    Ok(())
                },
            )
            .unwrap();
    }
    assert_eq!(sent, [(30, Edge::Down), (30, Edge::Up)]);
    assert!(driver.finished());

    let original = [
        edge(0, 30, true),
        edge(5_000, 31, true),
        edge(20_000, 30, false),
        edge(25_000, 31, false),
    ];
    let replacement = [
        edge(0, 30, true),
        edge(5_000, 32, true),
        edge(20_000, 30, false),
        edge(25_000, 32, false),
    ];
    let mut driver = plan(&original).driver(20).unwrap();
    driver.advance(0, || 100, |_, _| Ok(())).unwrap();
    driver.replace_future(plan(&replacement), 0).unwrap();
    driver
        .advance(
            frame(5_000),
            || 105,
            |_, _| panic!("replacement cannot erase the preceding six-ms burst gap"),
        )
        .unwrap();
    let mut sent = Vec::new();
    for (at, now) in [(5_000, 106), (20_000, 120), (25_000, 126)] {
        driver
            .advance(
                frame(at),
                || now,
                |key, edge| {
                    sent.push((key.0, edge));
                    Ok(())
                },
            )
            .unwrap();
    }
    assert_eq!(sent, [(32, Edge::Down), (30, Edge::Up), (32, Edge::Up)]);
    assert!(driver.finished());
}

#[test]
fn frozen_frontier_refuses_deletion_insertion_retiming_and_exact_boundary_edits_atomically() {
    let original = [
        edge(10_000, 30, true),
        edge(30_000, 30, false),
        edge(80_000, 31, true),
        edge(100_000, 31, false),
    ];
    let candidates = [
        vec![
            edge(10_000, 32, true),
            edge(30_000, 32, false),
            edge(80_000, 31, true),
            edge(100_000, 31, false),
        ],
        vec![
            edge(11_000, 30, true),
            edge(30_000, 30, false),
            edge(80_000, 31, true),
            edge(100_000, 31, false),
        ],
        vec![edge(80_000, 31, true), edge(100_000, 31, false)],
        vec![
            edge(10_000, 30, true),
            edge(15_000, 32, true),
            edge(25_000, 32, false),
            edge(30_000, 30, false),
            edge(80_000, 31, true),
            edge(100_000, 31, false),
        ],
        vec![
            edge(10_000, 30, true),
            edge(31_000, 30, false),
            edge(80_000, 31, true),
            edge(100_000, 31, false),
        ],
        vec![
            edge(10_000, 30, true),
            edge(30_000, 30, false),
            edge(30_000, 32, true),
            edge(50_000, 32, false),
            edge(80_000, 31, true),
            edge(100_000, 31, false),
        ],
    ];
    for candidate in candidates {
        let mut driver = plan(&original).driver(20).unwrap();
        let previous = driver.plan.events().to_vec();
        let stats = driver.stats();
        let timeline = driver.timeline();
        assert!(
            driver
                .replace_future(plan(&candidate), frame(30_000))
                .is_err()
        );
        assert_eq!(driver.plan.events(), previous);
        assert_eq!(driver.stats(), stats);
        assert_eq!(driver.timeline(), timeline);
        let mut sent = Vec::new();
        for event in &previous {
            driver
                .advance(
                    event.frame,
                    || 100 + event.frame * 1000 / u64::from(RATE),
                    |key, edge| {
                        sent.push((key.0 as u8, edge == Edge::Down));
                        Ok(())
                    },
                )
                .unwrap();
        }
        assert_eq!(sent, [(30, true), (30, false), (31, true), (31, false)]);
        assert!(driver.finished());
    }
}

#[test]
fn consumed_cursor_extends_the_callers_frontier_and_cannot_admit_a_past_edge() {
    let original = [edge(20_000, 30, true), edge(60_000, 30, false)];
    let mut driver = plan(&original).driver(20).unwrap();
    driver
        .advance(frame(21_000), || 100, |_, _| Ok(()))
        .unwrap();
    let previous = driver.plan.events().to_vec();
    let stats = driver.stats();
    let candidate = [
        edge(20_000, 30, true),
        edge(21_000, 32, true),
        edge(50_000, 32, false),
        edge(60_000, 30, false),
    ];
    assert!(driver.replace_future(plan(&candidate), 0).is_err());
    assert_eq!(driver.stats(), stats);
    assert_eq!(driver.plan.events(), previous);
    assert_eq!(driver.held, 1u64 << 30);
    let mut sent = Vec::new();
    driver
        .advance(
            frame(60_000),
            || 140,
            |key, edge| {
                sent.push((key.0, edge));
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(sent, [(30, Edge::Up)]);
    assert!(driver.finished());
}

#[test]
fn replacement_refuses_changed_source_lead_end_tail_vocal_or_physical_timing() {
    let edges = [edge(10_000, 30, true), edge(30_000, 30, false)];
    let frames = u64::from(RATE) * 5;
    let candidates = [
        KeyPlan::from_deadlines_with_timeline(&edges, frames + 1, timing(), Timeline::midi_only)
            .unwrap(),
        KeyPlan::from_deadlines_with_timeline(&edges, frames, timing(), |n| {
            Timeline::midi_only_with_lead(n, 441)
        })
        .unwrap(),
        KeyPlan::from_deadlines_with_timeline(&edges, frames, timing(), |n| {
            Timeline::midi_only_with_lead_and_tail(n, 0, 1)
        })
        .unwrap(),
        KeyPlan::from_deadlines_with_timeline(&edges, frames, timing(), |n| Timeline::new(n, n, 0))
            .unwrap(),
        KeyPlan::from_deadlines_with_timeline(
            &edges,
            frames,
            Timing {
                hold_ms: 15,
                ..timing()
            },
            Timeline::midi_only,
        )
        .unwrap(),
    ];
    let mut driver = plan(&edges).driver(20).unwrap();
    let events = driver.plan.events().to_vec();
    let stats = driver.stats();
    for candidate in candidates {
        assert!(driver.replace_future(candidate, 0).is_err());
        assert_eq!(driver.plan.events(), events);
        assert_eq!(driver.stats(), stats);
        assert_eq!(driver.timeline(), Timeline::midi_only(frames).unwrap());
        assert_eq!(driver.plan.timing, timing());
        assert!(!driver.failed);
    }
}

#[test]
fn paused_pending_restore_and_failed_owners_cannot_replace_the_schedule() {
    let edges = [edge(10_000, 30, true), edge(40_000, 30, false)];
    let mut driver = plan(&edges).driver(20).unwrap();
    driver.pause(100);
    assert!(driver.replace_future(plan(&edges), 0).is_err());
    assert!(driver.paused);
    driver.seek(frame(20_000)).unwrap();
    driver.resume();
    let stats = driver.stats();
    assert!(driver.replace_future(plan(&edges), frame(20_000)).is_err());
    assert_eq!(driver.stats(), stats);
    let mut restored = Vec::new();
    driver
        .advance(
            frame(20_000),
            || 120,
            |key, edge| {
                restored.push((key.0, edge));
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(restored, [(30, Edge::Down)]);

    let mut failed = plan(&edges).driver(20).unwrap();
    assert!(
        failed
            .advance(
                frame(31_000),
                || 100,
                |_, _| panic!("overdue attack must not be emitted")
            )
            .is_err()
    );
    let stats = failed.stats();
    assert!(failed.replace_future(plan(&edges), 0).is_err());
    assert_eq!(failed.stats(), stats);
    assert!(
        failed
            .advance(
                0,
                || panic!("terminal driver must not sample ACK time"),
                |_, _| panic!("replacement must not revive a failed driver")
            )
            .is_err()
    );
}

#[test]
fn replaced_future_retains_its_own_sparse_seek_masks_for_shifted_sustains() {
    let original: Vec<_> = (0..40u64)
        .flat_map(|i| {
            [
                edge(i * 100_000, 30, true),
                edge(i * 100_000 + 20_000, 30, false),
            ]
        })
        .collect();
    let mut replacement = original[..60].to_vec();
    replacement.push(edge(3_000_000, SHIFT, true));
    replacement.extend((30..40u64).flat_map(|i| {
        [
            edge(i * 100_000 + 8_000, 31, true),
            edge(i * 100_000 + 28_000, 31, false),
        ]
    }));
    replacement.push(edge(3_928_000, SHIFT, false));
    let mut driver = plan(&original).driver(20).unwrap();
    driver.advance(0, || 100, |_, _| Ok(())).unwrap();
    driver
        .advance(frame(20_000), || 120, |_, _| Ok(()))
        .unwrap();
    driver
        .replace_future(plan(&replacement), frame(2_950_000))
        .unwrap();
    driver.pause(1000);
    let target = frame(3_110_000);
    driver.seek(target).unwrap();
    assert_eq!(driver.stats().processed, SEEK_BLOCK);
    driver.resume();
    let mut restored = Vec::new();
    for now in [1000, 1008] {
        driver
            .advance(
                target,
                || now,
                |key, edge| {
                    restored.push((key.0, edge));
                    Ok(())
                },
            )
            .unwrap();
    }
    assert_eq!(restored, [(42, Edge::Down), (31, Edge::Down)]);
    assert_eq!(driver.stats().restored, 2);
}
