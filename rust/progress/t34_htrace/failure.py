"""Bounded observations made before diagnostic failure cleanup starts."""
import ctypes as C
from ctypes import wintypes as W
import time

METRICS = (133, 135, 137, 984, 985, 986, 987, 988, 989, 990)
METRIC_MESSAGE = 0x8152
METRIC_BUDGET_MS = 3000
METRIC_TIMEOUT_MS = 250


def error_text(error):
    return f"{type(error).__name__}: {error}"[:1024]


def ownership(proof):
    host = proof.host
    if host is None:
        return {"status": "unavailable", "reason": "Studio was not launched"}
    pid = host.process.pid
    result = {"status": "observed", "pid": pid, "exit_code": host.process.poll(),
              "owner_hwnd": int(host.main or 0), "retained_pid": 0, "window_pid": 0,
              "window_thread": 0, "owner_exists": False, "owner_enabled": False,
              "ownership_verified": False}
    if proof.handle:
        result["retained_pid"] = int(proof.ui.process_id(proof.handle) or 0)
    if host.main:
        result["owner_exists"] = bool(proof.ui.is_window(host.main))
        if result["owner_exists"]:
            window_pid = W.DWORD()
            result["window_thread"] = int(proof.ui.pid(host.main, C.byref(window_pid)) or 0)
            result["window_pid"] = window_pid.value
            result["owner_enabled"] = bool(proof.ui.enabled(host.main))
    result["ownership_verified"] = (result["exit_code"] is None
        and result["retained_pid"] == result["window_pid"] == pid
        and result["owner_exists"] and result["window_thread"] > 0)
    return result


def metric_batch(proof, state, clock=time.monotonic):
    result = {"status": "skipped", "message": METRIC_MESSAGE, "budget_ms": METRIC_BUDGET_MS,
              "per_message_timeout_ms": METRIC_TIMEOUT_MS, "max_requests": len(METRICS),
              "rows": []}
    if not state.get("ownership_verified"):
        result["reason"] = "original live HWND/PID/handle ownership was not verified"
        return result
    debugger = proof.debugger
    if debugger is not None and not debugger.closed and not debugger.running:
        result["reason"] = "debugger has not resumed Studio"
        return result
    start = clock()
    deadline = start + METRIC_BUDGET_MS / 1000
    result["status"] = "observed"
    for key in METRICS:
        remaining = int((deadline - clock()) * 1000)
        if remaining <= 0 or proof.host.process.poll() is not None:
            result["status"] = "bounded-stop"
            break
        timeout = min(METRIC_TIMEOUT_MS, remaining)
        value = C.c_size_t()
        begin = clock()
        ok = bool(proof.ui.send(state["owner_hwnd"], METRIC_MESSAGE, key, 0,
                                0x2, timeout, C.byref(value)))
        row = {"metric": key, "timeout_ms": timeout, "ok": ok,
               "elapsed_ms": round((clock() - begin) * 1000)}
        if ok:
            row["value"] = C.c_ssize_t(value.value).value
        else:
            row["win32_error"] = getattr(C, "get_last_error", lambda: 0)()
        result["rows"].append(row)
        if not ok:
            result["status"] = "message-failed"
            break
    result["elapsed_ms"] = round((clock() - start) * 1000)
    return result


def observe_failure(proof):
    """Observe one failure; never run a UIA action or replace its exception."""
    report = {"schema": "pianino.t34-htrace-failure.v1", "phase": "before-cleanup",
              "diagnostic_only": True, "full_T34_accepted": False,
              "original_error": proof.evidence["trace_error"], "errors": [],
              "uia_requests_added": 0, "failure_checkpoints_attempted": 0,
              "normal_detach": False}
    proof.evidence["failure_observation"] = report
    if proof.client:
        report["client_pid"] = proof.client.process.pid
        report["client_exit_code"] = proof.client.process.poll()
        report["last_response"] = getattr(proof.client, "last_response", None)
        commands = proof.client.evidence["commands"]
        report["last_command"] = commands[-1] if commands else None
    try:
        report["ownership"] = ownership(proof)
    except BaseException as error:
        report["ownership"] = {"status": "unavailable", "error": error_text(error)}
    try:
        report["native_metrics"] = metric_batch(proof, report["ownership"])
    except BaseException as error:
        report["native_metrics"] = {"status": "unavailable", "error": error_text(error)}
    # Persist the pre-abort observation even if the subsequent debugger
    # operation fails. The normal finally path still owns process cleanup.
    proof.save()
    debugger = proof.debugger
    if (debugger is None or debugger.closed or not debugger.running
            or not report["ownership"].get("ownership_verified")
            or debugger.reader_error is not None or debugger.process.poll() is not None):
        report["debugger_observation"] = "skipped: no verified live resumed debugger target"
        return report
    report["failure_checkpoints_attempted"] = 1
    try:
        frame = debugger.checkpoint("failure_observed", ["!htrace -diff", "!handle 0 1"])
        report["debugger_observation"] = {"file": frame["file"], "sha256": frame["sha256"],
                                           "pid": frame["pid"]}
        # No native SendMessage/UIA calls while stopped. finish adds only the
        # existing disable/detach protocol, then verifies the target is alive.
        debugger.finish()
        report["normal_detach"] = True
    except BaseException as error:
        report["errors"].append(error_text(error))
    return report
