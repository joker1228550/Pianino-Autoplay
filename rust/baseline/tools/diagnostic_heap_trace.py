#!/usr/bin/env python3
"""Opt-in PID-only heap ETW beside the exact retained fifty-cycle workload."""
import argparse
import ctypes as C
import os
from pathlib import Path
import queue
import re
import secrets
import subprocess
import sys
import threading
import time

from diagnostic_heap_receipt import (
    BOUNDS, COLLECTOR_FILES, MAX_CAPTURE_SECONDS, MAX_ETL, SCHEMA,
    build_reports, calibration, canonical, parse, pin, read_events,
    require, row_hash, snapshot_provenance, verify, verify_xperf_help,
)
from diagnostic_object_census import FileTime, Native
from diagnostic_object_census_receipt import WORKLOAD_FILES, source_pins

ROOT = Path(__file__).resolve().parents[3]


def write(path, value):
    Path(path).write_bytes(canonical(value) + b"\n")


def environment():
    # Symbol downloads and implicit paths are unnecessary for raw stack capture.
    excluded = {"_NT_SYMBOL_PATH", "_NT_ALT_SYMBOL_PATH", "_NT_EXECUTABLE_IMAGE_PATH"}
    return {key: value for key, value in os.environ.items() if key.upper() not in excluded}


def command(args, folder, label, timeout=15):
    folder = Path(folder)
    out, err = folder / (label + ".stdout"), folder / (label + ".stderr")
    args = list(map(str, args))
    started = time.monotonic_ns()
    with (folder / "heap-commands.jsonl").open("ab") as log:
        log.write(canonical(dict(label=label, args=args, started_ns=started)) + b"\n")
    with out.open("xb") as output, err.open("xb") as error:
        child = subprocess.Popen(args, stdin=subprocess.DEVNULL,
            stdout=output, stderr=error, env=environment(), close_fds=True)
        try:
            child.wait(timeout=timeout)
        except BaseException:
            child.kill()
            child.wait(timeout=3)
            raise
    require(out.stat().st_size + err.stat().st_size <= 1024 * 1024, "bounded command output")
    require(child.returncode == 0, "diagnostic command failed: " + label)
    # Installed WPT builds print successful help (and some status output) to
    # stderr. Keep both original streams, but inspect both after checking the
    # actual exit code. Stderr content alone is neither success nor failure.
    return "\n".join(path.read_text(encoding="utf-8", errors="replace")
                     for path in (out, err))


def logger_blocks(raw):
    result, current = {}, None
    for line in raw.splitlines():
        if ":" not in line:
            continue
        key, value = [part.strip() for part in line.split(":", 1)]
        if key == "Logger Name":
            require(value not in result, "duplicate logger identity")
            current = result[value] = {}
        elif current is not None:
            require(key not in current, "duplicate logger property")
            current[key] = value
    return result


def owned_logger(blocks, name, expected_file, pid, check_loss=True):
    row = blocks.get(name)
    require(row is not None, "owned private logger absent")
    file = Path(row.get("Log Filename", "")).resolve()
    expected = Path(expected_file).resolve()
    require(file in (expected, expected.with_name(expected.name + "_" + str(pid))),
            "logger file does not belong to this observation")
    if check_loss:
        require(all(row.get(key) == "0" for key in
                    ("Events Lost", "Log Buffers Lost", "Real Time Buffers Lost")),
                "owned ETW session lost events/buffers")
        require("Sequential" in row.get("Log File Mode", "")
                and "Circular" not in row.get("Log File Mode", ""), "trace is not sequential")
        require(all(row.get(key) == value for key, value in
                    (("Buffer Size", "1024"), ("Minimum Buffers", "16"),
                     ("Maximum Buffers", "16"), ("Maximum File Size", "256"))),
                "actual private trace bounds differ")
    return file


class Clock:
    def __init__(self):
        kernel = C.WinDLL("kernel32", use_last_error=True)
        self.counter = kernel.QueryPerformanceCounter
        self.counter.argtypes, self.counter.restype = [C.POINTER(C.c_int64)], C.c_int
        frequency = C.c_int64()
        call = kernel.QueryPerformanceFrequency
        call.argtypes, call.restype = [C.POINTER(C.c_int64)], C.c_int
        require(call(C.byref(frequency)) and frequency.value > 0, "native QPC unavailable")
        self.frequency = frequency.value

    def now(self):
        value = C.c_int64()
        require(self.counter(C.byref(value)) and value.value > 0, "QPC read failed")
        return value.value


