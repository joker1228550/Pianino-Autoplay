#!/usr/bin/env python3
"""Two fixed MusicNet FIFO conflicts; one inference per case, independent SMF readback."""
import argparse
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import subprocess

import dettato_eval as ev
import dettato_musicnet_mirror as mirror
import dettato_instrument_scope as scope

CASES = {
    "musicnet-2382-10206-1244126": (40, 58, (60530, 67260, 101), (63919, 67147, 56)),
    "musicnet-2628-10718-1249246": (0, 62, (129931, 132780, 66), (130904, 132275, 73)),
}
HISTORICAL_SHA = "7681127b6d6d099d5c83e18825dd9e2c67c521d5be2821b6d504e2689f6362bf"
SCHEMA = "pianino-fifo-recorded-readback-v1"
require = ev.require


def sha(data):
    return hashlib.sha256(data).hexdigest()


def bounded(path, limit):
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= limit,
            "Missing or oversized evidence: " + str(path))
    return path.read_bytes()


def historical(path):
    data = bounded(path, 16*1024*1024)
    require(sha(data) == HISTORICAL_SHA, "Historical measurement changed")
    report = json.loads(data)
    require(report["measurement_complete"] is True and report["measured_cases"] == 5,
            "Historical measurement incomplete")
    rows = {r["case"]: r for r in report["results"]}
    require(len(rows) == 5 and set(CASES) <= rows.keys(), "Wrong historical cohort")
    for name in CASES:
        require(rows[name]["scope"]["reason"] == "midi-pairing-ambiguity",
                "Wrong historical refusal")
    return rows


def raw_receipt(log, seconds):
    require(math.isfinite(seconds) and 0 < seconds <= 1800, "Invalid source duration")
    heads, rows = [], []
    for line in log.decode("utf-8").splitlines():
        if not line.startswith("{"):
            continue
        row = scope.parse_json(line)
        if "fifo_proof" in row:
            heads.append(row)
        elif "fifo_row" in row:
            rows.append(row)
    require(len(heads) == 1, "Missing or duplicate raw header")
    h = heads[0]
    require(set(h) == {"fifo_proof", "count", "duration", "ordinary_hex"}
            and h["fifo_proof"] == "raw-intervals-v1"
            and type(h["count"]) is int and 0 < h["count"] == len(rows) <= 200000
            and type(h["duration"]) in (int, float)
            and abs(h["duration"] - seconds) < 1e-8, "Invalid raw header")
    require(isinstance(h["ordinary_hex"], str) and 0 < len(h["ordinary_hex"]) <= 1048576,
            "Invalid ordinary MIDI receipt")
    ordinary = bytes.fromhex(h["ordinary_hex"])
    require(ordinary.hex() == h["ordinary_hex"], "Noncanonical ordinary MIDI hex")
    expected = Counter()
    end = round(seconds * 9600)
    for i, r in enumerate(rows):
        require(set(r) == {"fifo_row", "drum", "program", "pitch", "on", "off", "velocity"}
                and type(r["fifo_row"]) is int and r["fifo_row"] == i
                and type(r["drum"]) is bool, "Invalid raw row")
        for field, low, high in (("program", 0, 127), ("pitch", 0, 127), ("velocity", 1, 127)):
            require(type(r[field]) is int and low <= r[field] <= high, "Invalid " + field)
        on, off = r["on"], r["off"]
        require(type(on) in (float, int) and type(off) in (float, int)
                and 0 <= on < off <= h["duration"], "Invalid raw interval")
        begin = round(on * 9600)
        release = min(end, max(begin+1, round(off*9600)))
        require(0 <= begin < release <= end, "Invalid quantized interval")
        expected[(r["drum"], 0 if r["drum"] else r["program"], r["pitch"],
                  begin, release, r["velocity"])] += 1
    return ordinary, expected


def wire(parsed):
    return Counter((n["drum"], n["program"], n["pitch"], round(n["on"]*9600),
                    round(n["off"]*9600), n["velocity"]) for n in parsed["notes"])


def attacks(notes):
    out = Counter()
    for (drum, program, pitch, begin, _, velocity), count in notes.items():
        out[(drum, program, pitch, begin, velocity)] += count
    return out


def releases(notes):
    out = Counter()
    for (drum, program, pitch, _, release, _), count in notes.items():
        out[(drum, program, pitch, release)] += count
    return out


