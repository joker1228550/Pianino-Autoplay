#!/usr/bin/env python3
"""Observe the original 60-second 9cda workload through its existing phase hook.

No product build, workload replacement, UIA probe, handle duplication, object
name query, or closing an observed handle. All added observations are marked
diagnostic-only; the original resource exception remains the producer outcome.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import importlib
import json
from pathlib import Path
import sys
import time

from diagnostic_handle_types import OwnedHandleTypes, calibrate_known_types
from diagnostic_owned_windows import NativeWindows, OwnedWindows
from diagnostic_journal_phase_receipt import (
    BOUNDS, COLLECTOR_FILES, CYCLES, EXE_SHA256, MAX_PROGRESS_BYTES,
    MAX_RECORD_BYTES, MAX_RESULT_BYTES, MAX_TRACE_BYTES, PHASES, POSITION,
    PRODUCT, ROOT, SCHEMA, SCOPE, SECONDS, canonical, checked_input,
    guard_cached_sources, original_reader, parse, pin, read_bounded,
    require, source_pins, workload_sources,
)


def observed_class(original, mixed):
    class ObservedJournal(original.JournalSoak):
        def __init__(self, input_root, output, collector_commit, workload_root, collector, workload, reader):
            self.inputs, portable, _ = checked_input(input_root, reader)
            super().__init__(Path(input_root) / "candidate.zip", PRODUCT, PRODUCT,
                             portable.sha256, output, SECONDS, None)
            self.collector_commit = collector_commit
            self.collector_sources, self.workload_sources = collector, workload
            self.workload_root = Path(workload_root)
            self.identity, self.origin_ns, self.package_after = None, None, None
            self.types, self.windows = None, None
            self.snapshots, self.progress_bytes = [], 0
            self.progress = self.output / "phase-progress.jsonl"
            self.progress.touch(exist_ok=False)
            # Calibration creates and closes objects in this observer only,
            # before Studio is launched. No target handle value is retained.
            try:
                self.calibration = calibrate_known_types()
            except (OSError, ValueError):
                self.calibration = dict(status="refused", reason="calibration-unavailable")
            self.evidence.update(diagnostic_only=True, instrumented_run=True, full_T34_accepted=False,
                root_cause_proven=False, original_resource_gate_unchanged=True,
                collector_commit=collector_commit, phase_census_schema=SCHEMA)

        def created(self, resources):
            times = [W.FILETIME() for _ in range(4)]
            require(resources.times(self.handle, *(C.byref(value) for value in times)),
                    "phase retained process creation time unavailable")
            return (times[0].dwHighDateTime << 32) | times[0].dwLowDateTime

        def guard_observer(self, resources):
            self.owned()
            require(int(self.ui.process_id(self.handle)) == self.identity["pid"]
                    and self.created(resources) == self.identity["created_100ns"]
                    and int(self.hwnd) == self.identity["owner_hwnd"], "phase retained process identity changed")
            image, size = C.create_unicode_buffer(32768), W.DWORD(32768)
            require(self.ui.process_image(self.handle, 0, image, C.byref(size))
                    and Path(image.value).resolve(strict=True) == self.exe.resolve(strict=True),
                    "phase retained process image changed")

        def observe_phase(self, index, phase, origin, resources):
            started = time.monotonic_ns()
            ordinal = len(self.snapshots)
            require(ordinal < BOUNDS["records"] and (index, phase) ==
                    (ordinal // len(PHASES) + 1, PHASES[ordinal % len(PHASES)]), "phase hook order/bound differs")
            origin_ns = round(origin * 1_000_000_000)
            if self.identity is None:
                self.origin_ns = origin_ns
                self.identity = dict(pid=self.process.pid, created_100ns=self.created(resources),
                                     owner_hwnd=int(self.hwnd), exe_sha256=EXE_SHA256)
                self.types = OwnedHandleTypes(self.handle)
                self.windows = OwnedWindows(NativeWindows(), int(self.handle), self.process.pid, int(self.hwnd))
            require(self.origin_ns == origin_ns, "phase workload clock changed")
            self.guard_observer(resources)
            before = resources.sample()
            handle_types = self.types.sample()
            windows = self.windows.sample()
            after = resources.sample()
            self.guard_observer(resources)
            finished = time.monotonic_ns()
            record = dict(ordinal=ordinal + 1, cycle=index, phase=phase,
                started_ns=started, finished_ns=finished,
                elapsed_start_ms=round((started - origin_ns) / 1_000_000),
                elapsed_end_ms=round((finished - origin_ns) / 1_000_000),
                identity=dict(self.identity), before=before, after=after,
                handle_types=handle_types, windows=windows)
            raw = canonical(record) + b"\n"
            require(len(raw) <= MAX_RECORD_BYTES and self.progress_bytes + len(raw) <= MAX_PROGRESS_BYTES,
                    "phase observation byte bound")
            with self.progress.open("ab") as stream:
                stream.write(raw)
            self.progress_bytes += len(raw)
            self.snapshots.append(record)
            # This is a measured refusal, not a hidden wait or a longer run.
            # Existing APIs bound buffers/enumerations; they do not promise
            # pre-emption of a stalled native call. The workflow also times out.
            require(finished - started <= BOUNDS["sample_ns"], "phase observation exceeded its time budget")

        def run(self, private, seconds):
            require(seconds == SECONDS, "phase collector is fixed to the original 60-second workload")
            try:
                return super().run(private, seconds)
            finally:
                # The original resource failure prevents Soak.run from writing
                # inventory_after. Keep that result unchanged. Read the bundle
                # separately after the workload, before its private cleanup.
                try:
                    self.package_after = mixed.inventory(mixed.payload.retained_files(
                        private / "bundle", self.portable.files, self.portable.schema))
                except (OSError, ValueError):
                    self.package_after = None

        def finalize(self):
            report_raw = read_bounded(self.output / "result.json", MAX_RESULT_BYTES)
            report = parse(report_raw)
            progress = self.progress.read_bytes()
            require(len(progress) <= MAX_PROGRESS_BYTES, "phase final progress bound")
            trace = dict(schema=SCHEMA, collector_commit=self.collector_commit, workload_commit=PRODUCT,
                collector_sources=self.collector_sources, workload_sources=self.workload_sources,
                bounds=BOUNDS, position=POSITION, identity=self.identity, origin_ns=self.origin_ns,
                calibration=self.calibration, input=self.inputs, result=pin(report_raw, "result.json"),
                progress=pin(progress, "phase-progress.jsonl"), package_after=self.package_after,
                snapshots=self.snapshots, original_passed=report["passed"],
                original_failure=report.get("failure"), **SCOPE)
            raw = canonical(trace) + b"\n"
            require(len(raw) <= MAX_TRACE_BYTES, "phase final trace bound")
            with (self.output / "phase-census.json").open("xb") as stream:
                stream.write(raw)

    return ObservedJournal


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("input-root", "output", "workload-root"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--collector-commit", required=True)
    parser.add_argument("--observe-owned-phase-metadata", action="store_true", required=True)
    args = parser.parse_args()
    require(sys.platform == "win32", "native phase observation requires Windows")
    collector = source_pins(ROOT, args.collector_commit, COLLECTOR_FILES)
    workload = workload_sources(args.workload_root)
    reader = original_reader(args.workload_root, workload)
    original = importlib.import_module("portable_journal_soak")
    mixed = importlib.import_module("portable_mixed_soak")
    guard_cached_sources(args.workload_root, workload)
    proof = observed_class(original, mixed)(args.input_root, args.output, args.collector_commit,
        args.workload_root, collector, workload, reader)
    error = None
    try:
        mixed.execute(proof, SECONDS)
    except BaseException as failure:
        error = failure
    finally:
        # Same UIA client cleanup as the original entry point. No observer owns
        # the borrowed Studio handle; the original execute() closes it.
        if proof.client is not None:
            try:
                proof.client.cleanup()
            except Exception as failure:
                proof.evidence["cleanup_errors"].append(f"UIA cleanup: {type(failure).__name__}: {failure}")
        (proof.output / "result.json").write_text(json.dumps(proof.evidence, indent=2, allow_nan=False) + "\n", encoding="utf-8")
        proof.finalize()
    if error is not None:
        raise error


if __name__ == "__main__":
    main()
