"""Refuse ambiguous attribution, changed owners and incomplete native runs."""
import copy
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import portable_journal_handles_receipt as p
import test_portable_journal_soak_receipt as wire
from portable_journal_handles_receipt import OWNER_METRICS, PHASES, KNOWN_TYPES, analyze, histogram, calibration


def fixture():
    known = dict(status="observed", types={name: index + 1 for index, name in enumerate(KNOWN_TYPES)})
    phases, samples = [], []
    for cycle in range(1, 13):
        count = 268 if cycle < 11 else 269 if cycle == 11 else 270
        for phase_index, phase in enumerate(PHASES):
            elapsed = (cycle - 1) * 5000 + phase_index * 80
            counters = dict(private_bytes=52_000_000, working_set_bytes=72_000_000,
                handles=count, gdi=78, user_objects=15, cpu_100ns=elapsed)
            owner = dict.fromkeys(OWNER_METRICS, 0)
            owner.update(created=20, dropped=10, registered=10, disconnected=10,
                         idle_flushes=elapsed, deferred_flushes=cycle)
            phases.append(dict(cycle=cycle, phase=phase, pid=100, hwnd=200,
                started_ms=elapsed, finished_ms=elapsed, before=copy.deepcopy(counters), after=counters,
                owner_before=copy.deepcopy(owner), owner_after=owner,
                handle_types=dict(status="observed", count=count, by_type={"1": count - 200, "9": 200})))
        samples.append(dict(elapsed_ms=elapsed + 20))
    return phases, samples, known


class Attribution(unittest.TestCase):
    def evaluate(self, values):
        phases, samples, known = values
        return analyze(phases, samples, 100, 200, known)

    def test_late_event_growth_is_classified_without_a_leak_or_acceptance_claim(self):
        value = self.evaluate(fixture())
        self.assertEqual([(r["to_cycle"], r["type_delta"]) for r in value["changes"]],
                         [(11, {"Event": 1}), (12, {"Event": 1})])
        self.assertEqual(value["stable_count_brackets"], 84)
        self.assertFalse(value["root_cause_proven"])
        self.assertFalse(value["object_identity_verified"])
        self.assertEqual(value["uia_owner"]["stable_brackets"], 84)
        self.assertFalse(value["uia_owner"]["lifecycle_completion_used_as_acceptance"])

    def test_deferred_uia_retirement_is_reported_without_replacing_the_handle_gate(self):
        values = fixture()
        values[0][6]["owner_before"]["retired"] = 2
        values[0][6]["owner_before"]["pending_events"] = 3
        values[0][6]["owner_after"]["pending_events"] = 1
        result = self.evaluate(values)
        self.assertEqual(result["uia_owner"]["stable_brackets"], 83)
        self.assertEqual(result["uia_owner"]["pending_work_observations"], 1)
        self.assertEqual(result["uia_owner"]["observations"][6]["pending_work_at_end"], 1)
        self.assertFalse(result["root_cause_proven"])
        self.assertEqual(result["changes"][-1]["type_delta"], {"Event": 1})

    def test_missing_unavailable_backwards_or_raw_owner_trace_is_refused(self):
        def missing(v): del v[0][0]["owner_before"]
        def no_metric(v): v[0][0]["owner_before"]["pending_invokes"] = -1
        def backwards(v): v[0][1]["owner_after"]["created"] = 19
        def false_bool(v): v[0][0]["owner_before"]["retired"] = False
        def raw(v): v[0][0]["owner_before"]["raw_provider"] = 123
        for mutation in (missing, no_metric, backwards, false_bool, raw):
            value = fixture(); mutation(value)
            with self.subTest(mutation=mutation.__name__), self.assertRaises(ValueError): self.evaluate(value)

    def test_concurrent_handle_change_is_explicitly_unresolved(self):
        values = fixture()
        values[0][70]["before"]["handles"] -= 1
        result = self.evaluate(values)
        change = result["changes"][0]
        self.assertEqual(change["handle_count_delta"], 1)
        self.assertIsNone(change["type_delta"])
        self.assertFalse(change["attribution_resolved"])
        self.assertEqual(result["unresolved_observations"], 1)

    def test_equal_counts_with_different_types_remain_observable(self):
        values = fixture()
        values[0][5]["handle_types"]["by_type"] = {"1": 67, "9": 200, "42": 1}
        changes = self.evaluate(values)["changes"]
        self.assertEqual(changes[0]["handle_count_delta"], 0)
        self.assertEqual(changes[0]["type_delta"], {"Event": -1, "unclassified-42": 1})

    def test_missing_api_is_not_reported_as_zero_or_as_a_named_type(self):
        values = fixture()
        values[2].clear(); values[2].update(status="unavailable", error_type="AttributeError")
        values[0][0]["handle_types"] = dict(status="unavailable", ntstatus="c0000002")
        result = self.evaluate(values)
        self.assertEqual(result["available_histograms"], 83)
        self.assertFalse(result["known_types_available"])
        self.assertEqual(result["changes"][-1]["type_delta"], {"unclassified-1": 1})

    def test_owner_phase_truncation_and_clock_mutations_are_rejected(self):
        def bad_pid(v): v[0][35]["pid"] = 101
        def bad_hwnd(v): v[0][35]["hwnd"] = 201
        def bad_order(v): v[0][35]["phase"] = "stopped"
        def bad_cycle(v): v[0][35]["cycle"] = 99
        def incomplete(v): v[0].pop()
        def backward(v): v[0][35]["started_ms"] = 0
        def too_slow(v): v[0][35]["finished_ms"] += 2100
        def wrong_sample(v): v[1][0]["elapsed_ms"] = 0
        def backwards_cpu(v): v[0][35]["after"]["cpu_100ns"] = 0
        for mutation in (bad_pid, bad_hwnd, bad_order, bad_cycle, incomplete,
                         backward, too_slow, wrong_sample, backwards_cpu):
            with self.subTest(mutation=mutation.__name__):
                value = fixture(); mutation(value)
                with self.assertRaises(ValueError): self.evaluate(value)

    def test_raw_handles_extra_payload_and_ambiguous_calibration_are_refused(self):
        values = fixture()
        values[0][0]["handle_types"]["raw_handles"] = [123]
        with self.assertRaises(ValueError): self.evaluate(values)
        values = fixture()
        values[2]["types"]["Thread"] = values[2]["types"]["Event"]
        with self.assertRaises(ValueError): self.evaluate(values)
        with self.assertRaises(ValueError):
            calibration(dict(status="unavailable", error_type="OSError", paths=["uncontrolled"]))

    def test_invalid_histograms_are_refused(self):
        cases = [dict(status="observed", count=2, by_type={"1": 1}),
                 dict(status="observed", count=1, by_type={"0": 1}),
                 dict(status="observed", count=1, by_type={"65536": 1}),
                 dict(status="observed", count=1, by_type={"01": 1}),
                 dict(status="observed", count=True, by_type={"1": 1}),
                 dict(status="observed", count=1, by_type={"1": True}),
                 dict(status="observed", count=16385, by_type={"1": 16385}),
                 dict(status="unavailable", ntstatus="arbitrary"),
                 dict(status="passed")]
        for value in cases:
            with self.subTest(value=value), self.assertRaises(ValueError): histogram(value)


