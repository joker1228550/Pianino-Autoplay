"""Meaningful refusal controls for the optional exact-Portable observer."""
import copy
import json
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import diagnostic_journal_phase_receipt as receipt


def counters(handles=267, cpu=10):
    return dict(private_bytes=54_000_000, working_set_bytes=74_000_000,
                handles=handles, gdi=78, user_objects=15, cpu_100ns=cpu)


def window_capture(identity, start):
    return dict(status="observed", windows=[dict(hwnd=identity["owner_hwnd"], pid=identity["pid"],
                tid=19, class_name="Pianino.Neon", visible=True, parent_hwnd=0, owner_hwnd=0)],
                pid=identity["pid"], owner_hwnd=identity["owner_hwnd"], started_ns=start + 200_000,
                finished_ns=start + 400_000, enumerated_candidates=6, distinct_candidates=4)


def fixture():
    identity = dict(pid=77, created_100ns=123456789, owner_hwnd=1000, exe_sha256=receipt.EXE_SHA256)
    origin, records, samples = 1_000_000_000_000, [], []
    offsets = (0, 1, 201, 351, 551, 552, 553)
    for cycle in range(1, receipt.CYCLES + 1):
        handles = 267 if cycle <= 10 else 269
        for phase, offset in zip(receipt.PHASES, offsets):
            ordinal = len(records) + 1
            elapsed = (cycle - 1) * 5000 + offset
            start = origin + elapsed * 1_000_000
            row = dict(ordinal=ordinal, cycle=cycle, phase=phase, started_ns=start,
                       finished_ns=start + 1_000_000, elapsed_start_ms=elapsed, elapsed_end_ms=elapsed + 1,
                       identity=dict(identity), before=counters(handles, ordinal * 2),
                       after=counters(handles, ordinal * 2 + 1),
                       handle_types=dict(status="observed", count=handles, by_type={"14": 100, "37": handles - 100}),
                       windows=window_capture(identity, start))
            records.append(row)
        samples.append(dict(cycle=cycle, elapsed_ms=(cycle - 1) * 5000 + 600, action_ms=600))
    report = dict(pid=77, hwnd=1000, passed=False, failure=receipt.RESOURCE_FAILURE, samples=samples)
    trace = dict(schema=receipt.SCHEMA, collector_commit="a" * 40, workload_commit=receipt.PRODUCT,
        collector_sources=[], workload_sources=[], bounds=receipt.BOUNDS, position=receipt.POSITION,
        identity=identity, origin_ns=origin, calibration=dict(status="observed", types={
            label: i for i, label in enumerate(sorted(receipt.TYPE_LABELS), 1)}),
        input={}, result={}, package_after={}, snapshots=records, original_passed=False,
        original_failure=receipt.RESOURCE_FAILURE, **receipt.SCOPE)
    progress = b"".join(receipt.canonical(row) + b"\n" for row in records)
    trace["progress"] = receipt.pin(progress, "phase-progress.jsonl")
    return trace, report, progress


def rebound(trace):
    progress = b"".join(receipt.canonical(row) + b"\n" for row in trace["snapshots"])
    trace["progress"] = receipt.pin(progress, "phase-progress.jsonl")
    return progress


def api_fixture():
    run = dict(id=receipt.RUN, run_attempt=receipt.ATTEMPT, head_sha=receipt.PRODUCT,
               head_commit=dict(tree_id=receipt.PRODUCT_TREE), path=".github/workflows/pianino-c9.yml",
               status="completed", conclusion="failure", repository=dict(full_name=receipt.REPOSITORY),
               head_repository=dict(full_name=receipt.REPOSITORY))
    job = dict(id=receipt.JOB, run_id=receipt.RUN, run_attempt=receipt.ATTEMPT, head_sha=receipt.PRODUCT,
               name="native-portable", status="completed", conclusion="failure")
    artifact = dict(id=receipt.ARTIFACT, name=f"pianino-c9-portable-{receipt.PRODUCT}-{receipt.RUN}-{receipt.ATTEMPT}",
        size_in_bytes=receipt.OUTER_BYTES, digest="sha256:" + receipt.OUTER_SHA256, expired=False,
        workflow_run=dict(id=receipt.RUN, head_sha=receipt.PRODUCT))
    return run, artifact, job


