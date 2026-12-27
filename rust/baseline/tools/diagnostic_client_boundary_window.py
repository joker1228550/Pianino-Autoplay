#!/usr/bin/env python3
"""Observe one original T34 client handoff without changing Studio or UIA actions."""
import argparse
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import subprocess
import sys
import time

from diagnostic_client_boundary import ExitBoundary, ObservedEvidence, run_finalized
from diagnostic_client_boundary_receipt import (BOUNDS, CLASS, COLLECTOR_FILES, EXE_SHA256, MAX_RECORD_BYTES,
    MAX_TRACE_BYTES, PHASES, PRODUCT, REFERENCE_SHA256, ROOT, SCHEMA, WORKLOAD_FILES,
    canonical, command_anchor, digest, guard_cached_sources, parse, pin, read_bounded, require, row_hash, source_pins)
from diagnostic_owned_windows import NativeWindows, OwnedWindows


class Sampler:
    def __init__(self, proof, resources_type, handles_type):
        self.proof, self.ui = proof, proof.ui
        self.handle = self.ui.open_process(0x00101410, False, proof.host.process.pid)
        require(bool(self.handle), "boundary owned resource handle unavailable")
        self.clients = []
        try:
            self.resources, self.types = resources_type(self.handle), handles_type(self.handle)
            self.identity = dict(pid=proof.host.process.pid, created_100ns=self.created(self.handle),
                                 owner_hwnd=int(proof.host.main), exe_sha256=EXE_SHA256)
            self.windows = OwnedWindows(NativeWindows(), int(self.handle), self.identity["pid"], self.identity["owner_hwnd"])
            self.guard()
        except BaseException:
            self.close()
            raise

    def created(self, handle):
        times = [W.FILETIME() for _ in range(4)]
        require(self.resources.times(handle, *(C.byref(t) for t in times)), "boundary creation time unavailable")
        return (times[0].dwHighDateTime << 32) | times[0].dwLowDateTime

    def guard(self):
        self.proof.owned()
        identity = self.identity
        require(int(self.ui.process_id(self.handle)) == identity["pid"]
                and self.created(self.handle) == identity["created_100ns"]
                and int(self.proof.host.main) == identity["owner_hwnd"], "boundary Studio identity changed")
        image, count = C.create_unicode_buffer(32768), W.DWORD(32768)
        require(self.ui.process_image(self.handle, 0, image, C.byref(count))
                and Path(image.value).resolve(strict=True) == self.proof.exe, "boundary Studio image changed")

    def client(self, client):
        matches = [r for r in self.clients if r["client"] is client]
        if not matches:
            require(len(self.clients) < 2 and client.process.poll() is None, "boundary new client is not live")
            handle = self.ui.open_process(0x00101000, False, client.process.pid)
            require(bool(handle), "boundary owned client handle unavailable")
            try:
                identity = dict(pid=client.process.pid, created_100ns=self.created(handle))
                require(int(self.ui.process_id(handle)) == identity["pid"], "boundary client PID changed")
            except BaseException:
                self.ui.close_handle(handle)
                raise
            self.clients.append(dict(client=client, handle=handle, identity=identity))
            matches = [self.clients[-1]]
        row = matches[0]
        require(int(self.ui.process_id(row["handle"])) == row["identity"]["pid"]
                and self.created(row["handle"]) == row["identity"]["created_100ns"], "boundary retained client identity changed")
        return dict(**row["identity"], exit_code=client.process.poll())

    def sample(self, client):
        self.guard()
        status = self.client(client)
        resources, types, windows = self.resources.sample(), self.types.sample(), self.windows.sample()
        self.guard()
        panels = ([r["hwnd"] for r in windows["windows"] if r["class_name"] == CLASS]
                  if windows["status"] == "observed" else None)
        require(panels is None or len(panels) <= 1, "boundary multiple panels")
        return dict(identity=dict(self.identity), client=status, resources=resources, handle_types=types, windows=windows,
                    panel_alive=bool(panels) if panels is not None else None,
                    panel_hwnd=panels[0] if panels else None)

    def close(self):
        failed = []
        for row in self.clients:
            if not self.ui.close_handle(row["handle"]):
                failed.append("client")
        self.clients.clear()
        if self.handle:
            if not self.ui.close_handle(self.handle):
                failed.append("Studio observer")
            self.handle = None
        require(not failed, "boundary observer handle close failed: " + ", ".join(failed))


def workload(root, reference):
    root = Path(root).resolve(strict=True)
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, timeout=10).decode().strip() == PRODUCT,
            "boundary requires exact original workload checkout")
    pins = source_pins(root, PRODUCT, WORKLOAD_FILES)
    reference_raw = read_bounded(reference, MAX_TRACE_BYTES)
    require(digest(reference_raw) == REFERENCE_SHA256, "boundary retained reference differs")
    guard_cached_sources(root, pins + parse(reference_raw)["source_files"])
    require("diagnostic_close_cycles" not in sys.modules and "diagnostic_export_window" not in sys.modules
            and "portable_mixed_soak" not in sys.modules, "workload imported before source selection")
    sys.path.insert(0, str(root / "rust/baseline/tools"))
    import diagnostic_close_cycles as original
    require(Path(original.__file__).resolve() == root / "rust/baseline/tools/diagnostic_close_cycles.py", "wrong original module")
    return original, pins


