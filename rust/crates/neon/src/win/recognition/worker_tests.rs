//! Owned private process lifecycle; no inference model or audio is opened.
use super::*;
use std::io::Write;

#[test]
#[ignore = "child fixture selected only by the owned recognition worker test"]
fn recognition_worker_cancel_fixture() {
    // libtest's test-name prefix may still occupy the current stdout line.
    println!("\nstage=inference;done=1;total=2");
    std::io::stdout().flush().unwrap();
    thread::sleep(Duration::from_secs(30));
}

#[test]
fn native_recognition_forced_stop_reaps_private_inference_process_and_readers() {
    let args = [
        "--exact",
        "win::recognition::worker_tests::recognition_worker_cancel_fixture",
        "--ignored",
        "--nocapture",
        "--test-threads=1",
    ]
    .map(OsString::from)
    .to_vec();
    let worker = spawn_worker(
        std::env::current_exe().unwrap(),
        args,
        Job {
            id: "a".repeat(32),
            attempt: Some(1),
            phase: protocol::Phase::Running,
        },
        Engine::BasicPitch,
        Action::Run,
    )
    .unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while worker.progress.lock().unwrap().done != 1 && !worker.work.is_finished() {
        assert!(
            Instant::now() < until,
            "owned inference fixture did not start"
        );
        thread::yield_now();
    }
    assert_eq!(worker.progress.lock().unwrap().done, 1);
    let started = Instant::now();
    worker.stop.store(true, Ordering::Release);
    let error = worker.work.join().unwrap().unwrap_err();
    assert!(error.contains("Окно распознавания закрыто"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(5));
}
