"""Read-only validation of bounded, post-resource image observations.

The caller binds ``expected_plan`` to the original fresh raw frames and binds
``context`` to the source/run and raw lifecycle. This reader never opens an
image, calls a Windows API, reconstructs a DLL, or admits a symbol. Fragment
hashes and a bounded set of differing spans are observations: the missing
fragment bytes cannot be independently replayed from those spans.
"""
from hashlib import sha256
import ntpath
from pathlib import Path
import re
import struct
import sys
import uuid

ROOT = Path(__file__).resolve().parents[3]
for _folder in ("t34_htrace", "t34_symbols"):
    sys.path.insert(0, str(ROOT / "rust/progress" / _folder))

from binding import EXE_SHA, PRODUCT, require
from disk_identity import (METADATA_KEYS, request_id, same, snapshot_valid,
                           target_image, local_path)
from module_identity import integer, PDB_NAME, MAX_HEADER_OFFSET
from symbol_receipt import canonical, requests as validate_requests
from system_imagebase import VARIANT as SYSTEM_IMAGEBASE_VARIANT

SCHEMA = "pianino.t34-owned-image.observations.v1"
LIMITS = {"images": 32, "file_bytes": 67108864, "total_file_bytes": 268435456,
          "file_read_bytes": 1073741824, "operation_seconds": 30,
          "metadata_read_bytes": 4194304, "metadata_read_calls": 4096,
          "diff_spans": 32, "diff_bytes": 256, "journal_bytes": 2097152}
REFUSAL = {"type": "ValueError", "message": "disk and mapped metadata differ"}
COMMON = {"event", "ordinal", "monotonic_ns"}
ATTEMPT = {"index", "request_id", "module", "status", "stage", "error", "probe_error",
           "handle_open", "file_before", "file_after", "file_sha256", "file_sha256_after",
           "disk_metadata", "mapped_metadata", "held_record", "comparison"}
STAGES = {"path", "open", "file-snapshot", "disk-metadata", "file-hash", "correspondence",
          "observation", "stable-file", "attempt-write"}
HEADER = {"proof_commit", "product_commit", "run_id", "run_attempt", "worker_pid",
          "supervisor_pid", "pid", "capture_nonce", "exe_sha256", "owned_target_image",
          "source_sha256", "resources_completed_ns", "resource_anchor_sha256",
          "terminal_frame", "terminal_sidecar"}


def fields(value, names, label):
    require(type(value) is dict and set(value) == set(names), label + " fields differ")


def digest(value, label):
    require(type(value) is str and re.fullmatch(r"[0-9a-f]{64}", value) is not None,
            label + " digest differs")
    return value


def error_record(value, *, optional=True):
    if value is None and optional:
        return
    fields(value, {"type", "message"}, "error")
    require(type(value["type"]) is str and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_.]{0,119}", value["type"])
            and type(value["message"]) is str and 0 < len(value["message"]) <= 512
            and "\0" not in value["message"], "bounded error differs")


def file_reference(value, maximum):
    fields(value, {"bytes", "sha256"}, "raw file reference")
    integer(value["bytes"], 1, maximum, "raw file byte bound")
    digest(value["sha256"], "raw file")