class PhaseTraceTests(unittest.TestCase):
    def test_complete_late_handle_growth_is_readable_without_changing_original_failure(self):
        trace, report, progress = fixture()
        result = receipt.validate_trace(trace, report, progress)
        self.assertEqual((result["records"], result["handle_type_observations"], result["owned_window_observations"]), (84, 84, 84))
        self.assertEqual(result["adjacent_handle_count_mismatches"], 0)
        self.assertFalse(report["passed"])
        self.assertEqual(report["failure"], receipt.RESOURCE_FAILURE)
        self.assertEqual(trace["snapshots"][-1]["handle_types"]["by_type"]["37"], 169)

    def test_explicit_unavailable_metadata_is_retained_and_counted(self):
        trace, report, _ = fixture()
        trace["snapshots"][0]["handle_types"] = dict(status="unavailable", ntstatus="c0000003")
        window = trace["snapshots"][0]["windows"]
        window.update(status="refused", reason="changed-window", windows=[])
        result = receipt.validate_trace(trace, report, rebound(trace))
        self.assertEqual((result["handle_type_observations"], result["owned_window_observations"]), (83, 83))

    def test_adjacent_counters_are_not_claimed_atomic_with_type_query(self):
        trace, report, _ = fixture()
        trace["snapshots"][10]["after"]["handles"] += 1
        result = receipt.validate_trace(trace, report, rebound(trace))
        self.assertEqual(result["adjacent_handle_count_mismatches"], 1)
        self.assertFalse(trace["atomic_with_resources"])

    def test_foreign_pid_reused_owner_or_creation_time_cannot_be_accepted(self):
        for field, value in (("pid", 78), ("owner_hwnd", 1001), ("created_100ns", 123456790),
                             ("exe_sha256", "f" * 64)):
            with self.subTest(field=field):
                trace, report, _ = fixture()
                trace["snapshots"][74]["identity"][field] = value
                with self.assertRaisesRegex(ValueError, "identity/order"):
                    receipt.validate_trace(trace, report, rebound(trace))

    def test_removed_reordered_repeated_or_foreign_phase_is_refused(self):
        for mutate in (
            lambda rows: rows.pop(70),
            lambda rows: rows.__setitem__(70, copy.deepcopy(rows[69])),
            lambda rows: rows[70].update(phase="extra-uia-query"),
            lambda rows: rows[70].update(cycle=11.0),
            lambda rows: rows[0].update(ordinal=True),
        ):
            trace, report, _ = fixture()
            mutate(trace["snapshots"])
            with self.assertRaises(ValueError):
                receipt.validate_trace(trace, report, rebound(trace))

    def test_clock_reversal_over_budget_or_post_sample_observation_is_refused(self):
        mutations = (
            lambda r: r.update(started_ns=r["started_ns"] - 9_000_000_000),
            lambda r: r.update(finished_ns=r["started_ns"] + receipt.BOUNDS["sample_ns"] + 1),
            lambda r: r.update(elapsed_end_ms=r["elapsed_end_ms"] + 1_000),
            lambda r: r["after"].update(cpu_100ns=0),
        )
        for mutate in mutations:
            trace, report, _ = fixture()
            mutate(trace["snapshots"][10])
            with self.assertRaises(ValueError):
                receipt.validate_trace(trace, report, rebound(trace))

    def test_raw_progress_and_final_snapshot_cannot_diverge(self):
        trace, report, progress = fixture()
        trace["snapshots"][4]["before"]["handles"] += 1
        with self.assertRaisesRegex(ValueError, "coverage"):
            receipt.validate_trace(trace, report, progress)
        trace, report, progress = fixture()
        with self.assertRaisesRegex(ValueError, "progress bytes"):
            receipt.validate_trace(trace, report, progress[:-1])

    def test_original_failure_and_false_acceptance_flags_are_not_editable(self):
        for key, value in (("original_passed", True), ("original_failure", None),
                           ("diagnostic_only", False), ("root_cause_proven", True),
                           ("full_T24_accepted", True), ("full_T34_accepted", True),
                           ("original_resource_gate_unchanged", False)):
            trace, report, progress = fixture()
            trace[key] = value
            with self.assertRaises(ValueError):
                receipt.validate_trace(trace, report, progress)

    def test_histogram_sum_names_raw_handles_and_extra_content_are_refused(self):
        bad = (
            dict(status="observed", count=2, by_type={"14": 1}),
            dict(status="observed", count=1, by_type={"File": 1}),
            dict(status="observed", count=1, by_type={"65536": 1}),
            dict(status="observed", count=1, by_type={"14": True}),
            dict(status="observed", count=1, by_type={"14": 1}, handles=[123]),
            dict(status="unavailable", ntstatus="c0000003", exception="private path"),
            dict(status="refused", reason="unknown"),
        )
        for value in bad:
            with self.subTest(value=value), self.assertRaises(ValueError):
                receipt.validate_types(value)

    def test_foreign_window_title_and_partial_refusal_are_refused(self):
        mutations = (
            lambda w: w["windows"][0].update(pid=78),
            lambda w: w["windows"][0].update(title="user document"),
            lambda w: w.update(status="refused", reason="changed-window"),
            lambda w: w["windows"].append(copy.deepcopy(w["windows"][0])),
            lambda w: w["windows"][0].update(class_name="bad\nclass"),
        )
        for mutate in mutations:
            trace, report, _ = fixture()
            mutate(trace["snapshots"][0]["windows"])
            with self.assertRaises(ValueError):
                receipt.validate_trace(trace, report, rebound(trace))

    def test_calibration_is_boot_local_closed_labels_only(self):
        trace, _, _ = fixture()
        receipt.validate_calibration(trace["calibration"])
        for mutate in (
            lambda v: v["types"].update(UnknownPath=1),
            lambda v: v["types"].update(File=v["types"]["Event"]),
            lambda v: v.update(object_names=["private object"]),
        ):
            value = copy.deepcopy(trace["calibration"])
            mutate(value)
            with self.assertRaises(ValueError):
                receipt.validate_calibration(value)


