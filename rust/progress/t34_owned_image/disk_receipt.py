"""Source and raw-frame binding for the separate same-run image input."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]
for folder in ("t34_htrace", "t34_symbols"):
    sys.path.insert(0, str(ROOT / "rust/progress" / folder))

from binding import EXE_SHA, PRODUCT, HARNESS_FILES, harness_binding, require, source_binding
from disk_identity import MAX_FILES, request_id, same, snapshot_valid, integer
import module_receipt
from protocol import parse_frame
from symbol_receipt import FILES as SYMBOL_FILES, canonical, requests, parse as strict_parse

BASE = "a0bdf30d6f48752115b15f767fc10840c649ff83"
SCHEMA = "pianino.t34-owned-image.manifest.v1"
OWN_FILES = (
    ".github/workflows/pianino-t34-owned-image.yml",
    "rust/progress/t34_owned_image/README.md",
    "rust/progress/t34_owned_image/disk_identity.py",
    "rust/progress/t34_owned_image/disk_capture.py",
    "rust/progress/t34_owned_image/disk_receipt.py",
    "rust/progress/t34_owned_image/test_disk_identity.py",
    "rust/progress/t34_owned_image/image_resolver.py",
    "rust/progress/t34_owned_image/test_image_resolver.py",
)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def read(path, maximum=8 << 20):
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= maximum,
            "nonordinary or bounded evidence absent")
    raw = path.read_bytes()
    def pairs(rows):
        value = {}
        for key, item in rows:
            require(key not in value, "duplicate evidence JSON field")
            value[key] = item
        return value
    return json.loads(raw, object_pairs_hook=pairs,
                      parse_constant=lambda _: require(False, "nonfinite evidence JSON"))


def write(path, value):
    raw = (json.dumps(value, indent=2, ensure_ascii=False, allow_nan=False) + "\n").encode()
    require(len(raw) <= 8 << 20, "owned image output bound")
    with path.open("xb") as out:
        out.write(raw)


def file_record(path):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 8 << 20,
            "nonordinary or oversized evidence file")
    raw = path.read_bytes()
    return {"bytes": len(raw), "sha256": digest(raw)}


def artifact_scope(output):
    """The artifact contains reports and original capture, never DLL/PDB payloads."""
    top = {"sdk-abi.json", "worker.stdout.log", "worker.stderr.log", "owned-lifecycle.jsonl",
           "owned-manifest.json", "image-symbols.json", "owned-result.json", "supervisor.json", "capture"}
    require({p.name for p in output.iterdir()} == top and (output / "capture").is_dir(),
            "owned artifact top-level scope differs")
    total = files = 0
    for path in output.rglob("*"):
        require(not path.is_symlink(), "artifact link refused")
        info = path.stat()
        require(not getattr(info, "st_file_attributes", 0) & 0x400, "artifact reparse point refused")
        if path.is_dir():
            continue
        require(path.is_file() and path.suffix.casefold() not in
                {".dll", ".exe", ".pdb", ".pd_", ".dl_", ".dmp", ".dump"}, "image or symbol payload refused")
        files += 1
        total += info.st_size
        require(files <= 256 and info.st_size <= 64 << 20 and total <= 256 << 20,
                "owned artifact count/byte bound")
        with path.open("rb") as stream:
            header = stream.read(32)
        require(not header.startswith((b"MZ", b"Microsoft C/C++ MSF", b"Microsoft C/C++ program database", b"MDMP")),
                "renamed image, symbol or memory payload refused")
    return {"files": files, "bytes": total, "image_or_pdb_payload_present": False}


def git(repo, *args):
    return subprocess.run(["git", "-C", str(repo), *args], check=True,
                          capture_output=True, timeout=30).stdout


def committed_sources(repo, commit, names):
    """Preflight the unchanged constructor's PRODUCT:path batch, without Win32."""
    require(re.fullmatch(r"[0-9a-f]{40}", commit or "") is not None, "exact retained product commit")
    try:
        kind = git(repo, "cat-file", "-t", commit).strip()
    except subprocess.CalledProcessError as error:
        raise ValueError("retained product commit object unavailable before native work") from error
    require(kind == b"commit", "retained product object is not a commit")
    require(type(names) is tuple and 0 < len(names) <= 4096 and len(names) == len(set(names))
            and all(type(name) is str and re.fullmatch(r"[A-Za-z0-9_./-]{1,256}", name)
                    and all(part not in ("", ".", "..") for part in name.split("/")) for name in names),
            "retained product source names differ")
    arguments = "".join(f"{commit}:{name}\n" for name in names).encode()
    def batch(option):
        return subprocess.run(["git", "-C", str(repo), "cat-file", option], input=arguments,
                              check=True, capture_output=True, timeout=30).stdout
    checks = batch("--batch-check").splitlines()
    require(len(checks) == len(names), "retained product source count differs")
    total = 0
    headers = []
    for name, line in zip(names, checks):
        fields = line.split()
        require(len(fields) == 3 and re.fullmatch(rb"[0-9a-f]{40}", fields[0]) is not None
                and fields[1] == b"blob" and fields[2].isdigit(), "retained product source absent: " + name)
        size = int(fields[2])
        total += size
        require(0 <= size <= 16 << 20 and total <= 64 << 20, "retained product source byte bound")
        path = repo / name
        require(path.is_file() and not path.is_symlink() and path.stat().st_size == size,
                "retained product checkout differs: " + name)
        headers.append((fields[0].decode(), size, line))
    stream = batch("--batch")
    require(len(stream) == total + sum(len(line) + 2 for _, _, line in headers),
            "retained product source stream bound")
    cursor, rows = 0, []
    for name, (blob, size, line) in zip(names, headers):
        end = stream.index(b"\n", cursor)
        require(stream[cursor:end] == line, "retained product source header differs")
        start = end + 1
        raw = stream[start:start + size]
        require(stream[start + size:start + size + 1] == b"\n" and raw == (repo / name).read_bytes(),
                "retained product checkout differs: " + name)
        cursor = start + size + 1
        rows.append({"file": name, "bytes": size, "sha256": digest(raw), "git_blob": blob})
    require(cursor == len(stream), "retained product trailing source bytes")
    return rows