def metadata(value):
    fields(value, METADATA_KEYS, "parsed metadata")
    pe, debug, cv = value["pe"], value["debug_directory"], value["codeview"]
    fields(pe, {"machine", "size_of_image", "size_of_headers", "timestamp", "checksum"}, "PE")
    require(same(pe["machine"], 0x8664), "PE machine differs")
    size = integer(pe["size_of_image"], 200, 1 << 31, "PE image size")
    integer(pe["size_of_headers"], 200, size, "PE header size")
    for key in ("timestamp", "checksum"):
        integer(pe[key], 0, 0xffffffff, "PE " + key)
    fields(debug, {"rva", "bytes", "entries"}, "debug directory")
    integer(debug["rva"], 0, size, "debug RVA")
    integer(debug["bytes"], 0, 28 * 32, "debug bytes")
    integer(debug["entries"], 0, 32, "debug entries")
    require(debug["bytes"] % 28 == 0 and debug["entries"] == debug["bytes"] // 28
            and (debug["rva"] == 0) == (debug["bytes"] == 0)
            and debug["rva"] + debug["bytes"] <= size, "debug range differs")
    require(type(cv) is dict and "status" in cv, "CodeView status absent")
    if cv["status"] == "unavailable":
        fields(cv, {"status", "reason"}, "unavailable CodeView")
        require(type(cv["reason"]) is str and 0 < len(cv["reason"]) <= 240, "CodeView reason bound")
    else:
        fields(cv, {"status", "guid", "age", "pdb_name", "record_sha256", "rva", "bytes"}, "RSDS")
        require(cv["status"] == "rsds" and type(cv["guid"]) is str
                and cv["guid"] == str(uuid.UUID(cv["guid"])).upper() and uuid.UUID(cv["guid"]).int != 0,
                "RSDS identity differs")
        integer(cv["age"], 1, 0xffffffff, "RSDS age")
        require(type(cv["pdb_name"]) is str and PDB_NAME.fullmatch(cv["pdb_name"])
                and ".." not in cv["pdb_name"], "PDB basename differs")
        digest(cv["record_sha256"], "CodeView")
        integer(cv["rva"], 1, size, "CodeView RVA")
        integer(cv["bytes"], 25, 1024, "CodeView size")
        require(debug["bytes"] > 0 and cv["rva"] + cv["bytes"] <= size, "CodeView outside image")
    digest(value["metadata_sha256"], "metadata")
    integer(value["metadata_bytes"], 200, 16384, "metadata sampled bytes")
    return value


def validate_context(expected, context):
    fields(context, {"header", "terminal_identity_ns", "qd_completed_ns", "target_exit_ns",
                     "held_records_sha256"}, "observation context")
    header = context["header"]
    fields(header, HEADER, "observation header")
    require(type(header["proof_commit"]) is str and re.fullmatch(r"[0-9a-f]{40}", header["proof_commit"])
            and header["product_commit"] == PRODUCT and header["exe_sha256"] == EXE_SHA,
            "source/product pin differs")
    for key in ("run_id", "run_attempt"):
        integer(header[key], 1, (1 << 63) - 1, "run identifier")
    for key in ("worker_pid", "supervisor_pid", "pid"):
        integer(header[key], 1, 0xffffffff, "process identifier")
    require(len({header[key] for key in ("worker_pid", "supervisor_pid", "pid")}) == 3,
            "process roles overlap")
    require(type(header["capture_nonce"]) is str and re.fullmatch(r"[0-9a-f]{32}", header["capture_nonce"]),
            "capture nonce differs")
    target_image(header["owned_target_image"])
    for key in ("source_sha256", "resource_anchor_sha256"):
        digest(header[key], key)
    times = [header["resources_completed_ns"], *(context[k] for k in
             ("terminal_identity_ns", "qd_completed_ns", "target_exit_ns"))]
    for value in times:
        integer(value, 1, (1 << 63) - 1, "lifecycle timestamp")
    require(all(a <= b for a, b in zip(times, times[1:])), "lifecycle timestamp order")
    digest(context["held_records_sha256"], "held records")
    terminal = header["terminal_frame"]
    fields(terminal, {"ordinal", "phase", "file", "bytes", "sha256"}, "terminal frame")
    require(same(terminal["ordinal"], 12) and terminal["phase"] == "detach"
            and terminal["file"] == "12-detach.raw", "terminal frame identity differs")
    file_reference({k: terminal[k] for k in ("bytes", "sha256")}, 64 << 20)
    file_reference(header["terminal_sidecar"], 8 << 20)
    for key in ("pid", "capture_nonce", "exe_sha256", "owned_target_image", "terminal_frame", "terminal_sidecar"):
        require(same(header[key], expected[key]), "raw plan/header differs: " + key)
    wanted = validate_requests(expected["requests"])
    modules = expected["modules"]
    require(type(modules) is list and 0 < len(modules) == len(wanted) <= LIMITS["images"],
            "full module plan differs")
    for request, module in zip(wanted, modules):
        local_path(module["path"])
        require(module["status"] == "observed" and same(module["base"], request["base"])
                and same(module["size"], request["size"]) and request_id(module) == request["id"],
                "module/request plan differs")
        metadata({k: module[k] for k in METADATA_KEYS})
    return header, wanted, modules


