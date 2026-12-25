"""Independent controls for the bounded idle observation, without Windows."""
import copy
from pathlib import Path
import unittest

from idle import run_window, summarize_idle, validate_window
from idle_receipt import verify_idle


SECOND = 1_000_000_000
INTERVAL = SECOND // 2
DURATION = 12 * SECOND


def resources():
    return {
        "private_bytes": 1_000_000,
        "working_set_bytes": 2_000_000,
        "handles": 100,
        "gdi": 47,
        "user_objects": 14,
        "cpu_100ns": 500,
        "handle_types": {
            "status": "observed",
            "count": 100,
            "by_type": {"8": 1, "18": 90, "22": 1, "37": 1, "48": 7},
        },
    }


def providers():
    return {
        "created": 214,
        "dropped": 201,
        "disconnected": 201,
        "disconnect_failed": 0,
        "registry": 13,
        "retired": 0,
        "last_error": 0,
    }


class Clock:
    def __init__(self, *, oversleep_ns=0):
        self.origin = 30 * SECOND
        self.current = self.origin
        self.utc_origin = 1_800_000_000 * SECOND
        self.oversleep_ns = oversleep_ns
        self.sleeps = []

    def monotonic_ns(self):
        return self.current

    def utc_ns(self):
        return self.utc_origin + self.current - self.origin

    def sleep(self, seconds):
        if seconds < 0:
            raise AssertionError("negative observation sleep")
        requested = round(seconds * SECOND)
        self.sleeps.append(requested)
        self.current += requested + (self.oversleep_ns if requested else 0)


def observe(clock=None, *, sample_cost_ns=0, sample=None, verify=None):
    clock = clock or Clock()
    calls = []

    def checked_sample():
        calls.append(("sample", clock.current))
        value = sample() if sample else resources()
        clock.current += sample_cost_ns
        return value

    def checked_verify():
        calls.append(("verify", clock.current))
        if verify:
            verify()

    result = run_window(
        checked_sample, checked_verify,
        monotonic_ns=clock.monotonic_ns,
        utc_ns=clock.utc_ns,
        sleep=clock.sleep,
    )
    return result, clock, calls


class Scheduling(unittest.TestCase):
    def test_exact_fixed_slots_and_actual_clock_anchors(self):
        result, clock, calls = observe(sample_cost_ns=5_000_000)
        self.assertEqual(result["duration_ns"], DURATION)
        self.assertEqual(result["interval_ns"], INTERVAL)
        self.assertEqual(len(result["samples"]), 25)
        self.assertEqual([row["nominal_offset_ns"] for row in result["samples"]],
                         [i * INTERVAL for i in range(25)])
        self.assertEqual([when - clock.origin for kind, when in calls if kind == "sample"],
                         [i * INTERVAL for i in range(25)])
        self.assertEqual(result["start"]["monotonic_ns"], clock.origin)
        self.assertEqual(result["start"]["utc_unix_ns"], clock.utc_origin)
        self.assertEqual(result["end"]["monotonic_ns"] - clock.origin,
                         DURATION + 5_000_000)
        self.assertEqual(result["end"]["utc_unix_ns"] - clock.utc_origin,
                         DURATION + 5_000_000)
        self.assertGreaterEqual(sum(kind == "verify" for kind, _ in calls), 25)
        validate_window(result)

    def test_loss_of_ownership_prevents_first_native_query(self):
        queried = []
        original = RuntimeError("retained process identity lost")

        def verify():
            raise original

        with self.assertRaises(RuntimeError) as raised:
            observe(sample=lambda: queried.append(True) or resources(), verify=verify)
        self.assertIs(raised.exception, original)
        self.assertEqual(queried, [])

    def test_loss_of_ownership_during_window_prevents_later_queries(self):
        clock = Clock()
        queried = []

        def verify():
            if clock.current - clock.origin >= 9 * INTERVAL:
                raise RuntimeError("original owner disappeared during idle")

        with self.assertRaisesRegex(RuntimeError, "original owner disappeared"):
            observe(clock, sample=lambda: queried.append(clock.current) or resources(), verify=verify)
        self.assertEqual([value - clock.origin for value in queried],
                         [i * INTERVAL for i in range(9)])

    def test_native_query_failure_is_preserved_without_retry(self):
        queried = []
        original = OSError("owned resource query refused")

        def sample():
            queried.append(True)
            if len(queried) == 4:
                raise original
            return resources()

        with self.assertRaises(OSError) as raised:
            observe(sample=sample)
        self.assertIs(raised.exception, original)
        self.assertEqual(len(queried), 4)

    def test_oversleep_exceeding_slot_lateness_is_refused(self):
        with self.assertRaises(ValueError):
            observe(Clock(oversleep_ns=2 * SECOND))

    def test_slow_native_query_cannot_turn_into_an_unbounded_window(self):
        with self.assertRaises(ValueError):
            observe(sample_cost_ns=2 * SECOND)


