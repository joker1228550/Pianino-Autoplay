#!/usr/bin/env python3
"""Read the typed compact diagnostic journal without PE code or private comments."""
import argparse
import base64
import csv
import json
import re
import struct
from pathlib import Path

SCHEMA = "event-record-format=typed-base64-v1;sequence=implicit-from-1;bytes=56;"
ROW = struct.Struct("<QBBBHBIBBBHHBIQ16sBB")
FIELDS = ("utc", "kind", "phase", "mode", "dpi", "backend", "buffer", "volume",
          "midi", "queue_phase", "queue_items", "flags", "speed", "lost",
          "elapsed", "routes", "finding", "comment_present")
KINDS = {1: "started", 2: "state-change", 3: "closed", 4: "startup-failed",
         5: "message-loop-failed", 6: "lost-events", 7: "manual-marker",
         8: "manual-start", 9: "manual-stop"}
FINDINGS = ("none", "reported-failure", "reported-pass", "reported-blocked", "reported-unverified")

def need(value, message):
    if not value:
        raise ValueError(message)

def route_names(mask):
    need(mask >> 89 == 0 and mask.bit_count() <= 12, "invalid route mask")
    return ",".join(f"T{i+1:02d}" if i < 43 else f"T43.{i-42:02d}"
                    for i in range(89) if mask & (1 << i)) or "none"

def read(lines, emit=lambda _: None):
    active = False
    groups = total = 0
    seq = elapsed = last_kind = 0
    current_routes = 0
    manual = False
    journal = None
    markers = []
    for raw in lines:
        line = raw.rstrip("\n\r")
        if line.startswith("journal="):
            need(not active, "compact journal ended without count")
            journal = int(line.split("=", 1)[1])
        elif line.startswith(SCHEMA):
            need(not active and journal is not None, "unbound compact journal")
            active = True
            seq = elapsed = last_kind = current_routes = 0
            manual = False
        elif line.startswith("@"):
            need(active and len(line) == 77 and last_kind not in (3, 4, 5), "invalid compact record state")
            payload = base64.b64decode(line[1:], validate=True)
            need(len(payload) == ROW.size == 56 and base64.b64encode(payload).decode() == line[1:],
                 "noncanonical compact record")
            row = dict(zip(FIELDS, ROW.unpack(payload)))
            kind, mask = row["kind"], int.from_bytes(row["routes"], "little")
            need(kind in KINDS and row["finding"] < len(FINDINGS) and row["comment_present"] in (0, 1),
                 "invalid compact record enum")
            need(row["elapsed"] >= elapsed, "nonmonotonic compact record")
            need((seq == 0 and kind in (1, 4)) or (seq > 0 and kind != 1), "invalid initial record")
            need((kind == 6) == (row["lost"] != 0), "lost event mismatch")
            if kind == 8:
                need(not manual and mask != 0, "invalid manual start")
                current_routes, manual = mask, True
            else:
                need(mask == current_routes, "changed route context")
                if kind == 9:
                    need(manual, "invalid manual stop")
                    current_routes, manual = 0, False
            if kind == 7:
                need(row["finding"] != 0 and (mask != 0 or row["finding"] == 1)
                     and (mask != 0 or row["comment_present"] == 0), "invalid finding")
            else:
                need(row["finding"] == 0 and row["comment_present"] == 0, "unexpected finding/comment")
            seq += 1
            elapsed, last_kind = row["elapsed"], kind
            row.update(journal=journal, sequence=seq, kind=KINDS[kind],
                       routes=route_names(mask), finding=FINDINGS[row["finding"]])
            if kind == 7 and len(markers) < 16:
                markers.append(dict(journal=journal, sequence=seq, finding=row["finding"]))
            emit(row)
        elif active and line.startswith("records="):
            match = re.fullmatch(r"records=(\d+);terminal=(true|false);partial-tail=(true|false)", line)
            need(match and int(match[1]) == seq and (match[2] == "true") == (last_kind in (3,4,5)),
                 "compact record count or end mismatches")
            groups += 1
            total += seq
            active = False
    need(not active and groups > 0, "missing complete compact receipt")
    return dict(journals=groups, records=total, first_markers=markers, private_comments=False)

def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("input", type=Path)
    ap.add_argument("--csv", type=Path, help="optional new human-readable CSV file")
    ap.add_argument("--expected-records", type=int)
    args = ap.parse_args()
    need(args.input.stat().st_size <= 32*1024*1024, "oversized compact report")
    # Validate the whole input before creating the optional CSV.
    with args.input.open(encoding="utf-8") as source:
        summary = read(source)
    if args.expected_records is not None:
        need(summary["records"] == args.expected_records, "unexpected record count")
    if args.csv is not None:
        with args.csv.open("x", encoding="utf-8", newline="") as output, args.input.open(encoding="utf-8") as source:
            writer = csv.DictWriter(output, fieldnames=("journal", "sequence", *FIELDS))
            writer.writeheader()
            need(read(source, writer.writerow) == summary, "input changed")
    print(json.dumps(summary, ensure_ascii=False))

if __name__ == "__main__":
    main()
