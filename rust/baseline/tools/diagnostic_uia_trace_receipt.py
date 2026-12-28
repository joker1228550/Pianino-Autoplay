"""Read bounded, source-bound native UIA spans without executing Windows code.

An observed resource delta is an API interval observation, not an allocation
stack or proof of causality. Asynchronous Windows work can overlap even an
otherwise isolated instrumented span. The original T34 screen stays separate.
"""
import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess

from diagnostic_cycle_receipt import verify as verify_cycles
from diagnostic_window_ownership import expected_samples

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.t34-uia-native-trace.v1"
CONTROLLER_SCHEMA = "pianino.c33.uia-trace-controller.v1"
MAX_BYTES = 192 * 1024 * 1024
RING, SPANS, DRAINS = 8192, 131072, 16384
SITES = {
    1: "return_raw_discovery", 2: "host_provider", 3: "disconnect_provider",
    4: "clear_window_map", 5: "raise_structure", 6: "raise_automation",
    7: "raise_property", 8: "add_ref", 9: "release", 10: "query_interface",
    11: "deferred_flush", 12: "clients_are_listening",
}
FIXTURE_SITES = {101: "create_event", 102: "close_event", 103: "create_menu",
                 104: "destroy_menu", 105: "nested_parent", 106: "nested_child", 107: "lifetime_guard"}
SNAPSHOT = {"qpc", "handles", "gdi", "user", "valid", "error"}
HEADER = {"kind", "schema", "pid", "process_created_filetime", "owner_tid",
          "owner_created_filetime", "qpc_frequency", "ring_capacity",
          "span_capacity", "drain_capacity", "record_bytes", "allocated_bytes",
          "preallocation_before", "preallocation_after"}
SPAN = {"kind", "id", "parent", "site", "object", "serial", "hwnd", "owner_tid",
        "tid", "thread_created_filetime", "identity_valid", "argument", "ref_before",
        "result", "aux", "completed", "active_begin", "active_end", "before", "after"}
DRAIN = {"kind", "ordinal", "before", "after", "copied", "queue_pending_after",
         "archive_records", "dropped_full", "dropped_contended", "archive_overflow"}
FOOTER = {"kind", "normal_shutdown", "complete", "spans_started", "spans_finished",
          "recorded_spans", "written_spans", "written_drains", "dropped_full",
          "dropped_contended", "archive_overflow", "drain_overflow", "incomplete_spans",
          "unfinished_spans", "global_acquirers", "queue_pending", "maximum_active_spans",
          "state_retained_for_active_callbacks", "dump_after_cleanup", "strict_t34_accepted",
          "root_cause_proven", "physical_acceptance"}
ZERO_FOOTER = ("dropped_full", "dropped_contended", "archive_overflow", "drain_overflow",
               "incomplete_spans", "unfinished_spans", "global_acquirers", "queue_pending")
TOOLS = (
    "diagnostic_uia_trace_receipt.py", "diagnostic_uia_trace_window.py",
    "test_diagnostic_uia_trace_receipt.py", "diagnostic_close_cycles.py",
    "diagnostic_cycle_receipt.py", "diagnostic_export_window.py",
    "diagnostic_export_receipt.py", "diagnostic_search.py", "diagnostic_handle_types.py",
    "portable_mixed_soak.py", "recognition_window.py", "accessibility_window.py",
    "accessibility_client.cs", "accessibility_client.ps1",
)
QUALIFICATION_TEST = "win::accessibility::native_trace::tests::native_trace_exact_identity_resource_boundaries_and_cleanup"
BUILD_FILES = {
    "default": "default/pianino-neon.exe",
    "traced": "source/proof/bin/pianino-neon.exe",
    "qualification": "qualification-runner.exe",
    "worker": "source/proof/bin/pianino-profile.exe",
    "bank": "source/proof/bin/piano.bin",
    "loader": "source/proof/bin/WebView2Loader.dll",
}


def require(value, message):
    if not value:
        raise ValueError(message)


