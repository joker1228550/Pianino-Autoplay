"""Owned-window capture/readback controls; native event delivery needs Windows."""
import copy
import json
from pathlib import Path
import tempfile
import unittest

from diagnostic_windows import Inventory, MAX_WINDOWS, CREATE, DESTROY
from diagnostic_window_ownership import (check_actions, check_events, check_samples,
    expected_samples, file_row, parse_json, read_rows, summarize)


def window(hwnd=456, *, tid=17, kind="desktop", name="Pianino.Neon"):
    return dict(hwnd=hwnd, pid=123, tid=tid, kind=kind, class_name=name,
                parent=0, owner=0, visible=kind == "desktop")


class FakeWindows:
    def __init__(self, entries, *, retired=None):
        self.entries, self.retired, self.reads = entries, retired, []

    def ownership(self, hwnd):
        row = self.entries[hwnd]
        if hwnd == self.retired and hwnd in self.reads:
            return 999, row["tid"]
        return row["pid"], row["tid"]

    def metadata(self, hwnd, kind, pid, tid):
        self.reads.append(hwnd)
        if pid != 123:
            raise AssertionError("metadata of a foreign window was read")
        return dict(self.entries[hwnd], kind=kind)

    def enumerate(self, callback):
        for hwnd, row in self.entries.items():
            callback(hwnd, row["kind"])
        return len(self.entries)


def resource(index=0):
    return dict(private_bytes=1_000_000, working_set_bytes=2_000_000,
                handles=200 + int(index >= 26), gdi=50,
                user_objects=14 + int(index >= 26), cpu_100ns=index * 100,
                handle_types=dict(status="observed", count=200,
                                  by_type={"18": 200}),
                providers=dict(created=5, dropped=0, disconnected=0,
                               disconnect_failed=0, registry=5, retired=0, last_error=0))


def fixture(steady=False):
    count = 1000 if steady else 50
    evidence = dict(process=dict(pid=123, hwnd=456), baseline=resource(),
                    cycles=[dict(resource(i), panel=1000+i) for i in range(1, count+1)],
                    client_transition={}, commands=[])
    for phase in ("before_final_exit", "after_final_exit"):
        evidence["client_transition"][phase] = resource(count)
    if not steady:
        evidence["cycle_uia_second"] = dict(commands=[])
        for phase in ("before_exit", "after_exit", "after_new_client"):
            evidence["client_transition"][phase] = resource(25)
    actions = []
    for index in range(1, count+1):
        labels = [] if index == 1 else [("owner_bind_", "bind"), ("find_", "invoke"),
                    ("query_", "set-value"), ("open_", "invoke"), ("panel_bind_", "bind-native-settings")]
        labels.append(("close_", "invoke"))
        for prefix, operation in labels:
            label = prefix + str(index)
            session = evidence if steady or index <= 25 else evidence["cycle_uia_second"]
            session["commands"].append(dict(label=label, request=dict(op=operation)))
            n = len(actions) + 1
            actions.append(dict(ordinal=n, label=label, operation=operation,
                                start_us=n*10, end_us=n*10+5, succeeded=True))
    rows = []
    for ordinal, (phase, index, counters) in enumerate(expected_samples(evidence, steady), 1):
        windows = [window()]
        if index >= 26:
            windows.append(window(789, tid=18, kind="message", name="ObservedHiddenClass"))
        rows.append(dict(ordinal=ordinal, phase=phase, index=index, pid=123,
                         start_us=ordinal*100, end_us=ordinal*100+10, resources=counters,
                         user_objects_after=counters["user_objects"],
                         snapshot=dict(status="observed", windows=windows, enumerated=len(windows))))
    return evidence, rows, actions


def event(number, *, hwnd=789, kind=CREATE, at=2805):
    return dict(ordinal=number, pid=123, tid=18, hwnd=hwnd, event=kind,
                native_ms=10000+number, observed_us=at)


