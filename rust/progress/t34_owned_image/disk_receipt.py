"""Source and raw-frame binding for the separate same-run image input."""
import argparse
import hashlib
import json
import ntpath
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]
for folder in ("t34_htrace", "t34_symbols"):
    sys.path.insert(0, str(ROOT / "rust/progress" / folder))

from binding import EXE_SHA, PRODUCT, HARNESS_FILES, harness_binding, require, source_binding
from disk_identity import (MAX_FILES, MAX_FILE_BYTES, METADATA_KEYS, FilePe, request_id, same,
                           snapshot_valid, integer, local_path, target_image, validate_correspondence)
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
    "rust/progress/t34_owned_image/observation_receipt.py",
    "rust/progress/t34_owned_image/test_observation_receipt.py",
    "rust/progress/t34_owned_image/system_imagebase.py",
    "rust/progress/t34_owned_image/test_system_imagebase.py",
    "rust/progress/t34_owned_image/owner_thread.py",
    "rust/progress/t34_owned_image/test_owner_thread.py",
    "rust/progress/t34_owned_image/test_owner_integration.py",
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


def artifact_scope(output, *, observations_only=False):
    """The artifact contains reports and original capture, never DLL/PDB payloads."""
    top = {"sdk-abi.json", "worker.stdout.log", "worker.stderr.log", "owned-lifecycle.jsonl",
           "image-observations.jsonl", "owned-result.json", "supervisor.json", "capture", "owner-thread.json"}
    symbols = {"owned-manifest.json", "image-symbols.json"}
    observed = {p.name for p in output.iterdir()}
    require((top <= observed <= top | symbols if observations_only else observed == top | symbols)
            and (output / "capture").is_dir(),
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
    targets = [row for row in terminal[1]
               if ntpath.basename(row["path"]).casefold() == "pianino-neon.exe"]
    require(len(targets) == 1 and targets[0]["status"] == "observed",
            "unique observed owned target absent from terminal module map")
    owned_target = target_image({"path": targets[0]["path"], "sha256": EXE_SHA})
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
            "owned_target_image": owned_target,
            "requests": wanted, "references": references, "modules": ordered,
            "terminal_frame": {key: terminal[0][key] for key in ("ordinal", "phase", "file", "bytes", "sha256")},
            "terminal_sidecar": file_record(folder / "module-identities" / index["entries"][-1]["file"])}


def validate_file(value, module, owned_target_image):
    from disk_identity import SCHEMA as FILE_SCHEMA
    require(set(value) == {"schema", "status", "request_id", "module", "file", "file_sha256", "image_role",
        "mapped_path_nt", "disk_metadata", "section_table_sha256", "correspondence", "imagebase_observation", "read_only",
        "share_write", "share_delete", "handle_inheritable", "same_held_handle_required", "leaf_reparse_refused",
        "all_ancestor_reparse_absence_proven", "full_mapped_image_byte_match", "mapped_backing_file_id_proven",
        "allocation_time_module_generation_proven", "image_file_copied"}, "held file schema")
    require(value["schema"] == FILE_SCHEMA and value["status"] == "observed"
            and value["request_id"] == request_id(module) and same(value["module"], module), "held module record")
    target_image(owned_target_image)
    local_path(module["path"])
    role = "pinned-target-exe" if module["path"].casefold() == owned_target_image["path"].casefold() else "system-dll"
    require(value["image_role"] == role and (role != "pinned-target-exe" or value["file_sha256"] == EXE_SHA),
            "held role or pinned owned target path/hash differs")
    if role == "system-dll":
        parts = ntpath.splitdrive(module["path"])[1].casefold().split("\\")
        # This Windows-hosted proof uses the observed drive:\Windows layout.
        # A similarly named System32 folder below the retained app is not a
        # system scope; the producer additionally checks the native Windows dir.
        require(len(parts) >= 4 and parts[1] == "windows" and parts[2] in ("system32", "winsxs")
                and parts[-1].endswith(".dll") and value["file_sha256"] != EXE_SHA,
                "non-target image is not in a system DLL scope")
    snapshot_valid(value["file"])
    require(re.fullmatch(r"[0-9a-f]{64}", value["file_sha256"]) is not None
            and re.fullmatch(r"[0-9a-f]{64}", value["section_table_sha256"]) is not None
            and value["mapped_path_nt"].casefold() == value["file"]["final_path_nt"].casefold(), "disk file identity digest/path")
    validate_correspondence(value, module)
    require(all(value[key] is True for key in
            ("read_only", "same_held_handle_required", "leaf_reparse_refused")) and all(value[key] is False for key in
            ("share_write", "share_delete", "handle_inheritable", "all_ancestor_reparse_absence_proven",
             "full_mapped_image_byte_match", "mapped_backing_file_id_proven",
             "allocation_time_module_generation_proven", "image_file_copied")), "disk correspondence claim scope")


