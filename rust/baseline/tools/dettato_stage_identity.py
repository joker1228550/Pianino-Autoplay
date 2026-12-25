"""Independent, payload-free readback of opt-in tracklet stage receipts.

The identity is exactly the existing experiment's multiset of onset,
offset, pitch, drum and velocity. Program is a separate routing diagnostic.
Compare baseline and candidate at the SAME stage and canonical clock.
Normal dedup, stitching and tick quantization are never required to leave
different stages identical. This reader does not infer or render music.
"""
from collections import Counter
from hashlib import sha256
import json
import math
from pathlib import Path
import re
import struct

import dettato_eval as ev

SCHEMA = "pianino.dettato.stage-identity-readback.v1"
FIELDS = ("on", "off", "pitch", "drum", "velocity")
CLOCKS = ("ticks9600", "ieee_f64_seconds")
IDENTITY, ROUTED = 31, 63
ATTACKS, RELEASES = 29, 14
LIMIT = 200000
SHA = re.compile(r"[0-9a-f]{64}")
require = ev.require


def keys(notes, clock="ticks9600"):
    require(clock in CLOCKS and len(notes) <= LIMIT, "Invalid identity clock/count")
    result = []
    for n in notes:
        require(type(n["drum"]) is bool
                and all(type(n[k]) is int and 0 <= n[k] <= 127 for k in ("pitch", "program"))
                and type(n["velocity"]) is int and 1 <= n["velocity"] <= 127
                and all(type(n[k]) in (int, float) and math.isfinite(n[k]) for k in ("on", "off"))
                and 0 <= n["on"] < n["off"] <= 1800, "Invalid identity event")
        def time(value):
            if clock == "ticks9600":
                return round(value * 9600)
            return struct.unpack("<Q", struct.pack("<d", 0. if value == 0 else value))[0]
        result.append((time(n["on"]), time(n["off"]), n["pitch"], int(n["drum"]),
                       n["velocity"], 0 if n["drum"] else n["program"]))
    return result


def projected(rows, mask):
    return [tuple(v if mask & (1 << i) else 0 for i, v in enumerate(row)) for row in rows]


def digest(rows, clock, mask):
    body = bytearray(b"pianino-stage-identity-v1\0" + clock.encode("ascii") + bytes((0, mask)))
    body.extend(struct.pack("<Q", len(rows)))
    for row in sorted(projected(rows, mask)):
        for i, value in enumerate(row):
            if mask & (1 << i):
                body.extend(struct.pack("<Q", value))
    return sha256(body).hexdigest()


def summary(rows, clock):
    return dict(notes=len(rows), identity_sha256=digest(rows, clock, IDENTITY),
                routed_sha256=digest(rows, clock, ROUTED),
                attacks_sha256=digest(rows,clock,ATTACKS),releases_sha256=digest(rows,clock,RELEASES))


def comparison(old, new, clock="ticks9600"):
    a, b = keys(old, clock), keys(new, clock)
    def shared(mask):
        return sum((Counter(projected(a, mask)) & Counter(projected(b, mask))).values())
    common = shared(IDENTITY)
    return dict(baseline=summary(a, clock), candidate=summary(b, clock),
                identity_exact=common == len(a) == len(b), shared=common,
                removed=len(a)-common, added=len(b)-common,
                program_only_changes=common-shared(ROUTED),
                additional_matches_ignoring_field={name: shared(IDENTITY ^ (1 << i))-common
                                                   for i, name in enumerate(FIELDS)})


def _integer(value, high=LIMIT):
    return type(value) is int and 0 <= value <= high


