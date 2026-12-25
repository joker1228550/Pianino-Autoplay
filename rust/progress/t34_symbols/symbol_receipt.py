"""Strict retained-capture input and matching-PDB lookup receipts, with no native execution.

A PDB identity and a returned label do not alone establish a function's extent,
an allocation-time module generation, object ownership, or T34 acceptance.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import stat
import subprocess
import sys
import uuid

ROOT = Path(__file__).resolve().parents[3]
SERVER = "https://msdl.microsoft.com/download/symbols"
MAX_MODULES, MAX_PCS, MAX_REFERENCES = 64, 4096, 65536
MAX_SECONDS, MAX_CACHE_BYTES, MAX_CACHE_FILES = 300, 256 << 20, 1024
MAX_PDB_BYTES, MAX_OUTPUT_BYTES = 128 << 20, 8 << 20
PIN_FILE = "rust/progress/t34_symbols/input.json"
FILES = (".github/workflows/pianino-t34-symbol-lookup.yml", PIN_FILE,
         "rust/progress/t34_symbols/symbol_receipt.py", "rust/progress/t34_symbols/resolve.py",
         "rust/progress/t34_symbols/test_symbols.py")
IMPORTS = ("rust/progress/t34_symbols", "rust/progress/t34_htrace", "rust/baseline/tools")
SHA = re.compile(r"[0-9a-f]{64}")
COMMIT = re.compile(r"[0-9a-f]{40}")
PDB = re.compile(r"[A-Za-z0-9_.-]{1,180}\.pdb", re.IGNORECASE)
REASONS = {"platform-unavailable", "sdk-unavailable", "session-unavailable", "file-unavailable",
           "file-index-unavailable", "file-index-mismatch", "file-format-unavailable", "file-outside-cache",
           "file-size-bound", "module-load-unavailable", "module-info-unavailable", "module-identity-mismatch",
           "symbol-type-unavailable", "unmatched-symbols", "symbol-unavailable", "symbol-invalid",
           "export-or-virtual-symbol", "cache-bound", "time-bound", "child-unavailable", "cleanup-unavailable"}


def need(ok, message):
    if not ok:
        raise ValueError(message)


class Unavailable(Exception):
    def __init__(self, reason, error=0):
        need(reason in REASONS and type(error) is int and 0 <= error <= 0xffffffff,
             "Invalid unavailable reason or Win32 error")
        self.reason, self.error = reason, error
        super().__init__(reason)


def integer(value, low, high):
    return type(value) is int and low <= value <= high


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode()


def digest(raw):
    return sha256(raw).hexdigest()


def parse(raw):
    def pairs(items):
        result = {}
        for key, value in items:
            need(key not in result, "Duplicate JSON member")
            result[key] = value
        return result
    return json.loads(raw, object_pairs_hook=pairs,
                      parse_constant=lambda _: need(False, "Nonfinite JSON value"))


def record(path, limit=1 << 30):
    info = path.lstat()
    need(stat.S_ISREG(info.st_mode) and not getattr(info, "st_file_attributes", 0) & 0x400
         and info.st_size <= limit, "Nonordinary or oversized retained file")
    h, count = sha256(), 0
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1 << 20), b""):
            count += len(chunk)
            need(count <= limit, "Retained file grew beyond bound")
            h.update(chunk)
    need(count == info.st_size, "Retained file length changed")
    return dict(bytes=count, sha256=h.hexdigest())


def read(path, limit=MAX_OUTPUT_BYTES):
    before = record(path, limit)
    raw = path.read_bytes()
    need(before == dict(bytes=len(raw), sha256=digest(raw)), "Retained file changed during read")
    return parse(raw)


def write(path, value):
    raw = json.dumps(value, ensure_ascii=False, indent=2, allow_nan=False).encode() + b"\n"
    need(len(raw) <= MAX_OUTPUT_BYTES, "Lookup receipt exceeds byte bound")
    with path.open("xb") as output:
        output.write(raw)


def identity(value):
    return (type(value) is dict and set(value) == {"guid", "age", "pdb_name"}
            and type(value["guid"]) is str
            and re.fullmatch(r"[0-9A-F]{8}(-[0-9A-F]{4}){3}-[0-9A-F]{12}", value["guid"]) is not None
            and uuid.UUID(value["guid"]).int != 0 and integer(value["age"], 1, 0xffffffff)
            and type(value["pdb_name"]) is str and PDB.fullmatch(value["pdb_name"]) is not None
            and ".." not in value["pdb_name"])


def request_id(row):
    return digest(canonical({k: row[k] for k in ("base", "size", "pdb")}))


def requests(rows):
    need(type(rows) is list and 0 < len(rows) <= MAX_MODULES, "No bounded exact RSDS requests")
    seen, count = set(), 0
    for row in rows:
        need(type(row) is dict and set(row) == {"id", "base", "size", "pdb", "pcs"}
             and integer(row["base"], 1, (1 << 64) - 1) and integer(row["size"], 1, 0xffffffff)
             and row["base"] + row["size"] <= 1 << 64 and identity(row["pdb"]), "Invalid mapped PDB request")
        need(row["id"] == request_id(row) and row["id"] not in seen, "Duplicate or changed request identity")
        seen.add(row["id"])
        pcs = row["pcs"]
        need(type(pcs) is list and 0 < len(pcs) <= MAX_PCS
             and all(integer(pc, row["base"], row["base"] + row["size"] - 1) for pc in pcs)
             and pcs == sorted(set(pcs)), "PC outside captured module or duplicate PC")
        count += len(pcs)
    need(count <= MAX_PCS, "Total PC bound exceeded")
    return rows


def unavailable(reason, error=0, **fields):
    value = Unavailable(reason, error)
    return dict(status="unavailable", reason=value.reason, win32_error=value.error, **fields)


def image_basename(value):
    """Retain only a bounded image basename, including an observed empty name."""
    if not value:
        return ""
    name = PureWindowsPath(value).name
    if (not 0 < len(name) <= 255 or name in (".", "..") or not name.isprintable()
            or any(char in name for char in "\\/:")):
        return None
    return name


def rejection_observation(request, file, module, image_names, raw_flags):
    """Validate rejected observations without accepting any module or PC."""
    need(type(file) is dict and set(file) == {"guid", "age", "sha256", "bytes", "format"}
         and identity(dict(guid=file["guid"], age=file["age"], pdb_name=request["pdb"]["pdb_name"]))
         and file["guid"] == request["pdb"]["guid"] and file["age"] == request["pdb"]["age"]
         and file["format"] == "MSF7" and integer(file["bytes"], 32, MAX_PDB_BYTES)
         and type(file["sha256"]) is str and SHA.fullmatch(file["sha256"]), "Rejected file-index observation differs")
    need(type(module) is dict and set(module) == {"base", "size", "guid", "age", "sym_type",
         "pdb_unmatched", "dbg_unmatched", "pdb_sha256"}
         and integer(module["base"], 0, (1 << 64) - 1) and integer(module["size"], 0, 0xffffffff)
         and integer(module["age"], 0, 0xffffffff) and type(module["sym_type"]) is int and module["sym_type"] == 3
         and type(module["guid"]) is str
         and re.fullmatch(r"[0-9A-F]{8}(-[0-9A-F]{4}){3}-[0-9A-F]{12}", module["guid"]) is not None
         and type(module["pdb_unmatched"]) is bool and type(module["dbg_unmatched"]) is bool
         and type(module["pdb_sha256"]) is str and SHA.fullmatch(module["pdb_sha256"]),
         "Rejected loaded-module observation differs")
    need(type(raw_flags) is dict and set(raw_flags) == {"pdb_unmatched", "dbg_unmatched"}
         and all(integer(raw_flags[key], -(1 << 31), (1 << 31) - 1)
                 and bool(raw_flags[key]) == module[key] for key in raw_flags), "Rejected raw BOOL observation differs")
    need(module["pdb_unmatched"] or module["dbg_unmatched"], "Unmatched rejection lacks an observed unmatched flag")
    need(type(image_names) is dict and set(image_names) == {"module", "image", "loaded_image", "loaded_pdb"}
         and all(name is None or (type(name) is str and image_basename(name) == name) for name in image_names.values()),
         "Rejected image fields must be basename-only")
    subtype = "+".join(name for name, key in (("PdbUnmatched", "pdb_unmatched"), ("DbgUnmatched", "dbg_unmatched"))
                       if module[key])
    return dict(schema="pianino.t34-symbol-rejection-observation.v1", file_index=file, loaded_module=module,
                image_names=image_names, raw_bool_flags=raw_flags, unmatched_subtype=subtype,
                loaded_comparisons=dict(guid=module["guid"] == request["pdb"]["guid"],
                    age=module["age"] == request["pdb"]["age"], base=module["base"] == request["base"],
                    size=module["size"] == request["size"], pdb_sha256=module["pdb_sha256"] == file["sha256"]),
                accepted=False, symbol_lookup_performed=False, ownership_proven=False)


def accept_module(request, index, loaded):
    """Reject identity/type differences before performing any address lookup."""
    if (type(index["guid"]) is not str or not integer(index["age"], 1, 0xffffffff)
            or type(index["sha256"]) is not str or SHA.fullmatch(index["sha256"]) is None
            or index["guid"] != request["pdb"]["guid"] or index["age"] != request["pdb"]["age"]):
        raise Unavailable("file-index-mismatch")
    if type(loaded["sym_type"]) is not int or loaded["sym_type"] != 3:
        raise Unavailable("symbol-type-unavailable")
    if loaded["pdb_unmatched"] is not False or loaded["dbg_unmatched"] is not False:
        raise Unavailable("unmatched-symbols")
    if (not integer(loaded["base"], 1, (1 << 64) - 1) or not integer(loaded["size"], 1, 0xffffffff)
            or not integer(loaded["age"], 1, 0xffffffff) or type(loaded["guid"]) is not str
            or loaded["base"] != request["base"] or loaded["size"] != request["size"]
            or loaded["guid"] != request["pdb"]["guid"] or loaded["age"] != request["pdb"]["age"]
            or loaded["pdb_sha256"] != index["sha256"]):
        raise Unavailable("module-identity-mismatch")
    return dict(file=index, module=loaded)


def accept_symbol(request, pc, value):
    fields = {"name", "address", "mod_base", "size", "tag", "flags", "displacement"}
    if (not integer(pc, request["base"], request["base"] + request["size"] - 1)
            or type(value) is not dict or set(value) != fields
            or type(value["name"]) is not str or not 0 < len(value["name"]) <= 512
            or not value["name"].isprintable()
            or not integer(value["address"], request["base"], pc)
            or not integer(value["mod_base"], 1, (1 << 64) - 1) or value["mod_base"] != request["base"]
            or not integer(value["displacement"], 0, request["size"] - 1)
            or value["address"] + value["displacement"] != pc
            or not all(integer(value[key], 0, 0xffffffff) for key in ("size", "tag", "flags"))):
        raise Unavailable("symbol-invalid")
    if value["flags"] & (0x200 | 0x400 | 0x1000):  # EXPORT, FORWARDER, VIRTUAL
        raise Unavailable("export-or-virtual-symbol")
    # Public labels with Size=0 or another tag remain only a matching-PDB lookup.
    extent = (value["tag"] == 5 and value["size"] > 0
              and value["address"] + value["size"] <= request["base"] + request["size"]
              and value["displacement"] < value["size"])
    return dict(status="matching-PDB-symbol", pc=pc, rva=pc - request["base"], **value,
                extent_proven=extent, function_causality_proven=False, ownership_proven=False)


def collect(metadata, debugger):
    """Use only actual Event PCs and their same-checkpoint mapped RSDS identities."""
    need(metadata["status"] == "complete" and metadata["allocation_time_module_generation_proven"] is False,
         "New complete capture metadata is required")
    index = read(debugger / "module-identities/index.json")
    need(len(index["entries"]) == len(metadata["phases"]), "Metadata phase count differs")
    grouped, refs = {}, []
    for phase, entry in zip(metadata["phases"], index["entries"], strict=True):
        need(phase["phase"] == entry["phase"], "Metadata phase differs")
        need(integer(entry["ordinal"], 0, 99) and re.fullmatch(r"[a-z0-9_]+", entry["phase"])
             and entry["file"] == f'{entry["ordinal"]:02d}-{entry["phase"]}.json', "Module sidecar path differs")
        path = debugger / "module-identities" / entry["file"]
        need(record(path) == {"bytes": entry["bytes"], "sha256": entry["sha256"]}, "Module sidecar bytes changed")
        sidecar = read(path)
        modules = sidecar["identity"]["modules"]
        for event_no, event in enumerate(phase["event_records"]):
            for stack_no, frame in enumerate(event["stack"]):
                ref = dict(ordinal=entry["ordinal"], phase=phase["phase"], event=event_no,
                           stack=stack_no, pc=frame["pc"], status="unavailable")
                if frame["status"] == "metadata-bound":
                    matches = [m for m in modules if m["base"] == frame["module_base"]
                               and m["base"] <= frame["pc"] < m["base"] + m["size"]]
                    need(len(matches) == 1 and matches[0]["status"] == "observed", "Same-checkpoint module missing")
                    module = matches[0]
                    need(module["codeview"]["status"] == "rsds"
                         and {k: module["codeview"][k] for k in ("guid", "age", "pdb_name")} == frame["pdb"]
                         and frame["rva"] == frame["pc"] - module["base"], "Same-checkpoint RSDS binding differs")
                    request = dict(base=module["base"], size=module["size"], pdb=frame["pdb"])
                    key = request_id(request)
                    grouped.setdefault(key, dict(id=key, **request, pcs=set()))["pcs"].add(frame["pc"])
                    ref.update(status="requested", request_id=key,
                               module=PureWindowsPath(module["path"]).name)
                else:
                    ref["reason"] = "no-exact-checkpoint-RSDS"
                refs.append(ref)
    need(0 < len(refs) <= MAX_REFERENCES, "Actual Event PC reference bound")
    rows = [dict(row, pcs=sorted(row["pcs"])) for _, row in sorted(grouped.items())]
    return dict(schema="pianino.t34-symbol-requests.v1", requests=requests(rows), references=refs,
                allocation_time_module_generation_proven=False, ownership_proven=False,
                root_cause_proven=False, full_T34_accepted=False)


def validate_lookup(wanted, value):
    rows = requests(wanted["requests"])
    need(set(value) == {"schema", "requests_sha256", "server", "invade_process", "load_anything", "app_executed",
                        "cache_deleted", "limits", "engine", "monitor", "modules"}
         and value["schema"] == "pianino.t34-symbol-lookup.v2" and value["requests_sha256"] == digest(canonical(wanted))
         and value["server"] == SERVER and value["invade_process"] is False
         and value["load_anything"] is False and value["app_executed"] is False
         and value["cache_deleted"] is True, "Lookup source, options or cleanup differs")
    need(value["limits"] == dict(seconds=MAX_SECONDS, cache_bytes=MAX_CACHE_BYTES,
                                  cache_files=MAX_CACHE_FILES, pdb_bytes=MAX_PDB_BYTES)
         and all(type(v) is int for v in value["limits"].values()), "Lookup limits differ")
    engine = value["engine"]
    if engine["status"] == "unavailable":
        need(set(engine) == {"status", "reason", "win32_error"}, "Unavailable engine schema differs")
        Unavailable(engine["reason"], engine["win32_error"])
        need(all(row["status"] == "unavailable" for row in value["modules"]), "Unavailable engine invented symbols")
    else:
        need(set(engine) == {"status", "sdk", "abi", "options", "session_cleanup", "single_thread"}
             and engine["status"] == "completed" and engine["session_cleanup"] is True
             and engine["single_thread"] is True and type(engine["options"]) is int
             and engine["options"] == 0xE1600, "DbgHelp session/options differ")
        need(engine["abi"] == dict(guid=16, file_index=1608, module_info=3264, symbol_info=88,
                                    symbol_name=84, module_guid=3204, module_age=3220)
             and all(type(v) is int for v in engine["abi"].values()), "Windows ABI receipt differs")
        need(set(engine["sdk"]) == {"dbghelp.dll", "symsrv.dll"}, "Exact SDK pair missing")
        for file in engine["sdk"].values():
            need(set(file) == {"bytes", "sha256"} and integer(file["bytes"], 1, 32 << 20)
                 and type(file["sha256"]) is str and SHA.fullmatch(file["sha256"]) is not None,
                 "SDK file hash/size differs")
    monitor = value["monitor"]
    need(set(monitor) == {"reason", "exit_code", "elapsed_ms", "cache_peak_observed"}
         and (monitor["reason"] is None or monitor["reason"] in REASONS)
         and integer(monitor["exit_code"], -(1 << 31), 0xffffffff)
         and integer(monitor["elapsed_ms"], 0, (MAX_SECONDS + 15) * 1000)
         and set(monitor["cache_peak_observed"]) == {"bytes", "files"}
         and integer(monitor["cache_peak_observed"]["bytes"], 0, MAX_CACHE_BYTES)
         and integer(monitor["cache_peak_observed"]["files"], 0, MAX_CACHE_FILES), "Child supervisor receipt differs")
    need((monitor["reason"] is None and monitor["exit_code"] == 0)
         or (monitor["reason"] is not None and engine["status"] == "unavailable"), "Interrupted child invented completion")
    if monitor["reason"] is not None:
        need(engine == unavailable(monitor["reason"]), "Supervisor/engine unavailable reason differs")
    if engine["status"] == "unavailable":
        need(value["modules"] == [dict(id=row["id"], **engine) for row in rows],
             "Unavailable session/module reasons differ")
    need(len(value["modules"]) == len(rows), "Missing or extra module lookup")
    matched = extent = available_modules = 0
    rejected = 0
    subtypes = {}
    for request, result in zip(rows, value["modules"], strict=True):
        need(result["id"] == request["id"], "Lookup module identity differs")
        if result["status"] == "unavailable":
            expected = {"id", "status", "reason", "win32_error"}
            if result["reason"] == "unmatched-symbols":
                expected.add("observation")
            need(set(result) == expected, "Unavailable module invented symbols or omitted rejection observation")
            Unavailable(result["reason"], result["win32_error"])
            if result["reason"] == "unmatched-symbols":
                observed = result["observation"]
                need(type(observed) is dict and set(observed) == {"schema", "file_index", "loaded_module",
                     "image_names", "raw_bool_flags", "unmatched_subtype", "loaded_comparisons", "accepted",
                     "symbol_lookup_performed", "ownership_proven"}, "Rejected observation fields differ")
                rebuilt = rejection_observation(request, observed["file_index"], observed["loaded_module"],
                                                 observed["image_names"], observed["raw_bool_flags"])
                need(canonical(observed) == canonical(rebuilt), "Rejected observation/derived classification drift")
                rejected += 1
                subtype = observed["unmatched_subtype"]
                subtypes[subtype] = subtypes.get(subtype, 0) + 1
            continue
        need(set(result) == {"id", "status", "file", "module", "symbols"}
             and result["status"] == "matching-PDB", "Unexpected module lookup status")
        file, module = result["file"], result["module"]
        need(set(file) == {"guid", "age", "sha256", "bytes", "format"} and file["format"] == "MSF7"
             and SHA.fullmatch(file["sha256"]) is not None and integer(file["bytes"], 32, MAX_PDB_BYTES),
             "PDB file receipt differs")
        need(set(module) == {"base", "size", "guid", "age", "sym_type", "pdb_unmatched", "dbg_unmatched", "pdb_sha256"}
             and module["pdb_unmatched"] is False and module["dbg_unmatched"] is False,
             "Loaded PDB module receipt differs")
        accept_module(request, file, module)
        available_modules += 1
        need(len(result["symbols"]) == len(request["pcs"]), "Missing or extra PC lookup")
        for pc, symbol in zip(request["pcs"], result["symbols"], strict=True):
            need(symbol["pc"] == pc, "PC order/identity differs")
            if symbol["status"] == "unavailable":
                need(set(symbol) == {"pc", "status", "reason", "win32_error"}, "Unavailable PC invented symbol")
                Unavailable(symbol["reason"], symbol["win32_error"])
            else:
                raw = {k: symbol[k] for k in ("name", "address", "mod_base", "size", "tag", "flags", "displacement")}
                need(symbol == accept_symbol(request, pc, raw), "Symbol range or classification differs")
                matched += 1
                extent += int(symbol["extent_proven"])
    count = sum(len(r["pcs"]) for r in rows)
    unavailable_refs = sum(r["status"] != "requested" for r in wanted["references"])
    status = "complete" if matched == count and unavailable_refs == 0 else "partial" if matched else "unavailable"
    return dict(lookup_status=status, matching_pdb_modules=available_modules, requested_modules=len(rows), requested_pcs=count,
                matching_pdb_symbols=matched, unavailable_pcs=count - matched, function_extents_proven=extent,
                rejected_module_observations=rejected, unmatched_subtypes=subtypes,
                actual_event_pc_references=len(wanted["references"]),
                metadata_unavailable_references=unavailable_refs,
                allocation_time_module_generation_proven=False, function_causality_proven=False,
                ownership_proven=False, root_cause_proven=False, full_T34_accepted=False,
                strict_gate_unchanged=True, diagnostic_only=True)


def git(root, *args):
    return subprocess.run(["git", "-C", str(root), *args], check=True,
                          capture_output=True, timeout=30).stdout


def pins(value):
    need(set(value) == {"schema", "repository", "capture"}
         and value["schema"] == "pianino.t34-symbol-input.v1"
         and value["repository"] == "joker1228550/Pianino-Autoplay", "Symbol input schema differs")
    item = value["capture"]
    need(type(item) is dict and set(item) == {"commit", "tree", "run_id", "run_attempt", "native_job_id",
        "workflow_path", "artifact_id", "artifact_name", "artifact_bytes", "artifact_sha256"},
        "Complete exact capture pins required")
    need(COMMIT.fullmatch(item["commit"]) is not None and COMMIT.fullmatch(item["tree"]) is not None
         and item["workflow_path"] == ".github/workflows/pianino-t34-module-identity.yml"
         and type(item["run_attempt"]) is int and item["run_attempt"] == 1, "Capture source/workflow differs")
    for key in ("run_id", "native_job_id", "artifact_id"):
        need(integer(item[key], 1, (1 << 53) - 1), "Missing capture numeric pin")
    need(integer(item["artifact_bytes"], 1, 256 << 20)
         and SHA.fullmatch(item["artifact_sha256"]) is not None
         and item["artifact_name"] == f't34-module-identity-{item["run_id"]}-1', "Capture artifact pin differs")
    return value


def source_binding(root, pin, proof_commit):
    capture = pin["capture"]
    need(COMMIT.fullmatch(proof_commit) is not None
         and git(root, "rev-parse", "HEAD").decode().strip() == proof_commit, "Resolver proof HEAD differs")
    need(not git(root, "diff", "HEAD", "--name-only").strip(), "Dirty tracked source/index")
    need(not git(root, "ls-files", "--others", "--exclude-standard").strip(), "Untracked source/import input")
    need(not git(root, "ls-files", "--others", "--ignored", "--exclude-standard", "--", *IMPORTS).strip(),
         "Ignored import shadow")
    need(git(root, "rev-parse", capture["commit"] + "^{tree}").decode().strip() == capture["tree"],
         "Capture source tree differs")
    git(root, "merge-base", "--is-ancestor", capture["commit"], proof_commit)
    need(set(git(root, "diff", "--name-only", capture["commit"], proof_commit).decode().splitlines()) == set(FILES),
         "Resolver changes capture/product source or unexpected files")
    files = []
    for name in FILES:
        raw = git(root, "show", proof_commit + ":" + name)
        need(record(root / name) == dict(bytes=len(raw), sha256=digest(raw)), "Resolver file differs from Git")
        files.append(dict(file=name, bytes=len(raw), sha256=digest(raw),
                          git_blob=git(root, "rev-parse", proof_commit + ":" + name).decode().strip()))
    return dict(capture_commit=capture["commit"], capture_tree=capture["tree"], proof_commit=proof_commit,
                proof_tree=git(root, "rev-parse", "HEAD^{tree}").decode().strip(), clean_inputs=True, files=files)


def producer(value, pin):
    expected = pin["capture"]
    need(set(value) == {"schema", "repository", "run", "jobs", "artifact"}
         and value["schema"] == "pianino.t34-symbol-producer.v1"
         and value["repository"] == pin["repository"], "Producer API schema differs")
    need(type(value["run"]["id"]) is int and type(value["run"]["run_attempt"]) is int
         and value["run"] == dict(id=expected["run_id"], run_attempt=1, head_sha=expected["commit"],
        tree_id=expected["tree"], status="completed", conclusion="success", path=expected["workflow_path"],
        repository=pin["repository"], head_repository=pin["repository"]), "Capture workflow not exact completed success")
    jobs = value["jobs"]
    need(type(jobs) is list and 3 <= len(jobs) <= 10
         and all(set(j) == {"id", "name", "status", "conclusion"} and integer(j["id"], 1, (1 << 53) - 1)
                 and j["status"] == "completed" and j["conclusion"] == "success" for j in jobs)
         and len({j["id"] for j in jobs}) == len(jobs),
         "Capture controls/native/readback incomplete or failed")
    native = [j for j in jobs if j["name"] == "native"]
    reader = [j for j in jobs if j["name"] == "readback"]
    need(len(native) == len(reader) == 1 and native[0]["id"] == expected["native_job_id"],
         "Exact capture native/readback job missing or duplicated")
    artifact = value["artifact"]
    need(type(artifact["id"]) is type(artifact["size_in_bytes"]) is type(artifact["workflow_run"]["id"]) is int
         and artifact["id"] == expected["artifact_id"] and artifact["name"] == expected["artifact_name"]
         and artifact["size_in_bytes"] == expected["artifact_bytes"]
         and artifact["digest"] == "sha256:" + expected["artifact_sha256"] and artifact["expired"] is False
         and artifact["workflow_run"]["id"] == expected["run_id"]
         and artifact["workflow_run"]["head_sha"] == expected["commit"], "Exact capture archive API differs")


def capture_modules(root):
    sys.path.insert(0, str(root / "rust/progress/t34_htrace"))
    import module_receipt
    import prepare
    return module_receipt, prepare


def derive(root, work, pin, proof_commit):
    closure = source_binding(root, pin, proof_commit)
    api = read(work / "producer-api.json")
    producer(api, pin)
    archive = record(work / "source-artifact.zip", 256 << 20)
    need(archive == dict(bytes=pin["capture"]["artifact_bytes"], sha256=pin["capture"]["artifact_sha256"]),
         "Capture archive changed")
    reader, _ = capture_modules(root)
    capture = work / "capture-archive/capture"
    result = reader.verify(capture, work / "retained", root, pin["capture"]["commit"])
    need(result["status"] == "complete", "Actual module metadata readback incomplete")
    wanted = collect(result["module_metadata"], capture / "reuse/diagnostic-export/debugger")
    binding = dict(schema="pianino.t34-symbol-source.v1", source=closure, capture=pin["capture"],
                   archive=archive, producer_api=record(work / "producer-api.json"),
                   metadata_readback_canonical_sha256=digest(canonical(result)),
                   capture_result=record(capture / "result.json"),
                   module_index=record(capture / "reuse/diagnostic-export/debugger/module-identities/index.json"),
                   product_commit=result["product_commit"], strict_gate_unchanged=True,
                   root_cause_proven=False, full_T34_accepted=False)
    wanted["source_binding_sha256"] = digest(canonical(binding))
    need(source_binding(root, pin, proof_commit) == closure and record(work / "source-artifact.zip") == archive,
         "Source/capture input changed during readback")
    return binding, wanted


def prepare_input(root, work, output, pin, proof_commit):
    source_binding(root, pin, proof_commit)
    api = read(work / "producer-api.json")
    producer(api, pin)
    write(work / "artifact-api.json", api["artifact"])
    tool = root / "rust/progress/studio-3187-20261220-n/readback/extract_action_artifact.py"
    subprocess.run([sys.executable, "-B", str(tool), "--zip", str(work / "source-artifact.zip"),
        "--metadata", str(work / "artifact-api.json"), "--output", str(work / "capture-archive"),
        "--receipt", str(work / "archive-receipt.json"), "--commit", pin["capture"]["commit"]],
        check=True, timeout=120, stdout=subprocess.DEVNULL)
    _, old_prepare = capture_modules(root)
    old_prepare.extract(work / "capture-archive/input/retained.zip", work / "retained")
    binding, wanted = derive(root, work, pin, proof_commit)
    need(not output.exists(), "Fresh proof output required")
    output.mkdir()
    write(output / "input-binding.json", binding)
    write(output / "requests.json", wanted)
    write(output / "producer-api.json", api)
    print(json.dumps(dict(input_verified=True, modules=len(wanted["requests"]),
                         pcs=sum(len(r["pcs"]) for r in wanted["requests"]))))


def verify_output(root, work, output, pin, proof_commit):
    binding, wanted = derive(root, work, pin, proof_commit)
    need(read(output / "input-binding.json") == binding and read(output / "requests.json") == wanted
         and read(output / "producer-api.json") == read(work / "producer-api.json"), "Lookup input evidence drift")
    lookup = read(output / "lookup.json")
    summary = validate_lookup(wanted, lookup)
    result = dict(schema="pianino.t34-symbol-readback.v2", input_and_lookup_verified=True,
                  capture_commit=pin["capture"]["commit"], proof_commit=proof_commit,
                  product_commit=binding["product_commit"], **summary,
                  scope="Matching-PDB symbol lookup; a nearest label is not automatically a calling function.",
                  no_target_execution=True, cache_deleted=lookup["cache_deleted"],
                  files={name: record(output / name) for name in
                         ("input-binding.json", "requests.json", "producer-api.json", "lookup.json")})
    if (output / "result.json").exists():
        need(read(output / "result.json") == result, "Final lookup aggregate drift")
    else:
        write(output / "result.json", result)
    need({p.name for p in output.iterdir()} == {"input-binding.json", "requests.json", "producer-api.json",
                                              "lookup.json", "result.json"}, "Unexpected published payload")
    print(json.dumps(dict(input_and_lookup_verified=True, **summary)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("preflight", "prepare", "verify"))
    parser.add_argument("--proof-commit", required=True)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    pin = pins(read(ROOT / PIN_FILE))
    if args.mode == "preflight":
        source_binding(ROOT, pin, args.proof_commit)
        print(json.dumps(dict(source_verified=True, pins_complete=True)))
    else:
        need(args.work is not None and args.output is not None, "Work/output paths required")
        action = prepare_input if args.mode == "prepare" else verify_output
        action(ROOT, args.work.absolute(), args.output.absolute(), pin, args.proof_commit)
