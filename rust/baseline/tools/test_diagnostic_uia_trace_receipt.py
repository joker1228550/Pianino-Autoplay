"""Negative controls for native trace identity, completeness and attribution."""
from copy import deepcopy
import json
from pathlib import Path
import tempfile
import unittest

import diagnostic_uia_trace_receipt as receipt


def counter(qpc, *, handles=10, valid=15):
    return dict(qpc=qpc, handles=handles, gdi=3, user=4, valid=valid, error=0)


def span(number=1, parent=0, start=10, end=20, tid=7, *, site=1, before=10, after=11):
    return dict(kind="span", id=number, parent=parent, site=site, object=1, serial=1,
        hwnd=77, owner_tid=7, tid=tid, thread_created_filetime=101 if tid == 7 else 102,
        identity_valid=True, argument=0, ref_before=-1, result=0, aux=0,
        completed=True, active_begin=1, active_end=1,
        before=counter(start, handles=before, valid=15 if tid == 7 else 3),
        after=counter(end, handles=after, valid=15 if tid == 7 else 3))


def fixture(spans=None):
    spans = [span()] if spans is None else spans
    header = dict(kind="header", schema=receipt.SCHEMA, pid=42, process_created_filetime=100,
        owner_tid=7, owner_created_filetime=101, qpc_frequency=10_000_000,
        ring_capacity=receipt.RING, span_capacity=receipt.SPANS, drain_capacity=receipt.DRAINS,
        record_bytes=256, allocated_bytes=40_000_000,
        preallocation_before=counter(1), preallocation_after=counter(2))
    drain = dict(kind="drain", ordinal=1, before=counter(100), after=counter(101), copied=len(spans),
        queue_pending_after=0, archive_records=len(spans), dropped_full=0, dropped_contended=0, archive_overflow=0)
    footer = dict(kind="footer", normal_shutdown=True, complete=True, spans_started=len(spans),
        spans_finished=len(spans), recorded_spans=len(spans), written_spans=len(spans), written_drains=1,
        **dict.fromkeys(receipt.ZERO_FOOTER, 0), maximum_active_spans=4,
        state_retained_for_active_callbacks=False, dump_after_cleanup=True, strict_t34_accepted=False,
        root_cause_proven=False, physical_acceptance=False)
    return [header, *spans, drain, footer]


def encode(rows):
    return ("\n".join(json.dumps(row, allow_nan=False) for row in rows) + "\n").encode()


def qualification_fixture():
    spans = [span(i, site=100+i, start=10*i, end=10*i+5, before=10, after=10)
             for i in range(1, 8)]
    spans[0]["after"]["handles"] = 11
    spans[1]["before"]["handles"] = 11
    spans[2]["after"]["user"] = 5
    spans[3]["before"]["user"] = 5
    spans[4]["after"]["qpc"] = 68
    spans[5].update(parent=5, active_begin=2, active_end=2)
    boundaries = []
    for item, value, name in zip(spans[:4], (1001, 1, 1002, 1),
                                 ("create_event", "close_event", "create_menu", "destroy_menu")):
        item["result"] = value
        before, after = deepcopy(item["before"]), deepcopy(item["after"])
        before["qpc"] -= 1; after["qpc"] += 1
        boundaries.append(dict(name=name, span_id=item["id"], site=item["site"], raw_return=value,
            succeeded=True, before=before, after=after, expected_delta=receipt.counter_delta(before, after)))
    # Completion order is different from begin/identity order for nesting.
    rows = fixture(spans[:4] + [spans[5], spans[4], spans[6]])
    oracle = dict(schema="pianino.t34-uia-native-trace.fixture.v1", pid=42, process_created_filetime=100,
        tid=7, thread_created_filetime=101, trace_file="uia-native-trace.jsonl", disabled_noop=True,
        last_error_preserved=True, admission_stop_kept_live_state=True, menu_warmup_succeeded=True,
        cleanup_errors=[], boundaries=boundaries)
    return rows, oracle


