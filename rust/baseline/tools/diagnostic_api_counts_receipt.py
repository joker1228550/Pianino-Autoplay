#!/usr/bin/env python3
"""Read exact original routes plus cumulative API counters independently."""
import argparse
import json
from pathlib import Path
from diagnostic_route_attribution import verify, read, digest, require
from diagnostic_api_counts import validate, METRICS, RAISES

ARMS = ("native", "main-uia-reuse", "main-uia-watch")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("commit")
    p.add_argument("exe", type=Path)
    a = p.parse_args()
    results = []
    for round_index in (1, 2):
        for arm in ARMS if round_index == 1 else reversed(ARMS):
            folder = a.folder / f"round-{round_index}-{arm}" / "diagnostic-export"
            original = verify(folder, a.commit, a.exe, arm, round_index)
            report = json.loads(read(folder / "route.json", 4*1024*1024))
            raw = read(folder / "api-counts.jsonl", 4*1024*1024)
            rows = [json.loads(line) for line in raw.splitlines()]
            phases = report["phases"]
            validate(phases, rows)
            first, last = rows[0]["counters"], rows[-1]["counters"]
            if arm != "native":
                require(last["return_calls"] > 0 and last["host_calls"] > 0,
                        "Missing real provider API path")
            event_type = str(original["type_calibration"]["Event"])
            growth = []
            for i in range(1, len(rows)):
                arow, brow = phases[i-1], phases[i]
                old = arow["handle_types"]["by_type"].get(event_type, 0)
                new = brow["handle_types"]["by_type"].get(event_type, 0)
                if new > old:
                    growth.append(dict(cycle=brow["cycle"], phase=brow["phase"],
                        event_delta=new-old, counters={k: rows[i]["counters"][k] -
                        rows[i-1]["counters"][k] for k in METRICS}))
            event_receipt = None
            if arm == "main-uia-watch":
                commands = report["uia"]["commands"]
                lines = read(folder / "accessibility-client-transcript.jsonl",
                             32*1024*1024).splitlines()
                command = next(c for c in commands if c["label"] == "observed-events")
                result = json.loads(lines[command["ordinal"]])["result"]
                require(type(result["overflow"]) is bool and isinstance(result["records"], list)
                        and len(result["records"]) <= 512, "Bad event receipt")
                event_receipt = dict(count=len(result["records"]), overflow=result["overflow"])
            results.append(dict(arm=arm, round=round_index, original=original,
                counter_sha256=digest(raw), samples=len(rows), first=first, last=last,
                counter_delta={k:last[k]-first[k] for k in METRICS},
                event_growth_transitions=growth, subscription=event_receipt))
    require(len({r["original"]["pid"] for r in results}) == 6, "Reused process identity")
    require(all(r["original"]["type_calibration"] == results[0]["original"]["type_calibration"]
                for r in results), "Changed calibration")
    print(json.dumps(dict(schema="pianino.uia-api-attribution.v1", commit=a.commit,
                          results=results, diagnostic_only=True, root_cause_proven=False,
                          full_T24_accepted=False, full_T34_accepted=False), sort_keys=True))


if __name__ == "__main__":
    main()