def product_sources(repo):
    # Import only after the unchanged baseline and closure have been checked.
    sys.path.insert(0, str(repo / "rust/baseline/tools"))
    import diagnostic_export_receipt as original
    require(Path(original.__file__).resolve() == (repo / "rust/baseline/tools/diagnostic_export_receipt.py").resolve()
            and original.ROOT.resolve() == repo.resolve(), "original diagnostics source provider differs")
    rows = committed_sources(repo, PRODUCT, original.sources())
    return {"product_commit": PRODUCT, "tree": git(repo, "rev-parse", PRODUCT + "^{tree}").decode().strip(),
            "files": len(rows), "sha256": digest(canonical(rows)), "entries": rows}


def source_guard(repo, commit):
    require(re.fullmatch(r"[0-9a-f]{40}", commit or "") is not None, "exact owned image proof commit")
    require(git(repo, "rev-parse", "HEAD").decode().strip() == commit
            and not git(repo, "status", "--porcelain").strip(), "owned image source not clean HEAD")
    require(not git(repo, "ls-files", "--others", "--ignored", "--exclude-standard", "--",
                    "rust/progress/t34_owned_image", "rust/progress/t34_symbols",
                    "rust/progress/t34_htrace", "rust/baseline/tools").strip(), "ignored import source")
    git(repo, "merge-base", "--is-ancestor", BASE, commit)
    require(set(git(repo, "diff", "--name-only", BASE, commit).decode().splitlines()) == set(OWN_FILES),
            "owned image successor changed legacy source")
    files = []
    closure = tuple(HARNESS_FILES) + tuple(SYMBOL_FILES) + OWN_FILES
    require(len(closure) == len(set(closure)), "source closure duplicates")
    for name in closure:
        path = repo / name
        require(path.is_file() and not path.is_symlink(), "source closure missing or linked")
        raw = path.read_bytes()
        expected = git(repo, "show", commit + ":" + name)
        require(raw == expected, "source differs from published Git blob")
        if name not in OWN_FILES:
            require(raw == git(repo, "show", BASE + ":" + name), "legacy source bytes changed")
        files.append(dict(path=name, **file_record(path),
                          git_blob=git(repo, "rev-parse", commit + ":" + name).decode().strip()))
    observed = {p.relative_to(repo).as_posix() for p in (repo / "rust/progress/t34_owned_image").rglob("*")
                if p.is_file()}
    require(observed == {name for name in OWN_FILES if name.startswith("rust/")}, "owned image import closure")
    baseline = source_binding(repo)
    return {"schema": "pianino.t34-owned-image.source.v1", "commit": commit,
            "tree": git(repo, "rev-parse", "HEAD^{tree}").decode().strip(), "base": BASE,
            "files": files, "legacy_baseline": baseline, "legacy_harness": harness_binding(repo),
            "legacy_product_sources": product_sources(repo)}


