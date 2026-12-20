"""Validate bounded native segment receipts without rerunning inference.

These are hashes of the actual IEEE note fields before MIDI rounding, not
raw music, learned weights, an arithmetic candidate or a quality verdict.
"""
import hashlib
import json

from dettato_recording_summary import SHA, require

SCHEMA = "pianino-dettato-native-segment-trace-v1"
PHASES = ("transcriber", "evidence", "grouper_input")
HASHES = ("lineage", "onsets", "offsets", "confidence")


def valid_sha(value):
    return type(value) is str and SHA.fullmatch(value) is not None


def identity(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":"),
                                    allow_nan=False).encode("ascii")).hexdigest()


def bind_research(row, baseline):
    """Bind a native diagnostic build to the separately timed ordinary output.

    MIDI equality does not prove every ordinary intermediate bit. The scope
    explicitly names the diagnostic executable, whose complete batches are
    compared between the generic and AVX2 builds.
    """
    require(type(row) is dict and row.get("schema") == "pianino-dettato-frontend-inference-v1"
            and row.get("policy") == "native" and row.get("dense_kernel") == "wide"
            and row.get("checkpoint") is False and row.get("writes") is False
            and row.get("activation") is False and "midi_hex" not in row,
            "Wrong native research policy or retained raw MIDI")
    diag = baseline["diagnostics"]
    require(row["midi_sha256"] == baseline["midi_sha256"]
            and row["midi_fingerprints"] == baseline["midi_fingerprints"]
            and row["notes"] == baseline["status"]["notes"]
            and row["rate"] == baseline["status"]["source_rate"]
            and row["segments"] == baseline["status"]["segments"],
            "Diagnostic and ordinary native outputs differ")
    infos = diag["segment_receipts"]
    require(type(row["trace"]) is list and len(row["trace"]) == 3 * len(infos),
            "Incomplete native research trace")
    value = dict(native_segment_trace=SCHEMA,source_frames=row["frames"],source_rate=row["rate"],
        segments=[dict(segment=i+1,core=info["core"],context=info["context"],
                       batches=row["trace"][i*3:i*3+3]) for i,info in enumerate(infos)],
        stitched=row["stitched"],ordinary_drums=True,checkpoint=False,notes_modified=False)
    return validate(value, diag)


def validate(value, diagnostics):
    require(type(value) is dict and set(value) == {
        "native_segment_trace", "source_frames", "source_rate", "segments", "stitched",
        "ordinary_drums", "checkpoint", "notes_modified"}, "Wrong native trace envelope")
    require(value["native_segment_trace"] == SCHEMA and value["ordinary_drums"] is True
            and value["checkpoint"] is False and value["notes_modified"] is False,
            "Trace did not use ordinary native inference")
    rate, frames = value["source_rate"], value["source_frames"]
    require(type(rate) is int and 8000 <= rate <= 192000 and type(frames) is int
            and 0 < frames <= 32 * rate, "Native trace clock exceeds its bound")
    chunks = [(start, min(start + 16 * rate, frames))
              for start in range(0, frames, 16 * rate)]
    rows, infos = value["segments"], diagnostics["segment_receipts"]
    require(type(rows) is list and type(infos) is list
            and len(rows) == len(infos) == len(chunks), "Incomplete native segment trace")
    for index, (row, info, (start, end)) in enumerate(zip(rows, infos, chunks), 1):
        context = [max(0, start - 4 * rate), min(frames, end + 4 * rate)]
        require(type(row) is dict and set(row) == {"segment", "core", "context", "batches"}
                and type(row["segment"]) is int and row["segment"] == index
                and info["segment_info"] == index
                and row["core"] == info["core"] == [start, end]
                and row["context"] == info["context"] == context,
                "Native trace segment ownership differs from inference")
        batches = row["batches"]
        require(type(batches) is list and len(batches) == 3, "Missing native trace stage")
        counts = (info["transcribed"], info["repaired"], info["repaired"])
        for batch, phase, count in zip(batches, PHASES, counts):
            require(type(batch) is dict and set(batch) == {"segment", "phase", "count", *HASHES}
                    and type(batch["segment"]) is int and batch["segment"] == index
                    and batch["phase"] == phase
                    and type(batch["count"]) is int and type(count) is int
                    and 0 <= batch["count"] == count <= 4096
                    and all(valid_sha(batch[field]) for field in HASHES),
                    "Malformed or incomplete native stage trace")
    stitched, info = value["stitched"], diagnostics["stitch_receipt"]
    require(type(stitched) is dict and set(stitched) == {"count", "lineage", "onsets", "offsets"}
            and type(stitched["count"]) is int and 0 <= stitched["count"] <= 16384
            and all(valid_sha(stitched[field]) for field in ("lineage", "onsets", "offsets"))
            and info["stitch_info"] == "source-samples-v1"
            and info["frames"] == frames and info["rate"] == rate
            and info["segments"] == len(chunks) and info["notes"] == stitched["count"],
            "Native unrounded stitch trace differs from inference")
    return value


