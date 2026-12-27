use super::*;
use std::cell::Cell;

#[test]
fn foreground_refusal_prevents_both_down_and_cleanup_up_dispatch() {
    for edge in [Edge::Down, Edge::Up] {
        let called = Cell::new(false);
        assert_eq!(
            dispatch(
                PhysicalKey(30),
                edge,
                || false,
                |_| {
                    called.set(true);
                    1
                },
            ),
            Delivery::Rejected
        );
        assert!(!called.get());
    }
}

#[test]
fn accepted_single_edge_is_not_erased_by_a_subsequent_target_revocation() {
    for edge in [Edge::Down, Edge::Up] {
        let current = Cell::new(true);
        let checks = Cell::new(0);
        let sends = Cell::new(0);
        let result = dispatch(
            PhysicalKey(30),
            edge,
            || {
                checks.set(checks.get() + 1);
                current.get()
            },
            |_| {
                sends.set(sends.get() + 1);
                current.set(false);
                1
            },
        );
        assert_eq!(result, Delivery::Accepted);
        assert!(!current.get());
        assert_eq!((checks.get(), sends.get()), (1, 1));
    }
}

#[test]
fn zero_dispatch_and_impossible_partial_counts_keep_distinct_facts() {
    for (count, expected) in [
        (0, Delivery::Rejected),
        (1, Delivery::Accepted),
        (2, Delivery::Partial),
        (u32::MAX, Delivery::Partial),
    ] {
        let sends = Cell::new(0);
        assert_eq!(
            dispatch(
                PhysicalKey(30),
                Edge::Down,
                || true,
                |_| {
                    sends.set(sends.get() + 1);
                    count
                },
            ),
            expected
        );
        assert_eq!(sends.get(), 1);
    }
}

#[test]
fn invalid_scan_is_rejected_before_foreground_or_native_dispatch() {
    for key in [0, 0x80, 0xe000, 0xffff] {
        assert_eq!(
            dispatch(
                PhysicalKey(key),
                Edge::Down,
                || panic!("invalid packet must not query the target"),
                |_| panic!("invalid packet must not dispatch"),
            ),
            Delivery::Rejected
        );
    }
}

#[test]
fn typed_dispatch_uses_one_exact_sdk_scan_packet_for_each_edge() {
    for (edge, flags) in [(Edge::Down, 8), (Edge::Up, 10)] {
        assert_eq!(
            dispatch(
                PhysicalKey(30),
                edge,
                || true,
                |input| {
                    assert_eq!(input.kind, 1);
                    // SAFETY: packet initialized the keyboard member.
                    let key = unsafe { input.data.keyboard };
                    assert_eq!(
                        (key.vk, key.scan, key.flags, key.time, key.extra),
                        (0, 30, flags, 0, 0)
                    );
                    1
                },
            ),
            Delivery::Accepted
        );
    }
}

#[test]
fn retained_capability_drop_and_failed_adoption_close_the_owned_handle() {
    use super::super::{
        GetCurrentProcessId, GetProcessId, OpenProcess, RetainedTarget, TargetToken,
    };
    for adopt in [false, true] {
        // A local process capability only. No window, hook or input is used.
        let pid = unsafe { GetCurrentProcessId() };
        let handle = unsafe { OpenProcess(0x0010_1000, 0, pid) };
        assert!(!handle.is_null());
        let retained = RetainedTarget {
            process: handle as usize,
            token: TargetToken {
                hwnd: 0,
                pid,
                thread: 0,
            },
        };
        assert_eq!(unsafe { GetProcessId(handle) }, pid);
        if adopt {
            assert!(retained.into_window().is_err());
        } else {
            drop(retained);
        }
        // A query cannot close/reuse a capability. Both ownership paths
        // must have released it, including the early HWND validation error.
        assert_eq!(unsafe { GetProcessId(handle) }, 0);
    }
}
