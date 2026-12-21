"""Require both actual archive streams, source-independent digest and RSS reduction."""
import argparse
import json
import re
import statistics
from pathlib import Path

LINE = re.compile(r"ARCHIVE_MEMORY mode=(previous|stream) bytes=(\d+) sha256=([0-9a-f]{64}) peak_working_bytes=(\d+) elapsed_ns=(\d+)")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    rows = []
    for round_id in range(3):
        for mode in ("previous", "stream"):
            data = (args.root / f"{round_id}-{mode}.log").read_text(encoding="utf-8")
            matches = LINE.findall(data)
            if len(matches) != 1 or "test result: ok. 1 passed; 0 failed;" not in data:
                raise ValueError("missing actual process result")
            arm, size, sha, rss, elapsed = matches[0]
            if arm != mode or int(size) <= 128 * 1024 * 1024 or min(int(rss), int(elapsed)) <= 0:
                raise ValueError("unexpected result")
            rows.append(dict(round=round_id, mode=arm, bytes=int(size), sha256=sha,
                             peak_working_bytes=int(rss), elapsed_ns=int(elapsed)))
    if len({(r["bytes"], r["sha256"]) for r in rows}) != 1:
        raise ValueError("archive bytes differ")
    summary = {mode: {key: statistics.median(r[key] for r in rows if r["mode"] == mode)
                      for key in ("peak_working_bytes", "elapsed_ns")}
               for mode in ("previous", "stream")}
    reduction = 1 - summary["stream"]["peak_working_bytes"] / summary["previous"]["peak_working_bytes"]
    report = dict(schema="pianino-archive-export-peak-v1", rows=rows, medians=summary,
                  peak_working_reduction=reduction, byte_exact=True,
                  scope="separate process synthetic STORE export, not whole application")
    (args.root / "summary.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print("ARCHIVE_MEMORY_SUMMARY", json.dumps(report))
    if reduction < .20:
        raise ValueError("memory gate: median peak working set must fall at least 20%")


if __name__ == "__main__":
    main()
