"""One measured, resource-only idle window; no Windows or UIA transport."""
import time

from binding import require

DURATION_NS = 12_000_000_000
INTERVAL_NS = 500_000_000
MAX_LATENESS_NS = 1_000_000_000
SAMPLE_COUNT = 25
RESOURCE_KEYS = ("private_bytes", "working_set_bytes", "handles", "gdi", "user_objects", "cpu_100ns")
PROVIDER_KEYS = ("created", "dropped", "disconnected", "disconnect_failed", "registry", "retired", "last_error")


def anchor(monotonic_ns=time.monotonic_ns, utc_ns=time.time_ns):
    return {"monotonic_ns": monotonic_ns(), "utc_unix_ns": utc_ns()}


def valid_anchor(value):
    require(isinstance(value, dict) and set(value) == {"monotonic_ns", "utc_unix_ns"}
            and all(type(v) is int and 0 <= v < 2**64 for v in value.values()), "invalid clock anchor")


def validate_resources(row):
    require(isinstance(row, dict) and set(row) == set(RESOURCE_KEYS) | {"handle_types"}
            and all(type(row[k]) is int and 0 <= row[k] < 2**64 for k in RESOURCE_KEYS),
            "invalid idle resource counters")
    require(row["private_bytes"] > 0 and row["handles"] > 0, "empty idle resource counters")
    types = row["handle_types"]
    require(isinstance(types, dict) and types.get("status") in
            ("observed", "unavailable", "invalid-snapshot", "bounded-refusal"), "invalid idle histogram status")
    if types["status"] == "observed":
        require(set(types) == {"status", "count", "by_type"} and type(types["count"]) is int
                and 0 < types["count"] <= 16384 and isinstance(types["by_type"], dict)
                and all(isinstance(k, str) and k.isdecimal() and 0 < int(k) <= 65535
                        and type(v) is int and 0 < v <= 16384 for k, v in types["by_type"].items())
                and sum(types["by_type"].values()) == types["count"], "invalid idle histogram")
    # GetProcessHandleCount and the NT histogram are separate observations,
    # not an atomic snapshot. Preserve their values if allocation races them.


def validate_window(window):
    require(window.get("schema") == "pianino.t34-idle-window.v1"
            and all(type(window.get(k)) is int for k in ("duration_ns", "interval_ns", "max_lateness_ns"))
            and window.get("duration_ns") == DURATION_NS and window.get("interval_ns") == INTERVAL_NS
            and window.get("max_lateness_ns") == MAX_LATENESS_NS, "idle timing contract differs")
    valid_anchor(window["start"])
    valid_anchor(window["end"])
    start, end = window["start"]["monotonic_ns"], window["end"]["monotonic_ns"]
    require(DURATION_NS <= end - start <= DURATION_NS + MAX_LATENESS_NS, "idle duration outside bound")
    samples = window["samples"]
    require(isinstance(samples, list) and len(samples) == SAMPLE_COUNT, "idle sample count differs")
    previous, cpu = start, -1
    for index, sample in enumerate(samples):
        require(type(sample["index"]) is int and sample["index"] == index
                and type(sample["nominal_offset_ns"]) is int
                and sample["nominal_offset_ns"] == index * INTERVAL_NS, "idle sample schedule differs")
        valid_anchor(sample["before"])
        valid_anchor(sample["after"])
        before, after = sample["before"]["monotonic_ns"], sample["after"]["monotonic_ns"]
        target = start + index * INTERVAL_NS
        require(previous <= before <= after <= end and target <= before <= target + MAX_LATENESS_NS,
                "idle sample time outside bound")
        validate_resources(sample["resources"])
        require(sample["resources"]["cpu_100ns"] >= cpu, "idle CPU counter went backwards")
        previous, cpu = after, sample["resources"]["cpu_100ns"]
    return {"samples": SAMPLE_COUNT, "duration_ns": end - start}


def run_window(sample, verify, *, monotonic_ns=time.monotonic_ns,
               utc_ns=time.time_ns, sleep=time.sleep):
    stamp = lambda: anchor(monotonic_ns, utc_ns)
    verify()
    window = {"schema": "pianino.t34-idle-window.v1", "duration_ns": DURATION_NS,
              "interval_ns": INTERVAL_NS, "max_lateness_ns": MAX_LATENESS_NS,
              "start": stamp(), "samples": []}
    start = window["start"]["monotonic_ns"]
    for index in range(SAMPLE_COUNT):
        target = start + index * INTERVAL_NS
        while (remaining := target - monotonic_ns()) > 0:
            sleep(min(remaining / 1_000_000_000, .5))
        verify()
        before = stamp()
        require(before["monotonic_ns"] <= target + MAX_LATENESS_NS, "idle scheduler exceeded bound")
        resources = sample()
        after = stamp()
        require(after["monotonic_ns"] <= start + DURATION_NS + MAX_LATENESS_NS,
                "idle resource sampling exceeded deadline")
        window["samples"].append({"index": index, "nominal_offset_ns": index * INTERVAL_NS,
                                  "before": before, "after": after, "resources": resources})
    verify()
    window["end"] = stamp()
    validate_window(window)
    return window


def summarize_idle(window, providers_before, providers_after):
    validate_window(window)
    for counters in (providers_before, providers_after):
        require(isinstance(counters, dict) and set(counters) == set(PROVIDER_KEYS)
                and all(type(v) is int for v in counters.values()), "idle provider counters differ")
    rows = [s["resources"] for s in window["samples"]]
    keys = ("handles", "user_objects", "gdi", "private_bytes")
    first, last = rows[0], rows[-1]
    maxima = {k: max(row[k] for row in rows) - first[k] for k in keys}
    return {"observation": "growth_observed" if maxima["handles"] > 0 or maxima["user_objects"] > 0
            else "no_handle_user_growth_observed", "provider_counters_stable": providers_before == providers_after,
            "maximum_delta": maxima, "final_delta": {k: last[k] - first[k] for k in keys},
            "same_seven_handles_one_user_observed": any(
                row["handles"] - first["handles"] == 7 and row["user_objects"] - first["user_objects"] == 1
                for row in rows), "no_growth_proves_command_causality": False,
            "root_cause_proven": False, "full_T34_accepted": False}