class TraceReadbackTests(unittest.TestCase):
    def test_observed_leaf_delta_remains_diagnostic_not_a_causal_or_acceptance_claim(self):
        read = receipt.read_trace(encode(fixture()))
        result = receipt.summarize(*read)
        self.assertEqual(result["reported_resource_changes"][0]["delta"], dict(handles=1, gdi=0, user=0))
        self.assertTrue(result["reported_resource_changes"][0]["isolated_among_recorded_spans"])
        self.assertFalse(result["root_cause_proven"])
        self.assertFalse(result["strict_t34_accepted"])

    def test_nested_completion_order_is_valid_but_neither_interval_is_isolated(self):
        parent, child = span(start=10, end=40), span(2, 1, 15, 20)
        result = receipt.summarize(*receipt.read_trace(encode(fixture([child, parent]))))
        self.assertEqual(len(result["reported_resource_changes"]), 2)
        self.assertFalse(any(row["isolated_among_recorded_spans"] for row in result["reported_resource_changes"]))

    def test_another_thread_overlapping_between_endpoints_prevents_isolated_attribution(self):
        first, second = span(start=10, end=40), span(2, start=15, end=20, tid=9)
        result = receipt.summarize(*receipt.read_trace(encode(fixture([second, first]))))
        self.assertFalse(any(row["isolated_among_recorded_spans"] for row in result["reported_resource_changes"]))
        self.assertEqual(len(result["thread_generations"]), 2)

    def test_unknown_counter_is_not_a_zero_or_a_resource_recovery(self):
        rows = fixture(); rows[1]["after"]["valid"] = 1; rows[1]["after"]["handles"] = 0
        result = receipt.summarize(*receipt.read_trace(encode(rows)))
        self.assertEqual(result["resource_change_spans"], 0)

    def test_unavailable_qpc_excludes_interval_attribution(self):
        rows = fixture(); rows[1]["after"]["valid"] = 14; rows[1]["after"]["qpc"] = 0
        result = receipt.summarize(*receipt.read_trace(encode(rows)))
        self.assertEqual(result["qpc_unavailable"], 1)
        self.assertEqual(result["resource_change_spans"], 0)

    def test_untimed_nested_child_prevents_parent_isolation(self):
        parent, child = span(start=10, end=40), span(2, 1, 15, 20)
        child.update(active_begin=2, active_end=2)
        for item in (child["before"], child["after"]): item.update(valid=14, qpc=0)
        result = receipt.summarize(*receipt.read_trace(encode(fixture([child, parent]))))
        self.assertEqual(result["qpc_unavailable"], 1)
        self.assertFalse(result["reported_resource_changes"][0]["isolated_among_recorded_spans"])

    def test_untimed_concurrent_callback_prevents_any_isolation(self):
        first, second = span(start=10, end=40), span(2, start=15, end=20, tid=9)
        second.update(active_begin=2, active_end=2)
        for item in (second["before"], second["after"]): item.update(valid=2, qpc=0)
        result = receipt.summarize(*receipt.read_trace(encode(fixture([second, first]))))
        self.assertEqual(result["qpc_unavailable"], 1)
        self.assertFalse(result["reported_resource_changes"][0]["isolated_among_recorded_spans"])

    def test_equal_clock_ticks_do_not_establish_exclusive_order(self):
        result = receipt.summarize(*receipt.read_trace(encode(fixture([span(), span(2, start=20, end=30)]))))
        self.assertFalse(any(row["isolated_among_recorded_spans"] for row in result["reported_resource_changes"]))

    def test_every_loss_or_active_shutdown_field_blocks_completeness(self):
        for key in receipt.ZERO_FOOTER:
            with self.subTest(key=key):
                rows = fixture(); rows[-1][key] = 1
                with self.assertRaises(ValueError): receipt.read_trace(encode(rows))

    def test_incomplete_or_retained_native_state_cannot_pass(self):
        for key, value in (("complete", False), ("normal_shutdown", False),
                           ("dump_after_cleanup", False), ("state_retained_for_active_callbacks", True)):
            with self.subTest(key=key):
                rows = fixture(); rows[-1][key] = value
                with self.assertRaises(ValueError): receipt.read_trace(encode(rows))

    def test_production_or_root_cause_claim_in_footer_is_rejected(self):
        for key in ("strict_t34_accepted", "root_cause_proven", "physical_acceptance"):
            rows = fixture(); rows[-1][key] = True
            with self.assertRaises(ValueError): receipt.read_trace(encode(rows))

    def test_source_and_owner_birth_cannot_be_substituted(self):
        for path, value in (("thread_created_filetime", 99), ("thread_created_filetime", 102), ("owner_tid", 8)):
            rows = fixture(); rows[1][path] = value
            with self.assertRaises(ValueError): receipt.read_trace(encode(rows))

    def test_unknown_identity_does_not_publish_a_birth(self):
        rows = fixture(); rows[1]["identity_valid"] = False
        with self.assertRaises(ValueError): receipt.read_trace(encode(rows))
        rows[1]["thread_created_filetime"] = 0
        result = receipt.summarize(*receipt.read_trace(encode(rows)))
        self.assertEqual(result["identity_unavailable"], 1)
        self.assertFalse(result["reported_resource_changes"][0]["isolated_among_recorded_spans"])

    def test_background_callback_cannot_claim_gui_query(self):
        rows = fixture([span(tid=9)]); rows[1]["before"]["valid"] = 15
        with self.assertRaises(ValueError): receipt.read_trace(encode(rows))

    def test_reference_result_must_match_the_same_atomic_before_value(self):
        for site, result in ((8, 4), (9, 2)):
            rows = fixture([span(site=site)]); rows[1].update(ref_before=3, result=result)
            receipt.read_trace(encode(rows))
            rows[1]["result"] = 8
            with self.assertRaises(ValueError): receipt.read_trace(encode(rows))

    def test_zero_final_release_does_not_require_a_live_object(self):
        rows = fixture([span(site=9)]); rows[1].update(ref_before=1, result=0)
        self.assertEqual(receipt.read_trace(encode(rows))[1][0]["result"], 0)

    def test_non_reference_operation_cannot_claim_reference_count(self):
        rows = fixture(); rows[1]["ref_before"] = 2
        with self.assertRaises(ValueError): receipt.read_trace(encode(rows))

    def test_missing_duplicate_and_future_parent_spans_fail(self):
        variants = [fixture([span(), span()]), fixture([span(2)]), fixture([span(parent=1)])]
        for rows in variants:
            with self.assertRaises(ValueError): receipt.read_trace(encode(rows))

    def test_nested_parent_must_be_same_generation_and_contain_child(self):
        for child in (span(2, 1, 15, 20, tid=9), span(2, 1, 15, 90)):
            with self.assertRaises(ValueError): receipt.read_trace(encode(fixture([child, span(end=40)])))

    def test_native_clocks_cannot_reverse_or_precede_preallocation(self):
        for before, after in ((0, 20), (20, 10), (1, 20)):
            rows = fixture(); rows[1]["before"]["qpc"] = before; rows[1]["after"]["qpc"] = after
            with self.assertRaises(ValueError): receipt.read_trace(encode(rows))

    def test_drain_counts_and_clock_are_bound_to_retained_completions(self):
        for key, value in (("copied", 0), ("archive_records", 0), ("queue_pending_after", 1), ("ordinal", True)):
            rows = fixture(); rows[-2][key] = value
            with self.assertRaises(ValueError): receipt.read_trace(encode(rows))
        rows = fixture(); rows[-2]["before"]["qpc"] = 4; rows[-2]["after"]["qpc"] = 5
        with self.assertRaises(ValueError): receipt.read_trace(encode(rows))

    def test_unknown_schema_field_type_and_extra_rows_are_rejected(self):
        variants = []
        for key, value in (("schema", "future"), ("ring_capacity", 8192.0), ("owner_tid", True)):
            rows = fixture(); rows[0][key] = value; variants.append(rows)
        rows = fixture(); rows[1]["invented"] = 1; variants.append(rows)
        rows = fixture(); rows.insert(-1, deepcopy(rows[0])); variants.append(rows)
        for rows in variants:
            with self.assertRaises(ValueError): receipt.read_trace(encode(rows))

    def test_duplicate_json_nonfinite_and_partial_final_line_fail(self):
        for raw in (b'{"a":1,"a":2}', b'{"a":NaN}'):
            with self.assertRaises(ValueError): receipt.parse_json(raw)
        with self.assertRaises(ValueError): receipt.read_trace(encode(fixture())[:-1])

    def test_required_real_uia_sites_cannot_be_replaced_by_one_primitive_probe(self):
        with self.assertRaises(ValueError): receipt.read_trace(encode(fixture()), require_sites=True)

    def test_retained_digest_length_and_path_are_checked(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary); raw = encode(fixture()); (root / "trace.jsonl").write_bytes(raw)
            row = dict(file="trace.jsonl", bytes=len(raw), sha256=receipt.digest(raw))
            self.assertEqual(receipt.checked_file(root, row), raw)
            for key, value in (("file", "../trace.jsonl"), ("bytes", len(raw)+1), ("sha256", "0"*64)):
                changed = dict(row); changed[key] = value
                with self.assertRaises(ValueError): receipt.checked_file(root, changed)


