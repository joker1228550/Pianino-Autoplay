"""Strict portable metadata controls; these fixtures are not native proof."""
from copy import deepcopy
import unittest

from diagnostic_owned_windows_receipt import (
    BOUNDS, MAX_CAPTURE_NS, POSITION, SCHEMA, SCOPE, TRACE_BOUNDS,
    canonical, digest, expected_keys, load_json, row_hash, validate_trace,
)


def fixture(steady=False):
    cycles = [dict(index=i, client_pid=100 if steady or i <= 25 else 200,
                   panel=1000 + i, elapsed_ms=i * 300) for i in range(1, 1001 if steady else 51)]
    original = dict(commit="a" * 40, passed=False, error="ValueError: original resource refusal",
        process=dict(pid=77, hwnd=10, ci=True, image_sha256="e" * 64), cycles=cycles,
        cycle_schema="pianino.diagnostic-cycles.steady.v1" if steady else "pianino.diagnostic-cycles.v3")
    raw = canonical(original)
    original_pin = dict(file="cycles.json", bytes=len(raw), sha256=digest(raw))
    snapshots = []
    for ordinal, (index, client) in enumerate(expected_keys(cycles, steady), 1):
        previous = cycles[index - 1] if index else None
        windows = [dict(hwnd=10, pid=77, tid=8, class_name="Pianino.Neon", visible=True,
                        parent_hwnd=0, owner_hwnd=0)]
        panel = previous["panel"] if previous else cycles[0]["panel"]
        if not previous:
            windows.append(dict(hwnd=panel, pid=77, tid=8, class_name="Pianino.Diagnostics",
                                visible=True, parent_hwnd=0, owner_hwnd=10))
        snapshots.append(dict(ordinal=ordinal, preceding_cycle=index,
            preceding_cycle_sha256=row_hash(previous) if previous else None,
            preceding_elapsed_ms=previous["elapsed_ms"] if previous else None,
            uia_pid=client, position=POSITION, panel_hwnd=panel, panel_live=not bool(previous),
            capture=dict(status="observed", windows=windows, pid=77, owner_hwnd=10,
                         started_ns=ordinal * 1000, finished_ns=ordinal * 1000 + 10,
                         enumerated_candidates=len(windows), distinct_candidates=len(windows))))
    trace = dict(schema=SCHEMA, commit=original["commit"], mode="steady" if steady else "short",
        diagnostic_only=True, atomic_with_resources=False, full_t34=False, physical_acceptance=False,
        scope=SCOPE, bounds=deepcopy(TRACE_BOUNDS), source_files=[], process=deepcopy(original["process"]),
        original_cycles=deepcopy(original_pin), progress=dict(file="owned-window-progress.jsonl", bytes=1, sha256="b" * 64),
        original_passed=False, original_error=original["error"], snapshots=snapshots)
    return trace, original, original_pin


class WindowReceiptTests(unittest.TestCase):
    def reject(self, mutate):
        trace, original, pin = fixture()
        mutate(trace)
        with self.assertRaises((ValueError, KeyError)):
            validate_trace(trace, original, pin)

    def test_full_short_and_steady_order_keep_original_failure(self):
        for steady, count in ((False, 54), (True, 1002)):
            with self.subTest(steady=steady):
                result = validate_trace(*fixture(steady))
                self.assertEqual(result["snapshots"], count)
                self.assertEqual(result["observed"], count)
                self.assertFalse(result["original_strict_screen_passed"])
                self.assertFalse(result["atomic_with_resources"])
                self.assertFalse(result["source_owner_fault_proven"])

    def test_transition_absence_and_new_client_cannot_be_skipped_or_rebound(self):
        self.reject(lambda t: t["snapshots"].pop(26))
        self.reject(lambda t: t["snapshots"][26].update(uia_pid=100))
        self.reject(lambda t: t["snapshots"][27].update(uia_pid=999))

    def test_preceding_sample_content_hash_and_elapsed_are_bound(self):
        self.reject(lambda t: t["snapshots"][10].update(preceding_cycle_sha256="0" * 64))
        self.reject(lambda t: t["snapshots"][10].update(preceding_elapsed_ms=999))
        self.reject(lambda t: t["original_cycles"].update(sha256="0" * 64))

    def test_foreign_pid_and_missing_main_owner_are_refused(self):
        self.reject(lambda t: t["snapshots"][1]["capture"]["windows"][0].update(pid=88))
        self.reject(lambda t: t["snapshots"][1]["capture"]["windows"][0].update(hwnd=11))

    def test_live_or_replaced_closed_panel_is_not_settled_evidence(self):
        self.reject(lambda t: t["snapshots"][1].update(panel_live=True))
        self.reject(lambda t: t["snapshots"][0].update(panel_hwnd=987))

    def test_titles_extra_fields_and_duplicate_handles_are_refused(self):
        self.reject(lambda t: t["snapshots"][1]["capture"]["windows"][0].update(title="private"))
        self.reject(lambda t: t["snapshots"][1].update(window_title="private"))
        self.reject(lambda t: t["snapshots"][1]["capture"]["windows"].append(
            deepcopy(t["snapshots"][1]["capture"]["windows"][0])))

    def test_nonfinite_boolean_truncated_and_nonmonotonic_metadata_are_refused(self):
        self.reject(lambda t: t["snapshots"][1]["capture"].update(started_ns=True))
        self.reject(lambda t: t["snapshots"][1]["capture"].update(started_ns=1))
        self.reject(lambda t: t["snapshots"][1]["capture"]["windows"][0].update(class_name="a" * 255))
        self.reject(lambda t: t["snapshots"][1]["capture"]["windows"][0].update(visible=1))
        with self.assertRaises(ValueError):
            load_json('{"value":NaN}')
        with self.assertRaises(ValueError):
            load_json('{"pid":77,"pid":88}')

    def test_metadata_refusal_is_retained_without_partial_rows_or_complete_claim(self):
        trace, original, pin = fixture()
        capture = trace["snapshots"][1]["capture"]
        capture.update(status="refused", reason="stale-window", windows=[])
        result = validate_trace(trace, original, pin)
        self.assertFalse(result["all_snapshots_observed"])
        self.assertEqual(result["observed"], 53)
        self.assertEqual(result["refused"], [dict(ordinal=2, preceding_cycle=1, reason="stale-window")])
        self.reject(lambda t: t["snapshots"][1]["capture"].update(status="refused", reason="stale-window"))

    def test_accepted_over_bound_snapshot_and_changed_original_result_are_refused(self):
        self.reject(lambda t: t["snapshots"][1]["capture"].update(finished_ns=MAX_CAPTURE_NS + 2001))
        self.reject(lambda t: t["snapshots"][1]["capture"].update(enumerated_candidates=BOUNDS["candidates"] + 1))
        self.reject(lambda t: t.update(original_passed=True))
        self.reject(lambda t: t.update(atomic_with_resources=True))
        self.reject(lambda t: t.update(full_t34=True))


if __name__ == "__main__":
    unittest.main()
