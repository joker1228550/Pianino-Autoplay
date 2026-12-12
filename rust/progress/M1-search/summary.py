"""Recheck the paired editor measurements. Requires Python 3.9 or later."""
import csv
import json
import math
import statistics
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def describe(name, values):
    times = sorted(values)
    p95 = times[math.ceil(0.95 * len(times)) - 1]
    p99 = times[math.ceil(0.99 * len(times)) - 1]
    stats = [statistics.median(times), p95, p99, times[-1]]
    print(f"{name:<27} {len(times):>3}", *(f"{t:>9.3f}" for t in stats))


def insertions():
    groups = defaultdict(list)
    cases = defaultdict(dict)
    with (ROOT / "samples.csv").open(encoding="utf-8", newline="") as source:
        for row in csv.DictReader(source):
            version = row.pop("build")
            elapsed = int(row.pop("ns"))
            key = row["pair"], row["case"], row["step"]
            assert version not in cases[key] and elapsed > 0
            cases[key][version] = row
            groups[row["case"], version].append(elapsed / 1e6)
    assert len(cases) == 1428 and len(groups) == 14
    for pair in cases.values():
        assert pair["M1.35"] == pair["M1.36"]
    for (name, version), values in sorted(groups.items()):
        assert len(values) == 204
        describe(f"{name} {version}", values)


def windows():
    doc = json.loads((ROOT / "checkpoint.json").read_text(encoding="utf-8"))
    runs = doc["text_latency"]
    assert [r["mode"] for r in runs] == ["full-a", "indexed-a", "indexed-b", "full-b"]
    groups = defaultdict(list)
    reference = None
    for run in runs:
        mode = run["mode"].split("-")[0]
        freq = run["frequency_hz"]
        samples = run["samples"]
        assert len(samples) == 51 and run["warmup"] == 3
        assert samples[-1]["bytes"] == 2_000_000
        pattern = [(x["char"], x["bytes"], x["matches"]) for x in samples]
        if reference is None:
            reference = pattern
        assert reference == pattern
        for x in samples:
            app = x["app_ns"] / 1e6
            total = 1000 * x["total_ticks"] / freq
            assert 0 < app <= total and 0 < x["edit_ticks"] <= x["total_ticks"]
            groups[mode + " application"].append(app)
            groups[mode + " round trip"].append(total)
        describe(run["mode"], [x["app_ns"] / 1e6 for x in samples])
    for label, values in sorted(groups.items()):
        assert len(values) == 102
        describe(label, values)


if __name__ == "__main__":
    print("Milliseconds                  n    median       p95       p99       max")
    insertions()
    windows()