def validate_comparison(value, attempt):
    """Validate partial telemetry without treating a comparison as admission."""
    if value is None:
        return
    fields(value, {"status", "reason", "disk_fragments", "mapped_fragments", "fresh_mapped_metadata",
                   "pairs", "diff_bytes", "diff_spans", "diff_exhaustive", "mapped_read_passes",
                   "imagebase", "metadata_read_calls", "metadata_read_bytes"}, "fragment comparison")
    require(value["status"] in ("complete", "incomplete", "bounded-refusal")
            and type(value["diff_exhaustive"]) is bool, "comparison status/type differs")
    if value["status"] == "complete":
        require(value["reason"] is None and value["diff_exhaustive"] is True, "complete comparison scope")
    elif value["status"] == "bounded-refusal":
        require(value["reason"] == "diff-bounds-exceeded"
                and value["diff_exhaustive"] is False, "bounded comparison reason")
    else:
        require(value["reason"] in ("comparison-aborted", "fragment-layout-differs")
                and value["diff_exhaustive"] is False, "incomplete comparison reason")
        if value["reason"] == "comparison-aborted":
            require(attempt["status"] == "aborted" and attempt["probe_error"] is not None,
                    "failed comparison cannot be a continuable refusal")
    reads_complete = value["reason"] != "comparison-aborted"
    require(attempt["disk_metadata"] is not None and attempt["mapped_metadata"] is not None
            and same(attempt["error"], REFUSAL), "comparison lost its original mismatch")
    passes = integer(value["mapped_read_passes"], 0, 2, "mapped pass count")
    fresh = value["fresh_mapped_metadata"]
    if fresh is not None:
        metadata(fresh)
        require(passes >= 1, "fresh mapped metadata without a completed pass")
        if not same(fresh, attempt["mapped_metadata"]):
            require(attempt["status"] == "aborted" and attempt["probe_error"] is not None
                    and not reads_complete, "changed fresh metadata cannot continue")
    require((passes > 0) == (fresh is not None), "completed mapped pass lacks metadata")
    if reads_complete:
        require(passes == 2 and same(fresh, attempt["mapped_metadata"]), "completed comparison lacks fresh observations")
    if value["status"] == "complete" or value["reason"] == "fragment-layout-differs":
        require(value["imagebase"] is not None, "complete comparison lacks direct ImageBase observations")

    def fragments(rows, parsed, *, partial=False):
        require(type(rows) is list and (0 if partial else 3) <= len(rows) <= 5, "fragment count bound")
        keys = []
        size = parsed["pe"]["size_of_image"] if parsed is not None else attempt["module"]["size"]
        for row in rows:
            fields(row, {"rva", "bytes", "sha256"}, "metadata fragment")
            rva = integer(row["rva"], 0, size, "fragment RVA")
            count = integer(row["bytes"], 1, 4096, "fragment byte bound")
            require(rva + count <= size, "fragment outside image")
            digest(row["sha256"], "fragment")
            keys.append((rva, count))
        require(len(keys) == len(set(keys)), "duplicate fragment range")
        if rows:
            require(keys[0] == (0, 64), "DOS fragment differs")
        if len(rows) > 1:
            require(64 <= rows[1]["rva"] <= MAX_HEADER_OFFSET and same(rows[1]["bytes"], 24),
                    "NT fragment differs")
        if len(rows) > 2:
            require(rows[2]["rva"] == rows[1]["rva"] + 24 and 112 <= rows[2]["bytes"] <= 4096,
                    "optional header fragment differs")
        if not partial:
            require(sum(row["bytes"] for row in rows) == parsed["metadata_bytes"], "sampled fragment byte count differs")
            debug, cv = parsed["debug_directory"], parsed["codeview"]
            if debug["bytes"]:
                require(len(rows) >= 4 and keys[3] == (debug["rva"], debug["bytes"]), "debug fragment differs")
                if cv["status"] == "rsds":
                    require(len(rows) == 5 and keys[4] == (cv["rva"], cv["bytes"])
                            and rows[4]["sha256"] == cv["record_sha256"], "RSDS fragment differs")
                elif len(rows) == 5:
                    require(25 <= rows[4]["bytes"] <= 1024, "unavailable CodeView fragment bound")
            else:
                require(len(rows) == 3, "no-debug metadata invented fragments")
        return keys

    disk = value["disk_fragments"]
    mapped = value["mapped_fragments"]
    disk_keys = fragments(disk, attempt["disk_metadata"], partial=not reads_complete and fresh is None)
    mapped_keys = fragments(mapped, fresh, partial=fresh is None)
    mapped_by_range = {key: row for key, row in zip(mapped_keys, mapped)}
    common = [(key, row, mapped_by_range[key]) for key, row in zip(disk_keys, disk) if key in mapped_by_range]
    pairs = value["pairs"]
    require(type(pairs) is list and len(pairs) <= len(common)
            and (not reads_complete or len(pairs) == len(common)), "common fragment pairing differs")
    retained_bytes = retained_spans = changed_bytes = 0
    for pair, (key, disk_row, mapped_row) in zip(pairs, common):
        fields(pair, {"rva", "bytes", "disk_sha256", "mapped_sha256", "differing_bytes", "spans"}, "fragment pair")
        require(same(pair["rva"], key[0]) and same(pair["bytes"], key[1])
                and pair["disk_sha256"] == disk_row["sha256"]
                and pair["mapped_sha256"] == mapped_row["sha256"], "paired fragment digest/range differs")
        changed = integer(pair["differing_bytes"], 0, key[1], "differing fragment bytes")
        require((pair["disk_sha256"] == pair["mapped_sha256"]) == (changed == 0), "pair difference/hash contradiction")
        require(type(pair["spans"]) is list and len(pair["spans"]) <= LIMITS["diff_spans"], "retained span count")
        previous_end, retained = -1, 0
        for span in pair["spans"]:
            fields(span, {"offset", "bytes", "disk_hex", "mapped_hex"}, "differing span")
            start = integer(span["offset"], 0, key[1] - 1, "difference offset")
            count = integer(span["bytes"], 1, LIMITS["diff_bytes"], "retained difference bytes")
            require(start > previous_end and start + count <= key[1], "overlapping, adjacent or outside difference spans")
            for field in ("disk_hex", "mapped_hex"):
                require(type(span[field]) is str and re.fullmatch(r"[0-9a-f]{" + str(count * 2) + r"}", span[field]),
                        "bounded difference hex bytes")
            before, after = bytes.fromhex(span["disk_hex"]), bytes.fromhex(span["mapped_hex"])
            require(all(a != b for a, b in zip(before, after)), "span contains an unchanged byte")
            previous_end = start + count
            retained += count
        require(retained <= changed, "retained differences exceed observed total")
        retained_bytes += retained
        retained_spans += len(pair["spans"])
        changed_bytes += changed
    require(retained_bytes <= LIMITS["diff_bytes"] and retained_spans <= LIMITS["diff_spans"], "retained difference payload bound")
    integer(value["diff_bytes"], 0, 16384, "observed difference bytes")
    integer(value["diff_spans"], 0, 16384, "observed difference spans")
    require(value["diff_bytes"] == changed_bytes and retained_spans <= value["diff_spans"] <= changed_bytes
            and (changed_bytes == 0) == (value["diff_spans"] == 0), "difference aggregate differs")
    same_layout = disk_keys == mapped_keys
    if value["diff_exhaustive"]:
        require(same_layout and retained_bytes == changed_bytes and retained_spans == value["diff_spans"],
                "exhaustive comparison omitted layout or changes")
    if value["reason"] == "fragment-layout-differs":
        require(not same_layout, "invented fragment layout difference")
    if value["reason"] == "diff-bounds-exceeded":
        require(changed_bytes > LIMITS["diff_bytes"] or value["diff_spans"] > LIMITS["diff_spans"],
                "invented difference truncation")
        require(attempt["status"] == "aborted" and attempt["probe_error"] is not None,
                "difference budget exhaustion must stop the collection")
        require(value["imagebase"] is None, "difference budget stop performed further direct reads")
    calls = integer(value["metadata_read_calls"], 0, LIMITS["metadata_read_calls"], "metadata read calls")
    count = integer(value["metadata_read_bytes"], 0, LIMITS["metadata_read_bytes"], "metadata read bytes")
    require(calls >= passes * len(mapped) and count >= passes * sum(row["bytes"] for row in mapped),
            "mapped observations exceed recorded reads")
    imagebase = value["imagebase"]
    if reads_complete:
        extra = 2 if imagebase is not None else 0
        require(calls == len(disk) + 2 * len(mapped) + extra
                and count == sum(row["bytes"] for row in disk) + 2 * sum(row["bytes"] for row in mapped) + 8 * extra,
                "completed comparison read counters differ")
    if imagebase is None:
        return
    fields(imagebase, {"disk_field_rva", "mapped_field_rva", "field_bytes", "disk_preferred_base", "disk_bytes_le",
                       "mapped_address", "mapped_bytes_le", "mapped_values", "equal_values", "equals_module_base",
                       "same_field_rva", "comparison_metadata", "comparison_matches_mapped", "comparison_error"},
           "ImageBase comparison observation")
    require(len(disk) >= 3 and len(mapped) >= 3 and same(imagebase["field_bytes"], 8)
            and same(imagebase["disk_field_rva"], disk[1]["rva"] + 48)
            and same(imagebase["mapped_field_rva"], mapped[1]["rva"] + 48)
            and same(imagebase["mapped_address"], attempt["module"]["base"] + imagebase["mapped_field_rva"]),
            "ImageBase field address differs")
    preferred = integer(imagebase["disk_preferred_base"], 0, (1 << 64) - 1, "observed preferred base")
    require(imagebase["disk_bytes_le"] == struct.pack("<Q", preferred).hex(), "preferred base/raw bytes differ")
    values = imagebase["mapped_values"]
    require(type(values) is list and len(values) == 2, "two direct ImageBase values required")
    for item in values:
        integer(item, 0, (1 << 64) - 1, "direct ImageBase value")
    require(same(imagebase["mapped_bytes_le"], [struct.pack("<Q", item).hex() for item in values]),
            "direct ImageBase bytes/value differ")
    derived = {"equal_values": values[0] == values[1],
               "equals_module_base": all(item == attempt["module"]["base"] for item in values),
               "same_field_rva": imagebase["disk_field_rva"] == imagebase["mapped_field_rva"]}
    require(all(same(imagebase[key], actual) for key, actual in derived.items()), "derived ImageBase flags differ")
    require(calls >= passes * len(mapped) + 2 and count >= passes * sum(row["bytes"] for row in mapped) + 16,
            "direct ImageBase reads absent from counters")
    if not derived["equal_values"]:
        require(value["status"] == "incomplete" and attempt["probe_error"] is not None,
                "unstable direct reads cannot be a complete observation")
    candidate = imagebase["comparison_metadata"]
    error_record(imagebase["comparison_error"])
    if candidate is None:
        require(imagebase["comparison_matches_mapped"] is None, "missing comparison metadata invented a match")
    else:
        metadata(candidate)
        require(derived["equal_values"] and derived["same_field_rva"] and imagebase["comparison_error"] is None,
                "pure comparison uses unsupported or unstable field")
        require(same({k: candidate[k] for k in METADATA_KEYS if k != "metadata_sha256"},
                     {k: attempt["disk_metadata"][k] for k in METADATA_KEYS if k != "metadata_sha256"}),
                "ImageBase-only comparison changed parsed metadata")
        if values[0] == preferred:
            require(same(candidate, attempt["disk_metadata"]), "unchanged ImageBase changed metadata")
        require(same(imagebase["comparison_matches_mapped"], same(candidate, attempt["mapped_metadata"])),
                "derived metadata comparison flag differs")