class WindowIntegrity(unittest.TestCase):
    def setUp(self):
        self.window, _, _ = observe(sample_cost_ns=1_000_000)

    def test_missing_or_extra_samples_are_refused(self):
        for change in (lambda rows: rows.pop(12), lambda rows: rows.append(copy.deepcopy(rows[-1]))):
            changed = copy.deepcopy(self.window)
            change(changed["samples"])
            with self.subTest(count=len(changed["samples"])), self.assertRaises(ValueError):
                validate_window(changed)

    def test_reordered_or_duplicate_slots_are_refused(self):
        changed = copy.deepcopy(self.window)
        changed["samples"][4], changed["samples"][5] = changed["samples"][5], changed["samples"][4]
        with self.assertRaises(ValueError):
            validate_window(changed)
        changed = copy.deepcopy(self.window)
        changed["samples"][4]["index"] = changed["samples"][3]["index"]
        with self.assertRaises(ValueError):
            validate_window(changed)

    def test_early_slot_or_false_nominal_time_is_refused(self):
        changed = copy.deepcopy(self.window)
        changed["samples"][5]["before"]["monotonic_ns"] -= 2_000_000
        with self.assertRaises(ValueError):
            validate_window(changed)
        changed = copy.deepcopy(self.window)
        changed["samples"][5]["nominal_offset_ns"] += 1
        with self.assertRaises(ValueError):
            validate_window(changed)

    def test_reversed_query_interval_is_refused(self):
        changed = copy.deepcopy(self.window)
        changed["samples"][5]["after"]["monotonic_ns"] = changed["samples"][5]["before"]["monotonic_ns"] - 1
        with self.assertRaises(ValueError):
            validate_window(changed)

    def test_falsified_short_or_long_window_is_refused(self):
        for duration in (DURATION - 1, 13 * SECOND + 1):
            changed = copy.deepcopy(self.window)
            changed["end"]["monotonic_ns"] = changed["start"]["monotonic_ns"] + duration
            with self.subTest(duration=duration), self.assertRaises(ValueError):
                validate_window(changed)

    def test_counter_boolean_negative_float_and_missing_are_refused(self):
        for value in (True, -1, 1.0, "100"):
            changed = copy.deepcopy(self.window)
            changed["samples"][7]["resources"]["handles"] = value
            with self.subTest(value=value), self.assertRaises(ValueError):
                validate_window(changed)
        changed = copy.deepcopy(self.window)
        del changed["samples"][7]["resources"]["cpu_100ns"]
        with self.assertRaises(ValueError):
            validate_window(changed)

    def test_histogram_sum_is_checked_but_separate_native_queries_need_not_match(self):
        changed = copy.deepcopy(self.window)
        changed["samples"][7]["resources"]["handles"] += 1
        validate_window(changed)
        changed["samples"][7]["resources"]["handle_types"]["count"] += 1
        with self.assertRaises(ValueError):
            validate_window(changed)

    def test_malformed_schema_integer_contract_and_clock_are_refused(self):
        mutations = (
            lambda value: value.update(schema="pianino.t34-idle-window.v0"),
            lambda value: value.update(duration_ns=float(DURATION)),
            lambda value: value.update(interval_ns=float(INTERVAL)),
            lambda value: value.update(max_lateness_ns=float(SECOND)),
            lambda value: value["start"].update(monotonic_ns=True),
            lambda value: value["samples"][2]["after"].update(utc_unix_ns=-1),
            lambda value: value["samples"][2].update(index=True),
        )
        for index, mutation in enumerate(mutations):
            changed = copy.deepcopy(self.window)
            mutation(changed)
            with self.subTest(case=index), self.assertRaises(ValueError):
                validate_window(changed)

    def test_nonobserved_histogram_status_is_retained_without_inventing_counts(self):
        for status in ("unavailable", "invalid-snapshot", "bounded-refusal"):
            changed = copy.deepcopy(self.window)
            histogram = {"status": status}
            if status == "unavailable":
                histogram["ntstatus"] = "c00000bb"
            changed["samples"][7]["resources"]["handle_types"] = histogram
            with self.subTest(status=status):
                validate_window(changed)
                self.assertEqual(changed["samples"][7]["resources"]["handle_types"], histogram)
                self.assertNotIn("count", histogram)

    def test_bounded_histogram_rejects_invalid_counts_and_type_entries(self):
        invalid = (
            {"status": "observed", "count": True, "by_type": {"18": 1}},
            {"status": "observed", "count": 16385, "by_type": {"18": 16385}},
            {"status": "observed", "count": 100, "by_type": {"18": -1}},
            {"status": "observed", "count": 100, "by_type": {"18": True}},
            {"status": "observed", "count": 100, "by_type": {"65536": 100}},
            {"status": "observed", "count": 100, "by_type": {"0": 100}},
            {"status": "observed", "count": 100, "by_type": {"18": 99}},
            {"status": "unknown"},
        )
        for histogram in invalid:
            changed = copy.deepcopy(self.window)
            changed["samples"][7]["resources"]["handle_types"] = histogram
            with self.subTest(histogram=histogram), self.assertRaises(ValueError):
                validate_window(changed)

    def test_cpu_time_cannot_move_backwards(self):
        changed = copy.deepcopy(self.window)
        changed["samples"][7]["resources"]["cpu_100ns"] -= 1
        with self.assertRaises(ValueError):
            validate_window(changed)


