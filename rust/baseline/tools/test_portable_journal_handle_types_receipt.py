"""Passive evidence stays distinct from full-owner and ordinary acceptance."""
import copy
import json
from pathlib import Path
import unittest
from unittest.mock import patch

import portable_journal_handles_receipt as p
import test_portable_journal_handles_receipt as full
import test_portable_journal_soak_receipt as wire


def passive_fixture():
    rows, samples, known = full.fixture()
    for row in rows:
        del row["owner_before"]
        del row["owner_after"]
    return rows, samples, known


class PassiveTypesControls(unittest.TestCase):
    def test_passive_growth_is_classified_without_claiming_owner_or_ordinary_acceptance(self):
        rows, samples, known = passive_fixture()
        result = p.analyze_types(rows, samples, 100, 200, known)
        self.assertEqual(result["changes"][-1]["type_delta"], {"Event": 1})
        self.assertEqual(result["uia_owner"], dict(sampled=False,
            reason="passive-type-only-no-owner-window-messages", lifecycle_completion_used_as_acceptance=False))
        self.assertFalse(result["root_cause_proven"])
        self.assertFalse(result["object_identity_verified"])

    def test_full_owner_reader_rejects_passive_records_and_passive_rejects_injected_owner_data(self):
        rows, samples, known = passive_fixture()
        with self.assertRaises(ValueError):
            p.analyze(rows, samples, 100, 200, known)
        rows[0]["owner_before"] = dict.fromkeys(p.OWNER_METRICS, 0)
        with self.assertRaises(ValueError):
            p.analyze_types(rows, samples, 100, 200, known)
        rows, samples, known = full.fixture()
        with self.assertRaises(ValueError):
            p.analyze_types(rows, samples, 100, 200, known)

    def test_ambiguous_counts_missing_api_and_wrong_owner_stay_explicit(self):
        rows, samples, known = passive_fixture()
        rows[70]["before"]["handles"] -= 1
        rows[0]["handle_types"] = dict(status="unavailable", error_type="AttributeError")
        result = p.analyze_types(rows, samples, 100, 200, known)
        self.assertEqual(result["available_histograms"], 83)
        self.assertEqual(result["unresolved_observations"], 2)
        self.assertTrue(any(change["type_delta"] is None for change in result["changes"]))
        rows[1]["pid"] += 1
        with self.assertRaises(ValueError):
            p.analyze_types(rows, samples, 100, 200, known)


class PassiveRetainedControls(unittest.TestCase):
    # Reuse the complete synthetic journal/companion envelope, without
    # inheriting tests whose filenames deliberately describe another mode.
    put = full.RetainedReadback.put
    save = full.RetainedReadback.save

    def setUp(self):
        full.RetainedReadback.setUp(self)
        rows = [json.loads(line) for line in (self.root / "handle-observations.jsonl").read_bytes().splitlines()]
        for row in rows:
            del row["owner_before"]
            del row["owner_after"]
        self.probe.update(schema=p.TYPE_SCHEMA, scope=copy.deepcopy(p.TYPE_SCOPE))
        self.probe["observations"] = self.put(p.TYPE_OBSERVATIONS_FILE,
            b"".join((json.dumps(row) + "\n").encode() for row in rows))
        self.save_types()

    def save_types(self):
        self.probe["workload"] = self.put("workload-result.json", json.dumps(self.report).encode())
        self.put(p.TYPE_PROBE_FILE, json.dumps(self.probe).encode())

    def read(self, reader=p.verify_types):
        with patch.object(p, "portable_input", return_value=self.portable), \
                patch.object(p, "type_source", return_value=self.closure), \
                patch.object(p, "diagnostic_source", return_value=self.closure), \
                patch.object(p, "source_binding", return_value=self.closure), \
                patch.object(p, "inventory", return_value=self.inventory), \
                patch.object(p, "archive_bytes", return_value=self.files):
            return reader(Path("unused-fixture.zip"), self.root, wire.PRODUCT, wire.ARCHIVE)

    def test_original_failure_is_retained_by_the_new_schema_without_a_zero_owner_trace(self):
        result = self.read()
        self.assertEqual(result["schema"], p.TYPE_READBACK)
        self.assertTrue(result["measurement_verified"])
        self.assertFalse(result["instrumented_resource_screen_passed"])
        self.assertFalse(result["ordinary_resource_screen_replaced"])
        self.assertEqual(result["original_failure"], p.RESOURCE_FAILURE)
        self.assertEqual(result["scope"]["additional_owner_window_messages"], 0)
        self.assertIs(result["attribution"]["uia_owner"]["sampled"], False)
        self.assertNotIn("registered", result["attribution"]["uia_owner"])

    def test_schema_aliasing_claimed_owner_queries_and_false_success_are_rejected(self):
        original = copy.deepcopy(self.probe)
        for mutate in (
            lambda value:value.update(schema=p.SCHEMA),
            lambda value:value.update(scope=copy.deepcopy(p.SCOPE)),
            lambda value:value["scope"].update(additional_owner_window_messages=1),
            lambda value:value["scope"].update(additional_owner_window_messages=False),
            lambda value:value["scope"].update(uia_owner_counters_sampled=0),
            lambda value:value["scope"].update(target_handles_duplicated=True),
            lambda value:value["scope"].update(target_handles_closed=True),
            lambda value:value["scope"].update(root_cause_proven=True),
            lambda value:value.update(original_failure=None),
        ):
            self.probe = copy.deepcopy(original)
            mutate(self.probe)
            self.save_types()
            with self.assertRaises(ValueError):
                self.read()
        self.probe = original
        self.report["passed"] = True
        self.save_types()
        with self.assertRaises(ValueError):
            self.read()

    def test_old_reader_cannot_silently_treat_missing_owner_metrics_as_full_trace(self):
        # Renaming the passive envelope is insufficient.
        self.put("handle-probe.json", json.dumps(self.probe).encode())
        with self.assertRaises(ValueError):
            self.read(p.verify)
        # Even relabelling schema/scope and filenames cannot authorize it:
        # actual full-owner record validation still requires both boundaries.
        self.probe.update(schema=p.SCHEMA, scope=copy.deepcopy(p.SCOPE))
        self.probe["observations"] = self.put("handle-observations.jsonl",
            (self.root / p.TYPE_OBSERVATIONS_FILE).read_bytes())
        self.put("handle-probe.json", json.dumps(self.probe).encode())
        with self.assertRaises(ValueError):
            self.read(p.verify)

    def test_changed_bytes_wrong_duration_and_missing_phases_cannot_be_accepted(self):
        path = self.root / p.TYPE_OBSERVATIONS_FILE
        original = path.read_bytes()
        path.write_bytes(original + b" ")
        with self.assertRaises(ValueError):
            self.read()
        rows = original.splitlines(keepends=True)
        self.probe["observations"] = self.put(p.TYPE_OBSERVATIONS_FILE, b"".join(rows[:-1]))
        self.save_types()
        with self.assertRaises(ValueError):
            self.read()
        self.probe["observations"] = self.put(p.TYPE_OBSERVATIONS_FILE, original)
        self.report["elapsed_ms"] = 6000
        self.save_types()
        with self.assertRaises(ValueError):
            self.read()


if __name__ == "__main__":
    unittest.main()