def validate_attempt(row, module, request, target):
    fields(row, COMMON | ATTEMPT, "image attempt")
    require(same(row["module"], module) and row["request_id"] == request["id"], "attempt module binding")
    require(row["status"] in ("held", "refused", "aborted") and row["stage"] in STAGES,
            "attempt status/stage differs")
    require(type(row["handle_open"]) is bool, "handle-open observation type")
    error_record(row["error"])
    error_record(row["probe_error"])
    for key in ("file_before", "file_after"):
        if row[key] is not None:
            snapshot_valid(row[key])
    for key in ("file_sha256", "file_sha256_after"):
        if row[key] is not None:
            digest(row[key], key)
    for key in ("disk_metadata", "mapped_metadata"):
        if row[key] is not None:
            metadata(row[key])
    mapped = {key: module[key] for key in METADATA_KEYS}
    require(row["mapped_metadata"] is None or same(row["mapped_metadata"], mapped), "mapped observation changed")
    if not row["handle_open"]:
        require(all(row[key] is None for key in ("file_before", "file_after", "file_sha256", "file_sha256_after",
                                                "disk_metadata", "held_record", "comparison")),
                "unopened image invented disk observations")
    validate_comparison(row["comparison"], row)
    if row["status"] == "held":
        from disk_receipt import validate_file
        require(row["stage"] == "stable-file" and row["error"] is None and row["probe_error"] is None
                and row["handle_open"] is True and row["comparison"] is None, "held attempt scope differs")
        validate_file(row["held_record"], module, target)
        record = row["held_record"]
        require(same(row["file_before"], record["file"]) and same(row["file_after"], record["file"])
                and row["file_sha256"] == row["file_sha256_after"] == record["file_sha256"]
                and same(row["disk_metadata"], record["disk_metadata"])
                and same(row["mapped_metadata"], mapped), "held attempt/file record differs")
    else:
        require(row["held_record"] is None and row["error"] is not None, "unavailable attempt invented a lease")
        if row["status"] == "refused":
            parts = ntpath.splitdrive(module["path"])[1].casefold().split("\\")
            require(same(row["error"], REFUSAL) and row["probe_error"] is None
                    and row["stage"] == "correspondence" and row["handle_open"] is True
                    and module["path"].casefold() != target["path"].casefold()
                    and len(parts) >= 4 and parts[1] == "windows" and parts[2] in ("system32", "winsxs")
                    and parts[-1].endswith(".dll")
                    and row["file_before"] is not None and same(row["file_before"], row["file_after"])
                    and row["file_sha256"] is not None and row["file_sha256"] == row["file_sha256_after"]
                    and row["disk_metadata"] is not None and same(row["mapped_metadata"], mapped)
                    and not same(row["disk_metadata"], mapped) and row["comparison"] is not None,
                    "nonfatal refusal is not the stable system metadata case")
        elif row["probe_error"] is not None:
            require(same(row["error"], REFUSAL), "probe error replaced the original correspondence refusal")


