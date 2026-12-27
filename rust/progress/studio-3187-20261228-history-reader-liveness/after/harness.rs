//! Includes both production source files without changes. Fake archive IO uses
//! real barriers; the fake Win32 wake only forwards payload-free notifications.
#![allow(dead_code, non_snake_case)]
extern crate self as pianino_neon;
#[path = "queue_work.rs"]
pub mod queue_work;

use std::{
    collections::BTreeSet,
    sync::{Barrier, Mutex, OnceLock, atomic::{AtomicUsize, Ordering}, mpsc},
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Stats {
    started: Vec<u64>,
    workers: BTreeSet<String>,
    cancelled_reads: Vec<u64>,
}
struct Gate {
    first_entered: Barrier,
    first_release: Barrier,
    second_entered: Barrier,
    second_release: Barrier,
    active: AtomicUsize,
    max_active: AtomicUsize,
    stats: Mutex<Stats>,
    phase: mpsc::Sender<u8>,
    wake: mpsc::Sender<Wake>,
}
struct Wake { hwnd: isize, message: u32, wparam: usize, lparam: isize }
static GATE: OnceLock<Gate> = OnceLock::new();

fn fake_read(id: u64, cancelled: &std::sync::atomic::AtomicBool) -> Result<(), &'static str> {
    let gate = GATE.get().unwrap();
    let active = gate.active.fetch_add(1, Ordering::AcqRel) + 1;
    gate.max_active.fetch_max(active, Ordering::AcqRel);
    struct Active<'a>(&'a AtomicUsize);
    impl Drop for Active<'_> { fn drop(&mut self) { self.0.fetch_sub(1, Ordering::AcqRel); } }
    let _active = Active(&gate.active);
    {
        let mut stats = gate.stats.lock().unwrap();
        stats.started.push(id);
        stats.workers.insert(format!("{:?}", thread::current().id()));
    }
    match id {
        1 => { gate.first_entered.wait(); gate.first_release.wait(); }
        100 => { gate.second_entered.wait(); gate.second_release.wait(); }
        200 => panic!("expected injected archive read panic"),
        _ => {}
    }
    if cancelled.load(Ordering::Acquire) {
        gate.stats.lock().unwrap().cancelled_reads.push(id);
    }
    Ok(())
}