def integer(value, low=0, high=(1 << 63) - 1):
    return type(value) is int and low <= value <= high


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def parse_json(raw):
    def pairs(values):
        result = {}
        for key, value in values:
            require(key not in result, "duplicate JSON field: " + key)
            result[key] = value
        return result
    def invalid(value):
        raise ValueError("nonfinite JSON number: " + value)
    return json.loads(raw, object_pairs_hook=pairs, parse_constant=invalid)


def checked_file(root, item, limit=MAX_BYTES):
    require(type(item) is dict and set(item) == {"file", "bytes", "sha256"}, "trace file row")
    name = item["file"]
    require(isinstance(name, str) and Path(name).name == name and name not in (".", "..")
            and ":" not in name and "\\" not in name, "trace file path")
    path = Path(root) / name
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= limit, "trace file bound")
    raw = path.read_bytes()
    require(integer(item["bytes"], 0, limit) and item["bytes"] == len(raw)
            and item["sha256"] == digest(raw), "trace retained bytes changed")
    return raw


def source_rows(commit):
    require(isinstance(commit, str) and re.fullmatch(r"[0-9a-f]{40}", commit), "trace exact source commit")
    names = subprocess.check_output(["git", "ls-tree", "-r", "--name-only", commit, "--", "rust"],
                                   cwd=ROOT, timeout=25).decode().splitlines()
    # Bind the bounded tools directory as well as Rust inputs. This includes
    # transitive Python/C#/PowerShell helpers used by the original driver and
    # its independent reader, not merely the newly introduced entry points.
    names = [n for n in names if n.endswith((".rs", ".toml")) or n == "rust/Cargo.lock"
             or n.startswith("rust/baseline/tools/") and n.endswith((".py", ".cs", ".ps1"))]
    names += ["rust/baseline/tools/" + name for name in TOOLS]
    names += [".github/workflows/pianino-t34-uia-native-trace.yml"]
    names = sorted(set(names))
    require(0 < len(names) <= 4096, "trace source inventory bound")
    stream = subprocess.check_output(["git", "cat-file", "--batch"], cwd=ROOT, timeout=30,
        input="".join(f"{commit}:{name}\n" for name in names).encode())
    cursor, result = 0, []
    for name in names:
        end = stream.index(b"\n", cursor)
        header = stream[cursor:end].split()
        require(len(header) == 3 and header[1] == b"blob", "trace source absent: " + name)
        size, cursor = int(header[2]), end + 1
        raw = stream[cursor:cursor + size]
        cursor += size + 1
        require(raw == (ROOT / name).read_bytes(), "trace source differs from commit: " + name)
        result.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    require(cursor == len(stream), "trace source stream differs")
    return result


def snapshot(value):
    require(type(value) is dict and set(value) == SNAPSHOT, "native counter snapshot fields")
    require(integer(value["qpc"]) and all(integer(value[k], 0, 0xffffffff) for k in ("handles", "gdi", "user", "error"))
            and integer(value["valid"], 0, 15), "native counter bounds")
    require(not value["valid"] & 1 or value["qpc"] > 0, "valid QPC is missing")
    return value


def counter_delta(before, after):
    return {key: after[key] - before[key] for key, flag in (("handles", 2), ("gdi", 4), ("user", 8))
            if before["valid"] & flag and after["valid"] & flag}


