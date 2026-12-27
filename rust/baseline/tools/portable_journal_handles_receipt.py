"""Read-only attribution for the instrumented 60-second journal workload.

This report never replaces the ordinary resource screen. Kernel type indexes
are calibrated within the observer on this boot; no foreign handles, names or
addresses are copied, closed, or inferred. Concurrent observations stay explicit.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess

from accessibility_receipt import parse_json, require
from diagnostic_export_receipt import archive_bytes, checked, row
from portable_journal_soak_receipt import (
    ROOT, LIMITATIONS, SCHEMA as JOURNAL_SCHEMA, companion_export, digest, exported_journal, fixture_bytes,
    identity, journal_bytes, journal_transcript, resource_coverage, source_binding,
    write_report,
)
from portable_soak_receipt import inspect_samples, inventory, zip_binding
from portable_zip_receipt import portable_input

SCHEMA = "pianino.portable.journal-handles.native.v2"
READBACK = "pianino.portable.journal-handles.readback.v2"
TYPE_SCHEMA = "pianino.portable.journal-handle-types.native.v1"
TYPE_READBACK = "pianino.portable.journal-handle-types.readback.v1"
TYPE_PROBE_FILE = "type-probe.json"
TYPE_OBSERVATIONS_FILE = "type-observations.jsonl"
TYPE_READBACK_FILE = "type-readback-native.json"
PHASES = ("before-start", "playing", "paused", "resumed", "stopped", "hud-open", "hud-cancelled")
COUNTERS = ("private_bytes", "working_set_bytes", "handles", "gdi", "user_objects", "cpu_100ns")
KNOWN_TYPES = ("Event", "Mutant", "Semaphore", "Timer", "Section", "IoCompletion", "Job", "Process", "Thread", "File")
OWNER_METRICS = {
    "created": 984, "dropped": 985, "disconnected": 986, "disconnect_failed": 987,
    "registered": 988, "retired": 989, "last_disconnect_error": 990,
    "idle_flushes": 1004, "deferred_flushes": 1005, "wake_only_flushes": 1006,
    "flush_batches": 1007, "listener_checks": 1008, "pending_invokes": 1009, "pending_events": 1010,
}
OWNER_CUMULATIVE = ("created", "dropped", "disconnected", "disconnect_failed", "idle_flushes",
                    "deferred_flushes", "wake_only_flushes", "flush_batches", "listener_checks")
RESOURCE_FAILURE = "ValueError: Short resource screen exceeded limits; retain raw evidence"
EXTRA_SOURCES = tuple("rust/baseline/tools/" + name for name in (
    "portable_journal_handles.py", "portable_journal_handles_receipt.py",
    "test_portable_journal_handles_receipt.py", "diagnostic_handle_types.py",
    "diagnostic_handle_probe.py", "test_diagnostic_handle_probe.py")) + (
    "rust/crates/neon/src/win.rs",
    "rust/crates/neon/src/win/accessibility.rs",
    "rust/crates/neon/src/win/accessibility/provider.rs",
    "rust/crates/neon/src/win/accessibility/owner_metrics_tests.rs",
)
SCOPE = dict(diagnostic_only=True, original_workload_actions_changed=False,
    thresholds_changed=False, target_handles_duplicated=False, target_handles_closed=False,
    raw_handle_values_retained=False, root_cause_proven=False,
    full_T24_accepted=False, full_T34_accepted=False, production_acceptance=False)
TYPE_SCOPE = dict(SCOPE, uia_owner_counters_sampled=False,
                  additional_owner_window_messages=0)
TYPE_SOURCES = tuple("rust/baseline/tools/" + name for name in (
    "portable_journal_handle_types.py", "portable_journal_handle_types_receipt.py",
    "test_portable_journal_handle_types_receipt.py"))


def diagnostic_source(commit):
    return _diagnostic_source(commit, EXTRA_SOURCES)


def type_source(commit):
    return _diagnostic_source(commit, EXTRA_SOURCES + TYPE_SOURCES)


def _diagnostic_source(commit, extra_sources):
    base = source_binding(commit)
    stream = subprocess.check_output(["git", "cat-file", "--batch"], cwd=ROOT, timeout=30,
        input="".join(commit + ":" + name + "\n" for name in extra_sources).encode())
    at, records = 0, []
    for name in extra_sources:
        end = stream.index(b"\n", at)
        fields = stream[at:end].split()
        require(len(fields) == 3 and fields[1] == b"blob", "uncommitted handle observer source: " + name)
        size, at = int(fields[2]), end + 1
        raw = stream[at:at + size]; at += size + 1
        require(raw == (ROOT / name).read_bytes(), "changed handle observer source: " + name)
        records.append(row(name, raw))
    require(at == len(stream), "handle observer source framing")
    return dict(commit=commit, tree=base["tree"], files=base["files"] + records)


def calibration(value):
    require(type(value) is dict and type(value.get("status")) is str, "missing handle calibration status")
    if value["status"] == "observed":
        values = value.get("types")
        require(set(value) == {"status", "types"} and type(values) is dict
                and set(values) == set(KNOWN_TYPES)
                and all(type(v) is int and 0 < v <= 65535 for v in values.values())
                and len(set(values.values())) == len(values), "ambiguous known handle types")
        return {str(v): key for key, v in values.items()}
    unavailable(value)
    return {}


def unavailable(value):
    status = value.get("status")
    require(status in ("unavailable", "invalid-snapshot", "invalid-calibration", "bounded-refusal"),
            "unknown handle observation status")
    if status == "unavailable":
        require(set(value) in ({"status", "ntstatus"}, {"status", "error_type"}), "unbounded unavailable observation")
        if "ntstatus" in value:
            require(type(value["ntstatus"]) is str and re.fullmatch("[0-9a-f]{8}", value["ntstatus"]),
                    "invalid native query status")
        else:
            require(value["error_type"] in ("OSError", "AttributeError", "ValueError"), "unknown observer failure")
    else:
        require(set(value) == {"status"}, "unbounded failed observation")


def counters(value):
    require(type(value) is dict and set(value) == set(COUNTERS)
            and all(type(v) is int and v >= 0 for v in value.values())
            and value["private_bytes"] > 0 and value["working_set_bytes"] > 0
            and value["handles"] > 0, "invalid observed process counters")


def histogram(value):
    require(type(value) is dict, "missing handle histogram")
    if value.get("status") != "observed":
        unavailable(value)
        return None
    rows = value.get("by_type")
    require(set(value) == {"status", "count", "by_type"} and type(value.get("count")) is int
            and 0 < value["count"] <= 16384 and type(rows) is dict and rows
            and all(type(k) is str and re.fullmatch("[1-9][0-9]{0,4}", k) and int(k) <= 65535
                    and type(v) is int and v > 0 for k, v in rows.items())
            and sum(rows.values()) == value["count"], "invalid bounded handle histogram")
    return rows


def owner_state(value):
    """Scalars from the existing owned --ci route; never a drain or an input."""
    require(type(value) is dict and set(value) == set(OWNER_METRICS)
            and all(type(number) is int for number in value.values()), "missing or malformed UIA owner trace")
    require(all(0 <= value[key] <= (1 << 53) for key in OWNER_METRICS if key != "last_disconnect_error")
            and -(1 << 31) <= value["last_disconnect_error"] < (1 << 31), "unavailable or unbounded UIA owner trace")
    return value


def analyze(observations, samples, pid, hwnd, type_calibration):
    """The full-owner contract still requires every actual owner counter."""
    return _analyze(observations, samples, pid, hwnd, type_calibration, trace_owner=True)


def analyze_types(observations, samples, pid, hwnd, type_calibration):
    """The separately named passive contract refuses injected owner counters."""
    return _analyze(observations, samples, pid, hwnd, type_calibration, trace_owner=False)


def _analyze(observations, samples, pid, hwnd, type_calibration, *, trace_owner):
    """Correlate only unchanged-count brackets; mixed snapshots are unresolved."""
    names = calibration(type_calibration)
    require(type(observations) is list and 10 <= len(samples) <= 15
            and len(observations) == len(samples) * len(PHASES), "incomplete journal phase inventory")
    settled, changes, owners = [], [], []
    last_ms = last_cpu = -1
    previous = previous_owner = None
    observed = stable = 0
    fields = {"cycle", "phase", "pid", "hwnd", "started_ms", "finished_ms", "before", "after", "handle_types"}
    if trace_owner:
        fields.update(("owner_before", "owner_after"))
    for i, value in enumerate(observations):
        index, phase = divmod(i, len(PHASES))
        require(type(value) is dict and set(value) == fields and type(value["cycle"]) is int and value["cycle"] == index + 1
                and value["phase"] == PHASES[phase] and type(value["pid"]) is int and value["pid"] == pid
                and type(value["hwnd"]) is int and value["hwnd"] == hwnd,
                "journal phase order or owned process changed")
        require(type(value["started_ms"]) is int and type(value["finished_ms"]) is int
                and last_ms <= value["started_ms"] <= value["finished_ms"] <= 75000
                and value["finished_ms"] - value["started_ms"] <= 2000, "journal observer clock/deadline")
        before, after = value["before"], value["after"]
        counters(before); counters(after)
        if trace_owner:
            a, b = owner_state(value["owner_before"]), owner_state(value["owner_after"])
            require(all(a[key] <= b[key] and (previous_owner is None or previous_owner[key] <= a[key])
                        for key in OWNER_CUMULATIVE), "UIA owner lifetime counters went backwards")
            # Sequential owner reads remain explicit. The passive route
            # supplies no owner data and cannot imply an empty owner queue.
            owners.append(dict(cycle=value["cycle"], phase=value["phase"], before=a, after=b,
                stable_bracket=a == b, pending_work_at_end=sum(b[key] for key in ("retired", "pending_invokes", "pending_events"))))
            previous_owner = b
        require(last_cpu <= before["cpu_100ns"] <= after["cpu_100ns"], "observed process CPU went backwards")
        last_ms, last_cpu = value["finished_ms"], after["cpu_100ns"]
        raw = histogram(value["handle_types"])
        if raw is not None: observed += 1
        bracket_stable = raw is not None and before["handles"] == after["handles"] == sum(raw.values())
        if bracket_stable: stable += 1
        current = dict(cycle=value["cycle"], phase=value["phase"], elapsed_ms=value["finished_ms"],
                       handles=after["handles"], stable_bracket=bracket_stable, histogram=raw)
        if previous is not None and (current["handles"] != previous["handles"]
                                    or raw != previous["histogram"]):
            delta = None
            if bracket_stable and previous["stable_bracket"]:
                keys = sorted(set(raw) | set(previous["histogram"]), key=int)
                delta = {names.get(k, "unclassified-" + k): raw.get(k, 0) - previous["histogram"].get(k, 0)
                         for k in keys if raw.get(k, 0) != previous["histogram"].get(k, 0)}
            changes.append(dict(from_cycle=previous["cycle"], from_phase=previous["phase"],
                to_cycle=current["cycle"], to_phase=current["phase"], elapsed_ms=current["elapsed_ms"],
                handle_count_delta=current["handles"] - previous["handles"], type_delta=delta,
                attribution_resolved=delta is not None))
        if value["phase"] == "hud-cancelled":
            require(value["finished_ms"] <= samples[index]["elapsed_ms"], "observer followed original settled sample")
            settled.append(current)
        previous = current
    return dict(observations=len(observations), available_histograms=observed,
        stable_count_brackets=stable, unresolved_observations=len(observations)-stable,
        known_types_available=bool(names), changes=changes,
        settled=[{k: v for k, v in r.items() if k != "histogram"} for r in settled],
        uia_owner=dict(observations=owners, stable_brackets=sum(row["stable_bracket"] for row in owners),
            pending_work_observations=sum(row["pending_work_at_end"] > 0 for row in owners),
            first=owners[0]["before"], last=owners[-1]["after"],
            lifecycle_completion_used_as_acceptance=False) if trace_owner else dict(
                sampled=False, reason="passive-type-only-no-owner-window-messages",
                lifecycle_completion_used_as_acceptance=False),
        object_identity_verified=False, root_cause_proven=False)


def verify(archive, folder, commit, expected_sha):
    return _verify(archive, folder, commit, expected_sha, type_only=False)


def verify_types(archive, folder, commit, expected_sha):
    return _verify(archive, folder, commit, expected_sha, type_only=True)


def _verify(archive, folder, commit, expected_sha, *, type_only):
    identity(commit, 40); identity(expected_sha, 64)
    root = Path(folder)
    probe_raw = (root / (TYPE_PROBE_FILE if type_only else "handle-probe.json")).read_bytes()
    require(0 < len(probe_raw) <= 4 << 20, "handle probe report bound")
    probe = parse_json(probe_raw)
    scope = TYPE_SCOPE if type_only else SCOPE
    require(probe.get("schema") == (TYPE_SCHEMA if type_only else SCHEMA) and probe.get("scope") == scope
            and all(type(probe["scope"][key]) is type(value) for key, value in scope.items())
            and probe.get("commit") == commit and probe.get("source") == (type_source(commit) if type_only else diagnostic_source(commit))
            and probe.get("requested_seconds") == 60 and probe.get("borrowed_workload_process_handle") is True
            and type(probe.get("observer_pid")) is int and probe["observer_pid"] > 0
            and probe.get("measurement_complete") is True and probe.get("observer_cleanup_errors") == [],
            "unconfirmed bounded handle observation")
    portable = portable_input(Path(archive), commit)
    require(portable.sha256 == expected_sha and probe.get("portable") == zip_binding(portable), "handle probe Portable identity")
    require(probe.get("workload", {}).get("file") == "workload-result.json"
            and probe.get("observations", {}).get("file") == (TYPE_OBSERVATIONS_FILE if type_only else "handle-observations.jsonl"), "handle probe file inventory")
    report = parse_json(checked(root, probe["workload"], 16 << 20))
    require(report.get("schema") == "pianino.portable.mixed-soak.v1" and report.get("journal_schema") == JOURNAL_SCHEMA
            and report.get("product_commit") == report.get("controller_commit") == commit
            and report.get("portable") == zip_binding(portable) and report.get("controller") == source_binding(commit)
            and report.get("logger_enabled") is True and report.get("requested_seconds") == 60
            and report.get("admission") is None and report.get("limitations") == LIMITATIONS
            and report.get("cleanup_errors") == [] and type(report.get("clean_exits")) is int and report["clean_exits"] == 1
            and type(report.get("pid")) is int and report["pid"] > 0 and report["pid"] != probe["observer_pid"]
            and type(report.get("hwnd")) is int and report["hwnd"] > 0,
            "journal workload owner or completion differs")
    require(all(report.get(k) is False for k in ("physical_audio", "physical_game", "full_T24_accepted", "clean_os_install_verified")),
            "instrumented observation claimed acceptance")
    require(report.get("inventory_before") == inventory(portable.files)
            and report.get("exe_sha256") == digest(portable.files["Pianino_Studio.exe"])
            and report.get("worker_sha256") == digest(portable.files["pianino-profile.exe"]), "instrumented executable bytes changed")
    sample_path = root / "samples.jsonl"
    require(sample_path.is_file() and not sample_path.is_symlink() and 0 < sample_path.stat().st_size <= 256 << 10,
            "original sample log bound/type")
    samples = [parse_json(line) for line in sample_path.read_bytes().splitlines()]
    require(samples == report.get("samples"), "original settled samples differ")
    stats = inspect_samples(samples, report["pid"], 60, development_smoke=True)
    require(stats == report.get("resources") and type(report.get("elapsed_ms")) is int
            and 59999 <= report["elapsed_ms"] <= 75000
            and samples[-1]["elapsed_ms"] <= report["elapsed_ms"], "resource summary or workload coverage changed")
    strict = stats["private_growth_within_10_percent"] and stats["handle_medians_not_increased"]
    expected_failure = None if strict else RESOURCE_FAILURE
    require(report.get("passed") is strict and report.get("failure") == expected_failure
            and probe.get("original_failure") == expected_failure, "original strict fault was suppressed or changed")
    if strict:
        require(report.get("inventory_after") == report["inventory_before"], "completed Portable changed")
    fixture = checked(root, report.get("fixture", {}), 4096)
    require(fixture == fixture_bytes() and report.get("fixture_after_sha256") == digest(fixture), "local exercise changed")
    journals = report.get("journal_files", [])
    require(type(journals) is list and len({r.get("file") for r in journals}) == len(journals), "journal inventory duplicated")
    raw, manual = journal_bytes({Path(r["file"]).name: checked(root, r, 4 << 20) for r in journals}, report["pid"], commit, 60)
    resource = report.get("journal_resource", {})
    require(Path(resource.get("file", "")).name == manual["first_file"].replace(".pndiag", ".pnresource"), "different journal resource session")
    resource_lines, count = resource_coverage(checked(root, resource, 2 << 20), raw, 60)
    archive_raw = checked(root, report.get("journal_export", {}))
    marker_raw = checked(root, report.get("journal_manifest", {}))
    files = archive_bytes(archive_raw, marker_raw, False)
    exported_journal(files, raw, resource_lines, commit)
    journal_transcript(report, checked(root, report.get("transcript", {}), 8 << 20))
    companion_export(root, report, files, archive_raw, marker_raw)
    observations = [parse_json(line) for line in checked(root, probe["observations"], 4 << 20).splitlines()]
    analyzer = analyze_types if type_only else analyze
    attribution = analyzer(observations, samples, report["pid"], report["hwnd"], probe.get("type_calibration"))
    return dict(schema=TYPE_READBACK if type_only else READBACK, measurement_verified=True, source_commit=commit,
        portable_sha256=expected_sha, scope=scope, original_failure=expected_failure,
        instrumented_resource_screen_passed=strict, ordinary_resource_screen_replaced=False,
        resources=stats, journal=manual, resource_samples=count, attribution=attribution,
        workload_sha256=probe["workload"]["sha256"], observations_sha256=probe["observations"]["sha256"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--portable-sha256", required=True)
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    write_report(args.report, verify(args.archive, args.evidence, args.commit, args.portable_sha256))


if __name__ == "__main__":
    main()
