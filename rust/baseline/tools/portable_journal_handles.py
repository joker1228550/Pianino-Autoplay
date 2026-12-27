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
from diagnostic_handle_types import calibrate_known_types
from diagnostic_handle_probe import observe_phase, unavailable
from portable_journal_soak import JournalSoak
from portable_mixed_soak import execute
from portable_journal_handles_receipt import (
    PHASES, RESOURCE_FAILURE, SCHEMA, SCOPE, diagnostic_source, row, verify, write_report,
)


class HandleSoak(JournalSoak):
    trace_owner = True
    probe_schema, probe_scope = SCHEMA, SCOPE
    probe_file = "handle-probe.json"
    observations_file = "handle-observations.jsonl"
    readback_file = "handle-readback-native.json"
    source = staticmethod(diagnostic_source)
    readback = staticmethod(verify)

    def __init__(self, archive, commit, expected_sha, output):
        super().__init__(archive, commit, commit, expected_sha, output, 60, None)
        self.types = None
        self.observation_count = 0
        self.probe = dict(schema=self.probe_schema, scope=self.probe_scope, commit=commit, source=self.source(commit),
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
        value = observe_phase(self, index, phase, origin, resources, trace_owner=self.trace_owner)
        with (self.output / self.observations_file).open("a", encoding="utf-8", newline="\n") as stream:
            stream.write(json.dumps(value, allow_nan=False) + "\n")
        self.observation_count += 1


def run(archive, commit, expected_sha, output, *, proof_type=HandleSoak):
    if sys.platform != "win32":
        raise ValueError("handle probe requires actual Windows")
    proof = proof_type(archive, commit, expected_sha, output)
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
            observations = proof.output / proof.observations_file
            if observations.is_file():
                proof.probe["observations"] = row(proof.observations_file, observations.read_bytes())
            proof.probe["measurement_complete"] = (
                (failure is None or proof.probe["original_failure"] == RESOURCE_FAILURE)
                and proof.evidence.get("clean_exits") == 1 and proof.observation_count == len(proof.evidence["samples"]) * len(PHASES))
            write_report(proof.output / proof.probe_file, proof.probe)
        except Exception as error:
            proof.probe["measurement_complete"] = False
            if failure is None:
                raise
            print(f"Handle observation retention failed after original fault: {type(error).__name__}", file=sys.stderr)
    if proof.probe["measurement_complete"]:
        try:
            report = proof.readback(archive, proof.output, commit, expected_sha)
            write_report(proof.output / proof.readback_file, report)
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