def read_trace(raw, *, require_sites=False, fixture=False):
    require(type(raw) is bytes and 0 < len(raw) <= MAX_BYTES and raw.endswith(b"\n"), "native trace size/termination")
    lines = raw.splitlines()
    require(2 < len(lines) <= SPANS + DRAINS + 2 and all(0 < len(line) <= 16384 for line in lines), "trace row count/size")
    rows = [parse_json(line) for line in lines]
    header, footer = rows[0], rows[-1]
    require(type(header) is dict and set(header) == HEADER and header["kind"] == "header"
            and header["schema"] == SCHEMA, "trace header/schema")
    require(all(integer(header[k], 1, 0xffffffff) for k in ("pid", "owner_tid"))
            and integer(header["process_created_filetime"], 1)
            and integer(header["owner_created_filetime"], header["process_created_filetime"])
            and integer(header["qpc_frequency"], 1)
            and all(type(header[k]) is int for k in ("ring_capacity", "span_capacity", "drain_capacity"))
            and (header["ring_capacity"], header["span_capacity"], header["drain_capacity"]) == (RING, SPANS, DRAINS)
            and integer(header["record_bytes"], 1, 4096)
            and integer(header["allocated_bytes"], 1, 512 * 1024 * 1024), "trace native identity/capacity")
    before, after = snapshot(header["preallocation_before"]), snapshot(header["preallocation_after"])
    require(before["valid"] & 1 and after["valid"] & 1 and before["qpc"] <= after["qpc"], "trace preallocation clock")
    require(type(footer) is dict and set(footer) == FOOTER and footer["kind"] == "footer", "trace footer fields")
    require(footer["normal_shutdown"] is True and footer["complete"] is True
            and footer["dump_after_cleanup"] is True and footer["state_retained_for_active_callbacks"] is False
            and all(footer[k] is False for k in ("strict_t34_accepted", "root_cause_proven", "physical_acceptance")),
            "trace not a complete diagnostic-only shutdown")
    require(all(integer(footer[k]) and footer[k] == 0 for k in ZERO_FOOTER), "trace dropped, overflowed or unfinished")
    require(integer(footer["maximum_active_spans"], 1, SPANS), "trace active span bound")
    spans, drains, saw_drain = [], [], False
    for row in rows[1:-1]:
        require(type(row) is dict, "trace non-object row")
        if row.get("kind") == "drain":
            saw_drain = True
            require(set(row) == DRAIN and type(row["ordinal"]) is int and row["ordinal"] == len(drains) + 1, "trace drain identity")
            snapshot(row["before"]); snapshot(row["after"])
            require(row["before"]["valid"] & 1 and row["after"]["valid"] & 1
                    and row["before"]["qpc"] <= row["after"]["qpc"], "trace drain clock")
            require(integer(row["copied"], 0, RING) and integer(row["queue_pending_after"], 0, RING)
                    and integer(row["archive_records"], 0, SPANS)
                    and all(integer(row[k]) and row[k] == 0 for k in ("dropped_full", "dropped_contended", "archive_overflow")),
                    "trace drain dropped or out of bounds")
            require(not drains or row["archive_records"] >= drains[-1]["archive_records"], "trace archive regressed")
            drains.append(row)
            continue
        require(not saw_drain and row.get("kind") == "span" and set(row) == SPAN, "trace span order/fields")
        require(integer(row["id"], 1, SPANS) and integer(row["parent"], 0, row["id"] - 1)
                and type(row["site"]) is int and row["site"] in (FIXTURE_SITES if fixture else SITES)
                and all(integer(row[k]) for k in ("object", "serial", "hwnd", "argument"))
                and type(row["owner_tid"]) is int and row["owner_tid"] == header["owner_tid"] and integer(row["tid"], 1, 0xffffffff)
                and type(row["identity_valid"]) is bool and integer(row["thread_created_filetime"])
                and integer(row["ref_before"], -1, 0xffffffff) and integer(row["result"], -(1 << 63), (1 << 63) - 1)
                and integer(row["aux"], 0, 1) and row["completed"] is True
                and integer(row["active_begin"], 1, footer["maximum_active_spans"])
                and integer(row["active_end"], 1, footer["maximum_active_spans"]), "native span identity/value")
        if row["identity_valid"]:
            require(row["thread_created_filetime"] >= header["process_created_filetime"], "thread predates process")
            if row["tid"] == header["owner_tid"]:
                require(row["thread_created_filetime"] == header["owner_created_filetime"], "owner thread generation differs")
        else:
            require(row["thread_created_filetime"] == 0, "unverified thread birth exposed as identity")
        begin, end = snapshot(row["before"]), snapshot(row["after"])
        if begin["valid"] & 1 and end["valid"] & 1:
            require(after["qpc"] <= begin["qpc"] <= end["qpc"], "native span reversed/preallocation clock")
        if row["tid"] != header["owner_tid"]:
            require(not (begin["valid"] | end["valid"]) & 12, "background callback performed a GUI counter query")
        if row["site"] in (8, 9):
            require(row["ref_before"] >= 1 and row["result"] == row["ref_before"] + (1 if row["site"] == 8 else -1),
                    "reference count is not the same atomic operation")
        else:
            require(row["ref_before"] == -1, "non-reference operation claims a reference count")
        spans.append(row)
    require(0 < len(spans) <= SPANS and 0 < len(drains) <= DRAINS, "native span/drain count")
    require(all(integer(footer[k]) and footer[k] == len(spans) for k in
                ("spans_started", "spans_finished", "recorded_spans", "written_spans"))
            and type(footer["written_drains"]) is int and footer["written_drains"] == len(drains), "trace completion counts differ")
    by_id = {row["id"]: row for row in spans}
    require(len(by_id) == len(spans) and set(by_id) == set(range(1, len(spans) + 1)), "missing/duplicate native span")
    for row in spans:
        if not row["parent"]:
            continue
        parent = by_id[row["parent"]]
        require(parent["tid"] == row["tid"] and parent["thread_created_filetime"] == row["thread_created_filetime"],
                "native nesting crossed a thread generation")
        if all(v["valid"] & 1 for v in (row["before"], row["after"], parent["before"], parent["after"])):
            require(parent["before"]["qpc"] <= row["before"]["qpc"] <= row["after"]["qpc"] <= parent["after"]["qpc"],
                    "native child escaped its parent interval")
    require(sum(d["copied"] for d in drains) == len(spans) and drains[-1]["archive_records"] == len(spans)
            and drains[-1]["queue_pending_after"] == 0, "trace drain did not retain every span")
    archived, previous_drain = 0, header["preallocation_after"]["qpc"]
    for drain in drains:
        require(drain["archive_records"] == archived + drain["copied"]
                and drain["before"]["qpc"] >= previous_drain, "trace drain sequence differs")
        for span in spans[archived:drain["archive_records"]]:
            if span["after"]["valid"] & 1:
                require(span["after"]["qpc"] <= drain["after"]["qpc"], "trace drained a future completion")
        archived, previous_drain = drain["archive_records"], drain["after"]["qpc"]
    if require_sites:
        require({1, 2, 3, 8, 9, 10, 11, 12}.issubset({s["site"] for s in spans}), "native UIA callsite coverage incomplete")
    return header, spans, drains, footer