def inventory(folder):
    require(sys.platform == "win32" and C.sizeof(C.c_void_p) == 8, "native Windows x64 required")
    shell = C.WinDLL("shell32", use_last_error=True)
    shell.IsUserAnAdmin.restype = C.c_int
    require(shell.IsUserAnAdmin(), "elevated owned ETW session required")
    candidates = [Path(os.environ[key]) / "Windows Kits/10/Windows Performance Toolkit/xperf.exe"
                  for key in ("ProgramFiles(x86)", "ProgramFiles") if os.environ.get(key)]
    found = next((path.resolve() for path in candidates if path.is_file()), None)
    row = dict(installed_only=True, installation_performed=False, elevated=True,
               candidates=[dict(path=str(path), exists=path.is_file()) for path in candidates])
    collect_inventory(found, folder, row)
    return found


def collect_inventory(found, folder, row):
    """Retain the actual installed tool's responses even when preflight refuses."""
    row["status"] = "refused"
    try:
        require(found is not None, "installed x64 xperf unavailable")
        # Pin the actual executable and its native help, not an image-name assumption.
        row.update(path=str(found), **pin(found))
        for name in ("start", "stackwalk", "heap"):
            row[name + "_help"] = command([found, "-help", name], folder, "xperf-help-" + name)
        verify_xperf_help(row)
        row["status"] = "supported"
    except BaseException as error:
        row["error"] = str(error)
        raise
    finally:
        write(Path(folder) / "xperf-inventory.json", row)


class Trace:
    def __init__(self, xperf, folder, label, pid):
        self.xperf, self.folder, self.label, self.pid = xperf, Path(folder), label, pid
        self.name = "PianinoHeap_" + str(pid) + "_" + secrets.token_hex(8)
        self.expected = self.folder / (label + ".etl")
        self.file, self.active, self.attempted = None, False, False
        self.failure, self.stopped, self.sequence = None, threading.Event(), 0
        self.lock = threading.Lock()

    def run(self, args, label):
        self.sequence += 1
        return command([self.xperf, *args], self.folder,
                       f"{self.label}-{self.sequence:02}-{label}")

    def status(self):
        return logger_blocks(self.run(["-loggers"], "loggers"))

    def start(self):
        require(not self.expected.exists() and
                not self.expected.with_name(self.expected.name + "_" + str(self.pid)).exists(),
                "private ETL output already exists")
        require(self.name not in self.status(), "private logger collision")
        self.attempted = True
        self.run(["-start", self.name, "-heap", "-Pids", str(self.pid),
                  "-BufferSize", "1024", "-MinBuffers", "16", "-MaxBuffers", "16",
                  "-stackwalk", "HeapAlloc+HeapRealloc", "-ClockType", "PerfCounter",
                  "-FileMode", "Sequential", "-MaxFile", "256", "-f", self.expected], "start")
        self.file = owned_logger(self.status(), self.name, self.expected, self.pid)
        self.active, self.started = True, time.monotonic()
        self.watcher = threading.Thread(target=self.watch, daemon=True)
        self.watcher.start()

    def watch(self):
        while not self.stopped.wait(.1):
            if time.monotonic() - self.started >= MAX_CAPTURE_SECONDS:
                self.failure = "heap capture time cap"
            if self.file.is_file() and self.file.stat().st_size >= MAX_ETL - 1024 * 1024:
                self.failure = "heap capture file cap"
            if self.failure:
                try:
                    self.stop()
                except BaseException as error:
                    self.failure += "; cleanup: " + str(error)
                return

    def check(self):
        require(self.failure is None, self.failure or "heap trace refused")

    def stop(self):
        with self.lock:
            if not self.attempted or self.stopped.is_set():
                return
            # Stop only the nonce-named session this invocation attempted to create,
            # and only when its observed output path matches our exclusive file.
            blocks = self.status()
            if self.name in blocks:
                # Loss or changed capture bounds still have to stop this owned
                # logger. Cleanup validates ownership, never its acceptability.
                self.file = owned_logger(blocks, self.name, self.expected, self.pid, check_loss=False)
                if any(blocks[self.name].get(key) != "0" for key in
                       ("Events Lost", "Log Buffers Lost", "Real Time Buffers Lost")):
                    self.failure = self.failure or "owned ETW session lost events/buffers"
                self.run(["-stop", self.name], "stop")
                require(self.name not in self.status(), "owned logger did not stop")
            else:
                require(not self.active, "active owned logger disappeared")
            self.stopped.set()
            self.active = False
            if self.file:
                require(self.file.is_file() and 0 < self.file.stat().st_size <= MAX_ETL,
                        "missing/oversized final ETL")