def validate_target_binding(value, expected):
    target_image(value)
    target_image(expected)
    require(value["path"].casefold() == expected["path"].casefold() and value["sha256"] == expected["sha256"],
            "owned target path differs from full terminal module map")


def replay_target_file(value, retained):
    """Recompute raw and comparison metadata from the exact retained EXE."""
    require(value["image_role"] == "pinned-target-exe", "retained EXE replay used for another role")
    path = retained / "bin/pianino-neon.exe"
    require(path.is_file() and not path.is_symlink() and 64 <= path.stat().st_size <= MAX_FILE_BYTES,
            "retained EXE missing or oversized")
    raw = path.read_bytes()
    require(len(raw) == value["file"]["file_bytes"] and digest(raw) == value["file_sha256"] == EXE_SHA,
            "retained EXE full bytes differ")
    pe = FilePe(lambda offset, count: raw[offset:offset + count], len(raw))
    require(same(pe.metadata(), value["disk_metadata"]) and pe.sections_sha256 == value["section_table_sha256"],
            "retained EXE raw metadata or section table differs")
    validate_correspondence(value, value["module"])
    if value["imagebase_observation"] is not None:
        observation = value["imagebase_observation"]
        require(same(observation["field_rva"], pe.imagebase_rva)
                and same(observation["disk_preferred_base"], pe.preferred_base)
                and observation["disk_bytes_le"] == pe.imagebase_bytes.hex()
                and same(observation["reconstructed_metadata"], pe.imagebase_comparison(value["module"]["base"])),
                "retained EXE ImageBase reconstruction differs")


def lifecycle(output, manifest, supervisor, expected):
    require(set(manifest) == {"schema", "proof_commit", "product_commit", "run_id", "run_attempt",
        "pid", "capture_nonce", "exe_sha256", "requests", "references", "worker_pid", "supervisor_pid", "job",
        "resource_samples_complete", "resource_sample_count", "normal_detach", "target_exit_code", "client_exited",
        "phase_timestamps", "source", "capture_refs", "images", "invocation", "owned_target_image"}, "manifest fields differ")
    target_image(manifest["owned_target_image"])
    require(manifest["owned_target_image"]["sha256"] == manifest["exe_sha256"], "owned target/capture SHA differs")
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