class ObservationLimits(unittest.TestCase):
    def setUp(self):
        self.window, _, _ = observe(sample_cost_ns=1_000_000)

    def test_transient_growth_counts_even_when_final_values_return_to_baseline(self):
        changed = copy.deepcopy(self.window)
        spike = changed["samples"][7]["resources"]
        spike["handles"] += 7
        spike["user_objects"] += 1
        spike["handle_types"]["count"] += 7
        for key, amount in (("18", 4), ("8", 1), ("37", 1), ("22", 1)):
            spike["handle_types"]["by_type"][key] += amount
        result = summarize_idle(changed, providers(), providers())
        self.assertEqual(result["observation"], "growth_observed")
        self.assertEqual(result["maximum_delta"]["handles"], 7)
        self.assertEqual(result["maximum_delta"]["user_objects"], 1)
        self.assertEqual(result["final_delta"]["handles"], 0)
        self.assertEqual(result["final_delta"]["user_objects"], 0)
        self.assertIs(result["same_seven_handles_one_user_observed"], True)
        self.assertIs(result["provider_counters_stable"], True)
        self.assertIs(result["root_cause_proven"], False)
        self.assertIs(result["full_T34_accepted"], False)

    def test_separate_maxima_are_not_reported_as_one_simultaneous_pattern(self):
        changed = copy.deepcopy(self.window)
        changed["samples"][7]["resources"]["handles"] += 7
        changed["samples"][8]["resources"]["user_objects"] += 1
        result = summarize_idle(changed, providers(), providers())
        self.assertEqual(result["observation"], "growth_observed")
        self.assertIs(result["same_seven_handles_one_user_observed"], False)

    def test_absence_of_growth_does_not_prove_command_causality_or_acceptance(self):
        result = summarize_idle(self.window, providers(), providers())
        self.assertEqual(result["observation"], "no_handle_user_growth_observed")
        self.assertTrue(all(delta == 0 for delta in result["maximum_delta"].values()))
        self.assertIs(result["no_growth_proves_command_causality"], False)
        self.assertIs(result["root_cause_proven"], False)
        self.assertIs(result["full_T34_accepted"], False)

    def test_other_resource_growth_and_provider_changes_remain_visible(self):
        changed = copy.deepcopy(self.window)
        changed["samples"][-1]["resources"]["gdi"] += 1
        changed["samples"][-1]["resources"]["private_bytes"] += 100_000
        after = providers()
        after["created"] += 1
        after["registry"] += 1
        result = summarize_idle(changed, providers(), after)
        self.assertEqual(result["observation"], "no_handle_user_growth_observed")
        self.assertEqual(result["maximum_delta"]["gdi"], 1)
        self.assertEqual(result["final_delta"]["private_bytes"], 100_000)
        self.assertIs(result["provider_counters_stable"], False)
        self.assertIs(result["full_T34_accepted"], False)

    def test_invalid_provider_boolean_is_not_a_real_counter(self):
        after = providers()
        after["retired"] = False
        with self.assertRaises(ValueError):
            summarize_idle(self.window, providers(), after)


