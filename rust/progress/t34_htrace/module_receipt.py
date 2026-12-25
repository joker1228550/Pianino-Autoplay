"""Strict detached readback of new module metadata, never old-run attribution."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import sys
import uuid

from binding import EXE_SHA, PRODUCT, RUN, harness_binding, require, retained_binding, sha, source_binding
from module_capture import MAX_CAPTURE_BYTES, MAX_SIDECAR_BYTES
from module_identity import (HEX_SHA, MAX_CODEVIEW_BYTES, MAX_DEBUG_BYTES, MAX_MODULES,
                             MAX_READ_CALLS, MAX_SECONDS, MAX_TOTAL_READ_BYTES, PDB_NAME,
                             SCHEMA, integer, ordered_modules)
from protocol import HEX, TRACE, number, output_line, require_helper_trace
from receipt import HELPER_PHASES, PHASES, frames, raw_file, read_json, verify_arm

CONTEXT = re.compile(r"^Thread ID\s*=\s*(" + HEX + r"),\s*Process ID\s*=\s*(" + HEX + r")\s*$")


def validate_identity(data):
    require(set(data) == {"schema", "status", "origin", "module_list_stable", "module_count", "modules",
                        "read_calls", "read_bytes", "elapsed_ms", "limits", "image_files_saved", "pdb_files_saved",
                        "memory_dump_saved", "symbols_loaded", "root_cause_proven", "full_T34_accepted"},
            "module identity schema differs")
    require(data["schema"] == SCHEMA and data["status"] == "complete"
            and data["origin"] == "owned-paused-process-memory" and data["module_list_stable"] is True,
            "module identity capture incomplete")
    require(all(data[key] is False for key in ("image_files_saved", "pdb_files_saved", "memory_dump_saved",
                                             "symbols_loaded", "root_cause_proven", "full_T34_accepted")),
            "module metadata claims image, symbols or acceptance")
    require(all(type(value) is int for value in data["limits"].values())
            and data["limits"] == {"modules": MAX_MODULES, "read_bytes": MAX_TOTAL_READ_BYTES,
                              "read_calls": MAX_READ_CALLS, "seconds": MAX_SECONDS},
            "module identity bounds differ")
    integer(data["read_bytes"], 1, MAX_TOTAL_READ_BYTES, "module read bytes bound")
    integer(data["read_calls"], 1, MAX_READ_CALLS, "module read calls bound")
    integer(data["elapsed_ms"], 0, MAX_SECONDS * 1000, "module elapsed bound")
    rows = data["modules"]
    integer(data["module_count"], 1, MAX_MODULES, "module count bound")
    require(len(rows) == data["module_count"], "module count differs")
    descriptors = [{key: row[key] for key in ("base", "size", "path")} for row in rows]
    require(ordered_modules(descriptors) == descriptors, "module list ordering differs")
    metadata_bytes = minimum_calls = 0
    for row in rows:
        common = {"base", "size", "path", "origin", "disk_file_sha256", "disk_file_correspondence", "status"}
        fields = {"reason"} if row["status"] == "unavailable" else {
            "pe", "debug_directory", "codeview", "metadata_sha256", "metadata_bytes"}
        require(set(row) == common | fields, "module metadata fields differ")
        require(row["origin"] == "owned-paused-process-memory"
                and row["disk_file_sha256"] is None and row["disk_file_correspondence"] == "not-proven",
                "path was promoted to loaded image file identity")
        if row["status"] == "unavailable":
            require(isinstance(row["reason"], str) and 0 < len(row["reason"]) <= 240
                    and not any(key in row for key in ("pe", "codeview", "metadata_sha256")),
                    "unavailable module invented parsed metadata")
            minimum_calls += 1
            continue
        require(row["status"] == "observed", "unsupported module status")
        pe, debug, cv = row["pe"], row["debug_directory"], row["codeview"]
        require(set(pe) == {"machine", "size_of_image", "size_of_headers", "timestamp", "checksum"}
                and pe["machine"] == 0x8664 and type(pe["machine"]) is int
                and pe["size_of_image"] == row["size"] and type(pe["size_of_image"]) is int,
                "PE identity or span differs")
        integer(pe["size_of_headers"], 200, row["size"], "PE headers bound")
        for key in ("timestamp", "checksum"):
            integer(pe[key], 0, 0xffffffff, "invalid PE " + key)
        require(HEX_SHA.fullmatch(row["metadata_sha256"]) is not None, "metadata hash differs")
        metadata_bytes += integer(row["metadata_bytes"], 200, 16384, "module metadata size bound")
        require(set(debug) == {"rva", "bytes", "entries"}, "debug directory schema differs")
        integer(debug["rva"], 0, row["size"], "debug RVA bound")
        integer(debug["bytes"], 0, MAX_DEBUG_BYTES, "debug byte bound")
        require(debug["bytes"] % 28 == 0 and type(debug["entries"]) is int
                and debug["entries"] == debug["bytes"] // 28
                and debug["rva"] + debug["bytes"] <= row["size"]
                and (debug["rva"] == 0) == (debug["bytes"] == 0), "debug directory range differs")
        minimum_calls += 2 * (3 + int(debug["bytes"] > 0) + int(cv["status"] == "rsds"))
        if cv["status"] == "unavailable":
            require(set(cv) == {"status", "reason"} and isinstance(cv["reason"], str)
                    and 0 < len(cv["reason"]) <= 240, "unavailable CodeView schema differs")
            continue
        require(cv["status"] == "rsds" and set(cv) ==
                {"status", "guid", "age", "pdb_name", "record_sha256", "rva", "bytes"},
                "exact RSDS fields differ")
        require(isinstance(cv["guid"], str) and cv["guid"] == str(uuid.UUID(cv["guid"])).upper()
                and uuid.UUID(cv["guid"]).int != 0, "invalid RSDS GUID")
        integer(cv["age"], 1, 0xffffffff, "invalid RSDS age")
        require(PDB_NAME.fullmatch(cv["pdb_name"]) is not None and ".." not in cv["pdb_name"]
                and HEX_SHA.fullmatch(cv["record_sha256"]) is not None, "invalid RSDS name or hash")
        integer(cv["rva"], 1, row["size"], "CodeView RVA bound")
        integer(cv["bytes"], 25, MAX_CODEVIEW_BYTES, "CodeView size bound")
        require(debug["bytes"] > 0 and cv["rva"] + cv["bytes"] <= row["size"],
                "CodeView outside mapped image")
    require(data["read_bytes"] >= metadata_bytes * 2 and data["read_calls"] >= minimum_calls,
            "metadata was not read twice")
    return rows


def trace_contexts(raw, records):
    """The legacy parser stays unchanged; these extra identities are mandatory here."""
    contexts = []
    active = None
    for line in map(output_line, raw.decode("latin-1").splitlines()):
        match = TRACE.fullmatch(line)
        if match:
            active = {"handle": number(match[1]), "operation": match[2], "context": None}
            contexts.append(active)
            continue
        match = CONTEXT.fullmatch(line)
        if match and active is not None:
            require(active["context"] is None, "duplicate allocation process context")
            tid, pid = number(match[1]), number(match[2])
            require(0 < tid <= 0xffffffff and 0 < pid <= 0xffffffff, "invalid allocation process context")
            active["context"] = {"thread_id": tid, "process_id": pid}
    require(len(contexts) == len(records)
            and all((a["handle"], a["operation"]) == (b["handle"], b["operation"])
                    for a, b in zip(contexts, records)), "supplemental allocation contexts differ")
    return contexts


def map_event_records(frame, raw, rows, pid):
    contexts = trace_contexts(raw, frame["records"])
    output = []
    for record, context in zip(frame["records"], contexts):
        if record["operation"] != "OPEN" or frame["handle_types"].get(str(record["handle"])) != "Event":
            continue
        row = {"handle_slot": record["handle"], "allocation_context": context["context"],
               "status": "unavailable", "stack": [], "ownership_proven": False}
        if context["context"] is None or context["context"]["process_id"] != pid:
            row["reason"] = "allocation process identity is missing or foreign"
        elif not record["stack"]:
            row["reason"] = "allocation stack is empty"
        else:
            for entry in record["stack"]:
                modules = [m for m in rows if m["base"] <= entry["address"] < m["base"] + m["size"]]
                mapped = {"pc": entry["address"], "observed_label": entry["text"], "status": "unavailable"}
                if len(modules) == 1:
                    module = modules[0]
                    mapped.update(module_path=module["path"], module_base=module["base"],
                                  rva=entry["address"] - module["base"])
                    if module["status"] == "observed" and module["codeview"]["status"] == "rsds":
                        mapped.update(status="metadata-bound", pdb={key: module["codeview"][key]
                                      for key in ("guid", "age", "pdb_name")})
                row["stack"].append(mapped)
            if all(item["status"] == "metadata-bound" for item in row["stack"]):
                row["status"] = "metadata-bound"
            else:
                row["reason"] = "one or more PCs lack exact mapped CodeView identity"
        output.append(row)
    return output


def verify_modules(folder):
    folder = Path(folder)
    original = read_json(folder, "frames.json")
    index = read_json(folder / "module-identities", "index.json", MAX_SIDECAR_BYTES)
    require(index["schema"] == "pianino.t34-module-sidecars.v1" and index["detached"] is True
            and index["pid"] == original["pid"] and index["image_sha256"] == EXE_SHA == original["image_sha256"]
            and index["nonce"] == original["nonce"] and index["root_cause_proven"] is False
            and index["full_T34_accepted"] is False, "module index target or flags differ")
    require(len(index["entries"]) == len(original["frames"]) == len(PHASES) + 2,
            "module sidecar count differs")
    expected_files = {"index.json"}
    total = 0
    summaries = []
    for entry, frame in zip(index["entries"], original["frames"]):
        expected_name = f'{frame["ordinal"]:02d}-{frame["phase"]}.json'
        expected_files.add(expected_name)
        require(entry["file"] == expected_name and entry["status"] == "complete"
                and entry["ordinal"] == frame["ordinal"] and entry["phase"] == frame["phase"]
                and entry["frame_sha256"] == frame["sha256"], "module sidecar frame differs")
        raw = raw_file(folder / "module-identities", expected_name, MAX_SIDECAR_BYTES)
        require(entry["bytes"] == len(raw) and entry["sha256"] == hashlib.sha256(raw).hexdigest(),
                "module sidecar raw bytes differ")
        total += len(raw)
        data = json.loads(raw)
        require(data["status"] == "complete" and data["pid"] == original["pid"]
                and data["image_sha256"] == original["image_sha256"] and data["nonce"] == original["nonce"]
                and data["frame"] == {key: frame[key] for key in ("ordinal", "phase", "file", "bytes", "sha256")},
                "module capture source frame differs")
        rows = validate_identity(data["identity"])
        frame_raw = raw_file(folder, frame["file"], 8 * 1024 * 1024)
        require(hashlib.sha256(frame_raw).hexdigest() == frame["sha256"], "module allocation raw hash differs")
        events = map_event_records(frame, frame_raw, rows, original["pid"])
        summaries.append({"phase": frame["phase"], "module_count": len(rows),
                          "rsds_modules": sum(row.get("codeview", {}).get("status") == "rsds" for row in rows),
                          "event_records": events})
    actual = {p.name for p in (folder / "module-identities").iterdir()}
    require(actual == expected_files and total == index["bytes"] <= MAX_CAPTURE_BYTES,
            "module sidecar inventory or total bytes differs")
    settled = next(item for item in summaries if item["phase"] == "settled_50")
    bound = sum(row["status"] == "metadata-bound" for row in settled["event_records"])
    complete = bool(settled["event_records"]) and bound == len(settled["event_records"])
    return {"status": "complete" if complete else "unavailable", "sidecars": len(summaries),
            "settled_50_event_records": len(settled["event_records"]), "settled_50_metadata_bound_events": bound,
            "phases": summaries, "symbols_loaded": False, "exact_symbol_resolution": False,
            "allocation_time_module_generation_proven": False,
            "mapping_scope": "Owned allocation PID and module identity at the captured paused checkpoint.",
            "root_cause_proven": False, "full_T34_accepted": False}


def verify(output, retained, repo, proof_commit):
    root = Path(output)
    result = read_json(root, "result.json")
    require(result["schema"] == "pianino.t34-module-capture.v1" and result["status"] == "complete",
            "module diagnostic unavailable, incomplete or failed")
    require(result["product_commit"] == PRODUCT and result["proof_commit"] == proof_commit
            and result["original_strict_run"] == RUN and result["diagnostic_only"] is True
            and result["strict_gate_unchanged"] is True
            and all(result[key] is False for key in ("root_cause_proven", "full_T34_accepted", "build_performed",
                "installation_performed", "comparative_performance_accepted", "same_vm_match_to_prior_run")),
            "module capture source or acceptance differs")
    require(result["source"] == source_binding(repo) and result["retained"] == retained_binding(retained)
            and result["harness_manifest"] == harness_binding(repo)
            and result["harness_files"] == {p.name: sha(p) for p in sorted(Path(__file__).parent.glob("*.py"))},
            "module capture immutable input or source closure differs")
    require(result["requested_transition_delays_ms"] == {"exit_ms": 0, "ready_ms": 0}
            and result["symbol_lookup"] == {"status": "not-requested", "symbols_loaded": False,
                "download_performed": False, "exact_resolution_claimed": False}, "unexpected reuse or symbol work")
    debugger = read_json(root, "debugger-availability.json")
    require(debugger == result["debugger"] and debugger["status"] == "available"
            and debugger["binaries_executed"] is True and debugger["installation_performed"] is False
            and HEX_SHA.fullmatch(debugger["sha256"]), "debugger unavailable")
    helper = read_json(root, "helper-result.json")
    require(helper == result["helper"] and helper["status"] == "complete" and helper["clean_exit"] == 0
            and helper["normal_detach"] is True and helper["open_stack_observed"] is True
            and helper["close_stack_observed"] is True, "actual helper incomplete")
    traced = frames(root / "helper-debugger", helper["pid"], helper["image_sha256"], HELPER_PHASES)
    require_helper_trace(traced[2], traced[3], helper["handle"])
    messages = [json.loads(line) for line in raw_file(root / "helper", "transcript.jsonl", 65536).splitlines()]
    require(len(messages) == 7 and messages[0]["pid"] == helper["pid"] and messages[0]["ready"] is True
            and messages[2]["handle"] == helper["handle"]
            and all(row.get("ok") is True and row["ordinal"] == i for i, row in enumerate(messages[1:], 1)),
            "helper raw transcript differs")
    item = result["arm"]
    require(item["status"] == "complete" and item["file"] == "reuse/diagnostic-export/htrace-arm.json"
            and item["sha256"] == hashlib.sha256(raw_file(root, item["file"], 32 * 1024 * 1024)).hexdigest(),
            "single reuse arm binding differs")
    arm = verify_arm(root / "reuse/diagnostic-export", "reuse", proof_commit, repo)
    require(arm["client_pids"] and len(arm["client_pids"]) == 1 and arm["uia_responses"] == 303
            and arm["pid"] != helper["pid"] and arm["transition"] ==
            {"replaced": False, "exit_ms": 0, "ready_ms": 0}, "single retained reuse contract differs")
    index = result["module_index"]
    require(index["file"] == "reuse/diagnostic-export/debugger/module-identities/index.json",
            "module index reference differs")
    raw = raw_file(root, index["file"], MAX_SIDECAR_BYTES)
    require(index["bytes"] == len(raw) and index["sha256"] == hashlib.sha256(raw).hexdigest(),
            "module index bytes differ")
    modules = verify_modules(root / "reuse/diagnostic-export/debugger")
    return {"schema": "pianino.t34-module-readback.v1", "status": modules["status"],
            "product_commit": PRODUCT, "proof_commit": proof_commit, "arm": arm, "module_metadata": modules,
            "root_cause_proven": False, "full_T34_accepted": False, "strict_gate_unchanged": True,
            "diagnostic_only": True, "exact_symbol_resolution": False}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("output", "retained", "repo", "proof_commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    result = verify(args.output, args.retained, args.repo, args.proof_commit)
    print(json.dumps(result, sort_keys=True))
    sys.exit(0 if result["status"] == "complete" else 2)