def summarize(header, spans, drains, footer):
    timed = sorted((s for s in spans if s["before"]["valid"] & 1 and s["after"]["valid"] & 1),
                   key=lambda s: (s["before"]["qpc"], s["after"]["qpc"], s["id"]))
    timeline_complete = len(timed) == len(spans)
    parents = {s["parent"] for s in spans if s["parent"]}
    changes, maximum_end = [], 0
    for index, span in enumerate(timed):
        start, end = span["before"]["qpc"], span["after"]["qpc"]
        # Equal clock ticks do not establish which native operation occurred
        # first. An untimed row can overlap any interval, including its parent.
        overlap = maximum_end >= start or (index + 1 < len(timed) and timed[index + 1]["before"]["qpc"] <= end)
        maximum_end = max(maximum_end, end)
        delta = counter_delta(span["before"], span["after"])
        if any(delta.values()):
            changes.append(dict(id=span["id"], site=SITES[span["site"]], tid=span["tid"],
                thread_created_filetime=span["thread_created_filetime"], object=span["object"], parent=span["parent"],
                begin_qpc=start, end_qpc=end, delta=delta,
                isolated_among_recorded_spans=timeline_complete and end > start and not overlap
                    and span["parent"] == 0 and span["id"] not in parents
                    and span["active_begin"] == span["active_end"] == 1 and span["identity_valid"],
                result=span["result"]))
    return dict(schema="pianino.c33.uia-native-trace-readback.v1", passed=True,
        native_pid=header["pid"], native_owner_tid=header["owner_tid"], spans=len(spans), drains=len(drains),
        site_counts={SITES[k]: v for k, v in sorted(Counter(s["site"] for s in spans).items())},
        thread_generations=[dict(tid=t, created_filetime=b) for t, b in sorted({(s["tid"], s["thread_created_filetime"])
            for s in spans if s["identity_valid"]})],
        identity_unavailable=sum(not s["identity_valid"] for s in spans),
        qpc_unavailable=len(spans) - len(timed), resource_change_spans=len(changes),
        reported_resource_changes=changes[:256], unreported_resource_change_spans=max(0, len(changes)-256),
        drain_resource_changes=[dict(ordinal=d["ordinal"], delta=counter_delta(d["before"], d["after"]))
            for d in drains if any(counter_delta(d["before"], d["after"]).values())][:256],
        maximum_active_spans=footer["maximum_active_spans"], diagnostic_only=True,
        allocation_callstack_proven=False, root_cause_proven=False, strict_t34_accepted=False, physical_acceptance=False,
        limitation="API intervals can contain uninstrumented or asynchronous Windows activity. Nested/overlapping intervals do not isolate an allocation owner; module names and reference counts do not prove causality.")


