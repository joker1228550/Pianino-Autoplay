"""Complete-only sampled correspondence for a fresh held system DLL.

This is a separately named admission variant, not an exact raw-byte match.
The collector must still own the read-only file lease and paused process. The
detached reader can validate these source-bound observations, but cannot replay
whole DLL fragments because no DLL bytes are retained in the artifact.
"""
import ntpath
import re
import struct
import uuid

from binding import require
from module_identity import integer, MAX_HEADER_OFFSET, MAX_OPTIONAL_BYTES, PDB_NAME

SCHEMA = "pianino.t34-owned-image.system-imagebase.v1"
VARIANT = "sampled-rva-except-observed-system-imagebase"
FIELD = "IMAGE_OPTIONAL_HEADER64.ImageBase"
METADATA_KEYS = {"pe", "debug_directory", "codeview", "metadata_sha256", "metadata_bytes"}


def same(left, right):
    if type(left) is not type(right):
        return False
    if type(left) is dict:
        return left.keys() == right.keys() and all(same(left[k], right[k]) for k in left)
    if type(left) is list:
        return len(left) == len(right) and all(same(a, b) for a, b in zip(left, right))
    return left == right


def fields(value, keys, label):
    require(type(value) is dict and set(value) == set(keys), label + " fields differ")


def digest(value):
    require(type(value) is str and re.fullmatch(r"[0-9a-f]{64}", value) is not None,
            "system ImageBase digest differs")


def metadata(value):
    fields(value, METADATA_KEYS, "system ImageBase metadata")
    pe, debug, cv = value["pe"], value["debug_directory"], value["codeview"]
    fields(pe, {"machine", "size_of_image", "size_of_headers", "timestamp", "checksum"}, "PE")
    require(same(pe["machine"], 0x8664), "system ImageBase requires x64 PE")
    size = integer(pe["size_of_image"], 200, 1 << 31, "PE image size")
    integer(pe["size_of_headers"], 200, size, "PE headers")
    for key in ("timestamp", "checksum"):
        integer(pe[key], 0, 0xffffffff, "PE " + key)
    fields(debug, {"rva", "bytes", "entries"}, "debug directory")
    integer(debug["rva"], 1, size, "debug RVA")
    integer(debug["bytes"], 28, 28 * 32, "debug bytes")
    integer(debug["entries"], 1, 32, "debug entries")
    require(debug["bytes"] == 28 * debug["entries"] and debug["rva"] + debug["bytes"] <= size,
            "debug range differs")
    fields(cv, {"status", "guid", "age", "pdb_name", "record_sha256", "rva", "bytes"}, "RSDS")
    require(cv["status"] == "rsds" and type(cv["guid"]) is str
            and cv["guid"] == str(uuid.UUID(cv["guid"])).upper() and uuid.UUID(cv["guid"]).int != 0,
            "system ImageBase RSDS identity differs")
    integer(cv["age"], 1, 0xffffffff, "RSDS age")
    require(type(cv["pdb_name"]) is str and PDB_NAME.fullmatch(cv["pdb_name"])
            and ".." not in cv["pdb_name"], "RSDS basename differs")
    digest(cv["record_sha256"])
    integer(cv["rva"], 1, size, "RSDS RVA")
    integer(cv["bytes"], 25, 1024, "RSDS bytes")
    require(cv["rva"] + cv["bytes"] <= size, "RSDS outside image")
    digest(value["metadata_sha256"])
    integer(value["metadata_bytes"], 200, 16384, "sampled metadata bytes")


def field_spans(before, after):
    """Derive all maximal differing spans from two complete eight-byte fields."""
    rows = []
    pos = 0
    while pos < 8:
        if before[pos] == after[pos]:
            pos += 1
            continue
        start = pos
        while pos < 8 and before[pos] != after[pos]:
            pos += 1
        rows.append(dict(offset=24 + start, bytes=pos - start,
                         disk_hex=before[start:pos].hex(), mapped_hex=after[start:pos].hex()))
    return rows