def plan(folder, *, detached):
    """Bind every selected current-run Event PC to fresh terminal metadata."""
    frames = read(folder / "frames.json")
    index = read(folder / "module-identities/index.json")
    integer(frames["pid"], 1, 0xffffffff, "frame PID")
    require(frames["detached"] is detached and index["detached"] is detached
            and same(frames["pid"], index["pid"]) and frames["nonce"] == index["nonce"]
            and frames["image_sha256"] == index["image_sha256"] == EXE_SHA,
            "same-run frame/module binding")
    require([row["phase"] for row in frames["frames"]] ==
            ["attached", *module_receipt.PHASES, "detach"] and len(index["entries"]) == 12,
            "unchanged twelve checkpoint sequence required")
    parsed = []
    for ordinal, (frame, entry) in enumerate(zip(frames["frames"], index["entries"]), 1):
        require(type(frame["ordinal"]) is int and frame["ordinal"] == ordinal
                and frame["file"] == f'{ordinal:02d}-{frame["phase"]}.raw', "frame name/ordinal")
        expected = f'{frame["ordinal"]:02d}-{frame["phase"]}.json'
        require(entry["file"] == expected and entry["frame_sha256"] == frame["sha256"]
                and entry["phase"] == frame["phase"] and same(entry["ordinal"], frame["ordinal"]),
                "source frame index mismatch")
        side_path = folder / "module-identities" / expected
        require(same(file_record(side_path), {key: entry[key] for key in ("bytes", "sha256")}), "sidecar digest mismatch")
        side = read(side_path)
        require(side["status"] == "complete" and same(side["pid"], frames["pid"])
                and side["nonce"] == frames["nonce"] and side["image_sha256"] == EXE_SHA
                and same(side["frame"], {key: frame[key] for key in ("ordinal", "phase", "file", "bytes", "sha256")}),
                "sidecar source mismatch")
        rows = module_receipt.validate_identity(side["identity"])
        raw = module_receipt.raw_file(folder, frame["file"], 8 << 20)
        require(same(dict(parse_frame(raw, frames["nonce"], ordinal, frame["phase"], frames["pid"]),
                          file=frame["file"]), frame), "raw CDB frame mismatch")
        parsed.append((frame, rows, module_receipt.map_event_records(frame, raw, rows, frames["pid"])))
    terminal = parsed[-1]
    fresh = {row["base"]: row for row in terminal[1]}
    modules, pc_sets, references = {}, {}, []
    for frame, rows, events in parsed:
        source = {row["base"]: row for row in rows}
        for event in events:
            require(event["status"] == "metadata-bound" and event["allocation_context"]["process_id"] == frames["pid"],
                    "Event PC lacks owned mapped identity")
            for item in event["stack"]:
                row = source[item["module_base"]]
                require(row["base"] in fresh and same(row, fresh[row["base"]]),
                        "checkpoint module differs from terminal mapped metadata")
                key = request_id(row)
                modules[key] = row
                pc_sets.setdefault(key, set()).add(item["pc"])
                references.append({"request_id": key, "pc": item["pc"], "phase": frame["phase"],
                    "ordinal": frame["ordinal"], "frame_sha256": frame["sha256"],
                    "handle_slot": event["handle_slot"], "allocation_context": event["allocation_context"]})
    require(0 < len(modules) <= MAX_FILES and 0 < len(references) <= 65536, "owned image request bound")
    wanted = []
    ordered = sorted(modules.values(), key=lambda row: row["base"])
    for module in ordered:
        key = request_id(module)
        wanted.append({"id": key, "base": module["base"], "size": module["size"],
                       "pdb": {k: module["codeview"][k] for k in ("guid", "age", "pdb_name")},
                       "pcs": sorted(pc_sets[key])})
    requests(wanted)
    return {"pid": frames["pid"], "capture_nonce": frames["nonce"], "exe_sha256": EXE_SHA,
            "requests": wanted, "references": references, "modules": ordered,
            "terminal_frame": {key: terminal[0][key] for key in ("ordinal", "phase", "file", "bytes", "sha256")},
            "terminal_sidecar": file_record(folder / "module-identities" / index["entries"][-1]["file"])}