def proof_class(original):
    class Boundary(original.Cycles):
        def __init__(self, *args, collector_commit, workload_pins, reference):
            self.collector_commit = collector_commit
            self.collector_pins = source_pins(ROOT, collector_commit, COLLECTOR_FILES)
            self.workload_pins = workload_pins
            self.reference_raw = read_bounded(reference, MAX_TRACE_BYTES)
            require(digest(self.reference_raw) == REFERENCE_SHA256, "boundary retained reference differs")
            self.reference = parse(self.reference_raw)
            self.observer, self.hooks, self.snapshots = None, None, []
            super().__init__(*args, steady=False)
            for key in ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "source_files"):
                require(self.evidence[key] == self.reference[key], "boundary changed retained Portable/source: " + key)
            self.progress = self.output / "client-boundary-progress.jsonl"
            self.progress.touch(exist_ok=False)
            (self.output / "client-boundary-reference.json").write_bytes(self.reference_raw)
            self.evidence = ObservedEvidence(self.evidence, self.transition, self.settled)

        def observe(self, phase, client, waited=None):
            require(len(self.snapshots) < len(PHASES) and phase == PHASES[len(self.snapshots)], "boundary producer phase mismatch")
            started = time.monotonic_ns()
            if self.snapshots:
                require(started - self.snapshots[0]["started_ns"] <= BOUNDS["window_ns"], "boundary window deadline")
            sample = self.observer.sample(client)
            cycles = self.evidence["cycles"]
            row = dict(ordinal=len(self.snapshots) + 1, phase=phase, started_ns=started, finished_ns=time.monotonic_ns(),
                       wait_returned_ns=waited, preceding_cycle=len(cycles), preceding_cycle_sha256=row_hash(cycles[-1]),
                       command=command_anchor(self.evidence, phase), **sample)
            require(row["finished_ns"] - started <= BOUNDS["sample_ns"], "boundary observation exceeded bound")
            raw = canonical(row) + b"\n"
            require(len(raw) <= MAX_RECORD_BYTES, "boundary record byte bound")
            with self.progress.open("ab") as out:
                out.write(raw)
            self.snapshots.append(row)

        def transition(self, phase, _sample):
            if phase == "before_exit":
                require(self.observer is None and len(self.evidence["cycles"]) == 25, "boundary first exit moved")
                self.observer = Sampler(self, original.Resources, original.OwnedHandleTypes)
                self.observe("before_quit", self.client)
                self.hooks = ExitBoundary(self.client, self.observe)
                self.hooks.install()
            elif phase == "after_new_client":
                self.observe("client_ready", self.client)

        def call(self, label, operation, **arguments):
            result = super().call(label, operation, **arguments)
            if label in PHASES[6:12]:
                self.observe(label, self.client)
            return result

        def settled(self, _row):
            self.observe("cycle26_settled", self.client)

        def write_boundary(self):
            original_raw = read_bounded(self.output / "cycles.json", MAX_TRACE_BYTES)
            progress_raw = self.progress.read_bytes()
            trace = dict(schema=SCHEMA, collector_commit=self.collector_commit, workload_commit=PRODUCT, exe_sha256=EXE_SHA256,
                collector_sources=self.collector_pins, workload_sources=self.workload_pins, diagnostic_only=True,
                instrumented_run=True, atomic_with_resources=False, full_t34=False, root_cause_proven=False, bounds=BOUNDS,
                identity=self.observer.identity if self.observer else None,
                clients=[r["identity"] for r in self.observer.clients] if self.observer else [],
                reference=pin(self.reference_raw, "client-boundary-reference.json"), original_cycles=pin(original_raw, "cycles.json"),
                progress=pin(progress_raw, "client-boundary-progress.jsonl"), original_passed=self.evidence["passed"],
                original_error=self.evidence.get("error"), snapshots=self.snapshots)
            raw = canonical(trace) + b"\n"
            require(len(raw) <= MAX_TRACE_BYTES, "boundary trace byte bound")
            with (self.output / "client-boundary.json").open("xb") as out:
                out.write(raw)

    return Boundary


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "collector_commit", "workload_root", "reference"):
        parser.add_argument(name)
    parser.add_argument("--observe-client-boundary", action="store_true", required=True)
    args = parser.parse_args()
    original, pins = workload(args.workload_root, args.reference)
    proof = proof_class(original)(args.exe, args.bank, args.output, PRODUCT,
        collector_commit=args.collector_commit, workload_pins=pins, reference=args.reference)
    def report(workload_error, failures):
        terminal = dict(schema="pianino.client-boundary-finalize.v1", workload_error=workload_error,
                        finalization_errors=failures)
        if failures:
            print(canonical(terminal).decode(), file=sys.stderr)
        with (proof.output / "client-boundary-finalize.json").open("xb") as out:
            out.write(canonical(terminal) + b"\n")

    run_finalized(proof.run_cycles, (
        ("restore", lambda: proof.hooks.restore() if proof.hooks else None),
        ("write-boundary", proof.write_boundary),
        ("close-observer", lambda: proof.observer.close() if proof.observer else None),
    ), report)