class OriginalOutcomeTests(unittest.TestCase):
    def test_resource_failure_remains_a_failure_and_success_is_separate(self):
        stats = dict(private_growth_within_10_percent=True, handle_medians_not_increased=False)
        report = dict(passed=False, failure=receipt.RESOURCE_FAILURE, resources=stats)
        self.assertFalse(receipt.screen_outcome(report, stats))
        report["passed"] = True
        with self.assertRaises(ValueError):
            receipt.screen_outcome(report, stats)
        stats = dict(private_growth_within_10_percent=True, handle_medians_not_increased=True)
        self.assertTrue(receipt.screen_outcome(dict(passed=True, resources=stats), stats))

    def test_another_late_failure_is_not_mislabelled_as_resource_only_completion(self):
        stats = dict(private_growth_within_10_percent=True, handle_medians_not_increased=False)
        for failure in (None, "TimeoutError: stuck owner", receipt.RESOURCE_FAILURE + " ignored"):
            with self.assertRaises(ValueError):
                receipt.screen_outcome(dict(passed=False, failure=failure, resources=stats), stats)

    def test_wrong_attempt_producer_artifact_and_successful_job_are_refused(self):
        run, artifact, job = api_fixture()
        normalized = receipt.producer_identity(run, artifact, job)
        self.assertEqual(normalized["run"]["conclusion"], "failure")
        mutations = (
            lambda r, a, j: r.update(run_attempt=2),
            lambda r, a, j: r.update(run_attempt=True),
            lambda r, a, j: r.update(head_sha="f" * 40),
            lambda r, a, j: r.update(conclusion="success"),
            lambda r, a, j: a.update(id=receipt.ARTIFACT + 1),
            lambda r, a, j: a.update(expired=True),
            lambda r, a, j: a.update(digest="sha256:" + "f" * 64),
            lambda r, a, j: j.update(conclusion="success"),
            lambda r, a, j: j.update(head_sha="f" * 40),
        )
        for mutate in mutations:
            run, artifact, job = api_fixture()
            mutate(run, artifact, job)
            with self.assertRaises(ValueError):
                receipt.producer_identity(run, artifact, job)

    def test_changed_original_archive_is_refused_before_zip_read(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "changed.zip"
            path.write_bytes(b"not the original ZIP")
            with self.assertRaisesRegex(ValueError, "artifact bytes"):
                receipt.artifact_members(path)

    def test_source_bytes_and_actual_checkout_are_both_bound(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q", str(root)], check=True)
            (root / "probe.py").write_text("VALUE = 1\n", encoding="utf-8")
            subprocess.run(["git", "add", "probe.py"], cwd=root, check=True)
            subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                            "commit", "-q", "-m", "fixture"], cwd=root, check=True)
            commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root).decode().strip()
            rows = receipt.source_pins(root, commit, ("probe.py",))
            self.assertEqual(rows[0]["sha256"], receipt.digest(b"VALUE = 1\n"))
            (root / "probe.py").write_text("VALUE = 2\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "source bytes"):
                receipt.source_pins(root, commit, ("probe.py",))
            with self.assertRaisesRegex(ValueError, "checkout commit"):
                receipt.source_pins(root, "f" * 40, ("probe.py",))

    def test_identical_cached_module_from_another_checkout_is_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in ("original", "other"):
                (root / name).mkdir()
                (root / name / "probe.py").write_bytes(b"VALUE = 1\n")
            pin = receipt.pin(b"VALUE = 1\n", "probe.py")
            with patch.dict(receipt.sys.modules, {"probe": SimpleNamespace(__file__=root / "other/probe.py")}):
                with self.assertRaisesRegex(ValueError, "another checkout"):
                    receipt.guard_cached_sources(root / "original", [pin])
            with patch.dict(receipt.sys.modules, {"probe": SimpleNamespace(__file__=root / "original/probe.py")}):
                receipt.guard_cached_sources(root / "original", [pin])

    def test_json_duplicate_keys_nonfinite_and_unknown_record_fields_are_refused(self):
        for raw in (b'{"a":1,"a":2}', b'{"a":NaN}'):
            with self.assertRaises(ValueError):
                receipt.parse(raw)
        trace, report, _ = fixture()
        trace["snapshots"][0]["kernel_address"] = 123
        with self.assertRaises(ValueError):
            receipt.validate_trace(trace, report, rebound(trace))


if __name__ == "__main__":
    unittest.main()