def validate_file(value, module):
    from disk_identity import SCHEMA as FILE_SCHEMA
    require(set(value) == {"schema", "status", "request_id", "module", "file", "file_sha256",
        "mapped_path_nt", "disk_metadata", "section_table_sha256", "correspondence", "read_only",
        "share_write", "share_delete", "handle_inheritable", "same_held_handle_required", "leaf_reparse_refused",
        "all_ancestor_reparse_absence_proven", "full_mapped_image_byte_match", "mapped_backing_file_id_proven",
        "allocation_time_module_generation_proven", "image_file_copied"}, "held file schema")
    require(value["schema"] == FILE_SCHEMA and value["status"] == "observed"
            and value["request_id"] == request_id(module) and same(value["module"], module), "held module record")
    snapshot_valid(value["file"])
    require(re.fullmatch(r"[0-9a-f]{64}", value["file_sha256"]) is not None
            and re.fullmatch(r"[0-9a-f]{64}", value["section_table_sha256"]) is not None
            and value["mapped_path_nt"].casefold() == value["file"]["final_path_nt"].casefold()
            and same(value["disk_metadata"], {key: module[key] for key in
                ("pe", "debug_directory", "codeview", "metadata_sha256", "metadata_bytes")}), "disk metadata correspondence")
    require(value["correspondence"] == "exact-sampled-rva-bytes" and all(value[key] is True for key in
            ("read_only", "same_held_handle_required", "leaf_reparse_refused")) and all(value[key] is False for key in
            ("share_write", "share_delete", "handle_inheritable", "all_ancestor_reparse_absence_proven",
             "full_mapped_image_byte_match", "mapped_backing_file_id_proven",
             "allocation_time_module_generation_proven", "image_file_copied")), "disk correspondence claim scope")