def qualification_bytes(raw, oracle):
    header, spans, drains, footer = read_trace(raw, fixture=True)
    require(type(oracle) is dict and set(oracle) == {"schema", "pid", "process_created_filetime", "tid",
            "thread_created_filetime", "trace_file", "disabled_noop", "last_error_preserved",
            "admission_stop_kept_live_state", "menu_warmup_succeeded", "cleanup_errors", "boundaries"}
            and oracle["schema"] == "pianino.t34-uia-native-trace.fixture.v1"
            and oracle["pid"] == header["pid"] and oracle["process_created_filetime"] == header["process_created_filetime"]
            and oracle["tid"] == header["owner_tid"] and oracle["thread_created_filetime"] == header["owner_created_filetime"]
            and oracle["trace_file"] == "uia-native-trace.jsonl"
            and all(oracle[k] is True for k in ("disabled_noop", "last_error_preserved",
                                               "admission_stop_kept_live_state", "menu_warmup_succeeded"))
            and oracle["cleanup_errors"] == [], "native trace qualification identity/scope")
    require(len(spans) == 7 and {s["site"] for s in spans} == set(FIXTURE_SITES)
            and all(s["identity_valid"] and s["tid"] == header["owner_tid"] for s in spans), "native trace qualification cases missing")
    by_site = {s["site"]: s for s in spans}
    require(by_site[106]["parent"] == by_site[105]["id"] and by_site[107]["completed"] is True
            and footer["maximum_active_spans"] >= 2, "native nested/retained lifetime control missing")
    expected = [("create_event", 101, dict(handles=1, gdi=0, user=0)),
                ("close_event", 102, dict(handles=-1, gdi=0, user=0)),
                ("create_menu", 103, dict(handles=0, gdi=0, user=1)),
                ("destroy_menu", 104, dict(handles=0, gdi=0, user=-1))]
    boundaries = oracle["boundaries"]
    require(type(boundaries) is list and len(boundaries) == 4, "native resource qualification boundaries")
    for item, (name, site, delta) in zip(boundaries, expected):
        span = by_site[site]
        require(type(item) is dict and set(item) == {"name", "span_id", "site", "raw_return", "succeeded", "before", "after", "expected_delta"}
                and item["name"] == name and item["span_id"] == span["id"] and item["site"] == site
                and item["raw_return"] == span["result"] and integer(item["raw_return"], 1)
                and item["succeeded"] is True and item["expected_delta"] == delta,
                "native resource action differs from independent oracle")
        before, after = snapshot(item["before"]), snapshot(item["after"])
        require(all(s["valid"] == 15 for s in (before, after, span["before"], span["after"]))
                and before["qpc"] <= span["before"]["qpc"] <= span["after"]["qpc"] <= after["qpc"]
                and counter_delta(before, after) == counter_delta(span["before"], span["after"]) == delta,
                "native resource trace differs from actual API boundary")
    return dict(schema="pianino.c33.uia-trace-qualification-readback.v1", passed=True,
        native_pid=header["pid"], native_tid=header["owner_tid"], spans=len(spans), drains=len(drains),
        actual_kernel_handle_open_close=True, actual_user_menu_open_close=True,
        last_error_preserved=True, disabled_noop=True, nested_span_lifetime=True,
        admission_stop_kept_live_state=True, root_cause_proven=False, strict_t34_accepted=False, physical_acceptance=False)