class QualificationReadbackTests(unittest.TestCase):
    def test_cargo_invocation_must_come_from_one_actual_test_artifact(self):
        item = dict(reason="compiler-artifact", target=dict(name="pianino-neon"),
                    profile=dict(test=True), executable="C:/target/pianino-neon-test.exe")
        self.assertEqual(receipt.qualification_artifact(encode([item])), item)
        for rows in ([], [item, item], [dict(item, profile=dict(test=False))],
                     [dict(item, target=dict(name="another-bin"))]):
            with self.assertRaises(ValueError): receipt.qualification_artifact(encode(rows))

    def test_exact_primitive_open_close_oracles_remain_separate_from_uia_workload(self):
        rows, oracle = qualification_fixture()
        result = receipt.qualification_bytes(encode(rows), oracle)
        self.assertEqual(result["spans"], 7)
        self.assertTrue(result["actual_kernel_handle_open_close"])
        self.assertFalse(result["strict_t34_accepted"])
        with self.assertRaises(ValueError): receipt.read_trace(encode(rows), require_sites=True)

    def test_resource_delta_must_match_both_actual_boundary_and_fixed_primitive_contract(self):
        for change_oracle in (False, True):
            rows, oracle = qualification_fixture()
            rows[1]["after"]["handles"] += 1
            if change_oracle:
                oracle["boundaries"][0]["after"]["handles"] += 1
                oracle["boundaries"][0]["expected_delta"]["handles"] += 1
            with self.assertRaises(ValueError): receipt.qualification_bytes(encode(rows), oracle)

    def test_native_api_return_is_bound_and_cannot_be_zero(self):
        for result in (0, 999):
            rows, oracle = qualification_fixture()
            oracle["boundaries"][0]["raw_return"] = result
            with self.assertRaises(ValueError): receipt.qualification_bytes(encode(rows), oracle)

    def test_failed_warmup_noop_last_error_or_admission_stop_cannot_qualify(self):
        for field in ("menu_warmup_succeeded", "disabled_noop", "last_error_preserved", "admission_stop_kept_live_state"):
            rows, oracle = qualification_fixture(); oracle[field] = False
            with self.assertRaises(ValueError): receipt.qualification_bytes(encode(rows), oracle)

    def test_oracle_thread_process_and_trace_name_cannot_be_replaced(self):
        for field, value in (("pid", 99), ("thread_created_filetime", 102), ("trace_file", "alternate.jsonl")):
            rows, oracle = qualification_fixture(); oracle[field] = value
            with self.assertRaises(ValueError): receipt.qualification_bytes(encode(rows), oracle)

    def test_missing_native_counter_or_reversed_external_bracket_cannot_qualify(self):
        rows, oracle = qualification_fixture(); rows[1]["after"]["valid"] = 1
        with self.assertRaises(ValueError): receipt.qualification_bytes(encode(rows), oracle)
        rows, oracle = qualification_fixture(); oracle["boundaries"][0]["after"]["qpc"] = 11
        with self.assertRaises(ValueError): receipt.qualification_bytes(encode(rows), oracle)

    def test_nested_lifetime_or_primitive_site_cannot_be_substituted(self):
        rows, oracle = qualification_fixture(); rows[5]["parent"] = 0
        with self.assertRaises(ValueError): receipt.qualification_bytes(encode(rows), oracle)
        rows, oracle = qualification_fixture(); rows[1]["site"] = 1
        with self.assertRaises(ValueError): receipt.qualification_bytes(encode(rows), oracle)

    def test_cleanup_failure_is_not_a_passing_resource_boundary(self):
        rows, oracle = qualification_fixture(); oracle["cleanup_errors"] = ["DestroyMenu failed"]
        with self.assertRaises(ValueError): receipt.qualification_bytes(encode(rows), oracle)


if __name__ == "__main__":
    unittest.main()
