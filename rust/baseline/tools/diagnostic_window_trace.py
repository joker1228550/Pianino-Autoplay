#!/usr/bin/env python3
"""Opt-in HWND observations beside the unchanged original T34 workload."""
import argparse
import json
from diagnostic_close_cycles import Cycles
from diagnostic_owned_windows import NativeWindows, OwnedWindows
from diagnostic_owned_windows_receipt import (
    MAX_PROGRESS_BYTES, MAX_RECORD_BYTES, MAX_TRACE_BYTES, POSITION, SCHEMA, SCOPE,
    TRACE_BOUNDS, canonical, pin, require, row_hash, source_pins,
)


class WindowTrace(Cycles):
    def __init__(self, *args, **kwargs):
        self.window_api, self.window_observer = None, None
        self.window_snapshots, self.window_key = [], None
        self.window_progress_bytes = 0
        super().__init__(*args, **kwargs)
        self.window_sources = source_pins(self.evidence["commit"])
        self.window_progress = self.output / "owned-window-progress.jsonl"
        self.window_progress.touch(exist_ok=False)

    def launch(self):
        super().launch()
        self.window_api = NativeWindows()
        self.window_observer = OwnedWindows(self.window_api, int(self.handle),
            self.host.process.pid, int(self.host.main))
        self.owned()

    def owned(self):
        # Keep the original deadline and retained-process/HWND checks first.
        super().owned()
        if self.window_observer is None:
            return
        samples = self.evidence.get("cycles", [])
        client_pid = self.client.process.pid if self.client is not None else 0
        key = len(samples), client_pid
        if key == self.window_key:
            return
        require(len(self.window_snapshots) < TRACE_BOUNDS["snapshots"], "window trace snapshot bound")
        previous = samples[-1] if samples else None
        panel = int(self.panel.hwnd)
        tid, pid = self.window_api.identity(panel)
        live = bool(tid and pid == self.host.process.pid and self.window_api.exists(panel))
        record = dict(ordinal=len(self.window_snapshots) + 1,
            preceding_cycle=key[0], preceding_cycle_sha256=row_hash(previous) if previous else None,
            preceding_elapsed_ms=previous["elapsed_ms"] if previous else None,
            uia_pid=client_pid, position=POSITION, panel_hwnd=panel, panel_live=live,
            capture=self.window_observer.sample())
        raw = canonical(record) + b"\n"
        require(len(raw) <= MAX_RECORD_BYTES, "window trace record byte bound")
        require(self.window_progress_bytes + len(raw) <= MAX_PROGRESS_BYTES,
                "window trace progress byte bound")
        with self.window_progress.open("ab") as output:
            output.write(raw)
        self.window_progress_bytes += len(raw)
        self.window_key = key
        self.window_snapshots.append(record)

    def write_window_trace(self):
        original = self.output / "cycles.json"
        require(original.is_file(), "original cycle result was not retained")
        # run_cycles owns shutdown and writes cycles.json even when its strict
        # resource screen raises. Never replace that exception with a PASS.
        trace = dict(schema=SCHEMA, commit=self.evidence["commit"],
            mode="steady" if self.steady else "short", diagnostic_only=True,
            atomic_with_resources=False, full_t34=False, physical_acceptance=False,
            scope=SCOPE, bounds=TRACE_BOUNDS, source_files=self.window_sources,
            process=self.evidence.get("process"),
            original_cycles=pin(original, "cycles.json"),
            progress=pin(self.window_progress, self.window_progress.name),
            original_passed=self.evidence["passed"], original_error=self.evidence.get("error"),
            snapshots=self.window_snapshots)
        raw = canonical(trace) + b"\n"
        require(len(raw) <= MAX_TRACE_BYTES, "window trace final byte bound")
        with (self.output / "owned-window-trace.json").open("xb") as output:
            output.write(raw)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit"):
        parser.add_argument(name)
    parser.add_argument("--steady", action="store_true")
    parser.add_argument("--observe-owned-windows", action="store_true", required=True,
                        help="explicitly enable separate diagnostic HWND metadata")
    args = parser.parse_args()
    proof = WindowTrace(args.exe, args.bank, args.output, args.commit, steady=args.steady)
    try:
        result = proof.run_cycles()
    finally:
        proof.write_window_trace()
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))