def _pair(value):
    require(type(value) is dict and set(value) == set(CLOCKS), "Missing or unknown stage clock")
    for data in value.values():
        require(type(data) is dict and set(data) == {
            "baseline", "candidate", "identity_exact", "shared", "removed", "added",
            "program_only_changes", "additional_matches_ignoring_field"}, "Invalid stage comparison")
        for name in ("baseline", "candidate"):
            row = data[name]
            require(type(row) is dict and set(row) == {"notes", "identity_sha256", "routed_sha256",
                                                      "attacks_sha256", "releases_sha256"}
                    and _integer(row["notes"])
                    and all(type(row[k]) is str and SHA.fullmatch(row[k])
                            for k in ("identity_sha256", "routed_sha256", "attacks_sha256", "releases_sha256")),
                    "Invalid stage summary")
        a, b, same = data["baseline"], data["candidate"], data["shared"]
        require(all(_integer(data[k]) for k in ("shared", "removed", "added", "program_only_changes"))
                and same <= min(a["notes"], b["notes"])
                and data["removed"] == a["notes"]-same and data["added"] == b["notes"]-same
                and data["program_only_changes"] <= same
                and type(data["identity_exact"]) is bool
                and data["identity_exact"] == (same == a["notes"] == b["notes"])
                and data["identity_exact"] == (a["identity_sha256"] == b["identity_sha256"]),
                "Inconsistent stage comparison")
        extra = data["additional_matches_ignoring_field"]
        require(type(extra) is dict and set(extra) == set(FIELDS)
                and all(_integer(x, min(a["notes"], b["notes"])-same) for x in extra.values()),
                "Invalid field projection deltas")
    require(all(value[CLOCKS[0]][policy]["notes"] == value[CLOCKS[1]][policy]["notes"]
                for policy in ("baseline", "candidate")), "Clock note counts differ")


