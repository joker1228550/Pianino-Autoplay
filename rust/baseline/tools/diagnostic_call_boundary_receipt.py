#!/usr/bin/env python3
"""Read original actual route evidence and measured API counter sidecars."""
import argparse
import json
from pathlib import Path
from diagnostic_route_attribution import verify, read, digest, require
from diagnostic_call_boundaries import validate


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("commit")
    p.add_argument("exe", type=Path)
    a = p.parse_args()
    results = []
    for round_index, arms in ((1, ("native", "full-uia")), (2, ("full-uia", "native"))):
        for arm in arms:
            folder = a.folder / f"round-{round_index}-{arm}" / "diagnostic-export"
            result = verify(folder, a.commit, a.exe, arm, round_index)
            phases = json.loads(read(folder/"route.json", 4*1024*1024))["phases"]
            raw = read(folder/"api-boundary-counts.jsonl", 4*1024*1024)
            rows = [json.loads(line) for line in raw.splitlines()]
            totals = validate(rows, phases, result["pid"])
            if arm == "full-uia":
                require(totals["return_raw"]["calls"] > 0 and totals["host"]["calls"] > 0
                        and totals["disconnect"]["calls"] > 0,
                        "Missing expected actual UIA API calls")
            require(all(v["unavailable"] == 0 for v in totals.values()),
                    "Handle-count API unavailable")
            result.update(api_trace_sha256=digest(raw), api_totals=totals,
                          api_samples=len(rows), allocation_origin_proven=False)
            results.append(result)
    require(len({r["pid"] for r in results}) == 4, "Reused Studio process")
    require(all(r["type_calibration"] == results[0]["type_calibration"] for r in results),
            "Different runner calibration")
    print(json.dumps(dict(schema="pianino.uia-api-boundaries.v1", commit=a.commit,
                          diagnostic_only=True, allocation_origin_proven=False,
                          full_T34_accepted=False, results=results), sort_keys=True))


if __name__ == "__main__":
    main()
