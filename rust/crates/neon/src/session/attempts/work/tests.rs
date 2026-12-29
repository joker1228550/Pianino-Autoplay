use super::*;
use crate::session::attempts::{self, HEADER, Journal, Row};
use std::{
    fs,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(5);

struct Roots(PathBuf);
impl Roots {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!(
            "pianino-history-{name}-{}-{}",
            std::process::id(),
            attempts::clock()
        )))
    }
    fn profile(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Roots {
    fn drop(&mut self) {
        drain_writes_on_shutdown();
        take_write_failure();
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fields(name: &str) -> Vec<String> {
    vec![name.into(); HEADER.split(';').count() - 3]
}

fn count(root: &std::path::Path) -> usize {
    attempts::load(&root.join("practice.pnh"))
        .unwrap()
        .unwrap()
        .len()
}

fn paused(root: PathBuf) -> (Journal, SyncSender<()>) {
    let (started, entered) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    let mut journal = Journal::open(root, move || {
        started.send(()).unwrap();
        blocked.recv_timeout(WAIT).unwrap();
    })
    .unwrap();
    journal.request_clear(None).unwrap();
    entered.recv_timeout(WAIT).unwrap();
    (journal, release)
}

fn idle() {
    let deadline = Instant::now() + WAIT;
    while writes_busy() {
        assert!(
            Instant::now() < deadline,
            "history publisher did not finish"
        );
        thread::yield_now();
    }
}

#[test]
fn replacement_cannot_bypass_the_eight_queued_bound_or_redirect_accepted_profiles() {
    let roots = Roots::new("bounded");
    let (gate, release) = paused(roots.profile("gate"));
    drop(gate);
    for i in 0..QUEUED {
        let root = roots.profile(if i % 2 == 0 { "old" } else { "new" });
        let mut owner = Journal::open(root, || {}).unwrap();
        owner
            .append(fields(&format!("accepted-{i}")), vec![i as u8])
            .unwrap();
        drop(owner);
    }
    let mut extra = Journal::open(roots.profile("rejected"), || {}).unwrap();
    assert_eq!(extra.append(fields("rejected"), vec![]), Err(BUSY));
    let before = extra.preview_id;
    assert_eq!(extra.request_clear(None), Err(BUSY));
    assert_eq!(
        extra.preview_id, before,
        "rejected Preview cannot replace the last admitted identity"
    );
    assert!(!extra.busy());
    assert!(writes_busy());
    drop(extra);
    release.send(()).unwrap();
    drain_writes_on_shutdown();
    assert_eq!(count(&roots.profile("old")), QUEUED / 2);
    assert_eq!(count(&roots.profile("new")), QUEUED / 2);
    assert!(!roots.profile("rejected").exists());
    assert!(!writes_busy() && !write_failure_pending());
}

#[test]
fn retired_clear_keeps_its_exact_profile_and_refuses_an_intervening_accepted_append() {
    let roots = Roots::new("clear-order");
    let old = roots.profile("old");
    let seed = Row {
        id: 1,
        fields: vec!["seed".into(); HEADER.split(';').count() - 1],
    };
    attempts::save(&old, seed).unwrap();
    let token = attempts::preview(&old).unwrap();
    let (mut owner, release) = paused(old.clone());
    owner
        .append(fields("new accepted result"), vec![1])
        .unwrap();
    owner.request_clear(Some(token)).unwrap();
    drop(owner);
    let mut next = Journal::open(roots.profile("next"), || {}).unwrap();
    next.append(fields("other profile"), vec![2]).unwrap();
    drop(next);
    release.send(()).unwrap();
    drain_writes_on_shutdown();
    assert_eq!(
        count(&old),
        2,
        "a stale confirmation cannot erase newer history"
    );
    assert_eq!(count(&roots.profile("next")), 1);
    assert!(
        write_failure_pending(),
        "lost receivers must not hide a failed clear"
    );
    assert!(!close_guard());
    assert!(take_write_failure().unwrap().contains("История изменилась"));
    assert!(close_guard());
}

#[test]
fn failed_abandoned_writes_keep_one_report_and_revoke_deferred_close() {
    let roots = Roots::new("failed");
    fs::create_dir_all(&roots.0).unwrap();
    let blocked_root = roots.profile("file");
    fs::write(&blocked_root, b"not a directory").unwrap();
    let (mut owner, release) = paused(blocked_root.clone());
    owner.append(fields("first"), vec![]).unwrap();
    owner.append(fields("second"), vec![]).unwrap();
    drop(owner);
    assert!(!close_guard());
    assert!(close_pending());
    assert!(Journal::open(roots.profile("late"), || {}).is_none());
    release.send(()).unwrap();
    idle();
    assert!(!take_close_ready());
    assert!(!close_guard());
    drain_writes_on_shutdown();
    let failure = take_write_failure().expect("accepted I/O errors vanished with the receiver");
    assert!(failure.contains("2. Первая ошибка: История не сохранена"));
    assert!(!take_close_ready());
    assert!(!write_failure_pending());
    assert!(close_guard(), "a later explicit close is a new decision");
    assert_eq!(fs::read(blocked_root).unwrap(), b"not a directory");
}

#[test]
fn successful_close_waits_for_retired_history_and_consumes_intent_once() {
    let roots = Roots::new("close");
    let (mut owner, release) = paused(roots.profile("old"));
    owner.append(fields("accepted"), vec![]).unwrap();
    drop(owner);
    assert!(!close_guard());
    assert!(close_pending());
    assert!(!take_close_ready());
    release.send(()).unwrap();
    idle();
    assert!(take_close_ready());
    assert!(!take_close_ready());
    assert!(close_guard());
    assert_eq!(count(&roots.profile("old")), 1);
}

#[test]
fn cancelled_close_does_not_turn_later_history_success_into_an_exit() {
    let roots = Roots::new("cancel-close");
    let (mut owner, release) = paused(roots.profile("old"));
    owner.append(fields("accepted"), vec![]).unwrap();
    drop(owner);
    assert!(!close_guard());
    cancel_close_request();
    release.send(()).unwrap();
    idle();
    assert!(!take_close_ready());
    assert!(!close_pending());
    assert_eq!(count(&roots.profile("old")), 1);
}

struct Finished(SyncSender<()>);
impl Drop for Finished {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

#[cfg(windows)]
fn bounded_tls_child() -> bool {
    use std::process::{Command, Stdio};
    const CHILD: &str = "PIANINO_HISTORY_TLS_CHILD";
    if std::env::var_os(CHILD).is_some_and(|value| value == "1") {
        return false;
    }
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "session::attempts::work::tests::ui_thread_tls_drop_never_joins_but_accepted_history_still_drains",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let timed_out = loop {
        if child.try_wait().unwrap().is_some() {
            break false;
        }
        if Instant::now() >= deadline {
            // A reintroduced join under Windows' loader lock must fail this
            // owned subprocess instead of hanging the complete native suite.
            child
                .kill()
                .expect("terminate owned history TLS regression");
            break true;
        }
        thread::sleep(Duration::from_millis(5));
    };
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !timed_out,
        "history TLS child exceeded 15s: {stdout}\n{stderr}"
    );
    assert!(
        output.status.success(),
        "history TLS child failed: {stdout}\n{stderr}"
    );
    assert!(stdout.contains("running 1 test"));
    assert!(stdout.contains("HISTORY_TLS_EXIT owner_joined_before_release=true saved_attempts=1"));
    true
}

#[test]
fn ui_thread_tls_drop_never_joins_but_accepted_history_still_drains() {
    #[cfg(windows)]
    if bounded_tls_child() {
        return;
    }
    let roots = Roots::new("tls");
    let root = roots.profile("old");
    let target = root.clone();
    let (started, entered) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    let (finished, ended): (_, Receiver<()>) = mpsc::sync_channel(1);
    let finished = Finished(finished);
    let ui = thread::spawn(move || {
        let (notified, received) = mpsc::sync_channel(1);
        let mut owner = Journal::open(target, move || {
            let _keep = &finished;
            notified.send(()).unwrap();
            blocked.recv_timeout(WAIT).unwrap();
        })
        .unwrap();
        owner.request_clear(None).unwrap();
        received.recv_timeout(WAIT).unwrap();
        owner
            .append(fields("accepted before TLS teardown"), vec![])
            .unwrap();
        drop(owner);
        started.send(()).unwrap();
        // The still-blocked publisher must outlive this TLS destructor.
    });
    entered.recv_timeout(WAIT).unwrap();
    let before = Instant::now();
    ui.join().unwrap();
    assert!(
        before.elapsed() < Duration::from_secs(1),
        "TLS teardown waited for history I/O"
    );
    assert!(!root.exists());
    release.send(()).unwrap();
    ended.recv_timeout(WAIT).unwrap();
    assert_eq!(count(&root), 1);
    println!("HISTORY_TLS_EXIT owner_joined_before_release=true saved_attempts=1");
}

#[test]
fn notification_panic_cannot_cancel_the_next_accepted_publication() {
    let roots = Roots::new("wake-panic");
    let root = roots.profile("old");
    let (started, entered) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    let mut owner = Journal::open(root.clone(), move || {
        started.send(()).unwrap();
        blocked.recv_timeout(WAIT).unwrap();
        panic!("notification has no cancellation authority");
    })
    .unwrap();
    owner.request_clear(None).unwrap();
    entered.recv_timeout(WAIT).unwrap();
    owner.append(fields("after wake panic"), vec![]).unwrap();
    owner.export().unwrap();
    drop(owner);
    release.send(()).unwrap();
    drain_writes_on_shutdown();
    assert_eq!(count(&root), 1);
    assert_eq!(
        fs::read_dir(root)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "csv"))
            .count(),
        1
    );
    assert!(!write_failure_pending());
}