def observed_envelope(output, overall, supervisor, source, expected):
    """Bind post-resource observations even when file admission was refused.

    This does not relax ``lifecycle`` or the full symbol reader. A normal Job
    exit with code 2 remains unavailable; missing cleanup, watchdog termination
    and incomplete original captures cannot become validated observations.
    """
    common = {"schema", "status", "held_handles_closed", "cache_deleted", "root_cause_proven",
        "full_T34_accepted", "full_mapped_image_byte_match", "allocation_time_module_generation_proven",
        "zero_instrumentation_influence_claimed", "image_files_saved", "pdb_files_saved", "source", "proof_commit",
        "product_commit", "run_id", "run_attempt", "disk_errors", "disk_images_observed",
        "original_module_readback_status", "observations", "owner_thread"}
    require(type(overall) is dict and common <= set(overall) <= common | {"lookup", "lookup_status", "error"}
            and overall["schema"] == "pianino.t34-owned-image.capture.v1", "observation overall fields differ")
    require(same(overall["source"], source) and overall["proof_commit"] == source["commit"]
            and overall["product_commit"] == PRODUCT, "observation source context differs")
    require(overall["original_module_readback_status"] == "complete"
            and overall["held_handles_closed"] is True and overall["cache_deleted"] is True,
            "original capture or observed handle/cache cleanup incomplete")
    require(all(overall[key] is False for key in ("root_cause_proven", "full_T34_accepted", "full_mapped_image_byte_match",
            "allocation_time_module_generation_proven", "zero_instrumentation_influence_claimed", "image_files_saved", "pdb_files_saved")),
            "observation acceptance or payload claim differs")
    integer(overall["disk_images_observed"], 0, MAX_FILES, "observed held file count")
    require(type(overall["disk_errors"]) is list and len(overall["disk_errors"]) <= MAX_FILES + 1
            and all(type(value) is str and 0 < len(value) <= 512 for value in overall["disk_errors"]),
            "observed disk error bound")
    has_errors = bool(overall["disk_errors"])
    if has_errors:
        require(set(overall) == common | {"error"} and overall["status"] == "unavailable"
                and overall["error"] == "ValueError: held image metadata unavailable", "original file refusal promoted or replaced")
        expected_exit, expected_status = 2, "unavailable"
    elif overall["status"] == "complete":
        require(set(overall) == common | {"lookup", "lookup_status"}, "complete observation fields differ")
        expected_exit, expected_status = 0, "complete"
    else:
        require(set(overall) == common | {"error"} and overall["status"] == "failed"
                and type(overall["error"]) is str and 0 < len(overall["error"]) <= 1024,
                "post-collection failure fields differ")
        expected_exit, expected_status = 1, "unavailable"
    require(type(supervisor) is dict and set(supervisor) == {"schema", "proof_commit", "product_commit", "run_id", "run_attempt", "source",
        "supervisor_pid", "worker_pid", "assigned_before_start", "kill_on_close", "job_closed", "status", "reason",
        "job_membership_observed", "job_limit_flags_observed", "capture_seconds_limit", "resolve_seconds_limit",
        "zero_instrumentation_influence_claimed", "cache_deleted", "job_assigned_ns", "bootstrap_sent_ns",
        "exit_code", "elapsed_ms"} and supervisor["schema"] == "pianino.t34-owned-image.supervisor.v1",
        "observation supervisor fields differ")
    for key in ("proof_commit", "product_commit", "run_id", "run_attempt", "source"):
        require(same(supervisor[key], overall[key]), "observation supervisor context differs: " + key)
    for key in ("run_id", "run_attempt"):
        integer(overall[key], 1, (1 << 63) - 1, "observation run identifier")
    for key in ("worker_pid", "supervisor_pid"):
        integer(supervisor[key], 1, 0xffffffff, "observation process identifier")
    require(len({supervisor["worker_pid"], supervisor["supervisor_pid"], expected["pid"]}) == 3,
            "observation process roles overlap")
    integer(supervisor["elapsed_ms"], 0, 1_080_000, "observation supervisor elapsed bound")
    require(supervisor["status"] == expected_status and same(supervisor["exit_code"], expected_exit)
            and supervisor["reason"] is None and all(supervisor[key] is True for key in
                ("assigned_before_start", "kill_on_close", "job_closed", "cache_deleted", "job_membership_observed"))
            and same(supervisor["job_limit_flags_observed"], 0x2000)
            and same(supervisor["capture_seconds_limit"], 720) and same(supervisor["resolve_seconds_limit"], 300)
            and supervisor["zero_instrumentation_influence_claimed"] is False, "observation Job lifetime incomplete")
    for name in ("job_assigned_ns", "bootstrap_sent_ns"):
        integer(supervisor[name], 1, (1 << 63) - 1, "observation supervisor timestamp")
    raw = module_receipt.raw_file(output, "owned-lifecycle.jsonl", 64 << 10)
    require(raw.endswith(b"\n"), "observation lifecycle is truncated")
    rows = [strict_parse(line) for line in raw.splitlines()]
    names = ("resources_completed_ns", "terminal_identity_ns", "qd_completed_ns", "target_exit_ns", "resolver_begin_ns")
    require(len(rows) in (4, 5) and (not has_errors or len(rows) == 4)
            and (overall["status"] != "complete" or len(rows) == 5), "observation lifecycle count or resolver boundary")
    times = {}
    for index, (name, row) in enumerate(zip(names, rows), 1):
        require(type(row) is dict and set(row) == {"ordinal", "event", "monotonic_ns", "worker_pid", "supervisor_pid",
            "target_pid", "details"} and same(row["ordinal"], index) and row["event"] == name,
            "observation lifecycle order differs")
        times[name] = integer(row["monotonic_ns"], 1, (1 << 63) - 1, "observation lifecycle timestamp")
        require(same(row["worker_pid"], supervisor["worker_pid"])
                and same(row["supervisor_pid"], supervisor["supervisor_pid"])
                and same(row["target_pid"], expected["pid"]), "observation lifecycle PID differs")
    ordered = [supervisor["job_assigned_ns"], supervisor["bootstrap_sent_ns"], *times.values()]
    require(all(a <= b for a, b in zip(ordered, ordered[1:])), "observation lifecycle clock order")
    arm = read(output / "capture/reuse/diagnostic-export/htrace-arm.json")
    resource = {"cycle_count": 50, "checkpoints_sha256": digest(canonical(arm["checkpoints"])),
        "cycles_sha256": file_record(output / "capture/reuse/diagnostic-export/cycle-progress.jsonl")["sha256"],
        "last_phase": "after_final_exit", "client_exited": True}
    require(same(rows[0]["details"], resource) and same(rows[2]["details"], {"debugger_exit": 0, "detached": True})
            and same(rows[3]["details"], {"target_exit_code": 0, "normal_detach": True}),
            "observation resource, detach or target-exit anchor differs")
    terminal = rows[1]["details"]
    require(type(terminal) is dict and set(terminal) == {"available", "terminal_frame", "terminal_sidecar", "held_records_sha256"}
            and terminal["available"] is (not has_errors)
            and same(terminal["terminal_frame"], expected["terminal_frame"])
            and same(terminal["terminal_sidecar"], expected["terminal_sidecar"])
            and type(terminal["held_records_sha256"]) is str
            and re.fullmatch(r"[0-9a-f]{64}", terminal["held_records_sha256"]), "observation terminal identity anchor differs")
    if len(rows) == 5:
        require(same(rows[4]["details"], {"held_count": overall["disk_images_observed"],
                "requests_sha256": digest(canonical(expected["requests"]))}), "observation resolver anchor differs")
    symbols = {name for name in ("owned-manifest.json", "image-symbols.json") if (output / name).exists()}
    require(not has_errors or not symbols, "file refusal unexpectedly reached manifest or resolver")
    require(len(rows) != 5 or "owned-manifest.json" in symbols, "resolver anchor without manifest")
    require("owned-manifest.json" not in symbols or len(rows) == 5, "manifest before resolver anchor")
    require("image-symbols.json" not in symbols or len(rows) == 5, "symbol output before resolver anchor")
    header = {key: overall[key] for key in ("proof_commit", "product_commit", "run_id", "run_attempt")}
    header.update({key: supervisor[key] for key in ("worker_pid", "supervisor_pid")})
    header.update({key: expected[key] for key in ("pid", "capture_nonce", "exe_sha256", "owned_target_image",
                                                  "terminal_frame", "terminal_sidecar")})
    header.update(source_sha256=digest(canonical(source)), resources_completed_ns=times[names[0]],
                  resource_anchor_sha256=digest(canonical(rows[0])))
    return {"header": header, **{key: times[key] for key in names[1:4]},
            "held_records_sha256": terminal["held_records_sha256"]}, rows


