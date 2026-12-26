#!/usr/bin/env python3
"""Opt-in metadata snapshots beside the pinned original T34 workload."""
import argparse
import ctypes as C
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from diagnostic_object_census import (
    BOUNDS, CHILD_TIMEOUT_SECONDS, FileTime, MAX_RECORD_BYTES, Native,
    Refused, canonical, refusal, require,
)
from diagnostic_object_census_receipt import (
    COLLECTOR_FILES, MAX_ORIGINAL_BYTES, MAX_PROGRESS_BYTES, MAX_TRACE_BYTES,
    PHASES, POSITION, ROOT, SCHEMA, SCOPE, WORKLOAD_FILES, parse, pin,
    read_bounded, row_hash, source_pins, validate_capture, verify,
)


class TransitionSamples(dict):
    """Observe after the original sample is stored; never replace that sample."""
    def __init__(self, callback):
        super().__init__()
        self.callback = callback

    def __setitem__(self, key, value):
        require(key in PHASES and key not in self, "unexpected census resource transition")
        super().__setitem__(key, value)
        self.callback(key, value)


class Evidence(dict):
    def __init__(self, original, callback):
        super().__init__(original)
        self.callback = callback

    def __setitem__(self, key, value):
        if key == "client_transition":
            require(value == {} and key not in self, "census transition map replaced")
            value = TransitionSamples(self.callback)
        super().__setitem__(key, value)


def child_capture(identity, exe):
    """A hung metadata API can stop only this locally spawned observer."""
    command = [sys.executable, "-B", str(Path(__file__).with_name("diagnostic_object_census.py")),
               "--pid", str(identity["pid"]), "--created", str(identity["created_100ns"]),
               "--hwnd", str(identity["owner_hwnd"]), "--exe", str(exe),
               "--sha256", identity["exe_sha256"]]
    try:
        # No unbounded pipe buffering and no retained stderr, paths or memory.
        with tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as error:
            child = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=output,
                stderr=error, close_fds=True, creationflags=0x08000000 if sys.platform == "win32" else 0)
            try:
                child.wait(timeout=CHILD_TIMEOUT_SECONDS)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait(timeout=2)
                return refusal("collector-timeout")
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=2)
            if child.returncode:
                return refusal("collector-exit", child.returncode & 0xffffffff)
            output.seek(0)
            raw = output.read(MAX_RECORD_BYTES + 1)
        if not raw or len(raw) > MAX_RECORD_BYTES:
            return refusal("collector-output")
        value = parse(raw)
        validate_capture(value, identity)
        return value
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
        return refusal("collector-unavailable")


def workload_source(root, commit):
    root = Path(root).resolve(strict=True)
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root,
            timeout=10).decode().strip() == commit, "census requires exact original workload checkout")
    pins = source_pins(root, commit, WORKLOAD_FILES)
    sys.path.insert(0, str(root / "rust/baseline/tools"))
    return root, pins


def trace_class():
    # Select and verify the original checkout before importing its producer.
    from diagnostic_close_cycles import Cycles

    class Census(Cycles):
        def __init__(self, *args, collector_commit, workload_root, reference, **kwargs):
            self.collector_commit = collector_commit
            self.collector_sources = source_pins(ROOT, collector_commit, COLLECTOR_FILES)
            self.workload_root = Path(workload_root)
            self.reference_raw = read_bounded(reference, MAX_ORIGINAL_BYTES)
            self.reference = parse(self.reference_raw)
            self.snapshots, self.progress_bytes, self.identity = [], 0, None
            super().__init__(*args, **kwargs)
            self.workload_sources = source_pins(self.workload_root, self.evidence["commit"], WORKLOAD_FILES)
            for key in ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "source_files"):
                require(self.evidence[key] == self.reference[key], "census changed referenced input: " + key)
            self.progress = self.output / "object-census-progress.jsonl"
            self.progress.touch(exist_ok=False)
            (self.output / "object-census-reference.json").write_bytes(self.reference_raw)
            self.evidence = Evidence(self.evidence, self.observe_transition)

        def observe_transition(self, phase, original_sample):
            self.owned()
            if self.identity is None:
                api, times = Native(), [FileTime() for _ in range(4)]
                require(api.times(self.handle, *(C.byref(item) for item in times)),
                        "owned process creation time unavailable")
                self.identity = dict(pid=self.host.process.pid, created_100ns=times[0].value(),
                    owner_hwnd=int(self.host.main), exe_sha256=self.evidence["exe_sha256"])
                api.identity(self.handle, self.identity, self.exe)
            require(len(self.snapshots) < 5, "census snapshot bound")
            started = time.monotonic_ns()
            capture = child_capture(self.identity, self.exe)
            finished = time.monotonic_ns()
            self.owned()
            record = dict(ordinal=len(self.snapshots) + 1, phase=phase,
                preceding_cycle=len(self.evidence["cycles"]),
                uia_pid=self.client.process.pid if self.client else 0,
                resource_sha256=row_hash(original_sample), started_ns=started,
                finished_ns=finished, capture=capture)
            raw = canonical(record) + b"\n"
            require(len(raw) <= MAX_RECORD_BYTES and self.progress_bytes + len(raw) <= MAX_PROGRESS_BYTES,
                    "census progress byte bound")
            with self.progress.open("ab") as output:
                output.write(raw)
            self.progress_bytes += len(raw)
            self.snapshots.append(record)

        def write_census(self):
            original_raw = read_bounded(self.output / "cycles.json", MAX_ORIGINAL_BYTES)
            progress_raw = read_bounded(self.progress, MAX_PROGRESS_BYTES)
            trace = dict(schema=SCHEMA, collector_commit=self.collector_commit,
                workload_commit=self.evidence["commit"], mode="steady" if self.steady else "short",
                diagnostic_only=True, instrumented_run=True, atomic_with_resources=False,
                full_t34=False, root_cause_proven=False, scope=SCOPE, position=POSITION,
                bounds=BOUNDS, collector_sources=self.collector_sources,
                workload_sources=self.workload_sources, identity=self.identity,
                process=self.evidence.get("process"),
                reference=pin(self.reference_raw, "object-census-reference.json"),
                original_cycles=pin(original_raw, "cycles.json"),
                progress=pin(progress_raw, "object-census-progress.jsonl"),
                original_passed=self.evidence["passed"], original_error=self.evidence.get("error"),
                snapshots=self.snapshots)
            raw = canonical(trace) + b"\n"
            require(len(raw) <= MAX_TRACE_BYTES, "census final byte bound")
            with (self.output / "object-census.json").open("xb") as output:
                output.write(raw)

    return Census


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "collector_commit", "workload_root", "reference"):
        parser.add_argument(name)
    parser.add_argument("--steady", action="store_true")
    parser.add_argument("--observe-owned-object-metadata", action="store_true", required=True)
    args = parser.parse_args()
    reference = parse(read_bounded(args.reference, MAX_ORIGINAL_BYTES))
    workload_root, _ = workload_source(args.workload_root, reference["commit"])
    proof = trace_class()(args.exe, args.bank, args.output, reference["commit"], steady=args.steady,
        collector_commit=args.collector_commit, workload_root=workload_root, reference=args.reference)
    try:
        proof.run_cycles()
    finally:
        # The original exception remains the producer outcome. A distinct
        # reader may accept metadata completeness while T34 still fails.
        proof.write_census()
    print(canonical(verify(proof.output, args.collector_commit, workload_root,
                           args.exe, args.reference)).decode())