class OwnedWindowControls(unittest.TestCase):
    def test_inventory_filters_foreign_pid_before_metadata_and_keeps_message_windows(self):
        entries = {456: window(), 789: window(789, kind="message", name="HiddenClass")}
        entries[999] = dict(window(999), pid=321)
        api = FakeWindows(entries)
        result = Inventory(api, 123).sample()
        self.assertEqual(result["status"], "observed")
        self.assertEqual(api.reads, [456, 789])
        self.assertEqual([row["kind"] for row in result["windows"]], ["desktop", "message"])
        self.assertTrue(all("text" not in row and "caption" not in row for row in result["windows"]))

    def test_inventory_refuses_retired_owner_and_excess_windows_without_partial_claim(self):
        for api in (FakeWindows({456: window()}, retired=456),
                    FakeWindows({i: window(i) for i in range(1, MAX_WINDOWS+2)})):
            with self.subTest(api=api):
                result = Inventory(api, 123).sample()
                self.assertEqual(result["status"], "unavailable")
                self.assertEqual(result["windows"], [])

    def test_short_and_steady_samples_bind_every_original_resource_observation(self):
        for steady in (False, True):
            evidence, rows, actions = fixture(steady)
            with self.subTest(steady=steady):
                self.assertIs(check_samples(rows, evidence, steady), rows)
                check_actions(actions, evidence, steady)
                self.assertEqual(len(rows), 1003 if steady else 56)

    def test_missing_transition_foreign_pid_clock_changed_resource_and_duplicate_window_refused(self):
        evidence, rows, _ = fixture()
        mutations = [lambda r: r.pop(26), lambda r: r[-1].update(pid=456),
                     lambda r: r[-1].update(start_us=0),
                     lambda r: r[-1]["resources"].update(handles=900),
                     lambda r: r[-1]["snapshot"]["windows"].append(window()),
                     lambda r: r[-1]["snapshot"]["windows"][0].update(pid=999),
                     lambda r: r[-1]["snapshot"]["windows"][0].update(hwnd=True),
                     lambda r: r[-1]["snapshot"]["windows"][0].update(caption="not allowed")]
        for mutation in mutations:
            bad = copy.deepcopy(rows)
            mutation(bad)
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                check_samples(bad, evidence, False)

    def test_event_stream_rejects_foreign_scope_gaps_reordering_and_unknown_objects(self):
        events = [event(1, at=2800), event(2, kind=DESTROY, at=2810)]
        self.assertIs(check_events(events, 123), events)
        for fields in (dict(pid=999), dict(ordinal=3), dict(observed_us=2790),
                       dict(tid=0), dict(native_ms=2**32), dict(event=0x8002),
                       dict(hwnd=True), dict(object_id=0)):
            bad = copy.deepcopy(events)
            bad[-1].update(fields)
            with self.subTest(fields=fields), self.assertRaises(ValueError):
                check_events(bad, 123)

    def test_action_failure_or_extra_action_never_looks_like_the_actual_uia_workload(self):
        evidence, _, actions = fixture()
        for fields in (dict(succeeded=False), dict(label="client_quit"),
                       dict(operation="snapshot"), dict(start_us=0)):
            bad = copy.deepcopy(actions)
            bad[-1].update(fields)
            with self.subTest(fields=fields), self.assertRaises(ValueError):
                check_actions(bad, evidence, False)
        with self.assertRaises(ValueError):
            check_actions(actions + [actions[-1]], evidence, False)

    def test_user_growth_reports_actual_message_window_without_claiming_an_owner_cause(self):
        _, rows, _ = fixture()
        before = next(row for row in rows if row["phase"] == "cycle" and row["index"] == 25)
        after = next(row for row in rows if row["phase"] == "cycle" and row["index"] == 26)
        events = [event(1, at=(before["end_us"]+after["end_us"])//2)]
        report = summarize([before, after], events, [])
        change = report["changes"][0]
        self.assertEqual(change["user_delta"], 1)
        self.assertEqual(change["added"][0]["class_name"], "ObservedHiddenClass")
        self.assertEqual(change["added"][0]["tid"], 18)
        self.assertEqual(change["matching_delivered_events"], events)
        self.assertFalse(report["root_cause_proven"])
        self.assertTrue(report["user_objects_are_not_equated_with_windows"])

    def test_reused_hwnd_changed_thread_and_unavailable_inventory_are_not_stable_identity(self):
        _, rows, _ = fixture()
        before, after = copy.deepcopy(rows[-2:])
        after["snapshot"]["windows"][-1]["tid"] = 19
        report = summarize([before, after], [], [])
        self.assertEqual(len(report["changes"][0]["added"]), 1)
        self.assertEqual(len(report["changes"][0]["removed"]), 1)
        before["snapshot"] = dict(status="unavailable", windows=[], error="retired during read")
        after["resources"] = dict(after["resources"], user_objects=16)
        report = summarize([before, after], [], [])
        self.assertIsNone(report["changes"][0]["added"])
        self.assertIsNone(report["changes"][0]["removed"])
        self.assertEqual(report["unavailable_snapshots"], 1)

    def test_retained_jsonl_bytes_and_names_are_independently_checked(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            path = root / "window-events.jsonl"
            path.write_text(json.dumps(event(1)) + "\n", encoding="utf-8")
            receipt = file_row(path)
            self.assertEqual(read_rows(root, receipt, path.name, 4096), [event(1)])
            path.write_text(json.dumps(event(1, hwnd=999)) + "\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                read_rows(root, receipt, path.name, 4096)
            with self.assertRaises(ValueError):
                read_rows(root, file_row(path), "other.jsonl", 4096)

    def test_duplicate_json_keys_and_nonfinite_numbers_are_refused(self):
        for raw in ('{"pid":123,"pid":999}', '{"window":{"hwnd":1,"hwnd":2}}',
                    '{"value":NaN}', '{"value":Infinity}', '{"value":-Infinity}'):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                parse_json(raw)
        self.assertEqual(parse_json('{"pid":123,"windows":[]}'), dict(pid=123, windows=[]))


if __name__ == "__main__":
    unittest.main()