def helper_preflight(helper, xperf, folder, clock):
    transcript, lines = [], queue.Queue()
    stderr = (folder / "helper-native.stderr").open("xb")
    process = subprocess.Popen([str(helper), "calibrate"], stdin=subprocess.PIPE,
        stdout=subprocess.PIPE, stderr=stderr, env=environment(), close_fds=True)
    def pump():
        for _ in range(4):
            line = process.stdout.readline(16385)
            lines.put(line)
            if not line:
                break
    threading.Thread(target=pump, daemon=True).start()
    def read():
        raw = lines.get(timeout=10)
        require(0 < len(raw) <= 16384 and raw.endswith(b"\n"), "bounded helper response")
        transcript.append(raw)
        return parse(raw)
    trace = Trace(xperf, folder, "helper", process.pid)
    try:
        ready = read()
        require(ready.get("pid") == process.pid and ready.get("frequency") == clock.frequency
                and process.poll() is None, "calibration child identity/clock differs")
        trace.start()
        process.stdin.write(b"allocate\n"); process.stdin.flush()
        allocated = read()
        trace.check()
        trace.stop()
        trace.check()
        command([helper, "decode", trace.file, process.pid, folder / "helper-events.jsonl"],
                folder, "helper-decode", timeout=50)
        decoded = read_events(folder / "helper-events.jsonl", process.pid)
        snapshot_provenance(decoded)
        result = calibration(decoded, ready, allocated)
        process.stdin.write(b"release\n"); process.stdin.flush()
        released = read()
        require(released == dict(phase="released", pid=process.pid), "helper cleanup receipt differs")
        process.wait(timeout=5)
        require(process.returncode == 0, "helper exit failed")
        return dict(helper_ready=ready, helper_allocated=allocated, helper_validation=result,
                    helper_etl=trace.file.name, helper_trace_name=trace.name, helper_binary=pin(helper))
    finally:
        try:
            trace.stop()
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=3)
            stderr.close()
            (folder / "helper-transcript.jsonl").write_bytes(b"".join(transcript))


class Samples(list):
    def __init__(self, callback):
        super().__init__()
        self.callback = callback

    def append(self, value):
        super().append(value)
        if len(self) == 6:
            self.callback("settled_6", value)


class Transitions(dict):
    def __init__(self, callback):
        super().__init__()
        self.callback = callback

    def __setitem__(self, key, value):
        require(key not in self, "duplicate resource transition")
        super().__setitem__(key, value)
        self.callback(key, value)


class Evidence(dict):
    def __init__(self, original, callback):
        super().__init__(original)
        self.callback = callback

    def __setitem__(self, key, value):
        if key in ("cycles", "client_transition"):
            require(key not in self and not value, "original samples were replaced")
            value = Samples(self.callback) if key == "cycles" else Transitions(self.callback)
        super().__setitem__(key, value)