mod session {
    pub mod attempt_review {
        pub struct Receipt { pub id: u64 }
        pub struct Summary { pub id: u64 }
    }
}
mod host {
    use super::*;
    pub type Handle = isize;
    pub unsafe fn PostMessageW(hwnd: Handle, message: u32, wparam: usize, lparam: isize) -> i32 {
        GATE.get().unwrap().wake.send(Wake { hwnd, message, wparam, lparam }).unwrap();
        1
    }
    pub mod catalog {
        use std::{path::Path, sync::atomic::AtomicBool};
        pub struct Catalog { pub id: u64 }
        impl Catalog {
            pub fn read(root: &Path, cancelled: &AtomicBool) -> Result<Self, &'static str> {
                let id = root.to_str().unwrap().parse().unwrap();
                crate::fake_read(id, cancelled)?;
                Ok(Self { id })
            }
        }
        pub mod detail {
            use crate::session::attempt_review::{Receipt, Summary};
            use std::{path::Path, sync::atomic::AtomicBool};
            pub struct Opened { pub id: u64 }
            pub fn open_detail(root: &Path, receipt: &Receipt, rows: &[Summary], cancelled: &AtomicBool) -> Result<Opened, &'static str> {
                let id = root.to_str().unwrap().parse().unwrap();
                assert_eq!(receipt.id, id);
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].id, id);
                crate::fake_read(id, cancelled)?;
                Ok(Opened { id })
            }
        }
    }
    pub mod reader { include!("reader.rs"); }
    fn start(id: u64, revision: u64, hwnd: isize) -> reader::Job {
        reader::Job::start(id.to_string().into(), reader::Request::Catalog, revision, hwnd).unwrap()
    }
    fn wake(receiver: &mpsc::Receiver<Wake>, hwnd: isize) {
        let wake = receiver.recv_timeout(Duration::from_secs(5)).expect("published reply must wake UI");
        assert_eq!(wake.hwnd, hwnd);
        assert_eq!(wake.message, reader::READY);
        assert_eq!((wake.wparam, wake.lparam), (0, 0));
    }
    fn catalog_id(value: Result<reader::Update, &'static str>) -> u64 {
        match value.unwrap() { reader::Update::Catalog(value) => value.id, _ => panic!("wrong result kind") }
    }
    pub fn run(receiver: mpsc::Receiver<Wake>) -> u128 {
        let gate = GATE.get().unwrap();
        // Every start, close and reopen uses this same UI thread and reused HWND.
        let original = start(1, 1, 99);
        gate.first_entered.wait();
        let close_at = Instant::now();
        drop(original);
        let close_us = close_at.elapsed().as_micros();
        for id in 2..52 { drop(start(id, 1, 99)); }
        let mut newest = start(52, 1, 99);
        assert_eq!(newest.revision, 1); // reused revision is not result authority
        assert_eq!(gate.stats.lock().unwrap().started, vec![1]);
        assert_eq!(gate.active.load(Ordering::Acquire), 1);
        gate.phase.send(1).unwrap();
        let mut newest_result = None;
        // First wake belongs to retired read. Second belongs to newest read.
        for _ in 0..2 {
            wake(&receiver, 99);
            if let Some(value) = newest.poll() {
                assert!(newest_result.replace(catalog_id(value)).is_none());
            }
        }
        assert_eq!(newest_result, Some(52));
        assert!(newest.poll().is_none());
        drop(newest);

        // Explicit cancellation keeps its own terminal error; a newer Task
        // cannot receive the cancelled request's successfully computed value.
        let mut cancelled = start(100, 700, 100);
        gate.second_entered.wait();
        cancelled.cancel();
        let mut following = start(101, 701, 101);
        gate.phase.send(2).unwrap();
        wake(&receiver, 100);
        assert!(matches!(cancelled.poll(), Some(Err("Чтение истории прервано."))));
        assert!(cancelled.poll().is_none());
        wake(&receiver, 101);
        assert_eq!(following.revision, 701);
        assert_eq!(catalog_id(following.poll().expect("reply precedes wake")), 101);
        assert!(following.poll().is_none());
        drop(cancelled);
        drop(following);

        // A real panic through production catch_unwind still publishes one
        // terminal reply and wake, and the very same lane can read details next.
        let mut panicked = start(200, 900, 200);
        wake(&receiver, 200);
        assert!(matches!(panicked.poll(), Some(Err("Чтение истории прервано."))));
        assert!(panicked.poll().is_none());
        drop(panicked);
        let mut detail = reader::Job::start("201".into(), reader::Request::Detail {
            receipt: session::attempt_review::Receipt { id: 201 },
            rows: vec![session::attempt_review::Summary { id: 201 }],
        }, 901, 201).unwrap();
        wake(&receiver, 201);
        match detail.poll().expect("detail reply precedes wake").unwrap() {
            reader::Update::Detail(value) => assert_eq!(value.id, 201),
            _ => panic!("wrong final result kind"),
        }
        assert!(detail.poll().is_none());
        close_us
    }
}
fn main() {
    let (phase_tx, phase_rx) = mpsc::channel();
    let (wake_tx, wake_rx) = mpsc::channel();
    assert!(GATE.set(Gate {
        first_entered: Barrier::new(2), first_release: Barrier::new(2),
        second_entered: Barrier::new(2), second_release: Barrier::new(2),
        active: AtomicUsize::new(0), max_active: AtomicUsize::new(0),
        stats: Mutex::new(Stats::default()), phase: phase_tx, wake: wake_tx,
    }).is_ok());
    let gate = GATE.get().unwrap();
    let ui = thread::spawn(move || host::run(wake_rx));
    let first = phase_rx.recv_timeout(Duration::from_secs(5));
    let closed_and_reopened_before_release = first == Ok(1);
    gate.first_release.wait();
    assert!(closed_and_reopened_before_release, "UI close/reopen blocked on held archive read");
    let second = phase_rx.recv_timeout(Duration::from_secs(5));
    let cancel_and_queue_before_release = second == Ok(2);
    gate.second_release.wait();
    assert!(cancel_and_queue_before_release);
    let close_us = ui.join().unwrap();
    let stats = gate.stats.lock().unwrap();
    assert_eq!(stats.started, vec![1, 52, 100, 101, 200, 201]);
    assert_eq!(stats.cancelled_reads, vec![1, 100]);
    assert_eq!(stats.workers.len(), 1);
    assert_eq!(gate.max_active.load(Ordering::Acquire), 1);
    assert_eq!(gate.active.load(Ordering::Acquire), 0);
    println!("{{\n  \"test\": \"persistent production history reader lane\",\n  \"liveness_requirement_passed\": true,\n  \"close_and_reopen_completed_before_held_read_release\": true,\n  \"intermediate_close_reopen_requests\": 50,\n  \"archive_reads_started\": {:?},\n  \"cancelled_reads_observed\": {:?},\n  \"worker_threads\": {},\n  \"maximum_concurrent_archive_reads\": 1,\n  \"reused_hwnd_and_revision_kept_current_result_only\": true,\n  \"replaced_pending_requests_never_started\": true,\n  \"cancelled_late_result_rejected\": true,\n  \"terminal_reply_consumed_once\": true,\n  \"panic_terminal_woke_ui_and_lane_recovered\": true,\n  \"catalog_and_detail_share_worker\": true,\n  \"reply_available_when_its_wake_received\": true,\n  \"initial_close_duration_us_observed_only\": {close_us}\n}}", stats.started, stats.cancelled_reads, stats.workers.len());
}
