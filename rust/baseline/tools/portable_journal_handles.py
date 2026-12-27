"""Instrument the original journal soak with owned-process type observations.

The original 60-second screen still runs separately, unchanged. This diagnostic
keeps the exact actions, waits and resource gate, adds no target handles, and
preserves a failing original exit code after retaining its observations.
"""
import argparse
import json
import os
from pathlib import Path
import sys
import time

from diagnostic_handle_types import OwnedHandleTypes, calibrate_known_types
from portable_journal_soak import JournalSoak
from portable_mixed_soak import execute
from portable_journal_handles_receipt import (
    OWNER_METRICS, PHASES, RESOURCE_FAILURE, SCHEMA, SCOPE, diagnostic_source, row, verify, write_report,
)


def unavailable(error):
    # OSError subclasses retain their category without uncontrolled exception
    # text, paths or platform-specific class names in the numeric sidecar.
    return dict(status="unavailable", error_type="OSError" if isinstance(error, OSError) else type(error).__name__)


class HandleSoak(JournalSoak):
    def __init__(self, archive, commit, expected_sha, output):
        super().__init__(archive, commit, commit, expected_sha, output, 60, None)
        self.types = None
        self.observation_count = 0
        self.probe = dict(schema=SCHEMA, scope=SCOPE, commit=commit, source=diagnostic_source(commit),
            portable=self.evidence["portable"], observer_pid=os.getpid(), requested_seconds=60,
            borrowed_workload_process_handle=True, measurement_complete=False,
            original_failure=None, observer_cleanup_errors=[])

    def begin_workload(self):
        # Calibration opens known objects only in this Python observer; the
        # helper closes every one in finally before returning. Target sampling
        # borrows the existing base workload handle and never duplicates it.
        try:
            self.probe["type_calibration"] = calibrate_known_types()
        except (OSError, AttributeError, ValueError) as error:
            self.probe["type_calibration"] = unavailable(error)
        super().begin_workload()

    def observe_phase(self, index, phase, origin, resources):
        self.owned()
        if phase != PHASES[self.observation_count % len(PHASES)] or self.observation_count >= 105:
            raise ValueError("handle observer phase bound/order")
        started = round((time.monotonic() - origin) * 1000)
        owner_before = {name: self.metric(key) for name, key in OWNER_METRICS.items()}
        before = resources.sample()
        try:
            if self.types is None:
                self.types = OwnedHandleTypes(self.handle)
            types = self.types.sample()
        except (OSError, AttributeError, ValueError) as error:
            types = unavailable(error)
        after = resources.sample()
        owner_after = {name: self.metric(key) for name, key in OWNER_METRICS.items()}
        self.owned()
        value = dict(cycle=index, phase=phase, pid=self.process.pid, hwnd=int(self.hwnd),
            started_ms=started, finished_ms=round((time.monotonic() - origin) * 1000),
            before=before, after=after, handle_types=types,
            owner_before=owner_before, owner_after=owner_after)
        with (self.output / "handle-observations.jsonl").open("a", encoding="utf-8", newline="\n") as stream:
            stream.write(json.dumps(value, allow_nan=False) + "\n")
        self.observation_count += 1


def run(archive, commit, expected_sha, output):
    if sys.platform != "win32":
        raise ValueError("handle probe requires actual Windows")
    proof = HandleSoak(archive, commit, expected_sha, output)
    failure = None
    try:
        execute(proof, 60)
    except BaseException as error:
        failure = error
        proof.probe["original_failure"] = f"{type(error).__name__}: {error}"
    finally:
        if proof.client is not None:
            try:
                proof.client.cleanup()
            except Exception as error:
                proof.probe["observer_cleanup_errors"].append(type(error).__name__)
        # Keep the base evidence bytes verbatim under an explicitly diagnostic
        # filename. It cannot be mistaken for an ordinary acceptance result.
        try:
            raw_result = proof.output / "result.json"
            if raw_result.is_file():
                raw = raw_result.read_bytes()
                raw_result.rename(proof.output / "workload-result.json")
                proof.probe["workload"] = row("workload-result.json", raw)
            observations = proof.output / "handle-observations.jsonl"
            if observations.is_file():
                proof.probe["observations"] = row("handle-observations.jsonl", observations.read_bytes())
            proof.probe["measurement_complete"] = (
                (failure is None or proof.probe["original_failure"] == RESOURCE_FAILURE)
                and proof.evidence.get("clean_exits") == 1 and proof.observation_count == len(proof.evidence["samples"]) * len(PHASES))
            write_report(proof.output / "handle-probe.json", proof.probe)
        except Exception as error:
            proof.probe["measurement_complete"] = False
            if failure is None:
                raise
            print(f"Handle observation retention failed after original fault: {type(error).__name__}", file=sys.stderr)
    if proof.probe["measurement_complete"]:
        try:
            report = verify(archive, proof.output, commit, expected_sha)
            write_report(proof.output / "handle-readback-native.json", report)
            print(json.dumps(dict(measurement_verified=True,
                instrumented_resource_screen_passed=report["instrumented_resource_screen_passed"],
                original_failure=report["original_failure"], diagnostic_only=True)), flush=True)
        except Exception:
            if failure is None:
                raise
            # Keep the original workload failure authoritative. A missing
            # independent readback remains visible; no success is fabricated.
            raise failure
    if failure is not None:
        raise failure


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--portable-sha256", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    run(args.archive, args.commit, args.portable_sha256, args.output)