def owner_thread_readback(output, overall, supervisor, source, expected, phases):
    """Join current raw allocation TIDs to one continuously held owner thread."""
    from owner_thread import validate as validate_owner_thread
    path = output / "owner-thread.json"
    require(same(overall["owner_thread"], file_record(path)), "owner thread evidence bytes differ")
    value = read(path, 1 << 20)
    fields = {"schema", "proof_commit", "product_commit", "run_id", "run_attempt", "source_sha256",
              "worker_pid", "supervisor_pid", "target_pid", "exe_sha256", "capture_nonce", "observation"}
    require(type(value) is dict and set(value) == fields and
            value["schema"] == "pianino.t34-owned-image.owner-thread-envelope.v1", "owner thread envelope fields")
    for key in ("proof_commit", "product_commit", "run_id", "run_attempt"):
        require(same(value[key], overall[key]), "owner thread run/source context differs")
    require(value["source_sha256"] == digest(canonical(source)) and
            same(value["target_pid"], expected["pid"]) and value["exe_sha256"] == EXE_SHA and
            value["capture_nonce"] == expected["capture_nonce"], "owner thread captured target/source differs")
    require(all(same(value[key], supervisor[key]) for key in ("worker_pid", "supervisor_pid")),
            "owner thread observer process differs")
    debug = output / "capture/reuse/diagnostic-export/debugger"
    frames = read(debug / "frames.json")
    arm = read(debug.parent / "htrace-arm.json")
    observation = value["observation"]
    measured = validate_owner_thread(observation, pid=expected["pid"], hwnd=arm["process"]["hwnd"],
                                     image_sha256=EXE_SHA, nonce=frames["nonce"], frames=frames["frames"])
    times = {row["event"]: row["monotonic_ns"] for row in phases}
    require(supervisor["job_assigned_ns"] <= observation["initial"]["started"]["monotonic_ns"]
            and times["qd_completed_ns"] <= observation["close"]["started"]["monotonic_ns"]
            and observation["close"]["finished"]["monotonic_ns"] <= times["target_exit_ns"],
            "owner thread lifetime lies outside the actual Job/detach/exit interval")
    tid = observation["initial"]["tid"]
    references = expected["references"]
    owner = [row for row in references if row["allocation_context"]["thread_id"] == tid]
    others = [row for row in references if row["allocation_context"]["thread_id"] != tid]
    # A group names a recorded slot in one snapshot, not an allocation generation.
    groups = {}
    for row in references:
        allocation = row["allocation_context"]
        require(same(allocation["process_id"], expected["pid"]), "allocation process differs from held owner")
        key = (row["ordinal"], row["handle_slot"], allocation["thread_id"])
        if key not in groups:
            groups[key] = {"ordinal": row["ordinal"], "phase": row["phase"],
                "frame_sha256": row["frame_sha256"], "handle_slot": row["handle_slot"],
                "allocation_thread_id": allocation["thread_id"], "owner_gui_thread": allocation["thread_id"] == tid,
                "references": 0}
        groups[key]["references"] += 1
    return {"evidence": file_record(path), "native": measured, "owner_thread_id": tid,
            "references": len(references), "owner_thread_references": len(owner),
            "other_thread_references": len(others), "snapshot_handle_groups": list(groups.values()),
            "owner_thread_generation_held_across_capture": True,
            "other_thread_generations_proven": False, "apartment_measured": False,
            "event_ownership_proven": False, "cache_policy_proven": False,
            "root_cause_proven": False, "full_T34_accepted": False}