def validate_journal(rows, expected_plan, context):
    """Validate a complete journal; the result is never native acceptance."""
    header, wanted, modules = validate_context(expected_plan, context)
    require(type(rows) is list and 3 <= len(rows) <= 2 * LIMITS["images"] + 3,
            "observation event count bound")
    require(sum(len(canonical(row)) + 1 for row in rows) <= LIMITS["journal_bytes"], "journal byte bound")
    previous_time = header["resources_completed_ns"]
    for index, row in enumerate(rows, 1):
        require(type(row) is dict and COMMON <= set(row) and same(row["ordinal"], index), "journal ordinal differs")
        instant = integer(row["monotonic_ns"], 1, (1 << 63) - 1, "journal timestamp")
        require(previous_time <= instant, "journal clock moved backwards")
        previous_time = instant
    first = rows[0]
    fields(first, COMMON | {"schema", "context", "limits"}, "journal start")
    require(first["event"] == "start" and first["schema"] == SCHEMA
            and same(first["context"], header) and same(first["limits"], LIMITS), "journal start binding differs")
    attempts, held, releases = [], [], {}
    finished = None
    pending = None
    aborted = False
    observed_bytes = 0
    observed_metadata_calls = observed_metadata_bytes = 0
    for row in rows[1:-1]:
        event = row["event"]
        if event == "attempt":
            require(finished is None and pending is None and not aborted and len(attempts) < len(wanted),
                    "attempt after stop or before prior release")
            index = integer(row.get("index"), 0, len(wanted) - 1, "attempt index")
            require(index == len(attempts) and row["monotonic_ns"] <= context["terminal_identity_ns"],
                    "attempt order or terminal boundary differs")
            validate_attempt(row, modules[index], wanted[index], header["owned_target_image"])
            attempts.append(row)
            comparison = row["comparison"]
            if row["status"] == "held" and row["held_record"]["correspondence"] == SYSTEM_IMAGEBASE_VARIANT:
                comparison = row["held_record"]["imagebase_observation"]["comparison"]
            if comparison is not None:
                observed_metadata_calls += comparison["metadata_read_calls"]
                observed_metadata_bytes += comparison["metadata_read_bytes"]
                require(observed_metadata_calls <= LIMITS["metadata_read_calls"]
                        and observed_metadata_bytes <= LIMITS["metadata_read_bytes"],
                        "global metadata observation budget exceeded")
            if row["file_before"] is not None:
                observed_bytes += row["file_before"]["file_bytes"]
                require(observed_bytes <= LIMITS["total_file_bytes"], "observed image total size bound")
            if row["status"] == "held":
                held.append(row["held_record"])
            elif row["handle_open"]:
                pending = index
            if row["status"] == "aborted":
                aborted = True
        elif event == "release":
            fields(row, COMMON | {"index", "request_id", "success", "error", "phase"}, "handle release")
            index = integer(row["index"], 0, len(attempts) - 1, "released index")
            attempt = attempts[index]
            require(index not in releases and attempt["handle_open"] is True
                    and row["request_id"] == attempt["request_id"] and row["success"] is True
                    and row["error"] is None, "release is duplicate, failed, or not a held handle")
            if attempt["status"] == "held":
                require(finished is not None and row["phase"] == "held-cleanup"
                        and row["monotonic_ns"] >= context["target_exit_ns"], "held release before target exit")
            else:
                require(finished is None and pending == index and row["phase"] == "refusal-cleanup"
                        and row["monotonic_ns"] <= context["terminal_identity_ns"], "refusal release order differs")
                pending = None
            releases[index] = row
        elif event == "collection-finished":
            fields(row, COMMON | {"attempted", "held", "refused", "aborted", "remaining", "error"},
                   "collection result")
            require(finished is None and pending is None and row["monotonic_ns"] <= context["terminal_identity_ns"],
                    "collection completion order differs")
            require(aborted or len(attempts) == len(wanted), "unattempted image without fatal stop")
            counts = {"attempted": len(attempts), "held": len(held),
                      "refused": sum(a["status"] == "refused" for a in attempts),
                      "aborted": sum(a["status"] == "aborted" for a in attempts),
                      "remaining": len(wanted) - len(attempts)}
            require(all(same(row[key], value) for key, value in counts.items()), "collection counters differ")
            error_record(row["error"])
            fatals = [a for a in attempts if a["status"] == "aborted"]
            if fatals:
                require(same(row["error"], fatals[0]["probe_error"] or fatals[0]["error"]),
                        "collection fatal result differs from the aborted attempt")
            # A final owned-paused guard follows the complete image loop. Its
            # failure is a collection error, not a fabricated image attempt.
            # The full-plan requirement above still rejects any unexplained
            # unattempted tail.
            finished = row
        else:
            raise ValueError("unexpected journal event")
    last = rows[-1]
    fields(last, COMMON | {"handles_closed", "release_count"}, "journal end")
    opened = sum(a["handle_open"] for a in attempts)
    require(last["event"] == "end" and finished is not None and pending is None
            and last["handles_closed"] is True and same(last["release_count"], opened)
            and len(releases) == opened and last["monotonic_ns"] >= context["target_exit_ns"],
            "incomplete handle cleanup or journal end")
    require(sha256(canonical(held)).hexdigest() == context["held_records_sha256"], "retained held prefix hash differs")
    failures = [a for a in attempts if a["status"] != "held"]
    return {"schema": "pianino.t34-owned-image.observation-readback.v1", "status": "verified-observations",
            "requested_images": len(wanted), "requested_pcs": sum(len(r["pcs"]) for r in wanted),
            "requested_references": len(expected_plan["references"]),
            **{key: finished[key] for key in ("attempted", "held", "refused", "aborted", "remaining")},
            "attempted_request_ids": [a["request_id"] for a in attempts],
            "unattempted_request_ids": [r["id"] for r in wanted[len(attempts):]],
            "release_count": opened, "handles_closed": True,
            "metadata_read_calls": observed_metadata_calls, "metadata_read_bytes": observed_metadata_bytes,
            "original_refusal": failures[0]["error"] if failures else None, "fatal_error": finished["error"],
            "collection_fatal_error": finished["error"] if not aborted else None,
            "all_image_leases_observed": len(held) == len(wanted),
            "fragment_hash_byte_replay_proven": False, "native_symbol_result_proven": False,
            "native_identity_enforcement_proven": False, "ownership_proven": False,
            "full_mapped_image_byte_match": False, "allocation_time_module_generation_proven": False,
            "root_cause_proven": False, "full_T34_accepted": False}