def validate(name, old, log, archive, status, *, engine="dettato-native-lossless-proof"):
    seconds = old["source_frames"]/old["source_rate"]
    ordinary, intended = raw_receipt(log, seconds)
    require(sha(ordinary) == old["baseline_midi_sha256"], "Historical ordinary bytes differ")
    require(status["status"] == "completed" and status["engine"] == engine
            and type(status["notes"]) is int and status["notes"] == intended.total(),
            "Native completion receipt differs")
    baseline = ev.inspect_native_smf(ordinary, seconds)
    actual = ev.inspect_native_smf(archive, seconds, allow_repeated_programs=True)
    before, after = wire(baseline), wire(actual)
    require(after == intended, "Archive differs from independently quantized raw intervals")
    require(attacks(before) == attacks(after) and releases(before) == releases(after),
            "Archive changed baseline attacks or releases")
    require(before != after and ordinary != archive, "Expected an actual FIFO correction")
    program, pitch, first, second = CASES[name]
    for begin, release, velocity in (first, second):
        require(intended[(False, program, pitch, begin, release, velocity)] > 0,
                "Historical conflicting raw interval missing")
    require(sum(t.get("kind") == "pitched" and t.get("program") == program
                for t in actual["tracks"]) >= 2, "Conflicting program did not split routes")
    return dict(case=name, notes=intended.total(), ordinary_sha256=sha(ordinary),
                archive_sha256=sha(archive), log_sha256=sha(log),
                ordinary_tracks=len(baseline["tracks"]), archive_tracks=len(actual["tracks"]),
                exact_raw_intervals=True, ordinary_bytes_unchanged=True,
                old_attack_release_multisets_unchanged=True, historical_witness_preserved=True,
                playback_accepted=False, candidate_quality_accepted=False)


def inspect(evidence):
    old = historical(evidence/"historical.json")
    results = []
    for name in CASES:
        folder = evidence/name
        log = bounded(folder/"stderr.txt", 32*1024*1024)
        archive = bounded(folder/"archive.mid", 16*1024*1024)
        status = json.loads(bounded(folder/"stdout.txt", 1024*1024))
        results.append(validate(name, old[name], log, archive, status))
    return dict(schema=SCHEMA, historical_sha256=HISTORICAL_SHA, results=results,
                all_two_pass=True, independent_holdout=False, production_default_changed=False,
                release_accepted=False, playback_accepted=False)


def evaluate(work, source_root, host, historic, evidence):
    old = historical(historic)
    mirror.checked_proof(source_root, work)
    ev.verify_models(work/"models")
    rows = json.loads(bounded(work/"evidence"/"corpus.json", 32*1024*1024))
    lookup = {row["id"]: row for row in rows}
    require(len(lookup) == 3 and set(CASES) <= lookup.keys(), "Wrong staged corpus")
    evidence.mkdir()
    (evidence/"historical.json").write_bytes(historic.read_bytes())
    for name in CASES:
        row = lookup[name]
        wav = work/"corpus"/(name+".wav")
        require(row["source_sha256"] == old[name]["source_sha256"]
                and ev.digest(wav) == old[name]["source_sha256"], "Historical source changed")
        folder = evidence/name
        folder.mkdir()
        command = [str(host.resolve()), "--dettato-native-lossless-proof",
                   str((work/"models").resolve()), str(wav.resolve()), str((folder/"archive.mid").resolve())]
        with (folder/"stdout.txt").open("xb") as out, (folder/"stderr.txt").open("xb") as err:
            result = subprocess.run(command, stdout=out, stderr=err, timeout=1800, check=False)
        require(result.returncode == 0 and not (folder/"archive.mid.partial").exists(),
                "Native lossless proof failed: "+name)
        require(ev.digest(wav) == old[name]["source_sha256"], "Source changed during inference")
    ev.verify_models(work/"models")
    report = inspect(evidence)
    ev.write_json(evidence/"measurement.json", report)
    return report


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=("evaluate", "readback"))
    p.add_argument("--evidence", type=Path, required=True)
    p.add_argument("--work", type=Path)
    p.add_argument("--source-root", type=Path)
    p.add_argument("--host", type=Path)
    p.add_argument("--historical", type=Path)
    a = p.parse_args()
    if a.action == "evaluate":
        result = evaluate(a.work, a.source_root, a.host, a.historical, a.evidence)
    else:
        result = inspect(a.evidence)
        require(result == json.loads(bounded(a.evidence/"measurement.json", 1024*1024)),
                "Independent readback differs from measurement")
    print("FIFO_RECORDED_PROOF_PASS", json.dumps(result, sort_keys=True), flush=True)