def verify_observations(output, retained, repo, commit):
    """A verified refusal journal is useful evidence, never native admission."""
    from observation_receipt import LIMITS, validate_journal
    payload = artifact_scope(output, observations_only=True)
    capture = module_receipt.verify(output / "capture", retained, repo, commit)
    require(capture["status"] == "complete", "original mapped-module receipt unavailable")
    source = source_guard(repo, commit)
    overall, supervisor = read(output / "owned-result.json"), read(output / "supervisor.json")
    expected = plan(output / "capture/reuse/diagnostic-export/debugger", detached=True)
    context, phases = observed_envelope(output, overall, supervisor, source, expected)
    owner = owner_thread_readback(output, overall, supervisor, source, expected, phases)
    path = output / "image-observations.jsonl"
    raw = module_receipt.raw_file(output, path.name, LIMITS["journal_bytes"])
    require(raw.endswith(b"\n") and same(overall["observations"], file_record(path)), "observation journal raw binding differs")
    rows = [strict_parse(line) for line in raw.splitlines()]
    summary = validate_journal(rows, expected, context)
    if len(phases) == 5:
        require(all(row["monotonic_ns"] >= phases[4]["monotonic_ns"] for row in rows
                    if row["event"] == "release" and row["phase"] == "held-cleanup"),
                "held image released before resolver anchor")
    attempts = [row for row in rows if row["event"] == "attempt"]
    errors = ["ValueError: disk and mapped metadata differ" for row in attempts if row["status"] == "refused"]
    if summary["fatal_error"] is not None:
        error = summary["fatal_error"]
        errors.append((error["type"] + ": " + error["message"])[:512])
    require(same(overall["disk_errors"], errors) and same(overall["disk_images_observed"], summary["held"]),
            "original collector errors or held count differ from journal")
    if not errors:
        require(summary["all_image_leases_observed"] is True, "missing file lease without refusal")
    for row in attempts:
        if row["status"] == "held" and row["held_record"]["image_role"] == "pinned-target-exe":
            replay_target_file(row["held_record"], retained)
    return {"schema": "pianino.t34-owned-image.observation-envelope.v1", "status": "verified-observations",
            "proof_commit": commit, "product_commit": PRODUCT, "source": source, "capture": capture,
            "native_status": overall["status"], "worker_exit_code": supervisor["exit_code"],
            "native_error": overall.get("error"), "disk_errors": overall["disk_errors"],
            "observation_journal": file_record(path), "observations": summary,
            "owner_thread": owner,
            "lifecycle": {"file": file_record(output / "owned-lifecycle.jsonl"), "events": phases},
            "artifact_scope": payload, "fragment_hash_byte_replay_proven": False,
            "native_symbol_result_proven": False, "native_identity_enforcement_proven": False,
            "full_mapped_image_byte_match": False, "allocation_time_module_generation_proven": False,
            "root_cause_proven": False, "full_T34_accepted": False,
            "zero_instrumentation_influence_claimed": False}