def lifecycle(output, manifest, supervisor, expected):
    require(set(manifest) == {"schema", "proof_commit", "product_commit", "run_id", "run_attempt",
        "pid", "capture_nonce", "exe_sha256", "requests", "references", "worker_pid", "supervisor_pid", "job",
        "resource_samples_complete", "resource_sample_count", "normal_detach", "target_exit_code", "client_exited",
        "phase_timestamps", "source", "capture_refs", "images", "invocation"}, "manifest fields differ")
    for field in ("run_id", "run_attempt", "worker_pid", "supervisor_pid", "pid"):
        integer(manifest[field], 1, (1 << 63) - 1, "manifest identifier " + field)
    require(manifest["worker_pid"] != manifest["supervisor_pid"] and manifest["pid"] not in
            (manifest["worker_pid"], manifest["supervisor_pid"]), "owned process roles overlap")
    require(same(manifest["job"], {"assigned_before_start": True, "kill_on_close": True})
            and manifest["resource_samples_complete"] is True and same(manifest["resource_sample_count"], 50)
            and manifest["normal_detach"] is True and same(manifest["target_exit_code"], 0)
            and manifest["client_exited"] is True, "post-measurement lifecycle preconditions")
    require(same(manifest["invocation"], {"adapter": "module_capture.workload-subclass", "worker_job_added": True,
                                         "zero_instrumentation_influence_claimed": False}), "new instrumentation scope")
    require(set(supervisor) == {"schema", "proof_commit", "product_commit", "run_id", "run_attempt", "source",
        "supervisor_pid", "worker_pid", "assigned_before_start", "kill_on_close", "job_closed", "status", "reason",
        "job_membership_observed", "job_limit_flags_observed", "capture_seconds_limit", "resolve_seconds_limit",
        "zero_instrumentation_influence_claimed", "cache_deleted", "job_assigned_ns", "bootstrap_sent_ns",
        "exit_code", "elapsed_ms"} and supervisor["schema"] == "pianino.t34-owned-image.supervisor.v1",
        "supervisor fields differ")
    integer(supervisor["elapsed_ms"], 0, 1_080_000, "supervisor elapsed bound")
    for field in ("proof_commit", "product_commit", "run_id", "run_attempt", "worker_pid", "supervisor_pid", "source"):
        require(same(supervisor[field], manifest[field]), "supervisor context differs: " + field)
    require(supervisor["status"] == "complete" and supervisor["reason"] is None
            and same(supervisor["exit_code"], 0) and all(supervisor[key] is True for key in
                ("assigned_before_start", "kill_on_close", "job_closed", "cache_deleted", "job_membership_observed"))
            and same(supervisor["job_limit_flags_observed"], 0x2000)
            and supervisor["zero_instrumentation_influence_claimed"] is False,
            "supervised same-process handle lifetime incomplete")
    require(same(supervisor["capture_seconds_limit"], 720) and same(supervisor["resolve_seconds_limit"], 300),
            "external process deadline changed")
    names = ("resources_completed_ns", "terminal_identity_ns", "qd_completed_ns", "target_exit_ns", "resolver_begin_ns")
    times = manifest["phase_timestamps"]
    require(set(times) == set(names), "lifecycle timing fields")
    for value in times.values(): integer(value, 1, (1 << 63) - 1, "lifecycle timestamp")
    for name in ("job_assigned_ns", "bootstrap_sent_ns"):
        integer(supervisor[name], 1, (1 << 63) - 1, "supervisor timestamp")
    require(supervisor["job_assigned_ns"] <= supervisor["bootstrap_sent_ns"] <= times[names[0]]
            and all(times[a] <= times[b] for a, b in zip(names, names[1:])), "actual lifecycle timestamp order")
    raw = module_receipt.raw_file(output, "owned-lifecycle.jsonl", 64 << 10)
    require(0 < len(raw) <= 64 << 10 and raw.endswith(b"\n"), "lifecycle log bound")
    rows = [strict_parse(line) for line in raw.splitlines()]
    require(len(rows) == 5, "lifecycle observation count")
    arm = read(output / "capture/reuse/diagnostic-export/htrace-arm.json")
    details = [
        {"cycle_count": 50, "checkpoints_sha256": digest(canonical(arm["checkpoints"])),
         "cycles_sha256": file_record(output / "capture/reuse/diagnostic-export/cycle-progress.jsonl")["sha256"],
         "last_phase": "after_final_exit", "client_exited": True},
        {"available": True, "terminal_frame": expected["terminal_frame"], "terminal_sidecar": expected["terminal_sidecar"],
         "held_records_sha256": digest(canonical(manifest["images"]))},
        {"debugger_exit": 0, "detached": True},
        {"target_exit_code": 0, "normal_detach": True},
        {"held_count": len(manifest["images"]), "requests_sha256": digest(canonical(manifest["requests"]))},
    ]
    for index, (name, detail, row) in enumerate(zip(names, details, rows), 1):
        require(same(row, {"ordinal": index, "event": name, "monotonic_ns": times[name],
            "worker_pid": manifest["worker_pid"], "supervisor_pid": manifest["supervisor_pid"],
            "target_pid": manifest["pid"], "details": detail}), "recorded lifecycle observation differs")
    debug = output / "capture/reuse/diagnostic-export/debugger"
    require(same(manifest["capture_refs"], {"frames": file_record(debug / "frames.json"),
        "module_index": file_record(debug / "module-identities/index.json"),
        "arm": file_record(debug.parent / "htrace-arm.json"), "capture_result": file_record(output / "capture/result.json"),
        "terminal_frame": expected["terminal_frame"], "terminal_sidecar": expected["terminal_sidecar"],
        "lifecycle": file_record(output / "owned-lifecycle.jsonl")}), "capture file hashes differ")


