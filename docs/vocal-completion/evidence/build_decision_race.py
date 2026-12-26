"""Schedule a real concurrent Stop/fail at the production generation read.

The production Control and its terminal methods are unchanged. A fixture wraps
the real atomic StartGate to expose a deterministic checkpoint before its read.
The mutex probe observes whether the actual decision owns acceptance at that
checkpoint; it does not implement acceptance or modify the terminal result.
"""
from pathlib import Path
import subprocess
import sys

live, ui, output = map(Path, sys.argv[1:])
source = live.read_text()
decided = "struct TerminalDecision" in source
command = [sys.executable, str(Path(__file__).with_name("build_harness.py")),
           str(live), str(ui), str(output)]
if decided:
    command += ["--include-native-unit-tests"]
subprocess.run(command, check=True)
text = output.read_text().replace("use pianino_output::{StartGate, State};", "use pianino_output::State;")


def block(prefix):
    start = source.index(prefix)
    opening = source.index("{", start)
    depth, end = 1, opening + 1
    while depth:
        depth += (source[end] == "{") - (source[end] == "}")
        end += 1
    return source[start:end]


fixture = r'''
struct StartGate {
    inner: pianino_output::StartGate,
    before_check: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
}
impl StartGate {
    fn new() -> Self { Self { inner: pianino_output::StartGate::new(), before_check: Mutex::new(None) } }
    fn request(&self) -> u64 { self.inner.request() }
    fn cancel(&self) { self.inner.cancel(); }
    fn is_current(&self, id: u64) -> bool {
        let checkpoint = self.before_check.lock().unwrap().take();
        if let Some((arrived, resume)) = checkpoint {
            arrived.send(()).unwrap();
            resume.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        self.inner.is_current(id)
    }
}
fn request_at_checkpoint(control: &Control, ui_fault: bool) -> bool {
    if ui_fault { UI_REQUEST } else { STOP_REQUEST }
}
#[test]
fn terminal_request_at_generation_read_has_one_linearized_outcome() {
    use std::sync::mpsc;
    for ui_fault in [false, true] {
        let control = Arc::new(control(Snapshot::default()));
        let session = control.gate.request();
        let (arrived, at_generation_read) = mpsc::channel();
        let (resume, resumed) = mpsc::channel();
        *control.gate.before_check.lock().unwrap() = Some((arrived, resumed));
        let owner = Arc::clone(&control);
        let worker = thread::spawn(move || {
            let reason = Cell::new(EndReason::Completed);
            let result = owner.final_result(session, &reason, Ok(()));
            (reason.get(), result)
        });
        at_generation_read.recv_timeout(Duration::from_secs(3)).unwrap();
        let acceptance_locked = control.ACCEPTANCE_LOCK.try_lock().is_err();
        let (reported, accepted) = mpsc::channel();
        let requester = Arc::clone(&control);
        let request = thread::spawn(move || {
            let accepted = request_at_checkpoint(&requester, ui_fault);
            reported.send(accepted).unwrap();
            accepted
        });
        if !acceptance_locked {
            // The old production method exposes this gap. Complete the
            // accepted request before permitting its generation read.
            assert!(accepted.recv_timeout(Duration::from_secs(3)).unwrap());
        }
        resume.send(()).unwrap();
        let (reason, result) = worker.join().unwrap();
        let accepted = request.join().unwrap();
        if accepted && ui_fault {
            assert_eq!(result, Err("fixture UI fault at generation read".into()));
            assert_eq!(reason, EndReason::UiUnavailable);
        } else {
            assert_eq!(result, Ok(()));
            assert_eq!(reason, if accepted { EndReason::Cancelled } else { EndReason::Completed });
        }
    }
}
'''
fixture = fixture.replace("ACCEPTANCE_LOCK", "terminal" if decided else "failure")
fixture = fixture.replace("UI_REQUEST", 'control.fail("fixture UI fault at generation read")' + ("" if decided else "; true"))
fixture = fixture.replace("STOP_REQUEST", "control.stop()" + ("" if decided else "; true"))
text += fixture
if decided:
    for name in [
        "terminal_decision_serializes_concurrent_stop_and_failure_acceptance",
        "accepted_terminal_request_cancels_resources_outside_the_decision_lock",
        "decided_completion_rejects_ui_requests_while_receipt_work_is_pending",
    ]:
        text += "\n#[test]\n" + block(f"fn {name}(") + "\n"
output.write_text(text)