def boundary_fixture():
    """A synthetic reader fixture; no native execution or acceptance evidence."""
    window, clock, _ = observe(sample_cost_ns=1_000_000)

    def stamp(value):
        return {"monotonic_ns": value, "utc_unix_ns": clock.utc_origin + value - clock.origin}

    labels = ["home_bind", "home_controls", "search", "query", "search_snapshot", "open", "diagnostics_bind"]
    for index in range(1, 51):
        if index > 1:
            labels.extend(f"{label}_{index}" for label in ("owner_bind", "find", "query", "open", "panel_bind"))
        labels.append(f"close_{index}")
    labels.append("client_quit")
    commands, timeline = [], []
    for index, label in enumerate(labels):
        before = (3 * SECOND + index * SECOND if index < 7 else
                  13 * SECOND + (index - 7) * INTERVAL if index < 38 else
                  43 * SECOND + (index - 38) * INTERVAL)
        digest = f"{index:064x}"
        commands.append({"ordinal": index + 1, "label": label,
                         "request": {"op": "invoke"}, "response_sha256": digest})
        timeline.append({"label": label, "op": "invoke", "client_pid": 202,
                         "before": stamp(before), "after": stamp(before + 10_000_000),
                         "response_received": True, "ordinal": index + 1, "response_sha256": digest})

    anchors = {name: stamp(value) for name, value in (
        ("launch_begin", SECOND // 2), ("client_bootstrap_begin", SECOND),
        ("client_bootstrap_end", 2 * SECOND), ("first_bind_begin", 3 * SECOND),
        ("first_bind_end", 3 * SECOND + 10_000_000), ("launch_end", 10 * SECOND),
        ("attach_begin", 11 * SECOND), ("attach_complete_stopped", 11 * SECOND + 300_000_000),
        ("resumed_observation_complete", 12 * SECOND),
    )}

    def creation(pid, created, observed):
        utc = stamp(created)["utc_unix_ns"]
        return {"pid": pid, "created_filetime_100ns": 116444736000000000 + utc // 100,
                "created_utc_unix_ns": utc, "observed_at": stamp(observed)}

    checkpoints, debug = [], []
    after_call = {row["label"]: row["after"]["monotonic_ns"] for row in timeline}
    phase_times = (
        ("warmup_3", after_call["close_3"]), ("baseline_6", after_call["close_6"]),
        ("after_idle", 42 * SECOND + 250_000_000), ("settled_25", after_call["close_25"]),
        ("owner_26", after_call["owner_bind_26"]), ("panel_26", after_call["panel_bind_26"]),
        ("settled_26", after_call["close_26"]), ("settled_50", after_call["close_50"]),
        ("after_final_exit", after_call["client_quit"]),
    )
    for index, (phase, value) in enumerate(phase_times):
        frame = f"{index + 2:02d}-{phase}.raw"
        digest = f"{index + 1000:064x}"
        checkpoints.append({"frame": frame, "frame_sha256": digest})
        debug.append({"phase": phase, "before": stamp(value + 10_000_000),
                      "after": stamp(value + 20_000_000), "frame": frame, "frame_sha256": digest})

    idle = {
        "status": "complete", "pid": 101, "client_pid": 202, "owner_hwnd": 303,
        "commands_before": 38, "commands_after": 38, "window": window,
        "explicit_uia_requests_in_window": 0, "target_messages_in_window": 0,
        "debugger_operations_in_window": 0,
        "before_boundary": {"begin": stamp(29 * SECOND), "end": stamp(29 * SECOND + INTERVAL),
                            "detail": dict(resources(), providers=providers())},
        "after_boundary": {"begin": stamp(42 * SECOND + 100_000_000),
                           "end": stamp(42 * SECOND + 200_000_000),
                           "detail": dict(resources(), providers=providers())},
        "summary": summarize_idle(window, providers(), providers()),
    }
    return {
        "idle_schema": "pianino.t34-idle-arm.v1", "comparative_performance_accepted": False,
        "same_vm_match_to_prior_run": False, "process": {"pid": 101, "hwnd": 303},
        "client_pids": [202], "idle": idle, "idle_anchors": anchors,
        "process_creation": creation(101, 750_000_000, 10 * SECOND + INTERVAL),
        "client_creation": creation(202, SECOND + INTERVAL, 2 * SECOND + INTERVAL),
        "commands": commands, "uia_timeline": timeline, "checkpoints": checkpoints,
        "debugger_timeline": debug,
        "transition": {"replaced": False, "exit_ms": 0, "ready_ms": 0},
    }


class CaptureReaderBoundaries(unittest.TestCase):
    def setUp(self):
        self.data = boundary_fixture()
        self.repo = Path(__file__).resolve().parents[3]

    def test_complete_synthetic_reader_fixture_has_the_exact_close_6_boundary(self):
        result = verify_idle(self.data, self.repo)
        self.assertEqual(result["commands_at_both_boundaries"], 38)
        self.assertEqual(result["explicit_uia_requests_in_window"], 0)
        self.assertEqual(result["measured_window"]["samples"], 25)
        self.assertEqual(self.data["commands"][37]["label"], "close_6")
        self.assertEqual(self.data["commands"][38]["label"], "owner_bind_7")

    def test_inflight_uia_request_overlapping_idle_is_refused(self):
        row = self.data["uia_timeline"][37]
        row["after"]["monotonic_ns"] = self.data["idle"]["window"]["start"]["monotonic_ns"] + 1
        with self.assertRaises(ValueError):
            verify_idle(self.data, self.repo)

    def test_uia_reopen_started_inside_idle_is_refused(self):
        row = self.data["uia_timeline"][38]
        row["before"]["monotonic_ns"] = self.data["idle"]["window"]["end"]["monotonic_ns"] - 1
        with self.assertRaises(ValueError):
            verify_idle(self.data, self.repo)

    def test_native_provider_reads_overlapping_idle_are_refused(self):
        for boundary, edge, value in (
            ("before_boundary", "end", self.data["idle"]["window"]["start"]["monotonic_ns"] + 1),
            ("after_boundary", "begin", self.data["idle"]["window"]["end"]["monotonic_ns"] - 1),
        ):
            changed = copy.deepcopy(self.data)
            changed["idle"][boundary][edge]["monotonic_ns"] = value
            with self.subTest(boundary=boundary), self.assertRaises(ValueError):
                verify_idle(changed, self.repo)

    def test_debugger_pause_overlapping_idle_is_refused(self):
        self.data["debugger_timeline"][2]["before"]["monotonic_ns"] = self.data["idle"]["window"]["end"]["monotonic_ns"] - 1
        with self.assertRaises(ValueError):
            verify_idle(self.data, self.repo)

    def test_added_request_wrong_client_or_replacement_is_refused(self):
        for mutation in (
            lambda value: value["idle"].update(commands_after=39),
            lambda value: value["uia_timeline"][20].update(client_pid=203),
            lambda value: value["transition"].update(replaced=True),
            lambda value: value["transition"].update(ready_ms=1),
        ):
            changed = copy.deepcopy(self.data)
            mutation(changed)
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                verify_idle(changed, self.repo)

    def test_creation_observation_cannot_cross_first_bind_or_attach(self):
        for key, boundary in (("client_creation", "first_bind_begin"), ("process_creation", "attach_begin")):
            changed = copy.deepcopy(self.data)
            changed[key]["observed_at"]["monotonic_ns"] = changed["idle_anchors"][boundary]["monotonic_ns"] + 1
            with self.subTest(key=key), self.assertRaises(ValueError):
                verify_idle(changed, self.repo)

    def test_consistently_future_filetime_cannot_claim_real_process_birth(self):
        for key in ("process_creation", "client_creation"):
            changed = copy.deepcopy(self.data)
            future = changed["idle"]["window"]["end"]["utc_unix_ns"] + SECOND
            changed[key]["created_utc_unix_ns"] = future
            changed[key]["created_filetime_100ns"] = 116444736000000000 + future // 100
            with self.subTest(key=key), self.assertRaises(ValueError):
                verify_idle(changed, self.repo)

    def test_detached_summary_cannot_hide_observed_growth(self):
        self.data["idle"]["window"]["samples"][12]["resources"]["handles"] += 1
        with self.assertRaises(ValueError):
            verify_idle(self.data, self.repo)


if __name__ == "__main__":
    unittest.main()