class RetainedReadback(unittest.TestCase):
    """Constructed protocol fixtures; never Windows or product evidence."""
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.portable = SimpleNamespace(raw=b"structural fixture, not a binary",
            source_commit=wire.PRODUCT, sha256=wire.ARCHIVE, schema="fixture", inventory_sha256="f" * 64,
            files={"Pianino_Studio.exe": b"not a PE", "pianino-profile.exe": b"not a companion"})
        self.closure = dict(commit=wire.PRODUCT, tree="d" * 40, files=[])
        self.inventory = dict(fixture="not a real Portable")
        report, replies = wire.transcript_fixture()
        phases, _, known = fixture()
        samples = []
        for value in phases:
            value.update(pid=wire.PID, hwnd=42)
            if value["phase"] == "hud-cancelled":
                samples.append(dict(value["after"], pid=wire.PID, cycle=value["cycle"],
                    elapsed_ms=value["finished_ms"] + 20, action_ms=500,
                    run_id=2 * value["cycle"] + 1, stopped=True, hud_cancelled=True))
        self.report = report
        report.update(controller=self.closure, portable=p.zip_binding(self.portable), inventory_before=self.inventory,
            exe_sha256=p.digest(self.portable.files["Pianino_Studio.exe"]),
            worker_sha256=p.digest(self.portable.files["pianino-profile.exe"]), samples=samples, elapsed_ms=60000,
            resources=p.inspect_samples(samples, wire.PID, 60, development_smoke=True),
            passed=False, failure=p.RESOURCE_FAILURE)
        report["fixture"] = self.put("fixture.mid", p.fixture_bytes())
        report["fixture_after_sha256"] = p.digest(p.fixture_bytes())
        report["transcript"] = self.put("accessibility-client-transcript.jsonl", wire.serialized_transcript(report, replies))
        self.put("samples.jsonl", b"".join((json.dumps(v) + "\n").encode() for v in samples))
        raw, _ = p.journal_bytes(wire.journal(), wire.PID, wire.PRODUCT, 60)
        report["journal_files"] = [self.put("journal/" + name, data) for name, data in wire.journal().items()]
        resources = wire.resource(raw)
        report["journal_resource"] = self.put("journal/" + wire.NAME.replace(".pndiag", ".pnresource"), resources)
        lines, _ = p.resource_coverage(resources, raw, 60)
        self.files = wire.exported_fixture(raw, lines)
        cli, archive, marker = wire.cli_fixture(self.root, self.files)
        report.update(cli)
        report["journal_export"] = self.put("journal-export/diagnostics.zip", archive)
        report["journal_manifest"] = self.put("journal-export/diagnostics.manifest", marker)
        self.probe = dict(schema=p.SCHEMA, scope=copy.deepcopy(p.SCOPE), commit=wire.PRODUCT,
            source=self.closure, portable=p.zip_binding(self.portable), requested_seconds=60,
            borrowed_workload_process_handle=True, observer_pid=999, measurement_complete=True,
            original_failure=p.RESOURCE_FAILURE, observer_cleanup_errors=[], type_calibration=known,
            observations=self.put("handle-observations.jsonl", b"".join((json.dumps(v) + "\n").encode() for v in phases)))
        self.save()

    def put(self, name, data):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        return p.row(name, data)

    def save(self):
        self.probe["workload"] = self.put("workload-result.json", json.dumps(self.report).encode())
        self.put("handle-probe.json", json.dumps(self.probe).encode())

    def verify(self):
        # Only the external package/source envelopes are fixture boundaries;
        # journal/resource wire bytes, UIA transcripts, samples and companion
        # protocol are parsed by their real independent readers.
        with patch.object(p, "portable_input", return_value=self.portable), \
             patch.object(p, "diagnostic_source", return_value=self.closure), \
             patch.object(p, "source_binding", return_value=self.closure), \
             patch.object(p, "inventory", return_value=self.inventory), \
             patch.object(p, "archive_bytes", return_value=self.files):
            return p.verify(Path("unused-fixture.zip"), self.root, wire.PRODUCT, wire.ARCHIVE)

    def test_original_resource_failure_survives_successful_diagnostic_readback(self):
        result = self.verify()
        self.assertTrue(result["measurement_verified"])
        self.assertFalse(result["instrumented_resource_screen_passed"])
        self.assertFalse(result["ordinary_resource_screen_replaced"])
        self.assertEqual(result["original_failure"], p.RESOURCE_FAILURE)
        self.assertEqual(result["resources"]["baseline"]["handles"], 268)
        self.assertEqual(result["resources"]["final"]["handles"], 269)
        self.assertEqual((self.root / "workload-result.json").read_bytes(), json.dumps(self.report).encode())

    def test_false_pass_different_fault_timeout_and_source_relabel_are_refused(self):
        original = copy.deepcopy(self.report)
        for field, value in (("passed", True), ("failure", None), ("failure", "TimeoutError: bounded"),
                             ("elapsed_ms", 6000), ("clean_exits", 0), ("product_commit", "b" * 40),
                             ("logger_enabled", False), ("full_T24_accepted", True), ("schema", "arbitrary")):
            with self.subTest(field=field, value=value):
                self.report = dict(copy.deepcopy(original), **{field: value}); self.save()
                with self.assertRaises(ValueError): self.verify()

    def test_changed_retained_observation_or_original_fault_bytes_are_refused(self):
        for name in ("handle-observations.jsonl", "workload-result.json"):
            path = self.root / name
            original = path.read_bytes(); path.write_bytes(original + b" ")
            with self.subTest(name=name), self.assertRaises(ValueError): self.verify()
            path.write_bytes(original)

    def test_incomplete_observer_and_acceptance_or_foreign_handle_claims_are_refused(self):
        original = copy.deepcopy(self.probe)
        for field, value in (("measurement_complete", False), ("observer_pid", wire.PID),
                             ("borrowed_workload_process_handle", False), ("original_failure", None),
                             ("observer_cleanup_errors", ["OSError"])):
            self.probe = dict(copy.deepcopy(original), **{field: value}); self.save()
            with self.subTest(field=field), self.assertRaises(ValueError): self.verify()
        for key in ("production_acceptance", "target_handles_closed", "target_handles_duplicated", "root_cause_proven"):
            self.probe = copy.deepcopy(original); self.probe["scope"][key] = True; self.save()
            with self.subTest(key=key), self.assertRaises(ValueError): self.verify()


if __name__ == "__main__":
    unittest.main()