def qualification_artifact(messages):
    require(len(messages) <= 16 * 1024 * 1024, "qualification compiler output bound")
    candidates = []
    for line in messages.splitlines():
        if not line.strip():
            continue
        item = parse_json(line)
        if (item.get("reason") == "compiler-artifact" and item.get("target", {}).get("name") == "pianino-neon"
                and item.get("profile", {}).get("test") is True and item.get("executable")):
            candidates.append(item)
    require(len(candidates) == 1, "qualification Cargo test executable is not unique")
    return candidates[0]


def run_qualification(folder, commit):
    """Execute the exact Cargo-produced native test binary and retain its output."""
    folder = Path(folder).resolve(strict=True)
    artifact = qualification_artifact((folder / "qualification-cargo.jsonl").read_bytes())
    original = Path(artifact["executable"]).resolve(strict=True)
    require(original.is_relative_to((ROOT / "rust/target/debug/deps").resolve())
            and original.suffix.lower() == ".exe", "qualification executable outside native target")
    runner = folder / "qualification-runner.exe"
    require(not runner.exists() and not (folder / "qualification").exists(), "qualification destination must be new")
    shutil.copyfile(original, runner)
    require(original.read_bytes() == runner.read_bytes(), "qualification copy differs")
    command = [str(runner), "--ignored", "--exact", QUALIFICATION_TEST, "--nocapture", "--test-threads=1"]
    binding = dict(commit=commit, source_files=source_rows(commit))
    (folder / "source-manifest.json").write_text(json.dumps(binding, indent=2) + "\n", encoding="utf-8")
    invocation = dict(schema="pianino.c33.uia-trace-qualification-command.v1", commit=commit,
        executable_sha256=digest(runner.read_bytes()), cargo_original_sha256=digest(original.read_bytes()),
        cargo_artifact=artifact, args=command[1:])
    (folder / "qualification-command.json").write_text(json.dumps(invocation, indent=2) + "\n", encoding="utf-8")
    env = dict(os.environ)
    env.pop("PN_T34_UIA_TRACE", None); env.pop("PN_T34_UIA_TRACE_FILE", None)
    env["PN_T34_UIA_TRACE_QUALIFICATION_DIR"] = str(folder / "qualification")
    result = subprocess.run(command, env=env, capture_output=True, timeout=45)
    (folder / "qualification.stdout.log").write_bytes(result.stdout)
    (folder / "qualification.stderr.log").write_bytes(result.stderr)
    (folder / "qualification.exit.txt").write_text(str(result.returncode) + "\n", encoding="utf-8")
    require(result.returncode == 0, "native trace qualification failed; raw output retained")
    return verify_qualification(folder / "qualification", commit)


def verify_qualification(folder, commit):
    folder = Path(folder)
    manifest = parse_json((folder.parent / "source-manifest.json").read_bytes())
    require(manifest == dict(commit=commit, source_files=source_rows(commit)), "qualification frozen source differs")
    invocation = parse_json((folder.parent / "qualification-command.json").read_bytes())
    runner = folder.parent / "qualification-runner.exe"
    require(runner.is_file() and not runner.is_symlink() and runner.stat().st_size <= 128 * 1024 * 1024
            and invocation.get("schema") == "pianino.c33.uia-trace-qualification-command.v1"
            and invocation.get("commit") == commit
            and invocation.get("executable_sha256") == invocation.get("cargo_original_sha256") == digest(runner.read_bytes())
            and invocation.get("args") == ["--ignored", "--exact", QUALIFICATION_TEST, "--nocapture", "--test-threads=1"]
            and invocation.get("cargo_artifact") == qualification_artifact((folder.parent / "qualification-cargo.jsonl").read_bytes())
            and invocation.get("cargo_artifact", {}).get("profile", {}).get("test") is True
            and invocation["cargo_artifact"].get("target", {}).get("name") == "pianino-neon",
            "native qualification executable or exact invocation differs")
    raw_path, oracle_path = folder / "uia-native-trace.jsonl", folder / "qualification-oracle.json"
    require(raw_path.is_file() and not raw_path.is_symlink() and raw_path.stat().st_size <= MAX_BYTES
            and oracle_path.is_file() and not oracle_path.is_symlink() and oracle_path.stat().st_size <= 128 * 1024,
            "native qualification retained file bound")
    result = qualification_bytes(raw_path.read_bytes(), parse_json(oracle_path.read_bytes()))
    stdout = (folder.parent / "qualification.stdout.log").read_bytes()
    stderr = (folder.parent / "qualification.stderr.log").read_bytes()
    require(len(stdout) <= 2 * 1024 * 1024 and len(stderr) <= 2 * 1024 * 1024
            and stdout.count(b"PN_T34_NATIVE_TRACE_QUALIFIED version=1") == 1
            and b"running 1 test" in stdout
            and b"test result: ok. 1 passed; 0 failed; 0 ignored;" in stdout
            and (folder.parent / "qualification.exit.txt").read_text(encoding="utf-8-sig").strip() == "0",
            "native qualification was not exactly executed and passed")
    result.update(commit=commit, source_files=len(manifest["source_files"]), trace_sha256=digest(raw_path.read_bytes()),
        oracle_sha256=digest(oracle_path.read_bytes()), stdout_sha256=digest(stdout), stderr_sha256=digest(stderr))
    return result