def readback(lines, baseline_bytes, candidate_bytes, seconds):
    require(len(lines) <= 10000 and sum(map(len,lines)) <= 64*1024*1024, "Oversized diagnostic log")
    records = [json.loads(line) for line in lines if line.startswith("{")]
    receipts = [r for r in records if "tracklet_stage_identity" in r]
    splits = [r for r in records if r.get("tracklet_head_split") == "v1"]
    local, song, wire = [], [], {}
    for r in receipts:
        require(r.get("tracklet_stage_identity") == "v1", "Unknown stage receipt version")
        if r.get("scope") == "local":
            require(set(r) == {"tracklet_stage_identity", "scope", "input_rows", "input_sha256",
                               "before_render", "after_render"}
                    and _integer(r["input_rows"], 4096)
                    and type(r["input_sha256"]) is str and SHA.fullmatch(r["input_sha256"]),
                    "Invalid local stage receipt")
            _pair(r["before_render"])
            _pair(r["after_render"])
            for policy in ("baseline", "candidate"):
                require(r["before_render"]["ticks9600"][policy]["notes"] == r["input_rows"]
                        and r["after_render"]["ticks9600"][policy]["notes"] <= r["input_rows"],
                        "Local row binding changed")
            local.append(r)
        elif r.get("scope") == "song":
            require(set(r) == {"tracklet_stage_identity", "scope", "after_stitch"},
                    "Invalid song stage receipt")
            _pair(r["after_stitch"])
            song.append(r)
        elif r.get("scope") == "smf":
            require(set(r) == {"tracklet_stage_identity", "scope", "policy", "bytes", "sha256"}
                    and r.get("policy") in ("baseline", "candidate")
                    and r["policy"] not in wire
                    and _integer(r["bytes"],16*1024*1024) and r["bytes"] >= 14
                    and type(r["sha256"]) is str and SHA.fullmatch(r["sha256"]),
                    "Invalid or repeated actual SMF binding")
            wire[r["policy"]] = r
        else:
            raise ValueError("Unknown stage receipt scope")
    require(0 < len(local) <= 8 and len(local) == len(splits) and len(song) == 1
            and set(wire) == {"baseline", "candidate"},
            "Missing or repeated stage receipts")
    require(all(r["input_rows"] == s.get("rows") for r, s in zip(local, splits)),
            "Stage receipts are not bound to split contexts")
    # Read the actual native SMFs with the SAME existing independent strict
    # FIFO decoder used by dettato_tracklet_head_split.compare.
    if candidate_bytes is None:
        candidates = [r for r in records if r.get("partition_replay") == "shared-predictions-v2"
                      and r.get("min_notes") == 30 and r.get("policy") == "tracklet-head-split-v1"]
        require(len(candidates) == 1, "Missing or repeated candidate MIDI receipt")
        data = candidates[0].get("midi_hex")
        require(type(data) is str and 0 < len(data) <= 1024*1024 and len(data)%2 == 0
                and re.fullmatch("[0-9a-f]+",data), "Invalid candidate MIDI receipt")
        candidate_bytes = bytes.fromhex(data)
    for policy, data in (("baseline",baseline_bytes),("candidate",candidate_bytes)):
        require(len(data) == wire[policy]["bytes"] and sha256(data).hexdigest() == wire[policy]["sha256"],
                "Provided SMF is not the actual producer output")
    old, new = [ev.inspect_native_smf(data, seconds)["notes"]
                for data in (baseline_bytes, candidate_bytes)]
    fifo = comparison(old, new)
    stitched = song[0]["after_stitch"]
    stages = [
        ("before_render", [r["before_render"] for r in local]),
        ("local_dedup_render", [r["after_render"] for r in local]),
        ("stitch", [stitched]),
    ]
    def first(clock):
        return next((name for name, pairs in stages if any(not p[clock]["identity_exact"] for p in pairs)), None)
    earliest = first("ticks9600")
    if earliest is None and not fifo["identity_exact"]:
        earliest = "smf_fifo"
    preservation = {policy: stitched["ticks9600"][policy]["identity_sha256"]
                    == fifo[policy]["identity_sha256"] for policy in ("baseline", "candidate")}
    event_stream = {policy: {name:stitched["ticks9600"][policy][name+"_sha256"] == fifo[policy][name+"_sha256"]
                            for name in ("attacks","releases")} for policy in ("baseline","candidate")}
    kind = {policy: "unchanged" if preservation[policy] else "pairing_only"
            if all(event_stream[policy].values()) else "event_stream_changed" for policy in preservation}
    return dict(schema=SCHEMA, contexts=len(local), local=local, after_stitch=stitched,
                after_independent_smf_fifo=fifo, writer_identity_preserved=preservation,
                writer_event_stream_preserved=event_stream,writer_change_kind=kind,
                first_divergent_stage=earliest, first_ieee_divergent_stage=first("ieee_f64_seconds"),
                identity_definition=list(FIELDS), program_is_separate_routing_evidence=True,
                native_midi_sha256=sha256(baseline_bytes).hexdigest(),
                candidate_midi_sha256=sha256(candidate_bytes).hexdigest(),
                actual_smf_bytes_bound=True,
                new_receipts_and_readback_payload_free=True,
                original_replay_stderr_may_contain_midi=True,
                new_inference=False, full_T18_accepted=False)


if __name__ == "__main__":
    import argparse
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--stderr", type=Path, required=True)
    p.add_argument("--baseline", type=Path, required=True)
    p.add_argument("--candidate", type=Path,
                   help="Existing SMF; if omitted, read the existing candidate MIDI receipt from stderr")
    p.add_argument("--seconds", type=float, required=True)
    p.add_argument("--output", type=Path, required=True)
    a = p.parse_args()
    require(a.stderr.stat().st_size <= 64*1024*1024, "Oversized diagnostic log")
    require(a.baseline.stat().st_size <= 16*1024*1024
            and (a.candidate is None or a.candidate.stat().st_size <= 16*1024*1024), "Oversized MIDI file")
    result = readback(a.stderr.read_text(encoding="utf-8").splitlines(),
                      a.baseline.read_bytes(), a.candidate.read_bytes() if a.candidate else None, a.seconds)
    with a.output.open("x", encoding="utf-8") as out:
        json.dump(result, out, indent=2, sort_keys=True)
        out.write("\n")