def trace_class():
    # The caller inserts an exact, separate workload checkout before this import.
    from diagnostic_close_cycles import Cycles
    from diagnostic_cycle_receipt import verify as original_verify

    class HeapProof(Cycles):
        def __init__(self, *args, helper, collector_commit, workload_root, reference):
            self.helper, self.clock = Path(helper).resolve(strict=True), Clock()
            self.collector_sources = source_pins(ROOT, collector_commit, COLLECTOR_FILES)
            self.workload_sources = source_pins(workload_root, args[-1], WORKLOAD_FILES)
            self.collector_commit, self.workload_root = collector_commit, Path(workload_root)
            self.reference = parse(Path(reference).read_bytes())
            require(self.reference.get("passed") is False, "retained original failure required")
            self.trace, self.observe_handle, self.markers, self.module_maps = None, None, [], []
            self.api = Native()
            super().__init__(*args, steady=False)
            require(self.helper == self.output.parent / "diagnostic-heap-helper.exe",
                    "helper must be retained beside the original proof folder")
            for key in ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "source_files"):
                require(self.evidence[key] == self.reference[key], "retained source/binary differs: " + key)
            (self.output / "reference-cycles.json").write_bytes(Path(reference).read_bytes())
            self.evidence = Evidence(self.evidence, self.observe)
            self.xperf = inventory(self.output)
            self.helper_result = helper_preflight(self.helper, self.xperf, self.output, self.clock)

        def bounded(self):
            super().bounded()
            if self.trace:
                self.trace.check()

        def observe(self, phase, original_sample):
            self.owned()
            require(not self.ui.is_window(self.panel.hwnd) and self.ui.enabled(self.host.main),
                    "heap marker is not settled no-panel state")
            if self.observe_handle is None:
                self.observe_handle = self.api.open(0x00101410, False, self.host.process.pid)
                require(self.observe_handle, "owned query/read handle unavailable")
                times = [FileTime() for _ in range(4)]
                require(self.api.times(self.observe_handle, *(C.byref(row) for row in times)),
                        "owned creation time unavailable")
                self.identity = dict(pid=self.host.process.pid, created_100ns=times[0].value(),
                    owner_hwnd=int(self.host.main), exe_sha256=self.evidence["exe_sha256"])
            self.api.identity(self.observe_handle, self.identity, self.exe)
            if phase == "settled_6":
                require(self.trace is None, "heap trace started twice")
                self.trace = Trace(self.xperf, self.output, "studio", self.identity["pid"])
                self.trace.start()
            self.trace.check()
            mark = dict(phase=phase, qpc=self.clock.now(), preceding_cycle=len(self.evidence["cycles"]),
                        uia_pid=self.client.process.pid if self.client else 0,
                        resource_sha256=row_hash(original_sample))
            self.markers.append(mark)
            deadline = time.monotonic() + 2
            def tick():
                require(time.monotonic() < deadline, "owned module observation time cap")
            self.module_maps.append(dict(phase=phase, rows=self.api.modules(self.observe_handle, tick)))
            write(self.output / "heap-markers.json", self.markers)
            write(self.output / "heap-modules.json", self.module_maps)
            if phase == "after_final_exit":
                self.trace.stop()
                self.trace.check()

        def run_heap(self):
            error = None
            receipt = dict(schema=SCHEMA, status="refused", diagnostic_only=True, instrumented_run=True,
                full_t34=False, root_cause_proven=False, bounds=BOUNDS,
                collector_commit=self.collector_commit, workload_commit=self.evidence["commit"],
                collector_sources=self.collector_sources, workload_sources=self.workload_sources,
                **self.helper_result)
            try:
                try:
                    self.run_cycles()
                except BaseException as failure:
                    error = str(failure)
                if self.trace:
                    self.trace.stop()
                    self.trace.check()
                original = original_verify(self.output, self.evidence["commit"], self.exe, diagnose=True)
                require(error is None or error == "T34 short repeated-close resource screen exceeded limits",
                        "original workload failed before complete capture: " + str(error))
                require(self.trace and len(self.markers) == 6, "missing heap capture interval")
                command([self.helper, "decode", self.trace.file, self.identity["pid"],
                         self.output / "studio-events.jsonl"], self.output, "studio-decode", timeout=50)
                decoded = read_events(self.output / "studio-events.jsonl", self.identity["pid"])
                snapshot_provenance(decoded)
                require(decoded["header"]["frequency"] == self.clock.frequency, "trace clock differs")
                start = self.module_maps[0]["rows"]
                stable = [row for row in start if all(row in snapshot["rows"] for snapshot in self.module_maps)]
                reports = build_reports(decoded, self.markers, stable)
                write(self.output / "outstanding-stacks.json", reports)
                write(self.output / "original-readback.json", original)
                receipt.update(status="observed", identity=self.identity, markers=self.markers,
                    stable_modules=stable, original_passed=self.evidence["passed"],
                    original_error=self.evidence.get("error"), reference_passed=self.reference["passed"],
                    trace_name=self.trace.name, studio_etl=self.trace.file.name,
                    kernel_logger_started=False, foreign_sessions_stopped=False,
                    module_generations_proven=False)
            except BaseException as failure:
                receipt["error"] = str(failure)
                raise
            finally:
                try:
                    if self.trace:
                        self.trace.stop()
                finally:
                    if self.observe_handle:
                        self.api.close(self.observe_handle)
                        self.observe_handle = None
                    receipt["files"] = {path.name: pin(path) for path in sorted(self.output.iterdir())
                        if path.is_file() and path.name != "heap-trace.json"}
                    write(self.output / "heap-trace.json", receipt)
            return verify(self.output, ROOT, self.workload_root, self.exe)
    return HeapProof


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "helper", "collector_commit", "workload_root", "reference"):
        parser.add_argument(name)
    parser.add_argument("--observe-owned-heap", action="store_true", required=True)
    args = parser.parse_args()
    reference = parse(Path(args.reference).read_bytes())
    require(re.fullmatch("[0-9a-f]{40}", reference["commit"]), "exact retained workload commit required")
    workload = Path(args.workload_root).resolve(strict=True)
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=workload,
            timeout=10).decode().strip() == reference["commit"], "workload checkout differs")
    source_pins(workload, reference["commit"], WORKLOAD_FILES)
    sys.path.insert(0, str(workload / "rust/baseline/tools"))
    try:
        proof = trace_class()(args.exe, args.bank, args.output, reference["commit"], helper=args.helper,
            collector_commit=args.collector_commit, workload_root=workload, reference=args.reference)
    except BaseException as failure:
        write(Path(args.output) / "heap-preflight-refusal.json", dict(
            status="refused", error=str(failure), studio_launched=False,
            diagnostic_only=True, full_t34=False, root_cause_proven=False))
        raise
    result = proof.run_heap()
    write(proof.output / "heap-summary.json", result)
    print(canonical(result).decode())