def verify(output, retained, repo, commit):
    payload = artifact_scope(output)
    capture = module_receipt.verify(output / "capture", retained, repo, commit)
    require(capture["status"] == "complete", "original mapped-module receipt unavailable")
    source = source_guard(repo, commit)
    overall = read(output / "owned-result.json")
    require(set(overall) == {"schema", "status", "held_handles_closed", "cache_deleted", "root_cause_proven",
        "full_T34_accepted", "full_mapped_image_byte_match", "allocation_time_module_generation_proven",
        "zero_instrumentation_influence_claimed", "image_files_saved", "pdb_files_saved", "source", "proof_commit",
        "product_commit", "run_id", "run_attempt", "disk_errors", "disk_images_observed",
        "original_module_readback_status", "lookup", "lookup_status"}
        and overall["schema"] == "pianino.t34-owned-image.capture.v1", "overall fields differ")
    require(same(overall["source"], source) and overall["status"] == "complete", "owned image capture not complete")
    manifest = read(output / "owned-manifest.json")
    expected = plan(output / "capture/reuse/diagnostic-export/debugger", detached=True)
    require(manifest["schema"] == SCHEMA and manifest["proof_commit"] == commit
            and manifest["product_commit"] == PRODUCT, "owned manifest source")
    require(same(manifest["source"], source), "manifest source closure differs")
    for key in ("pid", "capture_nonce", "exe_sha256", "requests", "references"):
        require(same(manifest[key], expected[key]), "owned manifest raw binding: " + key)
    require(len(manifest["images"]) == len(expected["modules"]), "held image count")
    for record, module in zip(manifest["images"], expected["modules"]):
        validate_file(record, module)
    supervisor = read(output / "supervisor.json")
    lifecycle(output, manifest, supervisor, expected)
    require(same(overall["lookup"], file_record(output / "image-symbols.json"))
            and same(overall["disk_errors"], []) and same(overall["disk_images_observed"], len(manifest["images"])),
            "overall disk/lookup receipt differs")
    require(overall["original_module_readback_status"] == "complete", "original mapped status promoted")
    for key in ("proof_commit", "product_commit", "run_id", "run_attempt"):
        require(same(overall[key], manifest[key]), "overall source/run context differs")
    require(all(overall[key] is False for key in ("root_cause_proven", "full_T34_accepted", "full_mapped_image_byte_match",
            "allocation_time_module_generation_proven", "zero_instrumentation_influence_claimed", "image_files_saved", "pdb_files_saved")),
            "overall acceptance/payload claim differs")
    require(overall["held_handles_closed"] is True and overall["cache_deleted"] is True,
            "held images/cache not cleaned")
    from image_resolver import validate_owned_result
    lookup = read(output / "image-symbols.json")
    require(same(overall["lookup_status"], lookup["summary"]["lookup_status"]), "overall symbol status differs")
    abi = read(output / "sdk-abi.json", 64 << 10)
    validate_owned_result(manifest, lookup, abi)
    return {"schema": "pianino.t34-owned-image.readback.v1", "status": "complete",
            "proof_commit": commit, "product_commit": PRODUCT, "source": source,
            "capture": capture, "disk_images": len(manifest["images"]),
            "requests": len(manifest["requests"]), "references": len(manifest["references"]),
            "symbols": lookup, "artifact_scope": payload, "full_mapped_image_byte_match": False,
            "allocation_time_module_generation_proven": False, "root_cause_proven": False,
            "full_T34_accepted": False, "zero_instrumentation_influence_claimed": False}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("retained", type=Path)
    parser.add_argument("repo", type=Path)
    parser.add_argument("commit")
    args = parser.parse_args()
    print(json.dumps(verify(args.output, args.retained, args.repo, args.commit), indent=2))
