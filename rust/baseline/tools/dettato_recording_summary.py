"""Summarize staged MusicNet evaluation by recording, not by excerpt.

Read existing evaluator receipts only. No inference, downloads or promotion.
"""
import argparse
import json
import math
import re
from collections import Counter, defaultdict
from pathlib import Path


LIMIT = 32 * 1024 * 1024
ID = re.compile(r"musicnet-([0-9]{4})-([0-9]+)-([0-9]+)")
SHA = re.compile(r"[0-9a-f]{64}")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def counts(row, expected):
    keys = ("reference", "predicted", "matched", "false_positive", "missed")
    n, p, t, fp, fn = (row[k] for k in keys)
    require(all(type(x) is int and x >= 0 for x in (n, p, t, fp, fn)), "Invalid counts")
    require(n == expected and t + fp == p and t + fn == n, "Unbalanced counts")
    return t, fp, fn


def metrics(c):
    t, fp, fn = c
    return dict(reference=t + fn, predicted=t + fp, matched=t, false_positive=fp, missed=fn,
                precision=t / (t + fp) if t + fp else float(not fn),
                recall=t / (t + fn) if t + fn else float(not fp),
                onset_f1=2 * t / (2 * t + fp + fn) if t + fp + fn else 1.0)


def combine(rows):
    return tuple(sum(x) for x in zip(*rows)) if rows else (0, 0, 0)


def summarize(corpus, evaluation):
    require(isinstance(corpus, list) and 1 <= len(corpus) <= 64, "Invalid corpus size")
    require(evaluation["schema"] == "pianino-dettato-long-evaluation-v1", "Wrong evaluator schema")
    receipts = evaluation["results"]
    require(isinstance(receipts, list) and len(receipts) == len(corpus), "Incomplete receipts")
    lookup = {r["case"]: r for r in receipts}
    require(len(lookup) == len(receipts), "Duplicate evaluation case")
    seen = set()
    hashes = set()
    windows = defaultdict(list)
    recording = defaultdict(lambda: defaultdict(list))
    programs = defaultdict(lambda: defaultdict(list))
    failed = []
    drums = Counter()
    measured = 0
    for case in corpus:
        name = case["id"]
        m = ID.fullmatch(name)
        require(m is not None and name not in seen and name in lookup, "Invalid MusicNet case identity")
        seen.add(name)
        track, first, last = m.group(1), int(m.group(2)), int(m.group(3))
        require(0 <= first < last <= 1800 * 44100 and 16 * 44100 < last - first <= 128 * 44100,
                "Invalid MusicNet interval")
        require(case["dataset"] == "musicnet" and case["kind"] == "recorded"
                and case["velocity_truth"] == "not-annotated" and case["rate"] == 44100
                and case["seconds"] == (last - first) / 44100, "Invalid MusicNet geometry or metadata")
        require(SHA.fullmatch(case["source_sha256"]) and case["source_sha256"] not in hashes,
                "Invalid or duplicate excerpt hash")
        hashes.add(case["source_sha256"])
        windows[track].append((first, last))
        r = lookup[name]
        require(r["source_sha256"] == case["source_sha256"] and r["source_seconds"] == case["seconds"]
                and r["kind"] == case["kind"], "Receipt identity mismatch")
        truth = case["truth"]
        require(isinstance(truth, list) and 1 <= len(truth) <= 200000, "Invalid truth count")
        for n in truth:
            require(n["drum"] is False and type(n["program"]) is int and 0 <= n["program"] < 128
                    and type(n["pitch"]) is int and 0 <= n["pitch"] < 128
                    and 0 <= n["on"] < n["off"] <= case["seconds"], "Invalid truth event")
        expected = Counter(n["program"] for n in truth)
        require(len(expected) >= 2, "Expected multiple annotated programs")
        require(type(r["measured"]) is bool, "Invalid measurement state")
        if not r["measured"]:
            failed.append(name)
            continue
        measured += 1
        quality = r["source_instrument_quality"]
        require(quality["dataset"] == "musicnet" and quality["velocity_truth"] == "not-annotated"
                and quality["heldout_confirmed"] is False, "Invalid instrument receipt provenance")
        for engine, field in (("native", "native_truth"), ("upstream", "reference_truth")):
            pitch = counts(r[field], len(truth))
            strict = counts(quality[engine]["program_metrics"], len(truth))
            require(pitch[0] + pitch[1] == strict[0] + strict[1], "Prediction totals differ")
            recording[track][engine + "_pitch"].append(pitch)
            recording[track][engine + "_program"].append(strict)
            rows = quality[engine]["pitched_by_program"]
            ids = [row["program"] for row in rows]
            require(all(type(p) is int and 0 <= p < 128 for p in ids)
                    and len(ids) == len(set(ids)) and set(expected) <= set(ids), "Invalid program coverage")
            totals = []
            for row in rows:
                p = row["program"]
                c = counts(row, expected[p])
                require(row["velocity_mae"] is None, "MusicNet velocity is not annotated")
                programs[p][engine].append(c)
                totals.append(c)
            pitched = combine(totals)
            require(pitched[0] == strict[0] and pitched[2] == strict[2]
                    and pitched[1] <= strict[1], "Per-program counts do not match strict total")
            # No drums are annotated: the difference consists of extra drum predictions.
            drums[engine] += strict[1] - pitched[1]
    for intervals in windows.values():
        intervals.sort()
        require(all(a[1] <= b[0] for a, b in zip(intervals, intervals[1:])), "Overlapping excerpts")
    require(len(windows) <= 10, "Too many recordings")
    complete = measured == len(corpus)
    keys = ("native_pitch", "upstream_pitch", "native_program", "upstream_program")
    tracks = {track: {k: metrics(combine(rows[k])) for k in keys}
              for track, rows in sorted(recording.items())}
    summary = {}
    if complete:
        for k in keys:
            summary[k] = dict(micro=metrics(combine([combine(rows[k]) for rows in recording.values()])),
                              recording_macro_f1=math.fsum(row[k]["onset_f1"] for row in tracks.values()) / len(tracks))
    return dict(schema="pianino-dettato-recording-summary-v1", expected_excerpts=len(corpus),
                measured_excerpts=measured, source_recording_ids=len(windows),
                failed_cases=sorted(failed), complete=complete,
                upstream_diagnostic_pass=evaluation["diagnostic_pass"] is True,
                aggregate=summary, per_recording=tracks if complete else {},
                false_drum_predictions={k: drums[k] for k in ("native", "upstream")} if complete else {},
                per_program={str(p): {k: metrics(combine(rows[k])) for k in ("native", "upstream")}
                             for p, rows in sorted(programs.items())} if complete else {},
                source_identity="dataset-track-and-excerpt-hash; original-pair-hashes-not-verified",
                heldout_confirmed=False, real_recordings_accepted=False, release_accepted=False)


def read(path):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= LIMIT, "Invalid JSON input")
    return json.loads(path.read_text(encoding="utf-8"))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("corpus", type=Path)
    p.add_argument("evaluation", type=Path)
    p.add_argument("output", type=Path)
    a = p.parse_args()
    result = summarize(read(a.corpus), read(a.evaluation))
    with a.output.open("x", encoding="utf-8") as stream:
        json.dump(result, stream, indent=2, allow_nan=False, sort_keys=True)
        stream.write("\n")
    if not result["complete"]:
        raise SystemExit(2)


if __name__ == "__main__":
    main()
