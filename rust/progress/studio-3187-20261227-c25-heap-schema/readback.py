#!/usr/bin/env python3
"""Replay exact helper evidence; an offline inspection is never native success."""
import argparse
from collections import Counter
import gzip
import hashlib
import io
import json
from pathlib import Path
import struct
import sys

FOLDER = Path(__file__).resolve().parent
sys.path.insert(0, str(FOLDER.parents[1] / "baseline" / "tools"))
from diagnostic_heap_receipt import calibration, decode_records, snapshot_provenance


def check(condition, message):
    if not condition:
        raise ValueError(message)


def readback(inspect_etl=False):
    summary = json.loads((FOLDER / "summary.json").read_bytes())
    for name, expected in summary["files"].items():
        data = (FOLDER / name).read_bytes()
        check(len(data) == expected["bytes"] and hashlib.sha256(data).hexdigest() == expected["sha256"],
              "retained file differs: " + name)
    original = {}
    for name, expected in summary["native_members"].items():
        data = gzip.decompress((FOLDER / name).read_bytes())
        check(len(data) == expected["bytes"] and hashlib.sha256(data).hexdigest() == expected["sha256"],
              "original native member differs: " + name)
        original[name] = data
    raw = json.loads((FOLDER / "raw-event-records.json").read_bytes())
    if inspect_etl:
        from dissect.etl import ETL
        extracted = []
        for record in ETL(io.BytesIO(original["original-helper.etl.gz"])):
            header = record.header
            check(header.is_64bit, "non-x64 ETL record")
            payload = bytes(header.payload)
            extracted.append(dict(provider=str(header.provider_id), opcode=int(header.opcode),
                version=int(header.version), bytes=len(payload),
                header_pid=getattr(header, "process_id", None),
                header_tid=getattr(header, "thread_id", None),
                qpc=int(header.time_delta), payload_hex=payload.hex()))
        check(extracted == raw, "ETL raw extraction differs")
    transcript = [json.loads(line) for line in original["original-helper-transcript.jsonl.gz"].splitlines()]
    check(len(transcript) == 2, "original refused transcript must remain incomplete")
    ready, allocated = transcript
    pid = ready["pid"]
    header_lines = original["original-helper-events.jsonl.gz"].splitlines()
    check(len(header_lines) == 1, "original decoder must remain incomplete")
    rows = [json.loads(header_lines[0])]
    counts = Counter()
    schemas = Counter()
    snapshots = 0
    for event in raw:
        data = bytes.fromhex(event["payload_hex"])
        check(len(data) == event["bytes"], "raw length differs")
        provider, version, opcode = event["provider"], event["version"], event["opcode"]
        schemas[(provider, version, opcode, len(data))] += 1
        if provider == "68fdd900-4a3e-11d1-84f4-0000f80464e3":
            check((version, opcode, len(data)) in ((2, 0, 466), (2, 80, 48)), "unknown metadata")
            counts["metadata_events"] += 1
        elif provider == "def2fe46-7bd6-4b80-bd94-f57fe20d0ce3":
            check(version == 2 and opcode == 32 and len(data) in (104, 112, 136), "unknown stack")
            qpc, owner, tid = struct.unpack_from("<QII", data)
            check(owner == pid and tid > 0, "foreign stack")
            frames = list(struct.unpack("<" + "Q" * ((len(data) - 16) // 8), data[16:]))
            rows.append(dict(kind="stack", pid=owner, tid=tid, qpc=qpc, frames=frames))
            counts["stack_events"] += 1
        else:
            check(provider == "222962ab-6180-4b88-a825-346b75f2a24a", "unknown provider")
            check((version, opcode, len(data)) in ((3, 38, 64), (2, 33, 28), (2, 36, 20),
                  (3, 32, 36), (3, 37, 60), (2, 43, 8), (2, 44, 8)), "unknown heap schema")
            counts["heap_events"] += 1
            if opcode == 38:
                check(struct.unpack_from("<I", data, 36)[0] == pid, "foreign raw snapshot")
                snapshots += 1
                continue  # Offline field inspection only; no native TDH call is claimed.
            check(event["header_pid"] == pid and event["header_tid"] > 0, "foreign heap event")
            if opcode not in (33, 36):
                continue
            row = dict(kind="alloc" if opcode == 33 else "free", pid=pid, tid=event["header_tid"],
                       qpc=event["qpc"], heap=struct.unpack_from("<Q", data)[0], frames=[])
            row["address"] = struct.unpack_from("<Q", data, 16 if opcode == 33 else 8)[0]
            if opcode == 33:
                row["size"] = struct.unpack_from("<Q", data, 8)[0]
            rows.append(row)
    check(len(raw) == 37 and counts == dict(metadata_events=2, heap_events=25, stack_events=10)
          and snapshots == 3, "native record census differs")
    rows.append(dict(kind="complete", events=len(raw), **counts))
    retained_rows = [json.loads(line) for line in (FOLDER / "independent-events.jsonl").read_bytes().splitlines()]
    check(rows == retained_rows, "offline numeric reconstruction differs")
    reader = decode_records(rows, pid)
    comparison = calibration(reader, ready, allocated)
    inspection = json.loads((FOLDER / "independent-inspection.json").read_bytes())
    check(comparison == inspection["calibration_comparison"]
          and inspection["native_decoder_success"] is False
          and inspection["TDH_metadata_validation_executed"] is False,
          "offline result was promoted to native proof")
    try:
        snapshot_provenance(reader)
    except ValueError:
        pass
    else:
        raise ValueError("offline records must not satisfy native ownership proof")
    check(b"unsupported event pointer/version/layout" in original["original-helper-decode.stderr.gz"],
          "native decoder failure missing")
    return dict(native_failure_preserved=True, raw_records=len(raw), raw_snapshots=snapshots,
                etl_reinspected=inspect_etl, offline_calibration_comparison=comparison,
                native_decoder_success=False, TDH_metadata_validation_executed=False,
                full_t34=False, root_cause_proven=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--inspect-etl", action="store_true")
    print(json.dumps(readback(parser.parse_args().inspect_etl), indent=2))