def build_inventory(folder, commit):
    folder = Path(folder)
    result = dict(schema="pianino.c33.uia-trace-build.v1", commit=commit,
                  source_files=source_rows(commit), binaries={})
    for role, name in BUILD_FILES.items():
        path = folder / name
        require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= 256 * 1024 * 1024,
                "native trace build file missing or too large: " + name)
        raw = path.read_bytes()
        result["binaries"][role] = dict(file=name, bytes=len(raw), sha256=digest(raw))
    require(result["binaries"]["default"]["sha256"] != result["binaries"]["traced"]["sha256"],
            "native default and feature builds were substituted")
    return result


def verify_build(folder, commit):
    expected = build_inventory(folder, commit)
    require(parse_json((Path(folder) / "build-manifest.json").read_bytes()) == expected,
            "native trace exact build inventory differs")
    return dict(commit=commit, passed=True, source_files=len(expected["source_files"]), binaries=expected["binaries"],
                strict_t34_accepted=False, root_cause_proven=False, physical_acceptance=False)


def verify_disabled(folder, commit, exe, mode):
    folder = Path(folder)
    item = parse_json((folder / "disabled-control.json").read_bytes())
    require(mode in ("feature-off", "env-off") and item.get("schema") == "pianino.c33.uia-trace-disabled.v1"
            and item.get("commit") == commit and item.get("source_files") == source_rows(commit)
            and item.get("mode") == mode and item.get("env_enabled") is (mode == "feature-off")
            and item.get("passed") is True and item.get("trace_absent_while_running") is True
            and item.get("trace_absent_after_exit") is True and item.get("cleanup_errors") == []
            and type(item.get("exit_code")) is int and item["exit_code"] == 0
            and integer(item.get("pid"), 1, 0xffffffff) and integer(item.get("owner_hwnd"), 1)
            and item.get("exe_sha256") == digest(Path(exe).read_bytes())
            and item.get("bank_sha256") == digest((folder.parent / BUILD_FILES["bank"]).read_bytes())
            and not (folder / "uia-native-trace.jsonl").exists()
            and all(item.get(k) is False for k in ("strict_t34_accepted", "root_cause_proven", "physical_acceptance")),
            "native disabled trace gate was not independently observed")
    return dict(commit=commit, passed=True, mode=mode, pid=item["pid"], exit_code=0,
                exe_sha256=item["exe_sha256"], native_home_open_close=True, emitted_trace=False,
                strict_t34_accepted=False, root_cause_proven=False, physical_acceptance=False)


