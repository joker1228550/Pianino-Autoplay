use super::*;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Default)]
struct Trace(Rc<RefCell<TraceState>>);
type TraceState = (Vec<[u8; 3]>, Option<usize>);
impl Sink for Trace {
    fn short(&mut self, message: Message) -> Result<(), String> {
        let mut state = self.0.borrow_mut();
        state.0.push(message.bytes());
        if state.1 == Some(state.0.len()) {
            Err("owned test driver failure".into())
        } else {
            Ok(())
        }
    }
}
fn msg(bytes: [u8; 3]) -> Message {
    Message::new(bytes).unwrap()
}

#[test]
fn pause_releases_only_owned_state_and_only_explicit_resume_can_send_again() {
    let trace = Trace::default();
    let mut session = Session::new(trace.clone(), Channels::new(1).unwrap());
    session.send(msg([0x90, 60, 90])).unwrap();
    assert_eq!(session.pause().unwrap().remaining_notes, 0);
    assert!(session.send(msg([0x90, 64, 80])).is_err());
    session.resume().unwrap();
    session.send(msg([0x90, 64, 80])).unwrap();
    assert_eq!(session.owned_notes(), 1);
    session.stop();
    assert!(session.resume().is_err());
    assert!(trace.0.borrow().0.contains(&[0x80, 60, 0]));
    assert!(trace.0.borrow().0.contains(&[0x80, 64, 0]));
}

#[test]
fn complete_channel_messages_preserve_program_pressure_and_bend_but_refuse_system_data() {
    for bytes in [[0xc3, 40, 0], [0xd3, 32, 0], [0xe3, 0, 64], [0x93, 60, 90]] {
        assert_eq!(Message::new(bytes).unwrap().bytes(), bytes);
    }
    for bytes in [
        [0xf0, 1, 2],
        [0xf8, 0, 0],
        [0x73, 60, 90],
        [0x93, 128, 1],
        [0xc3, 3, 1],
        [0xb3, 124, 0],
        [0xb3, 127, 0],
    ] {
        assert!(Message::new(bytes).is_err());
    }
    assert!(Channels::new(0).is_err());
    assert!(!Channels::new(1).unwrap().contains(16));
}

#[test]
fn repeated_notes_have_separate_owned_releases_and_never_emit_a_foreign_noteoff() {
    let trace = Trace::default();
    let mut session = Session::new(trace.clone(), Channels::new(1 << 3).unwrap());
    assert!(session.send(msg([0x94, 60, 100])).is_err());
    assert!(trace.0.borrow().0.is_empty());
    assert_eq!(
        session.send(msg([0x83, 61, 0])).unwrap(),
        Delivery::UnownedRelease
    );
    for _ in 0..3 {
        session.send(msg([0x93, 60, 100])).unwrap();
    }
    session.send(msg([0x93, 60, 0])).unwrap();
    assert_eq!(session.owned_notes(), 2);
    let start = trace.0.borrow().0.len();
    assert_eq!(
        session.stop(),
        StopReport {
            attempted: 8,
            failed: 0,
            remaining_notes: 0
        }
    );
    let output = &trace.0.borrow().0[start..];
    assert_eq!(&output[..2], &[[0x83, 60, 0]; 2]);
    assert!(output.iter().all(|bytes| bytes[0] & 15 == 3));
    assert!(!output.iter().any(|bytes| bytes[0] >= 0xf0));
    assert!(session.send(msg([0x93, 61, 100])).is_err());
    let count = trace.0.borrow().0.len();
    drop(session);
    assert_eq!(trace.0.borrow().0.len(), count);
}

#[test]
fn failed_attack_remains_possibly_owned_and_cleanup_releases_it_without_new_notes() {
    let trace = Trace::default();
    trace.0.borrow_mut().1 = Some(1);
    let mut session = Session::new(trace.clone(), Channels::new(2).unwrap());
    assert!(session.send(msg([0x91, 67, 90])).is_err());
    assert!(session.failed());
    assert_eq!(session.owned_notes(), 1);
    assert!(session.send(msg([0x91, 70, 90])).is_err());
    assert_eq!(trace.0.borrow().0.len(), 1);
    assert_eq!(session.stop().remaining_notes, 0);
    assert_eq!(trace.0.borrow().0[1], [0x81, 67, 0]);
}

#[test]
fn failed_release_retries_the_same_obligation_and_other_channels_still_stop() {
    let trace = Trace::default();
    let mut session = Session::new(trace.clone(), Channels::new(3).unwrap());
    session.send(msg([0x90, 60, 90])).unwrap();
    session.send(msg([0x91, 70, 90])).unwrap();
    trace.0.borrow_mut().1 = Some(3);
    assert_eq!(
        session.stop(),
        StopReport {
            attempted: 14,
            failed: 1,
            remaining_notes: 1
        }
    );
    let count = trace.0.borrow().0.len();
    let next = session.stop();
    assert_eq!(
        next,
        StopReport {
            attempted: 7,
            failed: 0,
            remaining_notes: 0
        }
    );
    assert!(
        trace.0.borrow().0[count..]
            .iter()
            .all(|bytes| bytes[0] & 15 == 0)
    );
}

#[test]
fn controller_only_routes_clean_only_their_reserved_used_channel() {
    let trace = Trace::default();
    let mut session = Session::new(trace.clone(), Channels::new(0xffff).unwrap());
    session.send(msg([0xb6, 64, 127])).unwrap();
    session.send(msg([0xc6, 40, 0])).unwrap();
    drop(session);
    let trace = &trace.0.borrow().0;
    assert_eq!(trace.len(), 8);
    assert!(trace.iter().all(|bytes| bytes[0] & 15 == 6));
    assert!(trace.contains(&[0xb6, 64, 0]));
    assert!(trace.contains(&[0xb6, 121, 0]));
}

#[test]
fn capacity_refuses_before_delivery_and_owned_all_notes_off_retires_counts() {
    let trace = Trace::default();
    let mut session = Session::new(trace.clone(), Channels::new(1).unwrap());
    for _ in 0..MAX_HELD {
        session.send(msg([0x90, 60, 1])).unwrap();
    }
    assert!(session.send(msg([0x90, 60, 1])).is_err());
    assert_eq!(trace.0.borrow().0.len(), usize::from(MAX_HELD));
    session.send(msg([0xb0, 123, 0])).unwrap();
    assert_eq!(session.owned_notes(), 0);
    assert_eq!(session.stop().attempted, 6);
}