def verify(output, retained, repo, commit):
    observation = verify_observations(output, retained, repo, commit)
    payload = artifact_scope(output)
    capture, source = observation["capture"], observation["source"]
    overall = read(output / "owned-result.json")
    require(set(overall) == {"schema", "status", "held_handles_closed", "cache_deleted", "root_cause_proven",
        "full_T34_accepted", "full_mapped_image_byte_match", "allocation_time_module_generation_proven",
        "zero_instrumentation_influence_claimed", "image_files_saved", "pdb_files_saved", "source", "proof_commit",
        "product_commit", "run_id", "run_attempt", "disk_errors", "disk_images_observed",
        "original_module_readback_status", "lookup", "lookup_status", "observations", "owner_thread"}
        and overall["schema"] == "pianino.t34-owned-image.capture.v1", "overall fields differ")
    require(same(overall["source"], source) and overall["status"] == "complete", "owned image capture not complete")
    manifest = read(output / "owned-manifest.json")
    expected = plan(output / "capture/reuse/diagnostic-export/debugger", detached=True)
    require(manifest["schema"] == SCHEMA and manifest["proof_commit"] == commit
            and manifest["product_commit"] == PRODUCT, "owned manifest source")
    require(same(manifest["source"], source), "manifest source closure differs")
    for key in ("pid", "capture_nonce", "exe_sha256", "requests", "references"):
        require(same(manifest[key], expected[key]), "owned manifest raw binding: " + key)
    validate_target_binding(manifest["owned_target_image"], expected["owned_target_image"])
    require(len(manifest["images"]) == len(expected["modules"]), "held image count")
    for record, module in zip(manifest["images"], expected["modules"]):
        validate_file(record, module, manifest["owned_target_image"])
        if record["image_role"] == "pinned-target-exe":
            replay_target_file(record, retained)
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
            "symbols": lookup, "artifact_scope": payload, "observations": observation["observations"],
            "owner_thread": observation["owner_thread"],
            "observation_journal": observation["observation_journal"], "full_mapped_image_byte_match": False,
            "allocation_time_module_generation_proven": False, "root_cause_proven": False,
            "full_T34_accepted": False, "zero_instrumentation_influence_claimed": False}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("retained", type=Path)
    parser.add_argument("repo", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--observations-only", action="store_true",
                        help="Verify the observation journal while preserving any native refusal")
    parser.add_argument("--receipt", type=Path, help="Create this JSON only after verification succeeds")
    args = parser.parse_args()
    value = (verify_observations if args.observations_only else verify)(args.output, args.retained, args.repo, args.commit)
    if args.receipt is not None:
        write(args.receipt, value)
    else:
        print(json.dumps(value, indent=2))