def verify(folder, commit, exe):
    folder, exe = Path(folder), Path(exe)
    receipt = parse_json((folder / "uia-trace-controller.json").read_bytes())
    require(receipt.get("schema") == CONTROLLER_SCHEMA and receipt.get("commit") == commit
            and receipt.get("source_files") == source_rows(commit), "UIA trace source receipt")
    require(receipt.get("exe_sha256") == digest(exe.read_bytes())
            and receipt.get("trace_file_absent_at_each_phase") is True
            and type(receipt.get("source_process_exit")) is int and receipt["source_process_exit"] == 0
            and receipt.get("trace_observed_after_process_exit") is True
            and all(receipt.get(k) is False for k in ("strict_t34_accepted", "root_cause_proven", "physical_acceptance")),
            "UIA trace scope, output timing or image changed")
    cycles = parse_json(checked_file(folder, receipt["cycles"]))
    original = verify_cycles(folder, commit, exe, steady=False, diagnose=True)
    header, spans, drains, footer = read_trace(checked_file(folder, receipt["trace"]), require_sites=True)
    process = receipt.get("process", {})
    require(set(process) == {"pid", "created_filetime", "owner_tid", "owner_created_filetime", "opened_threads", "closed_threads"}
            and process["pid"] == header["pid"] == cycles["process"]["pid"]
            and process["created_filetime"] == header["process_created_filetime"]
            and process["owner_tid"] == header["owner_tid"]
            and process["owner_created_filetime"] == header["owner_created_filetime"]
            and process["opened_threads"] == process["closed_threads"] == 1
            and receipt.get("qpc_frequency") == header["qpc_frequency"], "trace target identity/clock differs")
    expected = expected_samples(cycles, False)
    phases = receipt.get("phases", [])
    require(len(phases) == len(expected), "trace phase count changed original workload")
    previous = header["preallocation_after"]["qpc"]
    for phase, (name, index, resources) in zip(phases, expected):
        require(set(phase) == {"phase", "index", "before_qpc", "after_qpc", "resources", "trace_absent"}
                and phase["phase"] == name and type(phase["index"]) is int and phase["index"] == index
                and phase["resources"] == resources and phase["trace_absent"] is True
                and integer(phase["before_qpc"], previous) and integer(phase["after_qpc"], phase["before_qpc"]),
                "trace phase resource/clock binding differs")
        previous = phase["after_qpc"]
    commands = cycles["commands"] + cycles["cycle_uia_second"]["commands"]
    actions = receipt.get("actions", [])
    require(type(actions) is list and len(actions) == len(commands), "trace action count changed original workload")
    previous = header["preallocation_after"]["qpc"]
    for action, command in zip(actions, commands):
        require(set(action) == {"label", "operation", "before_qpc", "after_qpc", "succeeded"}
                and action["label"] == command["label"] and action["operation"] == command["request"]["op"]
                and action["succeeded"] is True and integer(action["before_qpc"], previous)
                and integer(action["after_qpc"], action["before_qpc"]), "trace action source/clock differs")
        previous = action["after_qpc"]
    result = summarize(header, spans, drains, footer)
    result.update(commit=commit, source_files=len(receipt["source_files"]), phases=len(phases), original_screen=original)
    result["client_replacement_bounds"] = [p for p in phases if p["phase"] in
        ("before_exit", "after_exit", "after_new_client") or p["phase"] == "cycle" and p["index"] in (25, 26)]
    result["resource_phase_clock_scope"] = "Phase-hook timestamps follow the original counter acquisition; they do not bracket it. Native span and UIA command clocks bracket their own observed operations."
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="mode", required=True)
    studio = sub.add_parser("studio")
    studio.add_argument("folder"); studio.add_argument("commit"); studio.add_argument("exe")
    qualified = sub.add_parser("qualification")
    qualified.add_argument("folder"); qualified.add_argument("commit")
    for name in ("run-qualification", "seal-build", "build"):
        child = sub.add_parser(name)
        child.add_argument("folder"); child.add_argument("commit")
    disabled = sub.add_parser("disabled")
    for name in ("folder", "commit", "exe"):
        disabled.add_argument(name)
    disabled.add_argument("control", choices=("feature-off", "env-off"))
    args = parser.parse_args()
    if args.mode == "qualification":
        result = verify_qualification(args.folder, args.commit)
    elif args.mode == "run-qualification":
        result = run_qualification(args.folder, args.commit)
    elif args.mode == "seal-build":
        result = build_inventory(args.folder, args.commit)
        (Path(args.folder) / "build-manifest.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    elif args.mode == "build":
        result = verify_build(args.folder, args.commit)
    elif args.mode == "disabled":
        result = verify_disabled(args.folder, args.commit, args.exe, args.control)
    else:
        result = verify(args.folder, args.commit, args.exe)
    print(json.dumps(result, sort_keys=True, allow_nan=False))