def validate(observation, disk, module):
    """Require one complete ImageBase explanation; partial telemetry is refused."""
    fields(observation, {"schema", "field", "comparison"}, "system ImageBase observation")
    require(observation["schema"] == SCHEMA and observation["field"] == FIELD,
            "system ImageBase schema or field differs")
    # The producer also compares this path with GetSystemWindowsDirectoryW and
    # the mapped NT path. Requiring the hosted layout here protects every caller,
    # including the unchanged symbol resolver, from a general app-DLL allowance.
    path = module["path"]
    require(type(path) is str and 0 < len(path) <= 4096 and "/" not in path
            and not any(ord(c) < 32 for c in path), "system ImageBase path differs")
    drive, tail = ntpath.splitdrive(path)
    parts = tail.split("\\")
    require(re.fullmatch(r"[A-Za-z]:", drive) is not None and ":" not in tail
            and len(parts) >= 4 and parts[0] == "" and parts[1].casefold() == "windows"
            and parts[2].casefold() in ("system32", "winsxs")
            and all(p not in ("", ".", "..") and p.rstrip(" .") == p for p in parts[1:])
            and parts[-1].casefold().endswith(".dll"), "system ImageBase is outside the system DLL scope")
    base = integer(module["base"], 1, (1 << 63) - 1, "loaded system image base")
    require(base % 65536 == 0 and module["status"] == "observed", "loaded system image identity differs")
    expected = {k: module[k] for k in METADATA_KEYS}
    metadata(expected)
    metadata(disk)
    require(same(module["size"], expected["pe"]["size_of_image"])
            and disk["metadata_sha256"] != expected["metadata_sha256"]
            and same({k: disk[k] for k in METADATA_KEYS - {"metadata_sha256"}},
                     {k: expected[k] for k in METADATA_KEYS - {"metadata_sha256"}}),
            "system ImageBase changed another metadata field or erased the raw digest")
    value = observation["comparison"]
    fields(value, {"status", "reason", "disk_fragments", "mapped_fragments", "fresh_mapped_metadata",
                   "pairs", "diff_bytes", "diff_spans", "diff_exhaustive", "mapped_read_passes",
                   "imagebase", "metadata_read_calls", "metadata_read_bytes"}, "system ImageBase comparison")
    require(value["status"] == "complete" and value["reason"] is None and value["diff_exhaustive"] is True
            and same(value["mapped_read_passes"], 2) and same(value["fresh_mapped_metadata"], expected),
            "system ImageBase needs two complete fresh mapped passes")

    def fragments(rows, parsed):
        require(type(rows) is list and len(rows) == 5, "system ImageBase requires five complete RSDS fragments")
        ranges = []
        for row in rows:
            fields(row, {"rva", "bytes", "sha256"}, "system ImageBase fragment")
            rva = integer(row["rva"], 0, module["size"], "fragment RVA")
            count = integer(row["bytes"], 1, 4096, "fragment bytes")
            require(rva + count <= module["size"], "fragment outside system image")
            digest(row["sha256"])
            ranges.append((rva, rva + count))
        ordered = sorted(ranges)
        require(all(a[1] <= b[0] for a, b in zip(ordered, ordered[1:])), "overlapping system metadata fragments")
        require(same(rows[0]["rva"], 0) and same(rows[0]["bytes"], 64)
                and 64 <= rows[1]["rva"] <= MAX_HEADER_OFFSET and same(rows[1]["bytes"], 24)
                and rows[2]["rva"] == rows[1]["rva"] + 24
                and 112 <= rows[2]["bytes"] <= MAX_OPTIONAL_BYTES
                and ranges[2][1] <= parsed["pe"]["size_of_headers"], "system ImageBase header fragment layout differs")
        debug, cv = parsed["debug_directory"], parsed["codeview"]
        require((rows[3]["rva"], rows[3]["bytes"]) == (debug["rva"], debug["bytes"])
                and (rows[4]["rva"], rows[4]["bytes"]) == (cv["rva"], cv["bytes"])
                and rows[4]["sha256"] == cv["record_sha256"]
                and sum(row["bytes"] for row in rows) == parsed["metadata_bytes"],
                "system ImageBase debug/RSDS fragment layout differs")
        return [(row["rva"], row["bytes"]) for row in rows]

    left, right = value["disk_fragments"], value["mapped_fragments"]
    require(same(fragments(left, disk), fragments(right, expected)), "system ImageBase fragment layouts differ")
    imagebase = value["imagebase"]
    fields(imagebase, {"disk_field_rva", "mapped_field_rva", "field_bytes", "disk_preferred_base", "disk_bytes_le",
                       "mapped_address", "mapped_bytes_le", "mapped_values", "equal_values", "equals_module_base",
                       "same_field_rva", "comparison_metadata", "comparison_matches_mapped", "comparison_error"},
           "system ImageBase direct observations")
    rva = left[2]["rva"] + 24
    preferred = integer(imagebase["disk_preferred_base"], 1, (1 << 63) - 1, "system preferred ImageBase")
    require(preferred % 65536 == 0 and preferred != base, "system preferred base must differ")
    before, after = struct.pack("<Q", preferred), struct.pack("<Q", base)
    require(same(imagebase["disk_field_rva"], rva) and same(imagebase["mapped_field_rva"], rva)
            and rva + 8 <= expected["pe"]["size_of_headers"] and same(imagebase["field_bytes"], 8)
            and same(imagebase["mapped_address"], base + rva) and imagebase["disk_bytes_le"] == before.hex()
            and same(imagebase["mapped_bytes_le"], [after.hex(), after.hex()])
            and same(imagebase["mapped_values"], [base, base])
            and all(imagebase[k] is True for k in
                    ("equal_values", "equals_module_base", "same_field_rva", "comparison_matches_mapped"))
            and imagebase["comparison_error"] is None and same(imagebase["comparison_metadata"], expected),
            "system ImageBase direct observations or complete reconstruction differ")
    spans = field_spans(before, after)
    changed = sum(row["bytes"] for row in spans)
    require(1 <= changed <= 8 and same(value["diff_bytes"], changed) and same(value["diff_spans"], len(spans)),
            "system ImageBase difference totals differ")
    require(type(value["pairs"]) is list and len(value["pairs"]) == 5, "system ImageBase fragment pairs differ")
    for index, (pair, disk_row, mapped_row) in enumerate(zip(value["pairs"], left, right)):
        fields(pair, {"rva", "bytes", "disk_sha256", "mapped_sha256", "differing_bytes", "spans"}, "system fragment pair")
        require(same(pair["rva"], disk_row["rva"]) and same(pair["bytes"], disk_row["bytes"])
                and pair["disk_sha256"] == disk_row["sha256"] and pair["mapped_sha256"] == mapped_row["sha256"]
                and (disk_row["sha256"] != mapped_row["sha256"]) == (index == 2)
                and same(pair["differing_bytes"], changed if index == 2 else 0)
                and same(pair["spans"], spans if index == 2 else []),
                "system ImageBase has another differing byte, missing span, or fragment digest")
    require(same(value["metadata_read_calls"], 17)
            and same(value["metadata_read_bytes"], 3 * expected["metadata_bytes"] + 16),
            "system ImageBase complete read accounting differs")
